/bin/sleep 110
ls -la /usr/bin/sample 2>&1
/usr/bin/sample WindowServer 3 -file /tmp/ws.txt >/dev/null 2>&1
/usr/bin/grep -c "" /tmp/ws.txt
/usr/bin/awk '/Call graph:/,/Total number in stack/' /tmp/ws.txt | /usr/bin/grep -E "Thread_|Present|Display|Pipe|Swap|Wait|wait|semaphore|IOConnect|mach_msg|Compositor|Update|Vsync|VBL|Fence|Stamp|Accel|CA::|render" | /usr/bin/cut -c1-200 | /usr/bin/head -90
