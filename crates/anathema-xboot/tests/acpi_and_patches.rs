use anathema_xboot::acpi::{
    acpi_sum, append_table_to_xsdt, build_amd_cpu_ssdt, scan_aml_for_cpus, update_rsdp_xsdt,
};
use anathema_xboot::macho::KBASE;
use anathema_xboot::patches::{
    apply_patch_in_buf, build_amd_cpuid_spoof_cave, patch_jmp_rel32, patch_pci_10bit_tags,
    patch_tsc_ratio_site, prepare_commpage_enter_blob, prepare_loadkexts_blob,
    relocate_marker_cave, Patch, PatchOutcome, AMD_PATCHES, AMFI_STANDIN_PATCHES, CSR_INTERNAL_PATCHES,
    EARLY_VM_PATCHES, KEXTD_BUSY_PATCHES, LOG_PA, NOKEXT_PATCHES, WORK_INTERVAL_PATCHES,
};

#[test]
fn acpi_checksum_and_aml_cpu_scan() {
    let mut tbl = vec![0u8; 40];
    tbl[..4].copy_from_slice(b"TEST");
    tbl[4..8].copy_from_slice(&40u32.to_le_bytes());
    tbl[10] = 0x12;
    tbl[39] = 0xef;
    tbl[9] = acpi_sum(&tbl);
    assert_eq!(tbl.iter().fold(0u8, |a, &b| a.wrapping_add(b)), 0);

    // Too short -> empty scan
    let short = scan_aml_for_cpus(&[0u8; 36]);
    assert!(!short.has_processor);
    assert!(short.pltf_cpus.is_empty());

    // ACPI0007 devices outside a PLTF device -> ignored
    let mut no_pltf = vec![0u8; 36];
    no_pltf.extend(cpu_dev(b"C000", &[0x00]));
    assert!(scan_aml_for_cpus(&no_pltf).pltf_cpus.is_empty());

    // B550 style: \_SB.PLTF.C000.., _UID Zero, One, then BytePrefix values
    let uids: [&[u8]; 4] = [&[0x00], &[0x01], &[0x0a, 2], &[0x0a, 3]];
    let b550 = dsdt(&pltf((0..4).map(|i| cpu_dev(&[b'C', b'0', b'0', b'0' + i as u8], uids[i])).collect()));
    let s1 = scan_aml_for_cpus(&b550);
    assert!(!s1.has_processor);
    assert_eq!(s1.pltf_cpus, vec![(*b"C000", 0), (*b"C001", 1), (*b"C002", 2), (*b"C003", 3)]);

    // ASUS TUF A15 (Ryzen 7 7735HS) style: P000..P00F, _UID 1..16 like the MADT processor ids
    let hex = b"0123456789ABCDEF";
    let tuf = dsdt(&pltf(
        (0..16)
            .map(|i| {
                let uid: Vec<u8> = if i == 0 { vec![0x01] } else { vec![0x0a, i as u8 + 1] };
                cpu_dev(&[b'P', b'0', b'0', hex[i]], &uid)
            })
            .collect(),
    ));
    let s3 = scan_aml_for_cpus(&tuf);
    assert_eq!(s3.pltf_cpus.len(), 16);
    assert_eq!(s3.pltf_cpus[0], (*b"P000", 1));
    assert_eq!(s3.pltf_cpus[15], (*b"P00F", 16));

    // Existing ProcessorOp (0x5b 0x83) is reported
    let mut with_proc = b550.clone();
    with_proc.extend_from_slice(&[0x5b, 0x83]);
    let s2 = scan_aml_for_cpus(&with_proc);
    assert!(s2.has_processor);
    assert_eq!(s2.pltf_cpus.len(), 4);

    // Thread count is capped at 32
    let many = dsdt(&pltf((0..40).map(|i| cpu_dev(&[b'C', b'0', b'0' + i / 10, b'0' + i % 10], &[0x0a, i])).collect()));
    assert_eq!(scan_aml_for_cpus(&many).pltf_cpus.len(), 32);

    // The real table, when given: ANATHEMA_DSDT=path\to\DSDT.aml
    if let Ok(p) = std::env::var("ANATHEMA_DSDT") {
        let real = std::fs::read(p).unwrap();
        let s = scan_aml_for_cpus(&real);
        eprintln!("real dsdt: processor objects {}, pltf cpus {:?}", s.has_processor, s.pltf_cpus);
        assert!(!s.pltf_cpus.is_empty());
    }
}

