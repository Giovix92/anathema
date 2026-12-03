st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 140
/sbin/mount -uw / 2>&1 | /usr/bin/sed 's/^/MNT| /'
/bin/mkdir -p /System/Installation 2>&1 | /usr/bin/sed 's/^/MKD| /'
st "installation dir: $(/bin/ls -ld /System/Installation 2>&1)"
/usr/bin/killall -9 WindowServer
st "ws killed"
/bin/sleep 25
st "ws pid $(/usr/bin/pgrep -x WindowServer)"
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
/bin/sleep 90
/bin/kill -9 $R 2>/dev/null
st end
