st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/usr/bin/plutil -p /System/Library/LaunchDaemons/com.apple.InstallerProgress.plist 2>&1 | /usr/bin/head -40 | /usr/bin/sed 's/^/PL| /'
/usr/bin/plutil -p "/System/Library/CoreServices/Installer Progress.app/Contents/Info.plist" 2>&1 | /usr/bin/head -30 | /usr/bin/sed 's/^/IPL| /'
B="/System/Library/CoreServices/Installer Progress.app/Contents/MacOS/Installer Progress"
/usr/bin/grep -a -o -E '[[:print:]]{5,}' "$B" | /usr/bin/grep -v -E '^[-+]\[|block_invoke|^_' | /usr/bin/grep -E '^[A-Za-z][A-Za-z0-9_.-]{4,60}$' | /usr/bin/grep -i -E "debug|show|test|demo|progress|phase|status|mach|xpc|com\.apple|default|key|UI" | /usr/bin/sort -u | /usr/bin/head -80 | /usr/bin/sed 's/^/KEY| /'
/usr/bin/find / -xdev -name "*.pkg" -maxdepth 6 2>/dev/null | /usr/bin/head -20 | /usr/bin/sed 's/^/PKG| /'
/usr/bin/find /System/Library /Library -name "*.pkg" -maxdepth 8 2>/dev/null | /usr/bin/head -20 | /usr/bin/sed 's/^/PKG2| /'
/bin/ls "/System/Library/CoreServices/Install in Progress.app/Contents/MacOS/" 2>&1 | /usr/bin/sed 's/^/IIP| /'
st end
