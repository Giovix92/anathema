#!/bin/sh
# Stacks of the daemons stuck in uninterruptible wait in Recovery (mDNSResponder, timed): what they are
# waiting on in the kernel. Also checks kern.bootuuid and runs the installer with its log on stderr. Writes stuck*.txt, sample-*.txt and spin-*.txt next to this script, on the stick.
# Recovery Terminal:  mkdir /tmp/e   then   mount_msdos /dev/disk1s1 /tmp/e   then   sh /tmp/e/anathema/stuck.sh

cd "$(dirname "$0")" || exit 1
rm -f stuck.txt stuck-ps.txt sample-*.txt spin-*.txt ia.txt
echo "stuck: writing to $(pwd)"

# runs "$@" for at most $T seconds
limited() {
  "$@" < /dev/null &
  q=$!
  i=0
  while kill -0 $q 2>/dev/null && [ $i -lt "$T" ]; do sleep 1; i=$((i + 1)); done
  kill $q 2>/dev/null
  [ $i -lt "$T" ] || echo "(stopped after $T s)"
}

ps -axww -o pid,user,stat,wchan,time,command > stuck-ps.txt 2>&1
# /chosen/boot-uuid from the loader (boot-uuid= in xargs.txt): without it kern.bootuuid is missing and daemons
# that read it (AppSSODaemon, on 27) fail
{
  echo "== kern.bootuuid: $(sysctl -n kern.bootuuid 2>&1)"
  echo "== hw.model: $(sysctl -n hw.model 2>&1)"
  ioreg -p IODeviceTree -n chosen -d 1 -l 2>&1 | grep -i 'boot-uuid'
  echo
} > stuck.txt
for n in mDNSResponder timed; do
  p=$(ps -axo pid=,comm= | awk -v n="/$n" 'substr($2, length($2) - length(n) + 1) == n { print $1; exit }')
  echo "stuck: $n pid $p"
  {
    echo "== $n pid $p"
    [ -n "$p" ] || continue
    ps -o pid,user,stat,wchan,time,command -p "$p"
    echo "-- procinfo"; T=20 limited launchctl procinfo "$p"
    echo "-- sample"; T=30 limited sample "$p" 1 -file "sample-$n.txt"
    echo "-- spindump"; T=150 limited spindump "$p" 2 10 -file "spin-$n.txt"
    echo
  } >> stuck.txt 2>&1
done
# the installer: "cannot be installed on this computer" means its IA.bundle plugin did not load; the reason goes
# to NSLog, which only reaches stderr when CFLOG_FORCE_STDERR is set (no logd here). The app quits on its own
# once the alert is dismissed; it is killed after 40 s otherwise.
echo "stuck: installer (up to 40 s, leave its alert open)"
{
  app=
  for a in /*.app /Applications/*.app /System/Installation/*.app; do
    case "$a" in *Install*macOS*) app="$a" ;; esac
  done
  echo "app: $app"
  ls -la "$app/Contents/MacOS" "$app/Contents/PlugIns" "$app/Contents/PlugIns/IA.bundle/Contents/MacOS"
  echo "== run"
  for x in "$app"/Contents/MacOS/*; do
    export CFLOG_FORCE_STDERR=1 OS_ACTIVITY_DT_MODE=1
    T=40
    limited "$x"
  done
} > ia.txt 2>&1

sync
echo "stuck: done. Shut down, boot Windows and run tuf-esp.ps1 -Get"
