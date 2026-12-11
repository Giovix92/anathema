//! anathema-iommuoff: an OpenCore driver that turns off an AMD IOMMU the firmware left on, once ExitBootServices returns.
//!
//! The same step anathema-xboot does after its own exit (see iommu.rs), for sticks that boot macOS with OpenCore.
//! Firmware with pre-boot DMA protection (the ASUS TUF A15) hands the IOMMU over enabled; macOS has no AMD IOMMU
//! driver, its MSIs never arrive, and NVMe and xHCI never finish starting (Recovery stays at about 5 %).
//! It wraps gBS->ExitBootServices and acts only after a successful exit: an exit-event callback ran before the
//! firmware's own IOMMU exit handler, which then waited on the disabled unit and the boot stopped at EXITBS:START.
//! Linked as a boot-service driver so the image, and the wrapper in it, stays loaded after its entry returns.

#![cfg_attr(target_os = "uefi", no_std)]
#![cfg_attr(target_os = "uefi", no_main)]

#[cfg(target_os = "uefi")]
extern crate alloc;

#[cfg(not(target_os = "uefi"))]
fn main() {}

#[cfg(target_os = "uefi")]
mod driver {
    use anathema_xboot::iommu::{parse_ivrs, CONTROL, CONTROL_IOMMU_EN};
    use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use uefi::prelude::*;
    use uefi::println;
    use uefi_raw::{Handle, Status as RawStatus};

    type ExitFn = unsafe extern "efiapi" fn(Handle, usize) -> RawStatus;
    static ORIG_EXIT: AtomicUsize = AtomicUsize::new(0);

    const MAX: usize = 8;
    static BASES: [AtomicU64; MAX] = [const { AtomicU64::new(0) }; MAX];
    static COUNT: AtomicUsize = AtomicUsize::new(0);

    unsafe fn table(at: u64) -> &'static [u8] {
        let len = unsafe { core::ptr::read_unaligned((at + 4) as *const u32) } as usize;
        unsafe { core::slice::from_raw_parts(at as *const u8, len.min(0x40_0000)) }
    }

    /// The IVRS table, found through the ACPI 2.0 RSDP in the system table's configuration tables.
    fn ivrs() -> Option<&'static [u8]> {
        let st = uefi::table::system_table_raw()?;
        const ACPI20: [u8; 16] = [0x71, 0xe8, 0x68, 0x88, 0xf1, 0xe4, 0xd3, 0x11, 0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81];
        unsafe {
            let src = st.as_ptr() as *const u8;
            let n = core::ptr::read_unaligned(src.add(104) as *const u64) as usize;
            let cfg = core::ptr::read_unaligned(src.add(112) as *const u64) as *const u8;
            let mut rsdp = 0u64;
            for i in 0..n.min(64) {
                let e = cfg.add(i * 24);
                if core::slice::from_raw_parts(e, 16) == ACPI20 {
                    rsdp = core::ptr::read_unaligned(e.add(16) as *const u64);
                }
            }
            if rsdp == 0 || *((rsdp + 15) as *const u8) < 2 {
                return None;
            }
            let xsdt = table(core::ptr::read_unaligned((rsdp + 24) as *const u64));
            xsdt.get(36..)?
                .chunks_exact(8)
                .map(|e| table(u64::from_le_bytes(e.try_into().unwrap())))
                .find(|t| t.len() >= 4 && &t[..4] == b"IVRS")
        }
    }

    unsafe extern "efiapi" fn exit_then_off(image: Handle, map_key: usize) -> RawStatus {
        let orig: ExitFn = unsafe { core::mem::transmute(ORIG_EXIT.load(Ordering::Relaxed)) };
        let st = unsafe { orig(image, map_key) };
        if st == RawStatus::SUCCESS {
            for b in BASES.iter().take(COUNT.load(Ordering::Relaxed)) {
                let p = (b.load(Ordering::Relaxed) + CONTROL) as *mut u64;
                unsafe { core::ptr::write_volatile(p, core::ptr::read_volatile(p) & !CONTROL_IOMMU_EN) };
            }
        }
        st
    }

    /// CRC-32 (IEEE, as UEFI table headers use) of `d`.
    fn crc32(d: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in d {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
            }
        }
        !c
    }

    /// Points gBS->ExitBootServices at the wrapper and fixes the table's CRC.
    unsafe fn hook_exit() -> bool {
        let Some(st) = uefi::table::system_table_raw() else { return false };
        let bs = unsafe { st.as_ref().boot_services };
        if bs.is_null() {
            return false;
        }
        unsafe {
            ORIG_EXIT.store((*bs).exit_boot_services as usize, Ordering::Relaxed);
            (*bs).exit_boot_services = exit_then_off;
            (*bs).header.crc = 0;
            let len = (*bs).header.size as usize;
            (*bs).header.crc = crc32(core::slice::from_raw_parts(bs as *const u8, len));
        }
        true
    }

    pub fn run() -> Status {
        let Some(t) = ivrs() else {
            println!("anathema-iommuoff: no IVRS table, nothing to do");
            return Status::SUCCESS;
        };
        let (ivinfo, bases) = parse_ivrs(t);
        let mut n = 0;
        for &b in bases.iter().take(MAX) {
            let ctl = unsafe { core::ptr::read_volatile((b + CONTROL) as *const u64) };
            println!("anathema-iommuoff: iommu at {:#x}, control {:#x}, ivinfo {:#x}; off at exit", b, ctl, ivinfo);
            BASES[n].store(b, Ordering::Relaxed);
            n += 1;
        }
        COUNT.store(n, Ordering::Relaxed);
        if n == 0 {
            return Status::SUCCESS;
        }
        if unsafe { hook_exit() } {
            Status::SUCCESS
        } else {
            println!("anathema-iommuoff: no boot services table, iommu left on");
            Status::UNSUPPORTED
        }
    }
}

#[cfg(target_os = "uefi")]
#[uefi::prelude::entry]
fn main() -> uefi::Status {
    driver::run()
}
