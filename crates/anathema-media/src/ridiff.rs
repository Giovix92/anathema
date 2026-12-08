//! `RIDIFF10` cryptex images (`cryptex-system-x86_64`, `cryptex-app` in the macOS update zip).
//!
//! # Format
//!
//! ```text
//! 0x00 "RIDIFF10"
//! 0x08 u16 variants (1)          0x0a u64 flags
//! 0x12 u64 control count         0x1a u32 excess space
//! 0x1e u64 metadata offset       0x26 u64 controls offset
//! 0x2e u64 patch data offset[variants], then u64 end of the patch data
//! ```
//!
//! The three sections are pbzx streams. The metadata is a 32-byte digest, then u64 image size,
//! u64 (24), u64 extent count, u64 fork count, the extents (u64 offset, u64 size), then per fork:
//! u64 uncompressed size, u64 compressed size, u64 variant, u64 first extent, u64 extent count,
//! u8 algorithm (14, the decmpfs LZBITMAP resource fork), and one (u64 offset, u32 size) per 64 KiB
//! chunk of the compressed fork.
//!
//! The patch data is every fork's uncompressed bytes, in fork order, then the APFS image from front
//! to back without the forks' extents. The image is read here with those extents zeroed, and [`Decoded::forks`] maps each
//! fork's first extent to its uncompressed data, which [`crate::apfs::Container::set_forks`] serves
//! in place of decompressing the resource fork. Apple's compressor is never needed.

use crate::kdk::pbzx::Pbzx;
use crate::readat::{le16, le64, FileAt, ReadAt};
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub const PATCH: &str = "patch.bin";
pub const META: &str = "meta.bin";

struct Header {
    meta: u64,
    controls: u64,
    patch: u64,
    end: u64,
}

fn header(raw: &Path) -> Result<Header> {
    let mut h = [0u8; 0x3e];
    File::open(raw)?.read_exact(&mut h)?;
    ensure!(&h[..8] == b"RIDIFF10", "not a RIDIFF10 image");
    ensure!(le16(&h, 8) == 1, "RIDIFF10 with {} variants", le16(&h, 8));
    ensure!(le64(&h, 0x12) == 1, "RIDIFF10 with {} controls", le64(&h, 0x12));
    Ok(Header { meta: le64(&h, 0x1e), controls: le64(&h, 0x26), patch: le64(&h, 0x2e), end: le64(&h, 0x36) })
}

fn section(raw: &Path, start: u64, end: u64) -> Result<Pbzx> {
    let mut f = File::open(raw)?;
    f.seek(SeekFrom::Start(start))?;
    Pbzx::new(f.take(end - start), std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4))
}

