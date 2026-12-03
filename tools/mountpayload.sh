#!/bin/sh
M=/usr/local/anathema-payload
n=0
while [ $n -lt 60 ]; do
	for d in /dev/disk[0-9]*s[0-9]*; do
		[ -e $d ] || continue
		/sbin/mount_hfs -o ro $d $M 2>/dev/null
		[ -e $M/.anathema-payload ] && exit 0
		/sbin/umount $M 2>/dev/null
	done
	/bin/sleep 1
	n=$((n + 1))
done
exit 1
