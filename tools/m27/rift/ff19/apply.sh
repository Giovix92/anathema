#!/bin/sh
MP=$1
for P in "$MP"/System/Library/LaunchDaemons/*WindowServer*.plist; do
  if [ -e "$P.pre-ff18" ]; then /bin/cp -p "$P.pre-ff18" "$P" && echo "restored $P"; fi
  /usr/libexec/PlistBuddy -c "Print :EnvironmentVariables" "$P" 2>&1 | /usr/bin/head -3
done
/bin/sync; echo "SYNC DONE"
