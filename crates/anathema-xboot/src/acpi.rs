use alloc::vec;
use alloc::vec::Vec;

/// An ACPI0007 processor device under `\_SB.PLTF`: its name segment and its `_UID`, which is the
/// ACPI processor id the MADT local APIC entries refer to.
pub type PltfCpu = ([u8; 4], u8);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmlCpuScan {
    pub has_processor: bool,
    pub pltf_cpus: Vec<PltfCpu>,
}

/// Computes the byte-sum negation checksum required by ACPI tables.
pub fn acpi_sum(b: &[u8]) -> u8 {
    0u8.wrapping_sub(b.iter().fold(0u8, |a, &x| a.wrapping_add(x)))
}

/// Decodes an AML PkgLength at `at`: (package length, bytes the encoding itself takes).
fn pkg_length(b: &[u8], at: usize) -> Option<(usize, usize)> {
    let lead = *b.get(at)? as usize;
    let extra = lead >> 6;
    if extra == 0 {
        return Some((lead & 0x3f, 1));
    }
    let mut len = lead & 0x0f;
    for i in 0..extra {
        len |= (*b.get(at + 1 + i)? as usize) << (4 + 8 * i);
    }
    Some((len, 1 + extra))
}

fn is_name_seg(s: &[u8]) -> bool {
    s.len() == 4
        && (s[0].is_ascii_uppercase() || s[0] == b'_')
        && s[1..].iter().all(|&c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

/// Finds `Device (NAME)` objects in `body[lo..hi]`: (opcode offset, name, end of the package).
fn devices(body: &[u8], lo: usize, hi: usize) -> Vec<(usize, [u8; 4], usize)> {
    let mut out = Vec::new();
    let mut i = lo;
    while i + 2 < hi {
        if body[i] == 0x5b && body[i + 1] == 0x82 {
            if let Some((len, n)) = pkg_length(body, i + 2) {
                let name_at = i + 2 + n;
                if name_at + 4 <= hi && is_name_seg(&body[name_at..name_at + 4]) && i + 2 + len <= body.len() {
                    out.push((i, body[name_at..name_at + 4].try_into().unwrap(), i + 2 + len));
                }
            }
        }
        i += 1;
    }
    out
}

/// Decodes the integer of `Name (_UID, x)` at `at` (the byte after `_UID`).
fn aml_small_int(b: &[u8], at: usize) -> Option<u8> {
    match *b.get(at)? {
        0x00 => Some(0),
        0x01 => Some(1),
        0x0a => b.get(at + 1).copied(),
        0x0b | 0x0c => {
            let v = u16::from_le_bytes([*b.get(at + 1)?, *b.get(at + 2)?]);
            u8::try_from(v).ok()
        }
        _ => None,
    }
}

/// Scans an AML table (DSDT or SSDT) for legacy `Processor` opcodes and for the ACPI0007 processor
/// devices inside `Device (PLTF)`. AMD boards and laptops name these differently (`C000`.. on B550
/// desktops, `P000`.. on an ASUS TUF A15 with a Ryzen 7 7735HS), so the names and `_UID`s are read
/// from the table rather than assumed.
pub fn scan_aml_for_cpus(aml: &[u8]) -> AmlCpuScan {
    let mut scan = AmlCpuScan { has_processor: false, pltf_cpus: Vec::new() };
    if aml.len() <= 36 {
        return scan;
    }
    let body = &aml[36..];
    scan.has_processor = body.windows(2).any(|w| w == [0x5b, 0x83]);
    let all = devices(body, 0, body.len());
    let Some(&(pl, _, pend)) = all.iter().find(|d| &d.1 == b"PLTF") else {
        return scan;
    };
    for (at, name, end) in all.into_iter().filter(|d| d.0 > pl && d.0 < pend) {
        let dev = &body[at..end.min(at + 96)];
        let hid = dev.windows(15).any(|w| w == b"\x08_HID\x0dACPI0007\x00");
        if !hid {
            continue;
        }
        let idx = scan.pltf_cpus.len() as u8;
        let uid = dev
            .windows(5)
            .position(|w| w == b"\x08_UID")
            .and_then(|p| aml_small_int(dev, p + 5))
            .unwrap_or(idx);
        if scan.pltf_cpus.len() < 32 {
            scan.pltf_cpus.push((name, uid));
        }
    }
    scan
}

/// Builds an ACPI SSDT declaring `Processor` aliases (`PR00`..`PRnn`) under `\_SB_`, one per
/// `\_SB.PLTF` ACPI0007 device, each with that device's `_UID` as its processor id so AppleACPICPU
/// can pair it with the MADT entry.
pub fn build_amd_cpu_ssdt(cpus: &[PltfCpu]) -> Vec<u8> {
    let mut scope: Vec<u8> = b"\\_SB_".to_vec();
    for (i, (name, uid)) in cpus.iter().take(32).enumerate() {
        scope.extend_from_slice(&[
            0x5b,
            0x83,
            27,
            b'P',
            b'R',
            b'0' + (i / 10) as u8,
            b'0' + (i % 10) as u8,
            *uid,
            0x10,
            0x08,
            0,
            0,
            6,
        ]);
        scope.extend_from_slice(&[0xa4, b'\\', 0x2f, 3]);
        scope.extend_from_slice(b"_SB_PLTF");
        scope.extend_from_slice(name);
    }
    let plen = scope.len() + 2;
    let mut ssdt = vec![0u8; 36];
    ssdt[..4].copy_from_slice(b"SSDT");
    ssdt[8] = 2;
    ssdt[10..16].copy_from_slice(b"ANTHMA");
    ssdt[16..20].copy_from_slice(b"CPUR");
    ssdt[24] = 1;
    ssdt[28..32].copy_from_slice(b"ANTH");
    ssdt[32] = 1;
    ssdt.extend_from_slice(&[0x10, 0x40 | (plen & 15) as u8, (plen >> 4) as u8]);
    ssdt.extend_from_slice(&scope);
    let l = ssdt.len() as u32;
    ssdt[4..8].copy_from_slice(&l.to_le_bytes());
    ssdt[9] = acpi_sum(&ssdt);
    ssdt
}

/// Returns a copy of `xsdt` with `table_addr` appended and its length and checksum updated.
pub fn append_table_to_xsdt(xsdt: &[u8], table_addr: u64) -> Option<Vec<u8>> {
    if xsdt.len() < 36 || &xsdt[..4] != b"XSDT" {
        return None;
    }
    let mut nx = xsdt.to_vec();
    nx.extend_from_slice(&table_addr.to_le_bytes());
    let l = nx.len() as u32;
    nx[4..8].copy_from_slice(&l.to_le_bytes());
    nx[9] = 0;
    nx[9] = acpi_sum(&nx);
    Some(nx)
}

/// Updates an ACPI 2.0 RSDP's XSDT address and extended checksum in place.
pub fn update_rsdp_xsdt(rsdp: &mut [u8], new_xsdt_addr: u64) -> bool {
    if rsdp.len() < 36 || rsdp[15] < 2 {
        return false;
    }
    rsdp[24..32].copy_from_slice(&new_xsdt_addr.to_le_bytes());
    rsdp[32] = 0;
    rsdp[32] = acpi_sum(&rsdp[..36]);
    true
}
