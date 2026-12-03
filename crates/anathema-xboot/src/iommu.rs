//! AMD IOMMU left on by the firmware.
//!
//! Firmware with pre-boot DMA protection (IVRS IVinfo bit 1, as on the ASUS TUF A15) turns the AMD IOMMU on
//! during POST and may leave it on for the OS. macOS has no AMD IOMMU driver: with interrupt remapping active,
//! the MSIs it programs never reach a CPU, so NVMe reads and xHCI commands never complete (both disks stay
//! without partitions, AppleUSBXHCIPCI::start never returns). The loader turns the IOMMU off after exit, the
//! state the "IOMMU: Disabled" firmware setting gives.

use alloc::vec::Vec;

/// MMIO offset of the IOMMU control register (64-bit).
pub const CONTROL: u64 = 0x18;
/// IommuEn in the control register.
pub const CONTROL_IOMMU_EN: u64 = 1;
/// The other enables (interrupt remapping, event log, command buffer, ...) do nothing once IommuEn is clear,
/// so only IommuEn is cleared. MMIO offset of the status register (64-bit), logged as is.
pub const STATUS: u64 = 0x2020;

/// The IVinfo word and the MMIO bases of the IOMMUs an IVRS table describes (one per IOMMU: IVHD types 0x10,
/// 0x11 and 0x40 can all describe the same unit, so the bases are deduplicated).
pub fn parse_ivrs(t: &[u8]) -> (u32, Vec<u64>) {
    if t.len() < 48 || &t[..4] != b"IVRS" {
        return (0, Vec::new());
    }
    let ivinfo = u32::from_le_bytes(t[36..40].try_into().unwrap());
    let len = (u32::from_le_bytes(t[4..8].try_into().unwrap()) as usize).min(t.len());
    let mut bases = Vec::new();
    let mut o = 48;
    while o + 4 <= len {
        let ty = t[o];
        let blen = u16::from_le_bytes([t[o + 2], t[o + 3]]) as usize;
        if blen < 4 || o + blen > len {
            break;
        }
        if matches!(ty, 0x10 | 0x11 | 0x40) && blen >= 16 {
            let base = u64::from_le_bytes(t[o + 8..o + 16].try_into().unwrap());
            if base != 0 && !bases.contains(&base) {
                bases.push(base);
            }
        }
        o += blen;
    }
    (ivinfo, bases)
}

/// IVinfo bit 1: the firmware supports pre-boot DMA protection (it may hand the IOMMU over enabled).
pub fn preboot_dma_protection(ivinfo: u32) -> bool {
    ivinfo & 2 != 0
}
