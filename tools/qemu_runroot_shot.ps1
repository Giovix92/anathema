param($root="ws_control.img",$tag="shot",$secs=200)
Set-Location E:\stickcopy
$q="C:\Program Files\qemu\qemu-system-x86_64.exe"; $log="E:\stickcopy\oc\$tag.log"; Remove-Item $log,"E:\stickcopy\oc\$tag*.png" -ErrorAction SilentlyContinue
$a="-machine q35 -accel whpx,kernel-irqchip=off -cpu EPYC-Rome -m 16G -smp 4 -display none -vga std -monitor tcp:127.0.0.1:4455,server,nowait -serial file:$log -no-reboot -snapshot -drive if=pflash,format=raw,readonly=on,file=code.fd -drive if=pflash,format=raw,file=vars.fd -device qemu-xhci,id=xhci -drive file=stick71.img,format=raw,if=none,id=usbstick -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 -drive file=oc\$root,format=raw,if=none,id=rootdisk -device usb-storage,bus=xhci.0,drive=rootdisk"
$p=Start-Process $q -ArgumentList $a -WorkingDirectory E:\stickcopy -PassThru -RedirectStandardError "E:\stickcopy\oc\$tag.err" -WindowStyle Hidden
function mon($cmd){ $c=New-Object Net.Sockets.TcpClient("127.0.0.1",4455); $s=$c.GetStream(); $w=New-Object IO.StreamWriter($s); $w.AutoFlush=$true; Start-Sleep -Milliseconds 300; $w.WriteLine($cmd); Start-Sleep -Seconds 2; $c.Close() }
Start-Sleep ($secs-60); mon "screendump E:/stickcopy/oc/${tag}_a.png -f png"
Start-Sleep 58; mon "screendump E:/stickcopy/oc/${tag}_b.png -f png"
"exited=$($p.HasExited)"; Stop-Process $p -Force -ErrorAction SilentlyContinue
$t=Get-Content $log; "lines=$($t.Count)"
$t | Select-String "WindowServer|posix_spawn\(|Unable to verify|panic\(cpu|exited due to SIG|abnormal" | Where-Object { $_.Line -notmatch "lint|failed lookup" } | Select-Object -First 40 | % { $_.Line.Substring(0,[math]::Min(230,$_.Line.Length)) }
Get-ChildItem E:\stickcopy\oc\$tag*.png | Select Name,Length | ft -auto
