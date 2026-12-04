use anathema_xboot::dt::{board_id_value, boot_uuid_arg, build_device_tree, format_guid, node};
use anathema_xboot::macho::{
    fake_kc, parse_kernel, parse_xkc_header, patch_prelink_text_segment, rd32, rd64,
    CPU_TYPE_X86_64, KBASE, LC_FILESET_ENTRY, LC_SEGMENT_64, LC_UNIXTHREAD, MH_MAGIC_64, XKC_MAGIC,
};

fn build_test_macho(
    cputype: u32,
    segs: &[(&[u8], u64, u64, u64, u64)],
    entry_va: Option<u64>,
    payload_len: usize,
) -> Vec<u8> {
    let ncmds = segs.len() + usize::from(entry_va.is_some());
    let seg_sz = 72usize;
    let thread_sz = 184usize;
    let sizeofcmds = segs.len() * seg_sz + usize::from(entry_va.is_some()) * thread_sz;
    let hdr_end = 32 + sizeofcmds;
    let mut out = vec![0u8; hdr_end.max(payload_len)];
    out[0..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
    out[4..8].copy_from_slice(&cputype.to_le_bytes());
    out[16..20].copy_from_slice(&(ncmds as u32).to_le_bytes());
    out[20..24].copy_from_slice(&(sizeofcmds as u32).to_le_bytes());

    let mut off = 32usize;
    for &(name, vmaddr, vmsize, fileoff, filesize) in segs {
        out[off..off + 4].copy_from_slice(&LC_SEGMENT_64.to_le_bytes());
        out[off + 4..off + 8].copy_from_slice(&(seg_sz as u32).to_le_bytes());
        let n = name.len().min(16);
        out[off + 8..off + 8 + n].copy_from_slice(&name[..n]);
        out[off + 24..off + 32].copy_from_slice(&vmaddr.to_le_bytes());
        out[off + 32..off + 40].copy_from_slice(&vmsize.to_le_bytes());
        out[off + 40..off + 48].copy_from_slice(&fileoff.to_le_bytes());
        out[off + 48..off + 56].copy_from_slice(&filesize.to_le_bytes());
        off += seg_sz;
    }
    if let Some(rip) = entry_va {
        out[off..off + 4].copy_from_slice(&LC_UNIXTHREAD.to_le_bytes());
        out[off + 4..off + 8].copy_from_slice(&(thread_sz as u32).to_le_bytes());
        out[off + 16 + 16 * 8..off + 16 + 16 * 8 + 8].copy_from_slice(&rip.to_le_bytes());
    }
    out
}

#[test]
fn parses_valid_x86_64_kernel_macho() {
    let macho = build_test_macho(
        CPU_TYPE_X86_64,
        &[
            (b"__TEXT", KBASE + 0x20_0000, 0x4000, 0, 0x1000),
            (b"__DATA", KBASE + 0x21_0000, 0x8000, 0x1000, 0x200),
            (b"__EMPTY", 0, 0, 0, 0),
        ],
        Some(KBASE + 0x20_1234),
        0x2000,
    );
    let kern = parse_kernel(&macho).unwrap();
    assert_eq!(kern.segs.len(), 2);
    assert_eq!(kern.segs[0].pa, 0x20_0000);
    assert_eq!(kern.segs[0].vmsize, 0x4000);
    assert_eq!(kern.segs[1].pa, 0x21_0000);
    assert_eq!(kern.segs[1].fsize, 0x200);
    assert_eq!(kern.entry_pa, 0x20_1234);
    assert_eq!(kern.end_pa, 0x21_8000);
}

#[test]
fn rejects_corrupt_and_invalid_kernels_without_panicking() {
    assert_eq!(parse_kernel(&[]).unwrap_err(), "not a 64-bit mach-o");
    assert_eq!(parse_kernel(&[0; 32]).unwrap_err(), "not a 64-bit mach-o");

    let wrong_cpu = build_test_macho(0x0100_000c, &[], Some(KBASE + 0x1000), 512);
    assert_eq!(parse_kernel(&wrong_cpu).unwrap_err(), "not an x86_64 kernel");

    let no_entry = build_test_macho(
        CPU_TYPE_X86_64,
        &[(b"__TEXT", KBASE + 0x20_0000, 0x1000, 0, 0x100)],
        None,
        512,
    );
    assert_eq!(parse_kernel(&no_entry).unwrap_err(), "no entry point");

    let below_kbase = build_test_macho(
        CPU_TYPE_X86_64,
        &[(b"__TEXT", 0x10_0000, 0x1000, 0, 0x100)],
        Some(KBASE + 0x20_0000),
        512,
    );
    assert_eq!(
        parse_kernel(&below_kbase).unwrap_err(),
        "segment below the kernel base"
    );

    let oob_seg = build_test_macho(
        CPU_TYPE_X86_64,
        &[(b"__TEXT", KBASE + 0x20_0000, 0x1000, 0x1000, 0x800)],
        Some(KBASE + 0x20_0000),
        512,
    );
    assert_eq!(
        parse_kernel(&oob_seg).unwrap_err(),
        "segment data out of bounds"
    );

    // Corrupt ncmds / cmdsize must return Err instead of panicking.
    let mut bad_ncmds = build_test_macho(CPU_TYPE_X86_64, &[], Some(KBASE + 0x20_0000), 512);
    bad_ncmds[16..20].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    assert!(parse_kernel(&bad_ncmds).is_err());

    let mut zero_cmdsz = build_test_macho(
        CPU_TYPE_X86_64,
        &[(b"__TEXT", KBASE + 0x20_0000, 0x1000, 0, 0)],
        Some(KBASE + 0x20_0000),
        512,
    );
    zero_cmdsz[36..40].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        parse_kernel(&zero_cmdsz).unwrap_err(),
        "invalid load command size"
    );
}