/// Decodes `raw` into `dir`: `meta.bin` (the metadata) and `patch.bin` (the patch data).
pub fn decode(raw: &Path, dir: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<u64> {
    let h = header(raw)?;
    std::fs::create_dir_all(dir)?;
    let mut meta = Vec::new();
    section(raw, h.meta, h.controls)?.read_to_end(&mut meta)?;
    let mut ctl = Vec::new();
    section(raw, h.controls, h.patch)?.read_to_end(&mut ctl)?;
    ensure!(ctl.len() == 16 && le64(&ctl, 0) == 0, "unsupported RIDIFF10 controls");
    let want = le64(&ctl, 8);
    let m = Meta::parse(&meta)?;
    let expect = m.total - m.extents.iter().map(|e| e.1).sum::<u64>() + m.forks.iter().map(|f| f.size).sum::<u64>();
    ensure!(want == expect, "patch data is {want} bytes, the metadata implies {expect}");

    let tmp = dir.join("patch.part");
    let mut out = BufWriter::with_capacity(8 << 20, File::create(&tmp)?);
    let mut src = section(raw, h.patch, h.end)?;
    let mut buf = vec![0u8; 8 << 20];
    let mut n = 0u64;
    loop {
        let k = src.read(&mut buf)?;
        if k == 0 {
            break;
        }
        out.write_all(&buf[..k])?;
        n += k as u64;
        progress(n, want);
    }
    out.flush()?;
    drop(out);
    ensure!(n == want, "patch data decoded to {n} bytes, expected {want}");
    std::fs::write(dir.join(META), &meta)?;
    std::fs::rename(&tmp, dir.join(PATCH))?;
    Ok(n)
}

pub struct Fork {
    pub size: u64,
    pub first: usize,
    pub count: usize,
}

pub struct Meta {
    pub total: u64,
    pub extents: Vec<(u64, u64)>,
    pub forks: Vec<Fork>,
}

impl Meta {
    pub fn parse(m: &[u8]) -> Result<Meta> {
        ensure!(m.len() >= 64, "short RIDIFF10 metadata");
        let total = le64(m, 32);
        let ec = le64(m, 48) as usize;
        let fc = le64(m, 56) as usize;
        let mut o = 64;
        ensure!(m.len() >= o + ec * 16, "RIDIFF10 extents run past the metadata");
        let extents: Vec<_> = (0..ec).map(|i| (le64(m, o + i * 16), le64(m, o + i * 16 + 8))).collect();
        o += ec * 16;
        let mut forks = Vec::with_capacity(fc);
        for _ in 0..fc {
            ensure!(m.len() >= o + 41, "RIDIFF10 fork runs past the metadata");
            let size = le64(m, o);
            let first = le64(m, o + 24) as usize;
            let count = le64(m, o + 32) as usize;
            let alg = m[o + 40];
            ensure!(alg == 14, "RIDIFF10 fork algorithm {alg}");
            ensure!(count > 0 && first + count <= ec, "RIDIFF10 fork extents out of range");
            o += 41 + size.div_ceil(65536) as usize * 12;
            forks.push(Fork { size, first, count });
        }
        ensure!(o == m.len(), "RIDIFF10 metadata has {} trailing bytes", m.len() as i64 - o as i64);
        Ok(Meta { total, extents, forks })
    }
}

#[derive(Clone, Copy)]
enum Seg {
    Patch(u64),
    Zero,
}

/// The decoded image: a `ReadAt` over the APFS image with fork extents zeroed.
pub struct Image {
    patch: FileAt,
    segs: Vec<(u64, u64, Seg)>,
    size: u64,
}

pub struct Decoded {
    pub image: Image,
    /// Image byte offset of a fork's first extent -> (offset in `patch.bin`, uncompressed size).
    pub forks: HashMap<u64, (u64, u64)>,
    pub patch: FileAt,
}

pub fn open(dir: &Path) -> Result<Decoded> {
    let m = Meta::parse(&std::fs::read(dir.join(META)).context("meta.bin")?)?;
    let mut owned = vec![false; m.extents.len()];
    for f in &m.forks {
        for i in f.first..f.first + f.count {
            ensure!(!owned[i], "RIDIFF10 extent {i} belongs to two forks");
            owned[i] = true;
        }
    }
    let mut forks = HashMap::new();
    let mut pat = 0u64;
    for f in &m.forks {
        forks.insert(m.extents[f.first].0, (pat, f.size));
        pat += f.size;
    }
    let mut order: Vec<usize> = (0..m.extents.len()).collect();
    order.sort_by_key(|&i| m.extents[i].0);
    let mut segs = Vec::new();
    let mut img = 0u64;
    for i in order {
        let (off, len) = m.extents[i];
        ensure!(off >= img, "RIDIFF10 extents overlap at {off:#x}");
        if off > img {
            segs.push((img, off - img, Seg::Patch(pat)));
            pat += off - img;
        }
        segs.push((off, len, Seg::Zero));
        img = off + len;
    }
    ensure!(img <= m.total, "RIDIFF10 extents run past the image");
    if m.total > img {
        segs.push((img, m.total - img, Seg::Patch(pat)));
        pat += m.total - img;
    }
    let patch = FileAt::open(&dir.join(PATCH)).context("patch.bin")?;
    let have = patch.len();
    ensure!(have == pat, "patch.bin is {have} bytes, the metadata implies {pat}");
    Ok(Decoded { image: Image { patch: FileAt::open(&dir.join(PATCH))?, segs, size: m.total }, forks, patch })
}

impl ReadAt for Image {
    fn read_at(&self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        if off >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let i = self.segs.partition_point(|s| s.0 + s.1 <= off);
        let Some(&(start, len, seg)) = self.segs.get(i) else { return Ok(0) };
        let n = buf.len().min((start + len - off) as usize);
        match seg {
            Seg::Zero => {
                buf[..n].fill(0);
                Ok(n)
            }
            Seg::Patch(p) => self.patch.read_at(p + off - start, &mut buf[..n]),
        }
    }
    fn len(&self) -> u64 {
        self.size
    }
}

pub fn is_decoded(p: &Path) -> bool {
    p.join(META).is_file() && p.join(PATCH).is_file()
}

