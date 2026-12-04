//! SMBIOS copy with a Mac's identity. AppleSMBIOS publishes the platform's `model`, `product-name` and
//! `board-id` from the System (type 1) and Baseboard (type 2) product names, over whatever the device tree
//! root says, and the macOS installer checks those against its list of supported Macs. The loader copies the
//! firmware's tables, renames the two products and points the device tree's configuration table at the copy;
//! the firmware's own tables stay as they are.

use alloc::vec::Vec;

/// EFI configuration table GUIDs, in the byte order they have in memory.
pub const SMBIOS_GUID: [u8; 16] = [
    0x31, 0x2d, 0x9d, 0xeb, 0x88, 0x2d, 0xd3, 0x11, 0x9a, 0x16, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d,
];
pub const SMBIOS3_GUID: [u8; 16] = [
    0x44, 0x15, 0xfd, 0xf2, 0x94, 0x97, 0x2c, 0x4a, 0x99, 0x2e, 0xe5, 0xbb, 0xcf, 0x20, 0xe3, 0x94,
];

/// The identity to give the machine: a board ID (Mac-...) and optionally a model (MacBookPro16,1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub board_id: Vec<u8>,
    pub model: Option<Vec<u8>>,
}

fn token_ok(t: &[u8]) -> bool {
    !t.is_empty() && t.len() <= 64 && t.iter().all(|b| b.is_ascii_graphic())
}

/// Parses \anathema\xboardid: the board ID, then optionally the model, separated by whitespace.
pub fn parse_identity(s: &[u8]) -> Option<Identity> {
    let mut words = s.split(|b| b.is_ascii_whitespace()).filter(|w| !w.is_empty());
    let board_id = words.next()?;
    let model = words.next();
    if words.next().is_some() || !token_ok(board_id) || !model.map_or(true, token_ok) {
        return None;
    }
    Some(Identity { board_id: board_id.to_vec(), model: model.map(|m| m.to_vec()) })
}

/// A rewritten structure table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub bytes: Vec<u8>,
    pub count: u16,
    pub max_struct: u16,
    /// which products were renamed: (type 1, type 2)
    pub renamed: (bool, bool),
}

/// Copies the structure table up to and including the end-of-table structure (type 127), with the type 2
/// product (offset 5) set to `id.board_id` and, if `id.model` is given, the type 1 product (offset 5) set to
/// it. The new name is added as one more string of that structure, so nothing else moves. None if the table
/// is malformed.
pub fn rewrite_table(table: &[u8], id: &Identity) -> Option<Table> {
    let mut out = Vec::with_capacity(table.len() + 160);
    let (mut count, mut max_struct) = (0u16, 0u16);
    let mut renamed = (false, false);
    let mut off = 0usize;
    while off + 4 <= table.len() {
        let ty = table[off];
        let len = table[off + 1] as usize;
        if len < 4 || off + len > table.len() {
            return None;
        }
        // the string set: strings ending in NUL, then one more NUL (two NULs when there are none)
        let mut strings: Vec<&[u8]> = Vec::new();
        let mut p = off + len;
        loop {
            let rest = table.get(p..)?;
            let n = rest.iter().position(|&b| b == 0)?;
            if n == 0 {
                p += if strings.is_empty() { 2 } else { 1 };
                break;
            }
            strings.push(&rest[..n]);
            p += n + 1;
        }
        if p > table.len() {
            return None;
        }
        let new_name: Option<&[u8]> = match ty {
            1 if len > 5 => id.model.as_deref(),
            2 if len > 5 => Some(&id.board_id),
            _ => None,
        };
        let start = out.len();
        match new_name {
            Some(name) if strings.len() < 255 => {
                out.extend_from_slice(&table[off..off + len]);
                out[start + 5] = (strings.len() + 1) as u8;
                for s in &strings {
                    out.extend_from_slice(s);
                    out.push(0);
                }
                out.extend_from_slice(name);
                out.extend_from_slice(&[0, 0]);
                if ty == 1 {
                    renamed.0 = true;
                } else {
                    renamed.1 = true;
                }
            }
            _ => out.extend_from_slice(&table[off..p]),
        }
        count = count.checked_add(1)?;
        max_struct = max_struct.max(u16::try_from(out.len() - start).ok()?);
        off = p;
        if ty == 127 {
            return Some(Table { bytes: out, count, max_struct, renamed });
        }
    }
    // no end-of-table structure: keep what was there
    if count == 0 {
        return None;
    }
    Some(Table { bytes: out, count, max_struct, renamed })
}

fn checksum(b: &[u8]) -> u8 {
    0u8.wrapping_sub(b.iter().fold(0u8, |a, &x| a.wrapping_add(x)))
}

/// The SMBIOS 2.x entry point ("_SM_") and where its table is: (address, length).
pub fn eps2_table(eps: &[u8]) -> Option<(u64, usize)> {
    if eps.len() < 0x1f || &eps[..4] != b"_SM_" || &eps[0x10..0x15] != b"_DMI_" {
        return None;
    }
    let len = u16::from_le_bytes([eps[0x16], eps[0x17]]) as usize;
    let addr = u32::from_le_bytes(eps[0x18..0x1c].try_into().ok()?) as u64;
    Some((addr, len))
}

/// The SMBIOS 3 entry point ("_SM3_") and where its table is: (address, maximum length).
pub fn eps3_table(eps: &[u8]) -> Option<(u64, usize)> {
    if eps.len() < 0x18 || &eps[..5] != b"_SM3_" {
        return None;
    }
    let len = u32::from_le_bytes(eps[0x0c..0x10].try_into().ok()?) as usize;
    let addr = u64::from_le_bytes(eps[0x10..0x18].try_into().ok()?);
    Some((addr, len))
}

/// A copy of a 2.x entry point that describes `t` at `addr` (below 4 GB), checksums redone.
pub fn eps2_for(eps: &[u8], t: &Table, addr: u64) -> Option<Vec<u8>> {
    eps2_table(eps)?;
    let n = (eps[5] as usize).clamp(0x1f, eps.len());
    let mut e = eps[..n].to_vec();
    e[0x08..0x0a].copy_from_slice(&t.max_struct.to_le_bytes());
    e[0x16..0x18].copy_from_slice(&u16::try_from(t.bytes.len()).ok()?.to_le_bytes());
    e[0x18..0x1c].copy_from_slice(&u32::try_from(addr).ok()?.to_le_bytes());
    e[0x1c..0x1e].copy_from_slice(&t.count.to_le_bytes());
    e[0x15] = 0;
    e[0x15] = checksum(&e[0x10..0x1f]);
    e[4] = 0;
    e[4] = checksum(&e);
    Some(e)
}

/// A copy of an SMBIOS 3 entry point that describes `t` at `addr`, checksum redone.
pub fn eps3_for(eps: &[u8], t: &Table, addr: u64) -> Option<Vec<u8>> {
    eps3_table(eps)?;
    let n = (eps[6] as usize).clamp(0x18, eps.len());
    let mut e = eps[..n].to_vec();
    e[0x0c..0x10].copy_from_slice(&(t.bytes.len() as u32).to_le_bytes());
    e[0x10..0x18].copy_from_slice(&addr.to_le_bytes());
    e[5] = 0;
    e[5] = checksum(&e);
    Some(e)
}
