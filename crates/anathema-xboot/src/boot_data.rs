use crate::macho::rd32;
use alloc::vec;
use alloc::string::String;
use alloc::vec::Vec;

pub const DEFAULT_ARGS: &str =
    "-v serial=3 debug=0x14e cpus=1 kt_fixed_zones=200 kt_var_heaps=6";
pub const AMFI_GLOBAL_PA: u64 = 0x117_d1d8;
/// The global holding the OSBoolean true singleton in the 27.2 kernel (what
/// `OSBoolean::withBoolean(true)` loads). Not `_kOSBooleanTrue`, which is a C++ reference: one more
/// indirection, and returning its target handed callers `&gOSBooleanTrue` as the object.
pub const K_OS_BOOLEAN_TRUE_VA: u64 = 0xffff_ff80_010e_0b50;
/// amfi interface slot used by `IOUserClient::copyClientEntitlement` (`call *488(%rcx)`):
/// `int copy_entitlement_value(proc_t, const char *name, OSObject **out)`.
pub const AMFI_COPY_ENTITLEMENT_SLOT: usize = 488 / 8;

/// Removes every `serial=N` argument from a kernel command line. `serial=` moves the kernel console
/// from the screen to COM1 once early boot is done; on machines without a UART (most laptops) the
/// verbose log then goes nowhere and the screen freezes at the last early line.
pub fn strip_serial_arg(args: &str) -> alloc::string::String {
    let mut out = alloc::string::String::new();
    for w in args.split_whitespace().filter(|w| !w.starts_with("serial=")) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Offset of `boot_args.csrActiveConfig`; `csrCapabilities` follows it.
pub const BA_CSR_ACTIVE_CONFIG: usize = 1176;
/// `kBootArgsFlagCSRActiveConfig`: the kernel reads `csrActiveConfig` only when this flag is set.
pub const BA_FLAG_CSR_ACTIVE_CONFIG: u16 = 1 << 3;

/// Reads `anathema_csr=<value>` (hex with 0x, or decimal) from the command line: the SIP
/// configuration to hand the kernel. Apple's booter relaxes SIP when it starts a recovery system;
/// without it the kernel refuses a dyld shared cache whose file lacks the `restricted` flag, which
/// is the case on the HFS+ BaseSystem from Apple's recovery server.
pub fn csr_from_args(args: &str) -> Option<u32> {
    let v = args.split_whitespace().find_map(|w| w.strip_prefix("anathema_csr="))?;
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => v.parse().ok(),
    }
}

/// Sets `boot_args.csrActiveConfig` and the flag that makes the kernel use it.
pub fn set_boot_args_csr(ba: &mut [u8], config: u32) {
    let flags = u16::from_le_bytes([ba[6], ba[7]]) | BA_FLAG_CSR_ACTIVE_CONFIG;
    ba[6..8].copy_from_slice(&flags.to_le_bytes());
    ba[BA_CSR_ACTIVE_CONFIG..BA_CSR_ACTIVE_CONFIG + 4].copy_from_slice(&config.to_le_bytes());
}

/// `args` without its `serial=` boot-arg.
pub fn without_serial_arg(args: &str) -> String {
    args.split_whitespace().filter(|t| !t.starts_with("serial=")).collect::<Vec<_>>().join(" ")
}

pub fn align_up(v: u64, a: u64) -> u64 {
    (v + a - 1) & !(a - 1)
}

pub fn pages(bytes: u64) -> usize {
    (align_up(bytes, 4096) / 4096) as usize
}

/// Computes the standard IEEE 802.3 CRC-32 checksum (used for UEFI table headers).
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// Converts a 100 ms TSC delta into a 100 MHz bus ratio, clamped to `[8, 80]`.
pub fn tsc_ratio_from_delta(delta_ticks: u64) -> u32 {
    let hz = delta_ticks.saturating_mul(10);
    let r = (hz.saturating_add(50_000_000) / 100_000_000) as u32;
    r.clamp(8, 80)
}

