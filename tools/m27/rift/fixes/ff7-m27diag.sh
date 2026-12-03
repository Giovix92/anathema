#!/bin/sh
exec > /dev/console 2>&1
say() { echo "m27diag: $*"; }
say "up $(/bin/date)"
M=/private/var/anxcmd; /bin/mkdir -p $M
i=0; found=""
while [ $i -lt 40 ] && [ -z "$found" ]; do
  for d in /dev/disk*s1 /dev/disk[0-9] /dev/disk[0-9][0-9]; do
    [ -e "$d" ] || continue
    /sbin/mount_msdos -o rdonly=0 "$d" $M 2>/dev/null || /sbin/mount -t msdos "$d" $M 2>/dev/null || continue
    if [ -f $M/ANXCMD.TXT ] || [ -f $M/anxcmd.txt ]; then found=$d; break; fi
    /sbin/umount $M 2>/dev/null
  done
  [ -z "$found" ] && { /bin/sleep 3; i=$((i+1)); }
done
if [ -n "$found" ]; then
  say "cmd disk $found"
  /bin/sh $M/run.sh $M 2>&1 | /usr/bin/tee $M/out.txt | /usr/bin/sed 's/^/m27run: /'
  /bin/sync; /sbin/umount $M 2>&1
else
  say "no cmd disk"
fi
say "end"
