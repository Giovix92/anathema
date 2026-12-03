# usage: fix.sh N   (runs ffN.img fix pass, kills qemu when DONE)
cd /e/stickcopy/m27
sed "s/ff4\.img/ff$1.img/" run_ff4.ps1 > run_ff$1.ps1
powershell.exe -NoProfile -Command "Get-Process qemu-system-x86_64 -ErrorAction SilentlyContinue | Stop-Process -Force" ; sleep 2
rm -f ff$1.log
powershell.exe -NoProfile -Command "Start-Process powershell -ArgumentList '-NoProfile','-File','E:\stickcopy\m27\run_ff$1.ps1','-mode','inst','-tag','ff$1' -WindowStyle Hidden"
for i in $(seq 1 120); do sleep 5; grep -a -q "fix: DONE" ff$1.log 2>/dev/null && break; done
sleep 3; grep -a "fix:" ff$1.log | grep -v "plist\|<key>\|<dict\|DOCTYPE\|xml version" | cut -c1-200
powershell.exe -NoProfile -Command "Get-Process qemu-system-x86_64 -ErrorAction SilentlyContinue | Stop-Process -Force"
