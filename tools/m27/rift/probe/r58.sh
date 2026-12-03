st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
B="/System/Library/CoreServices/Installer Progress.app/Contents/MacOS/Installer Progress"
/usr/bin/grep -a -o -E '[[:print:]]{6,}' "$B" | /usr/bin/grep -i -E "phase|/var/|/private|\.plist|IAS[A-Z]|shield" | /usr/bin/sort -u | /usr/bin/head -60 | /usr/bin/sed 's/^/STR| /'
"/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer" > /tmp/inst.txt 2>&1 &
I=$!
st "Installer.app launched pid $I"
/bin/sleep 100
st "installer alive $(/bin/ps -p $I -o comm= 2>/dev/null | /usr/bin/sed 's#.*/##')"
/usr/bin/head -c 2000 /tmp/inst.txt | /usr/bin/sed 's/^/INS| /'
/bin/sleep 60
st end
