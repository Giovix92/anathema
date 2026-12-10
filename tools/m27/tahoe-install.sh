#!/bin/sh
# Installs macOS Tahoe 26.7.3 (25G342) without Apple's installer app.
#
# Run it from the Recovery Terminal:
#     sh /Volumes/TAHOESTG/tahoe-install.sh
# If /Volumes/TAHOESTG is not there, find TAHOESTG (FAT32) in "diskutil list" and mount it by hand, e.g. for disk2s4:
#     mkdir /Volumes/TAHOESTG
#     mount_msdos /dev/disk2s4 /Volumes/TAHOESTG
# Do not use "diskutil mount" for it: in QEMU that made opendirectoryd fail and Recovery panic.
#
# It erases the partition just before TAHOESTG on the same disk (the placeholder tahoe-stage.ps1 made) as the
# APFS volume "Tahoe" and lays down:
#   payload.aa.*   the system payload of the update zip (anathema-media payload-stage)
#   links.txt      its hard links ("=path" then "+path" lines that link to it)
#   os.aa.*        the x86_64 OS cryptex (dyld shared caches, some frameworks), moved to System/Cryptexes/OS,
#   app.aa.*       the Safari cryptex, moved to System/Cryptexes/App (no Preboot volume on this install)
#                  (anathema-media ridiff-decode + fs-aa)
# then the Data template on the same volume, one admin user, and the stick's boot-uuid.
#
# What this install weakens, on purpose, so testers know:
#   - one volume, not sealed, no System/Data split, no signed system volume
#   - Setup Assistant is skipped; user "anathema" with password "anathema" logs in automatically, so anyone at
#     the keyboard is an admin. Change the password after the first login.
# The loader's AMFI/sandbox stand-ins apply as for Recovery (see TODO.md).
#
# Everything is also written to install.log next to this script (readable from Windows).
set -u
S=$(cd "$(dirname "$0")" && pwd)
LOG="$S/install.log"
: > "$LOG"
say() { echo "$*"; echo "$*" >> "$LOG"; }
die() { say "STOP: $*"; say "nothing after this point was done; install.log has the details"; exit 1; }
used() { /bin/df -m "$V" | /usr/bin/tail -1 | /usr/bin/awk '{print $3}'; }

# Raw mode (tahoe-raw.sh sets RAW and MAP). On the TUF, Recovery's FSKit msdos service held TAHOESTG open and
# mount_msdos said "Resource busy", while raw reads still worked. So each staged piece is read straight from the raw
# partition, at the offsets tahoe-raw.py found from Windows; the small files are already copied next to this script.
RAW=${RAW:-}
names() {
	if [ -z "$RAW" ]; then /bin/ls -1 $1; return; fi
	/usr/bin/awk '{print $1}' "$MAP" | /usr/bin/sort | while read -r n; do case "$n" in $1) echo "$n" ;; esac; done
}
piece() {
	set -- $(/usr/bin/grep "^$1 " "$MAP")
	size=$2
	shift 2
	for r in "$@"; do
		t=${r#*:}
		/bin/dd if="$RAW" bs=${r%%:*} skip=${t%:*} count=${t#*:} 2>/dev/null
	done | /usr/bin/head -c $size
}
pieces() {
	if [ -z "$RAW" ]; then /bin/cat $1; return; fi
	for f in $(names "$1"); do piece $f; done
}

say "tahoe-install $(date)"

# --- 1. the staging partition, and the placeholder just before it on the same disk
if [ -n "$RAW" ]; then
	DEV=/dev/${RAW#/dev/r}
	say "raw mode: reading the staged pieces from $RAW"
else
	DEV=$(/bin/df "$S" | /usr/bin/tail -1 | /usr/bin/awk '{print $1}')
fi
case "$DEV" in /dev/disk*s*) ;; *) die "cannot tell which partition $S is on (df says $DEV)" ;; esac
B=${DEV#/dev/}
DISK=${B%s*}
N=${B##*s}
[ "$N" -gt 1 ] 2>/dev/null || die "staging partition $B has no partition before it"
T="${DISK}s$((N - 1))"
info=$(/usr/sbin/diskutil info "$T" 2>&1) || die "diskutil info $T failed: $info"
echo "$info" >> "$LOG"
ptype=$(echo "$info" | /usr/bin/sed -n 's/^ *Partition Type: *//p')
fs=$(echo "$info" | /usr/bin/sed -n 's/^ *File System Personality: *//p')
bytes=$(echo "$info" | /usr/bin/sed -n 's/^ *Disk Size:.*(\([0-9]*\) Bytes).*/\1/p')
mnt=$(echo "$info" | /usr/bin/sed -n 's/^ *Mount Point: *//p')
say "staging: $B   target: $T  type '$ptype'  fs '$fs'  size $((${bytes:-0} / 1000000000)) GB"
[ "${bytes:-0}" -gt 100000000000 ] || die "$T is smaller than 100 GB, not the placeholder"
case "$ptype" in
	*Microsoft*Basic*|*Apple_APFS*) ;;
	*) die "$T has partition type '$ptype', expected the Microsoft Basic Data placeholder" ;;
esac
case "$fs" in
	*NTFS*|*FAT*|*HFS*) die "$T holds a $fs file system, refusing to erase it" ;;
