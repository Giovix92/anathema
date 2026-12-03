st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 200
st "procs $(/bin/ps -axo comm | /usr/bin/grep -E 'Installer|loginwindow|Setup|WindowServer' | /usr/bin/sed 's#.*/##' | /usr/bin/tr '\n' ',')"
P=$(/usr/bin/pgrep -x "Installer Progress" | /usr/bin/head -1)
/usr/bin/log show --last 6m --info --style compact --predicate "processID == $P" 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -i -E "shield|window|phase|progress|screen|boot" | /usr/bin/cut -c25-230 | /usr/bin/head -40 | /usr/bin/sed 's/^/IP| /'
/bin/sleep 120
st end
