//! anathema-iommuoff: an OpenCore driver that turns off an AMD IOMMU the firmware left on, at ExitBootServices.
//!
//! The same step anathema-xboot does after its own exit (see iommu.rs), for sticks that boot macOS with OpenCore.
//! Firmware with pre-boot DMA protection (the ASUS TUF A15) hands the IOMMU over enabled; macOS has no AMD IOMMU
//! driver, its MSIs never arrive, and NVMe and xHCI never finish starting (Recovery stays at about 5 %).
//! Linked as a boot-service driver so the image, and the exit callback in it, stays loaded after its entry returns.

#![cfg_attr(target_os = "uefi", no_std)]
#![cfg_attr(target_os = "uefi", no_main)]

#[cfg(target_os = "uefi")]
extern crate alloc;

#[cfg(not(target_os = "uefi"))]
fn main() {}

#[cfg(target_os = "uefi")]
mod driver {
    use anathema_xboot::iommu::{parse_ivrs, CONTROL, CONTROL_IOMMU_EN};
    use core::ffi::c_void;
    use core::ptr::NonNull;
    use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use uefi::boot::{self, EventType, Tpl};
    use uefi::prelude::*;
    use uefi::println;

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

    unsafe extern "efiapi" fn on_exit(_e: uefi::Event, _ctx: Option<NonNull<c_void>>) {
        for b in BASES.iter().take(COUNT.load(Ordering::Relaxed)) {
            let p = (b.load(Ordering::Relaxed) + CONTROL) as *mut u64;
            unsafe { core::ptr::write_volatile(p, core::ptr::read_volatile(p) & !CONTROL_IOMMU_EN) };
        }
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
        match unsafe { boot::create_event(EventType::SIGNAL_EXIT_BOOT_SERVICES, Tpl::NOTIFY, Some(on_exit), None) } {
            Ok(_) => Status::SUCCESS,
            Err(e) => {
                println!("anathema-iommuoff: exit event failed: {:?}", e.status());
                e.status()
            }
        }
    }
}

#[cfg(target_os = "uefi")]
#[uefi::prelude::entry]
fn main() -> uefi::Status {
    driver::run()
}
