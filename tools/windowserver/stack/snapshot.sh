cd ~/anathema-work
mkdir -p ~/anathema-work/wsstack && cd ~/anathema-work/wsstack
cat > threads.gdb <<'GDB'
set pagination off
set confirm off
set architecture i386:x86-64
target remote :1234
hbreak *0xffffff80002a9e40
continue
delete
info registers rip rsp rbp cr3 gs_base k_gs_base
monitor pmemsave 0 0x80000000 "/tmp/wsmem.bin"
detach
quit
GDB
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd
rm -f serial.log threads.out /tmp/wsmem.bin; df -h /tmp | tail -1
qemu-system-x86_64 -machine q35 -cpu EPYC-Rome -m 2G -smp 1 -accel tcg -display none -no-reboot -snapshot -s \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=vars.fd \
  -device qemu-xhci,id=xhci -drive file=/mnt/e/stickcopy/stick71.img,format=raw,if=none,id=usbstick -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 \
  -drive file=/mnt/e/stickcopy/oc/ws_control.img,format=raw,if=none,id=rootdisk -device usb-storage,bus=xhci.0,drive=rootdisk \
  -serial file:serial.log >qemu.err 2>&1 &
QPID=$!
for i in $(seq 1 1500); do
  kill -0 $QPID 2>/dev/null || { echo "qemu died at $i"; break; }
  grep -a -q "WindowServer.*did not exit 9 seconds after SIGKILL" serial.log 2>/dev/null && { echo "hang seen at ${i}s"; break; }
  grep -a -q "panic(cpu" serial.log 2>/dev/null && { echo "panic at ${i}s"; break; }
  [ $((i % 120)) = 0 ] && echo "t=$i lines=$(wc -l < serial.log) ws=$(grep -a -c 'spawned WindowServer' serial.log)"
  sleep 1
done
kill -0 $QPID 2>/dev/null && timeout 300 gdb -q -batch -x threads.gdb > threads.out 2>&1
kill $QPID 2>/dev/null
echo "threads=$(grep -c '^T id' threads.out) lines=$(wc -l < serial.log)"
grep -a "WindowServer" serial.log | grep -a "spawned\|SIGKILL\|abandon" | head -6 | cut -c1-200
tail -3 qemu.err

cat threads.out | tail -12; ls -la /tmp/wsmem.bin
