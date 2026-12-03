st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
for v in CA_DISABLE_DIRTY_REGIONS CA_DISABLE_BACKDROP_CACHE CA_DISABLE_WINDOW_FLATTENING CA_DISABLE_OCCLUSION_CULLING CA_ALWAYS_RENDER; do /bin/launchctl setenv $v 1; done
/bin/launchctl getenv CA_DISABLE_DIRTY_REGIONS | /usr/bin/sed 's/^/ENV| /'
/bin/launchctl kill SIGKILL system/com.apple.WindowServer 2>&1 | /usr/bin/sed 's/^/KL| /'
/bin/sleep 45
NEWWS=$(/usr/bin/pgrep -x WindowServer | /usr/bin/head -1)
st "ws restarted $NEWWS env $(/bin/ps eww -p $NEWWS 2>/dev/null | /usr/bin/grep -o 'CA_DISABLE_DIRTY_REGIONS=1' | /usr/bin/head -1)"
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
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(100));
w.orderOut(null);
console.log('red ordered out');
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(900));
JS
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red.txt 2>&1 &
R=$!
st "red started"
/bin/cp "$1/hello27.pkg" /tmp/hello27.pkg
/bin/sleep 30
"/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer" /tmp/hello27.pkg > /tmp/inst.txt 2>&1 &
st "installer launched"
cat > /tmp/pf.js <<'JS'
ObjC.import('Cocoa');
var app = $.NSApplication.sharedApplication;
ObjC.bindFunction('SLSSetDebugOptions', ['int', ['int']]);
console.log('pageflip off -> ' + $.SLSSetDebugOptions(-2147483576));
JS
/bin/sleep 100
/usr/local/bin/osadbg -l JavaScript /tmp/pf.js > /tmp/pf.txt 2>&1
st "pageflip: $(/usr/bin/tail -1 /tmp/pf.txt)"
cat > /tmp/nav.js <<'JS'
ObjC.import('Cocoa'); ObjC.import('CoreGraphics');
var app = $.NSApplication.sharedApplication;
function pause(t){ $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(t)); }
var apps = $.NSWorkspace.sharedWorkspace.runningApplications;
var inst = null;
for (var i = 0; i < apps.count; i++) { var a = apps.objectAtIndex(i); if (ObjC.unwrap(a.localizedName) == 'Installer') inst = a; }
console.log('installer app ' + (inst ? inst.processIdentifier : 'none'));
for (var k = 0; k < 5; k++) {
  if (inst) console.log('activate ' + inst.activateWithOptions(3));
  pause(3);
  var d = $.CGEventCreateKeyboardEvent($(), 36, true); var u = $.CGEventCreateKeyboardEvent($(), 36, false);
  if (inst) { $.CGEventPostToPid(inst.processIdentifier, d); $.CGEventPostToPid(inst.processIdentifier, u); }
  $.CGEventPost(0, d); $.CGEventPost(0, u);
  console.log('return ' + k);
  pause(40);
}
JS
st "nav start"
/usr/local/bin/osadbg -l JavaScript /tmp/nav.js > /tmp/nav.txt 2>&1
st "nav done $(/usr/bin/tr '
' ' ' < /tmp/nav.txt | /usr/bin/cut -c1-150)"
/bin/sleep 45
/usr/bin/sed 's/^/RED| /' /tmp/red.txt
st "red output above"
/bin/sleep 600
/bin/launchctl print system/com.apple.WindowServer 2>&1 | /usr/bin/grep -i -E "last exit|exit reason|runs|state|signal|termination" | /usr/bin/sed 's/^/LX| /'
/usr/bin/log show --last 5m --info --style compact --predicate 'process == "launchd" AND composedMessage CONTAINS[c] "exited"' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -i windowserver | /usr/bin/cut -c25-260 | /usr/bin/sed 's/^/LX| /'
/usr/bin/log show --last 5m --style compact --predicate 'process == "kernel" AND composedMessage CONTAINS[c] "WindowServer"' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-260 | /usr/bin/tail -10 | /usr/bin/sed 's/^/KX| /'
/usr/bin/log show --last 15m --info --style compact --predicate 'process == "WindowServer" AND messageType >= 16' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -v -E "bluetooth|RemoteHID|offline display|Display id 0x0|Triage|sysctlbyname|GetThermal|CARenderServer|WSGVA|SMC|HIDSession|IOHIDSession|pboard|defaults" | /usr/bin/cut -c25-300 | /usr/bin/awk '!seen[substr($0,30)]++' | /usr/bin/tail -40 | /usr/bin/sed 's/^/FLT| /'
/usr/bin/log show --last 15m --info --style compact --predicate 'process == "WindowServer" AND (composedMessage CONTAINS " / " OR composedMessage CONTAINS[c] "assert" OR composedMessage CONTAINS[c] "abort")' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-300 | /usr/bin/tail -15 | /usr/bin/sed 's/^/AST| /'
/bin/sleep 20
/bin/kill -9 $R 2>/dev/null
st end
