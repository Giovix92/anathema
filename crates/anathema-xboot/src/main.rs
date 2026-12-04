#![cfg_attr(target_os = "uefi", no_std)]
#![cfg_attr(target_os = "uefi", no_main)]

#[cfg(target_os = "uefi")]
extern crate alloc;

#[cfg(target_os = "uefi")]
#[uefi::prelude::entry]
fn main() -> uefi::Status {
    uefi_app::run()
}

#[cfg(not(target_os = "uefi"))]
fn main() {}

#[cfg(target_os = "uefi")]
mod uefi_app {
    use alloc::string::String;
    use alloc::vec::Vec;
    use anathema_xboot::acpi::{
        append_table_to_xsdt, build_amd_cpu_ssdt, scan_aml_for_cpus, update_rsdp_xsdt,
    };
    use anathema_xboot::boot_data::{
        align_up, build_fake_system_table, finalize_boot_args_mmap, init_boot_args, pages,
        prepare_efi_memory_map, set_boot_args_video, tsc_ratio_from_delta, write_amfi_standin,
        write_identity_tables_and_gdt, write_runtime_stub, AMFI_GLOBAL_PA, DEFAULT_ARGS,
    };
    use anathema_xboot::dt::build_device_tree;
    use anathema_xboot::macho::{
        fake_kc, parse_kernel, parse_xkc_header, patch_prelink_text_segment, rd32, rd64, KBASE,
    };
    use anathema_xboot::patches::{
        apply_patch_in_buf, build_amd_cpuid_spoof_cave, patch_jmp_rel32, patch_pci_10bit_tags,
        patch_tsc_ratio_site, prepare_commpage_enter_blob, prepare_loadkexts_blob,
        relocate_marker_cave, Patch, PatchOutcome, AMD_BACK_PA, AMD_CAVE_PA, AMD_PATCHES,
        AMD_SITE_PA, CP2_PA, CPUID_FAMILY_PA, CPUID_MODEL_PA, CPUID_STEPPING_PA, CP_INIT_PA,
        CP_PA, CP_TEXT_INIT_PA, EARLY_VM_PATCHES, FIXED_LOCATOR_PA, KEXTD_BUSY_PATCHES, LOAD_INIT_PA, NECP_PATCHES, LOG_PA,
        MARKER_MAGIC, NOKEXT_PATCHES, TSC_RATIO_SITE_PA, VM_MAP_EXEC_PA, WORK_INTERVAL_PATCHES,
    };
    use core::arch::asm;
    use uefi::boot::{self, AllocateType, MemoryType};
    use uefi::fs::FileSystem;
    use uefi::mem::memory_map::MemoryMap;
    use uefi::prelude::*;
    use uefi::{cstr16, print, println};

    #[target_feature(enable = "rdrand")]
    unsafe fn rdrand64() -> u64 {
        let mut v = 0u64;
        for _ in 0..16 {
            if core::arch::x86_64::_rdrand64_step(&mut v) == 1 {
                return v;
            }
        }
        core::arch::x86_64::_rdtsc()
    }

    fn random_seed() -> [u8; 64] {
        let mut out = [0u8; 64];
        let mut x = unsafe { core::arch::x86_64::_rdtsc() } | 1;
        for i in 0..8 {
            let r = unsafe { rdrand64() };
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            out[i * 8..i * 8 + 8].copy_from_slice(&(r ^ x).to_le_bytes());
        }
        out
    }

