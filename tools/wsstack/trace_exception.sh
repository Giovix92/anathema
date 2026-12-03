cd ~/anathema-work/wsstack
ET=$(llvm-nm ../xkernel | awk '$3=="_exception_triage"{print $1}'); echo "exception_triage=$ET"
grep -a "posix_spawn(.*WindowServer" /mnt/e/stickcopy/oc/kextd.log | head -2 | cut -c28-260
cat > segv.gdb <<GDB
set pagination off
set confirm off
set architecture i386:x86-64
target remote :1234
hbreak *0x$ET
set \$n = 0
while \$n < 60
  continue
  printf "X exc=%d code0=%lx code1=%lx cr2=", \$rdi, *(long*)\$rsi, *(long*)(\$rsi+8)
  output/x \$cr2
  printf " kfr:"
  set \$f = \$rbp
  set \$i = 0
  while \$i < 8 && \$f != 0
    printf " %lx", *(long*)(\$f+8)
    set \$f = *(long*)\$f
    set \$i = \$i + 1
  end
  printf "\n"
  set \$a = \$rsp
  set \$j = 0
  while \$j < 2048
    if *(long*)(\$a+8) == 0x2b && *(long*)(\$a+32) == 0x23
      printf "  ISF rip=%lx rflags=%lx rsp=%lx err=%lx trapfn=%lx | pre:", *(long*)\$a, *(long*)(\$a+16), *(long*)(\$a+24), *(long*)(\$a-8), *(long*)(\$a-16)
      set \$q = 1
      while \$q <= 22
        printf " %lx", *(long*)(\$a-16-8*\$q)
        set \$q = \$q + 1
      end
      printf "\n"
      set \$j = 4096
    end
    set \$a = \$a + 8
    set \$j = \$j + 1
  end
  set \$n = \$n + 1
end
GDB
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd; rm -f serial.log segv.out
qemu-system-x86_64 -machine q35 -cpu EPYC-Rome -m 2G -smp 1 -accel tcg -display none -no-reboot -snapshot -S -s \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd -drive if=pflash,format=raw,file=vars.fd \
  -device qemu-xhci,id=xhci -drive file=/mnt/e/stickcopy/oc/stick_kextd.img,format=raw,if=none,id=usbstick -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 \
  -drive file=/mnt/e/stickcopy/oc/ws_control.img,format=raw,if=none,id=rootdisk -device usb-storage,bus=xhci.0,drive=rootdisk \
  -serial file:serial.log >qemu.err 2>&1 &
QPID=$!; sleep 2
gdb -q -batch -x segv.gdb > segv.out 2>&1 &
GPID=$!
for i in $(seq 1 420); do
  kill -0 $QPID 2>/dev/null || { echo "qemu died at $i"; break; }
  [ "$(grep -a -c 'WindowServer.*SIGSEGV' serial.log 2>/dev/null)" -ge 2 ] && { echo "2 segv at ${i}s"; break; }
  grep -a -q "panic(cpu" serial.log 2>/dev/null && { echo "panic at ${i}s"; break; }
  sleep 1
done
sleep 2; kill $GPID $QPID 2>/dev/null
grep -a "SIGSEGV\|SIGBUS\|SIGILL\|SIGABRT\|SIGTRAP" serial.log | cut -c28-150 | head -8
grep -c "^X " segv.out; grep "^X \|^  ISF" segv.out | cut -c1-330 | head -40
