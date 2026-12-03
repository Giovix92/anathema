L() { /usr/bin/log show --last "$2" --info --style compact --predicate "$1" 2>&1 | /usr/bin/grep -v -E "^Timestamp|^Filtering" | /usr/bin/cut -c1-230; }
/usr/sbin/sysctl -w net.necp.drop_management_level=0 >/dev/null
/bin/sleep 70
/bin/launchctl list | /usr/bin/awk '/WindowServer|loginwindow|Dock|Finder|SystemUIServer/'
/bin/ps -axo pid,etime,comm | /usr/bin/grep -i -E "loginwindow|WindowServer|Dock|Finder|SystemUIServer"
L 'process == "WindowServer" AND messageType >= 16' 120s | /usr/bin/head -12
L 'process == "loginwindow"' 120s | /usr/bin/tail -25
/usr/bin/pmset -g systemstate 2>&1 | /usr/bin/head -3
echo "slp: try"; /usr/bin/pmset sleepnow 2>&1
