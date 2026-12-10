#!/usr/bin/env python3
"""Lets tahoe-install.sh read TAHOESTG when Recovery cannot mount it.

On the TUF, Recovery's FSKit msdos service held the TAHOESTG partition open and mount_msdos said "Resource busy",
while raw reads of /dev/rdiskNsM still worked. This reads the FAT32 volume from Windows, finds where each staged
file's clusters are, and writes tahoe-raw.sh next to them: a bootstrap that copies the small files to /tmp and runs
tahoe-install.sh with RAW and MAP set, so the big pieces are streamed from the raw partition with dd.

usage (elevated, the volume must not change between the two steps):
    python tahoe-raw.py script \\\\.\\E: E:\\tahoe-raw.sh
    python tahoe-raw.py where \\\\.\\E: tahoe-raw.sh       prints the dd command that copies the bootstrap out
VOL can also be an image file, with --offset BYTES for a partition inside a disk image.
"""
import argparse, struct, sys

SMALL = ['tahoe-install.sh', 'md5.txt', 'os.md5', 'app.md5', 'links.txt']
MB = 1 << 20


class Fat32:
    def __init__(self, path, offset=0):
        self.f = open(path, 'rb', buffering=0)
        self.base = offset
        bs = self.read(0, 512)
        if bs[82:87] != b'FAT32':
            sys.exit('%s is not a FAT32 volume' % path)
        self.bps, self.spc, rsvd, nfats = struct.unpack_from('<HBHB', bs, 11)
        fatsz, self.root = struct.unpack_from('<I4xI', bs, 36)
        self.csize = self.bps * self.spc
        self.data = (rsvd + nfats * fatsz) * self.bps
        self.fat = self.read(rsvd * self.bps, fatsz * self.bps)
        # Windows leaves "NO NAME" here (the label is in the root directory), so the bootstrap checks the serial
        self.label = bs[71:82].decode('ascii', 'replace').strip()
        self.serial = bs[67:71].hex()

    def read(self, off, n):
        # raw Windows volumes only take sector-aligned reads
        a = (self.base + off) // 512 * 512
        end = -(-(self.base + off + n) // 512) * 512
        self.f.seek(a)
        buf = b''
        while len(buf) < end - a:
            chunk = self.f.read(min(end - a - len(buf), 16 * MB))
            if not chunk:
                break
            buf += chunk
        s = self.base + off - a
        return buf[s:s + n]

    def chain(self, c):
        out = []
        while 2 <= c < 0x0FFFFFF8:
            out.append(c)
            c = struct.unpack_from('<I', self.fat, c * 4)[0] & 0x0FFFFFFF
        return out

    def coff(self, c):
        return self.data + (c - 2) * self.csize

    def files(self):
        d = b''.join(self.read(self.coff(c), self.csize) for c in self.chain(self.root))
        lfn = {}
        for i in range(0, len(d), 32):
            e = d[i:i + 32]
            if e[0] == 0:
                break
            if e[0] == 0xE5:
                lfn = {}
                continue
            if e[11] == 0x0F:
                part = (e[1:11] + e[14:26] + e[28:32]).decode('utf-16-le', 'replace')
                lfn[e[0] & 0x1F] = part.split('\x00')[0]
                continue
            if e[11] & 0x18:
                lfn = {}
                continue
            name = ''.join(lfn[k] for k in sorted(lfn)) if lfn else \
                (e[0:8].decode().strip() + ('.' + e[8:11].decode().strip() if e[8:11].strip() else '')).lower()
            lfn = {}
            hi, lo = struct.unpack_from('<H', e, 20)[0], struct.unpack_from('<H', e, 26)[0]
            size = struct.unpack_from('<I', e, 28)[0]
            yield name, size, (hi << 16) | lo

    def runs(self, first, size):
        cl = self.chain(first)
        need = -(-size // self.csize)
        if len(cl) < need:
            sys.exit('cluster chain shorter than the file')
        out = []
        for c in cl[:need]:
            o = self.coff(c)
            if out and out[-1][0] + out[-1][1] == o:
                out[-1][1] += self.csize
            else:
                out.append([o, self.csize])
        return out


def dd_parts(o, n):
    # whole MB blocks where the offset allows, 512-byte blocks around them
    parts = []
    head = min(n, (-o) % MB)
    if head:
        parts.append((512, o // 512, head // 512))
        o, n = o + head, n - head
    mid = n // MB * MB
    if mid:
        parts.append((MB, o // MB, mid // MB))
        o, n = o + mid, n - mid
    if n:
        parts.append((512, o // 512, n // 512))
    return parts


def map_lines(v):
    lines = []
    for name, size, first in v.files():
        if not (name in SMALL or '.aa.' in name):
            continue
        parts = [p for o, n in v.runs(first, size) for p in dd_parts(o, n)]
        lines.append('%s %d %s' % (name, size, ' '.join('%d:%d:%d' % p for p in parts)))
    return lines


BOOT = r'''#!/bin/sh
# tahoe-raw.sh (made by tools/m27/tahoe-raw.py on Windows from TAHOESTG "%(label)s"; the offsets below are only
# valid for that volume as it was then). Runs tahoe-install.sh reading TAHOESTG straight from the raw partition.
#     dd if=/dev/rdiskNsM of=/tmp/r.sh bs=512 skip=X count=Y      (tahoe-raw.py where prints X and Y)
#     sh /tmp/r.sh /dev/rdiskNsM
RAW=${1:-}
[ -c "$RAW" ] || { echo "usage: sh /tmp/r.sh /dev/rdiskNsM   (the TAHOESTG partition, with the r)"; exit 1; }
[ "$(/bin/dd if="$RAW" bs=512 count=1 2>/dev/null | /usr/bin/od -An -tx1 -j67 -N4 | /usr/bin/tr -d ' \n')" = %(serial)s ] ||
	{ echo "$RAW is not the TAHOESTG this was made from (FAT serial %(serial)s)"; exit 1; }
W=/tmp/tstg
/bin/mkdir -p $W
/bin/cat > $W/raw.map <<'MAP'
%(map)s
MAP
piece() {
	set -- $(/usr/bin/grep "^$1 " $W/raw.map)
	size=$2
	shift 2
	for r in "$@"; do
		t=${r#*:}
		/bin/dd if="$RAW" bs=${r%%%%:*} skip=${t%%:*} count=${t#*:} 2>/dev/null
	done | /usr/bin/head -c $size
}
for f in %(small)s; do
	piece $f > $W/$f
	echo "copied $f ($(/usr/bin/wc -c < $W/$f) bytes)"
done
RAW=$RAW MAP=$W/raw.map exec /bin/sh $W/tahoe-install.sh
exit 1
'''


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('cmd', choices=['map', 'script', 'where', 'line'])
    ap.add_argument('vol')
    ap.add_argument('arg', nargs='?')
    ap.add_argument('--offset', type=int, default=0)
    a = ap.parse_args()
    v = Fat32(a.vol, a.offset)
    if a.cmd == 'map':
        sys.stdout.buffer.write(('\n'.join(map_lines(v)) + '\n').encode())
    elif a.cmd == 'script':
        lines = map_lines(v)
        have = {l.split()[0] for l in lines}
        miss = [n for n in SMALL if n not in have]
        if miss:
            sys.exit('missing on the volume: ' + ' '.join(miss))
        text = BOOT % {'label': v.label, 'serial': v.serial,'map': '\n'.join(lines), 'small': ' '.join(SMALL)}
        open(a.arg, 'w', newline='\n').write(text)
        print('wrote %s (%d bytes, %d files mapped)' % (a.arg, len(text), len(lines)))
    elif a.cmd == 'line':
        # one file's map line (name size parts), with the volume's FAT serial first, for tahoe-fix.sh
        for name, size, first in v.files():
            if name == a.arg:
                parts = [p for o, n in v.runs(first, size) for p in dd_parts(o, n)]
                sys.stdout.buffer.write(('serial %s\n%s %d %s\n' % (v.serial, name, size, ' '.join('%d:%d:%d' % p for p in parts))).encode())
                return
        sys.exit('%s not found' % a.arg)
    else:
        for name, size, first in v.files():
            if name == a.arg:
                r = v.runs(first, size)
                if len(r) != 1:
                    sys.exit('%s is fragmented' % name)
                print('dd if=/dev/rdiskNsM of=/tmp/r.sh bs=512 skip=%d count=%d' % (r[0][0] // 512, -(-size // 512)))
                return
        sys.exit('%s not found' % a.arg)


if __name__ == '__main__':
    main()
