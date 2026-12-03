st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 160
/usr/bin/hidutil list 2>&1 | /usr/bin/head -30 | /usr/bin/cut -c1-200 | /usr/bin/sed 's/^/HID| /'
/usr/sbin/ioreg -r -c IOHIDInterface -l 2>/dev/null | /usr/bin/grep -E '"Product"|"Transport"|"PrimaryUsage"|IOHIDInterface' | /usr/bin/head -20 | /usr/bin/sed 's/^/IOR| /'
/usr/sbin/ioreg -r -c IOUSBHostDevice 2>/dev/null | /usr/bin/grep -E "\+-o" | /usr/bin/head -10 | /usr/bin/sed 's/^/USB| /'
/usr/sbin/ioreg -r -c IOHIDEventDriver 2>/dev/null | /usr/bin/grep -E "\+-o" | /usr/bin/head -10 | /usr/bin/sed 's/^/EVD| /'
st "hid listed, press keys from host now"
/bin/sleep 60
/usr/bin/log show --last 90s --info --style compact --predicate 'process == "WindowServer" AND (subsystem == "com.apple.iohid" OR composedMessage CONTAINS[c] "event")' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-220 | /usr/bin/tail -25 | /usr/bin/sed 's/^/WSH| /'
/usr/bin/log show --last 90s --info --style compact --predicate 'process == "kernel" AND (composedMessage CONTAINS[c] "hid" OR composedMessage CONTAINS[c] "usb")' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-220 | /usr/bin/tail -15 | /usr/bin/sed 's/^/KH| /'
st end
