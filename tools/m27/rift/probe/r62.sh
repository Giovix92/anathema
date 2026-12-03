st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/cp "$1/hello27.pkg" /tmp/hello27.pkg
/bin/sleep 150
W=$(/usr/bin/pgrep -x WindowServer | /usr/bin/head -1)
st "phaseA ws $W env $(/bin/ps eww -p $W 2>/dev/null | /usr/bin/grep -o 'CA_DISABLE_DIRTY_REGIONS=1' | /usr/bin/head -1) runs $(/bin/launchctl print system/com.apple.WindowServer 2>/dev/null | /usr/bin/grep -E '^\s*runs' | /usr/bin/tr -d '\t ')"
cat > /tmp/red.js <<'JS'
ObjC.import('Cocoa');
var app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
var w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(40,40,300,200), 0, $.NSBackingStoreBuffered, false);
w.backgroundColor = $.NSColor.redColor; w.level = 2000; w.makeKeyAndOrderFront(null); w.display;
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(400));
JS
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red1.txt 2>&1 &
st "phaseA red window up"
/bin/sleep 70
st "phaseA ws now $(/usr/bin/pgrep -x WindowServer | /usr/bin/head -1)"
for v in CA_DISABLE_DIRTY_REGIONS CA_DISABLE_BACKDROP_CACHE CA_DISABLE_WINDOW_FLATTENING CA_DISABLE_OCCLUSION_CULLING CA_ALWAYS_RENDER; do /bin/launchctl setenv $v 1; done
/bin/launchctl kill SIGKILL system/com.apple.WindowServer
/bin/sleep 45
st "phaseB ws $(/usr/bin/pgrep -x WindowServer | /usr/bin/head -1)"
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red2.txt 2>&1 &
/bin/sleep 20
"/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer" /tmp/hello27.pkg > /tmp/inst.txt 2>&1 &
st "phaseB red + installer launched"
/bin/sleep 150
st "phaseB ws $(/usr/bin/pgrep -x WindowServer | /usr/bin/head -1) installer $(/usr/bin/pgrep -x Installer)"
/bin/sleep 60
st end
