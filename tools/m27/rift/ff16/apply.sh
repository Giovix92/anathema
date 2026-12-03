#!/bin/sh
MP=$1; W=$(dirname $0)
B="$MP/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer"
echo "ws: $(/bin/ls -la "$B")"
echo "ents before: $(/usr/bin/codesign -d --entitlements :- "$B" 2>/dev/null | /usr/bin/grep -c '<key>')"
[ -e "$B.noent-orig" ] || /bin/cp -p "$B" "$B.noent-orig"
/usr/bin/codesign -f -s - -i com.apple.WindowServer --entitlements $W/ws.ent "$B" 2>&1
echo "ents after: $(/usr/bin/codesign -d --entitlements :- "$B" 2>/dev/null | /usr/bin/grep -c '<key>')"
/usr/bin/codesign -d -v "$B" 2>&1 | /usr/bin/grep -E "Identifier|Signature" 
/bin/sync; echo "SYNC DONE"
