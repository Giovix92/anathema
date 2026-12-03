#!/bin/sh
MP=$1; W=$(dirname $0)
for d in "$MP/Library/Displays/Contents/Resources/Overrides/DisplayVendorID-756e6b6e" "$MP/System/Library/Displays/Contents/Resources/Overrides/DisplayVendorID-756e6b6e"; do
  /bin/mkdir -p "$d" 2>&1 && /bin/cp $W/DisplayProductID-717 "$d/" 2>&1 && /usr/sbin/chown -R root:wheel "$d" && /bin/chmod 644 "$d/DisplayProductID-717" && echo "override in $d"
done
/usr/bin/plutil -p "$MP/Library/Displays/Contents/Resources/Overrides/DisplayVendorID-756e6b6e/DisplayProductID-717" 2>&1 | /usr/bin/head -6
/bin/sync; echo "SYNC DONE"
