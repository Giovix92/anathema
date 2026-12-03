import struct, sys, mmap, capstone
C = '/mnt/e/stickcopy/m27/x/System/Library/dyld/dyld_shared_cache_x86_64'
f = open(C, 'rb'); mm = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)
base = 0x7ff800000000
va = int(sys.argv[1], 16); back = int(sys.argv[2], 16); fwd = int(sys.argv[3], 16)
o = va - base
# function start: last push rbp; mov rbp,rsp before va
s = mm.rfind(b'\x55\x48\x89\xe5', o - back, o)
print('function start', hex(base + s))
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
for ins in md.disasm(mm[s:o + fwd], base + s):
    print(hex(ins.address), ins.mnemonic, ins.op_str)
