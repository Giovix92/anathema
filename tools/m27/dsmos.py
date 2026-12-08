#!/usr/bin/env python3
"""Apple's "Don't Steal Mac OS X" page protection, for anathema-xboot's DSMOS page hook.

usage: dsmos.py tables OUT [--key FILE]       write the Blowfish key schedule the loader reads (anathema/xdsmos.bin)
       dsmos.py check FILE                    exit 0 if FILE has a protected x86_64 segment
       dsmos.py decrypt IN OUT [--key FILE]   decrypt the protected pages of one file, for reading the code

Some macOS programs (loginwindow, SystemUIServer, mds) ship with __TEXT marked SG_PROTECTED_VERSION_1. On a Mac the
kernel decrypts those pages on fault through a hook the DSMOS kext registers with a key from the SMC. Without the hook
the page fault fails and the exec is killed (launchd shows OS_REASON_EXEC). tools/loadkexts.c registers a hook that
decrypts with the schedule this writes; the files and their signatures stay untouched.

Format (10.6 and later, magic 0x2e69cf40): the first three pages of the segment are plain, every later 4 KiB page is
Blowfish-CBC with a zero IV per page. Blowfish's tables are the hex digits of pi, computed here, so there is no
dependency. The 64-byte key is Apple's (the SMC keys OSK0 and OSK1 of any Mac). It is read from the KEY literal in
tools/m27/dsmos.c next to this script, or from --key FILE / ANATHEMA_DSMOS_KEY, and checked against KEY_SHA256.
"""
import hashlib
import os
import re
import struct
import sys

PAGE = 4096
BLOWFISH_MAGIC = 0x2E69CF40
SG_PROTECTED_VERSION_1 = 0x8
KEY_SHA256 = "5c0caad0974db5850bfcff8f1ce4839216cac63eea42e33f0b332bbf26f9c443"


def pi_words(n):
    bits = 32 * n + 64
    one = 1 << bits

    def arctan_inv(x):
        total = term = one // x
        x2, k, sign = x * x, 3, -1
        while term:
            term //= x2
            total += sign * (term // k)
            sign, k = -sign, k + 2
        return total

    frac = (16 * arctan_inv(5) - 4 * arctan_inv(239)) - 3 * one
    frac >>= 64
    return [(frac >> (32 * (n - 1 - i))) & 0xFFFFFFFF for i in range(n)]


class Blowfish:
    def __init__(self, key):
        w = pi_words(18 + 4 * 256)
        self.p = w[:18]
        self.s = [w[18 + 256 * i: 18 + 256 * (i + 1)] for i in range(4)]
        for i in range(18):
            k = 0
            for j in range(4):
                k = (k << 8) | key[(4 * i + j) % len(key)]
            self.p[i] ^= k
        l = r = 0
        for i in range(0, 18, 2):
            l, r = self._enc(l, r)
            self.p[i], self.p[i + 1] = l, r
        for s in self.s:
            for i in range(0, 256, 2):
                l, r = self._enc(l, r)
                s[i], s[i + 1] = l, r

    def _f(self, x):
        s0, s1, s2, s3 = self.s
        return ((((s0[x >> 24] + s1[(x >> 16) & 255]) & 0xFFFFFFFF) ^ s2[(x >> 8) & 255]) + s3[x & 255]) & 0xFFFFFFFF

    def _enc(self, l, r):
        p, f = self.p, self._f
        for i in range(16):
            l ^= p[i]
            r ^= f(l)
            l, r = r, l
        l, r = r, l
        return l ^ p[17], r ^ p[16]

    def _dec(self, l, r):
        p, f = self.p, self._f
        for i in range(17, 1, -1):
            l ^= p[i]
            r ^= f(l)
            l, r = r, l
        l, r = r, l
        return l ^ p[0], r ^ p[1]

    def cbc_decrypt(self, data):
        out = bytearray(len(data))
        pl = pr = 0
        for o in range(0, len(data), 8):
            cl, cr = struct.unpack_from(">II", data, o)
            l, r = self._dec(cl, cr)
            struct.pack_into(">II", out, o, l ^ pl, r ^ pr)
            pl, pr = cl, cr
        return bytes(out)

    def schedule(self):
        """P then S0..S3, little-endian u32: the layout tools/loadkexts.c reads."""
        return struct.pack("<18I", *self.p) + b"".join(struct.pack("<256I", *s) for s in self.s)


def load_key(args):
    path = None
    if "--key" in args:
        i = args.index("--key")
        path = args[i + 1]
        del args[i:i + 2]
    path = path or os.environ.get("ANATHEMA_DSMOS_KEY")
    if path:
        key = open(path, "rb").read().rstrip(b"\r\n")
    else:
        path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "dsmos.c")
        m = re.search(rb'KEY\[\] = "([^"]{64})"', open(path, "rb").read())
        if not m:
            sys.exit(f"dsmos: no key in {path}: pass --key FILE or set ANATHEMA_DSMOS_KEY")
        key = m.group(1)
    if hashlib.sha256(key).hexdigest() != KEY_SHA256:
        sys.exit(f"dsmos: {path} is not the DSMOS key (sha256 differs)")
    return key


