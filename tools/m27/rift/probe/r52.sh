st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
/bin/launchctl debug system/com.apple.WindowServer --stdout /tmp/ws.out --stderr /tmp/ws.err 2>&1 | /usr/bin/sed 's/^/DBG| /'
/usr/bin/killall -9 WindowServer
/bin/sleep 30
st "ws restarted pid $(/usr/bin/pgrep -x WindowServer)"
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
/bin/ls -la /tmp/ws.err /tmp/ws.out 2>&1 | /usr/bin/sed 's/^/ERR| /'
/usr/bin/tail -c 6000 /tmp/ws.err 2>/dev/null | /usr/bin/sed 's/^/ERR| /'
/usr/bin/tail -c 2000 /tmp/ws.out 2>/dev/null | /usr/bin/sed 's/^/OUT| /'
/usr/bin/log show --last 3m --info --debug --style compact --predicate 'process == "WindowServer" AND (messageType == 16 OR messageType == 17)' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-260 | /usr/bin/tail -20 | /usr/bin/sed 's/^/FLT| /'
/bin/sleep 20
/bin/kill -9 $R 2>/dev/null
st end
