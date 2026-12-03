import struct, sys, mmap
C = '/mnt/e/stickcopy/m27/x/System/Library/dyld/dyld_shared_cache_x86_64'
f = open(C, 'rb'); mm = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)
moff, mcnt = struct.unpack_from('<II', mm, 0x10)
maps = []
for i in range(mcnt):
    addr, size, foff, maxp, initp = struct.unpack_from('<QQQII', mm, moff + 32 * i)
    maps.append((addr, size, foff, initp))
    print('map', hex(addr), hex(size), hex(foff), initp)
def f2v(o):
    for a, s, fo, p in maps:
        if fo <= o < fo + s: return a + o - fo
def v2f(v):
    for a, s, fo, p in maps:
        if a <= v < a + s: return fo + v - a
target_off = int(sys.argv[1])
tv = f2v(target_off); print('string va', hex(tv) if tv else None)
# scan executable mappings for rip-relative lea to tv
for a, s, fo, p in maps:
    if not (p & 4): continue
    end = min(fo + s, len(mm))
    i = fo
    hits = 0
    while True:
        i = mm.find(b'\x8d', i, end)
        if i < 0: break
        if i >= 1 and mm[i - 1] in (0x48, 0x4c) and (mm[i + 1] & 0xc7) == 5:
            disp = struct.unpack_from('<i', mm, i + 2)[0]
            insn_va = a + (i - 1) - fo
            if insn_va + 7 + disp == tv:
                print('xref lea at va', hex(insn_va), 'file', hex(i - 1)); hits += 1
        i += 1
    print('scanned map', hex(a), 'hits', hits)