/// AML PkgLength for a package whose contents (after the length) take `n` bytes.
fn pkg(n: usize) -> Vec<u8> {
    if n + 1 < 0x40 {
        vec![(n + 1) as u8]
    } else {
        let t = n + 2;
        vec![0x40 | (t & 15) as u8, (t >> 4) as u8]
    }
}

fn cpu_dev(name: &[u8; 4], uid: &[u8]) -> Vec<u8> {
    let mut c = name.to_vec();
    c.extend_from_slice(b"\x08_HID\x0dACPI0007\x00\x08_UID");
    c.extend_from_slice(uid);
    let mut d = vec![0x5b, 0x82];
    d.extend(pkg(c.len()));
    d.extend(c);
    d
}

fn pltf(devs: Vec<Vec<u8>>) -> Vec<u8> {
    let mut c = b"PLTF\x08_HID\x0dACPI0010\x00".to_vec();
    for d in devs {
        c.extend(d);
    }
    let n = c.len();
    let mut d = vec![0x5b, 0x82];
    // always a 2 byte length, like the real tables
    let t = n + 2;
    d.extend_from_slice(&[0x40 | (t & 15) as u8, (t >> 4) as u8]);
    d.extend(c);
    d
}

fn dsdt(body: &[u8]) -> Vec<u8> {
    let mut t = vec![0u8; 36];
    t.extend_from_slice(body);
    t
}

#[test]
fn builds_valid_amd_cpu_ssdt_and_updates_xsdt_rsdp() {
    let hex = b"0123456789ABCDEF";
    let cpus: Vec<([u8; 4], u8)> = (0..16).map(|i| ([b'C', b'0', b'0', hex[i]], i as u8)).collect();
    let ssdt = build_amd_cpu_ssdt(&cpus);
    assert_eq!(&ssdt[..4], b"SSDT");
    assert_eq!(u32::from_le_bytes(ssdt[4..8].try_into().unwrap()) as usize, ssdt.len());
    assert_eq!(&ssdt[10..16], b"ANTHMA");
    assert_eq!(&ssdt[16..24], b"CPUR\0\0\0\0");
    assert_eq!(ssdt.iter().fold(0u8, |a, &b| a.wrapping_add(b)), 0);
    // ScopeOp (0x10), 2-byte PkgLength, \_SB_
    assert_eq!(ssdt[36], 0x10);
    assert_eq!(&ssdt[39..44], b"\\_SB_");
    let pkg_len = ((ssdt[38] as usize) << 4) | ((ssdt[37] as usize) & 0x0f);
    assert_eq!(pkg_len, ssdt.len() - 37);
    assert!(ssdt.windows(16).any(|w| w == b"PR00\x00\x10\x08\x00\x00\x06\xa4\\\x2f\x03_S"));
    assert!(ssdt.windows(12).any(|w| w == b"_SB_PLTFC000"));
    assert!(ssdt.windows(12).any(|w| w == b"_SB_PLTFC00F"));

    // processor ids come from _UID, alias targets from the device names
    let tuf: Vec<([u8; 4], u8)> = (0..16).map(|i| ([b'P', b'0', b'0', hex[i]], i as u8 + 1)).collect();
    let t = build_amd_cpu_ssdt(&tuf);
    assert_eq!(t.iter().fold(0u8, |a, &b| a.wrapping_add(b)), 0);
    assert!(t.windows(6).any(|w| w == b"PR00\x01\x10"));
    assert!(t.windows(6).any(|w| w == b"PR15\x10\x10"));
    assert!(t.windows(12).any(|w| w == b"_SB_PLTFP00F"));
    assert!(!t.windows(8).any(|w| w == b"_SB_PLTFC"));

    // XSDT append
    let mut xsdt = vec![0u8; 44];
    xsdt[..4].copy_from_slice(b"XSDT");
    xsdt[4..8].copy_from_slice(&44u32.to_le_bytes());
    xsdt[36..44].copy_from_slice(&0x1000_0000u64.to_le_bytes());
    xsdt[9] = acpi_sum(&xsdt);

    let new_xsdt = append_table_to_xsdt(&xsdt, 0x2000_1000).unwrap();
    assert_eq!(new_xsdt.len(), 52);
    assert_eq!(u32::from_le_bytes(new_xsdt[4..8].try_into().unwrap()), 52);
    assert_eq!(
        u64::from_le_bytes(new_xsdt[44..52].try_into().unwrap()),
        0x2000_1000
    );
    assert_eq!(new_xsdt.iter().fold(0u8, |a, &b| a.wrapping_add(b)), 0);
    assert!(append_table_to_xsdt(b"BAD!", 0x1000).is_none());

    // RSDP v1 rejected, v2 updated with valid extended checksum
    let mut rsdp_v1 = vec![0u8; 36];
    assert!(!update_rsdp_xsdt(&mut rsdp_v1, 0x2000_0000));

    let mut rsdp_v2 = vec![0u8; 36];
    rsdp_v2[..8].copy_from_slice(b"RSD PTR ");
    rsdp_v2[15] = 2;
    assert!(update_rsdp_xsdt(&mut rsdp_v2, 0x3000_4000));
    assert_eq!(
        u64::from_le_bytes(rsdp_v2[24..32].try_into().unwrap()),
        0x3000_4000
    );
    assert_eq!(rsdp_v2.iter().fold(0u8, |a, &b| a.wrapping_add(b)), 0);
}

