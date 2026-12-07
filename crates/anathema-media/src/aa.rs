//! Apple Archive ("AA01", and the older "YAA1") streaming reader, the format of the system payload
//! (`AssetData/payloadv2/payload.NNN`, after pbzx) in macOS installer assets.
//!
//! # Format
//!
//! An archive is a sequence of entries with no trailer. Each entry is a header, then the blobs the
//! header announces:
//!
//! ```text
//! "AA01" | u16 LE header size (counts the magic and this field) | fields...
//! field = 3-byte name | 1-byte type | value
//! ```
//!
//! Value by type character: `F` flag (no value), `1` `2` `4` `8` unsigned integer of that many
//! bytes (LE), `P` string (u16 length, bytes), `T` timestamp (i64 seconds, u32 nanoseconds), `S` timestamp of i64 seconds only,
//! `H` hash (20/32/48/64 bytes for `SH1`/`SH2`/`SH3`/`SH5`), `A` `B` `C` blob whose size is a
//! u16/u32/u64 in the header. The blobs' bytes follow the header in field order. `DAT` is the
//! file data and `XAT` the extended attributes (records of u32 LE size, NUL-terminated name,
//! value; the size counts itself). Files archived by `aa` list `DAT` before `XAT`, so the
//! xattrs come after the data in the stream.
//!
//! # API
//!
//! * [`Reader::new`] wraps any `Read`. [`Reader::next_entry`] returns the next [`Entry`] (or `None`
//!   at the end of the stream) and skips whatever of the previous entry was not read.
//! * [`Entry`] has the parsed common fields: `path`, `kind`, `mode`, `uid`, `gid`, `flags`,
//!   `mtime`/`btime`/`ctime`, `link` (symlink target), `size` (SIZ), `data_len`, `xattr_len`, and
//!   every field as raw [`Field`]s in `fields`.
//! * The `Reader` is itself a `Read` over the current entry's data (`DAT`); it returns 0 at the
//!   end of that entry. [`Reader::xattrs`] returns the parsed xattrs of the current entry; if they
//!   follow the data in the stream it first skips the unread rest of the data, so read the data
//!   first.
//! * [`for_each`] is the callback form: `f(&entry, &mut reader)` for every entry.
//!
//! ```ignore
//! aa::for_each(stream, |e, r| {
//!     if e.kind == aa::Kind::File {
//!         std::io::copy(r, &mut out)?;
//!         for x in r.xattrs()? { /* x.name, x.value */ }
//!     }
//!     Ok(())
//! })?;
//! ```

use anyhow::{anyhow, bail, Context, Result};
use std::io::{self, Read};

/// Largest blob read into memory (xattrs and other blobs read ahead of the data).
const MAX_MEM_BLOB: u64 = 256 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Symlink,
    Fifo,
    CharDev,
    BlockDev,
    Socket,
    Whiteout,
    Metadata,
    Other(u8),
}

