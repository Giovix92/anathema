#!/usr/bin/env python3
"""mkkext.py OUT a.o [b.o ...]: link x86_64 MH_OBJECT files into a kext image kcbuild.py can load.

no ld64 on linux, so this does the part of `ld -kext` that kcbuild needs: one __TEXT and one __DATA segment
(file offset == vm offset, header at 0), a GOT for GOT_LOAD/GOT references, every internal reference resolved,
absolute pointers to our own image as local relocations (rebases) and references to other images as external
relocations (64-bit pointer or 32-bit branch), plus a symbol table whose defined externals are the exports.
"""
import struct, sys

PAGE = 0x1000
DROP_SECTS = {"__compact_unwind", "__eh_frame", "__debug_info", "__debug_abbrev", "__debug_line", "__debug_str"}


class Obj:
    def __init__(self, path):
        d = self.d = open(path, "rb").read()
        self.path = path
        magic, ct, cs, ft, nc, sc, fl = struct.unpack_from("<IiiIIII", d, 0)
        assert magic == 0xfeedfacf and ft == 1, path
        self.sects = []
        off = 32
        for _ in range(nc):
            c, s = struct.unpack_from("<II", d, off)
            if c == 0x19:
                ns = struct.unpack_from("<I", d, off + 64)[0]
                so = off + 72
                for i in range(ns):
                    sn = d[so:so + 16].split(b"\0")[0].decode()
                    sg = d[so + 16:so + 32].split(b"\0")[0].decode()
                    addr, size = struct.unpack_from("<QQ", d, so + 32)
                    offset, align, reloff, nreloc, flags = struct.unpack_from("<IIIII", d, so + 48)
                    self.sects.append(dict(name=sn, seg=sg, addr=addr, size=size, off=offset, align=align,
                                           reloff=reloff, nreloc=nreloc, flags=flags, obj=self))
                    so += 80
            elif c == 2:
                symoff, nsyms, stroff, strsize = struct.unpack_from("<IIII", d, off + 8)
                self.syms = []
                for i in range(nsyms):
                    sx, ty, sect, desc, val = struct.unpack_from("<IBBHQ", d, symoff + 16 * i)
                    e = d.index(b"\0", stroff + sx)
                    self.syms.append(dict(name=d[stroff + sx:e].decode(), type=ty, sect=sect, desc=desc, value=val))
            off += s

    def sect_of_addr(self, a):
        for i, s in enumerate(self.sects):
            if s["addr"] <= a < s["addr"] + max(s["size"], 1):
                return i
        for i, s in enumerate(self.sects):
            if a == s["addr"] + s["size"]:
                return i
        raise ValueError("address %#x in no section of %s" % (a, self.path))


