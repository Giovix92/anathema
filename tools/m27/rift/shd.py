import hashlib, os, plistlib, base64
salt = os.urandom(32); it = 45000
ent = hashlib.pbkdf2_hmac('sha512', b'anathema', salt, it, 128)
d = {'SALTED-SHA512-PBKDF2': {'entropy': ent, 'iterations': it, 'salt': salt}}
open('/mnt/e/stickcopy/m27/ff11/shd.b64', 'w').write(base64.b64encode(plistlib.dumps(d, fmt=plistlib.FMT_BINARY)).decode())
print('ok')