/// Writes the stub EFI runtime services table (every service returns `EFI_NOT_FOUND`) into a 4 KiB page.
pub fn write_runtime_stub(buf: &mut [u8], rt_va: u64) {
    assert!(buf.len() >= 0x1000);
    buf[..0x1000].fill(0);
    let stub_va = rt_va + 0x100;
    let code: [u8; 11] = [0x48, 0xb8, 0x0e, 0, 0, 0, 0, 0, 0, 0x80, 0xc3];
    buf[0x100..0x100 + code.len()].copy_from_slice(&code);
    let mut t = [0u8; 24 + 14 * 8];
    t[0..8].copy_from_slice(&0x5652_4553_544e_5552u64.to_le_bytes());
    t[8..12].copy_from_slice(&0x0002_0000u32.to_le_bytes());
    let tl = t.len() as u32;
    t[12..16].copy_from_slice(&tl.to_le_bytes());
    for i in 0..14 {
        t[24 + i * 8..32 + i * 8].copy_from_slice(&stub_va.to_le_bytes());
    }
    let c = crc32(&t);
    t[16..20].copy_from_slice(&c.to_le_bytes());
    buf[..t.len()].copy_from_slice(&t);
}

/// Writes the AMFI interface stand-in into a 4 KiB page: a table of 256 pointers to
/// `xor eax, eax; ret`, except the entitlement-value slot.
///
/// For the boolean query (`IOTaskHasEntitlement`, slot 57) 0 already means "has it". The value
/// query (`IOUserClient::copyClientEntitlement`, slot 61) returned 0 without writing `*out`, so
/// every kext saw "no entitlement": IOHIDSystem refused WindowServer (`IOServiceOpen failed
/// e00002bd`, "Cannot open the HID and display/cursor system") and CoreAnalyticsFamily refused
/// analyticsd and then panicked in `is_io_service_open_extended`. That slot now answers
/// `kOSBooleanTrue`, the same answer the boolean query gives (and what the m27 kext shim does by
/// renaming the import to `OSBoolean::withBoolean`).
pub fn write_amfi_standin(buf: &mut [u8], va: u64) {
    assert!(buf.len() >= 0x1000);
    buf[..0x1000].fill(0);
    let stub_va = va + 0x800;
    let code: [u8; 3] = [0x31, 0xc0, 0xc3];
    buf[0x800..0x800 + code.len()].copy_from_slice(&code);
    for i in 0..(0x800 / 8) {
        buf[i * 8..i * 8 + 8].copy_from_slice(&stub_va.to_le_bytes());
    }
    // movabs rax, &kOSBooleanTrue; mov rax, [rax]; mov [rdx], rax; xor eax, eax; ret
    let ent_va = va + 0x810;
    let mut ent = [0u8; 19];
    ent[..2].copy_from_slice(&[0x48, 0xb8]);
    ent[2..10].copy_from_slice(&K_OS_BOOLEAN_TRUE_VA.to_le_bytes());
    ent[10..].copy_from_slice(&[0x48, 0x8b, 0x00, 0x48, 0x89, 0x02, 0x31, 0xc0, 0xc3]);
    buf[0x810..0x810 + ent.len()].copy_from_slice(&ent);
    let s = AMFI_COPY_ENTITLEMENT_SLOT * 8;
    buf[s..s + 8].copy_from_slice(&ent_va.to_le_bytes());
}

/// Builds a copy of the UEFI system table with `RuntimeServices` replaced by `rt_va` and updated CRC-32.
pub fn build_fake_system_table(
    src_st: &[u8],
    cfg_table: &[u8],
    at: u64,
    rt_va: u64,
) -> Vec<u8> {
    let mut out = vec![0u8; 0x2000];
    if src_st.len() < 120 {
        return out;
    }
    let hs = (rd32(src_st, 12) as usize).min(0x100).min(src_st.len());
    out[..hs].copy_from_slice(&src_st[..hs]);
    let bytes = cfg_table.len().min(0x800);
    let count = bytes / 24;
    let copy_bytes = count * 24;
    out[0x800..0x800 + copy_bytes].copy_from_slice(&cfg_table[..copy_bytes]);
    out[88..96].copy_from_slice(&rt_va.to_le_bytes());
    out[104..112].copy_from_slice(&(count as u64).to_le_bytes());
    out[112..120].copy_from_slice(&(at + 0x800).to_le_bytes());
    out[16..20].copy_from_slice(&0u32.to_le_bytes());
    let c = crc32(&out[..hs]);
    out[16..20].copy_from_slice(&c.to_le_bytes());
    out
}

