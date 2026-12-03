mkdir -p /home/stela/m27kc/ext_ana && rm -rf /home/stela/m27kc/ext_ana/AnathemaAccel.kext && cp -R /home/stela/m27kc/kext/AnathemaAccel.kext /home/stela/m27kc/ext_ana/
O=/home/stela/m27kc/ext_ovr; ARGS=""
for k in lifs CoreAnalyticsFamily IOHIDFamily IOGraphicsFamily AppleGPUWrangler AppleGraphicsDeviceControl IOAcceleratorFamily2; do
  id=$(python3 -c "import plistlib,sys;print(plistlib.load(open(sys.argv[1],'rb'))['CFBundleIdentifier'])" $O/$k.kext/Contents/Info.plist); ARGS="$ARGS --override $id=$O/$k.kext"; done
cd /home/stela; python3 /home/stela/xtools/kcbuild.py --kernel /home/stela/anathema-work/x86k/kernel \
  --ext /home/stela/m27kc/ext_ana --ext /home/stela/kdk3/kdk_files/System/Library/Extensions --ext /home/stela/kdk2/kdk_files/System/Library/Extensions \
  --prefer-last com.apple.kec.corecrypto --prefer-last com.apple.kec.Compression --prefer-last com.apple.kec.pthread --prefer-last com.apple.kec.Libm \
  --prefer-last com.apple.kec.AppleEncryptedArchive --prefer-last com.apple.kec.XrtHostedXnu --prefer-last com.apple.security.AppleImage4 \
  $ARGS --strip com.apple.security.AppleImage4:AppleSecurityExtension --strip com.apple.kext.CoreTrust:AppleSecurityExtension \
  --codeless com.apple.driver.AppleMobileFileIntegrity --base 0xffffff8002000000 --out /home/stela/m27kc/try3.bin \
  com.apple.driver.AppleACPIPlatform com.apple.kec.corecrypto com.apple.kec.AppleEncryptedArchive com.apple.kec.XrtHostedXnu com.apple.kec.Libm com.apple.kec.Compression com.apple.kec.pthread com.apple.security.AppleImage4 com.apple.kext.CoreTrust \
  $(grep -v '^#' /home/stela/src/anathema-readme/tools/kc-roots.txt) com.apple.iokit.IOSurface com.apple.iokit.IOAcceleratorFamily2 com.apple.AppleGPUWrangler com.apple.AppleGraphicsDeviceControl com.apple.Dont_Steal_Mac_OS_X com.apple.driver.AppleVirtIO net.summyt.anathema.accel 2>&1 | tail -12
grep anathema /home/stela/m27kc/try3.bin.map
python3 -c "
d=bytearray(open('/home/stela/m27kc/try3.bin','rb').read()); pat=bytes.fromhex('48b86c636564aaaaaaaa'); new=bytes.fromhex('48b86c63656400000000'); n=0
i=d.find(pat)
while i>=0: d[i:i+10]=new; n+=1; i=d.find(pat)
open('/home/stela/m27kc/try3p.bin','wb').write(d); print('timing patched',n)"
cd /mnt/e/stickcopy/m27 && cp stick_m27mc.img stick_m27t3.img && mcopy -o -i stick_m27t3.img /home/stela/m27kc/try3p.bin ::/anathema/xkc.bin && echo stick ok
