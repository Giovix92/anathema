M=$1
/bin/sleep 60
ls -la /usr/bin/osascript 2>&1
cat > /tmp/boot.js <<'JS'
ObjC.import('IOKit'); ObjC.import('CoreFoundation');
var svc = $.IOServiceGetMatchingService(0, $.IOServiceMatching('IOPMrootDomain'));
console.log('rootDomain service ' + svc);
var r = $.IORegistryEntrySetCFProperty(svc, $('System Boot Complete'), $.kCFBooleanTrue);
console.log('set boot complete -> ' + r);
JS
/usr/bin/osascript -l JavaScript /tmp/boot.js 2>&1
/usr/sbin/ioreg -n IOPMrootDomain -w0 -l 2>&1 | /usr/bin/grep -i -E "boot|SleepDisabled|PMStatus" | /usr/bin/cut -c1-200 | /usr/bin/head -8
/usr/bin/pmset -g assertions 2>&1 | /usr/bin/grep -E "PreventSystemSleep|PreventUserIdleSystemSleep|Kernel Assertions" | /usr/bin/head -4
echo "slp: going $(/bin/date)"; /usr/bin/pmset sleepnow 2>&1
/bin/sleep 40
echo "slp: back $(/bin/date)"
/usr/bin/pmset -g log 2>&1 | /usr/bin/grep -E " Sleep | Wake |DarkWake|Failure|Entering" | /usr/bin/tail -6
/usr/sbin/sysctl kern.sleeptime kern.waketime 2>&1
