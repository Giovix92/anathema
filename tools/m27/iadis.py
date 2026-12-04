# Disassembles the "Install macOS Tahoe" launcher (InstallAssistant 532, Contents/MacOS, x86_64 slice saved as
# ia.bin) with cfstring and selector names next to each rip-relative reference. The offsets are for that build.
# Needs capstone (pip install capstone). Run as: python iadis.py > ia.dis, next to ia.bin.
import struct,sys,re
from capstone import *
b=open('ia.bin','rb').read()
B=0x100000000
def cstr(va):
    o=va-B; e=b.index(b'\0',o); return b[o:e].decode('latin1')
# cfstrings: 0x100004080 size 0x420, 32 bytes each: isa, flags, ptr, len
cf={}
for o in range(0x4080,0x4080+0x420,32):
    ptr,ln=struct.unpack('<QQ',b[o+16:o+32]); 
    try: cf[B+o]=cstr(ptr & 0xffffffffffff)
    except Exception: pass
sel={}
for o in range(0x5550,0x5550+0x1c0,8):
    p=struct.unpack('<Q',b[o:o+8])[0] & 0xffffffffffff
    try: sel[B+o]=cstr(p)
    except Exception: pass
cls={}
for o in range(0x5710,0x5710+0x38,8): cls[B+o]='classref'
md=Cs(CS_ARCH_X86,CS_MODE_64)
for i in md.disasm(b[0xd50:0xd50+0x1371],B+0xd50):
    s=f'{i.address:x}: {i.mnemonic} {i.op_str}'
    m_=re.search(r'\[rip ([+-]) 0x([0-9a-f]+)\]',i.op_str)
    if m_:
        t=i.address+i.size+(int(m_.group(2),16)*(1 if m_.group(1)=='+' else -1))
        if t in cf: s+=f'   ; @"{cf[t]}"'
        elif t in sel: s+=f'   ; sel {sel[t]}'
        elif 0x100002398<=t<0x100002918: s+=f'   ; "{cstr(t)}"'
        else: s+=f'   ; {t:x}'
    print(s)
