# usage: build.sh OUT "extra roots" [ovr list]
OUT=$1; EXTRA=$2; OV=${3:-"lifs CoreAnalyticsFamily IOHIDFamily IOGraphicsFamily AppleGPUWrangler AppleGraphicsDeviceControl"}
O=~/m27kc/ext_ovr; ARGS=""
for k in $OV; do id=$(python3 -c "import plistlib,os,sys;d=sys.argv[1];f=d+'/Contents/Info.plist' if os.path.isdir(d+'/Contents') else d+'/Info.plist';print(plistlib.load(open(f,'rb'))['CFBundleIdentifier'])" $O/$k.kext); ARGS="$ARGS --override $id=$O/$k.kext"; done
cd ~; python3 ~/xtools/kcbuild.py --kernel ~/anathema-work/x86k/kernel \
  --ext $HOME/kdk3/kdk_files/System/Library/Extensions --ext $HOME/kdk2/kdk_files/System/Library/Extensions \
  --prefer-last com.apple.kec.corecrypto --prefer-last com.apple.kec.Compression --prefer-last com.apple.kec.pthread --prefer-last com.apple.kec.Libm \
  --prefer-last com.apple.kec.AppleEncryptedArchive --prefer-last com.apple.kec.XrtHostedXnu --prefer-last com.apple.security.AppleImage4 \
  $ARGS --strip com.apple.security.AppleImage4:AppleSecurityExtension --strip com.apple.kext.CoreTrust:AppleSecurityExtension \
  --codeless com.apple.driver.AppleMobileFileIntegrity --base 0xffffff8002000000 --out $OUT \
  com.apple.driver.AppleACPIPlatform com.apple.kec.corecrypto com.apple.kec.AppleEncryptedArchive com.apple.kec.XrtHostedXnu com.apple.kec.Libm com.apple.kec.Compression com.apple.kec.pthread com.apple.security.AppleImage4 com.apple.kext.CoreTrust \
  $(grep -v '^#' ~/src/anathema-readme/tools/kc-roots.txt) $EXTRA 2>&1 | grep -i -E "error|not found" | head -3
