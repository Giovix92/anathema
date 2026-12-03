#!/bin/sh
MP=$1; W=$(dirname $0)
F="$MP/System/Library/dyld/dyld_shared_cache_x86_64"
rd() { /bin/dd if="$F" bs=1 skip=$1 count=$2 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n'; }
echo "before: A=$(rd 95861311 5) B=$(rd 95863344 1) C=$(rd 95864744 1) inst=$(rd 97296842 3)"
if [ "$(rd 95861311 5)" = "0f1f440000" ] && [ "$(rd 95863344 1)" = "7f" ] && [ "$(rd 95864744 1)" = "7f" ] && [ "$(rd 97296842 3)" = "554889" ]; then
  /usr/bin/printf '\260\001\303' | /bin/dd of="$F" bs=1 seek=97296842 conv=notrunc 2>/dev/null
  /bin/dd if=$W/main.sig of="$F" bs=16384 seek=55800 conv=notrunc 2>/dev/null
  echo "after: inst=$(rd 97296842 3)"
else echo "UNEXPECTED bytes, cache not patched"; fi
/bin/sync; echo "SYNC DONE"
