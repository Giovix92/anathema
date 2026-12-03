/bin/sleep 200
/usr/bin/log show --last 10m --info --style compact --predicate 'process == "WindowServer" AND subsystem == "com.apple.CoreDisplay"' 2>&1 | /usr/bin/grep -E "^20" | /usr/bin/grep -v -E "cursor|nstall.iming|Thermal" | /usr/bin/cut -c25-230 | /usr/bin/awk '!seen[$0]++' | /usr/bin/grep -i -E "display 0x|Found|offline|online|override|EDID|Created FB" | /usr/bin/head -25
/usr/bin/log show --last 10m --style compact --predicate 'process == "loginwindow" AND messageType >= 16' 2>&1 | /usr/bin/grep -i "display" | /usr/bin/head -3
/bin/ps -axo pid,etime,comm | /usr/bin/grep -i -E "Dock|Finder|SystemUIServer" | /usr/bin/head
