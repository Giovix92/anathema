#!/bin/sh
MP=$1; W=$(dirname $0)
F="$MP/System/Library/dyld/dyld_shared_cache_x86_64"
rd() { /bin/dd if="$F" bs=1 skip=$1 count=$2 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n'; }
echo "before: inst=$(rd 97296842 3) ca=$(rd 285371472 6)"
if [ "$(rd 97296842 3)" = "b001c3" ] && [ "$(rd 285371472 6)" = "0f847b0f0000" ]; then
  /usr/bin/printf '\146\017\037\104\000\000' | /bin/dd of="$F" bs=1 seek=285371472 conv=notrunc 2>/dev/null
  /bin/dd if=$W/main.sig of="$F" bs=16384 seek=55800 conv=notrunc 2>/dev/null
  echo "after: ca=$(rd 285371472 6)"
else echo "UNEXPECTED bytes, cache not patched"; fi
/bin/sync; echo "SYNC DONE"
