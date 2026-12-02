use anathema_xboot::boot_data::{
    align_up, build_fake_system_table, crc32, finalize_boot_args_mmap, init_boot_args, pages,
    prepare_efi_memory_map, set_boot_args_video, tsc_ratio_from_delta, write_amfi_standin,
    write_identity_tables_and_gdt, ring_text, write_runtime_stub, strip_serial_arg, DEFAULT_ARGS,
    csr_from_args, set_boot_args_csr, AMFI_COPY_ENTITLEMENT_SLOT, K_OS_BOOLEAN_TRUE_VA,
};
use anathema_xboot::macho::{rd32, rd64, KBASE};

#[test]
fn reads_and_sets_csr_config() {
    assert_eq!(csr_from_args(DEFAULT_ARGS), None);
    assert_eq!(csr_from_args("-v anathema_csr=0x803 cpus=1"), Some(0x803));
    assert_eq!(csr_from_args("anathema_csr=2"), Some(2));
    assert_eq!(csr_from_args("anathema_csr=0xzz"), None);
    let mut ba = init_boot_args("-v", 0, 0, 0, 0, KBASE, 0);
    ba[6] = 0x01;
    set_boot_args_csr(&mut ba, 0x803);
    assert_eq!(u16::from_le_bytes([ba[6], ba[7]]), 0x09);
    assert_eq!(rd32(&ba, 1176), 0x803);
    assert_eq!(rd32(&ba, 1180), 0);
}

#[test]
fn strips_serial_arguments() {
    assert_eq!(
        strip_serial_arg(DEFAULT_ARGS),
        "-v debug=0x14e cpus=1 kt_fixed_zones=200 kt_var_heaps=6"
    );
    assert_eq!(strip_serial_arg("serial=1  -v serial=3"), "-v");
    assert_eq!(strip_serial_arg("-v keepsyms=1"), "-v keepsyms=1");
    assert_eq!(strip_serial_arg(""), "");
}

#[test]
fn aligns_pages_computes_crc32_and_clamps_tsc_ratio() {
    assert_eq!(align_up(0, 4096), 0);
    assert_eq!(align_up(1, 4096), 4096);
    assert_eq!(align_up(4096, 4096), 4096);
    assert_eq!(align_up(4097, 4096), 8192);
    assert_eq!(pages(0), 0);
    assert_eq!(pages(1), 1);
    assert_eq!(pages(4096), 1);
    assert_eq!(pages(4097), 2);

    // IEEE 802.3 CRC-32 test vector
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);

    assert_eq!(tsc_ratio_from_delta(0), 8);
    assert_eq!(tsc_ratio_from_delta(240_000_000), 24);
    assert_eq!(tsc_ratio_from_delta(246_000_000), 25);
    assert_eq!(tsc_ratio_from_delta(10_000_000_000), 80);
}

