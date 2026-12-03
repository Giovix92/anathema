/bin/sleep 150
/usr/sbin/spindump WindowServer 3 1 -file /tmp/ws.txt >/dev/null 2>&1
echo "ws stack file $(/usr/bin/wc -l < /tmp/ws.txt)"
/usr/bin/grep -E "^ *Thread 0x|^ +[0-9]+ +[A-Za-z_<\[]" /tmp/ws.txt | /usr/bin/grep -v "^ *[0-9]* *start " | /usr/bin/cut -c1-170 | /usr/bin/awk '{print "WS| " $0}' | /usr/bin/head -400
/bin/launchctl list 2>/dev/null | /usr/bin/awk '$2 != "0" && $2 != "-" {print "CRASH| " $0}' | /usr/bin/head -30