#[test]
fn static_patch_tables_are_consistent_and_non_overlapping() {
    for (name, table) in [
        ("AMD_PATCHES", AMD_PATCHES),
        ("NOKEXT_PATCHES", NOKEXT_PATCHES),
        ("EARLY_VM_PATCHES", EARLY_VM_PATCHES),
        ("KEXTD_BUSY_PATCHES", KEXTD_BUSY_PATCHES),
        ("WORK_INTERVAL_PATCHES", WORK_INTERVAL_PATCHES),
        ("CSR_INTERNAL_PATCHES", CSR_INTERNAL_PATCHES),
    ] {
        assert!(!table.is_empty(), "{name} should not be empty");
        let mut ranges: Vec<(u64, u64, &str)> = Vec::new();
        for p in table {
            assert!(p.va >= KBASE, "{name}: {} below KBASE", p.why);
            assert!(!p.expect.is_empty(), "{name}: {} empty expect", p.why);
            assert_eq!(
                p.expect.len(),
                p.replace.len(),
                "{name}: {} length mismatch",
                p.why
            );
            assert!(!p.why.is_empty(), "{name}: missing reason");
            ranges.push((p.va, p.va + p.expect.len() as u64, p.why));
        }
        ranges.sort_by_key(|r| r.0);
        for w in ranges.windows(2) {
            assert!(
                w[0].1 <= w[1].0,
                "{name}: overlapping patches `{}` ({:#x}..{:#x}) and `{}` ({:#x}..{:#x})",
                w[0].2,
                w[0].0,
                w[0].1,
                w[1].2,
                w[1].0,
                w[1].1,
            );
        }
    }
}

#[test]
fn applies_skips_and_bounds_checks_patches() {
    let p = Patch {
        va: KBASE + 0x10,
        expect: &[0x55, 0x48, 0x89, 0xe5],
        replace: &[0xc3, 0x90, 0x90, 0x90],
        why: "test patch",
    };

    let mut buf = vec![0xaa; 32];
    buf[0x10..0x14].copy_from_slice(&[0x55, 0x48, 0x89, 0xe5]);
    assert_eq!(apply_patch_in_buf(&mut buf, KBASE, &p), PatchOutcome::Applied);
    assert_eq!(&buf[0x10..0x14], &[0xc3, 0x90, 0x90, 0x90]);

    // Running again sees replaced bytes, skips without mutating
    assert_eq!(
        apply_patch_in_buf(&mut buf, KBASE, &p),
        PatchOutcome::SkippedBytesDiffer
    );
    assert_eq!(&buf[0x10..0x14], &[0xc3, 0x90, 0x90, 0x90]);

    // Out-of-bounds checks
    assert_eq!(
        apply_patch_in_buf(&mut buf, KBASE + 0x20, &p),
        PatchOutcome::OutOfBounds
    );
    assert_eq!(
        apply_patch_in_buf(&mut buf[..0x12], KBASE, &p),
        PatchOutcome::OutOfBounds
    );
}

