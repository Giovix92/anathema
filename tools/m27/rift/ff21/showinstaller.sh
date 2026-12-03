#!/bin/sh
/bin/sleep 120
for v in CA_DISABLE_DIRTY_REGIONS CA_DISABLE_BACKDROP_CACHE CA_DISABLE_WINDOW_FLATTENING CA_DISABLE_OCCLUSION_CULLING CA_ALWAYS_RENDER; do /bin/launchctl setenv $v 1; done
/bin/launchctl kill SIGKILL system/com.apple.WindowServer
/bin/sleep 45
cat > /tmp/kick.js <<'JS'
ObjC.import('Cocoa');
var app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
var w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(100,100,800,500), 0, $.NSBackingStoreBuffered, false);
w.backgroundColor = $.NSColor.redColor; w.level = 2000; w.makeKeyAndOrderFront(null); w.display;
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(100));
w.orderOut(null);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(86400));
JS
/usr/bin/osascript -l JavaScript /tmp/kick.js > /dev/null 2>&1 &
/bin/sleep 30
"/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer" /usr/local/share/anathema/hello27.pkg > /dev/null 2>&1 &
cat > /tmp/pf.js <<'JS'
ObjC.import('Cocoa');
var app = $.NSApplication.sharedApplication;
ObjC.bindFunction('SLSSetDebugOptions', ['int', ['int']]);
$.SLSSetDebugOptions(-2147483576);
JS
/bin/sleep 100
/usr/local/bin/osadbg -l JavaScript /tmp/pf.js > /dev/null 2>&1
echo "anathema: installer shown" > /dev/console