esac
[ -z "$mnt" ] || [ "$ptype" != "${ptype#*APFS}" ] || die "$T is mounted at $mnt, refusing to erase it"

# --- 2. the staged files are complete
cd "$S" || die "cannot cd to $S"
for f in md5.txt os.md5 app.md5 links.txt; do
	[ -f "$f" ] || die "$f is missing from $S"
done
for f in payload.aa.000 os.aa.000 app.aa.000; do
	[ -n "$(names $f)" ] || die "$f is missing from $S"
done
say "checking md5 of the staged pieces (about 25 GB, a few minutes)"
/bin/cat md5.txt os.md5 app.md5 | /usr/bin/sort > /tmp/want.md5
if [ -z "$RAW" ]; then
	/sbin/md5 -r payload.aa.* os.aa.* app.aa.* | /usr/bin/sort > /tmp/have.md5
else
	: > /tmp/have.raw
	for f in $(names 'payload.aa.*') $(names 'os.aa.*') $(names 'app.aa.*'); do
		echo "  $f"
		echo "$(piece $f | /sbin/md5 -q) $f" >> /tmp/have.raw
	done
	/usr/bin/sort /tmp/have.raw > /tmp/have.md5
fi
# Recovery has no cmp or diff
if [ "$(/bin/cat /tmp/want.md5)" != "$(/bin/cat /tmp/have.md5)" ]; then
	{ echo "expected:"; /bin/cat /tmp/want.md5; echo "found:"; /bin/cat /tmp/have.md5; } >> "$LOG"
	die "the staged pieces do not match their md5 lists (copy them again from Windows)"
fi
say "md5 ok"

# --- 3. erase the placeholder as APFS "Tahoe"
echo
echo "This ERASES $T ($((bytes / 1000000000)) GB, type '$ptype') and installs macOS Tahoe there."
printf "Type ERASE to go on: "
read answer
[ "$answer" = "ERASE" ] || die "not confirmed"
V=/Volumes/Tahoe
[ -e "$V" ] && die "$V already exists; eject it (diskutil unmount Tahoe) and run this again"
if [ "$ptype" != "${ptype#*APFS}" ]; then
	say "$T is already an APFS container: deleting it first"
	/usr/sbin/diskutil apfs deleteContainer "$T" Tahoe >> "$LOG" 2>&1 || die "diskutil apfs deleteContainer $T failed"
fi
if ! /usr/sbin/diskutil eraseVolume APFS Tahoe "$T" >> "$LOG" 2>&1; then
	say "diskutil eraseVolume failed, trying newfs_apfs"
	/sbin/newfs_apfs -v Tahoe "/dev/$T" >> "$LOG" 2>&1 || die "newfs_apfs on $T failed"
	i=0
	while [ ! -d "$V" ] && [ $i -lt 10 ]; do
		/usr/sbin/diskutil mount Tahoe >> "$LOG" 2>&1
		/bin/sleep 3
		i=$((i + 1))
	done