#[test]
fn csr_internal_patch_stacks_on_the_csrctl_standin() {
    let opt_in = &CSR_INTERNAL_PATCHES[0];
    let standin = AMFI_STANDIN_PATCHES
        .iter()
        .find(|p| p.va == opt_in.va)
        .expect("the csrctl stand-in patches the same site");

    let mut buf = standin.expect.to_vec();
    assert_eq!(apply_patch_in_buf(&mut buf, standin.va, standin), PatchOutcome::Applied);
    assert_eq!(apply_patch_in_buf(&mut buf, standin.va, opt_in), PatchOutcome::Applied);
    // mov edx, 0x12: allow-unrestricted-fs (0x2) | allow-apple-internal (0x10)
    assert_eq!(&buf[..5], &[0xba, 0x12, 0x00, 0x00, 0x00]);
}

#[test]
fn patches_pci_10bit_tags_tsc_ratio_and_jumps() {
    const SIG: [u8; 12] = [0x0f, 0xba, 0xe3, 0x11, 0x73, 0x4a, 0x48, 0x8b, 0x41, 0x78, 0x48, 0x8b];

    // Zero hits -> untouched
    let mut none = vec![0u8; 64];
    assert_eq!(patch_pci_10bit_tags(&mut none), 0);

    // Unique hit -> byte +4 changed from 0x73 (jnc) to 0xeb (jmp)
    let mut one = vec![0u8; 64];
    one[16..28].copy_from_slice(&SIG);
    assert_eq!(patch_pci_10bit_tags(&mut one), 1);
    assert_eq!(one[20], 0xeb);

    // Duplicate hits -> untouched
    let mut two = vec![0u8; 64];
    two[8..20].copy_from_slice(&SIG);
    two[32..44].copy_from_slice(&SIG);
    assert_eq!(patch_pci_10bit_tags(&mut two), 2);
    assert_eq!(two[12], 0x73);
    assert_eq!(two[36], 0x73);

    // TSC ratio site
    let mut tsc_site = [0x48, 0x8b, 0x0d, 0x11, 0x22, 0x33, 0x44];
    assert!(patch_tsc_ratio_site(&mut tsc_site, 36));
    assert_eq!(tsc_site, [0xb9, 36, 0, 0, 0, 0x90, 0x90]);
    assert!(!patch_tsc_ratio_site(&mut tsc_site, 36));
    assert!(!patch_tsc_ratio_site(&mut [0x48, 0x8b, 0x0d], 36));

    // Relative jump + NOP padding
    let mut site = [0x55, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x99];
    assert!(patch_jmp_rel32(
        &mut site,
        &[0x55, 0x48, 0x89, 0xe5, 0x41, 0x57],
        0x1000,
        0x1205,
        6,
    ));
    assert_eq!(site[0], 0xe9);
    assert_eq!(i32::from_le_bytes(site[1..5].try_into().unwrap()), 0x200);
    assert_eq!(site[5], 0x90);
    assert_eq!(site[6], 0x99);
    // 5-byte site (nop_to == 5) must not panic
    let mut site5 = [0x55, 0x48, 0x89, 0xe5, 0x83];
    assert!(patch_jmp_rel32(
        &mut site5,
        &[0x55, 0x48, 0x89, 0xe5, 0x83],
        0x2000,
        0x1005,
        5,
    ));
    assert_eq!(i32::from_le_bytes(site5[1..5].try_into().unwrap()), -0x1000);
}

