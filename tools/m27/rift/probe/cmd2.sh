# usage: cmd.sh RUNSCRIPT TAG STICK [EXTRA...]  -> builds cmd.img with run.sh, boots, waits for end, prints out.txt
S=$1; TAG=$2; STICK=${3:-m27\stick_m27ds.img}; shift 3; EXTRA="$*"
cd /e/stickcopy/m27; powershell.exe -NoProfile -Command "Get-Process qemu-system-x86_64 -ErrorAction SilentlyContinue | Stop-Process -Force"; sleep 2
wsl.exe bash -lc "cd /mnt/e/stickcopy/m27 && rm -f cmd.img && truncate -s 256M cmd.img && mformat -i cmd.img -F -v ANXCMD :: && echo go > /tmp/a.txt && mcopy -i cmd.img /tmp/a.txt ::/ANXCMD.TXT && mcopy -i cmd.img '$S' ::/run.sh && mcopy -i cmd.img pkg/hello27.pkg ::/hello27.pkg && mdir -i cmd.img ::/ | grep -i run"
powershell.exe -NoProfile -File E:/stickcopy/m27/boot27.ps1 -stick "$STICK" -tag $TAG -extra "-drive file=m27\cmd.img,format=raw,if=none,id=cmd -device ide-hd,bus=ide.1,drive=cmd $EXTRA"
for i in $(seq 1 200); do sleep 5; grep -a -q "m27diag: end\|panic(" $TAG.log 2>/dev/null && break; done
grep -a "m27diag:\|panic(" $TAG.log | grep -v "open() failed" | head -5
powershell.exe -NoProfile -Command "Get-Process qemu-system-x86_64 -ErrorAction SilentlyContinue | Stop-Process -Force"
