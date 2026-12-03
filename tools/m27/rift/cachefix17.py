#!/usr/bin/env python3
# rebuild rift's current main dyld cache signature, apply fix40 + fix42 byte patches, rehash the touched pages,
# write main.sig (the superblob to dd at codeSignatureOffset). reads the original cache, s01's sig and hdr.
import hashlib, struct, sys
C = '/mnt/e/stickcopy/m27/x/System/Library/dyld/dyld_shared_cache_x86_64'
SIG = '/mnt/e/stickcopy/m27/x/sync/s01/Library_dyld_dyld_shared_cache_x86_64.sig'
HDR = '/mnt/e/stickcopy/m27/x/sync/s01/Library_dyld_dyld_shared_cache_x86_64.hdr'
SIGOFF = 914227200
PATCHES = [(126525280, bytes.fromhex('803d16'), bytes.fromhex('31c0c3')),
           (126752343, bytes.fromhex('740a'), bytes.fromhex('9090')),
           (95861311, bytes.fromhex('e82c34faff'), bytes.fromhex('0f1f440000')),
           (95863344, bytes.fromhex('05'), bytes.fromhex('7f')),
           (95864744, bytes.fromhex('04'), bytes.fromhex('7f')),
           (97296842, bytes.fromhex('554889'), bytes.fromhex('b001c3')),
           (285371472, bytes.fromhex('0f847b0f0000'), bytes.fromhex('660f1f440000'))]
f = open(C, 'rb')
hdr8 = open(HDR, 'rb').read()
sb = bytearray(open(SIG, 'rb').read())
f.seek(0); first = bytearray(f.read(4096)); first[48:56] = hdr8
so, ss = struct.unpack('<QQ', first[0x28:0x38])
print('header sig off', so, 'size', ss, 'expect', SIGOFF, 'sigfile', len(sb))
assert so == SIGOFF
magic, length, count = struct.unpack('>III', sb[:12]); assert magic == 0xFADE0CC0
for i in range(count):
    t, o = struct.unpack('>II', sb[12 + 8 * i:20 + 8 * i])
    if t == 0:
        cdo = o
(_m, _ln, ver, flags, hash_off, ident_off, nspecial, ncode, limit, hsize, htype, plat, pagesz) = struct.unpack('>IIIIIIIIIBBBB', sb[cdo:cdo + 40])
print('cd pages', ncode, 'pagesize 2^%d' % pagesz, 'limit', limit)
assert pagesz == 12 and htype == 2
pages = {}
for off, old, new in PATCHES:
    f.seek(off); cur = f.read(len(old))
    assert cur == old, (hex(off), cur.hex())
    p = off // 4096
    if p not in pages:
        f.seek(p * 4096); pages[p] = bytearray(f.read(4096))
    pages[p][off - p * 4096: off - p * 4096 + len(new)] = new
# verify an untouched page hash matches (sanity that we reconstructed the right signature)
f.seek(4096 * 1000); h = hashlib.sha256(f.read(4096)).digest()
print('sanity page 1000 hash matches:', h == bytes(sb[cdo + hash_off + 32 * 1000: cdo + hash_off + 32 * 1001]))
f.seek(PATCHES[0][0] // 4096 * 4096); h0 = hashlib.sha256(f.read(4096)).digest()
print('patched page old hash matches:', h0 == bytes(sb[cdo + hash_off + 32 * (PATCHES[0][0] // 4096): cdo + hash_off + 32 * (PATCHES[0][0] // 4096) + 32]))
for p, data in pages.items():
    sb[cdo + hash_off + 32 * p: cdo + hash_off + 32 * p + 32] = hashlib.sha256(bytes(data)).digest()
    print('rehashed page', p)
open('/mnt/e/stickcopy/m27/ff17/main.sig', 'wb').write(sb)
print('main.sig', len(sb))
