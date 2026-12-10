#!/bin/bash
# Builds a kext collection (xkc.bin) for the TUF on Windows, from the 26B131 and 25G342 KDKs kept in
# D:\anathema-cache\kdk-keep, with anathema-kc.exe (cargo build --release -p anathema-kc in D:\anathema-wt).
# usage: [EXT_FIRST="dir1 dir2"] mkkc-tuf.sh OUT [extra root ids...]
# EXT_FIRST folders go before the KDKs: --prefer-last takes bundles from the last --ext, which must stay 26B131
# DROP="id ..." leaves those ids out of the default roots (NullMoth's NVRMFB needs IONDRVSupport gone, or the
# firmware framebuffer keeps display index 0)
#
# The TUF's collection with keyboard, trackpad and Ethernet (kc-input-eth.bin) is:
#   cd /d/anathema-cache
#   R=$(cat /d/anathema-wt/tools/m27/kc-tuf-roots.txt)
#   EXT_FIRST="/d/anathema-cache/input-kexts/ext /d/anathema-cache/input-kexts/ext_ent" \
#     bash /d/anathema-wt/tools/m27/mkkc-tuf.sh kc-input-eth.bin $R \
#     --strip com.apple.driver.AppleTopCaseHIDEventDriver:IOKitPersonalities
# input-kexts/ext holds the release builds of VoodooPS2Controller 2.3.7, VoodooI2C 2.9.1 (with VoodooI2CHID)
# and RealtekRTL8111 3.0.0; input-kexts/ext_ent holds CoreAnalyticsFamily, IOGraphicsFamily, IOHIDFamily and lifs.
# Neither is in git. Put the result on the stick with tuf-esp.ps1 -Kc kc-input-eth.bin.
K=/d/anathema-cache/kdk-keep
OUT=$1; shift
ROOTS="com.apple.driver.AppleACPIPlatform com.apple.kec.corecrypto com.apple.kec.AppleEncryptedArchive com.apple.kec.XrtHostedXnu com.apple.kec.Libm com.apple.kec.Compression com.apple.kec.pthread com.apple.security.AppleImage4 com.apple.kext.CoreTrust $(tr -d '\r' < /d/anathema-wt/tools/kc-roots.txt | grep -v '^#' | grep -v '^$' | grep -vxF -e _none_ $(for d in $DROP; do printf -- '-e %s ' "$d"; done))"
PL=""; for p in com.apple.kec.corecrypto com.apple.kec.Compression com.apple.kec.pthread com.apple.kec.Libm com.apple.kec.AppleEncryptedArchive com.apple.kec.XrtHostedXnu com.apple.security.AppleImage4; do PL="$PL --prefer-last $p"; done
/d/anathema-wt/target/release/anathema-kc.exe --kernel $K/26B131/System/Library/Kernels/kernel \
  $(for d in $EXT_FIRST; do printf -- "--ext %s " "$d"; done)--ext $K/25G342/System/Library/Extensions --ext $K/26B131/System/Library/Extensions \
  --base 0xffffff8002000000 $PL \
  --strip com.apple.security.AppleImage4:AppleSecurityExtension --strip com.apple.kext.CoreTrust:AppleSecurityExtension \
  --codeless com.apple.driver.AppleMobileFileIntegrity --out $OUT $ROOTS "$@"
