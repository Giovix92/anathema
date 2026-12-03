#!/bin/sh
MP=$1; W=$(dirname $0)
/bin/cp $MP/usr/bin/osascript $MP/usr/local/bin/osax && /usr/bin/codesign -f -s - --entitlements $W/ent.plist $MP/usr/local/bin/osax 2>&1
/bin/cp $MP/usr/bin/pmset $MP/usr/local/bin/pmsetx && /usr/bin/codesign -d --entitlements :- $MP/usr/bin/pmset > /tmp/pe.plist 2>/dev/null; /usr/bin/plutil -p /tmp/pe.plist 2>&1 | /usr/bin/head -20
/usr/bin/codesign -d --entitlements :- $MP/usr/local/bin/osax 2>&1 | /usr/bin/head -8
/bin/sync; echo "SYNC DONE"