#[test]
fn relocates_stub_blobs_amd_cpuid_cave_and_markers() {
    // commpage_enter (xcp2.bin)
    assert!(prepare_commpage_enter_blob(&[0u8; 0x3f], 0x1000).is_none());
    assert!(prepare_commpage_enter_blob(&[0u8; 0x3c1], 0x1000).is_none());
    assert!(prepare_commpage_enter_blob(&[0u8; 0x50], 0).is_none());
    let mut xcp2 = vec![0u8; 0x80];
    xcp2[16..24].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
    let cp2_out = prepare_commpage_enter_blob(&xcp2, KBASE + 0x200_8800).unwrap();
    assert_eq!(
        u64::from_le_bytes(cp2_out[16..24].try_into().unwrap()),
        KBASE + 0x200_8800
    );

    // loadkexts (xcp3.bin)
    assert!(prepare_loadkexts_blob(&[0u8; 0x3f], 0x1000, 0x2000, 0).is_none());
    assert!(prepare_loadkexts_blob(&[0u8; 0x1001], 0x1000, 0x2000, 0).is_none());
    assert_eq!(prepare_loadkexts_blob(&[0u8; 0x900], 0x1000, 0x2000, 0).unwrap().len(), 0x900);
    assert!(prepare_loadkexts_blob(&[0u8; 0x50], 0, 0x2000, 0).is_none());
    let mut xcp3 = vec![0u8; 0x100];
    xcp3[32..40].copy_from_slice(&0xaabb_ccdd_eeff_1122u64.to_le_bytes());
    xcp3[64..72].copy_from_slice(&0x6a09_e667_f3bc_c908u64.to_le_bytes());
    xcp3[80..88].copy_from_slice(&0x6a09_e667_f3bc_c908u64.to_le_bytes());
    let cp3_out = prepare_loadkexts_blob(&xcp3, KBASE + 0x200_8800, KBASE + 0x207_e000, KBASE + 0x207_c000).unwrap();
    assert_eq!(
        u64::from_le_bytes(cp3_out[32..40].try_into().unwrap()),
        KBASE + 0x207_e000
    );
    assert_eq!(u64::from_le_bytes(cp3_out[64..72].try_into().unwrap()), KBASE + 0x207_c000);
    assert_eq!(u64::from_le_bytes(cp3_out[80..88].try_into().unwrap()), KBASE + 0x207_c000);
    let cp3_off = prepare_loadkexts_blob(&xcp3, KBASE + 0x200_8800, KBASE + 0x207_e000, 0).unwrap();
    assert_eq!(u64::from_le_bytes(cp3_off[64..72].try_into().unwrap()), 0);

    // AMD CPUID Haswell spoof cave
    let mut site = [0x80u8, 0x3d, 0, 0, 0, 0, 0x06];
    let mut cave = [0u8; 26];
    assert!(build_amd_cpuid_spoof_cave(
        &mut site, &mut cave, 0xc4_2c00, 0x3e_58a5, 0x3e_58ae, 0x10b_e14c, 0x10b_e14d, 0x10b_e150,
    ));
    assert_eq!(site[0], 0xe9);
    assert_eq!(site[5..7], [0x90, 0x90]);
    assert_eq!(
        i32::from_le_bytes(site[1..5].try_into().unwrap()),
        (0xc4_2c00i64 - (0x3e_58a5i64 + 5)) as i32
    );
    assert_eq!((cave[0], cave[1], cave[6]), (0xc6, 0x05, 0x06));
    assert_eq!((cave[7], cave[8], cave[13]), (0xc6, 0x05, 0x3c));
    assert_eq!((cave[14], cave[15], cave[20]), (0xc6, 0x05, 0x03));
    assert_eq!(cave[21], 0xe9);
    assert_eq!(
        i32::from_le_bytes(cave[22..26].try_into().unwrap()),
        (0x3e_58aei64 - (0xc4_2c00i64 + 26)) as i32
    );

    // Early marker cave relocations
    assert!(relocate_marker_cave(&[0u8; 161], 0xe000_0000, 1024, LOG_PA).is_none());
    let mut raw = Vec::new();
    raw.extend_from_slice(&0xdead_0001u32.to_le_bytes());
    raw.extend_from_slice(&0x3322_1102u32.to_le_bytes());
    raw.extend_from_slice(&0x5566_7788_99aa_0700u64.to_le_bytes());
    raw.extend_from_slice(&0x1122_3344_5566_0300u64.to_le_bytes());
    raw.extend_from_slice(&0x1122_3344_5566_0301u64.to_le_bytes());
    let reloc = relocate_marker_cave(&raw, 0xe000_0000, 1024, LOG_PA).unwrap();
    assert_eq!(u32::from_le_bytes(reloc[0..4].try_into().unwrap()), 6 * 1024);
    assert_eq!(
        u32::from_le_bytes(reloc[4..8].try_into().unwrap()),
        0xe000_0000 + (2 * 10 + 4) * 1024 * 4
    );
    assert_eq!(
        u64::from_le_bytes(reloc[8..16].try_into().unwrap()),
        KBASE + LOG_PA + 7
    );
    assert_eq!(
        u64::from_le_bytes(reloc[16..24].try_into().unwrap()),
        0xe000_0000 + (3 * 10 + 4) * 1024 * 4
    );
    assert_eq!(
        u64::from_le_bytes(reloc[24..32].try_into().unwrap()),
        KBASE + 0xe000_0000 + (3 * 10 + 4) * 1024 * 4
    );
}

