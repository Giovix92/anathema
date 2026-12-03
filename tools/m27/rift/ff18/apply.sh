#!/bin/sh
MP=$1; W=$(dirname $0)
PB=/usr/libexec/PlistBuddy
for P in "$MP"/System/Library/LaunchDaemons/*WindowServer*.plist; do
  echo "plist: $P"
  [ -e "$P.pre-ff18" ] || /bin/cp -p "$P" "$P.pre-ff18"
  $PB -c "Add :EnvironmentVariables dict" "$P" 2>/dev/null
  for v in CA_DISABLE_DIRTY_REGIONS CA_DISABLE_BACKDROP_CACHE CA_DISABLE_WINDOW_FLATTENING CA_DISABLE_OCCLUSION_CULLING CA_ALWAYS_RENDER; do
    $PB -c "Delete :EnvironmentVariables:$v" "$P" 2>/dev/null
    $PB -c "Add :EnvironmentVariables:$v string 1" "$P"
  done
  $PB -c "Print :EnvironmentVariables" "$P"
  $PB -c "Print :Label" "$P"
done
/bin/sync; echo "SYNC DONE"
