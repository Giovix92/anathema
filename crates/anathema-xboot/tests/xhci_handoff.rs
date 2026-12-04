use anathema_xboot::xhci_handoff::*;
use std::collections::HashMap;

#[test]
fn parses_mcfg_allocations() {
    let mut t = vec![0u8; 44];
    t[..4].copy_from_slice(b"MCFG");
    let mut e = Vec::new();
    e.extend_from_slice(&0xe000_0000u64.to_le_bytes());
    e.extend_from_slice(&0u16.to_le_bytes());
    e.extend_from_slice(&[0, 0x7f, 0, 0, 0, 0]);
    t.extend_from_slice(&e);
    let len = t.len() as u32;
    t[4..8].copy_from_slice(&len.to_le_bytes());
    assert_eq!(parse_mcfg(&t), vec![Ecam { base: 0xe000_0000, segment: 0, bus_start: 0, bus_end: 0x7f }]);
    assert!(parse_mcfg(b"APIC").is_empty());
}

#[test]
fn ecam_offsets_and_bars() {
    assert_eq!(ecam_offset(0x54, 0, 4), 0x0540_4000);
    assert_eq!(ecam_offset(0, 31, 7), 0xff000);
    // 32-bit memory bar, 64-bit memory bar, i/o bar, unassigned
    assert_eq!(bar0_base(0xdd60_0000, 0), Some(0xdd60_0000));
    assert_eq!(bar0_base(0x0000_0004 | 0x8000_0000, 0x7e), Some(0x7e_8000_0000));
    assert_eq!(bar0_base(0xd001, 0), None);
    assert_eq!(bar0_base(0, 0), None);
}

#[test]
fn finds_the_legacy_support_capability() {
    // xECP = 0x100 dwords -> 0x400; cap at 0x400 is "supported protocol" (2) pointing 4 dwords on,
    // cap at 0x410 is legacy support (1) with no next
    let regs: HashMap<u64, u32> = [(0x400, 0x0000_0402), (0x410, 0x0001_0001)].into_iter().collect();
    let r = |o: u64| *regs.get(&o).unwrap_or(&0);
    let hcc1 = 0x0100_0000;
    assert_eq!(find_ext_cap(hcc1, CAP_LEGACY, r), Some(0x410));
    assert_eq!(find_ext_cap(hcc1, 2, r), Some(0x400));
    assert_eq!(find_ext_cap(hcc1, 10, r), None);
    assert_eq!(find_ext_cap(0, CAP_LEGACY, r), None);
}

#[test]
fn quiets_every_smi() {
    let v = LEGCTL_SMI_ENABLES | 0x0001_0000; // enables on, an RO status bit set
    let q = legctl_quiet(v);
    assert_eq!(q & LEGCTL_SMI_ENABLES, 0);
    assert_eq!(q & LEGCTL_SMI_STATUS, LEGCTL_SMI_STATUS);
    assert_eq!(q & 0x0001_0000, 0x0001_0000);
}
