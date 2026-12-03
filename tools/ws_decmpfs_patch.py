#!/usr/bin/env python3
"""Patch WindowServer inside a COPY of an APFS root image, in place, without mounting it read-write.

The Mac can't write the file (SIP "restricted" flag), but WindowServer is decmpfs-compressed (LZVN,
one 64K chunk, data in the resource fork), so one opcode byte of the compressed stream can be changed
directly in the image. A data extent has no checksum in APFS, so nothing else needs fixing and the
size stays the same. The search finds a single byte whose edit changes the decompressed file ONLY
inside the two copies of the conclave-host entitlement key (XML and DER), and prints the edit.

macOS only (libcompression). Inputs are read-only copies of Apple files; nothing is mounted rw.

    # 1. mount a copy of the image read-only, extract the resource fork and the decompressed binary
    #    cp $MNT/.../Resources/WindowServer/..namedfork/rsrc ws.rsrc ; cat $MNT/.../WindowServer > ws.bin
    # 2. python3 -I ws_decmpfs_patch.py ws.rsrc ws.bin image_copy.img   (patches image_copy.img)
"""
import ctypes
import mmap
import struct
import sys

KEY = b"com.apple.private.exclaves.conclave-host"
lib = ctypes.CDLL("/usr/lib/libcompression.dylib")


def lzvn(buf, n):
    dst = ctypes.create_string_buffer(n)
    r = lib.compression_decode_buffer(dst, n, bytes(buf), len(buf), None, 0x900)
    return dst.raw[:r]


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    rsrc, binpath, img = sys.argv[1:]
    rs = open(rsrc, "rb").read()
    orig = open(binpath, "rb").read()
    off0, total = struct.unpack("<II", rs[:8])
    assert off0 == 8 and total == len(rs), "not a single-chunk lzvn rsrc table"
    chunk = bytearray(rs[8:])
    assert lzvn(chunk, len(orig)) == orig, "rsrc does not decode to the given binary"
    spans, i = [], -1
    while (i := orig.find(KEY, i + 1)) >= 0:
        spans.append((i, i + len(KEY)))
    assert len(spans) == 2, spans
    (a1, b1), (a2, b2) = spans
    best = None
    for p in range(len(chunk)):
        o = chunk[p]
        for v in range(256):
            if v == o:
                continue
            chunk[p] = v
            x = lzvn(chunk, len(orig))
            if len(x) != len(orig) or x == orig:
                continue
            if x[:a1] + orig[a1:b1] + x[b1:a2] + orig[a2:b2] + x[b2:] != orig:
                continue
            dist = sum(c != d for c, d in zip(KEY, x[a1:b1]))
            if x[a1:b1] == x[a2:b2] and (best is None or dist < best[0]):
                best = (dist, p, o, v, x[a1:b1])
        chunk[p] = o
    assert best, "no single-byte edit found"
    _, p, o, v, key = best
    print(f"edit chunk byte {p}: {o:#x} -> {v:#x}, key becomes {key.decode()}")
    with open(img, "r+b") as f:
        m = mmap.mmap(f.fileno(), 0)
        pos = m.find(rs)
        assert pos >= 0 and m.find(rs, pos + 1) < 0, "resource fork not found exactly once in the image"
        at = pos + 8 + p
        assert m[at] == o
        m[at] = v
        m.flush()
    print(f"patched {img} at byte {at}")


if __name__ == "__main__":
    main()
