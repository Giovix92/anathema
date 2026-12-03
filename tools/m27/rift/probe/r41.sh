st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
cat > /tmp/red.js <<'JS'
ObjC.import('Cocoa');
var app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
ObjC.bindFunction("SLSInitialEnableOfDisplayUpdates", ["int", []]);
var er = $.SLSInitialEnableOfDisplayUpdates();
console.log("SLSInitialEnableOfDisplayUpdates -> " + er);
var scr = $.NSScreen.screens;
console.log('screens ' + scr.count);
var w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(100,100,800,500), 0, $.NSBackingStoreBuffered, false);
w.backgroundColor = $.NSColor.redColor;
w.level = 2000;
w.makeKeyAndOrderFront(null);
w.display;
app.activateIgnoringOtherApps(true);
console.log('window ' + w.windowNumber + ' visible ' + w.isVisible);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(150));
JS
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red.txt 2>&1 &
R=$!
st "red window started"
/bin/sleep 40
/usr/bin/sed 's/^/RED| /' /tmp/red.txt
st "mode $(/usr/bin/log show --last 6m --style compact --predicate 'process == \"WindowServer\" AND composedMessage CONTAINS \"Startup Mode\"' 2>/dev/null | /usr/bin/grep -o 'Startup Mode[^,]*' | /usr/bin/head -1)"
/bin/sleep 100
/bin/kill -9 $R 2>/dev/null
st end
