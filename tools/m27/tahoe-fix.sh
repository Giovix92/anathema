#!/bin/sh
# One-time fixes for a Tahoe volume that tahoe-install.sh already installed, run from the stick's Recovery.
# tuf-esp.ps1 -Fix puts this in \anathema on the stick's EFI partition, saves the installed system's boot args
# as xargs-tahoe.txt and points the stick at Recovery. In the Recovery Terminal, with N the stick's disk number
# from "diskutil list" (the disk with EFI ANATHEMA):
#     mkdir /tmp/e
#     mount_msdos /dev/diskNs1 /tmp/e
#     sh /tmp/e/anathema/tahoe-fix.sh
# It changes only the installed volume named in xargs-tahoe.txt, then points the stick back at it.

A=$(cd "$(dirname "$0")" && pwd)
die() { echo "STOP: $1"; exit 1; }

[ -f "$A/xkernel" ] && [ -f "$A/xargs-tahoe.txt" ] || die "$A is not the stick's \\anathema folder with xargs-tahoe.txt"
UUID=$(/usr/bin/sed -nE 's/.*boot-uuid=([0-9A-Fa-f-]+).*/\1/p' "$A/xargs-tahoe.txt")
[ -n "$UUID" ] || die "no boot-uuid in xargs-tahoe.txt"

V=$(/usr/sbin/diskutil info "$UUID" 2>/dev/null | /usr/bin/sed -n 's/^ *Mount Point: *//p')
if [ -z "$V" ]; then
	/usr/sbin/diskutil mount "$UUID" > /dev/null 2>&1
	V=$(/usr/sbin/diskutil info "$UUID" 2>/dev/null | /usr/bin/sed -n 's/^ *Mount Point: *//p')
fi
[ -n "$V" ] && [ -d "$V/System/Library/LaunchDaemons" ] || die "cannot mount the installed volume $UUID"
build=$(/usr/libexec/PlistBuddy -c "Print :ProductBuildVersion" "$V/System/Library/CoreServices/SystemVersion.plist" 2>/dev/null)
[ "$build" = 25G342 ] || die "$V holds build '$build', not 25G342"
echo "installed Tahoe: $V ($UUID)"

# watchdogd: see tahoe-install.sh step 8
D="$V/System/Library/LaunchDaemons/com.apple.watchdogd.plist"
if [ -f "$D" ]; then
	/bin/mv "$D" "$D.off" || die "could not move $D"
	echo "watchdogd off"
else
	echo "watchdogd was already off"
fi

/bin/cp "$A/xargs-tahoe.txt" "$A/xargs.txt" || die "could not restore the stick's boot args"
/bin/sync
echo "stick boot args: $(/bin/cat "$A/xargs.txt")"
echo "DONE. Restart (reboot) and the stick boots the installed Tahoe."
