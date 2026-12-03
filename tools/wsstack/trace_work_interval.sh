cd ~/anathema-work/wsstack
ET=$(llvm-nm ../xkernel | awk '$3=="_exception_triage"{print $1}'); echo "exception_triage=$ET"
grep -a "posix_spawn(.*WindowServer" /mnt/e/stickcopy/oc/kextd.log | head -2 | cut -c28-260
WC=$(llvm-nm ../xkernel | awk '$3=="_work_interval_ctl"{print $1}'); KC=$(llvm-nm ../xkernel | awk '$3=="_kern_work_interval_create"{print $1}'); echo "work_interval_ctl=$WC kern_create=$KC"
llvm-nm ../xkernel | grep -i "work_interval" | head -30
cat > segv.gdb <<GDB
set pagination off
set confirm off
set architecture i386:x86-64
target remote :1234
python
import gdb,struct
WC=0x$WC; KC=0x$KC
inf=gdb.selected_inferior()
def rq(a,n=1): return struct.unpack('<%dQ'%n,bytes(inf.read_memory(a,8*n)))
def reg(n): return int(gdb.parse_and_eval('\$'+n)) & 0xffffffffffffffff
gdb.execute('hbreak *0x%x'%WC)
if KC: gdb.execute('hbreak *0x%x'%KC)
pend={}
for n in range(400):
    try:
        gdb.execute('continue')
        rip=reg('rip'); gs=reg('gs_base')
        if gs>>40!=0xffffff: gs=reg('k_gs_base')
        t=rq(gs+0x10)[0]; task=rq(t+0x630)[0]
        nm=bytes(inf.read_memory(task-0x1f3,32)).split(b'\\0')[0].decode('latin1')
        if rip in (WC,KC):
            if nm!='WindowServer': continue
            ret=rq(reg('rsp'))[0]
            if rip==WC:
                u=rq(reg('rsi'),4); print('CTL enter proc=%s op=%x id=%x arg=%x len=%x ret=%x'%(nm,u[0],u[1],u[2],u[3],ret))
            else:
                p=bytes(inf.read_memory(reg('rsi'),64)).hex(); print('CREATE enter thread=%x params=%s ret=%x'%(reg('rdi'),p,ret))
            if ret not in pend:
                gdb.execute('hbreak *0x%x'%ret); pend[ret]='CTL' if rip==WC else 'CREATE'
        elif rip in pend:
            if nm=='WindowServer': print('%s return rax=%x'%(pend[rip],reg('rax')&0xffffffff))
    except Exception as e:
        print('ERR',e)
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
 grep "^CTL\|^CREATE\|^ERR" segv.out | cut -c1-300 | head -40
