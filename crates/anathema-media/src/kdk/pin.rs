//! The Kernel Debug Kits anathema-xboot's kernel files come from, pinned by size and sha256
//! (GitHub's asset digests for dortania/KdkSupportPkg releases).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kdk {
    pub build: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// macOS 26.7.3 (Tahoe): the platform drivers.
pub const KDK_TAHOE: Kdk = Kdk {
    build: "25G342",
    url: "https://github.com/dortania/KdkSupportPkg/releases/download/25G342/Kernel_Debug_Kit_26.7.3_build_25G342.dmg",
    size: 1_181_028_172,
    sha256: "219f27c7e039b6ab3426496e0d5852d55a31d00b3d3984d855cba04377c5dba0",
};

/// macOS 27.3: the kernel, and corecrypto, Image4, pthread, Libm, Compression and friends.
pub const KDK_27: Kdk = Kdk {
    build: "26C5056a",
    url: "https://github.com/dortania/KdkSupportPkg/releases/download/26C5056a/Kernel_Debug_Kit_27.3_build_26C5056a.dmg",
    size: 1_258_924_518,
    sha256: "4eabf294cc8f69b881a9d8292b5fbf2ac28765bae48db9a2a9591b077f7d07c7",
};

pub const ALL: [Kdk; 2] = [KDK_TAHOE, KDK_27];

/// Where the kernel sits inside the KDK payload.
pub const KERNEL_PATH: &str = "System/Library/Kernels/kernel";
/// xnu-13432.61.2~18 RELEASE_X86_64: the kernel anathema-xboot's patch tables are written for.
pub const KERNEL_UUID: [u8; 16] = [0x25, 0xA8, 0x04, 0x98, 0x96, 0xC2, 0x3F, 0x44, 0x99, 0x3F, 0x06, 0x0B, 0x5B, 0x37, 0x34, 0xD6];
pub const KERNEL_SHA256: &str = "1ca826ab553b7a75bc4309705f70131bc29a7fb2f4b720fdfef0687e2bb936da";

pub fn by_build(build: &str) -> Option<&'static Kdk> {
    ALL.iter().find(|k| k.build == build)
}

/// `25A80498-96C2-…` form of a Mach-O UUID.
pub fn uuid_string(u: &[u8; 16]) -> String {
    let h: Vec<String> = u.iter().map(|b| format!("{b:02X}")).collect();
    format!("{}-{}-{}-{}-{}", h[..4].concat(), h[4..6].concat(), h[6..8].concat(), h[8..10].concat(), h[10..].concat())
}