#[test]
fn kputc_cave_and_site_point_where_they_should() {
    use anathema_xboot::patches::{build_kputc_cave, kputc_site_patch};
    let rel = |b: &[u8], at: usize, base: u64| {
        (base + at as u64 + 4).wrapping_add(i32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as i64 as u64)
    };
    let cave = build_kputc_cave(0xc4_2f40, 0x300_0008, 0x308_5000, 0x4_0000, 0x105_b970);
    assert_eq!(cave.len(), 51);
    assert_eq!(rel(&cave, 3, 0xc4_2f40), 0x300_0008); // load count
    assert_eq!(u32::from_le_bytes(cave[11..15].try_into().unwrap()), 0x3_ffff); // ring mask
    assert_eq!(rel(&cave, 18, 0xc4_2f40), 0x308_5000); // ring
    assert_eq!(rel(&cave, 32, 0xc4_2f40), 0x300_0008); // store count
    assert_eq!(rel(&cave, 39, 0xc4_2f40), 0x105_b970); // PE_kputc
    assert_eq!(&cave[43..], &[0x48, 0x85, 0xc0, 0x74, 0x02, 0xff, 0xe0, 0xc3]);
    let site = kputc_site_patch(0xab_6f0b, 0xc4_2f40);
    assert_eq!(&site[..3], &[0x48, 0x8d, 0x15]);
    assert_eq!(rel(&site, 3, 0xab_6f0b), 0xc4_2f40);
}

#[test]
fn kputc_cave_stays_below_the_marker_caves() {
    use anathema_xboot::patches::{build_kputc_cave, KPUTC_CAVE_PA};
    // tools/mkmark.py keeps its caves out of KPUTC_CAVE_PA .. 0xc42fc0
    let c = build_kputc_cave(KPUTC_CAVE_PA, 0x300_0040, 0x300_1000, 0x10000, 0x105_b970);
    assert!(KPUTC_CAVE_PA + c.len() as u64 <= 0xc4_2fc0, "kputc cave is {} bytes", c.len());
}

#[test]
fn type_c_probes_stop_waiting_for_an_smc_or_ec() {
    use anathema_xboot::patches::{patch_wait_forever_probe, USB_HOST_RESOURCES_PROBES, WAIT_FOREVER};
    for p in USB_HOST_RESOURCES_PROBES.iter() {
        let put = |at: usize, blob: &mut Vec<u8>| {
            blob[at..at + p.sig.len()].copy_from_slice(p.sig);
            blob[at + p.wait_off..at + p.wait_off + 7].copy_from_slice(&WAIT_FOREVER);
        };
        let mut one = vec![0u8; 0x400];
        put(0x40, &mut one);
        assert_eq!(patch_wait_forever_probe(&mut one, p), 1, "{}", p.name);
        assert_eq!(&one[0x40..0x44], &[0x31, 0xc0, 0xc3, 0xe5]);

        // the prologue alone (another function) is not enough
        let mut other = vec![0u8; 0x400];
        other[0x40..0x40 + p.sig.len()].copy_from_slice(p.sig);
        assert_eq!(patch_wait_forever_probe(&mut other, p), 0);
        assert_eq!(other[0x40], 0x55);

        // two copies: left alone
        let mut two = vec![0u8; 0x400];
        put(0x10, &mut two);
        put(0x200, &mut two);
        assert_eq!(patch_wait_forever_probe(&mut two, p), 2);
        assert_eq!((two[0x10], two[0x200]), (0x55, 0x55));
    }
    // the two signatures do not match each other's probe
    let (a, b) = (&USB_HOST_RESOURCES_PROBES[0], &USB_HOST_RESOURCES_PROBES[1]);
    let mut blob = vec![0u8; 0x400];
    blob[0x40..0x40 + a.sig.len()].copy_from_slice(a.sig);
    blob[0x40 + b.wait_off..0x40 + b.wait_off + 7].copy_from_slice(&WAIT_FOREVER);
    assert_eq!(patch_wait_forever_probe(&mut blob, b), 0);
}

