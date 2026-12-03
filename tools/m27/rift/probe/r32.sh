W=$(dirname $0)
/bin/sleep 150
echo "spindump: $(/bin/ls -la /usr/sbin/spindump /usr/bin/sample 2>&1 | /usr/bin/tr '\n' ' ')"
/usr/sbin/spindump WindowServer 5 1 -file $W/ws.txt -noProcessingWhileSampling >/dev/null 2>&1 || /usr/bin/sample WindowServer 5 -file $W/ws.txt >/dev/null 2>&1
echo "spindump done $(/bin/ls -la $W/ws.txt 2>&1)"
/bin/launchctl list 2>/dev/null | /usr/bin/awk '$2 != "0" && $2 != "-"' > $W/crash.txt
/usr/bin/log show --last 4m --style compact --predicate 'process == "WindowServer"' 2>&1 | /usr/bin/grep -i -E "error|fail|timeout|invalid|unable|wait" | /usr/bin/cut -c25-260 | /usr/bin/awk '!seen[$0]++' | /usr/bin/head -200 > $W/wslog.txt
/bin/sync
echo "files $(/bin/ls -la $W | /usr/bin/tr '\n' ' ')"
