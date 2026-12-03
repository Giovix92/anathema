set -e
python3 - <<'PY'
d=bytearray(open('/home/stela/m27kc/try3p.bin','rb').read())
pat=bytes.fromhex('418946 0c 41c74610 00000000 e9'.replace(' ',''))
new=bytes.fromhex('418946 0c 41c74610 00003c00 e9'.replace(' ',''))
n=d.count(pat); print('matches',n)
assert n==1
i=d.find(pat); d[i:i+len(new)]=new
open('/home/stela/m27kc/try3r.bin','wb').write(d); print('patched at',hex(i))
PY
cd /mnt/e/stickcopy/m27 && cp stick_m27t3.img stick_m27r.img && mcopy -o -i stick_m27r.img /home/stela/m27kc/try3r.bin ::/anathema/xkc.bin && echo stick ok
