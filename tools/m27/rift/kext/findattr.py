import struct, sys, capstone, glob, os
sys.path.insert(0, '/home/stela/xtools')
src = open('/home/stela/xtools/kcbuild.py').read().split('\ndef main')[0]
ns = {}; exec(compile(src, 'kcb', 'exec'), ns)
Macho, macho_slice = ns['Macho'], ns['macho_slice']
E = '/home/stela/kdk3/kdk_files/System/Library/Extensions'
for k in ["AppleGraphicsControl.kext/Contents/PlugIns/AppleGraphicsDeviceControl", "AppleIntelICLLPGraphicsFramebuffer"]:
    p = f"{E}/{k}.kext/Contents/MacOS/{k.split(chr(47))[-1]}"
    if not os.path.exists(p): continue
    d = macho_slice(open(p, 'rb').read()); m = Macho(d)
    so, nsy, sto, sts = m.sym
    syms = {}
    for i in range(nsy):
        nm, t, de, v = m.sym_at(i)
        if (t & 0x0e) == 0x0e: syms[nm] = v
    hits = [n for n in syms if "Attribute" in n]
    print(k, len(syms), hits[:12])
    text = [s for s in m.sects if s['name'] == '__text'][0]
    def fo(a):
        for sg in m.segs:
            if sg['vm'] <= a < sg['vm'] + sg['fs']: return sg['fo'] + a - sg['vm']
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
    for h in hits:
        a = syms[h]
        code = d[fo(a): fo(a) + 0x1800]
        found = []
        for ins in md.disasm(code, a):
            if ins.mnemonic == 'ret' and ins.address - a > 0x1700: break
            if any(x in ins.op_str for x in ('0x120', '0x121', '0x122')):
                found.append((hex(ins.address), ins.mnemonic, ins.op_str))
        if found: print('  ', h, found[:12])