def main():
    out, objs = sys.argv[1], [Obj(p) for p in sys.argv[2:]]
    # place sections: text-ish first, then data-ish; zerofill last
    def kind(s):
        if s["name"] in DROP_SECTS or s["seg"] == "__LD" or s["seg"] == "__DWARF":
            return None
        zf = (s["flags"] & 0xff) in (1, 0x12)  # S_ZEROFILL, S_GB_ZEROFILL
        if zf:
            return "bss"
        return "text" if s["seg"] == "__TEXT" else "data"
    HDR = 0x1000
    cur = HDR
    place = {}  # (obj id, sect index) -> new addr
    out_sects = {}  # (segname, sectname) -> [start, end]
    order = []
    for k in ("text", "data", "bss"):
        if k == "data":
            cur = (cur + PAGE - 1) & ~(PAGE - 1)
            data_start = cur
        seg = "__TEXT" if k == "text" else "__DATA"
        names = []
        for o in objs:
            for s in o.sects:
                if kind(s) == k and s["name"] not in names:
                    names.append(s["name"])
        # same-named sections of all objects are contiguous, so each output section header covers only them
        for nm in names:
            for o in objs:
                for i, s in enumerate(o.sects):
                    if kind(s) != k or s["name"] != nm:
                        continue
                    al = 1 << s["align"]
                    cur = (cur + al - 1) & ~(al - 1)
                    place[(id(o), i)] = cur
                    key = (seg, nm)
                    if key not in out_sects:
                        out_sects[key] = [cur, cur + s["size"]]
                        order.append(key)
                    else:
                        out_sects[key][1] = cur + s["size"]
                    cur += s["size"]
        if k == "data":
            # common symbols become bss here, GOT goes at the end of data
            pass
    # commons
    commons = {}
    for o in objs:
        for sy in o.syms:
            if (sy["type"] & 0x0e) == 0 and (sy["type"] & 1) and sy["value"] and sy["name"] not in commons:
                al = 1 << ((sy["desc"] >> 8) & 0xf) if (sy["desc"] >> 8) & 0xf else 8
                cur = (cur + al - 1) & ~(al - 1)
                commons[sy["name"]] = cur
                cur += sy["value"]
    # global definitions
    gdef = {"___dso_handle": 0}
    for o in objs:
        for sy in o.syms:
            if (sy["type"] & 0x0e) == 0x0e and (sy["type"] & 1):
                si = sy["sect"] - 1
                if (id(o), si) not in place:
                    continue
                gdef[sy["name"]] = place[(id(o), si)] + sy["value"] - o.sects[si]["addr"]
    gdef.update(commons)

    def sym_target(o, idx):
        sy = o.syms[idx]
        if (sy["type"] & 0x0e) == 0x0e:
            si = sy["sect"] - 1
            if (id(o), si) in place:
                return place[(id(o), si)] + sy["value"] - o.sects[si]["addr"], None
        if sy["name"] in gdef:
            return gdef[sy["name"]], None
        return None, sy["name"]

    # GOT slots, appended after everything placed so far (still inside __DATA)
    got = {}
    for o in objs:
        for i, s in enumerate(o.sects):
            if (id(o), i) not in place:
                continue
            for r in range(s["nreloc"]):
                ra, w = struct.unpack_from("<iI", o.d, s["reloff"] + 8 * r)
                ty, ext, sn = (w >> 28) & 0xf, (w >> 27) & 1, w & 0xffffff
                if ty in (3, 4):
                    nm = o.syms[sn]["name"]
                    got.setdefault(nm, None)
    cur = (cur + 7) & ~7
    got_start = cur
    for nm in got:
        got[nm] = cur
        cur += 8
    end = cur
    total = (end + PAGE - 1) & ~(PAGE - 1)
    img = bytearray(total)
    for o in objs:
        for i, s in enumerate(o.sects):
            if (id(o), i) in place and kind(s) != "bss":
                a = place[(id(o), i)]
                img[a:a + s["size"]] = o.d[s["off"]:s["off"] + s["size"]]

    # undefined symbols table
    undef = []
    uidx = {}

    def U(nm):
        if nm not in uidx:
            uidx[nm] = len(undef)
            undef.append(nm)
        return uidx[nm]

    extrel, locrel = [], []
    for nm, slot in got.items():
        if nm in gdef:
            struct.pack_into("<Q", img, slot, gdef[nm])
            locrel.append(slot)
        else:
            extrel.append((slot, U(nm), 0, 3, 0))

    for o in objs:
        for i, s in enumerate(o.sects):
            if (id(o), i) not in place:
                continue
            base_new = place[(id(o), i)]
            rels = [struct.unpack_from("<iI", o.d, s["reloff"] + 8 * r) for r in range(s["nreloc"])]
            k = 0
            while k < len(rels):
                ra, w = rels[k]
                ty, ext, ln, pc, sn = (w >> 28) & 0xf, (w >> 27) & 1, (w >> 25) & 3, (w >> 24) & 1, w & 0xffffff
                P = base_new + ra
                if ty == 5:  # SUBTRACTOR followed by UNSIGNED
                    ra2, w2 = rels[k + 1]
                    sn2, ext2 = w2 & 0xffffff, (w2 >> 27) & 1
                    A = sym_target(o, sn)[0] if ext else None
                    B = sym_target(o, sn2)[0] if ext2 else None
                    assert A is not None and B is not None, "subtractor with section operands not handled"
                    if ln == 3:
                        v = struct.unpack_from("<q", img, P)[0]
                        struct.pack_into("<q", img, P, B - A + v)
                    else:
                        v = struct.unpack_from("<i", img, P)[0]
                        struct.pack_into("<i", img, P, B - A + v)
                    k += 2
                    continue
                if ty == 0:  # UNSIGNED
                    assert ln == 3 and not pc, ("unsigned len", ln, o.path, s["name"])
                    v = struct.unpack_from("<Q", img, P)[0]
                    if ext:
                        T, und = sym_target(o, sn)
                        if und:
                            extrel.append((P, U(und), 0, 3, 0))
                        else:
                            struct.pack_into("<Q", img, P, (T + v) & 0xffffffffffffffff)
                            locrel.append(P)
                    else:
                        osi = sn - 1
                        tsi = o.sect_of_addr(v) if not (o.sects[osi]["addr"] <= v <= o.sects[osi]["addr"] + o.sects[osi]["size"]) else osi
                        nv = place[(id(o), tsi)] + v - o.sects[tsi]["addr"]
                        struct.pack_into("<Q", img, P, nv)
                        locrel.append(P)
                    k += 1
                    continue
                assert pc and ln == 2, ("pcrel expected", ty, o.path)
                field = struct.unpack_from("<i", img, P)[0]
                if ty in (3, 4):  # GOT_LOAD / GOT
                    nm = o.syms[sn]["name"]
                    struct.pack_into("<i", img, P, got[nm] + field - (P + 4))
                elif ext:
                    T, und = sym_target(o, sn)
                    if und:
                        if ty == 2:
                            extrel.append((P, U(und), 2, 2, 1))
                        else:
                            sys.exit("rip-relative data reference to external %s (not via GOT) in %s" % (und, o.path))
                    else:
                        struct.pack_into("<i", img, P, T + field - (P + 4))
                else:
                    kk = {1: 0, 6: 1, 7: 2, 8: 4, 2: 0}[ty]
                    Pold = s["addr"] + ra
                    told = field + Pold + 4 + kk
                    tsi = o.sect_of_addr(told)
                    tnew = place[(id(o), tsi)] + told - o.sects[tsi]["addr"]
                    struct.pack_into("<i", img, P, tnew - (P + 4 + kk))
                k += 1

    # symbol table: exported defined externals, then undefined
    exports = sorted((n, a) for n, a in gdef.items() if n != "___dso_handle")
    strtab = bytearray(b"\0 \0")
    nl = bytearray()

    def nlist(name, ty, sect, val):
        nonlocal strtab
        sx = len(strtab)
        strtab += name.encode() + b"\0"
        nl.extend(struct.pack("<IBBHQ", sx, ty, sect, 0, val))
    text_end = data_start
    for n, a in exports:
        nlist(n, 0x0f, 1 if a < text_end else 2, a)
    for n in undef:
        nlist(n, 0x01, 0, 0)
    relbytes = bytearray()
    for (P, si, ty, ln, pc) in extrel:
        relbytes += struct.pack("<iI", P, si + len(exports) | (pc << 24) | (ln << 25) | (1 << 27) | (ty << 28))
    nextrel = len(extrel)
    for P in locrel:
        relbytes += struct.pack("<iI", P, 1 | (3 << 25))  # r_symbolnum: section 1 (not used by kcbuild)
    # load commands
    sects_text = [k for k in order if k[0] == "__TEXT"]
    sects_data = [k for k in order if k[0] == "__DATA"] + [("__DATA", "__got")]
    out_sects[("__DATA", "__got")] = [got_start, got_start + 8 * len(got)]
    linkedit_off = total
    lc = bytearray()

    def seg(name, vm, vs, fo, fs, prot, sects):
        b = struct.pack("<II16sQQQQiiII", 0x19, 72 + 80 * len(sects), name.encode(), vm, vs, fo, fs, prot, prot, len(sects), 0)
        for (sg, sn) in sects:
            a0, a1 = out_sects[(sg, sn)]
            zf = sn in ("__bss", "__common")
            b += struct.pack("<16s16sQQIIIIIIII", sn.encode(), sg.encode(), a0, a1 - a0, 0 if zf else a0, 4, 0, 0,
                             1 if zf else 0, 0, 0, 0)
        return b
    lc += seg("__TEXT", 0, data_start, 0, data_start, 5, sects_text)
    lc += seg("__DATA", data_start, total - data_start, data_start, total - data_start, 3, sects_data)
    le = bytearray()
    rel_off = linkedit_off
    le += relbytes
    sym_off = linkedit_off + len(le)
    le += nl
    str_off = linkedit_off + len(le)
    le += strtab
    while len(le) % 8:
        le.append(0)
    lc += seg("__LINKEDIT", total, (len(le) + PAGE - 1) & ~(PAGE - 1), linkedit_off, len(le), 1, [])
    nsyms = len(exports) + len(undef)
    lc += struct.pack("<IIIIII", 2, 24, sym_off, nsyms, str_off, len(strtab))
    lc += struct.pack("<II18I", 0xb, 80, 0, 0, 0, len(exports), len(exports), len(undef), 0, 0, 0, 0, 0, 0, 0, 0,
                      rel_off, nextrel, rel_off + 8 * nextrel, len(locrel))
    ncmds = 5
    hdr = struct.pack("<IiiIIII I", 0xfeedfacf, 0x01000007, 3, 0xb, ncmds, len(lc), 0x1, 0)  # MH_KEXT_BUNDLE, MH_NOUNDEFS off
    assert len(hdr) + len(lc) <= HDR, "load commands too big"
    img[0:len(hdr)] = hdr
    img[len(hdr):len(hdr) + len(lc)] = lc
    open(out, "wb").write(bytes(img) + bytes(le))
    print("linked %s: %#x bytes, %d exports, %d imports, %d ext relocs, %d local relocs, %d got" % (
        out, total, len(exports), len(undef), nextrel, len(locrel), len(got)))
    print("imports:", " ".join(undef))


main()
