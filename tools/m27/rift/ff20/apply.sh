#!/bin/sh
MP=$1; W=$(dirname $0)
/bin/mkdir -p $MP/usr/local/bin
/bin/cp $MP/usr/bin/osascript $MP/usr/local/bin/osadbg && /usr/bin/codesign -f -s - --entitlements $W/ent.plist $MP/usr/local/bin/osadbg 2>&1
/usr/bin/codesign -d --entitlements :- $MP/usr/local/bin/osadbg 2>&1 | /usr/bin/grep -c debugging
/bin/sync; echo "SYNC DONE"
