X=/home/stela/oss/xnu-xnu-12377.121.6
S=/home/stela/m27kc/kext/stub/DriverKit
mkdir -p $S
for n in $(grep -rhoE "#include <DriverKit/[A-Za-z]+\.h>" $X/iokit/IOKit $X/libkern/libkern | sort -u | sed "s/.*DriverKit\///; s/\.h>//"); do
  printf '#pragma once\n#define %s_Methods\n#define %s_KernelMethods\n#define %s_VirtualMethods\n' $n $n $n > $S/$n.h
done
ls $S | tr '\n' ' '; echo
cd /home/stela/m27kc/kext && timeout 100 bash ./cc.sh AnathemaAccel.cpp a.o 20
