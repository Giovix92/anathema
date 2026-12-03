/bin/sleep 110
/usr/bin/log show --last 300s --info --debug --style compact --predicate 'process == "loginwindow"' 2>&1 | /usr/bin/grep -v -E "^Timestamp|^Filtering|Gestalt|corespotlight|Biome|CoreAnalytics|libxpc|CFPasteboard|XPCErrorDescription|Invalidation reason|^\}" | /usr/bin/cut -c1-230 | /usr/bin/awk '!seen[substr($0,25)]++' | /usr/bin/head -150