fi
[ -d "$V" ] || die "the new volume is not mounted at $V"
vinfo=$(/usr/sbin/diskutil info "$V")
echo "$vinfo" >> "$LOG"
echo "$vinfo" | /usr/bin/grep -q "$T" || die "$V is not on $T"
/usr/sbin/diskutil enableOwnership "$V" >> "$LOG" 2>&1 || die "cannot enable ownership on $V"
UUID=$(echo "$vinfo" | /usr/bin/sed -n 's/^ *Volume UUID: *//p')
say "new volume $V, UUID $UUID"

# --- 4. the system payload (aa runs in the background, the loop prints how far it got)
extract() {
	say "extracting $1 ($2)"
	( pieces "$1" | /usr/bin/aa extract -d "$V" 2>> "$LOG"; echo $? > /tmp/aa.rc ) &
	p=$!
	while kill -0 $p 2>/dev/null; do
		/bin/sleep 20
		echo "  $(used) MB on the volume"
	done
	rc=$(/bin/cat /tmp/aa.rc)
	[ "$rc" = 0 ] || say "WARNING: aa extract of $1 exited with $rc (errors are in install.log); going on, the checks below decide"
	say "done, $(used) MB on the volume $(date +%H:%M:%S)"
}
extract "payload.aa.*" "19 GB, 10 to 20 minutes"

# --- 5. hard links
say "adding hard links from links.txt"
n=0
bad=0
src=
while IFS= read -r l; do
	case "$l" in
		=*) src="$V/${l#=}" ;;
		+*)
			dst="$V/${l#+}"
			if ! /bin/ln "$src" "$dst" 2>/dev/null; then
				/bin/mkdir -p "$(/usr/bin/dirname "$dst")"
				/bin/ln "$src" "$dst" 2>/dev/null || /bin/cp -p "$src" "$dst" 2>> "$LOG" || { bad=$((bad + 1)); echo "link failed: $l" >> "$LOG"; }
			fi
			n=$((n + 1))
			[ $((n % 5000)) = 0 ] && echo "  $n"
			;;
	esac
done < "$S/links.txt"
say "$n hard links, $bad failed"

# --- 6. cryptexes, and the dyld caches where dyld also looks for them
extract "os.aa.*" "6 GB"
extract "app.aa.*" "44 MB"
# /System/Cryptexes/{OS,App} become real directories. /System/Volumes/Preboot must not exist on this single volume:
# CarbonCore registers it as a second volume, sees the root's device id again and aborts (init_featureflags panics boot)
for x in OS App; do
	/bin/rm -f "$V/System/Cryptexes/$x"
	/bin/mv "$V/System/Volumes/Preboot/Cryptexes/$x" "$V/System/Cryptexes/$x" || die "could not move the $x cryptex"
