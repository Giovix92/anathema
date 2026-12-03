#!/bin/sh
MP=$1; W=$(dirname $0)
F="$MP/System/Library/dyld/dyld_shared_cache_x86_64"
rd() { /bin/dd if="$F" bs=1 skip=$1 count=$2 2>/dev/null | /usr/bin/od -An -tx1 | /usr/bin/tr -d ' \n'; }
echo "before: $(rd 126525280 3) $(rd 126752343 2) c95a=$(rd 95865178 2) A=$(rd 95861311 5) B=$(rd 95863344 1) C=$(rd 95864744 1)"
if [ "$(rd 126525280 3)" = "31c0c3" ] && [ "$(rd 126752343 2)" = "9090" ] && [ "$(rd 95861311 5)" = "e82c34faff" ] && [ "$(rd 95863344 1)" = "05" ] && [ "$(rd 95864744 1)" = "04" ]; then
  /usr/bin/printf '\164\020' | /bin/dd of="$F" bs=1 seek=95865178 conv=notrunc 2>/dev/null
  /usr/bin/printf '\017\037\104\000\000' | /bin/dd of="$F" bs=1 seek=95861311 conv=notrunc 2>/dev/null
  /usr/bin/printf '\177' | /bin/dd of="$F" bs=1 seek=95863344 conv=notrunc 2>/dev/null
  /usr/bin/printf '\177' | /bin/dd of="$F" bs=1 seek=95864744 conv=notrunc 2>/dev/null
  /bin/dd if=$W/main.sig of="$F" bs=16384 seek=55800 conv=notrunc 2>/dev/null
  echo "after: c95a=$(rd 95865178 2) A=$(rd 95861311 5) B=$(rd 95863344 1) C=$(rd 95864744 1)"
else echo "UNEXPECTED bytes, cache not patched"; fi
/bin/sync; echo "SYNC DONE"