def macho_offsets(d):
    magic = struct.unpack_from(">I", d, 0)[0]
    if magic == 0xCAFEBABE:
        for i in range(struct.unpack_from(">I", d, 4)[0]):
            cpu, _, off, _, _ = struct.unpack_from(">IIIII", d, 8 + 20 * i)
            if cpu == 0x01000007:
                yield off
    elif struct.unpack_from("<I", d, 0)[0] == 0xFEEDFACF and struct.unpack_from("<I", d, 4)[0] == 0x01000007:
        yield 0


def protected_segments(d, base):
    ncmds = struct.unpack_from("<I", d, base + 16)[0]
    p = base + 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", d, p)
        if cmd == 0x19:
            fileoff, filesize = struct.unpack_from("<QQ", d, p + 40)
            if struct.unpack_from("<I", d, p + 68)[0] & SG_PROTECTED_VERSION_1:
                yield p, base + fileoff, filesize
        p += size


def decrypt(d, bf):
    d = bytearray(d)
    n = 0
    for base in list(macho_offsets(d)):
        for cmd, off, size in list(protected_segments(d, base)):
            enc = off + 3 * PAGE
            if size > 3 * PAGE:
                magic = struct.unpack_from("<I", d, enc)[0]
                if magic != BLOWFISH_MAGIC:
                    raise ValueError(f"unknown protection magic {magic:#x} at {enc:#x}")
                for o in range(enc, off + size - PAGE + 1, PAGE):
                    d[o:o + PAGE] = bf.cbc_decrypt(bytes(d[o:o + PAGE]))
                    n += 1
            flags = struct.unpack_from("<I", d, cmd + 68)[0]
            struct.pack_into("<I", d, cmd + 68, flags & ~SG_PROTECTED_VERSION_1)
    return bytes(d), n


def main():
    args = sys.argv[1:]
    cmd = args.pop(0) if args else ""
    if cmd == "check" and len(args) == 1:
        d = open(args[0], "rb").read()
        sys.exit(0 if any(True for b in macho_offsets(d) for _ in protected_segments(d, b)) else 1)
    if cmd == "tables":
        key = load_key(args)
        if len(args) != 1:
            sys.exit(__doc__)
        open(args[0], "wb").write(Blowfish(key).schedule())
        print(f"{args[0]}: DSMOS key schedule, {4 * (18 + 1024)} bytes")
        return
    if cmd == "decrypt":
        key = load_key(args)
        if len(args) != 2:
            sys.exit(__doc__)
        out, n = decrypt(open(args[0], "rb").read(), Blowfish(key))
        open(args[1], "wb").write(out)
        print(f"{args[0]}: {n} pages decrypted")
        return
    sys.exit(__doc__)


if __name__ == "__main__":
    main()