done
/bin/rmdir "$V/System/Volumes/Preboot/Cryptexes" "$V/System/Volumes/Preboot" || die "System/Volumes/Preboot is not empty"
C="$V/System/Cryptexes/OS"
for d in System/Library/dyld System/DriverKit/System/Library/dyld; do
	/bin/mkdir -p "$V/$d"
	for f in "$C/$d"/*; do
		[ -f "$f" ] && /bin/ln -f "$f" "$V/$d/" 2>> "$LOG"
	done
done

# --- 7. the Data template on the same volume (no Data volume, no firmlinks)
say "copying the Data template"
/usr/bin/ditto "$V/System/Library/Templates/Data" "$V" 2>> "$LOG" || say "WARNING: ditto of the Data template reported errors"

# --- 8. first boot: skip Setup Assistant, one admin user with autologin (as upstream tools/m27/inst.sh)
/usr/bin/touch "$V/private/var/db/.AppleSetupDone"
NODE="$V/private/var/db/dslocal/nodes/Default"
U=/Local/Target/Users/anathema
ds() { /usr/bin/dscl -f "$NODE" localonly "$@" >> "$LOG" 2>&1; }
ds -create $U
ds -create $U UniqueID 501
ds -create $U PrimaryGroupID 20
ds -create $U UserShell /bin/zsh
ds -create $U RealName anathema
ds -create $U NFSHomeDirectory /Users/anathema
ds -append /Local/Target/Groups/admin GroupMembership anathema
# dscl cannot hash a password on an offline node (-passwd fails with eDSOperationFailed and leaves no hash,
# so every login fails with ODErrorCredentialsMethodNotSupported). The record gets a precomputed
# SALTED-SHA512-PBKDF2 hash of "anathema" instead.
SH=/tmp/anathema-shadowhash.plist
/bin/cat > "$SH" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>SALTED-SHA512-PBKDF2</key>
	<dict>
		<key>entropy</key>
		<data>
		LERcoJi1CPJQDaNh7/K3oI7dVqbX5c4UZo4u3f0C3RTBQ9wt1Ddh3wTwN3y4
		2FSH5uE0quS5BYo/ILtA9FeF4r7uVvUpkWuhJgCVKiEHI61PPhzj6J39T6BN
		aDIS5vYw5dQlIIhLkNYrHilN041gBIB3Or8Doe43SmJ1cmec0vw=
		</data>
		<key>iterations</key>
		<integer>40000</integer>
		<key>salt</key>
		<data>
		eDCK1rhD8F8C9+qJPSL5cLZpXV7WfN1NzOALCtIQWJA=
		</data>
	</dict>
</dict>
</plist>
PLIST
P="$NODE/users/anathema.plist"
/usr/bin/plutil -convert binary1 "$SH" >> "$LOG" 2>&1 &&
	/usr/libexec/PlistBuddy -c 'Add :ShadowHashData array' -c "Import :ShadowHashData:0 $SH" "$P" >> "$LOG" 2>&1 &&
	/usr/libexec/PlistBuddy -c 'Add :authentication_authority array' -c 'Add :authentication_authority:0 string ;ShadowHash;HASHLIST:<SALTED-SHA512-PBKDF2>' "$P" >> "$LOG" 2>&1 ||
	say "WARNING: could not set the password; the login window will refuse it"
/bin/mkdir -p "$V/Users/anathema/Library/Preferences"
# loginwindow runs UserAccountUpdater (account migration after an OS update) when these stamps in the user's
# "loginwindow" preferences are older than the system. With none it waits on the updater forever and Dock and
# Finder never start. 26.7.3 is (26<<24)|(7<<16)|(3<<8); 25G342 is (25<<21)|(6<<16)|(342<<5).
/usr/libexec/PlistBuddy -c 'Add :SystemVersionStampAsNumber integer 436667136' -c 'Add :SystemVersionStampAsString string 26.7.3' \
	-c 'Add :BuildVersionStampAsNumber integer 52832960' -c 'Add :BuildVersionStampAsString string 25G342' \
	"$V/Users/anathema/Library/Preferences/loginwindow.plist" >> "$LOG" 2>&1
# The default wallpaper is an aerial video, which needs a GPU (and a download for most aerials), so without
# graphics acceleration the desktop stays white. A static picture drawn by the image extension works without a GPU
# (found by upstream on 27.3). Its Configuration is WallpaperImageExtension's ImageWallpaperConfiguration
# (placement 4 = fill screen, background colour), as a binary plist inside this one.
WP="$V/Users/anathema/Library/Application Support/com.apple.wallpaper/Store"
/bin/mkdir -p "$WP"
/bin/cat > "$WP/Index.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AllSpacesAndDisplays</key>
	<dict>
		<key>Linked</key>
		<dict>
			<key>Content</key>
			<dict>
				<key>Choices</key>
				<array>
					<dict>
						<key>Configuration</key>
						<data>
						YnBsaXN0MDDSAQIDDF8QD2JhY2tn
						cm91bmRDb2xvcllwbGFjZW1lbnTS
						BAUGB1pjb2xvclNwYWNlWmNvbXBv
						bmVudHNPEENicGxpc3QwMF8QF2tD
						R0NvbG9yU3BhY2VHZW5lcmljUkdC
						CAAAAAAAAAEBAAAAAAAAAAEAAAAA
						AAAAAAAAAAAAAAAipAgJCgsjP9BQ
						UFBQUFAjP9paWlpaWlojP+VVVVVV
						VVUjP/AAAAAAAAAQBAgNHykuOUSK
						j5ihqrMAAAAAAAABAQAAAAAAAAAN
						AAAAAAAAAAAAAAAAAAAAtQ==
						</data>
						<key>Files</key>
						<array>
							<dict>
								<key>relative</key>
								<string>file:///System/Library/Desktop%20Pictures/Solid%20Colors/Electric%20Blue.png</string>
							</dict>
						</array>
						<key>Provider</key>
						<string>com.apple.wallpaper.extension.image</string>
					</dict>
				</array>
				<key>EncodedOptionValues</key>
				<data>
				YnBsaXN0MDDRAQJWdmFsdWVz0QMEWXBsYWNlbWVudNEF
				BlZwaWNrZXLRBwhSXzDRCQpSaWRaRmlsbFNjcmVlbggL
				EhUfIiksLzI1AAAAAAAAAQEAAAAAAAAACwAAAAAAAAAA
				AAAAAAAAAEA=
				</data>
				<key>Shuffle</key>
				<string>$null</string>
			</dict>
			<key>LastSet</key>
			<date>2026-12-09T12:00:00Z</date>
			<key>LastUse</key>
			<date>2026-12-09T12:00:00Z</date>
		</dict>
		<key>Type</key>
		<string>linked</string>
	</dict>
	<key>Displays</key>
	<dict/>
	<key>Spaces</key>
	<dict/>
	<key>SystemDefault</key>
	<dict>
		<key>Linked</key>
		<dict>
			<key>Content</key>
			<dict>
				<key>Choices</key>
				<array>
					<dict>
						<key>Configuration</key>
						<data>
						YnBsaXN0MDDSAQIDDF8QD2JhY2tn
						cm91bmRDb2xvcllwbGFjZW1lbnTS
						BAUGB1pjb2xvclNwYWNlWmNvbXBv
						bmVudHNPEENicGxpc3QwMF8QF2tD
						R0NvbG9yU3BhY2VHZW5lcmljUkdC
						CAAAAAAAAAEBAAAAAAAAAAEAAAAA
						AAAAAAAAAAAAAAAipAgJCgsjP9BQ
						UFBQUFAjP9paWlpaWlojP+VVVVVV
						VVUjP/AAAAAAAAAQBAgNHykuOUSK
						j5ihqrMAAAAAAAABAQAAAAAAAAAN
						AAAAAAAAAAAAAAAAAAAAtQ==
						</data>
						<key>Files</key>
						<array>
							<dict>
								<key>relative</key>
								<string>file:///System/Library/Desktop%20Pictures/Solid%20Colors/Electric%20Blue.png</string>
							</dict>
						</array>
						<key>Provider</key>
						<string>com.apple.wallpaper.extension.image</string>
					</dict>
				</array>
				<key>EncodedOptionValues</key>
				<data>
				YnBsaXN0MDDRAQJWdmFsdWVz0QMEWXBsYWNlbWVudNEF
				BlZwaWNrZXLRBwhSXzDRCQpSaWRaRmlsbFNjcmVlbggL
				EhUfIiksLzI1AAAAAAAAAQEAAAAAAAAACwAAAAAAAAAA
				AAAAAAAAAEA=
				</data>
				<key>Shuffle</key>
				<string>$null</string>
			</dict>
			<key>LastSet</key>
			<date>2026-12-09T12:00:00Z</date>
			<key>LastUse</key>
			<date>2026-12-09T12:00:00Z</date>
		</dict>
		<key>Type</key>
		<string>linked</string>
	</dict>
</dict>
</plist>
PLIST
/usr/sbin/chown -R 501:20 "$V/Users/anathema"
/usr/bin/defaults write "$V/Library/Preferences/com.apple.loginwindow" autoLoginUser anathema >> "$LOG" 2>&1
/usr/bin/printf '\034\347\063\127\272\331\260\213\243\271\037\175' > "$V/private/etc/kcpassword"
/bin/chmod 600 "$V/private/etc/kcpassword"

# watchdogd needs an IOWatchdog service, which only a Mac's platform driver publishes. Without one it exits
# cleanly in a VM (kern.hv_vmm_present) but traps on bare metal, and its job has PanicOnConsecutiveCrash, so
# on the TUF the second crash panicked the kernel a few seconds after the desktop came up. Upstream's 27 root
# keeps it off too. This also turns off Apple's userspace hang watchdog.
D="$V/System/Library/LaunchDaemons/com.apple.watchdogd.plist"
[ -f "$D" ] && /bin/mv "$D" "$D.off" && say "watchdogd off (no IOWatchdog on a PC)"

# --- 9. checks
say "checks:"
miss=0
for f in sbin/launchd usr/lib/dyld usr/libexec/xpcproxy System/Library/dyld/dyld_shared_cache_x86_64h \
	System/Library/CoreServices/SystemVersion.plist \
	System/Library/PrivateFrameworks/SkyLight.framework/Versions/A/Resources/WindowServer \
	System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow \
	System/Cryptexes/App/System/Applications/Safari.app/Contents/MacOS/Safari \
	Applications/Safari.app/Contents/MacOS/Safari private/etc/passwd \
	private/var/db/dslocal/nodes/Default/users/anathema.plist; do
	if [ -e "$V/$f" ]; then say "  ok      $f"; else say "  MISSING $f"; miss=$((miss + 1)); fi
done
build=$(/usr/libexec/PlistBuddy -c "Print :ProductBuildVersion" "$V/System/Library/CoreServices/SystemVersion.plist" 2>/dev/null)
say "installed build: $build (expected 25G342)"
/bin/sync
[ $miss = 0 ] || die "$miss files are missing; the stick's boot args were left alone"

# --- 10. point the stick's loader at the new volume (the stick is the disk Recovery runs from)
R=$(/bin/df / | /usr/bin/tail -1 | /usr/bin/awk '{print $1}')
E="${R%s*}s1"
/bin/mkdir -p /tmp/esp
if /sbin/mount_msdos "$E" /tmp/esp 2>> "$LOG" || /sbin/mount | /usr/bin/grep -q "^$E "; then
	M=$(/sbin/mount | /usr/bin/sed -n "s#^$E on \(.*\) (msdos.*#\1#p" | /usr/bin/head -1)
	if [ -n "$M" ] && [ -f "$M/anathema/xkernel" ] && [ -f "$M/anathema/xargs.txt" ]; then
		[ -f "$M/anathema/xargs-recovery.txt" ] || /bin/cp "$M/anathema/xargs.txt" "$M/anathema/xargs-recovery.txt"
		/usr/bin/sed -E "s/boot-uuid=[0-9A-Fa-f-]+/boot-uuid=$UUID/" "$M/anathema/xargs-recovery.txt" | /usr/bin/tr -d '\n' > "$M/anathema/xargs.txt"
		say "stick boot args: $(/bin/cat "$M/anathema/xargs.txt")"
		say "(Recovery's are kept in \\anathema\\xargs-recovery.txt; from Windows, tuf-esp.ps1 -ArgsFile xa-tuf.txt goes back)"
		/bin/sync
		/sbin/umount "$M" 2>/dev/null
	else
		say "the stick's EFI partition ($E) has no \\anathema\\xkernel; set boot-uuid=$UUID by hand"
	fi
else
	say "could not mount the stick's EFI partition $E; set boot-uuid=$UUID by hand"
fi

say "DONE $(date). Restart (reboot) and the stick boots the installed Tahoe."
