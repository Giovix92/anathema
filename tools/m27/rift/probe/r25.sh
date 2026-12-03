/bin/sleep 300
cat > /tmp/s.js <<'J'
ObjC.import('AppKit'); ObjC.import('CoreGraphics');
var out = [];
var ref = $.CGWindowListCopyWindowInfo(0, 0);
var a = ObjC.castRefToObject(ref);
out.push('windows ' + a.count);
for (var i = 0; i < a.count && i < 30; i++) { var w = a.objectAtIndex(i); out.push(' win ' + ObjC.unwrap(w.objectForKey('kCGWindowOwnerName')) + ' layer ' + ObjC.unwrap(w.objectForKey('kCGWindowLayer')) + ' onscreen ' + ObjC.unwrap(w.objectForKey('kCGWindowIsOnscreen')) + ' alpha ' + ObjC.unwrap(w.objectForKey('kCGWindowAlpha')) + ' ' + JSON.stringify(ObjC.deepUnwrap(w.objectForKey('kCGWindowBounds')))); }
out.join('\n');
J
/usr/bin/osascript -l JavaScript /tmp/s.js 2>&1 | /usr/bin/head -34
echo ==== kern
/usr/bin/log show --last 8m --style compact --predicate 'process == "kernel"' 2>&1 | /usr/bin/grep -i -E "anathema|IOPresent|AGDC|transaction" | /usr/bin/cut -c25-200 | /usr/bin/awk '!seen[$0]++' | /usr/bin/tail -20
echo ==== ws
/usr/bin/log show --last 8m --style compact --predicate 'process == "WindowServer"' 2>&1 | /usr/bin/grep -i -E "present|swap|compositor|unblank|blank|WSGVA|surface|frame|IOMFB|transaction|flip" | /usr/bin/grep -v -i "cursor" | /usr/bin/cut -c25-220 | /usr/bin/awk '!seen[$0]++' | /usr/bin/tail -25
echo ==== lw
/usr/bin/log show --last 8m --style compact --predicate 'process == "loginwindow"' 2>&1 | /usr/bin/grep -i -E "window|display|screen|LUI|shield|login ui" | /usr/bin/grep -v -i "xpc" | /usr/bin/cut -c25-200 | /usr/bin/awk '!seen[$0]++' | /usr/bin/tail -20
