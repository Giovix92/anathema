T() { "$@" & p=$!; i=0; while kill -0 $p 2>/dev/null && [ $i -lt 20 ]; do /bin/sleep 1; i=$((i+1)); done; kill -9 $p 2>/dev/null; }
/bin/sleep 30
/usr/bin/pmset -g 2>&1 | /usr/bin/head -20
/usr/bin/pmset -g cap 2>&1
/usr/bin/pmset -g assertions 2>&1 | /usr/bin/head -20
echo "slp: going to sleep $(/bin/date)"; /usr/bin/pmset sleepnow 2>&1
/bin/sleep 45
echo "slp: back $(/bin/date)"
/usr/bin/pmset -g log 2>&1 | /usr/bin/grep -E " Sleep | Wake |DarkWake|Failure" | /usr/bin/tail -8
/usr/sbin/sysctl kern.sleeptime kern.waketime 2>&1