#[test]
fn parses_xkc_header_and_rejects_bad_headers() {
    let mut blob = vec![0u8; 64 + 0x4000];
    let fields = [
        XKC_MAGIC,
        KBASE + 0x200_0000,
        0x1000,
        0x1000,
        0x456,
        KBASE + 0x200_0100,
        KBASE + 0x200_0200,
        0x4000,
    ];
    for (i, val) in fields.iter().enumerate() {
        blob[i * 8..i * 8 + 8].copy_from_slice(&val.to_le_bytes());
    }
    let hdr = parse_xkc_header(&blob).unwrap();
    assert_eq!(hdr.base_va, KBASE + 0x200_0000);
    assert_eq!(hdr.kext_bytes, 0x1000);
    assert_eq!(hdr.plist_off, 0x1000);
    assert_eq!(hdr.plist_len, 0x456);
    assert_eq!(hdr.cc_start_va, KBASE + 0x200_0100);
    assert_eq!(hdr.cc_kmod_va, KBASE + 0x200_0200);
    assert_eq!(hdr.blob_len, 0x4000);

    assert!(parse_xkc_header(&blob[..63]).is_none());
    let mut bad_len = blob.clone();
    bad_len[56..64].copy_from_slice(&0x5000u64.to_le_bytes());
    assert!(parse_xkc_header(&bad_len).is_none());

    let mut bad_base = blob.clone();
    bad_base[8..16].copy_from_slice(&0x1000u64.to_le_bytes());
    assert!(parse_xkc_header(&bad_base).is_none());

    let mut bad_magic = blob;
    bad_magic[0..8].copy_from_slice(&0xdead_beefu64.to_le_bytes());
    assert!(parse_xkc_header(&bad_magic).is_none());
}

