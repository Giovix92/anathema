/bin/sleep 330
/bin/ps -axo pid,etime,comm | /usr/bin/grep -i -E "loginwindow|Dock|Finder|SystemUIServer|ControlCenter|WindowManager|NotificationCenter" | /usr/bin/cut -c1-120
/usr/bin/log show --last 260s --info --style compact --predicate 'process == "loginwindow" AND (subsystem BEGINSWITH "com.apple.login" OR messageType >= 16)' 2>&1 | /usr/bin/grep -v -E "^Timestamp|^Filtering|CFPasteboard|XPCErrorDescription|Invalidation reason|^\}" | /usr/bin/cut -c1-220 | /usr/bin/awk '!seen[substr($0,25)]++' | /usr/bin/tail -60
/usr/bin/grep -c "anathema-dp: transaction" /dev/null
