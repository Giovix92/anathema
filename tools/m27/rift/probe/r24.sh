/bin/sleep 300
cat > /tmp/s.js <<'J'
ObjC.import('AppKit'); ObjC.import('CoreGraphics');
var out = [];
try { var sc = $.NSScreen.screens; out.push('screens ' + sc.count); for (var i = 0; i < sc.count; i++) { var f = sc.objectAtIndex(i).frame; out.push(' screen ' + i + ' ' + f.size.width + 'x' + f.size.height + ' at ' + f.origin.x + ',' + f.origin.y); } } catch (e) { out.push('screens err ' + e); }
try { out.push('main display ' + $.CGMainDisplayID()); } catch (e) { out.push('cgmain err ' + e); }
try { var l = ObjC.deepUnwrap($.CGWindowListCopyWindowInfo(0, 0)); out.push('windows ' + (l ? l.length : 'null')); if (l) l.slice(0, 25).forEach(function (w) { out.push(' win ' + w.kCGWindowOwnerName + ' layer ' + w.kCGWindowLayer + ' ' + JSON.stringify(w.kCGWindowBounds) + ' onscreen ' + w.kCGWindowIsOnscreen + ' name ' + w.kCGWindowName); }); } catch (e) { out.push('winlist err ' + e); }
out.join('\n');
J
/usr/bin/osascript -l JavaScript /tmp/s.js 2>&1 | /usr/bin/head -40
echo ==== lw tail
/usr/bin/log show --last 4m --style compact --predicate 'process == "loginwindow"' 2>&1 | /usr/bin/grep -i -E "deserializ|No windows|display" ; echo; /usr/bin/true | /usr/bin/grep -v -i -E "xpc|spotlight|Biome|CoreAnalytics|launchservices" | /usr/bin/cut -c25-200 | /usr/bin/awk '!seen[$0]++' | /usr/bin/tail -15