#[test]
fn builds_fake_kc_and_patches_prelink_text() {
    let kc = fake_kc(KBASE + 0x200_4000, 0x1234);
    assert_eq!(rd32(&kc, 0), MH_MAGIC_64);
    assert_eq!(rd32(&kc, 4), CPU_TYPE_X86_64);
    assert_eq!(rd32(&kc, 12), 0xc); // MH_FILESET
    assert_eq!(rd32(&kc, 16), 4);
    let sizeofcmds = rd32(&kc, 20) as usize;
    assert_eq!(sizeofcmds, 72 + 152 + 72 + 56);
    assert_eq!(kc.len(), 32 + sizeofcmds);

    // __PRELINK_INFO segment starts after __TEXT (32 + 72)
    let pi_off = 32 + 72;
    assert_eq!(&kc[pi_off + 8..pi_off + 22], b"__PRELINK_INFO");
    assert_eq!(rd64(&kc, pi_off + 24), KBASE + 0x200_4000);
    assert_eq!(rd64(&kc, pi_off + 32), 0x2000); // page-aligned 0x1234
    // __info section starts at pi_off + 72
    let sec_off = pi_off + 72;
    assert_eq!(&kc[sec_off..sec_off + 6], b"__info");
    assert_eq!(rd64(&kc, sec_off + 32), KBASE + 0x200_4000);
    assert_eq!(rd64(&kc, sec_off + 40), 0x1234);

    // LC_FILESET_ENTRY is the last command
    let fs_off = pi_off + 152 + 72;
    assert_eq!(rd32(&kc, fs_off), LC_FILESET_ENTRY);
    assert_eq!(&kc[fs_off + 32..fs_off + 48], b"com.apple.kernel");

    // Empty plist falls back to end of __TEXT
    let kc_empty = fake_kc(0, 0);
    assert_eq!(rd64(&kc_empty, pi_off + 24), KBASE + 0x20_0000 + 0x105_2000);
    assert_eq!(rd64(&kc_empty, pi_off + 32), 0);

    // Patching __PRELINK_TEXT updates vmaddr/vmsize in place
    let mut kernel_hdr = build_test_macho(
        CPU_TYPE_X86_64,
        &[
            (b"__TEXT", KBASE + 0x20_0000, 0x1000, 0, 0),
            (b"__PRELINK_TEXT", 0, 0, 0, 0),
        ],
        Some(KBASE + 0x20_0000),
        512,
    );
    assert!(patch_prelink_text_segment(
        &mut kernel_hdr,
        KBASE + 0x200_0000,
        0x12_0000
    ));
    let pt_off = 32 + 72;
    assert_eq!(rd64(&kernel_hdr, pt_off + 24), KBASE + 0x200_0000);
    assert_eq!(rd64(&kernel_hdr, pt_off + 32), 0x12_0000);
    assert!(!patch_prelink_text_segment(&mut kc.clone(), KBASE, 0x1000));
}

struct ParsedDtNode {
    props: Vec<(String, Vec<u8>)>,
    children: Vec<ParsedDtNode>,
}

fn parse_dt_node(buf: &[u8], off: &mut usize) -> ParsedDtNode {
    let n_props = u32::from_le_bytes(buf[*off..*off + 4].try_into().unwrap()) as usize;
    let n_children = u32::from_le_bytes(buf[*off + 4..*off + 8].try_into().unwrap()) as usize;
    *off += 8;
    let mut props = Vec::with_capacity(n_props);
    for _ in 0..n_props {
        let raw_name = &buf[*off..*off + 32];
        let end = raw_name.iter().position(|&b| b == 0).unwrap_or(32);
        let name = String::from_utf8(raw_name[..end].to_vec()).unwrap();
        let len = u32::from_le_bytes(buf[*off + 32..*off + 36].try_into().unwrap()) as usize;
        *off += 36;
        let val = buf[*off..*off + len].to_vec();
        *off += (len + 3) & !3;
        props.push((name, val));
    }
    let mut children = Vec::with_capacity(n_children);
    for _ in 0..n_children {
        children.push(parse_dt_node(buf, off));
    }
    ParsedDtNode { props, children }
}

