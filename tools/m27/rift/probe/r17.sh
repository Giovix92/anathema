/bin/sleep 330
/usr/bin/log show --last 280s --info --style compact --predicate 'process == "loginwindow"' > /tmp/lw.txt 2>&1
/usr/bin/wc -l < /tmp/lw.txt
/usr/bin/grep -v -E "Timestamp|Filtering|Gestalt|CFPasteboard|XPCErrorDescription|Invalidation reason|libxpc|corespotlight|Biome|CoreAnalytics|appleevents|launchservices|OpenDirectory|RunningBoard|TCC|^\}" /tmp/lw.txt | /usr/bin/cut -c1-220 | /usr/bin/tail -45
