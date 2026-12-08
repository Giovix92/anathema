//! Writes an APFS volume as an Apple Archive that `aa extract` restores: files uncompressed, with
//! owner, mode, BSD flags (less `UF_COMPRESSED`), mtime and the xattrs APFS does not use
//! internally. Hard links are written as separate copies.

use crate::apfs::{Inode, Volume};
use anyhow::{ensure, Result};
use std::io::Write;

const UF_COMPRESSED: u32 = 0x20;
const INTERNAL_XATTRS: [&str; 3] = ["com.apple.decmpfs", "com.apple.ResourceFork", "com.apple.fs.symlink"];

#[derive(Default, Debug)]
pub struct Report {
    pub dirs: u64,
    pub files: u64,
    pub symlinks: u64,
    pub skipped: u64,
    pub hardlinked: u64,
    pub bytes: u64,
}

struct Header(Vec<u8>);

impl Header {
    fn new() -> Self {
        Header(b"AA01\0\0".to_vec())
    }
    fn key(&mut self, k: &str, t: u8) {
        self.0.extend_from_slice(k.as_bytes());
        self.0.push(t);
    }
    fn uint(&mut self, k: &str, v: u64, w: u8) {
        self.key(k, b'0' + w);
        self.0.extend_from_slice(&v.to_le_bytes()[..w as usize]);
    }
    fn str(&mut self, k: &str, v: &str) {
        self.key(k, b'P');
        self.0.extend_from_slice(&(v.len() as u16).to_le_bytes());
        self.0.extend_from_slice(v.as_bytes());
    }
    fn time(&mut self, k: &str, ns: u64) {
        self.key(k, b'T');
        self.0.extend_from_slice(&((ns / 1_000_000_000) as i64).to_le_bytes());
        self.0.extend_from_slice(&((ns % 1_000_000_000) as u32).to_le_bytes());
    }
    fn blob(&mut self, k: &str, n: u64) {
        self.key(k, b'C');
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    fn finish(mut self) -> Result<Vec<u8>> {
        ensure!(self.0.len() <= u16::MAX as usize, "apple archive header too large");
        let n = self.0.len() as u16;
        self.0[4..6].copy_from_slice(&n.to_le_bytes());
        Ok(self.0)
    }
}

fn common(h: &mut Header, typ: u8, path: &str) {
    h.uint("TYP", typ as u64, 1);
    h.str("PAT", path);
}

fn attrs(h: &mut Header, i: &Inode) {
    h.uint("UID", i.uid as u64, 4);
    h.uint("GID", i.gid as u64, 4);
    h.uint("MOD", (i.mode & 0o7777) as u64, 2);
    h.uint("FLG", (i.bsd_flags & !UF_COMPRESSED) as u64, 4);
    h.time("MTM", i.mtime);
}

fn xattr_blob(v: &Volume, i: &Inode) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for name in v.xattr_names(i.id)? {
        if INTERNAL_XATTRS.contains(&name.as_str()) || name.starts_with("com.apple.fs.") && name != "com.apple.fs.firmlink" {
            continue;
        }
        let Some(val) = v.xattr(i.id, &name)? else { continue };
        let size = 4 + name.len() + 1 + val.len();
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(&val);
    }
    Ok(out)
}

struct Counter<'a>(&'a mut dyn Write, u64);

impl Write for Counter<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let n = self.0.write(b)?;
        self.1 += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Archives the tree under `root` (a directory path in the volume). Entry paths are `prefix`
/// joined with the path below `root`; `root` itself is written only when `prefix` is not empty.
pub fn write(v: &Volume, root: &str, prefix: &str, out: &mut dyn Write, tick: &mut dyn FnMut(&Report)) -> Result<Report> {
    let mut r = Report::default();
    let top = v.lookup(root, true)?;
    ensure!(top.is_dir(), "{root} is not a directory");
    let prefix = prefix.trim_matches('/');
    let join = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { format!("{a}/{b}") };
    let mut seen = std::collections::HashSet::new();
    if !prefix.is_empty() {
        let mut h = Header::new();
        common(&mut h, b'D', prefix);
        attrs(&mut h, &top);
        out.write_all(&h.finish()?)?;
        r.dirs += 1;
    }
    let mut stack = vec![(prefix.to_string(), top.id)];
    while let Some((dir, id)) = stack.pop() {
        let mut entries = v.list_dir(id)?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        for d in entries {
            let path = join(&dir, &d.name);
            let i = v.inode(d.id)?;
            let mut h = Header::new();
            let xat = xattr_blob(v, &i)?;
            if i.is_dir() {
                common(&mut h, b'D', &path);
                attrs(&mut h, &i);
                if !xat.is_empty() {
                    h.blob("XAT", xat.len() as u64);
                }
                out.write_all(&h.finish()?)?;
                out.write_all(&xat)?;
                stack.push((path, d.id));
                r.dirs += 1;
            } else if i.is_symlink() {
                common(&mut h, b'L', &path);
                h.str("LNK", &v.readlink(&i)?);
                attrs(&mut h, &i);
                if !xat.is_empty() {
                    h.blob("XAT", xat.len() as u64);
                }
                out.write_all(&h.finish()?)?;
                out.write_all(&xat)?;
                r.symlinks += 1;
            } else if i.is_file() {
                if i.nlink > 1 && !seen.insert(i.id) {
                    r.hardlinked += 1;
                }
                let size = i.logical_size();
                common(&mut h, b'F', &path);
                attrs(&mut h, &i);
                h.blob("DAT", size);
                if !xat.is_empty() {
                    h.blob("XAT", xat.len() as u64);
                }
                out.write_all(&h.finish()?)?;
                let mut c = Counter(out, 0);
                v.write_file(&i, &mut c, &mut |_| {})?;
                ensure!(c.1 == size, "{path}: wrote {} bytes, the inode says {size}", c.1);
                out.write_all(&xat)?;
                r.files += 1;
                r.bytes += size;
            } else {
                r.skipped += 1;
            }
            tick(&r);
        }
    }
    Ok(r)
}
