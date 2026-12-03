/bin/sleep 60
cat > /tmp/boot.js <<'JS'
ObjC.import('IOKit'); ObjC.import('CoreFoundation');
var svc = $.IOServiceGetMatchingService(0, $.IOServiceMatching('IOPMrootDomain'));
console.log('set boot complete -> ' + $.IORegistryEntrySetCFProperty(svc, $('System Boot Complete'), $.kCFBooleanTrue));
JS
/usr/local/bin/osax -l JavaScript /tmp/boot.js 2>&1
echo "slp: going $(/bin/date)"; /usr/bin/pmset sleepnow 2>&1
/bin/sleep 40
echo "slp: back $(/bin/date)"
/usr/bin/pmset -g log 2>&1 | /usr/bin/grep -E " Sleep | Wake |DarkWake|Failure|Entering" | /usr/bin/tail -6
/usr/sbin/sysctl kern.sleeptime kern.waketime 2>&1
