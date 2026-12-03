X=~/oss/xnu-xnu-12377.121.6; G=~/oss/IOGraphics-IOGraphics-600/IOGraphicsFamily
H=~/m27kc/kext/hdr; rm -rf $H; mkdir -p $H/IOKit
for d in $X/iokit/IOKit/*; do ln -s $d $H/IOKit/$(basename $d); done
rm -f $H/IOKit/graphics; ln -s $G/IOKit/graphics $H/IOKit/graphics
ln -s $X/libkern/libkern $H/libkern; ln -s $X/osfmk/mach $H/mach; ln -s $X/osfmk/kern $H/kern; ln -s $X/bsd/sys $H/sys
ln -s $X/libkern/os $H/os; ln -s $X/osfmk/i386 $H/i386; ln -s $X/osfmk/machine $H/machine; ln -s $X/EXTERNAL_HEADERS/architecture $H/architecture 2>/dev/null
ln -s $X/osfmk/mach_debug $H/mach_debug; ln -s $X/osfmk/vm $H/vm; ln -s $X/bsd/net $H/net; ln -s $X/osfmk/libsa $H/libsa
ls $H | tr '\n' ' '