    unsafe fn acpi_table(at: u64) -> &'static [u8] {
        let len = core::ptr::read_unaligned((at + 4) as *const u32) as usize;
        core::slice::from_raw_parts(at as *const u8, len.min(0x40_0000))
    }

    /// The XSDT's table entries, from the ACPI 2.0 root pointer in the system table.
    fn xsdt_tables() -> Vec<u64> {
        let Some(st) = uefi::table::system_table_raw() else { return Vec::new() };
        const ACPI20: [u8; 16] = [
            0x71, 0xe8, 0x68, 0x88, 0xf1, 0xe4, 0xd3, 0x11, 0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c,
            0x88, 0x81,
        ];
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
                return Vec::new();
            }
            let xsdt = acpi_table(core::ptr::read_unaligned((rsdp + 24) as *const u64));
            xsdt.get(36..).unwrap_or(&[]).chunks_exact(8).map(|e| u64::from_le_bytes(e.try_into().unwrap())).collect()
        }
    }

    /// Takes every xHCI controller from the firmware (USB Legacy Support handoff, SMIs off), like OpenCore's
    /// ReleaseUsbOwnership. Returns one line per controller for the screen and boot.log.
    fn release_xhci_ownership() -> String {
        use anathema_xboot::xhci_handoff::*;
        use core::fmt::Write;
        let mut out = String::new();
        let mut windows = Vec::new();
        for at in xsdt_tables() {
            let t = unsafe { acpi_table(at) };
            if t.len() >= 4 && &t[..4] == b"MCFG" {
                windows = parse_mcfg(t);
            }
        }
        if windows.is_empty() {
            return String::from("xhci: no MCFG table, ownership left alone\n");
        }
        let r32 = |a: u64| unsafe { core::ptr::read_volatile(a as *const u32) };
        let w8 = |a: u64, v: u8| unsafe { core::ptr::write_volatile(a as *mut u8, v) };
        let w32 = |a: u64, v: u32| unsafe { core::ptr::write_volatile(a as *mut u32, v) };
        for w in windows.iter().filter(|w| w.segment == 0) {
            for bus in w.bus_start..=w.bus_end {
                for dev in 0..32u8 {
                    for func in 0..8u8 {
                        let cfg = w.base + ecam_offset(bus, dev, func);
                        let id = r32(cfg);
                        if id & 0xffff == 0xffff {
                            if func == 0 {
                                break;
                            }
                            continue;
                        }
                        let multi = (r32(cfg + 0xc) >> 16) & 0x80 != 0;
                        if r32(cfg + 8) >> 8 == XHCI_CLASS {
                            let _ = write!(out, "xhci {:02x}:{:02x}.{} {:04x}:{:04x}: ", bus, dev, func, id & 0xffff, id >> 16);
                            let cmd = r32(cfg + 4) & 0xffff;
                            let base = bar0_base(r32(cfg + 0x10), r32(cfg + 0x14));
                            match base {
                                Some(b) if cmd & 2 != 0 => {
                                    let caplen = (r32(b) & 0xff) as u64;
                                    let hcc1 = r32(b + 0x10);
                                    match find_ext_cap(hcc1, CAP_LEGACY, |o| r32(b + o)) {
                                        Some(cap) => {
                                            let before = r32(b + cap);
                                            let mut how = "not bios owned";
                                            if before & LEGSUP_BIOS_OWNED != 0 {
                                                w8(b + cap + 3, 1);
                                                how = "forced";
                                                for ms in 0..1000u32 {
                                                    if r32(b + cap) & LEGSUP_BIOS_OWNED == 0 {
                                                        how = if ms == 0 { "released at once" } else { "released" };
                                                        break;
                                                    }
                                                    boot::stall(1000);
                                                }
                                                if how == "forced" {
                                                    w8(b + cap + 2, 0);
                                                }
                                            } else if before & LEGSUP_OS_OWNED == 0 {
                                                w8(b + cap + 3, 1);
                                            }
                                            let ctl = r32(b + cap + 4);
                                            w32(b + cap + 4, legctl_quiet(ctl));
                                            let _ = writeln!(
                                                out,
                                                "legsup {:#010x} -> {:#010x} ({}), legctl {:#010x} -> {:#010x}, usbcmd {:#x} usbsts {:#x}",
                                                before, r32(b + cap), how, ctl, r32(b + cap + 4), r32(b + caplen), r32(b + caplen + 4)
                                            );
                                        }
                                        None => {
                                            let _ = writeln!(out, "no legacy support capability, usbcmd {:#x} usbsts {:#x}", r32(b + caplen), r32(b + caplen + 4));
                                        }
                                    }
                                }
                                _ => {
                                    let _ = writeln!(out, "memory decoding off or no bar (cmd {:#x}), left alone", cmd);
                                }
                            }
                        }
                        if func == 0 && !multi {
                            break;
                        }
                    }
                }
            }
        }
        if out.is_empty() {
            out.push_str("xhci: no controllers found\n");
        }
        out
    }

    /// The AMD IOMMUs from the IVRS table, logged, and the MMIO bases to turn off after exit (none when kept).
    fn amd_iommus(keep: bool) -> (String, Vec<u64>) {
        use anathema_xboot::iommu::*;
        use core::fmt::Write;
        let mut note = String::new();
        let mut bases: Vec<u64> = Vec::new();
        for at in xsdt_tables() {
            let t = unsafe { acpi_table(at) };
            if t.len() >= 4 && &t[..4] == b"IVRS" {
                let (ivinfo, b) = parse_ivrs(t);
                let _ = writeln!(note, "iommu: ivinfo {:#x}, pre-boot dma protection {}", ivinfo, preboot_dma_protection(ivinfo));
                bases = b;
            }
        }
        for &b in &bases {
            let ctl = unsafe { core::ptr::read_volatile((b + CONTROL) as *const u64) };
            let sts = unsafe { core::ptr::read_volatile((b + STATUS) as *const u64) };
            let _ = writeln!(
                note,
                "iommu at {:#x}: control {:#x} (enabled {}), status {:#x}, {}",
                b,
                ctl,
                ctl & CONTROL_IOMMU_EN != 0,
                sts,
                if keep { "kept (\\anathema\\xkeepiommu)" } else { "turned off after exit" }
            );
        }
        if note.is_empty() {
            note.push_str("iommu: no IVRS table\n");
        }
        if keep {
            bases.clear();
        }
        (note, bases)
    }

    // b550/a520 firmware declares cpus only as ACPI0007 devices under \_SB.PLTF, macos needs Processor objects.
    // same fix as dortania's ssdt-cpur: add one ssdt with a Processor per thread, through a new xsdt.
    fn add_amd_cpu_ssdt(force: bool) {
        let Some(st) = uefi::table::system_table_raw() else { return };
        const ACPI20: [u8; 16] = [
            0x71, 0xe8, 0x68, 0x88, 0xf1, 0xe4, 0xd3, 0x11, 0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c,
            0x88, 0x81,
        ];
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
                println!("acpi: no 2.0 root pointer, cpu table not added");
                return;
            }
            let xsdt = acpi_table(core::ptr::read_unaligned((rsdp + 24) as *const u64));
            let mut has_processor = false;
            let mut threads = 0usize;
            for e in xsdt[36..].chunks_exact(8) {
                let at = u64::from_le_bytes(e.try_into().unwrap());
                let t = acpi_table(at);
                let mut aml: &[u8] = &[];
                if &t[..4] == b"SSDT" {
                    aml = t;
                } else if &t[..4] == b"FACP" && t.len() >= 148 {
                    let x = u64::from_le_bytes(t[140..148].try_into().unwrap());
                    let d = if x != 0 {
                        x
                    } else {
                        u32::from_le_bytes(t[40..44].try_into().unwrap()) as u64
                    };
                    aml = acpi_table(d);
                }
                let scan = scan_aml_for_cpus(aml);
                has_processor |= scan.has_processor;
                if scan.pltf_cpus > 0 {
                    threads = scan.pltf_cpus;
                }
            }
            if threads == 0 || (has_processor && !force) {
                println!(
                    "acpi: cpu table not needed (processor objects {}, pltf cpus {})",
                    has_processor, threads
                );
                return;
            }
            let ssdt = build_amd_cpu_ssdt(threads);
            let ssdt_off = align_up((xsdt.len() + 8) as u64, 64) as usize;
            let total = ssdt_off + ssdt.len();
            let Ok(mem) = boot::allocate_pages(
                AllocateType::MaxAddress(0xffff_ffff),
                MemoryType::ACPI_RECLAIM,
                pages(total as u64),
            ) else {
                println!("acpi: no memory for the cpu table");
                return;
            };
            let base = mem.as_ptr() as u64;
            let Some(nx) = append_table_to_xsdt(xsdt, base + ssdt_off as u64) else {
                return;
            };
            core::ptr::copy_nonoverlapping(nx.as_ptr(), base as *mut u8, nx.len());
            core::ptr::copy_nonoverlapping(
                ssdt.as_ptr(),
                (base as usize + ssdt_off) as *mut u8,
                ssdt.len(),
            );
            let rsdp_slice = core::slice::from_raw_parts_mut(rsdp as *mut u8, 36);
            let _ = update_rsdp_xsdt(rsdp_slice, base);
            let now = core::ptr::read_unaligned((rsdp + 24) as *const u64);
            println!(
                "acpi: added cpu table for {} threads at {:#x}, root pointer updated {}",
                threads,
                base,
                now == base
            );
        }
    }

    fn device_tree() -> Vec<u8> {
        let seed = random_seed();
        let (sa, sb) = unsafe { (rdrand64(), rdrand64()) };
        let mut sysid = [0u8; 16];
        sysid[..8].copy_from_slice(&sa.to_le_bytes());
        sysid[8..].copy_from_slice(&sb.to_le_bytes());
        let mut cfg_tables: Vec<([u8; 16], u64)> = Vec::new();
        if let Some(st) = uefi::table::system_table_raw() {
            unsafe {
                let src = st.as_ptr() as *const u8;
                let n = core::ptr::read_unaligned(src.add(104) as *const u64) as usize;
                let cfg = core::ptr::read_unaligned(src.add(112) as *const u64) as *const u8;
                for i in 0..n.min(64) {
                    let e = cfg.add(i * 24);
                    let mut g = [0u8; 16];
                    core::ptr::copy_nonoverlapping(e, g.as_mut_ptr(), 16);
                    let addr = core::ptr::read_unaligned(e.add(16) as *const u64);
                    cfg_tables.push((g, addr));
                }
            }
        }
        build_device_tree(&seed, &sysid, &cfg_tables)
    }

    static mut CP_STORE_VA: u64 = 0;
    static mut FB_BASE: u64 = 0;
    static mut FB_STRIDE: u64 = 0;
    static mut SBX_VA: u64 = 0;

    unsafe fn install_kc(blob: &[u8]) {
        let base_va = rd64(blob, 8);
        let total = rd64(blob, 16);
        let blen = rd64(blob, 56) as usize;
        let pa = base_va - KBASE;
        core::ptr::copy(blob.as_ptr().add(64), pa as *mut u8, blen);
        let hdr = core::slice::from_raw_parts_mut(0x20_0000u64 as *mut u8, 0x4000);
        let _ = patch_prelink_text_segment(
            hdr,
            base_va,
            ((blen as u64 + 0xfff) & !0xfff).max(total),
        );
        let rt_va = base_va + blen as u64 - 0x2000;
        write_runtime_stub(
            core::slice::from_raw_parts_mut((rt_va - KBASE) as *mut u8, 0x1000),
            rt_va,
        );
        CP_STORE_VA = rt_va + 0x800;
        // the last 8 KB of the plist reserve are unused and rwx: room for the stand-in sandbox policy's tables
        SBX_VA = base_va + rd64(blob, 24) + 0x80000 - 0x2000;
        let amfi_va = base_va + blen as u64 - 0x1000;
        write_amfi_standin(
            core::slice::from_raw_parts_mut((amfi_va - KBASE) as *mut u8, 0x1000),
            amfi_va,
        );
        core::ptr::copy_nonoverlapping(amfi_va.to_le_bytes().as_ptr(), AMFI_GLOBAL_PA as *mut u8, 8);
        com1("anathema-xboot: kext block installed\n");
    }

    // maps the commpage into every exec'd user task: the 27 intel kernel has no code that does it
    unsafe fn install_commpage_enter(blob: &[u8]) {
        let Some(code) = prepare_commpage_enter_blob(blob, CP_STORE_VA) else {
            com1("anathema-xboot: commpage enter stub not installed\n");
            return;
        };
        let want = [0x55u8, 0x48, 0x89, 0xe5, 0x41, 0x57];
        let site = core::slice::from_raw_parts_mut(VM_MAP_EXEC_PA as *mut u8, 6);
        if site[..want.len()] != want {
            com1("anathema-xboot: vm_map_exec bytes differ, commpage enter not installed\n");
            return;
        }
        core::ptr::copy_nonoverlapping(code.as_ptr(), CP2_PA as *mut u8, code.len());
        let _ = patch_jmp_rel32(site, &want, VM_MAP_EXEC_PA, CP2_PA, 6);
        com1("anathema-xboot: commpage enter hook installed\n");
        let want2 = [
            0x55u8, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x53, 0x48,
            0x83, 0xec, 0x38, 0x4c, 0x8b, 0x57, 0x18,
        ];
        let site2 = core::slice::from_raw_parts_mut(FIXED_LOCATOR_PA as *mut u8, want2.len());
        if patch_jmp_rel32(site2, &want2, FIXED_LOCATOR_PA, CP2_PA + 0x40, 6) {
            com1("anathema-xboot: commpage fixed locator hook installed\n");
        } else {
            com1("anathema-xboot: fixed locator bytes differ, hook not installed\n");
        }
    }

    // starts kexts that have no matching personality (tmpfs, the fs compression types) by calling the kernel's own
    // OSKext::loadKextWithIdentifier right before launchd starts. code lives in the spare part of the kext block.
    unsafe fn install_loadkexts(blob: &[u8]) {
        let Some(buf) = prepare_loadkexts_blob(blob, CP_STORE_VA, SBX_VA) else {
            com1("anathema-xboot: loadkexts stub not installed\n");
            return;
        };
        let want = [0x55u8, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56];
        let site = core::slice::from_raw_parts_mut(LOAD_INIT_PA as *mut u8, want.len());
        if site[..want.len()] != want {
            com1("anathema-xboot: load_init_program bytes differ, loadkexts not installed\n");
            return;
        }
        let dst_va = CP_STORE_VA - 0x800 + 0x900;
        core::ptr::write_bytes(SBX_VA.wrapping_sub(KBASE) as *mut u8, 0, 0x2000);
        core::ptr::copy_nonoverlapping(buf.as_ptr(), dst_va.wrapping_sub(KBASE) as *mut u8, buf.len());
        let _ = patch_jmp_rel32(site, &want, KBASE + LOAD_INIT_PA, dst_va, 6);
        com1("anathema-xboot: loadkexts hook installed\n");
    }

    // early-boot progress markers: tiny kernel hooks paint colored bands on the framebuffer, so a photo shows how far
    // the kernel got on hardware without a serial port (see tools/mkmark.py for the blob format)
    unsafe fn install_markers(blob: &[u8]) {
        if FB_BASE == 0 || blob.len() < 8 || rd32(blob, 0) != MARKER_MAGIC {
            return;
        }
        let count = rd32(blob, 4) as usize;
        let mut o = 8usize;
        let stride = FB_STRIDE;
        for _ in 0..count {
            if o + 27 > blob.len() {
                return;
            }
            let site = rd64(blob, o);
            let slen = blob[o + 8] as usize;
            let mut expect = [0u8; 8];
            expect.copy_from_slice(&blob[o + 9..o + 17]);
            let cave = rd64(blob, o + 17);
            let clen = u16::from_le_bytes([blob[o + 25], blob[o + 26]]) as usize;
            o += 27;
            if o + clen > blob.len() {
                return;
            }
            let Some(buf) = relocate_marker_cave(&blob[o..o + clen], FB_BASE, stride, LOG_PA) else {
                return;
            };
            o += clen;
            let sp = core::slice::from_raw_parts_mut(site as *mut u8, slen.max(5));
            let cmp_len = slen.min(8);
            if sp[..cmp_len] != expect[..cmp_len] {
                com1(&alloc::format!("xmark: skipped site {:#x} (bytes differ)\n", site));
                continue;
            }
            core::ptr::copy_nonoverlapping(buf.as_ptr(), cave as *mut u8, buf.len());
            let _ = patch_jmp_rel32(sp, &expect[..cmp_len], site, cave, slen);
        }
        com1("anathema-xboot: early markers installed\n");
    }

    unsafe fn paint_band(row: u64, color: u32) {
        if FB_BASE == 0 {
            return;
        }
        let p = (FB_BASE + row * FB_STRIDE * 4) as *mut u32;
        for i in 0..(6 * FB_STRIDE) {
            *p.add(i as usize) = color;
        }
    }

    unsafe fn install_commpage(blob: &[u8]) {
        let n = blob.len().min(0x400);
        core::ptr::copy_nonoverlapping(blob.as_ptr(), CP_PA as *mut u8, n);
        let sites = [(CP_INIT_PA, CP_PA), (CP_TEXT_INIT_PA, CP_PA + 0x100)];
        let want = [0x55u8, 0x48, 0x89, 0xe5, 0x83];
        for (site, target) in sites {
            let hook = core::slice::from_raw_parts_mut(site as *mut u8, want.len());
            if patch_jmp_rel32(hook, &want, site, target, 5) {
                com1("anathema-xboot: commpage map stub installed\n");
            } else {
                com1("anathema-xboot: commpage site bytes differ, not patched\n");
            }
        }
    }

    unsafe fn install_amd_cpuid_spoof() {
        let site = core::slice::from_raw_parts_mut(AMD_SITE_PA as *mut u8, 7);
        let cave = core::slice::from_raw_parts_mut(AMD_CAVE_PA as *mut u8, 26);
        if build_amd_cpuid_spoof_cave(
            site,
            cave,
            AMD_CAVE_PA,
            AMD_SITE_PA,
            AMD_BACK_PA,
            CPUID_FAMILY_PA,
            CPUID_MODEL_PA,
            CPUID_STEPPING_PA,
        ) {
            com1("anathema-xboot: amd cpuid spoofed to haswell\n");
        } else {
            com1("anathema-xboot: amd cpuid site bytes differ, not patched\n");
        }
    }

    fn fake_system_table(at: u64, rt_va: u64) -> Vec<u8> {
        if let Some(st) = uefi::table::system_table_raw() {
            let src = st.as_ptr() as *const u8;
            unsafe {
                let hs = core::ptr::read_unaligned(src.add(12) as *const u32) as usize;
                let n = core::ptr::read_unaligned(src.add(104) as *const u64) as usize;
                let cfg = core::ptr::read_unaligned(src.add(112) as *const u64) as *const u8;
                let src_slice = core::slice::from_raw_parts(src, hs.max(120).min(0x100));
                let cfg_bytes = (n * 24).min(0x800);
                let cfg_slice = if cfg_bytes > 0 && !cfg.is_null() {
                    core::slice::from_raw_parts(cfg, cfg_bytes)
                } else {
                    &[]
                };
                return build_fake_system_table(src_slice, cfg_slice, at, rt_va);
            }
        }
        alloc::vec![0u8; 0x2000]
    }

    fn com1_byte(b: u8) {
        unsafe {
            loop {
                let status: u8;
                asm!("in al, dx", out("al") status, in("dx") 0x3fdu16, options(nomem, nostack));
                if status & 0x20 != 0 {
                    break;
                }
            }
            asm!("out dx, al", in("dx") 0x3f8u16, in("al") b, options(nomem, nostack));
        }
    }

    fn com1(s: &str) {
        for b in s.bytes() {
            if b == b'\n' {
                com1_byte(b'\r');
            }
            com1_byte(b);
        }
    }

    core::arch::global_asm!(
        ".global anx_tramp_start",
        ".global anx_tramp_end",
        "anx_tramp_start:",
        "cli",
        "mov cr3, rdx",
        "lgdt [rcx]",
        "lea rax, [rip + 2f]",
        "push 0x08",
        "push rax",
        "retfq",
        ".code32",
        "2:",
        "mov ax, 0x10",
        "mov ds, ax",
        "mov es, ax",
        "mov ss, ax",
        "mov fs, ax",
        "mov gs, ax",
        "mov eax, cr0",
        "and eax, 0x7fffffff",
        "mov cr0, eax",
        "mov ecx, 0xC0000080",
        "rdmsr",
        "and eax, 0xfffffeff",
        "wrmsr",
        "mov eax, cr4",
        "and eax, 0xffffffdf",
        "mov cr4, eax",
        "mov eax, edi",
        "jmp esi",
        ".code64",
        "anx_tramp_end:",
    );

    unsafe extern "C" {
        static anx_tramp_start: u8;
        static anx_tramp_end: u8;
    }

    static mut TRAMP: *mut u8 = core::ptr::null_mut();

    unsafe fn handoff(pml4: u64, gdtr: u64, entry: u32, bootargs: u32) -> ! {
        let f: extern "sysv64" fn(u64, u64, u64, u64) -> ! = core::mem::transmute(TRAMP);
        f(bootargs as u64, entry as u64, pml4, gdtr)
    }

    fn fail(msg: &str) -> Status {
        println!("anathema-xboot: {}", msg);
        com1("anathema-xboot: ");
        com1(msg);
        com1("\n");
        boot::stall(10_000_000);
        Status::LOAD_ERROR
    }

    pub(super) fn run() -> Status {
        let _ = boot::set_watchdog_timer(0, 0x10000, None);
        println!("anathema-xboot: native x86_64 macOS kernel loader");
        let mut prev_trail = String::new();
        unsafe {
            let mut v: u8;
            asm!("out dx, al", in("dx") 0x70u16, in("al") 1u8, options(nomem, nostack));
            asm!("in al, dx", out("al") v, in("dx") 0x71u16, options(nomem, nostack));
            asm!("out dx, al", in("dx") 0x70u16, in("al") 1u8, options(nomem, nostack));
            asm!("out dx, al", in("dx") 0x71u16, in("al") 0u8, options(nomem, nostack));
            if v == 0 {
                println!("previous boot trail: none");
            } else {
                println!("previous boot trail: last marker {}", v);
                prev_trail = alloc::format!("last marker {}", v);
            }
        }
        com1("anathema-xboot: start\n");

        let fs_proto = match boot::get_image_file_system(boot::image_handle()) {
            Ok(p) => p,
            Err(_) => return fail("cannot open the boot file system"),
        };
        let mut fs = FileSystem::new(fs_proto);
        let kernel_file: Vec<u8> = match fs.read(cstr16!("\\anathema\\xkernel")) {
            Ok(d) => d,
            Err(_) => return fail("cannot read \\anathema\\xkernel"),
        };
        let args: String = match fs.read(cstr16!("\\anathema\\xargs.txt")) {
            Ok(d) => String::from_utf8_lossy(&d).trim().into(),
            Err(_) => String::from(DEFAULT_ARGS),
        };
        let want_tsc_patch = fs.read(cstr16!("\\anathema\\xpatch-tsc")).is_ok();
        // "AuthenticAMD": the intel kernel needs its cpu identification patched on amd processors
        let is_amd = {
            let r = core::arch::x86_64::__cpuid(0);
            r.ebx == 0x6874_7541 && r.edx == 0x6974_6e65 && r.ecx == 0x444d_4163
        };
        let want_amd_patch = is_amd
            || fs.read(cstr16!("\\anathema\\xpatch-amd")).is_ok()
            || fs.read(cstr16!("\\anathema\\xpatch-spoof")).is_ok();
        if is_amd {
            println!("amd cpu detected: applying the amd patches");
        }
        // tsc speed in units of the 100 MHz bus, measured against the firmware timer: the kernel's tsc_init
        // reads it from MSR_PLATFORM_INFO, which qemu leaves at zero and amd cpus don't have
        let tsc_ratio: u32 = if want_tsc_patch || want_amd_patch || true {
            let t0 = unsafe { core::arch::x86_64::_rdtsc() };
            boot::stall(100_000);
            let t1 = unsafe { core::arch::x86_64::_rdtsc() };
            let r = tsc_ratio_from_delta(t1 - t0);
            println!("tsc: about {} MHz, ratio {}", (t1 - t0) / 100_000, r);
            r
        } else {
            0
        };
        let mut kext_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xkc.bin")).unwrap_or_default();
        if want_amd_patch {
            // iopcifamily probeBusGated: never turn on pcie 10-bit tags, amd_vanilla needs this on b550/x570
            let hits = patch_pci_10bit_tags(&mut kext_blob);
            if hits == 1 {
                println!("amd: pci 10-bit tags disabled");
            } else {
                println!("amd: pci 10-bit tag site found {} times, not patched", hits);
            }
        }
        let xkc = parse_xkc_header(&kext_blob);
        let have_kext = xkc.is_some();
        let cp_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xcp.bin")).unwrap_or_default();
        let cp2_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xcp2.bin")).unwrap_or_default();
        let cp3_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xcp3.bin")).unwrap_or_default();
        let mark_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xmark.bin")).unwrap_or_default();
        let kern = match parse_kernel(&kernel_file) {
            Ok(k) => k,
            Err(e) => return fail(e),
        };
        println!(
            "kernel: {} segments, entry {:#x}, image end {:#x}",
            kern.segs.len(),
            kern.entry_pa,
            kern.end_pa
        );

        let base = align_up(kern.end_pa, 4096);
        if want_amd_patch {
            add_amd_cpu_ssdt(fs.read(cstr16!("\\anathema\\xacpiforce")).is_ok());
        }
        let dt = device_tree();
        let boot_args_pa = base;
        let dt_pa = base + 0x1000;
        let mmap_pa = align_up(dt_pa + dt.len() as u64, 0x1000);
        let mmap_cap = 0x10000u64;
        let kc_pa = mmap_pa + mmap_cap;
        let (kc_plist_va, kc_plist_len) = match xkc {
            Some(ref h) => (h.base_va + h.plist_off, h.plist_len),
            None => (0, 0),
        };
        let kc = fake_kc(kc_plist_va, kc_plist_len);
        let est_pa = kc_pa + 0x1000;
        let rt_va = match xkc {
            Some(ref h) => h.base_va + h.blob_len - 0x2000,
            None => 0,
        };
        let est = fake_system_table(est_pa, rt_va);
        let final_end = kc_pa + 0x3000;
        let ksize_end = match xkc {
            Some(ref h) => final_end.max(h.base_va - KBASE + h.blob_len),
            None => final_end,
        };
        let kaddr = 0x100000u64;
        println!(
            "boot data: args {:#x}, tree {:#x} ({} bytes), map {:#x}, end {:#x}",
            boot_args_pa,
            dt_pa,
            dt.len(),
            mmap_pa,
            final_end
        );

        let src_lo = kernel_file.as_ptr() as u64;
        let src_hi = src_lo + kernel_file.len() as u64;
        if src_lo < ksize_end && src_hi > kaddr {
            return fail("the kernel file buffer overlaps the load area");
        }
        if have_kext {
            let k_lo = kext_blob.as_ptr() as u64;
            let k_hi = k_lo + kext_blob.len() as u64;
            if k_lo < ksize_end && k_hi > kaddr {
                return fail("the kext buffer overlaps the load area");
            }
        }

        // identity map of the first 4 GB with 2 MB pages, plus a small GDT, both below 4 GB
        let table_ptr = match boot::allocate_pages(
            AllocateType::MaxAddress(0xffff_ffff),
            MemoryType::LOADER_DATA,
            7,
        ) {
            Ok(p) => p.as_ptr(),
            Err(_) => return fail("cannot allocate page tables"),
        };
        let tables = table_ptr as u64;
        unsafe {
            let start = core::ptr::addr_of!(anx_tramp_start) as usize;
            let end = core::ptr::addr_of!(anx_tramp_end) as usize;
            match boot::allocate_pages(
                AllocateType::MaxAddress(0xffff_ffff),
                MemoryType::LOADER_CODE,
                1,
            ) {
                Ok(pg) => {
                    TRAMP = pg.as_ptr();
                    core::ptr::copy_nonoverlapping(start as *const u8, TRAMP, end - start);
                }
                Err(_) => return fail("no low page for the handoff code"),
            }
            println!("image code at {:#x}, handoff code at {:#x}", start, TRAMP as usize);
        }
        if tables < ksize_end {
            return fail("page tables landed inside the load area");
        }
        unsafe {
            write_identity_tables_and_gdt(core::slice::from_raw_parts_mut(table_ptr, 7 * 4096), tables);
        }
        let pml4_pa = tables;
        let gdtr_pa = tables + 6 * 4096 + 0x40;

        // boot_args staged in memory, patched with the memory map after boot services end
        let mut ba = init_boot_args(
            &args,
            dt_pa,
            dt.len() as u32,
            kaddr,
            (ksize_end - kaddr) as u32,
            KBASE + kc_pa,
            est_pa,
        );

        let mut fb_note = String::from("framebuffer: no graphics output protocol found");
        // uefi framebuffer -> boot_args.Video so the kernel's console draws on the real screen
        if let Ok(h) = boot::get_handle_for_protocol::<uefi::proto::console::gop::GraphicsOutput>()
        {
            let params = boot::OpenProtocolParams {
                handle: h,
                agent: boot::image_handle(),
                controller: None,
            };
            if let Ok(mut gop) = unsafe {
                boot::open_protocol::<uefi::proto::console::gop::GraphicsOutput>(
                    params,
                    boot::OpenProtocolAttributes::GetProtocol,
                )
            } {
                let info = gop.current_mode_info();
                let (w, hgt) = info.resolution();
                let stride = info.stride();
                let fb = gop.frame_buffer().as_mut_ptr() as u64;
                if set_boot_args_video(
                    &mut ba,
                    fb,
                    stride as u32,
                    w as u32,
                    hgt as u32,
                    args.split_whitespace().any(|a| a == "-v"),
                ) {
                    unsafe {
                        FB_BASE = fb;
                        FB_STRIDE = stride as u64;
                    }
                    println!("framebuffer: {}x{} stride {} at {:#x}", w, hgt, stride, fb);
                    fb_note = alloc::format!(
                        "framebuffer: {}x{} stride {} at {:#x} (passed to kernel)",
                        w,
                        hgt,
                        stride,
                        fb
                    );
                } else {
                    println!("framebuffer above 4 GB or missing, not passed ({:#x})", fb);
                    fb_note = alloc::format!(
                        "framebuffer: {}x{} at {:#x} is above 4 GB or missing, NOT passed to kernel",
                        w,
                        hgt,
                        fb
                    );
                }
            }
        }
        if !args.is_empty() {
            println!("command line: {}", args);
        }
        let mut hw = String::new();
        unsafe {
            let rdm = |msr: u32| -> u64 {
                let lo: u32;
                let hi: u32;
                asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack));
                ((hi as u64) << 32) | lo as u64
            };
            let cr0: u64;
            let cr3: u64;
            let cr4: u64;
            asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
            asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
            asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
            hw.push_str(&alloc::format!("cr0 {:#x} cr3 {:#x} cr4 {:#x}\n", cr0, cr3, cr4));
            let msrs = [
                ("APIC_BASE", 0x1bu32),
                ("EFER", 0xc000_0080),
                ("PAT", 0x277),
                ("MTRRdefType", 0x2ff),
                ("SYSCFG", 0xc001_0010),
                ("HWCR", 0xc001_0015),
                ("TSC_AUX", 0xc000_0103),
            ];
            for &(n, m) in &msrs[..if is_amd { msrs.len() } else { 4 }] {
                hw.push_str(&alloc::format!("msr {} = {:#x}\n", n, rdm(m)));
            }
            for (l, s) in [
                (0u32, 0u32),
                (1, 0),
                (7, 0),
                (0xb, 0),
                (0xb, 1),
                (0x8000_0001, 0),
                (0x8000_0008, 0),
                (0x8000_001e, 0),
            ] {
                let r = core::arch::x86_64::__cpuid_count(l, s);
                hw.push_str(&alloc::format!(
                    "cpuid {:#x}.{} = {:#x} {:#x} {:#x} {:#x}\n",
                    l,
                    s,
                    r.eax,
                    r.ebx,
                    r.ecx,
                    r.edx
                ));
            }
        }
        if let Ok(mm) = boot::memory_map(MemoryType::LOADER_DATA) {
            hw.push_str(&alloc::format!("memory map entries: {}\n", mm.entries().count()));
            for e in mm.entries() {
                hw.push_str(&alloc::format!(
                    "  type {:?} phys {:#x} pages {:#x} attr {:#x}\n",
                    e.ty,
                    e.phys_start,
                    e.page_count,
                    e.att.bits()
                ));
            }
        }
        // firmware with legacy usb keeps the xhci controllers; AppleUSBXHCIPCI::start then never returns
        let usb_note = if fs.read(cstr16!("\\anathema\\xnousbhandoff")).is_ok() {
            String::from("xhci: handoff off (\\anathema\\xnousbhandoff)\n")
        } else {
            release_xhci_ownership()
        };
        print!("{}", usb_note);
        // pre-boot dma protection leaves the amd iommu on; macos has no driver for it
        let keep_iommu = fs.read(cstr16!("\\anathema\\xkeepiommu")).is_ok();
        let (iommu_note, iommu_bases) = amd_iommus(keep_iommu);
        print!("{}", iommu_note);
        let blog = alloc::format!(
            "anathema-xboot boot log\nprevious boot trail: {}\ncommand line: {}\n{}\nkernel entry {:#x}\n{}{}{}leaving boot services next\n",
            prev_trail, args, fb_note, kern.entry_pa, usb_note, iommu_note, hw
        );
        let _ = fs.write(cstr16!("\\anathema\\boot.log"), blog.as_bytes());
        println!("leaving boot services (pausing 4 s)");
        boot::stall(4_000_000);
        com1("anathema-xboot: exiting boot services\n");

        let mmap = unsafe { boot::exit_boot_services(Some(MemoryType::LOADER_DATA)) };
        // firmware dma is over now: turn the iommu off so device dma and msis reach memory and the cpus untranslated
        for &b in &iommu_bases {
            let reg = (b + anathema_xboot::iommu::CONTROL) as *mut u64;
            unsafe { core::ptr::write_volatile(reg, core::ptr::read_volatile(reg) & !anathema_xboot::iommu::CONTROL_IOMMU_EN) };
        }
        let raw = mmap.buffer();
        let meta = mmap.meta();
        let mut phys: u64 = 0;
        for d in mmap.entries() {
            let t = d.ty.0;
            if (1..=7).contains(&t) || t == 9 {
                phys += d.page_count * 4096;
            }
        }
        let copy_len = raw.len().min(mmap_cap as usize);

        unsafe {
            for s in kern.segs.iter() {
                let dst = s.pa as *mut u8;
                let take = s.fsize.min(s.vmsize) as usize;
                core::ptr::copy_nonoverlapping(kernel_file.as_ptr().add(s.off as usize), dst, take);
                if s.vmsize as usize > take {
                    core::ptr::write_bytes(dst.add(take), 0, s.vmsize as usize - take);
                }
            }
            if have_kext {
                install_kc(&kext_blob);
            }
            if want_amd_patch {
                install_amd_cpuid_spoof();
            }
            if tsc_ratio != 0 {
                let site = core::slice::from_raw_parts_mut(TSC_RATIO_SITE_PA as *mut u8, 7);
                if patch_tsc_ratio_site(site, tsc_ratio) {
                    com1("anathema-xboot: tsc ratio patched\n");
                } else {
                    com1("anathema-xboot: tsc ratio site differs, not patched\n");
                }
            }
            // gIOPlatformUUIDAndSerialDone: on intel the platform uuid is only published once the nvram
            // driver registers, and the security-extension step waits forever for it. until nvram has
            // runtime services behind it, mark it done so the kernel moves on.
            *((0x10_526c0u64) as *mut u8) = 1;
            if cp_blob.len() >= 0x100 {
                install_commpage(&cp_blob);
            }
            if !cp2_blob.is_empty() {
                install_commpage_enter(&cp2_blob);
            }
            if !cp3_blob.is_empty() {
                install_loadkexts(&cp3_blob);
            }
            if !mark_blob.is_empty() {
                install_markers(&mark_blob);
            }
            let empty: &[Patch] = &[];
            let lists: [&[Patch]; 6] = [
                EARLY_VM_PATCHES,
                KEXTD_BUSY_PATCHES,
                NECP_PATCHES,
                WORK_INTERVAL_PATCHES,
                if have_kext { empty } else { NOKEXT_PATCHES },
                if want_amd_patch { AMD_PATCHES } else { empty },
            ];
            for pt in lists.iter().flat_map(|l| l.iter()) {
                let dst = core::slice::from_raw_parts_mut((pt.va - KBASE) as *mut u8, pt.expect.len());
                match apply_patch_in_buf(dst, pt.va, pt) {
                    PatchOutcome::Applied => {
                        com1("anathema-xboot: patched ");
                        com1(pt.why);
                        com1("\n");
                    }
                    PatchOutcome::SkippedBytesDiffer | PatchOutcome::OutOfBounds => {
                        com1("anathema-xboot: patch skipped (bytes differ): ");
                        com1(pt.why);
                        com1("\n");
                    }
                }
            }
            core::ptr::write_bytes(base as *mut u8, 0, (final_end - base) as usize);
            core::ptr::copy_nonoverlapping(dt.as_ptr(), dt_pa as *mut u8, dt.len());
            core::ptr::copy_nonoverlapping(kc.as_ptr(), kc_pa as *mut u8, kc.len());
            core::ptr::copy_nonoverlapping(est.as_ptr(), est_pa as *mut u8, est.len());
            core::ptr::copy_nonoverlapping(raw.as_ptr(), mmap_pa as *mut u8, copy_len);
            prepare_efi_memory_map(
                core::slice::from_raw_parts_mut(mmap_pa as *mut u8, copy_len),
                meta.desc_size,
            );
            finalize_boot_args_mmap(
                &mut ba,
                mmap_pa as u32,
                copy_len as u32,
                meta.desc_size as u32,
                meta.desc_version,
                phys,
            );
            core::ptr::copy_nonoverlapping(ba.as_ptr(), boot_args_pa as *mut u8, 4096);
        }
        com1("anathema-xboot: kernel copied, jumping\n");
        unsafe { paint_band(4, 0x00ff_00ff); }
        unsafe { handoff(pml4_pa, gdtr_pa, kern.entry_pa as u32, boot_args_pa as u32) }
    }
}