#[test]
fn builds_runtime_stub_amfi_standin_and_fake_system_table() {
    let rt_va = KBASE + 0x208_0000;
    let mut rt_page = vec![0xffu8; 0x1000];
    write_runtime_stub(&mut rt_page, rt_va);
    assert_eq!(rd64(&rt_page, 0), 0x5652_4553_544e_5552); // "RUNTSERV"
    assert_eq!(rd32(&rt_page, 8), 0x0002_0000);
    let table_len = rd32(&rt_page, 12) as usize;
    assert_eq!(table_len, 24 + 14 * 8);
    let stored_crc = rd32(&rt_page, 16);
    let mut check_copy = rt_page[..table_len].to_vec();
    check_copy[16..20].fill(0);
    assert_eq!(crc32(&check_copy), stored_crc);
    for i in 0..14 {
        assert_eq!(rd64(&rt_page, 24 + i * 8), rt_va + 0x100);
    }
    assert_eq!(
        &rt_page[0x100..0x10b],
        &[0x48, 0xb8, 0x0e, 0, 0, 0, 0, 0, 0, 0x80, 0xc3]
    );

    let amfi_va = KBASE + 0x208_1000;
    let mut amfi_page = vec![0xffu8; 0x1000];
    write_amfi_standin(&mut amfi_page, amfi_va);
    for i in 0..256 {
        let want = if i == AMFI_COPY_ENTITLEMENT_SLOT { amfi_va + 0x810 } else { amfi_va + 0x800 };
        assert_eq!(rd64(&amfi_page, i * 8), want, "slot {i}");
    }
    assert_eq!(&amfi_page[0x800..0x803], &[0x31, 0xc0, 0xc3]);
    // copy_entitlement_value(proc, name, &out): *out = kOSBooleanTrue, return 0
    let mut want = vec![0x48, 0xb8];
    want.extend_from_slice(&K_OS_BOOLEAN_TRUE_VA.to_le_bytes());
    want.extend_from_slice(&[0x48, 0x8b, 0x00, 0x48, 0x89, 0x02, 0x31, 0xc0, 0xc3]);
    assert_eq!(&amfi_page[0x810..0x810 + want.len()], &want[..]);
    assert_eq!(AMFI_COPY_ENTITLEMENT_SLOT, 488 / 8);

    // Fake EFI system table
    let mut src_st = vec![0u8; 120];
    src_st[0..8].copy_from_slice(&0x5453_5953_2049_4249u64.to_le_bytes()); // "IBI SYST"
    src_st[12..16].copy_from_slice(&120u32.to_le_bytes());
    let mut cfg = vec![0u8; 48];
    cfg[0] = 0xaa;
    cfg[24] = 0xbb;
    let fake_st = build_fake_system_table(&src_st, &cfg, 0x150_0000, rt_va);
    assert_eq!(fake_st.len(), 0x2000);
    assert_eq!(rd64(&fake_st, 88), rt_va);
    assert_eq!(rd64(&fake_st, 104), 2);
    assert_eq!(rd64(&fake_st, 112), 0x150_0800);
    assert_eq!(fake_st[0x800], 0xaa);
    assert_eq!(fake_st[0x818], 0xbb);
    let st_crc = rd32(&fake_st, 16);
    let mut st_hdr = fake_st[..120].to_vec();
    st_hdr[16..20].fill(0);
    assert_eq!(crc32(&st_hdr), st_crc);
}

#[test]
fn stages_boot_args_video_and_memory_map() {
    let long_args = "a".repeat(1500);
    let mut ba = init_boot_args(
        &long_args,
        0x140_0000,
        0x900,
        0x10_0000,
        0x200_0000,
        KBASE + 0x142_0000,
        0x142_1000,
    );
    assert_eq!(ba.len(), 4096);
    assert_eq!(u16::from_le_bytes([ba[0], ba[1]]), 1);
    assert_eq!(u16::from_le_bytes([ba[2], ba[3]]), 2);
    assert_eq!(ba[4], 64);
    assert!(ba[8..8 + 1023].iter().all(|&b| b == b'a'));
    assert_eq!(ba[8 + 1023], 0);
    assert_eq!(rd32(&ba, 1072), 0x140_0000);
    assert_eq!(rd32(&ba, 1076), 0x900);
    assert_eq!(rd32(&ba, 1080), 0x10_0000);
    assert_eq!(rd32(&ba, 1084), 0x200_0000);
    assert_eq!(rd32(&ba, 1104), 0x142_1000);
    assert_eq!(rd64(&ba, 1152), 100_000_000);
    assert_eq!(rd64(&ba, 1256), KBASE + 0x142_0000);

    // Zero framebuffer rejected
    assert!(!set_boot_args_video(&mut ba, 0, 1024, 1024, 768, true));

    // Above-4G framebuffer: only the 64-bit Video struct is filled, VideoV1 stays empty
    let mut hi = ba.clone();
    assert!(set_boot_args_video(&mut hi, 0x7e_4000_0000, 2560, 2560, 1600, false));
    assert_eq!(rd32(&hi, 1048), 0);
    assert_eq!(rd32(&hi, 1052), 0);
    assert_eq!(rd32(&hi, 1192), 1);
    assert_eq!(rd32(&hi, 1196), 2560 * 4);
    assert_eq!(rd32(&hi, 1200), 2560);
    assert_eq!(rd32(&hi, 1204), 1600);
    assert_eq!(rd32(&hi, 1208), 32);
    assert_eq!(rd64(&hi, 1240), 0x7e_4000_0000);
    assert_eq!(rd64(&hi, 1256), KBASE + 0x142_0000);

    assert!(set_boot_args_video(
        &mut ba,
        0xe000_0000,
        1920,
        1920,
        1080,
        true
    ));
    assert_eq!(rd32(&ba, 1048), 0xe000_0000);
    assert_eq!(rd32(&ba, 1052), 2);
    assert_eq!(rd32(&ba, 1056), 1920 * 4);
    assert_eq!(rd32(&ba, 1060), 1920);
    assert_eq!(rd32(&ba, 1064), 1080);
    assert_eq!(rd32(&ba, 1068), 32);
    // below 4 GB both structs carry the framebuffer
    assert_eq!(rd64(&ba, 1240), 0xe000_0000);
    assert_eq!(rd32(&ba, 1196), 1920 * 4);
    assert_eq!(rd64(&ba, 1256), KBASE + 0x142_0000);

    // UEFI memory map sorting and EFI_MEMORY_RUNTIME stripping
    let desc_size = 48usize;
    let mut mmap = vec![0u8; 3 * desc_size];
    let entries = [
        (0x30_0000u64, (1u64 << 63) | 0x0f),
        (0x10_0000u64, 0x0f),
        (0x20_0000u64, (1u64 << 63) | 0x08),
    ];
    for (idx, (phys, attr)) in entries.iter().enumerate() {
        let base = idx * desc_size;
        mmap[base..base + 4].copy_from_slice(&7u32.to_le_bytes());
        mmap[base + 8..base + 16].copy_from_slice(&phys.to_le_bytes());
        mmap[base + 32..base + 40].copy_from_slice(&attr.to_le_bytes());
    }
    prepare_efi_memory_map(&mut mmap, desc_size);
    assert_eq!(rd64(&mmap, 8), 0x10_0000);
    assert_eq!(rd64(&mmap, desc_size + 8), 0x20_0000);
    assert_eq!(rd64(&mmap, 2 * desc_size + 8), 0x30_0000);
    assert_eq!(rd64(&mmap, 32), 0x0f);
    assert_eq!(rd64(&mmap, desc_size + 32), 0x08);
    assert_eq!(rd64(&mmap, 2 * desc_size + 32), 0x0f);

    finalize_boot_args_mmap(&mut ba, 0x141_0000, mmap.len() as u32, desc_size as u32, 1, 0x8000_0000);
    assert_eq!(rd32(&ba, 1032), 0x141_0000);
    assert_eq!(rd32(&ba, 1036), mmap.len() as u32);
    assert_eq!(rd32(&ba, 1040), desc_size as u32);
    assert_eq!(rd32(&ba, 1044), 1);
    assert_eq!(rd64(&ba, 1144), 0x8000_0000);
}

