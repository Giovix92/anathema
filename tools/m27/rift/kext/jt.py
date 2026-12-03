import struct, sys, capstone
src = open('/home/stela/xtools/kcbuild.py').read().split('\ndef main')[0]
ns = {}; exec(compile(src, 'kcb', 'exec'), ns)
Macho, macho_slice = ns['Macho'], ns['macho_slice']
p = '/home/stela/kdk3/kdk_files/System/Library/Extensions/AppleIntelICLLPGraphicsFramebuffer.kext/Contents/MacOS/AppleIntelICLLPGraphicsFramebuffer'
d = macho_slice(open(p, 'rb').read()); m = Macho(d)
so, nsy, sto, sts = m.sym
byaddr = {}
for i in range(nsy):
    nm, t, de, v = m.sym_at(i)
    if (t & 0x0e) == 0x0e: byaddr[v] = nm
ext = {}
for i in range(m.dy[15]):
    ra, w = struct.unpack_from('<iI', d, m.dy[14] + 8 * i)
    ext[ra] = m.sym_at(w & 0xffffff)[0]
def fo(a):
    for sg in m.segs:
        if sg['vm'] <= a < sg['vm'] + sg['fs']: return sg['fo'] + a - sg['vm']
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
lo, hi = int(sys.argv[1], 16), int(sys.argv[2], 16)
for ins in md.disasm(d[fo(lo):fo(hi)], lo):
    extra = ''
    if ins.mnemonic == 'call':
        try:
            t = int(ins.op_str, 16); extra = byaddr.get(t, '')
        except ValueError: pass
        r = ext.get(ins.address + 1)
        if r: extra = r
    print(hex(ins.address), ins.mnemonic, ins.op_str, extra)
