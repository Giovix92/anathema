//! Shrinking a GPU's resizable BARs before macOS starts (what OpenCore's ResizeAppleGpuBars quirk does).
//!
//! With the TUF A15 in Ultimate (dGPU only) mode the firmware gives the RTX 4050 a BAR1 of several GB, and the boot
//! screen lives in it. IOPCIFamily's configurator misreads a 64-bit BAR that size (it skips 0x14 and takes the high
//! dword at 0x18 for a 16-byte BAR), re-lays out the bridge without the screen's window and never moves the console:
//! the kernel and Recovery keep running behind a screen frozen at "PCI configuration". At 256 MB the BAR is one it
//! reads correctly, and NullMoth's driver grows BAR1 again itself when it needs to.

/// PCI Express extended capability id of Resizable BAR.
pub const CAP_REBAR: u16 = 0x15;
/// The size we shrink to, as the capability encodes it (2^n MB): 256 MB.
pub const TARGET_SIZE: u8 = 8;

/// Walks the PCI Express extended capability list (from config offset 0x100) and returns the config offset of the
/// capability with `id`. `read32` reads a dword of the function's config space.
pub fn find_pcie_ext_cap(id: u16, read32: impl Fn(u16) -> u32) -> Option<u16> {
    let mut off = 0x100u16;
    for _ in 0..64 {
        let h = read32(off);
        if h == 0 || h == 0xffff_ffff {
            return None;
        }
        if h as u16 == id {
            return Some(off);
        }
        let next = (h >> 20) as u16 & 0xffc;
        if next < 0x100 {
            return None;
        }
        off = next;
    }
    None
}

/// The size (2^n MB) to set on a BAR now at `current` whose capability register is `cap`: the largest supported size
/// not above `target`, or the smallest supported one when none is. None when that would not make the BAR smaller.
pub fn pick_size(cap: u32, current: u8, target: u8) -> Option<u8> {
    let supported = |n: u8| n < 28 && cap & (1 << (n + 4)) != 0;
    let size = (0..=target).rev().find(|&n| supported(n)).or_else(|| (0..28).find(|&n| supported(n)))?;
    (size < current).then_some(size)
}

/// A Resizable BAR control register with its size field (bits 13:8) set to `size`.
pub fn with_size(ctl: u32, size: u8) -> u32 {
    (ctl & !(0x3f << 8)) | ((size as u32 & 0x3f) << 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_to_rebar() {
        // 0x100: AER (id 1) -> 0x148: id 0xb -> 0x250: Resizable BAR
        let cfg = |o: u16| match o {
            0x100 => 0x1481_0001,
            0x148 => 0x2501_000b,
            0x250 => 0x0001_0015,
            _ => 0,
        };
        assert_eq!(find_pcie_ext_cap(CAP_REBAR, cfg), Some(0x250));
        assert_eq!(find_pcie_ext_cap(0x1e, cfg), None);
        assert_eq!(find_pcie_ext_cap(CAP_REBAR, |_| 0xffff_ffff), None);
    }

    #[test]
    fn shrinks_to_256mb() {
        // 64 MB .. 8 GB supported (bits 6+4 .. 13+4), now at 8 GB
        let cap = (6..=13).fold(0u32, |a, n| a | 1 << (n + 4));
        assert_eq!(pick_size(cap, 13, TARGET_SIZE), Some(8));
        // already 256 MB or smaller: nothing to do
        assert_eq!(pick_size(cap, 8, TARGET_SIZE), None);
        assert_eq!(pick_size(cap, 6, TARGET_SIZE), None);
        // only 512 MB and up supported: the smallest of those
        let big = (9..=13).fold(0u32, |a, n| a | 1 << (n + 4));
        assert_eq!(pick_size(big, 13, TARGET_SIZE), Some(9));
        assert_eq!(pick_size(0, 13, TARGET_SIZE), None);
    }

    #[test]
    fn size_field() {
        assert_eq!(with_size(0x0000_0d21, 8), 0x0000_0821);
    }
}
