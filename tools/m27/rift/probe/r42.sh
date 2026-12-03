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
w.backgroundColor = $.NSColor.redColor; w.level = 2000; w.makeKeyAndOrderFront(null); w.display;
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
/usr/bin/grep -E "Thread_|^ {4,12}[0-9]+ " /tmp/ws.txt | /usr/bin/cut -c1-170 | /usr/bin/awk '{ if ($0 ~ /Thread_/) { print; d=0 } else if (d < 9) { print; d++ } }' | /usr/bin/head -230 | /usr/bin/sed 's/^/WST| /'
/bin/kill -9 $R 2>/dev/null
st end