/// Initializes a 4 KiB x86-64 `boot_args` page before boot services exit.
pub fn init_boot_args(
    args: &str,
    dt_pa: u64,
    dt_len: u32,
    kaddr: u64,
    ksize: u32,
    kc_va: u64,
    est_pa: u64,
) -> Vec<u8> {
    let mut ba = vec![0u8; 4096];
    ba[0..2].copy_from_slice(&1u16.to_le_bytes());
    ba[2..4].copy_from_slice(&2u16.to_le_bytes());
    ba[4] = 64;
    let cl = args.as_bytes();
    let n = cl.len().min(1023);
    ba[8..8 + n].copy_from_slice(&cl[..n]);
    ba[1072..1076].copy_from_slice(&(dt_pa as u32).to_le_bytes());
    ba[1076..1080].copy_from_slice(&dt_len.to_le_bytes());
    ba[1080..1084].copy_from_slice(&(kaddr as u32).to_le_bytes());
    ba[1084..1088].copy_from_slice(&ksize.to_le_bytes());
    ba[1152..1160].copy_from_slice(&100_000_000u64.to_le_bytes());
    ba[1256..1264].copy_from_slice(&kc_va.to_le_bytes());
    ba[1104..1108].copy_from_slice(&(est_pa as u32).to_le_bytes());
    ba
}

/// Offset of `boot_args.VideoV1` (`Boot_VideoV1`, 32-bit `v_baseAddr`).
pub const BA_VIDEO_V1: usize = 1048;
/// Offset of `boot_args.Video` (`Boot_Video`, 64-bit `v_baseAddr` at +48). It sits right before
/// `apfsDataStart` (1248) and `KC_hdrs_vaddr` (1256).
pub const BA_VIDEO: usize = 1192;

/// Writes UEFI GOP framebuffer parameters into `boot_args`. `Video` (64-bit base) is always
/// filled; `VideoV1` only when the framebuffer is below 4 GiB, since its base is 32-bit. Laptops
/// with resizable/high BARs put the GOP framebuffer far above 4 GiB (0x7c00000000 and
/// 0x7e40000000 on a Ryzen 7 7735HS with RTX 4050 / Radeon 680M). Returns false for a missing
/// framebuffer.
pub fn set_boot_args_video(
    ba: &mut [u8],
    fb: u64,
    stride_pixels: u32,
    width: u32,
    height: u32,
    verbose: bool,
) -> bool {
    if ba.len() < BA_VIDEO + 56 || fb == 0 {
        return false;
    }
    let disp: u32 = if verbose { 2 } else { 1 };
    let row_bytes = stride_pixels * 4;
    let v = BA_VIDEO;
    ba[v..v + 4].copy_from_slice(&disp.to_le_bytes());
    ba[v + 4..v + 8].copy_from_slice(&row_bytes.to_le_bytes());
    ba[v + 8..v + 12].copy_from_slice(&width.to_le_bytes());
    ba[v + 12..v + 16].copy_from_slice(&height.to_le_bytes());
    ba[v + 16..v + 20].copy_from_slice(&32u32.to_le_bytes());
    ba[v + 48..v + 56].copy_from_slice(&fb.to_le_bytes());
    if fb < 0x1_0000_0000 {
        let v1 = BA_VIDEO_V1;
        ba[v1..v1 + 4].copy_from_slice(&(fb as u32).to_le_bytes());
        ba[v1 + 4..v1 + 8].copy_from_slice(&disp.to_le_bytes());
        ba[v1 + 8..v1 + 12].copy_from_slice(&row_bytes.to_le_bytes());
        ba[v1 + 12..v1 + 16].copy_from_slice(&width.to_le_bytes());
        ba[v1 + 16..v1 + 20].copy_from_slice(&height.to_le_bytes());
        ba[v1 + 20..v1 + 24].copy_from_slice(&32u32.to_le_bytes());
    }
    true
}

