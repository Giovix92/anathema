st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
/usr/bin/log config --mode "level:debug" --subsystem com.apple.SkyLight 2>&1 | /usr/bin/sed 's/^/LC| /'
/usr/bin/log config --mode "level:debug" --subsystem com.apple.CoreDisplay 2>&1 | /usr/bin/sed 's/^/LC| /'
/bin/launchctl debug system/com.apple.WindowServer --stdout /tmp/ws.out --stderr /tmp/ws.err > /tmp/dbg.txt 2>&1 &
/bin/sleep 3
/bin/launchctl kill SIGKILL system/com.apple.WindowServer 2>&1 | /usr/bin/sed 's/^/KL| /'
/bin/sleep 45
st "ws restarted pid $(/usr/bin/pgrep -x WindowServer | /usr/bin/tr '
' ' ')"
NEWWS=$(/usr/bin/pgrep -x WindowServer | /usr/bin/head -1)
cat > /tmp/red.js <<'JS'
ObjC.import('Cocoa'); ObjC.import('CoreGraphics');
var app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
ObjC.bindFunction('SLSRunningOnInstallerDisk', ['bool', []]);
console.log('installerDisk ' + $.SLSRunningOnInstallerDisk());
var w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(100,100,800,500), 0, $.NSBackingStoreBuffered, false);
w.backgroundColor = $.NSColor.redColor; w.level = 2000; w.makeKeyAndOrderFront(null); w.display;
console.log('window ' + w.windowNumber + ' visible ' + w.isVisible + ' occl ' + w.occlusionState);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(5));
console.log('after5 occl ' + w.occlusionState);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(150));
JS
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red.txt 2>&1 &
R=$!
st "red started"
/bin/sleep 45
/usr/bin/sed 's/^/RED| /' /tmp/red.txt
st "red output above"
/bin/sleep 25
/bin/launchctl print system/com.apple.WindowServer 2>&1 | /usr/bin/grep -i -E "last exit|exit reason|runs|state|signal|termination" | /usr/bin/sed 's/^/LX| /'
/usr/bin/log show --last 5m --info --style compact --predicate 'process == "launchd" AND composedMessage CONTAINS[c] "exited"' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -i windowserver | /usr/bin/cut -c25-260 | /usr/bin/sed 's/^/LX| /'
/usr/bin/log show --last 5m --style compact --predicate 'process == "kernel" AND composedMessage CONTAINS[c] "WindowServer"' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-260 | /usr/bin/tail -10 | /usr/bin/sed 's/^/KX| /'
/usr/bin/log show --last 15m --info --style compact --predicate 'process == "WindowServer" AND messageType >= 16' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -v -E "bluetooth|RemoteHID|offline display|Display id 0x0|Triage|sysctlbyname|GetThermal|CARenderServer|WSGVA|SMC|HIDSession|IOHIDSession|pboard|defaults" | /usr/bin/cut -c25-300 | /usr/bin/awk '!seen[substr($0,30)]++' | /usr/bin/tail -40 | /usr/bin/sed 's/^/FLT| /'
/usr/bin/sed 's/^/DBG| /' /tmp/dbg.txt | /usr/bin/head -5
/bin/ls -la /tmp/ws.err /tmp/ws.out 2>&1 | /usr/bin/sed 's/^/ERR| /'
/usr/bin/tail -c 5000 /tmp/ws.err 2>/dev/null | /usr/bin/sed 's/^/ERR| /'
/usr/bin/log show --last 4m --info --debug --style compact --predicate "processID == $NEWWS" 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -v -E "bluetooth|RemoteHID|TCC|xpc:connection|runningboard|EventDelivery|Focus" | /usr/bin/cut -c25-260 | /usr/bin/tail -45 | /usr/bin/sed 's/^/LAST| /'
/bin/sleep 20
/bin/kill -9 $R 2>/dev/null
st end
