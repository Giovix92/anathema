st() { echo "m27step: $*" > /dev/console; echo "STEP| $*"; }
st begin
/bin/cp "$1/hello27.pkg" /tmp/hello27.pkg
/bin/sleep 150
for v in CA_DISABLE_DIRTY_REGIONS CA_DISABLE_BACKDROP_CACHE CA_DISABLE_WINDOW_FLATTENING CA_DISABLE_OCCLUSION_CULLING CA_ALWAYS_RENDER; do /bin/launchctl setenv $v 1; done
/bin/launchctl kill SIGKILL system/com.apple.WindowServer
/bin/sleep 45
"/System/Library/CoreServices/Installer.app/Contents/MacOS/Installer" /tmp/hello27.pkg > /tmp/inst.txt 2>&1 &
st "installer launched"
/bin/sleep 600
st end