/// Sorts UEFI memory map descriptors by physical start address and clears `EFI_MEMORY_RUNTIME`.
pub fn prepare_efi_memory_map(raw: &mut [u8], desc_size: usize) {
    if desc_size < 40 || desc_size > 128 {
        return;
    }
    let n = raw.len() / desc_size;
    let mut tmp = [0u8; 128];
    for i in 1..n {
        let mut j = i;
        while j > 0 {
            let a_off = (j - 1) * desc_size;
            let b_off = j * desc_size;
            let ka = u64::from_le_bytes(raw[a_off + 8..a_off + 16].try_into().unwrap());
            let kb = u64::from_le_bytes(raw[b_off + 8..b_off + 16].try_into().unwrap());
            if ka > kb {
                tmp[..desc_size].copy_from_slice(&raw[a_off..a_off + desc_size]);
                raw.copy_within(b_off..b_off + desc_size, a_off);
                raw[b_off..b_off + desc_size].copy_from_slice(&tmp[..desc_size]);
                j -= 1;
            } else {
                break;
            }
        }
    }
    let mut o = 0usize;
    while o + 40 <= raw.len() {
        let mut attr = u64::from_le_bytes(raw[o + 32..o + 40].try_into().unwrap());
        attr &= !(1u64 << 63);
        raw[o + 32..o + 40].copy_from_slice(&attr.to_le_bytes());
        o += desc_size;
    }
}

/// Patches the finalized EFI memory map metadata and total physical memory into `boot_args`.
pub fn finalize_boot_args_mmap(
    ba: &mut [u8],
    mmap_pa: u32,
    mmap_len: u32,
    desc_size: u32,
    desc_version: u32,
    phys_mem: u64,
) {
    ba[1032..1036].copy_from_slice(&mmap_pa.to_le_bytes());
    ba[1036..1040].copy_from_slice(&mmap_len.to_le_bytes());
    ba[1040..1044].copy_from_slice(&desc_size.to_le_bytes());
    ba[1044..1048].copy_from_slice(&desc_version.to_le_bytes());
    ba[1144..1152].copy_from_slice(&phys_mem.to_le_bytes());
}

/// Populates 7 pages (PML4, PDPT, 4x PD for 4 GiB 2 MiB identity pages, plus 32-bit GDT & GDTR).
pub fn write_identity_tables_and_gdt(buf: &mut [u8], tables_pa: u64) {
    assert!(buf.len() >= 7 * 4096);
    buf[..7 * 4096].fill(0);
    let write_u64 = |b: &mut [u8], off: usize, v: u64| {
        b[off..off + 8].copy_from_slice(&v.to_le_bytes());
    };
    write_u64(buf, 0, (tables_pa + 4096) | 3);
    for g in 0..4u64 {
        write_u64(buf, 4096 + g as usize * 8, (tables_pa + 8192 + g * 4096) | 3);
        let pd_off = 8192 + g as usize * 4096;
        for i in 0..512u64 {
            write_u64(
                buf,
                pd_off + i as usize * 8,
                (g * 0x4000_0000 + i * 0x20_0000) | 0x83,
            );
        }
    }
    let gdt_off = 6 * 4096;
    write_u64(buf, gdt_off, 0);
    write_u64(buf, gdt_off + 8, 0x00cf_9a00_0000_ffff);
    write_u64(buf, gdt_off + 16, 0x00cf_9200_0000_ffff);
    let gdtr_off = gdt_off + 0x40;
    buf[gdtr_off..gdtr_off + 2].copy_from_slice(&23u16.to_le_bytes());
    write_u64(buf, gdtr_off + 2, tables_pa + gdt_off as u64);
}

/// The kernel's msgbuf ring in write order (oldest first, from `bufx`), without NUL bytes.
pub fn ring_text(buf: &[u8], bufx: usize) -> Vec<u8> {
    let x = bufx.min(buf.len());
    buf[x..].iter().chain(&buf[..x]).copied().filter(|&b| b != 0).collect()
}
