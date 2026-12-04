#!/bin/sh
# Recovery diagnostics for the TUF stick. Collects logs into the folder this script sits in (\anathema on the
# stick's EFI partition), so tuf-esp.ps1 -Get can copy them on Windows.
# From the Recovery Terminal, mount the stick's EFI partition and run it in one line:
#   d=$(df / | tail -1 | cut -d' ' -f1); mkdir -p /tmp/e; mount_msdos ${d%s*}s1 /tmp/e; sh /tmp/e/anathema/dump.sh
# Run it after trying the installer and Safari, so their logs are in.

cd "$(dirname "$0")" || exit 1
echo "dump: writing to $(pwd)"
rm -f hid.txt

step() { echo "dump: $1"; }

step date;      date > date.txt; date -u >> date.txt
step install;   cp /var/log/install.log install.log 2>/dev/null || echo "no /var/log/install.log" > install.log
step varlog;    ls -la /var/log > varlog.txt 2>&1
step dmesg;     dmesg > dmesg.txt 2>&1
step ioreg;     ioreg -lw0 > ioreg.txt 2>&1
step dtroot;    ioreg -p IODeviceTree -d 1 -lw0 > dtroot.txt 2>&1
step nvram;     nvram -p > nvram.txt 2>&1
step sysctl;    sysctl kern.hv_vmm_present hw.model hw.machine kern.osversion kern.boottime machdep.cpu.brand_string > sysctl.txt 2>&1
step ifconfig;  ifconfig -a > ifconfig.txt 2>&1
step dns;       { scutil --dns; echo; scutil --nwi; echo; cat /etc/resolv.conf; } > dns.txt 2>&1
step ping;      ping -c 3 8.8.8.8 > ping.txt 2>&1
step pingname;  ping -c 3 apple.com > pingname.txt 2>&1
step http;      curl -sSv -o /dev/null --max-time 20 http://captive.apple.com > curlhttp.txt 2>&1
step https;     curl -sSv -o /dev/null --max-time 20 https://www.apple.com > curl.txt 2>&1
step ps;        ps -axww -o pid,stat,wchan,time,command > ps.txt 2>&1
step launchd;   { launchctl list; echo; for j in com.apple.mDNSResponder com.apple.logd com.apple.timed; do launchctl print system/$j 2>&1 | head -60; echo; done; } > launchd.txt 2>&1

# log show hung before: give it 90 seconds at most
step "log (up to 90 s)"
log show --last 20m --style compact > log.txt 2>&1 &
p=$!
i=0
while kill -0 $p 2>/dev/null && [ $i -lt 90 ]; do sleep 1; i=$((i + 1)); done
kill $p 2>/dev/null

# DNS without mDNSResponder (dig/nslookup ask the router themselves), TLS without DNS (1.1.1.1's certificate
# names its address), then whether restarting the stuck mDNSResponder brings names back
step dns2
{
  for t in dig nslookup host dscacheutil sample spindump; do echo "$t: $(command -v $t)"; done
  echo; echo "== dig"; dig +time=3 +tries=1 apple.com @192.168.1.1 2>&1
  echo; echo "== nslookup"; nslookup -timeout=3 apple.com 192.168.1.1 2>&1
  echo; echo "== https by address"; curl -sSv -o /dev/null --max-time 15 https://1.1.1.1/ 2>&1 | grep -v '^[{}>]'
  echo; echo "== restart mDNSResponder"; killall -9 mDNSResponder; sleep 5
  ps -axww -o pid,stat,wchan,command | grep -i '[m]DNS'
  ping -c 1 -t 5 apple.com 2>&1
  sleep 5; ps -axww -o pid,stat,wchan,command | grep -i '[m]DNS'
} > dns2.txt 2>&1

sync
echo "dump: done. Shut down, boot Windows and run tuf-esp.ps1 -Get"
