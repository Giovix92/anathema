param([string]$stick="m27\stick_m27mc.img",[string]$tag="b27",[string]$extra="")
Get-Process qemu-system-x86_64 -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
Set-Location E:\stickcopy
$log="E:\stickcopy\m27\$tag.log"; Remove-Item $log -ErrorAction SilentlyContinue
$a="-name anathema-macos27 -machine q35 -accel whpx,kernel-irqchip=off -cpu EPYC-Rome -m 16G -smp 4 -display sdl -vga std -monitor tcp:127.0.0.1:4455,server,nowait -serial file:$log -no-reboot -drive if=pflash,format=raw,readonly=on,file=code.fd -drive if=pflash,format=raw,file=vars.fd,snapshot=on -device qemu-xhci,id=xhci -drive file=$stick,format=raw,if=none,id=usbstick,snapshot=on -device usb-storage,bus=xhci.0,drive=usbstick,port=1,bootindex=0 -drive file=m27\target.qcow2,format=qcow2,if=none,id=target,snapshot=on -device ide-hd,bus=ide.0,drive=target -device usb-kbd,bus=xhci.0,port=3 -device usb-mouse,bus=xhci.0,port=4 $extra"
$p=Start-Process "C:\Program Files\qemu\qemu-system-x86_64.exe" -ArgumentList $a -WorkingDirectory E:\stickcopy -PassThru -RedirectStandardError "E:\stickcopy\m27\$tag.err"
"pid=$($p.Id)"
