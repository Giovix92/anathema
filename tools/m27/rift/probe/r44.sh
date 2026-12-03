st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
cat > /tmp/red.js <<'JS'
ObjC.import('Cocoa'); ObjC.import('CoreGraphics');
var app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
var d = $.CGMainDisplayID();
var m = $.CGDisplayCopyDisplayMode(d);
console.log('main ' + d + ' refresh ' + $.CGDisplayModeGetRefreshRate(m) + ' w ' + $.CGDisplayModeGetWidth(m) + ' active ' + $.CGDisplayIsActive(d) + ' asleep ' + $.CGDisplayIsAsleep(d) + ' online ' + $.CGDisplayIsOnline(d));
var w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(100,100,800,500), 0, $.NSBackingStoreBuffered, false);
ObjC.bindFunction('SLSRunningOnInstallerDisk', ['bool', []]);
console.log('installerDisk ' + $.SLSRunningOnInstallerDisk());
ObjC.bindFunction('SLSMainConnectionID', ['int', []]);
ObjC.bindFunction('SLSSetWindowTags', ['int', ['int', 'int', 'unsigned long long *', 'int']]);
w.backgroundColor = $.NSColor.redColor; w.level = 2000;
var tg = Ref(); tg[0] = 1073741824;
console.log('settags ' + $.SLSSetWindowTags($.SLSMainConnectionID(), w.windowNumber, tg, 64));
w.makeKeyAndOrderFront(null); w.display;
console.log('window ' + w.windowNumber + ' visible ' + w.isVisible + ' onActiveSpace ' + w.isOnActiveSpace + ' occl ' + w.occlusionState);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(200));
JS
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red.txt 2>&1 &
R=$!
/bin/sleep 25
st "sampling ws"
/usr/bin/sample WindowServer 3 -file /tmp/ws.txt > /dev/null 2>&1 &
S=$!; /bin/sleep 50; /bin/kill -9 $S 2>/dev/null
st "sampled"
/usr/bin/sed 's/^/RED| /' /tmp/red.txt
/usr/bin/awk '/Thread_/{c=14} c>0{print substr($0,1,170); c--}' /tmp/ws.txt | /usr/bin/head -260 | /usr/bin/sed "s/^/WST| /"
/bin/kill -9 $R 2>/dev/null
st end
