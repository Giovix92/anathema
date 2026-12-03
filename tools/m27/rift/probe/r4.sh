M=$1
T() { "$@" & p=$!; i=0; while kill -0 $p 2>/dev/null && [ $i -lt 25 ]; do /bin/sleep 1; i=$((i+1)); done; kill -9 $p 2>/dev/null; }
/usr/sbin/sysctl -w net.necp.drop_management_level=0
i=0; while ! /sbin/ifconfig en0 >/dev/null 2>&1 && [ $i -lt 30 ]; do /bin/sleep 2; i=$((i+1)); done
/bin/sleep 20
/sbin/ifconfig en0 2>&1 | /usr/bin/grep -E "inet |status"
T /usr/sbin/ipconfig getifaddr en0
T /usr/bin/curl -sS -m 15 -o /dev/null -w "net: https www.apple.com %{http_code} %{size_download}B via %{remote_ip}\n" https://www.apple.com/ 2>&1
T /usr/bin/curl -sS -m 15 -o /dev/null -w "net: http %{http_code}\n" http://17.253.144.10/ 2>&1
/usr/sbin/netstat -I en0 -b | /usr/bin/tail -1
/usr/sbin/ioreg -w0 2>&1 | /usr/bin/grep -i "AppleVirtIO" | /usr/bin/head -6
/bin/ps -axo pid,comm | /usr/bin/grep -i -E "coreaudiod|audiomxd"
T /usr/sbin/system_profiler SPAudioDataType 2>&1 | /usr/bin/head -25
echo "aud: playing"; T /usr/bin/afplay -d -v 1 /System/Library/Sounds/Glass.aiff 2>&1; echo "aud: afplay exit $?"
T /usr/bin/say -v Samantha "Anathema is running mac OS 27" 2>&1; echo "aud: say exit $?"
