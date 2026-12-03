/bin/sleep 150
/usr/bin/log show --last 10m --info --debug --style compact --predicate 'process == "WindowServer" AND subsystem == "com.apple.CoreDisplay"' 2>&1 | /usr/bin/grep -v -E "^Timestamp|^Filtering|cursor|nstall.iming" | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-260 | /usr/bin/awk '!seen[$0]++' | /usr/bin/head -120
