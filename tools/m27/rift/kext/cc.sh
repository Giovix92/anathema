cd ~/m27kc/kext; X=~/oss/xnu-xnu-12377.121.6
F="-target x86_64-apple-macos12.0 -mkernel -fno-builtin -nostdinc -I stub -I hdr -I $X/EXTERNAL_HEADERS -I $X/bsd -idirafter $X/osfmk/libsa -idirafter $X/osfmk -idirafter $X/pexpert -idirafter $X/libkern -idirafter $X/iokit -isystem $(clang-21 -print-resource-dir)/include -DKERNEL -DAPPLE -DNeXT -O2 -Wno-everything"
if [ "${1##*.}" = "c" ]; then
clang-21 $F -c ${1} -o ${2} 2>&1 | grep -E "error" | head -${3:-15}
else
clang++-21 $F -fapple-kext -std=gnu++17 -fno-rtti -fno-exceptions -c ${1:-AnathemaAccel.cpp} -o ${2:-a.o} 2>&1 | grep -E "error" | head -${3:-15}
fi