impl Kind {
    fn from_byte(b: u8) -> Kind {
        match b {
            b'F' => Kind::File,
            b'D' => Kind::Dir,
            b'L' => Kind::Symlink,
            b'P' => Kind::Fifo,
            b'C' => Kind::CharDev,
            b'B' => Kind::BlockDev,
            b'S' => Kind::Socket,
            b'W' => Kind::Whiteout,
            b'M' => Kind::Metadata,
            o => Kind::Other(o),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    pub secs: i64,
    pub nanos: u32,
}

/// A header field value. Blobs are reported by size only; their bytes follow the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Flag,
    Uint(u64),
    Str(String),
    Time(Timestamp),
    Hash(Vec<u8>),
    Blob(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The three-letter name, e.g. `PAT`.
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xattr {
    pub name: String,
    pub value: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Entry {
    /// The `PAT` field as stored (no leading `/` or `./` added or removed). Empty for the root.
    pub path: String,
    pub kind: Kind,
    /// Permission bits (`MOD`), including setuid/setgid/sticky.
    pub mode: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    /// BSD file flags (`FLG`).
    pub flags: Option<u64>,
    pub mtime: Option<Timestamp>,
    pub btime: Option<Timestamp>,
    pub ctime: Option<Timestamp>,
    /// Symlink target (`LNK`).
    pub link: Option<String>,
    /// The `SIZ` field.
    pub size: Option<u64>,
    /// Bytes of file data in the stream (the `DAT` blob), 0 when there is none.
    pub data_len: u64,
    /// Bytes of the `XAT` blob, 0 when there are no xattrs.
    pub xattr_len: u64,
    /// Every header field in stream order.
    pub fields: Vec<Field>,
}

impl Entry {
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.iter().find(|f| f.name == name).map(|f| &f.value)
    }
}

fn hash_len(name: &str) -> Result<usize> {
    Ok(match name {
        "SH1" => 20,
        "SH2" => 32,
        "SH3" => 48,
        "SH5" => 64,
        _ => bail!("apple archive hash field {name} has an unknown size"),
    })
}

fn take<'a>(b: &'a [u8], p: &mut usize, n: usize) -> Result<&'a [u8]> {
    let s = b.get(*p..*p + n).ok_or_else(|| anyhow!("apple archive header field runs past the header"))?;
    *p += n;
    Ok(s)
}

fn uint(s: &[u8]) -> u64 {
    s.iter().rev().fold(0u64, |a, &b| (a << 8) | b as u64)
}

/// Parses a header body (after the magic and size). Returns the entry and its blobs in stream order.
fn parse_header(b: &[u8]) -> Result<(Entry, Vec<(String, u64)>)> {
    let mut e = Entry {
        path: String::new(),
        kind: Kind::Other(0),
        mode: None,
        uid: None,
        gid: None,
        flags: None,
        mtime: None,
        btime: None,
        ctime: None,
        link: None,
        size: None,
        data_len: 0,
        xattr_len: 0,
        fields: Vec::new(),
    };
    let mut blobs = Vec::new();
    let mut p = 0usize;
    while p < b.len() {
        let key = take(b, &mut p, 4)?;
        let name = std::str::from_utf8(&key[..3]).ok().filter(|n| n.is_ascii()).ok_or_else(|| anyhow!("apple archive field name is not ascii"))?.to_string();
        let value = match key[3] {
            b'F' => Value::Flag,
            t @ (b'1' | b'2' | b'4' | b'8') => Value::Uint(uint(take(b, &mut p, (t - b'0') as usize)?)),
            b'P' => {
                let n = uint(take(b, &mut p, 2)?) as usize;
                Value::Str(String::from_utf8_lossy(take(b, &mut p, n)?).into_owned())
            }
            b'T' => {
                let s = take(b, &mut p, 12)?;
                Value::Time(Timestamp { secs: uint(&s[..8]) as i64, nanos: uint(&s[8..]) as u32 })
            }
            b'S' => Value::Time(Timestamp { secs: uint(take(b, &mut p, 8)?) as i64, nanos: 0 }),
            b'H' => Value::Hash(take(b, &mut p, hash_len(&name)?)?.to_vec()),
            t @ (b'A' | b'B' | b'C') => {
                let n = uint(take(b, &mut p, 2 << (t - b'A'))?);
                blobs.push((name.clone(), n));
                Value::Blob(n)
            }
            t => bail!("apple archive field {name} has unknown type {:?}", t as char),
        };
        match (name.as_str(), &value) {
            ("TYP", Value::Uint(v)) => e.kind = Kind::from_byte(*v as u8),
            ("PAT", Value::Str(s)) => e.path = s.clone(),
            ("LNK", Value::Str(s)) => e.link = Some(s.clone()),
            ("UID", Value::Uint(v)) => e.uid = Some(*v as u32),
            ("GID", Value::Uint(v)) => e.gid = Some(*v as u32),
            ("MOD", Value::Uint(v)) => e.mode = Some(*v as u32),
            ("FLG", Value::Uint(v)) => e.flags = Some(*v),
            ("SIZ", Value::Uint(v)) => e.size = Some(*v),
            ("MTM", Value::Time(t)) => e.mtime = Some(*t),
            ("BTM", Value::Time(t)) => e.btime = Some(*t),
            ("CTM", Value::Time(t)) => e.ctime = Some(*t),
            ("DAT", Value::Blob(n)) => e.data_len = *n,
            ("XAT", Value::Blob(n)) => e.xattr_len = *n,
            _ => {}
        }
        e.fields.push(Field { name, value });
    }
    Ok((e, blobs))
}

fn parse_xattrs(b: &[u8]) -> Result<Vec<Xattr>> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < b.len() {
        let head = b.get(p..p + 4).ok_or_else(|| anyhow!("apple archive xattr record truncated"))?;
        let size = uint(head) as usize;
        let rec = (size >= 5).then(|| b.get(p + 4..p + size)).flatten().ok_or_else(|| anyhow!("apple archive xattr record has size {size}"))?;
        let nul = rec.iter().position(|&c| c == 0).ok_or_else(|| anyhow!("apple archive xattr name has no terminator"))?;
        out.push(Xattr { name: String::from_utf8_lossy(&rec[..nul]).into_owned(), value: rec[nul + 1..].to_vec() });
        p += size;
    }
    Ok(out)
}

