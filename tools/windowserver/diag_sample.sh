#!/bin/sh
# guest-side diag script (installed as /usr/local/bin/diag.sh on the recovery root): restarts WindowServer once
# so it composites, then prints call graphs of the processes the recovery UI waits on to the serial console.
smp() {
	for n in "$@"; do
		echo "diag: sample $n"
		/usr/bin/sample "$n" 2 -mayDie -file /tmp/diag_sample.txt >/dev/null 2>&1
		/usr/bin/sed -n '/^Call graph/,/^Total number/p' /tmp/diag_sample.txt | /usr/bin/head -150 | /usr/bin/cut -c1-190
		/bin/rm -f /tmp/diag_sample.txt
	done
}
/bin/sleep 45
/bin/launchctl kickstart -k system/com.apple.WindowServer
/bin/sleep 55
exec > /dev/console 2>&1
echo "diag: start early"
smp recoveryosd securityd systemkeychain
echo "diag: end early"
/bin/sleep 160
echo "diag: start late"
smp "RecoveryOS Agent" authd storagekitd securityd secd
echo "diag: end late"
