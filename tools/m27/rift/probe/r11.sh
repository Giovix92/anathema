L() { /usr/bin/log show --last "$2" --info --style compact --predicate "$1" 2>&1 | /usr/bin/grep -v -E "^Timestamp|^Filtering" | /usr/bin/cut -c1-240; }
/usr/sbin/sysctl -w net.necp.drop_management_level=0 >/dev/null
/bin/sleep 90
/usr/sbin/kextstat 2>&1 | /usr/bin/grep -i anathema
/usr/sbin/ioreg -w0 2>&1 | /usr/bin/grep -i -E "Anathema|AnaDisplay|IOAccelDisplayPipe|AGDC" | /usr/bin/head -10
/bin/ps -axo pid,etime,comm | /usr/bin/grep -i -E "loginwindow|WindowServer|Dock|Finder|SystemUIServer|ControlCenter"
L 'process == "WindowServer" AND (messageType >= 16 OR composedMessage CONTAINS[c] "display" OR composedMessage CONTAINS[c] "presentment")' 150s | /usr/bin/tail -25
L 'process == "kernel" AND composedMessage CONTAINS[c] "Ana"' 200s | /usr/bin/tail -15
L 'process == "loginwindow" AND (messageType >= 16 OR composedMessage CONTAINS[c] "login" OR composedMessage CONTAINS[c] "window")' 150s | /usr/bin/tail -15
