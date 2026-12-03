cd ~/anathema-work/wsstack
AB=$(llvm-nm ../xkernel | awk '$3=="__ZN9IOService11_adjustBusyEi"{print $1}'); echo "_adjustBusy=$AB"
llvm-nm ../xkernel | grep -E "IOService.*[aA]djustBusy|IOService.*waitQuiet" | head
[ -n "$AB" ] || exit 1
cat > busy.gdb <<'GDB'
set pagination off
set confirm off
set architecture i386:x86-64
target remote :1234
hbreak *0xffffff80009e23c0
set $n = 0
while $n < 60000
  continue
  set $p = $rdi
  set $k = 0
  while *(long*)($p+0x30) != 0 && $k < 40
    set $p = *(long*)($p+0x30)
    set $k = $k + 1
  end
  printf "W this=%lx vt=%lx d=%d own=%x depth=%d top=%lx topvt=%lx tops=%x :", $rdi, *(long*)$rdi, $esi, *(int*)($rdi+0x4c), $k, $p, *(long*)$p, *(int*)($p+0x4c)
  printf " %lx", *(long*)$rsp
  set $f = $rbp
  set $i = 0
  while $i < 10 && $f != 0
    printf " %lx", *(long*)($f+8)
    set $f = *(long*)$f
    set $i = $i + 1
  end
  printf "\n"
  set $n = $n + 1
end
GDB
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd; rm -f serial.log busy.out
qemu-system-x86_64 -machine q35 -cpu EPYC-Rome -m 2G -smp 1 -accel tcg -display none -no-reboot -snapshot -S -s \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd -drive if=pflash,format=raw,file=vars.fd \
  -device qemu-xhci,id=xhci -drive file=/mnt/e/stickcopy/stick71.img,format=raw,if=none,id=usbstick -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 \
  -drive file=/mnt/e/stickcopy/oc/ws_control.img,format=raw,if=none,id=rootdisk -device usb-storage,bus=xhci.0,drive=rootdisk \
  -serial file:serial.log >qemu.err 2>&1 &
QPID=$!; sleep 2
gdb -q -batch -x busy.gdb > busy.out 2>&1 &
GPID=$!
for i in $(seq 1 520); do
  kill -0 $QPID 2>/dev/null || { echo "qemu died at $i"; break; }
  grep -a -q "WindowServer.*did not exit 9 seconds after SIGKILL" serial.log 2>/dev/null && { echo "hang seen at ${i}s"; break; }
  grep -a -q "panic(cpu" serial.log 2>/dev/null && { echo "panic at ${i}s"; break; }
  [ $((i % 120)) = 0 ] && echo "t=$i lines=$(wc -l < serial.log) W=$(grep -c '^W ' busy.out) ws=$(grep -a -c 'spawned WindowServer' serial.log)"
  sleep 1
done
kill $GPID $QPID 2>/dev/null
echo "W=$(grep -c '^W ' busy.out) lines=$(wc -l < serial.log)"; grep -v "^W " busy.out | head -12; tail -3 busy.out | cut -c1-200
