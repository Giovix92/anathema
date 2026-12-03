import struct, capstone
src = open('/home/stela/xtools/kcbuild.py').read().split('\ndef main')[0]
ns = {}; exec(compile(src, 'kcb', 'exec'), ns)
Macho, macho_slice = ns['Macho'], ns['macho_slice']
p = '/home/stela/m27kc/ext_ovr/IOAcceleratorFamily2.kext/Contents/MacOS/IOAcceleratorFamily2'
d = macho_slice(open(p, 'rb').read()); m = Macho(d)
so, nsy, sto, sts = m.sym
syms = {}
for i in range(nsy):
    nm, t, de, v = m.sym_at(i)
    if (t & 0x0e) == 0x0e: syms[nm] = v
def fo(a):
    for sg in m.segs:
        if sg['vm'] <= a < sg['vm'] + sg['fs']: return sg['fo'] + a - sg['vm']
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
for n in ['__ZN18IOAccelDisplayPipe18enableVBLInterruptEv', '__ZN18IOAccelDisplayPipe19disableVBLInterruptEv',
          '__ZN18IOAccelDisplayPipe26enableTransactionInterruptEv', '__ZN18IOAccelDisplayPipe18signalVBLInterruptEPv',
          '__ZN18IOAccelDisplayPipe20enable_vbl_interruptEv']:
    a = syms[n]; print('==', n, hex(a))
    k = 0
    for ins in md.disasm(d[fo(a):fo(a) + 200], a):
        print('  ', hex(ins.address), ins.mnemonic, ins.op_str); k += 1
        if ins.mnemonic == 'ret' or k > 30: break
