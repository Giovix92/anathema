//! Apple Archive reader: a small archive made by `aa archive -a none` (tests/fixtures/small.aa,
//! made from a few files of our own) and hand-built ones for orders and types `aa` does not emit.

use anathema_media::aa::{self, Kind, Reader, Value, Xattr};
use std::io::Read;

const SMALL: &[u8] = include_bytes!("fixtures/small.aa");

fn field(out: &mut Vec<u8>, key: &[u8; 4], val: &[u8]) {
    out.extend_from_slice(key);
    out.extend_from_slice(val);
}

fn entry(magic: &[u8; 4], fields: &[u8], blobs: &[&[u8]]) -> Vec<u8> {
    let mut v = magic.to_vec();
    v.extend_from_slice(&((fields.len() + 6) as u16).to_le_bytes());
    v.extend_from_slice(fields);
    for b in blobs {
        v.extend_from_slice(b);
    }
    v
}

#[test]
fn reads_aa_fixture() {
    let mut r = Reader::new(SMALL);
    let mut seen = Vec::new();
    while let Some(e) = r.next_entry().unwrap() {
        let mut data = Vec::new();
        r.read_to_end(&mut data).unwrap();
        let x = r.xattrs().unwrap().to_vec();
        seen.push((e, data, x));
    }
    let paths: Vec<&str> = seen.iter().map(|s| s.0.path.as_str()).collect();
    assert_eq!(paths, ["", "d", "d/a.txt", "d/empty", "d/link", "d/run.sh"]);
    assert_eq!(seen[0].0.kind, Kind::Dir);
    assert_eq!(seen[1].0.mode, Some(0o755));
    let a = &seen[2];
    assert_eq!(a.0.kind, Kind::File);
    assert_eq!(a.0.mode, Some(0o644));
    assert_eq!(a.0.uid, Some(501));
    assert_eq!(a.0.gid, Some(0));
    assert_eq!(a.0.flags, Some(0));
    assert_eq!(a.0.data_len, 9);
    assert_eq!(a.0.xattr_len, 0x2c);
    let m = a.0.mtime.unwrap();
    assert_eq!((m.secs, m.nanos), (0x6b1645bf, 0x01de5033));
    assert_eq!(a.1, b"hello aa\n");
    assert_eq!(
        a.2,
        [Xattr { name: "com.test.one".into(), value: b"valueone".to_vec() }, Xattr { name: "com.test.two".into(), value: b"v2".to_vec() }]
    );
    assert!(seen[3].1.is_empty() && seen[3].0.data_len == 0);
    assert_eq!(seen[4].0.kind, Kind::Symlink);
    assert_eq!(seen[4].0.link.as_deref(), Some("a.txt"));
    assert_eq!(seen[5].0.mode, Some(0o755));
    assert_eq!(seen[5].1, b"#!/bin/sh\n");
    assert_eq!(r.entries(), 6);
}

#[test]
fn skips_unread_data_and_xattrs() {
    let mut n = 0;
    let count = aa::for_each(SMALL, |e, _r| {
        n += 1;
        assert!(!e.fields.is_empty());
        Ok(())
    })
    .unwrap();
    assert_eq!((count, n), (6, 6));
}

#[test]
fn xattr_blob_before_data_and_yaa_magic() {
    let mut f = Vec::new();
    field(&mut f, b"TYP1", b"F");
    field(&mut f, b"PATP", &[1, 0, b'x']);
    field(&mut f, b"UID4", &70000u32.to_le_bytes());
    field(&mut f, b"SIZ8", &3u64.to_le_bytes());
    field(&mut f, b"SH2H", &[7u8; 32]);
    field(&mut f, b"XATB", &8u32.to_le_bytes());
    field(&mut f, b"ACLC", &2u64.to_le_bytes());
    field(&mut f, b"DATB", &3u32.to_le_bytes());
    field(&mut f, b"FLAF", &[]);
    let mut xat = 8u32.to_le_bytes().to_vec();
    xat.extend_from_slice(b"n\0vv");
    let mut stream = entry(b"YAA1", &f, &[&xat, b"zz", b"abc"]);
    let mut g = Vec::new();
    field(&mut g, b"TYP1", b"D");
    field(&mut g, b"PATP", &[1, 0, b'y']);
    stream.extend(entry(b"AA01", &g, &[]));
    let mut r = Reader::new(&stream[..]);
    let e = r.next_entry().unwrap().unwrap();
    assert_eq!((e.path.as_str(), e.uid, e.size, e.data_len, e.xattr_len), ("x", Some(70000), Some(3), 3, 8));
    assert_eq!(e.field("SH2"), Some(&Value::Hash(vec![7; 32])));
    assert_eq!(e.field("FLA"), Some(&Value::Flag));
    // xattrs came ahead of the data, so they are there without reading it
    assert_eq!(r.xattrs().unwrap(), [Xattr { name: "n".into(), value: b"vv".to_vec() }]);
    let mut d = String::new();
    r.read_to_string(&mut d).unwrap();
    assert_eq!(d, "abc");
    assert_eq!(r.next_entry().unwrap().unwrap().path, "y");
    assert!(r.next_entry().unwrap().is_none());
}

#[test]
fn rejects_damage() {
    assert!(Reader::new(&b"ZZ01\x06\x00"[..]).next_entry().is_err());
    assert!(aa::for_each(&SMALL[..SMALL.len() - 3], |_, _| Ok(())).is_err());
    assert!(Reader::new(&SMALL[..4]).next_entry().is_err());
    let mut bad = Vec::new();
    field(&mut bad, b"ABC?", &[]);
    assert!(Reader::new(&entry(b"AA01", &bad, &[])[..]).next_entry().is_err());
}

#[test]
fn seconds_only_timestamp() {
    let mut f = Vec::new();
    field(&mut f, b"TYP1", b"F");
    field(&mut f, b"PATP", &[1, 0, b'x']);
    field(&mut f, b"MTMS", &0x6aed61afu64.to_le_bytes());
    let s = entry(b"YAA1", &f, &[]);
    let e = Reader::new(&s[..]).next_entry().unwrap().unwrap();
    assert_eq!(e.mtime, Some(aa::Timestamp { secs: 0x6aed61af, nanos: 0 }));
}
