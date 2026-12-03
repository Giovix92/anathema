st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/sleep 150
/bin/launchctl list 2>/dev/null | /usr/bin/awk 'NR>1 && $2 != "0" && $2 != "-" {print}' | /usr/bin/head -40 | /usr/bin/sed 's/^/CRASH| /'
/bin/launchctl print system 2>/dev/null | /usr/bin/grep -i -E "install|osinstall" | /usr/bin/head -20 | /usr/bin/sed 's/^/SYS| /'
/usr/bin/sysctl kern.progressmeter kern.progressmeterenable 2>&1 | /usr/bin/sed 's/^/PM| /'
/usr/bin/defaults write com.apple.Installer-Progress UseDebugBackgroundColor -bool YES
/usr/bin/defaults write com.apple.Installer-Progress UseDebugWindowLevel -bool YES
/usr/bin/defaults read com.apple.Installer-Progress 2>&1 | /usr/bin/sed 's/^/DEF| /'
/bin/launchctl kickstart -k system/com.apple.InstallerProgress 2>&1 | /usr/bin/sed 's/^/KS| /'
st "progress app restarted with debug defaults"
/bin/sleep 90
P=$(/usr/bin/pgrep -x "Installer Progress" | /usr/bin/head -1)
/usr/bin/log show --last 2m --info --style compact --predicate "processID == $P" 2>/dev/null | /usr/bin/grep -E "^20" | /usr/bin/grep -v -E "gestalt|CarbonCore|launchservices|xpc|TCC|runningboard" | /usr/bin/cut -c25-220 | /usr/bin/head -40 | /usr/bin/sed 's/^/IPL| /'
/bin/sleep 30
st end
