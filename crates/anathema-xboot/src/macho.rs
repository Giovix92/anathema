use alloc::vec::Vec;

pub const KBASE: u64 = 0xffff_ff80_0000_0000;
pub const XKC_MAGIC: u64 = 0x434b_5841_4e41;
pub const MH_MAGIC_64: u32 = 0xfeed_facf;
pub const CPU_TYPE_X86_64: u32 = 0x0100_0007;
pub const LC_SEGMENT_64: u32 = 0x19;
pub const LC_UNIXTHREAD: u32 = 0x5;
pub const LC_FILESET_ENTRY: u32 = 0x8000_0035;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seg {
    pub pa: u64,
    pub vmsize: u64,
    pub off: u64,
    pub fsize: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kernel {
    pub segs: Vec<Seg>,
    pub entry_pa: u64,
    pub end_pa: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XkcHeader {
    pub base_va: u64,
    pub kext_bytes: u64,
    pub plist_off: u64,
    pub plist_len: u64,
    pub cc_start_va: u64,
    pub cc_kmod_va: u64,
    pub blob_len: u64,
}

pub fn rd32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn rd64(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(a)
}

/// Parses an x86-64 Mach-O kernel into physical load segments and entry point.
pub fn parse_kernel(k: &[u8]) -> Result<Kernel, &'static str> {
    if k.len() < 32 || rd32(k, 0) != MH_MAGIC_64 {
        return Err("not a 64-bit mach-o");
    }
    if rd32(k, 4) != CPU_TYPE_X86_64 {
        return Err("not an x86_64 kernel");
    }
    let ncmds = rd32(k, 16) as usize;
    let mut off = 32usize;
    let mut segs = Vec::new();
    let mut entry_va = 0u64;
    let mut end_pa = 0u64;
    for _ in 0..ncmds {
        if off > k.len() || k.len() - off < 8 {
            return Err("truncated load command");
        }
        let cmd = rd32(k, off);
        let size = rd32(k, off + 4) as usize;
        if size < 8 || k.len() - off < size {
            return Err("invalid load command size");
        }
        if cmd == LC_SEGMENT_64 {
            if size < 56 {
                return Err("truncated segment command");
            }
            let vmaddr = rd64(k, off + 24);
            let vmsize = rd64(k, off + 32);
            let fileoff = rd64(k, off + 40);
            let filesize = rd64(k, off + 48);
            if vmsize != 0 {
                if vmaddr < KBASE {
                    return Err("segment below the kernel base");
                }
                let take = filesize.min(vmsize);
                if take > k.len() as u64 || fileoff > k.len() as u64 - take {
                    return Err("segment data out of bounds");
                }
                let pa = vmaddr - KBASE;
                let seg_end = pa.checked_add(vmsize).ok_or("segment address overflow")?;
                end_pa = end_pa.max(seg_end);
                segs.push(Seg {
                    pa,
                    vmsize,
                    off: fileoff,
                    fsize: filesize,
                });
            }
        } else if cmd == LC_UNIXTHREAD {
            if size < 16 + 16 * 8 + 8 {
                return Err("truncated thread command");
            }
            entry_va = rd64(k, off + 16 + 16 * 8);
        }
        off += size;
    }
    if entry_va < KBASE {
        return Err("no entry point");
    }
    Ok(Kernel {
        segs,
        entry_pa: entry_va - KBASE,
        end_pa,
    })
}

/// Parses the 64-byte header at the start of `xkc.bin`.
pub fn parse_xkc_header(blob: &[u8]) -> Option<XkcHeader> {
    if blob.len() < 64 || rd64(blob, 0) != XKC_MAGIC {
        return None;
    }
    let base_va = rd64(blob, 8);
    let kext_bytes = rd64(blob, 16);
    let plist_off = rd64(blob, 24);
    let plist_len = rd64(blob, 32);
    let cc_start_va = rd64(blob, 40);
    let cc_kmod_va = rd64(blob, 48);
    let blob_len = rd64(blob, 56);
    if base_va < KBASE || blob_len > (blob.len() - 64) as u64 {
        return None;
    }
    Some(XkcHeader {
        base_va,
        kext_bytes,
        plist_off,
        plist_len,
        cc_start_va,
        cc_kmod_va,
        blob_len,
    })
}

/// Builds a minimal `MH_FILESET` header so the kernel takes its boot kernel collection paths.
pub fn fake_kc(info_addr: u64, info_size: u64) -> Vec<u8> {
    let mut h: Vec<u8> = Vec::new();
    let w32 = |h: &mut Vec<u8>, v: u32| h.extend_from_slice(&v.to_le_bytes());
    let w64 = |h: &mut Vec<u8>, v: u64| h.extend_from_slice(&v.to_le_bytes());
    w32(&mut h, MH_MAGIC_64);
    w32(&mut h, CPU_TYPE_X86_64);
    w32(&mut h, 3);
    w32(&mut h, 0xc); // MH_FILESET
    w32(&mut h, 4);
    w32(&mut h, 72 + 152 + 72 + 56);
    w32(&mut h, 0);
    w32(&mut h, 0);
    // LC_SEGMENT_64 __TEXT
    w32(&mut h, LC_SEGMENT_64);
    w32(&mut h, 72);
    let mut name = [0u8; 16];
    name[..6].copy_from_slice(b"__TEXT");
    h.extend_from_slice(&name);
    w64(&mut h, KBASE + 0x20_0000);
    w64(&mut h, 0x105_2000);
    w64(&mut h, 0);
    w64(&mut h, 0);
    w32(&mut h, 5);
    w32(&mut h, 5);
    w32(&mut h, 0);
    w32(&mut h, 0);
    // LC_SEGMENT_64 __PRELINK_INFO with an __info section: the kernel looks it up without a null check
    w32(&mut h, LC_SEGMENT_64);
    w32(&mut h, 72 + 80);
    let mut pn = [0u8; 16];
    pn[..14].copy_from_slice(b"__PRELINK_INFO");
    h.extend_from_slice(&pn);
    w64(
        &mut h,
        if info_size > 0 {
            info_addr
        } else {
            KBASE + 0x20_0000 + 0x105_2000
        },
    );
    w64(&mut h, (info_size + 0xfff) & !0xfff);
    w64(&mut h, 0);
    w64(&mut h, 0);
    w32(&mut h, 3);
    w32(&mut h, 3);
    w32(&mut h, 1);
    w32(&mut h, 0);
    let mut sn = [0u8; 16];
    sn[..6].copy_from_slice(b"__info");
    h.extend_from_slice(&sn);
    h.extend_from_slice(&pn);
    w64(
        &mut h,
        if info_size > 0 {
            info_addr
        } else {
            KBASE + 0x20_0000 + 0x105_2000
        },
    );
    w64(&mut h, info_size);
    w32(&mut h, 0);
    w32(&mut h, 0);
    w32(&mut h, 0);
    w32(&mut h, 0);
    w32(&mut h, 0);
    w32(&mut h, 0);
    w32(&mut h, 0);
    w32(&mut h, 0);
    // LC_SEGMENT_64 __LINKEDIT (empty): the kernel jettisons the collection's linkedit segment and
    // panics if the header has none
    w32(&mut h, LC_SEGMENT_64);
    w32(&mut h, 72);
    let mut ln = [0u8; 16];
    ln[..10].copy_from_slice(b"__LINKEDIT");
    h.extend_from_slice(&ln);
    w64(&mut h, KBASE + 0x20_0000 + 0x105_2000);
    w64(&mut h, 0);
    w64(&mut h, 0);
    w64(&mut h, 0);
    w32(&mut h, 1);
    w32(&mut h, 1);
    w32(&mut h, 0);
    w32(&mut h, 0);
    // LC_FILESET_ENTRY com.apple.kernel
    w32(&mut h, LC_FILESET_ENTRY);
    w32(&mut h, 56);
    w64(&mut h, KBASE + 0x20_0000);
    w64(&mut h, 0);
    w32(&mut h, 32);
    w32(&mut h, 0);
    let mut id = [0u8; 24];
    id[..16].copy_from_slice(b"com.apple.kernel");
    h.extend_from_slice(&id);
    h
}

/// Updates `__PRELINK_TEXT` in an in-memory Mach-O kernel header to cover the staged kext block.
pub fn patch_prelink_text_segment(hdr: &mut [u8], base_va: u64, vmsize: u64) -> bool {
    if hdr.len() < 32 || rd32(hdr, 0) != MH_MAGIC_64 {
        return false;
    }
    let ncmds = rd32(hdr, 16) as usize;
    let mut o = 32usize;
    for _ in 0..ncmds {
        if o > hdr.len() || hdr.len() - o < 8 {
            return false;
        }
        let cmd = rd32(hdr, o);
        let sz = rd32(hdr, o + 4) as usize;
        if sz < 8 || hdr.len() - o < sz {
            return false;
        }
        if cmd == LC_SEGMENT_64 && sz >= 40 && &hdr[o + 8..o + 23] == b"__PRELINK_TEXT\0" {
            hdr[o + 24..o + 32].copy_from_slice(&base_va.to_le_bytes());
            hdr[o + 32..o + 40].copy_from_slice(&vmsize.to_le_bytes());
            return true;
        }
        o += sz;
    }
    false
}

/// Looks up defined symbols by exact name in the kernel's LC_SYMTAB; returns each name's VA, or None.
/// Out-of-range tables or names give None instead of panicking.
pub fn find_symbols(k: &[u8], names: &[&str]) -> Vec<Option<u64>> {
    let mut out = alloc::vec![None; names.len()];
    if k.len() < 32 || rd32(k, 0) != MH_MAGIC_64 {
        return out;
    }
    let (mut off, ncmds) = (32usize, rd32(k, 16) as usize);
    for _ in 0..ncmds {
        if off + 8 > k.len() {
            break;
        }
        let (cmd, size) = (rd32(k, off), rd32(k, off + 4) as usize);
        if cmd == 0x2 && off + 24 <= k.len() {
            let (symoff, nsyms) = (rd32(k, off + 8) as usize, rd32(k, off + 12) as usize);
            let (stroff, strsize) = (rd32(k, off + 16) as usize, rd32(k, off + 20) as usize);
            let Some(strs) = k.get(stroff..stroff.saturating_add(strsize)) else { return out };
            for i in 0..nsyms {
                let e = symoff + i * 16;
                let Some(ent) = k.get(e..e + 16) else { break };
                let (strx, ty) = (rd32(ent, 0) as usize, ent[4]);
                if ty & 0x0e != 0x0e {
                    continue; // only N_SECT (defined in a section)
                }
                let Some(rest) = strs.get(strx..) else { continue };
                let name = &rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())];
                for (j, want) in names.iter().enumerate() {
                    if out[j].is_none() && name == want.as_bytes() {
                        out[j] = Some(rd64(ent, 8));
                    }
                }
            }
        }
        if size == 0 {
            break;
        }
        off += size;
    }
    out
}
