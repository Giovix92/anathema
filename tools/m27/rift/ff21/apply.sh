#!/bin/sh
MP=$1; W=$(dirname $0)
/bin/mkdir -p $MP/usr/local/share/anathema
/bin/cp $W/hello27.pkg $W/showinstaller.sh $MP/usr/local/share/anathema/
/bin/chmod 755 $MP/usr/local/share/anathema/showinstaller.sh
/bin/cp $W/net.summyt.anathema.showinstaller.plist $MP/Library/LaunchDaemons/
/usr/sbin/chown root:wheel $MP/Library/LaunchDaemons/net.summyt.anathema.showinstaller.plist
/bin/chmod 644 $MP/Library/LaunchDaemons/net.summyt.anathema.showinstaller.plist
/bin/ls -la $MP/usr/local/share/anathema $MP/Library/LaunchDaemons/net.summyt.anathema.showinstaller.plist
/bin/sync; echo "SYNC DONE"
