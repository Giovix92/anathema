#!/bin/sh
# Stacks of the daemons stuck in uninterruptible wait in Recovery (mDNSResponder, timed): what they are
# waiting on in the kernel. Writes stuck*.txt, sample-*.txt and spin-*.txt next to this script, on the stick.
# Recovery Terminal:  mkdir /tmp/e   then   mount_msdos /dev/disk1s1 /tmp/e   then   sh /tmp/e/anathema/stuck.sh

cd "$(dirname "$0")" || exit 1
rm -f stuck.txt stuck-ps.txt sample-*.txt spin-*.txt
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
sync
echo "stuck: done. Shut down, boot Windows and run tuf-esp.ps1 -Get"
