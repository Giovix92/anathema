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
        prepare_efi_memory_map, ring_text, set_boot_args_video, tsc_ratio_from_delta, write_amfi_standin,
        without_serial_arg, write_identity_tables_and_gdt, write_runtime_stub, AMFI_GLOBAL_PA, DEFAULT_ARGS,
    };
    use anathema_xboot::dt::{boot_uuid_arg, build_device_tree};
    use anathema_xboot::macho::{
        fake_kc, parse_kernel, parse_xkc_header, patch_prelink_text_segment, rd32, rd64, KBASE,
    };
    use anathema_xboot::macho::find_symbols;
    use anathema_xboot::report::{
        after_call_tramp, checkpoint_site, checkpoint_tramp, prologue_len, reset_tramp, sanitize, tail_lines, CHECKPOINTS, HDR_COUNTS, HDR_HOOKED,
        HDR_DEADLINE, HDR_CFG_DUMP, CFG_SLOTS, CFG_SLOT_LEN, cfg_addr, describe_cfg_dump, HDR_RING, HDR_SEQ, HDR_TRAMPS, timed_reset_prefix, TIMED_RESET_CHECKPOINT, MAX_CHECKPOINTS, RESET_HOOKS, RING_LEN,
    };
    use core::fmt::Write;
    use anathema_xboot::patches::{
        apply_patch_in_buf, build_amd_cpuid_spoof_cave, patch_jmp_rel32, patch_pci_10bit_tags,
        patch_tsc_ratio_site, patch_wait_forever_probe, patch_bus_power_no_ec, USB_HOST_RESOURCES_PROBES, apply_byte_edits, XHCI_PRIMARY_INTERRUPTER, prepare_commpage_enter_blob, prepare_loadkexts_blob,
        relocate_marker_cave, Patch, PatchOutcome, AMD_BACK_PA, AMD_CAVE_PA, AMD_PATCHES,
        AMD_SITE_PA, CP2_PA, DEBUG_BUF_BASE_PA, LOG_AREA_LEN, LOG_AREA_MAGIC, LOG_HDR_LEN, LOG_AREA_PA, LOG_PANIC_LEN, LOG_RING_LEN, LOG_SERIAL_LEN, KPUTC_CAVE_PA, KPUTC_SITE_BYTES, KPUTC_SITE_PA, PE_KPUTC_PA, build_kputc_cave, kputc_site_patch, MSGBUF_PA, MSG_MAGIC, CPUID_FAMILY_PA, CPUID_MODEL_PA, CPUID_STEPPING_PA, CP_INIT_PA,
        CP_PA, CP_TEXT_INIT_PA, EARLY_VM_PATCHES, FIXED_LOCATOR_PA, AMFI_STANDIN_PATCHES, CSR_INTERNAL_PATCHES, KEXTD_BUSY_PATCHES, LOAD_INIT_PA, NECP_PATCHES, LOG_PA,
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
            let mut cpus: Vec<anathema_xboot::acpi::PltfCpu> = Vec::new();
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
                if !scan.pltf_cpus.is_empty() {
                    cpus = scan.pltf_cpus;
                }
            }
            let threads = cpus.len();
            if threads == 0 || (has_processor && !force) {
                println!(
                    "acpi: cpu table not needed (processor objects {}, pltf cpus {})",
                    has_processor, threads
                );
                return;
            }
            let (first, last) = (cpus[0], cpus[threads - 1]);
            println!(
                "acpi: pltf cpus {}..{} uid {}..{}",
                core::str::from_utf8(&first.0).unwrap_or("?"),
                core::str::from_utf8(&last.0).unwrap_or("?"),
                first.1,
                last.1
            );
            let ssdt = build_amd_cpu_ssdt(&cpus);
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
    /// cf8 addresses of the xhci and nvme controllers (segment 0) and of the bus-0 bridges above them, at most
    /// CFG_SLOTS: what the timed reset dumps, to compare a controller that gets its interrupts with one that does not.
    fn cfg_dump_targets() -> Vec<u32> {
        use anathema_xboot::xhci::*;
        let mut windows = Vec::new();
        for at in xsdt_tables() {
            let t = unsafe { acpi_table(at) };
            if t.len() >= 4 && &t[..4] == b"MCFG" {
                windows = parse_mcfg(t);
            }
        }
        let r32 = |a: u64| unsafe { core::ptr::read_volatile(a as *const u32) };
        let (mut xhcis, mut nvmes, mut bridges) = (Vec::new(), Vec::new(), Vec::new());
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
                        let ht = (r32(cfg + 0xc) >> 16) & 0xff;
                        let class = r32(cfg + 8) >> 8;
                        if class == XHCI_CLASS {
                            xhcis.push((bus, dev, func));
                        } else if class == 0x01_08_02 {
                            nvmes.push((bus, dev, func));
                        } else if bus == w.bus_start && ht & 0x7f == 1 {
                            bridges.push((bus, dev, func, (r32(cfg + 0x18) >> 8) & 0xff));
                        }
                        if func == 0 && ht & 0x80 == 0 {
                            break;
                        }
                    }
                }
            }
        }
        xhcis.extend(nvmes);
        let mut out: Vec<u32> = xhcis.iter().map(|d| cfg_addr(d.0, d.1, d.2)).collect();
        for b in bridges.iter().filter(|b| xhcis.iter().any(|d| d.0 as u32 == b.3)) {
            out.push(cfg_addr(b.0, b.1, b.2));
        }
        out.truncate(CFG_SLOTS);
        out
    }

    fn release_xhci_ownership() -> String {
        use anathema_xboot::xhci::*;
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

    /// Shrinks the resizable BARs of every NVIDIA display controller to 256 MB at the same base (see rebar.rs).
    /// Returns one line per BAR for the screen and boot.log.
    fn shrink_gpu_bars() -> String {
        use anathema_xboot::rebar::*;
        use anathema_xboot::xhci::{ecam_offset, parse_mcfg};
        let mut out = String::new();
        let mut windows = Vec::new();
        for at in xsdt_tables() {
            let t = unsafe { acpi_table(at) };
            if t.len() >= 4 && &t[..4] == b"MCFG" {
                windows = parse_mcfg(t);
            }
        }
        let r32 = |a: u64| unsafe { core::ptr::read_volatile(a as *const u32) };
        let w32 = |a: u64, v: u32| unsafe { core::ptr::write_volatile(a as *mut u32, v) };
        let w16 = |a: u64, v: u16| unsafe { core::ptr::write_volatile(a as *mut u16, v) };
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
                        if id & 0xffff == 0x10de && r32(cfg + 8) >> 24 == 0x03 {
                            if let Some(cap) = find_pcie_ext_cap(CAP_REBAR, |o| r32(cfg + o as u64)) {
                                let nbars = ((r32(cfg + cap as u64 + 8) >> 5) & 7).clamp(1, 6) as u64;
                                for i in 0..nbars {
                                    let capr = r32(cfg + cap as u64 + 4 + 8 * i);
                                    let ctl_at = cfg + cap as u64 + 8 + 8 * i;
                                    let ctl = r32(ctl_at);
                                    let (bar, cur) = ((ctl & 7) as u64, ((ctl >> 8) & 0x3f) as u8);
                                    let _ = write!(out, "gpu {:02x}:{:02x}.{} {:04x}:{:04x}: bar{} {} MB", bus, dev, func, id & 0xffff, id >> 16, bar, 1u64 << cur);
                                    let Some(size) = pick_size(capr, cur, TARGET_SIZE) else {
                                        let _ = writeln!(out, ", left alone (supported {:#x})", capr >> 4);
                                        continue;
                                    };
                                    let at = cfg + 0x10 + 4 * bar;
                                    let (lo, hi) = (r32(at), r32(at + 4));
                                    let cmd = r32(cfg + 4) as u16;
                                    w16(cfg + 4, cmd & !2);
                                    w32(ctl_at, with_size(ctl, size));
                                    w32(at, lo);
                                    if (lo >> 1) & 3 == 2 {
                                        w32(at + 4, hi);
                                    }
                                    w16(cfg + 4, cmd);
                                    let now = ((r32(ctl_at) >> 8) & 0x3f) as u8;
                                    let _ = writeln!(
                                        out,
                                        " -> {} MB, base {:#x} -> {:#x}",
                                        1u64 << now,
                                        ((hi as u64) << 32) | (lo & !0xf) as u64,
                                        ((r32(at + 4) as u64) << 32) | (r32(at) & !0xf) as u64
                                    );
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
        out
    }

    /// Points the SMBIOS entries of `cfg_tables` at a copy of the firmware's tables that names `id` as the
    /// product (see smbios.rs). Returns a line for the screen and boot.log.
    fn mac_smbios(cfg_tables: &mut [([u8; 16], u64)], id: &anathema_xboot::smbios::Identity) -> String {
        use anathema_xboot::smbios::*;
        let find = |g: [u8; 16]| cfg_tables.iter().position(|e| e.0 == g && e.1 != 0);
        let (i2, i3) = (find(SMBIOS_GUID), find(SMBIOS3_GUID));
        let eps = |i: Option<usize>, n: usize| i.map(|i| unsafe { core::slice::from_raw_parts(cfg_tables[i].1 as *const u8, n) });
        let (e2, e3) = (eps(i2, 0x1f).filter(|e| eps2_table(e).is_some()), eps(i3, 0x18).filter(|e| eps3_table(e).is_some()));
        let Some((at, len)) = e3.and_then(eps3_table).or_else(|| e2.and_then(eps2_table)) else {
            return String::from("smbios: no tables found, product names left alone\n");
        };
        let src = unsafe { core::slice::from_raw_parts(at as *const u8, len) };
        let Some(t) = rewrite_table(src, id) else {
            return alloc::format!("smbios: table at {:#x} is malformed, left alone\n", at);
        };
        let Ok(mem) = boot::allocate_pages(
            AllocateType::MaxAddress(0xffff_ffff),
            MemoryType::ACPI_RECLAIM,
            pages(0x40 + t.bytes.len() as u64),
        ) else {
            return String::from("smbios: no memory for the copy, left alone\n");
        };
        let base = mem.as_ptr() as u64;
        let table_at = base + 0x40;
        let mut out = alloc::format!("smbios: table copied to {:#x}", table_at);
        unsafe {
            core::ptr::write_bytes(base as *mut u8, 0, 0x40);
            core::ptr::copy_nonoverlapping(t.bytes.as_ptr(), table_at as *mut u8, t.bytes.len());
            if let (Some(i), Some(e)) = (i2, e2.and_then(|e| eps2_for(e, &t, table_at))) {
                core::ptr::copy_nonoverlapping(e.as_ptr(), base as *mut u8, e.len());
                cfg_tables[i].1 = base;
                out.push_str(", 2.x entry");
            }
            if let (Some(i), Some(e)) = (i3, e3.and_then(|e| eps3_for(e, &t, table_at))) {
                core::ptr::copy_nonoverlapping(e.as_ptr(), (base + 0x20) as *mut u8, e.len());
                cfg_tables[i].1 = base + 0x20;
                out.push_str(", 3.x entry");
            }
        }
        let _ = writeln!(
            out,
            "; system product {}, baseboard product {}",
            if t.renamed.0 { "renamed" } else { "kept" },
            if t.renamed.1 { "renamed" } else { "not found" }
        );
        out
    }

    fn device_tree(id: Option<&anathema_xboot::smbios::Identity>, boot_uuid: Option<&str>) -> (Vec<u8>, String) {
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
        let mut note = String::new();
        let mut board_id = None;
        if let Some(id) = id {
            note = mac_smbios(&mut cfg_tables, id);
            let mut v = id.board_id.clone();
            v.push(0);
            board_id = Some(v);
        }
        (build_device_tree(&seed, &sysid, &cfg_tables, board_id.as_deref(), boot_uuid), note)
    }

    static mut CP_STORE_VA: u64 = 0;
    static mut FB_BASE: u64 = 0;
    static mut FB_STRIDE: u64 = 0;
    static mut SBX_VA: u64 = 0;
    static mut PLIST_END_VA: u64 = 0;
    // Blowfish P (18 words) and S (4 x 256 words): what tools/m27/dsmos.py tables writes
    const DSMOS_TABLE_LEN: usize = 4 * (18 + 4 * 256);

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
        // the last 8 KB of the plist reserve are unused and rwx: room for the stand-in sandbox policy's tables.
        // the reserve ends where the two spare pages start, whatever size anathema-kc gave it
        SBX_VA = base_va + blen as u64 - 0x2000 - 0x2000;
        PLIST_END_VA = base_va + rd64(blob, 24) + rd64(blob, 32);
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
    // with xdsmos.bin on the ESP the stub also registers the kernel's DSMOS page hook (see tools/xcp/loadkexts.c). the key
    // schedule goes in the unused reserve just below the sandbox tables, if the prelink plist ends before it.
    unsafe fn install_loadkexts(blob: &[u8], dsmos: &[u8]) {
        let mut dsmos_va = 0;
        if dsmos.len() == DSMOS_TABLE_LEN {
            let va = SBX_VA - 0x2000;
            if PLIST_END_VA != 0 && PLIST_END_VA <= va {
                core::ptr::copy_nonoverlapping(dsmos.as_ptr(), va.wrapping_sub(KBASE) as *mut u8, dsmos.len());
                dsmos_va = va;
            } else {
                com1("anathema-xboot: prelink plist reaches the dsmos table area, page hook not installed\n");
            }
        } else if !dsmos.is_empty() {
            com1("anathema-xboot: xdsmos.bin has the wrong size, page hook not installed\n");
        }
        let Some(buf) = prepare_loadkexts_blob(blob, CP_STORE_VA, SBX_VA, dsmos_va) else {
            com1("anathema-xboot: loadkexts stub not installed\n");
            return;
        };
        let want = [0x55u8, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56];
        let site = core::slice::from_raw_parts_mut(LOAD_INIT_PA as *mut u8, want.len());
        if site[..want.len()] != want {
            com1("anathema-xboot: load_init_program bytes differ, loadkexts not installed\n");
            return;
        }
        // 0x700 bytes fit after the commpage store; a bigger stub goes into the unused plist reserve below the dsmos table
        let dst_va = if buf.len() <= 0x700 {
            CP_STORE_VA + 0x100
        } else {
            let va = SBX_VA - 0x3000;
            if PLIST_END_VA == 0 || PLIST_END_VA > va {
                com1("anathema-xboot: prelink plist reaches the loadkexts area, loadkexts not installed
");
                return;
            }
            va
        };
        core::ptr::write_bytes(SBX_VA.wrapping_sub(KBASE) as *mut u8, 0, 0x2000);
        core::ptr::copy_nonoverlapping(buf.as_ptr(), dst_va.wrapping_sub(KBASE) as *mut u8, buf.len());
        let _ = patch_jmp_rel32(site, &want, KBASE + LOAD_INIT_PA, dst_va, 6);
        com1("anathema-xboot: loadkexts hook installed\n");
        if dsmos_va != 0 {
            com1("anathema-xboot: dsmos key schedule installed\n");
        }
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

    /// A 16550 at 0x3f8 keeps what is written to its scratch register; with no port the reads come back 0xff.
    fn com1_present() -> bool {
        [0x5au8, 0xa5].iter().all(|&v| unsafe {
            let r: u8;
            asm!("out dx, al", in("dx") 0x3ffu16, in("al") v, options(nomem, nostack));
            asm!("in al, dx", out("al") r, in("dx") 0x3ffu16, options(nomem, nostack));
            r == v
        })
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

    /// What the previous kernel run left in the log area (it survives a warm reset): the header page with the
    /// reset hook id and checkpoint counters, and the three text buffers.
    struct PrevRun {
        hdr: Vec<u8>,
        cfg: Vec<u8>,
        msgbuf: Vec<u8>,
        panic: Vec<u8>,
        kprintf: Vec<u8>,
    }

    impl PrevRun {
        fn raw_log(&self) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(alloc::format!("== reset hook: {} (0 = none of ours) ==\n", self.hdr[16]).as_bytes());
            out.extend_from_slice(b"== kernel log (msgbuf) ==\n");
            out.extend_from_slice(&self.msgbuf);
            out.extend_from_slice(b"\n== panic / debug buffer ==\n");
            out.extend_from_slice(&self.panic);
            out.extend_from_slice(b"\n== kprintf (serial) ==\n");
            out.extend_from_slice(&self.kprintf);
            out
        }
    }

    fn cpu_summary() -> String {
        use core::arch::x86_64::__cpuid;
        let mut brand = Vec::new();
        for leaf in 0x8000_0002u32..=0x8000_0004 {
            let r = __cpuid(leaf);
            for v in [r.eax, r.ebx, r.ecx, r.edx] {
                brand.extend_from_slice(&v.to_le_bytes());
            }
        }
        let brand: String = String::from_utf8_lossy(&brand).trim_matches(char::from(0)).trim().into();
        let r1 = __cpuid(1);
        let base = (r1.eax >> 8) & 0xf;
        let family = base + if base == 0xf { (r1.eax >> 20) & 0xff } else { 0 };
        let model = ((r1.eax >> 4) & 0xf) | if base >= 0x6 { ((r1.eax >> 16) & 0xf) << 4 } else { 0 };
        alloc::format!(
            "{} (family {:#x}, model {:#x}, stepping {}), x2apic {}, hypervisor {}",
            brand,
            family,
            model,
            r1.eax & 0xf,
            if r1.ecx & (1 << 21) != 0 { "on" } else { "off (firmware or cpu)" },
            if r1.ecx & (1 << 31) != 0 { "yes" } else { "no" },
        )
    }

    /// The shareable report about the previous run, sanitized.
    fn build_report(prev: &PrevRun, cp_status: &[&str], extra_names: &[String], reset_names: &[String], args: &str, fb_note: &str) -> String {
        let mut r = String::new();
        let rd32 = |o: u64| u32::from_le_bytes(prev.hdr[o as usize..o as usize + 4].try_into().unwrap());
        let _ = writeln!(r, "# Anathema boot report");
        let _ = writeln!(r, "Written by anathema-xboot {} at the start after the run it describes.", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(r, "Network hardware addresses and unique IDs are replaced, lines naming device numbers are dropped.\n");
        let _ = writeln!(r, "## Machine");
        let _ = writeln!(r, "cpu: {}", cpu_summary());
        let _ = writeln!(r, "firmware: {} revision {:#x}, UEFI {}", uefi::system::firmware_vendor(), uefi::system::firmware_revision(), uefi::system::uefi_revision());
        if let Ok(mm) = boot::memory_map(MemoryType::LOADER_DATA) {
            let pages: u64 = mm.entries().filter(|e| matches!(e.ty.0, 1..=7)).map(|e| e.page_count).sum();
            let _ = writeln!(r, "memory: {} MiB usable", pages * 4096 >> 20);
        }
        let _ = writeln!(r, "{}", fb_note);
        let _ = writeln!(r, "boot args: {}\n", args);

        let _ = writeln!(r, "## How the previous run ended");
        let hook = prev.hdr[16] as usize;
        match hook {
            0 => {
                let _ = writeln!(r, "No reset hook ran. The machine reset itself (often a triple fault: a fault while the");
                let _ = writeln!(r, "kernel could not handle faults yet), or it hung and was switched off.");
            }
            n => {
                let name = reset_names.get(n - 1).map(|s| s.as_str()).unwrap_or("unknown");
                let why = if name.starts_with("xstop") { "a reset placed with xstop" } else { "the kernel panicked or halted; see the panic text" };
                let _ = writeln!(r, "Reset hook {} ran: {} ({}).", n, name, why);
            }
        }

        let seq = rd32(HDR_SEQ);
        let ring: Vec<u8> = (0..RING_LEN.min(seq as u64))
            .map(|k| prev.hdr[(HDR_RING + (seq as u64 - RING_LEN.min(seq as u64) + k) % RING_LEN) as usize])
            .collect();
        let name_of = |id: u8| {
            let i = id as usize - 1;
            CHECKPOINTS.get(i).copied().or_else(|| extra_names.get(i - CHECKPOINTS.len()).map(|s| s.as_str())).unwrap_or("?")
        };
        match ring.last() {
            Some(&id) if id != 0 => {
                let _ = writeln!(r, "Last checkpoint entered: {}", name_of(id));
            }
            _ => {
                let _ = writeln!(r, "No checkpoint was entered.");
            }
        }
        if !ring.is_empty() {
            // runs of the same checkpoint collapse to "name xN"
            let mut order: Vec<String> = Vec::new();
            let mut run = (0u8, 0usize);
            for &id in ring.iter().filter(|&&id| id != 0).chain(core::iter::once(&0)) {
                if id == run.0 {
                    run.1 += 1;
                    continue;
                }
                if run.1 > 0 {
                    order.push(if run.1 == 1 { String::from(name_of(run.0)) } else { alloc::format!("{} x{}", name_of(run.0), run.1) });
                }
                run = (id, 1);
            }
            let _ = writeln!(r, "Last {} checkpoint entries, oldest first: {}", ring.len(), order.join(" > "));
        }
        let _ = writeln!(r, "\n## Checkpoints (boot path, roughly in order)");
        let names = CHECKPOINTS.iter().copied().chain(extra_names.iter().map(|s| s.as_str()));
        for (i, name) in names.enumerate() {
            let state = if prev.hdr[(HDR_HOOKED + i as u64) as usize] == 1 {
                match rd32(HDR_COUNTS + 4 * i as u64) {
                    0 => String::from("not reached"),
                    n => alloc::format!("reached, {} time(s)", n),
                }
            } else {
                alloc::format!("not hooked: {}", cp_status.get(i).copied().unwrap_or("?"))
            };
            let _ = writeln!(r, "- {}: {}", name, state);
        }
        // only the kernel's own text can carry machine identifiers; the lines above are the loader's
        let text = |b: &[u8]| sanitize(&String::from_utf8_lossy(b));
        let cfg = describe_cfg_dump(&prev.cfg);
        if !cfg.is_empty() {
            let _ = writeln!(r, "\n## PCI config at the timed reset\n```\n{}```", cfg);
        }
        let _ = writeln!(r, "\n## Panic text\n```\n{}\n```", text(&prev.panic).trim_end());
        let _ = writeln!(r, "\n## kprintf, last 80 lines\n```\n{}\n```", tail_lines(&text(&prev.kprintf), 80).trim_end());
        let _ = writeln!(r, "\n## Kernel log, last 80 lines\n```\n{}\n```", tail_lines(&text(&prev.msgbuf), 80).trim_end());
        r
    }

    /// Must run before anything big is allocated over LOG_AREA_PA.
    fn previous_run() -> Option<PrevRun> {
        unsafe {
            let bytes = |pa: u64, n: u64| core::slice::from_raw_parts(pa as *const u8, n as usize);
            if bytes(LOG_AREA_PA, 8) != LOG_AREA_MAGIC {
                return None;
            }
            let count = core::ptr::read_volatile((LOG_AREA_PA + 8) as *const u64);
            // full ring: oldest byte is the next one to be written
            let oldest = if count > LOG_SERIAL_LEN { (count % LOG_SERIAL_LEN) as usize } else { 0 };
            Some(PrevRun {
                hdr: bytes(LOG_AREA_PA, HDR_TRAMPS).to_vec(),
                cfg: bytes(LOG_AREA_PA + HDR_CFG_DUMP, CFG_SLOTS as u64 * CFG_SLOT_LEN).to_vec(),
                // shortcut: msgbuf read as not wrapped (512 KB ring, a boot writes far less), upgrade if logs get longer
                msgbuf: ring_text(bytes(LOG_AREA_PA + LOG_HDR_LEN, LOG_RING_LEN), 0),
                panic: ring_text(bytes(LOG_AREA_PA + LOG_HDR_LEN + LOG_RING_LEN, LOG_PANIC_LEN), 0),
                kprintf: ring_text(bytes(LOG_AREA_PA + LOG_HDR_LEN + LOG_RING_LEN + LOG_PANIC_LEN, LOG_SERIAL_LEN), oldest),
            })
        }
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
        let prev = previous_run();
        let prev_log = prev.as_ref().map(|p| p.raw_log()).unwrap_or_default();
        println!("previous kernel log: {} bytes", prev_log.len());

        let fs_proto = match boot::get_image_file_system(boot::image_handle()) {
            Ok(p) => p,
            Err(_) => return fail("cannot open the boot file system"),
        };
        let mut fs = FileSystem::new(fs_proto);
        let note: &[u8] = b"no kernel log from a previous run found in RAM\n";
        let _ = fs.write(
            cstr16!("\\anathema\\kernel-prev.log"),
            if prev_log.is_empty() { note } else { &prev_log[..] },
        );
        let kernel_file: Vec<u8> = match fs.read(cstr16!("\\anathema\\xkernel")) {
            Ok(d) => d,
            Err(_) => return fail("cannot read \\anathema\\xkernel"),
        };
        let args: String = match fs.read(cstr16!("\\anathema\\xargs.txt")) {
            Ok(d) => String::from_utf8_lossy(&d).trim().into(),
            Err(_) => String::from(DEFAULT_ARGS),
        };
        // with serial=N the kernel stops drawing boot text after "kdp_core zlib memory" and writes only to com1;
        // without a com1 port (most laptops) the screen then freezes there while the kernel goes on
        let args = if !com1_present() && args.split_whitespace().any(|t| t.starts_with("serial=")) {
            println!("no com1 port: serial= left out of the command line, boot text stays on screen");
            without_serial_arg(&args)
        } else {
            args
        };
        let want_csr_internal = args.split_whitespace().any(|a| a == "anxcsrint=1");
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
        // iousbhostfamily: the type-c host resources probe waits forever for an smc on any machine with an acpi ec
        let mut typec_note = String::new();
        if !kext_blob.is_empty() {
            for p in USB_HOST_RESOURCES_PROBES.iter() {
                match patch_wait_forever_probe(&mut kext_blob, p) {
                    1 => {
                        let _ = writeln!(typec_note, "usb: {}::probe returns at once (no wait for an smc or ec)", p.name);
                    }
                    n => {
                        let _ = writeln!(typec_note, "usb: {}::probe found {} times, not patched", p.name, n);
                    }
                }
            }
            match patch_bus_power_no_ec(&mut kext_blob) {
                1 => {
                    let _ = writeln!(typec_note, "usb: AppleBusPowerController::start takes its no-ec path (no wait for an smc or ec)");
                }
                n => {
                    let _ = writeln!(typec_note, "usb: AppleBusPowerController ec site found {} times, not patched", n);
                }
            }
            // appleusbxhci: amd xhcs raise their one msi only for interrupter 0, so transfers go there
            match apply_byte_edits(&mut kext_blob, &XHCI_PRIMARY_INTERRUPTER) {
                Ok(n) => {
                    let _ = writeln!(typec_note, "usb: AppleUSBXHCI transfer trbs use interrupter 0 ({} sites)", n);
                }
                Err((name, n)) => {
                    let _ = writeln!(typec_note, "usb: AppleUSBXHCI {} site found {} times, interrupters not patched", name, n);
                }
            }
        }
        let xkc = parse_xkc_header(&kext_blob);
        let have_kext = xkc.is_some();
        // install_kc copies the block to base_va - KBASE (32 MB); it must end below the log area (48 MB)
        if let Some(h) = &xkc {
            if h.base_va - KBASE + h.blob_len > LOG_AREA_PA {
                return fail("the kext collection is too big: it would reach the log area at 48 MB");
            }
        }
        let cp_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xcp.bin")).unwrap_or_default();
        let cp2_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xcp2.bin")).unwrap_or_default();
        let cp3_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xcp3.bin")).unwrap_or_default();
        let dsmos_blob: Vec<u8> = fs.read(cstr16!("\\anathema\\xdsmos.bin")).unwrap_or_default();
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
        // bisect aid without screen or serial: \anathema\xstop holds whitespace-separated tokens.
        //   <va>    `jmp $` at that kernel VA (hex): machine hangs = it got that far, powers off = died before
        //   R<va>   reset there: machine reboots = it got that far; the next start saves the kernel's log
        //   P<va>   ud2 there, to test the panic path
        //   L<n>    spin at loader stage n after boot services are gone
        //   T<secs> report mode: warm reset that many seconds after the jump to the kernel, from the timer path, so
        //           a run that hangs without panicking still leaves its kernel log for the next start
        let stop_text: String = fs
            .read(cstr16!("\\anathema\\xstop"))
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        let mut stop_stage: u8 = 0;
        let mut timed_secs: u64 = 0;
        // B<va>=<hex bytes>: write those bytes over kernel code at va (up to 16), after every other patch
        let mut byte_patches: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut stops: Vec<(u64, u8)> = Vec::new();
        for t in stop_text.split_whitespace() {
            let (kind, hex) = match t.as_bytes()[0] {
                b'L' => {
                    stop_stage = t[1..].parse().unwrap_or(0);
                    continue;
                }
                b'T' => {
                    timed_secs = t[1..].parse().unwrap_or(0);
                    continue;
                }
                b'B' => {
                    let (va, hex) = t[1..].split_once('=').unwrap_or(("", ""));
                    let bytes: Option<Vec<u8>> = (hex.len() % 2 == 0 && hex.len() <= 32)
                        .then(|| (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect())
                        .flatten();
                    let pa = u64::from_str_radix(va.trim_start_matches("0x"), 16).ok().and_then(|v| v.checked_sub(KBASE));
                    match (pa, bytes) {
                        (Some(pa), Some(b)) if !b.is_empty() && kern.segs.iter().any(|s| pa >= s.pa && pa + b.len() as u64 <= s.pa + s.fsize.min(s.vmsize)) => {
                            println!("stop: B writes {} bytes at kernel pa {:#x}", b.len(), pa);
                            byte_patches.push((pa, b));
                        }
                        _ => println!("stop: ignoring {}", t),
                    }
                    continue;
                }
                b'R' | b'P' | b'A' => (t.as_bytes()[0], &t[1..]),
                _ => (b'J', t),
            };
            let pa = u64::from_str_radix(hex.trim_start_matches("0x"), 16)
                .ok()
                .filter(|&va| va >= KBASE)
                .map(|va| va - KBASE)
                .filter(|&pa| kern.segs.iter().any(|s| pa >= s.pa && pa + 40 <= s.pa + s.fsize.min(s.vmsize)));
            match pa {
                Some(pa) => {
                    println!("stop: {} at kernel pa {:#x}", kind as char, pa);
                    stops.push((pa, kind));
                }
                None => println!("stop: ignoring {}", t),
            }
        }
        if stop_stage != 0 {
            println!("stop: spin at loader stage L{}", stop_stage);
        }
        // report mode: reset hooks on the panic exits (ids 1.., before any xstop R tokens) and checkpoints on the boot
        // path, both found by symbol name; everything is prepared here because nothing may allocate after exit
        let report_mode = fs.read(cstr16!("\\anathema\\xreport")).is_ok();
        let file_bytes = |pa: u64, n: usize| -> Option<&[u8]> {
            let s = kern.segs.iter().find(|s| pa >= s.pa && pa + n as u64 <= s.pa + s.fsize.min(s.vmsize))?;
            let o = (s.off + pa - s.pa) as usize;
            kernel_file.get(o..o + n)
        };
        let mut report_hook_names: Vec<&str> = Vec::new();
        let mut cp_status: Vec<&str> = alloc::vec!["report mode off"; CHECKPOINTS.len()];
        let mut tramps: Vec<u8> = Vec::new();
        let mut cp_sites: Vec<(usize, u64, Vec<u8>, Vec<u8>)> = Vec::new();
        let mut timed_placed = false;
        // devices whose config space the timed reset saves: the xhci and nvme controllers and their bus-0 bridges
        let cfg_targets = if report_mode && timed_secs != 0 { cfg_dump_targets() } else { Vec::new() };
        if report_mode {
            let mut hooks: Vec<(u64, u8)> = Vec::new();
            for (name, va) in RESET_HOOKS.iter().zip(find_symbols(&kernel_file, RESET_HOOKS)) {
                if let Some(pa) = va.and_then(|v| v.checked_sub(KBASE)).filter(|&pa| file_bytes(pa, 40).is_some()) {
                    hooks.push((pa, b'R'));
                    report_hook_names.push(name);
                }
            }
            hooks.extend(stops.drain(..));
            stops = hooks;
            // the timed reset takes the reset id after every R hook and token
            let timed_id = (stops.iter().filter(|s| s.1 == b'R').count() + 1) as u8;
            for (i, va) in find_symbols(&kernel_file, CHECKPOINTS).into_iter().enumerate().take(MAX_CHECKPOINTS) {
                let Some(pa) = va.and_then(|v| v.checked_sub(KBASE)) else {
                    cp_status[i] = "symbol not found";
                    continue;
                };
                let Some(code) = file_bytes(pa, 16) else {
                    cp_status[i] = "outside the kernel image";
                    continue;
                };
                let Some(len) = prologue_len(code) else {
                    cp_status[i] = "its first instructions cannot be moved";
                    continue;
                };
                let tramp_pa = LOG_AREA_PA + HDR_TRAMPS + tramps.len() as u64;
                let timed = timed_secs != 0 && !timed_placed && CHECKPOINTS[i] == TIMED_RESET_CHECKPOINT;
                let mut t = if timed { timed_reset_prefix(tramp_pa, timed_id, LOG_AREA_PA, &cfg_targets) } else { Vec::new() };
                t.extend(checkpoint_tramp(tramp_pa + t.len() as u64, pa, &code[..len], (i + 1) as u8, LOG_AREA_PA));
                if HDR_TRAMPS + (tramps.len() + t.len()) as u64 > HDR_CFG_DUMP {
                    cp_status[i] = "no room left for its trampoline";
                    continue;
                }
                tramps.extend(t);
                cp_sites.push((i, pa, code[..len].to_vec(), checkpoint_site(pa, len, tramp_pa)));
                cp_status[i] = "another loader patch already changed its start";
                timed_placed |= timed;
            }
            println!("report mode: {} checkpoints, {} panic reset hooks", cp_sites.len(), report_hook_names.len());
            if timed_secs != 0 {
                match timed_placed {
                    true => println!(
                        "stop: T warm reset {} s after the kernel starts (on {}), saving the pci config of {} devices first",
                        timed_secs,
                        TIMED_RESET_CHECKPOINT,
                        cfg_targets.len()
                    ),
                    false => println!("stop: T not placed ({} is not hooked)", TIMED_RESET_CHECKPOINT),
                }
            }
        }
        // A tokens: checkpoints right after a `call rel32` returns, numbered after CHECKPOINTS
        let mut extra_names: Vec<String> = Vec::new();
        for &(pa, _) in stops.iter().filter(|s| s.1 == b'A') {
            let idx = CHECKPOINTS.len() + extra_names.len();
            let call: Option<[u8; 5]> = file_bytes(pa, 5).and_then(|b| b.try_into().ok());
            let tramp_pa = LOG_AREA_PA + HDR_TRAMPS + tramps.len() as u64;
            let t = call.and_then(|c| after_call_tramp(tramp_pa, pa, &c, (idx + 1) as u8, LOG_AREA_PA));
            match t {
                Some(t) if idx < MAX_CHECKPOINTS && HDR_TRAMPS + (tramps.len() + t.len()) as u64 <= HDR_CFG_DUMP => {
                    tramps.extend(t);
                    cp_sites.push((idx, pa, call.unwrap().to_vec(), checkpoint_site(pa, 5, tramp_pa)));
                    extra_names.push(alloc::format!("after the call at kernel pa {:#x}", pa));
                }
                _ => println!("stop: A at {:#x} not placed (no call there, or no room)", pa),
            }
        }
        let mut reset_names: Vec<String> = stops
            .iter()
            .filter(|s| s.1 == b'R')
            .enumerate()
            .map(|(j, s)| match report_hook_names.get(j) {
                Some(n) => String::from(*n),
                None => alloc::format!("xstop R token at kernel pa {:#x}", s.0),
            })
            .collect();
        if timed_placed {
            reset_names.push(alloc::format!("xstop T token: timed reset {} s after the kernel started", timed_secs));
        }
        // R tokens: a 5-byte jmp at the function into a reset routine in the log area, so short functions keep their
        // neighbours intact (a longer inline stub once overwrote panic-path code after the 16-byte PEHaltRestart)
        let mut r_sites: Vec<(u64, Vec<u8>)> = Vec::new();
        for (j, &(pa, _)) in stops.iter().filter(|s| s.1 == b'R').enumerate() {
            let tramp_pa = LOG_AREA_PA + HDR_TRAMPS + tramps.len() as u64;
            let t = reset_tramp(tramp_pa, (j + 1) as u8, LOG_AREA_PA);
            if HDR_TRAMPS + (tramps.len() + t.len()) as u64 > HDR_CFG_DUMP {
                println!("stop: no room for reset hook {}", j + 1);
                continue;
            }
            tramps.extend(t);
            r_sites.push((pa, checkpoint_site(pa, 5, tramp_pa)));
        }
        let probe = |stage: u8| {
            if stage == stop_stage {
                loop {
                    core::hint::spin_loop();
                }
            }
        };

        let base = align_up(kern.end_pa, 4096);
        if want_amd_patch {
            add_amd_cpu_ssdt(fs.read(cstr16!("\\anathema\\xacpiforce")).is_ok());
        }
        // \anathema\xboardid: a supported Mac's board ID and optionally its model ("Mac-... MacBookPro16,1"),
        // so the macOS installer accepts the machine. They go on the device tree root and into a copy of the
        // SMBIOS tables, because AppleSMBIOS replaces the root's board-id and model with the SMBIOS products.
        let (identity, mut board_note) = match fs.read(cstr16!("\\anathema\\xboardid")) {
            Ok(d) => match anathema_xboot::smbios::parse_identity(&d) {
                Some(id) => {
                    let note = alloc::format!(
                        "board-id: {}, model: {}\n",
                        String::from_utf8_lossy(&id.board_id),
                        id.model.as_deref().map_or(alloc::borrow::Cow::Borrowed("(firmware's)"), String::from_utf8_lossy)
                    );
                    (Some(id), note)
                }
                None => (None, String::from("board-id: \\anathema\\xboardid is not \"board-id [model]\", left out\n")),
            },
            Err(_) => (None, String::new()),
        };
        let (dt, smbios_note) = device_tree(identity.as_ref(), boot_uuid_arg(&args));
        board_note.push_str(&smbios_note);
        print!("{}", board_note);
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
        // the log area joins the kernel image, so the kernel maps it and never hands its pages out
        let log_area = ksize_end <= LOG_AREA_PA;
        let ksize_end = if log_area { LOG_AREA_PA + LOG_AREA_LEN } else { ksize_end };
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
        if let Some(p) = prev.as_ref() {
            let report = build_report(p, &cp_status, &extra_names, &reset_names, &args, &fb_note);
            let _ = fs.write(cstr16!("\\anathema\\report.txt"), report.as_bytes());
            println!("report about the previous run: \\anathema\\report.txt ({} bytes)", report.len());
        }
        // firmware with legacy usb keeps the xhci controllers; AppleUSBXHCIPCI::start then never returns
        let usb_note = typec_note
            + &if fs.read(cstr16!("\\anathema\\xnousbhandoff")).is_ok() {
                String::from("xhci: handoff off (\\anathema\\xnousbhandoff)\n")
            } else {
                release_xhci_ownership()
            };
        // a dgpu-only laptop's huge bar1 holds the boot screen; IOPCIFamily misreads it and the screen freezes
        let usb_note = usb_note
            + &if fs.read(cstr16!("\\anathema\\xkeepgpubars")).is_ok() {
                String::from("gpu: bars left alone (\\anathema\\xkeepgpubars)\n")
            } else {
                shrink_gpu_bars()
            };
        print!("{}", usb_note);
        // pre-boot dma protection leaves the amd iommu on; macos has no driver for it and its msis get dropped
        let keep_iommu = fs.read(cstr16!("\\anathema\\xkeepiommu")).is_ok();
        let mut iommu_note = String::new();
        let mut iommu_bases: Vec<u64> = Vec::new();
        for at in xsdt_tables() {
            let t = unsafe { acpi_table(at) };
            if t.len() >= 4 && &t[..4] == b"IVRS" {
                let (ivinfo, bases) = anathema_xboot::iommu::parse_ivrs(t);
                let _ = writeln!(iommu_note, "iommu: ivinfo {:#x}, pre-boot dma protection {}", ivinfo, anathema_xboot::iommu::preboot_dma_protection(ivinfo));
                iommu_bases = bases;
            }
        }
        for &b in &iommu_bases {
            let ctl = unsafe { core::ptr::read_volatile((b + anathema_xboot::iommu::CONTROL) as *const u64) };
            let sts = unsafe { core::ptr::read_volatile((b + anathema_xboot::iommu::STATUS) as *const u64) };
            let _ = writeln!(
                iommu_note,
                "iommu at {:#x}: control {:#x} (enabled {}), status {:#x}, {}",
                b, ctl, ctl & anathema_xboot::iommu::CONTROL_IOMMU_EN != 0, sts,
                if keep_iommu { "kept (\\anathema\\xkeepiommu)" } else { "turned off after exit" }
            );
        }
        if iommu_note.is_empty() {
            iommu_note.push_str("iommu: no IVRS table\n");
        }
        if keep_iommu {
            iommu_bases.clear();
        }
        print!("{}", iommu_note);
        let blog = alloc::format!(
            "anathema-xboot boot log\nprevious boot trail: {}\nprevious kernel log: {} bytes\ncommand line: {}\n{}\nkernel entry {:#x}\nstops (pa, J/R/P/A): {:x?} stage L{}\n{}{}{}{}leaving boot services next\n",
            prev_trail, prev_log.len(), args, fb_note, kern.entry_pa, stops, stop_stage, board_note, usb_note, iommu_note, hw
        );
        let _ = fs.write(cstr16!("\\anathema\\boot.log"), blog.as_bytes());
        println!("leaving boot services (pausing 4 s)");
        boot::stall(4_000_000);
        com1("anathema-xboot: exiting boot services\n");

        // nothing may allocate after exit_boot_services
        let kputc_cave = build_kputc_cave(
            KPUTC_CAVE_PA,
            LOG_AREA_PA + 8,
            LOG_AREA_PA + LOG_HDR_LEN + LOG_RING_LEN + LOG_PANIC_LEN,
            LOG_SERIAL_LEN,
            PE_KPUTC_PA,
        );
        let mmap = unsafe { boot::exit_boot_services(Some(MemoryType::LOADER_DATA)) };
        // firmware dma is over now: turn the iommu off so device dma and msis reach memory and the cpus untranslated
        for &b in &iommu_bases {
            let reg = (b + anathema_xboot::iommu::CONTROL) as *mut u64;
            unsafe { core::ptr::write_volatile(reg, core::ptr::read_volatile(reg) & !anathema_xboot::iommu::CONTROL_IOMMU_EN) };
        }
        probe(1);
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
            probe(2);
            if have_kext {
                install_kc(&kext_blob);
            }
            if want_amd_patch && is_amd {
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
                install_loadkexts(&cp3_blob, &dsmos_blob);
            }
            if !mark_blob.is_empty() {
                install_markers(&mark_blob);
            }
            let empty: &[Patch] = &[];
            let lists: [&[Patch]; 8] = [
                EARLY_VM_PATCHES,
                AMFI_STANDIN_PATCHES,
                if want_csr_internal { CSR_INTERNAL_PATCHES } else { empty },
                KEXTD_BUSY_PATCHES,
                NECP_PATCHES,
                WORK_INTERVAL_PATCHES,
                if have_kext { empty } else { NOKEXT_PATCHES },
                if want_amd_patch { AMD_PATCHES } else { empty },
            ];
            for pt in lists.iter().flat_map(|l| l.iter()) {
                // on an intel cpu (a kvm guest with no intel power-management msrs) the amd set is wanted for its
                // msr patches, but the "1 thread per package" topology patches break cpu_topology_sort there
                if !is_amd
                    && core::ptr::eq(*lists.last().unwrap(), AMD_PATCHES)
                    && AMD_PATCHES.iter().any(|a| core::ptr::eq(a, pt))
                    && !(pt.why.contains("msr") || pt.why.contains("xcpm"))
                {
                    continue;
                }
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
            probe(3);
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
        if log_area {
            unsafe {
                let r32 = |pa: u64| core::ptr::read_volatile(pa as *const u32);
                core::ptr::write_bytes(LOG_AREA_PA as *mut u8, 0, LOG_AREA_LEN as usize);
                core::ptr::copy_nonoverlapping(LOG_AREA_MAGIC.as_ptr(), LOG_AREA_PA as *mut u8, 8);
                // the timed reset's deadline; u64::MAX (never) unless a T token placed it
                let deadline = if timed_placed {
                    core::arch::x86_64::_rdtsc().saturating_add(timed_secs.saturating_mul(tsc_ratio as u64 * 100_000_000))
                } else {
                    u64::MAX
                };
                core::ptr::write_volatile((LOG_AREA_PA + HDR_DEADLINE) as *mut u64, deadline);
                if r32(MSGBUF_PA) == MSG_MAGIC {
                    core::ptr::write_volatile((MSGBUF_PA + 4) as *mut u32, LOG_RING_LEN as u32);
                    core::ptr::write_volatile((MSGBUF_PA + 16) as *mut u64, KBASE + LOG_AREA_PA + LOG_HDR_LEN);
                    com1("anathema-xboot: kernel log moved to the log area\n");
                }
                let panic_va = KBASE + LOG_AREA_PA + LOG_HDR_LEN + LOG_RING_LEN;
                core::ptr::write_volatile(DEBUG_BUF_BASE_PA as *mut u64, panic_va);
                core::ptr::write_volatile((DEBUG_BUF_BASE_PA + 8) as *mut u64, panic_va);
                let site = core::slice::from_raw_parts_mut(KPUTC_SITE_PA as *mut u8, 7);
                let cave = &kputc_cave;
                if site == KPUTC_SITE_BYTES {
                    core::ptr::copy_nonoverlapping(cave.as_ptr(), KPUTC_CAVE_PA as *mut u8, cave.len());
                    site.copy_from_slice(&kputc_site_patch(KPUTC_SITE_PA, KPUTC_CAVE_PA));
                    com1("anathema-xboot: kprintf copied to the log area\n");
                }
                core::ptr::copy_nonoverlapping(tramps.as_ptr(), (LOG_AREA_PA + HDR_TRAMPS) as *mut u8, tramps.len());
                for (i, pa, orig, site) in cp_sites.iter() {
                    let mem = core::slice::from_raw_parts_mut(*pa as *mut u8, orig.len());
                    if mem == &orig[..] {
                        mem.copy_from_slice(site);
                        core::ptr::write_volatile((LOG_AREA_PA + HDR_HOOKED + *i as u64) as *mut u8, 1);
                    }
                }
                for (pa, site) in r_sites.iter() {
                    core::ptr::copy_nonoverlapping(site.as_ptr(), *pa as *mut u8, site.len());
                }
            }
        }
        probe(4);
        // R tokens were installed with the log area (their reset routines live there)
        for &(pa, kind) in stops.iter() {
            unsafe {
                match kind {
                    b'R' | b'A' => {}
                    b'P' => core::ptr::write_volatile(pa as *mut [u8; 2], [0x0f, 0x0b]),
                    _ => core::ptr::write_volatile(pa as *mut [u8; 2], [0xeb, 0xfe]),
                }
            }
        }
        for (pa, b) in byte_patches.iter() {
            unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), *pa as *mut u8, b.len()) };
        }
        com1("anathema-xboot: kernel copied, jumping\n");
        unsafe { paint_band(4, 0x00ff_00ff); }
        unsafe { handoff(pml4_pa, gdtr_pa, kern.entry_pa as u32, boot_args_pa as u32) }
    }
}
