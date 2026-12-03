st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/cp "$1/hello27.pkg" /tmp/hello27.pkg 2>&1 | /usr/bin/sed 's/^/CP| /'
/bin/ls -la /tmp/hello27.pkg | /usr/bin/sed 's/^/CP| /'
/bin/sleep 150
"/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer" /tmp/hello27.pkg > /tmp/inst.txt 2>&1 &
I=$!
st "Installer launched with pkg, pid $I"
/bin/sleep 70
st "installer alive: $(/bin/ps -p $I -o comm= 2>/dev/null | /usr/bin/sed 's#.*/##')"
/usr/bin/head -c 1500 /tmp/inst.txt | /usr/bin/sed 's/^/INS| /'
/usr/bin/log show --last 2m --info --style compact --predicate "processID == $I" 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -v -E "gestalt|CarbonCore|xpc:conn|TCC|runningboard|CFPasteboard" | /usr/bin/cut -c25-220 | /usr/bin/tail -30 | /usr/bin/sed 's/^/ILOG| /'
/bin/sleep 120
st end
