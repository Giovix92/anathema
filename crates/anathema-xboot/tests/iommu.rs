use anathema_xboot::iommu::*;

fn ivhd(ty: u8, len: u16, base: u64) -> Vec<u8> {
    let mut b = vec![0u8; len as usize];
    b[0] = ty;
    b[1] = 0xb0;
    b[2..4].copy_from_slice(&len.to_le_bytes());
    b[4..6].copy_from_slice(&0x0002u16.to_le_bytes()); // iommu at 00:00.2
    b[6..8].copy_from_slice(&0x40u16.to_le_bytes());
    b[8..16].copy_from_slice(&base.to_le_bytes());
    b
}

/// The TUF A15's layout: one IOMMU described by IVHD types 0x10, 0x11 and 0x40, pre-boot DMA protection set.
#[test]
fn finds_one_iommu_behind_three_ivhds() {
    let mut t = vec![0u8; 48];
    t[..4].copy_from_slice(b"IVRS");
    t[36..40].copy_from_slice(&0x0020_3043u32.to_le_bytes());
    for (ty, len) in [(0x10, 72), (0x11, 88), (0x40, 212)] {
        t.extend(ivhd(ty, len, 0xfd40_0000));
    }
    let n = t.len() as u32;
    t[4..8].copy_from_slice(&n.to_le_bytes());
    let (ivinfo, bases) = parse_ivrs(&t);
    assert_eq!(ivinfo, 0x0020_3043);
    assert!(preboot_dma_protection(ivinfo));
    assert_eq!(bases, vec![0xfd40_0000]);
}

#[test]
fn ignores_other_tables_and_bad_lengths() {
    assert_eq!(parse_ivrs(b"APIC"), (0, vec![]));
    let mut t = vec![0u8; 48];
    t[..4].copy_from_slice(b"IVRS");
    t.extend(ivhd(0x10, 72, 0xfd40_0000));
    t[50..52].copy_from_slice(&0xffffu16.to_le_bytes()); // block claims to run past the table
    let n = t.len() as u32;
    t[4..8].copy_from_slice(&n.to_le_bytes());
    assert!(parse_ivrs(&t).1.is_empty());
    assert!(!preboot_dma_protection(0x0020_3041));
}
