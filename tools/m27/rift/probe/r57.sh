st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
B="/System/Library/CoreServices/Installer Progress.app/Contents/MacOS/Installer Progress"
/bin/ls -la "$B" 2>&1 | /usr/bin/sed 's/^/BIN| /'
/usr/bin/otool -L "$B" 2>/dev/null | /usr/bin/sed 's/^/LIB| /' | /usr/bin/head -30
/usr/bin/strings -a "$B" | /usr/bin/grep -i -E "phase|/var/|/private|\.plist|nvram|IAS|progress|shield|logo|Apple" | /usr/bin/sort -u | /usr/bin/head -80 | /usr/bin/sed 's/^/STR| /'
for L in $(/usr/bin/otool -L "$B" 2>/dev/null | /usr/bin/grep -i -E "Install|OSInstall|IAS" | /usr/bin/awk '{print $1}'); do
  echo "FW| $L"
  /usr/bin/strings -a "$L" 2>/dev/null | /usr/bin/grep -i -E "phase" | /usr/bin/grep -E "/|plist|key|Key" | /usr/bin/sort -u | /usr/bin/head -30 | /usr/bin/sed 's/^/FWS| /'
done
/bin/launchctl list 2>/dev/null | /usr/bin/grep -i -E "install|progress|osinstall|setup" | /usr/bin/sed 's/^/LJ| /'
/bin/ls /System/Library/LaunchDaemons /System/Library/LaunchAgents 2>/dev/null | /usr/bin/grep -i -E "install|progress" | /usr/bin/sed 's/^/LD| /'
/bin/ls -d /Applications/* /System/Applications/* /System/Library/CoreServices/*Install* 2>/dev/null | /usr/bin/grep -i -E "install|setup" | /usr/bin/sed 's/^/APP| /'
/bin/ls -la /var/db/ 2>/dev/null | /usr/bin/grep -i -E "install|phase|setup" | /usr/bin/sed 's/^/VDB| /'
/usr/sbin/nvram -p 2>/dev/null | /usr/bin/grep -i -E "install|phase|boot-args|recovery" | /usr/bin/cut -c1-150 | /usr/bin/sed 's/^/NV| /'
st end
