import struct, plistlib, os
def mfg(s):
    v = ((ord(s[0]) - 64) << 10) | ((ord(s[1]) - 64) << 5) | (ord(s[2]) - 64)
    return struct.pack('>H', v)
e = bytearray(128)
e[0:8] = b'\x00\xff\xff\xff\xff\xff\xff\x00'
e[8:10] = mfg('ANA'); e[10:12] = struct.pack('<H', 0x0717); e[12:16] = struct.pack('<I', 1)
e[16] = 1; e[17] = 36; e[18] = 1; e[19] = 4
e[20] = 0xa5; e[21] = 34; e[22] = 21; e[23] = 120; e[24] = 0x06  # digital 8bpc DP, 34x21cm, gamma 2.2, preferred timing
e[25:35] = bytes([0xee, 0x91, 0xa3, 0x54, 0x4c, 0x99, 0x26, 0x0f, 0x50, 0x54])  # sRGB-ish chromaticity
for i in range(38, 54, 2): e[i] = 1; e[i + 1] = 1
# detailed timing 1280x800@60 (CVT reduced blanking): 71.00 MHz, hblank 160, vblank 23, hso 48 hsw 32, vso 3 vsw 6
pc = 7100; ha, hb, va, vb = 1280, 160, 800, 23; hso, hsw, vso, vsw = 48, 32, 3, 6
d = bytearray(18)
d[0:2] = struct.pack('<H', pc); d[2] = ha & 0xff; d[3] = hb & 0xff; d[4] = ((ha >> 8) << 4) | (hb >> 8)
d[5] = va & 0xff; d[6] = vb & 0xff; d[7] = ((va >> 8) << 4) | (vb >> 8)
d[8] = hso & 0xff; d[9] = hsw & 0xff; d[10] = ((vso & 0xf) << 4) | (vsw & 0xf)
d[11] = ((hso >> 8) << 6) | ((hsw >> 8) << 4) | ((vso >> 4) << 2) | (vsw >> 4)
d[12] = 340 & 0xff; d[13] = 210 & 0xff; d[14] = ((340 >> 8) << 4) | (210 >> 8); d[17] = 0x1a
e[54:72] = d
name = b'\x00\x00\x00\xfc\x00' + b'Anathema VGA\n'
e[72:90] = name[:18].ljust(18, b' ')
rng = b'\x00\x00\x00\xfd\x00' + bytes([50, 75, 30, 80, 8, 0, 0x0a, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20])
e[90:108] = rng
e[108:126] = b'\x00\x00\x00\x10\x00' + b'\x00' * 13
e[126] = 0
e[127] = (256 - sum(e[:127]) % 256) % 256
assert sum(e) % 256 == 0
out = '/mnt/e/stickcopy/m27/ff12'
os.makedirs(out, exist_ok=True)
p = {'DisplayProductName': 'Anathema VGA', 'DisplayVendorID': 0x756e6b6e, 'DisplayProductID': 0x717,
     'IODisplayEDID': bytes(e), 'DisplaySerialNumber': 1}
plistlib.dump(p, open(out + '/DisplayProductID-717', 'wb'))
print('edid ok', bytes(e[:16]).hex())