#[test]
fn bus_power_controller_takes_the_no_ec_path() {
    use anathema_xboot::patches::{patch_bus_power_no_ec, BUS_POWER_EC_SIG, BUS_POWER_JE_OFF, BUS_POWER_WAITS, WAIT_FOREVER};
    let mut blob = vec![0u8; 0x400];
    blob[0x40..0x40 + BUS_POWER_EC_SIG.len()].copy_from_slice(&BUS_POWER_EC_SIG);
    let je = 0x40 + BUS_POWER_JE_OFF;
    let mut only_one = blob.clone();
    only_one[je + BUS_POWER_WAITS[0]..je + BUS_POWER_WAITS[0] + 7].copy_from_slice(&WAIT_FOREVER);
    assert_eq!(patch_bus_power_no_ec(&mut only_one), 0, "both waits must be there");
    for o in BUS_POWER_WAITS {
        blob[je + o..je + o + 7].copy_from_slice(&WAIT_FOREVER);
    }
    assert_eq!(patch_bus_power_no_ec(&mut blob), 1);
    assert_eq!(&blob[je..je + 6], &[0xe9, 0x5b, 0x02, 0x00, 0x00, 0x90]);
    // same target: je ends at je+6 with rel 0x25a, jmp ends at je+5 with rel 0x25b
    assert_eq!(je + 6 + 0x25a, je + 5 + 0x25b);
}

#[test]
fn xhci_interrupter_edits_clear_only_the_interrupter_target() {
    use anathema_xboot::patches::{apply_byte_edits, XHCI_PRIMARY_INTERRUPTER};
    for e in XHCI_PRIMARY_INTERRUPTER.iter() {
        // interrupter 1 is bit 22: 0x40 in the third byte of a dword, or 0x20 before the `shll $17`
        let old = e.sig[e.off];
        assert!(old == 0x40 || (old == 0x20 && e.sig[e.off - 2..e.off] == [0x83, 0xc9]), "{}", e.name);
        assert_eq!(e.new, 0, "{}", e.name);
    }
    let mut blob = vec![0u8; 0x800];
    let mut at = 0x10;
    for e in XHCI_PRIMARY_INTERRUPTER.iter() {
        blob[at..at + e.sig.len()].copy_from_slice(e.sig);
        at += e.sig.len() + 0x30;
    }
    let before = blob.clone();
    assert_eq!(apply_byte_edits(&mut blob, &XHCI_PRIMARY_INTERRUPTER), Ok(6));
    let changed: Vec<usize> = (0..blob.len()).filter(|&i| blob[i] != before[i]).collect();
    assert_eq!(changed.len(), 6);

    // all or nothing: a missing or doubled site leaves the blob as it was
    let mut missing = before.clone();
    let last = &XHCI_PRIMARY_INTERRUPTER[5];
    let p = missing.windows(last.sig.len()).position(|w| w == last.sig).unwrap();
    missing[p] ^= 0xff;
    let copy = missing.clone();
    assert_eq!(apply_byte_edits(&mut missing, &XHCI_PRIMARY_INTERRUPTER), Err(("sparse request", 0)));
    assert_eq!(missing, copy);
    let mut doubled = before.clone();
    let first = &XHCI_PRIMARY_INTERRUPTER[0];
    doubled[0x700..0x700 + first.sig.len()].copy_from_slice(first.sig);
    assert_eq!(apply_byte_edits(&mut doubled, &XHCI_PRIMARY_INTERRUPTER), Err(("setup trb", 2)));
}

/// Against the real kext collection when it is around (D:\anathema-cache\out\xkc.bin, or ANATHEMA_XKC).
#[test]
fn xhci_interrupter_edits_match_the_kext_collection() {
    use anathema_xboot::patches::{apply_byte_edits, XHCI_PRIMARY_INTERRUPTER};
    let path = std::env::var("ANATHEMA_XKC").unwrap_or_else(|_| "D:/anathema-cache/out/xkc.bin".into());
    let Ok(mut kc) = std::fs::read(&path) else {
        eprintln!("no {path}, skipped");
        return;
    };
    assert_eq!(apply_byte_edits(&mut kc, &XHCI_PRIMARY_INTERRUPTER), Ok(6));
}