#[test]
fn builds_4gb_identity_page_tables_and_gdt() {
    let tables_pa = 0x500_0000u64;
    let mut buf = vec![0xffu8; 7 * 4096];
    write_identity_tables_and_gdt(&mut buf, tables_pa);

    assert_eq!(rd64(&buf, 0), (tables_pa + 4096) | 3);
    assert_eq!(rd64(&buf, 8), 0);
    for g in 0..4u64 {
        assert_eq!(
            rd64(&buf, 4096 + g as usize * 8),
            (tables_pa + 8192 + g * 4096) | 3
        );
    }
    // First and last 2 MiB identity page entries
    assert_eq!(rd64(&buf, 8192), 0x83);
    assert_eq!(
        rd64(&buf, 8192 + 3 * 4096 + 511 * 8),
        (3 * 0x4000_0000 + 511 * 0x20_0000) | 0x83
    );

    let gdt_off = 6 * 4096;
    assert_eq!(rd64(&buf, gdt_off), 0);
    assert_eq!(rd64(&buf, gdt_off + 8), 0x00cf_9a00_0000_ffff);
    assert_eq!(rd64(&buf, gdt_off + 16), 0x00cf_9200_0000_ffff);
    let gdtr_off = gdt_off + 0x40;
    assert_eq!(u16::from_le_bytes([buf[gdtr_off], buf[gdtr_off + 1]]), 23);
    assert_eq!(rd64(&buf, gdtr_off + 2), tables_pa + gdt_off as u64);
}

#[test]
fn drops_only_the_serial_boot_arg() {
    use anathema_xboot::boot_data::{without_serial_arg, DEFAULT_ARGS};
    assert_eq!(without_serial_arg(DEFAULT_ARGS), "-v debug=0x14e cpus=1 kt_fixed_zones=200 kt_var_heaps=6");
    assert_eq!(without_serial_arg("serial=3"), "");
    assert_eq!(without_serial_arg("-v  rd=md0"), "-v rd=md0");
}

#[test]
fn reads_the_kernel_log_ring_in_write_order() {
    // not wrapped: text then zeros
    assert_eq!(ring_text(b"abc\0\0\0", 3), b"abc");
    // wrapped: oldest part starts at bufx
    assert_eq!(ring_text(b"lo wor\0hel", 7), b"hello wor");
    // bufx past the end is clamped
    assert_eq!(ring_text(b"ab", 9), b"ab");
}