/// Streaming reader over an Apple Archive. See the module docs.
pub struct Reader<R: Read> {
    inner: R,
    data_left: u64,
    /// Blobs after `DAT` that are still in the stream.
    tail: Vec<(String, u64)>,
    xattrs: Option<Vec<Xattr>>,
    entries: u64,
}

impl<R: Read> Reader<R> {
    pub fn new(inner: R) -> Self {
        Reader { inner, data_left: 0, tail: Vec::new(), xattrs: None, entries: 0 }
    }

    /// Entries returned so far.
    pub fn entries(&self) -> u64 {
        self.entries
    }

    fn discard(&mut self, mut n: u64) -> Result<()> {
        let mut buf = [0u8; 16 << 10];
        while n > 0 {
            let k = buf.len().min(n as usize);
            let got = self.inner.read(&mut buf[..k]).context("reading apple archive")?;
            if got == 0 {
                bail!("apple archive ends inside an entry");
            }
            n -= got as u64;
        }
        Ok(())
    }

    fn blob_bytes(&mut self, n: u64) -> Result<Vec<u8>> {
        if n > MAX_MEM_BLOB {
            bail!("apple archive blob of {n} bytes is too large to hold in memory");
        }
        let mut v = vec![0u8; n as usize];
        self.inner.read_exact(&mut v).context("apple archive ends inside an entry")?;
        Ok(v)
    }

    fn skip_rest(&mut self) -> Result<()> {
        let n = std::mem::take(&mut self.data_left);
        self.discard(n)?;
        for (_, n) in std::mem::take(&mut self.tail) {
            self.discard(n)?;
        }
        Ok(())
    }

    /// The next entry, or `None` at the end of the stream. Skips what is left of the previous one.
    pub fn next_entry(&mut self) -> Result<Option<Entry>> {
        self.skip_rest()?;
        self.xattrs = None;
        let mut head = [0u8; 6];
        let mut got = 0;
        while got < head.len() {
            match self.inner.read(&mut head[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e).context("reading apple archive"),
            }
        }
        if got == 0 {
            return Ok(None);
        }
        if got < head.len() {
            bail!("apple archive ends inside an entry header");
        }
        if &head[..4] != b"AA01" && &head[..4] != b"YAA1" {
            bail!("bad apple archive magic {:02x?} after {} entries", &head[..4], self.entries);
        }
        let size = u16::from_le_bytes([head[4], head[5]]) as usize;
        if size < 6 {
            bail!("apple archive header size {size} is too small");
        }
        let mut body = vec![0u8; size - 6];
        self.inner.read_exact(&mut body).context("apple archive ends inside an entry header")?;
        let (entry, blobs) = parse_header(&body).with_context(|| format!("apple archive entry {}", self.entries))?;
        // blobs ahead of the data are read now, the ones after it stay in the stream
        let mut seen_data = false;
        for (name, n) in blobs {
            if seen_data {
                self.tail.push((name, n));
            } else if name == "DAT" {
                seen_data = true;
                self.data_left = n;
            } else if name == "XAT" {
                let b = self.blob_bytes(n)?;
                self.xattrs = Some(parse_xattrs(&b).with_context(|| entry.path.clone())?);
            } else {
                self.discard(n)?;
            }
        }
        self.entries += 1;
        Ok(Some(entry))
    }

    /// The current entry's extended attributes (empty when it has none). When they follow the
    /// data in the stream, the unread rest of the data is skipped first.
    pub fn xattrs(&mut self) -> Result<&[Xattr]> {
        if !self.tail.is_empty() {
            let n = std::mem::take(&mut self.data_left);
            self.discard(n)?;
        }
        for (name, n) in std::mem::take(&mut self.tail) {
            if name == "XAT" {
                let b = self.blob_bytes(n)?;
                self.xattrs = Some(parse_xattrs(&b)?);
            } else {
                self.discard(n)?;
            }
        }
        Ok(self.xattrs.as_deref().unwrap_or(&[]))
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.data_left.min(usize::MAX as u64) as usize);
        if n == 0 {
            return Ok(0);
        }
        let got = self.inner.read(&mut buf[..n])?;
        if got == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "apple archive ends inside file data"));
        }
        self.data_left -= got as u64;
        Ok(got)
    }
}

/// Calls `f` for every entry with the reader positioned on its data. Returns the entry count.
pub fn for_each<R: Read>(r: R, mut f: impl FnMut(&Entry, &mut Reader<R>) -> Result<()>) -> Result<u64> {
    let mut rd = Reader::new(r);
    while let Some(e) = rd.next_entry()? {
        f(&e, &mut rd)?;
    }
    Ok(rd.entries())
}
