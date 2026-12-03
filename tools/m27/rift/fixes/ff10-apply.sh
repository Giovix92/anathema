#!/bin/sh
MP=$1; W=$(dirname $0)
F="$MP/System/Library/dyld/dyld_shared_cache_x86_64"
u=$(/bin/dd if="$F" bs=1 skip=126525280 count=3 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n')
m=$(/bin/dd if="$F" bs=1 skip=126752343 count=2 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n')
echo "UseIOPresentment bytes $u, metal assert bytes $m"
if [ "$u" = "803d16" ] && [ "$m" = "740a" ]; then
  [ -f "$MP/private/var/anx-cache-sig.orig" ] || /bin/dd if="$F" of="$MP/private/var/anx-cache-sig.orig" bs=16384 skip=55800 count=436 2>/dev/null
  /usr/bin/printf '\061\300\303' | /bin/dd of="$F" bs=1 seek=126525280 conv=notrunc 2>/dev/null
  /usr/bin/printf '\220\220' | /bin/dd of="$F" bs=1 seek=126752343 conv=notrunc 2>/dev/null
  /bin/dd if=$W/main.sig of="$F" bs=16384 seek=55800 conv=notrunc 2>/dev/null
  echo "patched: $(/bin/dd if="$F" bs=1 skip=126525280 count=3 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n') $(/bin/dd if="$F" bs=1 skip=126752343 count=2 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n')"
else echo "UNEXPECTED bytes, cache not patched"; fi
N="$MP/private/var/db/dslocal/nodes/Default"
P="$N/users/anathema.plist"; G="$N/groups/admin.plist"
/bin/ls -la "$P" 2>&1
if [ -f "$P" ]; then
[ -f "$P.orig" ] || /bin/cp -p "$P" "$P.orig"
/usr/bin/plutil -replace ShadowHashData -array "$P"
/usr/bin/plutil -insert ShadowHashData.0 -data "$(/bin/cat $W/shd.b64)" "$P"
/usr/bin/plutil -replace authentication_authority -array "$P"
/usr/bin/plutil -insert authentication_authority.0 -string ";ShadowHash;HASHLIST:<SALTED-SHA512-PBKDF2>" "$P"
/usr/bin/plutil -replace passwd -array "$P"
/usr/bin/plutil -insert passwd.0 -string "********" "$P"
UUID=$(/usr/bin/plutil -extract generateduid.0 raw "$P" 2>/dev/null); echo "uuid $UUID"
if ! /usr/bin/plutil -p "$G" | /usr/bin/grep -q '"anathema"'; then
  /usr/bin/plutil -insert users.0 -string anathema "$G" 2>&1 || { /usr/bin/plutil -replace users -array "$G"; /usr/bin/plutil -insert users.0 -string anathema "$G"; }
  [ -n "$UUID" ] && /usr/bin/plutil -insert groupmembers.0 -string "$UUID" "$G" 2>&1
fi
/usr/sbin/chown root:wheel "$P" "$G"; /bin/chmod 600 "$P"
/usr/bin/plutil -p "$P" 2>&1 | /usr/bin/grep -E "authentication|name|uid" | /usr/bin/head -6
fi
/usr/bin/defaults read "$MP/Library/Preferences/com.apple.loginwindow" 2>&1 | /usr/bin/head -5
/bin/ls -la "$MP/private/etc/kcpassword" 2>&1
/bin/sync; echo "SYNC DONE"