#[test]
fn serializes_device_tree_nodes_and_guids() {
    // Property padding and long-name safety
    let n = node(&[("a", b"1"), ("x".repeat(40).as_str(), b"12345")], &[]);
    assert_eq!(n.len() % 4, 0);
    let mut off = 0;
    let parsed = parse_dt_node(&n, &mut off);
    assert_eq!(off, n.len());
    assert_eq!(parsed.props.len(), 2);
    assert_eq!(parsed.props[0], ("a".into(), b"1".to_vec()));
    assert_eq!(parsed.props[1].0, "x".repeat(32));
    assert_eq!(parsed.props[1].1, b"12345");

    // ACPI 2.0 GUID formatting (mixed-endian first three fields)
    let acpi20: [u8; 16] = [
        0x71, 0xe8, 0x68, 0x88, 0xf1, 0xe4, 0xd3, 0x11, 0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88,
        0x81,
    ];
    assert_eq!(
        format_guid(&acpi20).as_slice(),
        b"8868E871-E4F1-11D3-BC22-0080C73C8881\0"
    );

    let seed = [0x5au8; 64];
    let sysid = [0x11u8; 16];
    let dt = build_device_tree(&seed, &sysid, &[(acpi20, 0x7fff_1000)], None, None);
    let mut dt_off = 0;
    let root = parse_dt_node(&dt, &mut dt_off);
    assert_eq!(dt_off, dt.len());
    assert_eq!(root.props[0], ("name".into(), b"device-tree\0".to_vec()));
    assert_eq!(root.children.len(), 3);
    // chosen -> memory-map
    assert_eq!(root.children[0].props[0], ("name".into(), b"chosen\0".to_vec()));
    assert_eq!(root.children[0].props[1], ("random-seed".into(), seed.to_vec()));
    assert_eq!(
        root.children[0].children[0].props[0],
        ("name".into(), b"memory-map\0".to_vec())
    );
    // efi -> platform & configuration-table/<GUID>
    let efi = &root.children[1];
    assert_eq!(efi.props[0], ("name".into(), b"efi\0".to_vec()));
    assert_eq!(
        efi.children[0].props[1],
        ("FSBFrequency".into(), 100_000_000u64.to_le_bytes().to_vec())
    );
    let cfg = &efi.children[1];
    assert_eq!(cfg.children.len(), 1);
    assert_eq!(
        cfg.children[0].props[0],
        ("name".into(), b"8868E871-E4F1-11D3-BC22-0080C73C8881\0".to_vec())
    );
    assert_eq!(
        cfg.children[0].props[2],
        ("table".into(), 0x7fff_1000u64.to_le_bytes().to_vec())
    );
    // options -> platform-uuid
    assert_eq!(
        root.children[2].props[1],
        ("platform-uuid".into(), sysid.to_vec())
    );
}

#[test]
fn board_id_goes_on_the_root_node() {
    let seed = [0u8; 64];
    let sysid = [0u8; 16];
    let plain = build_device_tree(&seed, &sysid, &[], None, None);
    let mut off = 0;
    let root = parse_dt_node(&plain, &mut off);
    assert!(root.props.iter().all(|(n, _)| n != "board-id"));

    let id = board_id_value(b"  Mac-E1008331FDC96864\r\n").unwrap();
    assert_eq!(id, b"Mac-E1008331FDC96864\0".to_vec());
    let dt = build_device_tree(&seed, &sysid, &[], Some(&id), None);
    let mut off = 0;
    let root = parse_dt_node(&dt, &mut off);
    assert_eq!(off, dt.len());
    assert!(root.props.contains(&("board-id".into(), b"Mac-E1008331FDC96864\0".to_vec())));
    assert!(root.props.contains(&("model".into(), b"Anathema1,1\0".to_vec())));
    assert_eq!(root.children.len(), 3);
}

#[test]
fn board_id_value_rejects_junk() {
    assert_eq!(board_id_value(b""), None);
    assert_eq!(board_id_value(b"   \n"), None);
    assert_eq!(board_id_value(b"Mac E100"), None);
    assert_eq!(board_id_value(&[b'M'; 65]), None);
    assert_eq!(board_id_value("Mac-é".as_bytes()), None);
}

#[test]
fn chosen_carries_the_boot_uuid_from_the_boot_args() {
    let uuid = "EC448544-7214-4858-BDD5-5065010092B7";
    let args = "-v rd=uuid boot-uuid=EC448544-7214-4858-BDD5-5065010092B7 serial=3";
    assert_eq!(boot_uuid_arg(args), Some(uuid));
    assert_eq!(boot_uuid_arg("-v rd=disk1s1"), None);
    assert_eq!(boot_uuid_arg("boot-uuid=not-a-uuid"), None);

    let dt = build_device_tree(&[0u8; 64], &[0u8; 16], &[], None, boot_uuid_arg(args));
    let mut off = 0;
    let root = parse_dt_node(&dt, &mut off);
    let chosen = &root.children[0];
    assert!(chosen
        .props
        .contains(&("boot-uuid".into(), b"EC448544-7214-4858-BDD5-5065010092B7\0".to_vec())));
}
