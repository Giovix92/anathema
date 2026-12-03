/bin/sleep 240
/bin/ps -axo pid,etime,comm | /usr/bin/grep -i -E "loginwindow|Dock|Finder|SystemUIServer|WindowServer" | /usr/bin/cut -c1-120
