#!/usr/bin/env python3
"""vtcheck.py MYKEXT MYVT REALBIN REALVT: compare vtable slots (method names without class) of two kext images."""
import struct, sys, re
sys.path.insert(0, '/home/stela/xtools')
import importlib.util
spec = importlib.util.spec_from_file_location('kcb', '/home/stela/xtools/kcbuild.py')
src = open('/home/stela/xtools/kcbuild.py').read().split('\ndef main')[0]
ns = {}
exec(compile(src, 'kcb', 'exec'), ns)
Macho, macho_slice = ns['Macho'], ns['macho_slice']


def slots(path, vt, n=None):
    d = macho_slice(open(path, 'rb').read())
    m = Macho(d)
    so, nsy, sto, sts = m.sym
    byaddr, byname = {}, {}
    for i in range(nsy):
        nm, t, de, v = m.sym_at(i)
        if (t & 0x0e) == 0x0e:
            if nm.startswith("__Z") and v not in byaddr: byaddr[v] = nm
            byname[nm] = v
    if vt not in byname:
        return None
    base = byname[vt] + 16
    dy = m.dy
    ext = {}
    for i in range(dy[15]):
        ra, w = struct.unpack_from('<iI', d, dy[14] + 8 * i)
        ext[ra] = m.sym_at(w & 0xffffff)[0]
    # file offset of a vm address
    def fo(a):
        for sg in m.segs:
            if sg['vm'] <= a < sg['vm'] + sg['fs']:
                return sg['fo'] + a - sg['vm']
    out = []
    i = 0
    while n is None or i < n:
        a = base + 8 * i
        if a in ext:
            out.append(ext[a])
        else:
            v = struct.unpack_from('<Q', d, fo(a))[0]
            if v == 0:
                if n is None:
                    break
                out.append('0')
            else:
                out.append(byaddr.get(v, hex(v)))
        i += 1
    return out


def meth(s):
    m = re.match(r'__ZN?K?(\d+)', s)
    if not m:
        return s
    k = s.index(m.group(1)) + len(m.group(1))
    return s[k + int(m.group(1)):]


mine = slots(sys.argv[1], sys.argv[2])
real = slots(sys.argv[3], sys.argv[4], len(mine))
bad = 0
for i, (a, b) in enumerate(zip(mine, real or [])):
    same = meth(a) == meth(b)
    if not same:
        bad += 1
        if bad <= 25:
            print(i, a, '|', b)
print('slots', len(mine), 'real', len(real) if real else None, 'mismatches', bad)
