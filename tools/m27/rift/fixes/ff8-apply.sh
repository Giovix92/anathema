#!/bin/sh
MP=$1; W=$(dirname $0)
for e in "loginwindow System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow" "SystemUIServer System/Library/CoreServices/SystemUIServer.app/Contents/MacOS/SystemUIServer" "mds System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/Metadata.framework/Versions/A/Support/mds"; do
  set -- $e; n=$1; f="$MP/$2"
  [ -f "$f" ] || { echo "MISSING $2"; continue; }
  [ -f "$f.dsmos-orig" ] || /bin/cp -p "$f" "$f.dsmos-orig"
  /usr/bin/codesign -d --entitlements :- "$f.dsmos-orig" > /tmp/ent.plist 2>/dev/null
  /bin/cp "$W/$n" "$f" && /bin/chmod 755 "$f" && /usr/sbin/chown root:wheel "$f"
  if [ -s /tmp/ent.plist ]; then /usr/bin/codesign -f -s - --entitlements /tmp/ent.plist "$f" 2>&1; else /usr/bin/codesign -f -s - "$f" 2>&1; fi
  /usr/bin/codesign -dv "$f" 2>&1 | /usr/bin/grep -E "Identifier|Signature|flags" | /usr/bin/head -3
  echo "decrypted $2 $(/usr/bin/stat -f %z "$f")"
done
/bin/sync; echo "SYNC DONE"
