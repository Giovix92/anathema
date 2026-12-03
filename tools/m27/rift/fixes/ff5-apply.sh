#!/bin/sh
MP=$1; W=$(dirname $0)
/bin/cp $W/m27diag.sh $MP/usr/local/bin/m27diag.sh && /bin/chmod 755 $MP/usr/local/bin/m27diag.sh && echo "m27diag updated"
/bin/ls -la $MP/Library/LaunchDaemons | /usr/bin/grep -i anathema
/bin/cat $MP/Library/LaunchDaemons/com.anathema.m27diag.plist 2>&1 | /usr/bin/head -30
/bin/sync; echo "SYNC DONE"
