st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
/bin/launchctl load -w /System/Library/LaunchDaemons/com.apple.ReportCrash.Root.plist 2>&1 | /usr/bin/sed 's/^/RC| /'
/bin/launchctl list 2>/dev/null | /usr/bin/grep -i reportcrash | /usr/bin/sed 's/^/RC| /'
OLDWS=$(/usr/bin/pgrep -x WindowServer)
st "old ws $OLDWS"
cat > /tmp/ws.d <<DT
proc:::fault /pid == $OLDWS/ { printf("FAULT code %d tid %d\n", arg0, tid); ustack(60); }
proc:::signal-send /args[1]->pr_pid == $OLDWS/ { printf("SIG %d from pid %d tid %d\n", args[2], pid, tid); ustack(60); }
syscall::abort_with_payload:entry /pid == $OLDWS/ { printf("ABORTPAYLOAD ns %d code %d\n", arg0, arg1); ustack(60); }
syscall::__pthread_kill:entry /pid == $OLDWS/ { printf("PTHREADKILL sig %d\n", arg1); ustack(60); }
syscall::terminate_with_payload:entry /pid == $OLDWS/ { printf("TERMPAYLOAD\n"); ustack(60); }
DT
/usr/sbin/dtrace -q -s /tmp/ws.d -o /tmp/dt.txt > /tmp/dterr.txt 2>&1 &
DTP=$!
/bin/sleep 8
st "dtrace pid $DTP running $(/bin/ps -p $DTP -o comm= 2>/dev/null)"
cat > /tmp/red.js <<'JS'
ObjC.import('Cocoa'); ObjC.import('CoreGraphics');
var app = $.NSApplication.sharedApplication;
app.setActivationPolicy($.NSApplicationActivationPolicyRegular);
ObjC.bindFunction('SLSRunningOnInstallerDisk', ['bool', []]);
console.log('installerDisk ' + $.SLSRunningOnInstallerDisk());
var w = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(100,100,800,500), 0, $.NSBackingStoreBuffered, false);
w.backgroundColor = $.NSColor.redColor; w.level = 2000; w.makeKeyAndOrderFront(null); w.display;
console.log('window ' + w.windowNumber + ' visible ' + w.isVisible + ' occl ' + w.occlusionState);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(5));
console.log('after5 occl ' + w.occlusionState);
$.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(150));
JS
/usr/bin/osascript -l JavaScript /tmp/red.js > /tmp/red.txt 2>&1 &
R=$!
st "red started"
/bin/sleep 45
/usr/bin/sed 's/^/RED| /' /tmp/red.txt
st "red output above"
/bin/sleep 30
st "collecting crash"
/bin/kill $DTP 2>/dev/null; /bin/sleep 2
/usr/bin/sed 's/^/DTE| /' /tmp/dterr.txt | /usr/bin/head -10
/usr/bin/head -150 /tmp/dt.txt | /usr/bin/sed 's/^/DT| /'
/bin/ls -t /Library/Logs/DiagnosticReports/ /private/var/db/diagnostics 2>/dev/null | /usr/bin/head -5 | /usr/bin/sed 's/^/DR| /'
IPS=$(/bin/ls -t /Library/Logs/DiagnosticReports/WindowServer* /var/root/Library/Logs/DiagnosticReports/WindowServer* /private/var/db/DiagnosticPipeline/* 2>/dev/null | /usr/bin/head -1)
echo "IPS| file $IPS"
if [ -n "$IPS" ]; then /usr/bin/head -c 60000 "$IPS" | /usr/bin/tr ',' '
' | /usr/bin/grep -E 'exception|signal|termination|faultingThread|"symbol"|imageOffset|crashed|indicator|"type"|subtype|codes' | /usr/bin/head -120 | /usr/bin/sed 's/^/IPS| /'; fi
/usr/bin/log show --last 5m --info --debug --style compact --predicate "processID == $OLDWS" 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-240 | /usr/bin/tail -60 | /usr/bin/sed 's/^/WSE| /'
/usr/bin/log show --last 5m --style compact --predicate 'process == "launchd" AND composedMessage CONTAINS "WindowServer"' 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/cut -c25-240 | /usr/bin/tail -15 | /usr/bin/sed 's/^/LD| /'
/bin/sleep 20
/bin/kill -9 $R 2>/dev/null
st end
