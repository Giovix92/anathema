L() { /usr/bin/log show --last "$2" --info --debug --style compact --predicate "$1" 2>&1 | /usr/bin/grep -v -E "^Timestamp|^Filtering|Bluetooth|RemoteHID|FocusManager|process death|^\)\}" | /usr/bin/cut -c1-260; }
/bin/sleep 100
echo "== WS display"; L 'process == "WindowServer" AND (category CONTAINS[c] "display" OR subsystem CONTAINS[c] "CoreDisplay" OR composedMessage CONTAINS[c] "display" OR composedMessage CONTAINS[c] "Presentment" OR composedMessage CONTAINS[c] "pipe" OR composedMessage CONTAINS[c] "Metal" OR composedMessage CONTAINS[c] "compositor")' 200s | /usr/bin/head -70
echo "== WS errors"; L 'process == "WindowServer" AND messageType >= 16' 200s | /usr/bin/head -30
echo "== kernel ana"; L 'process == "kernel" AND (composedMessage CONTAINS[c] "Ana" OR composedMessage CONTAINS[c] "IOAccel" OR composedMessage CONTAINS[c] "AGDC" OR composedMessage CONTAINS[c] "IOPresent")' 250s | /usr/bin/head -40
/usr/sbin/ioreg -l -w0 -c AnathemaGA 2>&1 | /usr/bin/grep -v IOKitDiag | /usr/bin/grep -E "\"[A-Za-z]" | /usr/bin/cut -c1-200 | /usr/bin/head -40
