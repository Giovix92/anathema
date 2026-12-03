cd ~/anathema-work/wsstack
X=$(grep '^W ' busy.out | awk '$4=="d=1" && $6=="depth=0"' | grep ffffff80009dfa56 | head -1 | sed 's/.* : //' | awk '{print $2}'); echo "callsite_ret=$X"
[ -n "$X" ] || exit 1
cat > skip.gdb <<GDB
set pagination off
set confirm off
set architecture i386:x86-64
target remote :1234
hbreak *0xffffff80009dfa30
set \$done = 0
while \$done == 0
  continue
  if *(long*)\$rsp == 0x$X
    printf "SKIP adjustBusy(%d) from %lx on %lx\n", \$esi, *(long*)\$rsp, \$rdi
    set \$esi = 0
    set \$done = 1
  end
end
delete
continue
GDB
cat > shot.py <<'PY'
import socket,sys,time,zlib,struct
def mon(cmd):
    s=socket.socket(socket.AF_UNIX); s.connect('/tmp/wsmon.sock'); time.sleep(0.3); s.send((cmd+'\n').encode()); time.sleep(2); s.close()
n=sys.argv[1]; mon('screendump /tmp/ws_%s.ppm'%n); time.sleep(1)
d=open('/tmp/ws_%s.ppm'%n,'rb').read(); p=d.split(b'\n',3); w,h=map(int,p[1].split()); px=p[3]
raw=b''.join(b'\0'+px[y*w*3:(y+1)*w*3] for y in range(h))
def ch(t,b): return struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+b))
open('ws_%s.png'%n,'wb').write(b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+ch(b'IDAT',zlib.compress(raw,6))+ch(b'IEND',b''))
print('shot',n,w,h,len(set(px[i:i+3] for i in range(0,len(px),3*997))))
PY
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd; rm -f serial.log skip.out /tmp/wsmon.sock ws_*.png
qemu-system-x86_64 -machine q35 -cpu EPYC-Rome -m 2G -smp 1 -accel tcg -display none -vga std -no-reboot -snapshot -S -s -monitor unix:/tmp/wsmon.sock,server,nowait \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd -drive if=pflash,format=raw,file=vars.fd \
  -device qemu-xhci,id=xhci -drive file=/mnt/e/stickcopy/stick71.img,format=raw,if=none,id=usbstick -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 \
  -drive file=/mnt/e/stickcopy/oc/ws_control.img,format=raw,if=none,id=rootdisk -device usb-storage,bus=xhci.0,drive=rootdisk \
  -serial file:serial.log >qemu.err 2>&1 &
QPID=$!; sleep 2
gdb -q -batch -x skip.gdb > skip.out 2>&1 &
GPID=$!
for i in $(seq 1 400); do
  kill -0 $QPID 2>/dev/null || { echo "qemu died at $i"; break; }
  grep -a -q "panic(cpu" serial.log 2>/dev/null && { echo "panic at ${i}s"; break; }
  case $i in 220|300|395) python3 shot.py $i 2>&1 | tail -1;; esac
  sleep 1
done
kill $GPID $QPID 2>/dev/null
grep SKIP skip.out; echo "lines=$(wc -l < serial.log)"
grep -a "WindowServer" serial.log | grep -a -v "lint\|failed lookup\|internal event\|service state\|uncorking\|created$\|launching" | cut -c28-230 | head -30
grep -a -c "exited due to" serial.log
