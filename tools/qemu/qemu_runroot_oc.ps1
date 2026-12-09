param($root,$tag,$secs=240,$stick="stick71.img")
Set-Location E:\stickcopy
$q="C:\Program Files\qemu\qemu-system-x86_64.exe"; $log="E:\stickcopy\oc\$tag.log"; Remove-Item $log -ErrorAction SilentlyContinue
$a="-machine q35 -accel whpx,kernel-irqchip=off -cpu EPYC-Rome -m 24G -smp 4 -display none -vga std -serial file:$log -no-reboot -snapshot -drive if=pflash,format=raw,readonly=on,file=code.fd -drive if=pflash,format=raw,file=vars.fd -device qemu-xhci,id=xhci -drive file=$stick,format=raw,if=none,id=usbstick -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 -drive file=oc\$root,format=raw,if=none,id=rootdisk -device usb-storage,bus=xhci.0,drive=rootdisk"
$p=Start-Process $q -ArgumentList $a -WorkingDirectory E:\stickcopy -PassThru -RedirectStandardError "E:\stickcopy\oc\$tag.err" -WindowStyle Hidden
Start-Sleep $secs; "exited=$($p.HasExited)"; Stop-Process $p -Force -ErrorAction SilentlyContinue
$t=Get-Content $log; "lines=$($t.Count)"
$t | Select-String "WindowServer|audiomxd|posix_spawn|Unable to verify|SIGKILL|SIGILL|panic\(cpu|exited due to|System Integrity" | Where-Object { $_.Line -notmatch "lint" } | Select-Object -First 60 | % { $_.Line.Substring(0,[math]::Min(240,$_.Line.Length)) }
