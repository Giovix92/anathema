#!/bin/sh
# One-time fixes for a Tahoe volume that tahoe-install.sh already installed, run from the stick's Recovery.
# tuf-esp.ps1 -Fix puts this in \anathema on the stick's EFI partition, saves the installed system's boot args
# as xargs-tahoe.txt and points the stick at Recovery. In the Recovery Terminal, with N the stick's disk number
# from "diskutil list" (the disk with EFI ANATHEMA):
#     mkdir /tmp/e
#     mount_msdos /dev/diskNs1 /tmp/e
#     sh /tmp/e/anathema/tahoe-fix.sh
# It changes only the installed volume named in xargs-tahoe.txt and the stick's \anathema folder.
#
# NVIDIA (NullMoth's driver), when \anathema holds nv.map, xkc-nv.bin and xargs-tahoe-nv.txt: nv.map names a tar on
# TAHOESTG (the GPU firmware and the Metal plugin, which belong on the system volume) by its raw extents, since
# Recovery cannot mount TAHOESTG. The tar is checked against the MD5 in nv.map, unpacked onto the installed volume,
# then xkc-nv.bin (the collection with NullMoth's kexts, without IONDRVSupport) becomes xkc.bin and the boot args
# get NullMoth's. The previous collection is kept as xkc-prev.bin.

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

ARGS=xargs-tahoe.txt
if [ -f "$A/nv.map" ]; then
	[ -f "$A/xkc-nv.bin" ] || [ -f "$A/xkc-prev.bin" ] || die "nv.map without xkc-nv.bin"
	[ -f "$A/xargs-tahoe-nv.txt" ] || die "nv.map without xargs-tahoe-nv.txt"
	serial=$(/usr/bin/sed -n 's/^serial //p' "$A/nv.map")
	want=$(/usr/bin/sed -n 's/^md5 //p' "$A/nv.map")
	set -- $(/usr/bin/grep '\.tar ' "$A/nv.map")
	name=$1
	size=$2
	shift 2
	EXT="$*"
	[ -n "$serial" ] && [ -n "$want" ] && [ -n "$EXT" ] || die "nv.map is incomplete"
	RAW=""
	for d in /dev/rdisk*s*; do
		[ -c "$d" ] || continue
		s=$(/bin/dd if="$d" bs=512 count=1 2>/dev/null | /usr/bin/od -An -tx1 -j67 -N4 | /usr/bin/tr -d ' \n')
		[ "$s" = "$serial" ] && RAW=$d && break
	done
	[ -n "$RAW" ] || die "no partition with TAHOESTG's FAT serial $serial"
	echo "TAHOESTG is $RAW; reading $name ($size bytes)"
	piece() {
		for r in $EXT; do
			t=${r#*:}
			/bin/dd if="$RAW" bs=${r%%:*} skip=${t%:*} count=${t#*:} 2>/dev/null
		done | /usr/bin/head -c $size
	}
	got=$(piece | /sbin/md5 -q)
	[ "$got" = "$want" ] || die "$name read back with MD5 $got, expected $want; nothing was unpacked"
	echo "$name checks out (MD5 $got); unpacking onto $V"
	piece | /usr/bin/tar -xpf - -C "$V" || die "unpacking $name onto $V failed"
	for f in Library/GPUBundles/NVMTLDriver.bundle/Contents/MacOS/NVMTLDriver Library/GPUBundles/nvmtl-allow.txt \
		Library/NullMoth/nvfw/nvidia/620.70.06/gsp_ga10x.bin Library/NullMoth/nvfw/nvidia/620.70.06/ucodes_ga10x.bin; do
		[ -f "$V/$f" ] || die "$f is missing after unpacking"
	done
	/bin/ls -ld "$V/Library/GPUBundles/nvmtl/aircache" "$V/Library/NullMoth/nvfw/nvidia/620.70.06"
	if [ -f "$A/xkc-nv.bin" ]; then
		[ -f "$A/xkc-prev.bin" ] || /bin/mv "$A/xkc.bin" "$A/xkc-prev.bin" || die "could not keep the old collection"
		/bin/mv -f "$A/xkc-nv.bin" "$A/xkc.bin" || die "could not put the NVIDIA collection in place"
	fi
	echo "kext collection: NVIDIA (the previous one is xkc-prev.bin)"
	# a staged xstop-nv (e.g. T300) arms the loader's timed reset for the first NVIDIA boot, so its kernel log
	# survives even when the screen never comes back
	if [ -f "$A/xstop-nv" ]; then
		/bin/mv -f "$A/xstop-nv" "$A/xstop" && echo "timed reset for the next boot: $(/bin/cat "$A/xstop")"
	fi
	ARGS=xargs-tahoe-nv.txt
fi

/bin/cp "$A/$ARGS" "$A/xargs.txt" || die "could not set the stick's boot args"
/bin/sync
echo "stick boot args: $(/bin/cat "$A/xargs.txt")"
echo "DONE. Restart (reboot) and the stick boots the installed Tahoe."
