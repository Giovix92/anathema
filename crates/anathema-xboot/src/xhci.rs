//! xHCI ownership handoff before macOS starts (what OpenCore's ReleaseUsbOwnership quirk does).
//!
//! Firmware with legacy USB support (AMI on the ASUS TUF A15, for one) keeps the "BIOS owned" bit of each
//! controller's USB Legacy Support capability set and routes USB events to SMM. AppleUSBXHCIPCI::start then
//! never returns on those controllers: no ports appear, nothing enumerates, and the kernel waits for its root
//! device forever. Setting "OS owned", waiting for the firmware to drop "BIOS owned" and turning the USB SMIs
//! off hands the controllers over the way the xHCI spec (section 4.22.1) describes.

use alloc::vec::Vec;

/// PCI class code of an xHCI controller (serial bus / USB / xHCI), as in the class register's top 24 bits.
pub const XHCI_CLASS: u32 = 0x0c_03_30;
/// Extended capability id of USB Legacy Support.
pub const CAP_LEGACY: u8 = 1;
pub const LEGSUP_BIOS_OWNED: u32 = 1 << 16;
pub const LEGSUP_OS_OWNED: u32 = 1 << 24;
/// USBLEGCTLSTS: SMI enables (USB SMI, host system error, OS ownership change, PCI command, BAR) ...
pub const LEGCTL_SMI_ENABLES: u32 = (1 << 0) | (1 << 4) | (1 << 13) | (1 << 14) | (1 << 15);
/// ... and the write-1-to-clear status bits for the last three.
pub const LEGCTL_SMI_STATUS: u32 = (1 << 29) | (1 << 30) | (1 << 31);

/// One MCFG allocation: ECAM base, segment, first and last bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ecam {
    pub base: u64,
    pub segment: u16,
    pub bus_start: u8,
    pub bus_end: u8,
}

/// The allocations of an ACPI MCFG table (header 36 bytes, 8 reserved, then 16-byte entries).
pub fn parse_mcfg(t: &[u8]) -> Vec<Ecam> {
    if t.len() < 44 || &t[..4] != b"MCFG" {
        return Vec::new();
    }
    let len = (u32::from_le_bytes(t[4..8].try_into().unwrap()) as usize).min(t.len());
    t[44..len]
        .chunks_exact(16)
        .map(|e| Ecam {
            base: u64::from_le_bytes(e[0..8].try_into().unwrap()),
            segment: u16::from_le_bytes(e[8..10].try_into().unwrap()),
            bus_start: e[10],
            bus_end: e[11],
        })
        .collect()
}

/// Config-space offset of a function inside an ECAM window.
pub fn ecam_offset(bus: u8, dev: u8, func: u8) -> u64 {
    ((bus as u64) << 20) | ((dev as u64 & 0x1f) << 15) | ((func as u64 & 7) << 12)
}

/// The MMIO base in BAR0 (and BAR1 for a 64-bit BAR), or None for an I/O or unassigned BAR.
pub fn bar0_base(bar0: u32, bar1: u32) -> Option<u64> {
    if bar0 & 1 != 0 {
        return None;
    }
    let lo = (bar0 & !0xf) as u64;
    let base = if (bar0 >> 1) & 3 == 2 { lo | ((bar1 as u64) << 32) } else { lo };
    (base != 0).then_some(base)
}

/// Walks the extended capability list (HCCPARAMS1.xECP, in dwords from the MMIO base) and returns the
/// MMIO offset of the capability with `id`. `read32` reads a dword at an MMIO offset.
pub fn find_ext_cap(hccparams1: u32, id: u8, read32: impl Fn(u64) -> u32) -> Option<u64> {
    let mut off = ((hccparams1 >> 16) as u64) << 2;
    for _ in 0..64 {
        if off == 0 {
            return None;
        }
        let v = read32(off);
        if v as u8 == id {
            return Some(off);
        }
        let next = ((v >> 8) & 0xff) as u64;
        if next == 0 {
            return None;
        }
        off += next << 2;
    }
    None
}

/// USBLEGCTLSTS with every SMI turned off and its pending status bits cleared.
pub fn legctl_quiet(v: u32) -> u32 {
    (v & !LEGCTL_SMI_ENABLES) | LEGCTL_SMI_STATUS
}
