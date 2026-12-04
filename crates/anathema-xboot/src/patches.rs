use crate::macho::KBASE;
use alloc::vec::Vec;

pub struct Patch {
    pub va: u64,
    pub expect: &'static [u8],
    pub replace: &'static [u8],
    pub why: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchOutcome {
    Applied,
    SkippedBytesDiffer,
    OutOfBounds,
}

pub const CP_PA: u64 = 0xc4_2a00;
pub const CP_INIT_PA: u64 = 0x39_c290;
pub const CP_TEXT_INIT_PA: u64 = 0x39_c1f0;

pub const CP2_PA: u64 = 0xc4_2c40;
pub const VM_MAP_EXEC_PA: u64 = 0x35_0e80;
pub const FIXED_LOCATOR_PA: u64 = 0x34_33a0;

pub const LOAD_INIT_PA: u64 = 0x7e_0bc0;

pub const AMD_CAVE_PA: u64 = 0xc4_2c00;
pub const CPUID_FAMILY_PA: u64 = 0x10b_e14c;
pub const CPUID_MODEL_PA: u64 = 0x10b_e14d;
pub const CPUID_STEPPING_PA: u64 = 0x10b_e150;
pub const AMD_SITE_PA: u64 = 0x3e_58a5;
pub const AMD_BACK_PA: u64 = 0x3e_58ae;

pub const TSC_RATIO_SITE_PA: u64 = 0x40_198d;

pub const LOG_PA: u64 = 0x400_0000;
pub const MARKER_MAGIC: u32 = 0x4b52_414d;

// applied only when \\anathema\\xpatch-amd exists or on AuthenticAMD CPUs: the kernel's cpu
// identification refuses anything that is not an intel cpu ("Unsupported CPU" in cpuid_set_info).
pub const AMD_PATCHES: &[Patch] = &[
    Patch {
        va: 0xffffff80003e80ee,
        expect: &[0x8b, 0x88, 0xdc, 0x00, 0x00, 0x00],
        replace: &[0xb9, 0x01, 0x00, 0x00, 0x00, 0x90],
        why: "cpu topology: the kernel is told 1 thread per package, so the shared cache must say 1 too or it divides by zero",
    },
    Patch {
        va: 0xffffff80003e8102,
        expect: &[0x8b, 0x88, 0xe0, 0x00, 0x00, 0x00],
        replace: &[0xb9, 0x01, 0x00, 0x00, 0x00, 0x90],
        why: "cpu topology: the kernel is told 1 thread per package, so the shared cache must say 1 too or it divides by zero",
    },
    Patch {
        va: 0xffff_ff80_003e_589b,
        expect: &[0x0f, 0x85, 0x04, 0x03, 0x00, 0x00],
        replace: &[0x90, 0x90, 0x90, 0x90, 0x90, 0x90],
        why: "cpuid_set_info vendor check",
    },
    // the cache line size comes from intel's cpuid leaf 4, which amd cpus don't have: use 64
    Patch {
        va: 0xffff_ff80_003e_6567,
        expect: &[0x8b, 0x5d, 0xbc, 0x85, 0xdb, 0x75, 0x0b, 0x8b, 0x5d, 0xb8, 0x85, 0xdb],
        replace: &[0xbb, 0x40, 0x00, 0x00, 0x00, 0xeb, 0x0b, 0x90, 0x90, 0x90, 0x90, 0x90],
        why: "cpuid cache line size fallback",
    },
    Patch {
        va: 0xffff_ff80_003e_5e00,
        expect: &[0x55],
        replace: &[0xc3],
        why: "cpuid mitigation setup uses intel only tsx/spec ctrl msrs, return at once",
    },
    Patch {
        va: 0xffffff800041bc20,
        expect: &[0x55],
        replace: &[0xc3],
        why: "xcpm_bootstrap: intel xcpm power management (rapl, hwp, tsc deadline msrs) does not exist on amd, return at once",
    },
    Patch {
        va: 0xffffff800041c700,
        expect: &[0x55],
        replace: &[0xc3],
        why: "xcpm_init: intel xcpm power management (rapl, hwp, tsc deadline msrs) does not exist on amd, return at once",
    },
    Patch {
        va: 0xffffff8000401719,
        expect: &[0xb9, 0x98, 0x01, 0x00, 0x00, 0x0f, 0x32],
        replace: &[0x31, 0xc0, 0x31, 0xd2, 0x90, 0x90, 0x90],
        why: "tsc_init: rdmsr 0x198 is intel only and faults on amd, return zero (tsc ratio is patched in separately)",
    },
    Patch {
        va: 0xffffff8000401755,
        expect: &[0xb9, 0x94, 0x01, 0x00, 0x00, 0x0f, 0x32],
        replace: &[0x31, 0xc0, 0x31, 0xd2, 0x90, 0x90, 0x90],
        why: "tsc_init: rdmsr 0x194 is intel only and faults on amd, return zero (tsc ratio is patched in separately)",
    },
    Patch {
        va: 0xffffff800040175e,
        expect: &[0xb9, 0xce, 0x00, 0x00, 0x00, 0x0f, 0x32],
        replace: &[0x31, 0xc0, 0x31, 0xd2, 0x90, 0x90, 0x90],
        why: "tsc_init: rdmsr 0xce is intel only and faults on amd, return zero (tsc ratio is patched in separately)",
    },
    Patch {
        va: 0xffffff80003e35c4,
        expect: &[0x0f, 0x30],
        replace: &[0x66, 0x90],
        why: "cpu_syscall_init: wrmsr 0x174 SYSENTER_CS faults on amd (64 bit sysenter address), unused on x86_64",
    },
    Patch {
        va: 0xffffff80003e35fe,
        expect: &[0x0f, 0x30],
        replace: &[0x66, 0x90],
        why: "cpu_syscall_init: wrmsr 0x176 SYSENTER_EIP faults on amd (64 bit sysenter address), unused on x86_64",
    },
    Patch {
        va: 0xffffff80003e361b,
        expect: &[0x0f, 0x30],
        replace: &[0x66, 0x90],
        why: "cpu_syscall_init: wrmsr 0x175 SYSENTER_ESP faults on amd (64 bit sysenter address), unused on x86_64",
    },
    Patch {
        va: 0xffffff80003e4be1,
        expect: &[0x0f, 0x45, 0xc8, 0x89, 0x0d],
        replace: &[0x0f, 0x1f, 0x00, 0x89, 0x0d],
        why: "cpuid_set_generic_info: logical cpus per package = 1, not cpuid leaf 1's count (16 on an 8 core smt part): \
              with 1 core per package cpu_thread_alloc computes 0 cores sharing the llc and divides by it",
    },
    Patch {
        va: 0xffff_ff80_003e_5a89,
        expect: &[0x0f, 0x32, 0x09, 0xc2],
        replace: &[0x31, 0xc0, 0x31, 0xd2],
        why: "core thread count msr 0x35 is intel only, report 1 core 1 thread",
    },
    Patch {
        va: 0xffff_ff80_003e_5aa5,
        expect: &[0x0f, 0x32, 0x09, 0xc2],
        replace: &[0x31, 0xc0, 0x31, 0xd2],
        why: "core thread count msr 0x35 is intel only, report 1 core 1 thread",
    },
    Patch {
        va: 0xffffff8000401ffc,
        expect: &[0xb9, 0xa0, 0x01, 0x00, 0x00, 0x0f, 0x32],
        replace: &[0x66, 0x90, 0x66, 0x90, 0x66, 0x90, 0x90],
        why: "commpage_populate: remove rdmsr 0x1a0 (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003e65e3,
        expect: &[0xb8, 0x04, 0x00, 0x00, 0x00, 0x44, 0x89, 0xf1, 0x44, 0x89],
        replace: &[0xb8, 0x1d, 0x00, 0x00, 0x80, 0x44, 0x89, 0xf1, 0x44, 0x89],
        why: "cpuid_set_cache_info: use leaf 0x8000001d instead of 4 (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003e4ac5,
        expect: &[0xb9, 0x8b, 0x00, 0x00, 0x00, 0x31, 0xc0, 0x31, 0xd2, 0x0f, 0x30],
        replace: &[0x66, 0x90, 0x66, 0x90, 0x66, 0x90, 0x66, 0x90, 0x66, 0x90, 0x90],
        why: "cpuid_set_generic_info: remove wrmsr 0x8b (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003e4b0d,
        expect: &[0xb9, 0x8b, 0x00, 0x00, 0x00, 0x0f, 0x32],
        replace: &[0xba, 0xba, 0x00, 0x00, 0x00, 0x66, 0x90],
        why: "cpuid_set_generic_info: rdmsr 0x8b -> constant (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003e4b85,
        expect: &[0xb9, 0x17, 0x00, 0x00, 0x00, 0x0f, 0x32, 0xc1, 0xea, 0x12, 0x80, 0xe2, 0x07],
        replace: &[0xb2, 0x01, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x90],
        why: "cpuid_set_generic_info: platform id flag = 1 (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003e4ec4,
        expect: &[0x00, 0x05, 0x0f, 0x82],
        replace: &[0x00, 0x00, 0x0f, 0x82],
        why: "cpuid_set_generic_info: allow leaf 7 (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003e58a5,
        expect: &[0x80, 0x3d, 0xa0, 0x88, 0xcd, 0x00, 0x06, 0x75],
        replace: &[0xba, 0xbc, 0x4f, 0xea, 0x78, 0x31, 0xdb, 0xeb],
        why: "cpuid_set_cpufamily: force PENRYN (amd_vanilla)",
    },
    Patch {
        va: 0xffffff80003f04b4,
        expect: &[0xb9, 0x99, 0x01, 0x00, 0x00, 0x0f, 0x32, 0x48, 0xc1, 0xe2, 0x20, 0x89, 0xc6, 0x48, 0x09, 0xd6, 0xb9, 0x98, 0x01, 0x00, 0x00, 0x0f, 0x32, 0x48, 0xc1, 0xe2, 0x20, 0x89, 0xc0, 0x48, 0x09, 0xc2, 0xbf, 0x58, 0x02, 0x31, 0x05, 0x31, 0xc9, 0x45, 0x31, 0xc0],
        replace: &[0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00],
        why: "i386_vm_init: remove 3 rdmsr (amd_vanilla)",
    },
    Patch {
        va: 0xffffff8000b0290b,
        expect: &[0xb9, 0x99, 0x01, 0x00, 0x00, 0x0f, 0x32, 0x48, 0xc1, 0xe2, 0x20, 0x89, 0xc6, 0x48, 0x09, 0xd6, 0xb9, 0x98, 0x01, 0x00, 0x00, 0x0f, 0x32, 0x48, 0xc1, 0xe2, 0x20, 0x89, 0xc0, 0x48, 0x09, 0xc2, 0xbf, 0x58, 0x02, 0x31, 0x05, 0x31, 0xc9, 0x45, 0x31, 0xc0],
        replace: &[0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00],
        why: "i386_init: remove 3 rdmsr (amd_vanilla)",
    },
    Patch {
        va: 0xffffff8000b02deb,
        expect: &[0xb9, 0x99, 0x01, 0x00, 0x00, 0x0f, 0x32, 0x48, 0xc1, 0xe2, 0x20, 0x89, 0xc6, 0x48, 0x09, 0xd6, 0xb9, 0x98, 0x01, 0x00, 0x00, 0x0f, 0x32, 0x48, 0xc1, 0xe2, 0x20, 0x89, 0xc0, 0x48, 0x09, 0xc2, 0xbf, 0x58, 0x02, 0x31, 0x05, 0x31, 0xc9, 0x45, 0x31, 0xc0],
        replace: &[0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00],
        why: "i386_init: remove 3 rdmsr #2 (amd_vanilla)",
    },
    Patch {
        va: 0xffffff800040645a,
        expect: &[0x25, 0xfc, 0x00, 0x00, 0x00, 0x83, 0xf8, 0x13],
        replace: &[0x25, 0xfc, 0x00, 0x00, 0x00, 0x0f, 0x1f, 0x00],
        why: "remove version check and panic (amd_vanilla)",
    },
    Patch {
        va: 0xffffff800040dcba,
        expect: &[0x89, 0xc0, 0x81, 0xe2, 0xff, 0xff, 0x00, 0xff, 0x81, 0xca, 0x00, 0x00, 0x01, 0x00, 0x0f, 0x30],
        replace: &[0x89, 0xc0, 0xb8, 0x06, 0x01, 0x07, 0x00, 0xba, 0x06, 0x01, 0x07, 0x00, 0x0f, 0x30, 0x90, 0x90],
        why: "mtrr_update_action: fix PAT (amd_vanilla)",
    },
    Patch {
        va: 0xffffff800040e34a,
        expect: &[0x89, 0xc0, 0x81, 0xe2, 0xff, 0xff, 0x00, 0xff, 0x81, 0xca, 0x00, 0x00, 0x01, 0x00, 0x0f, 0x30],
        replace: &[0x89, 0xc0, 0xb8, 0x06, 0x01, 0x07, 0x00, 0xba, 0x06, 0x01, 0x07, 0x00, 0x0f, 0x30, 0x90, 0x90],
        why: "mtrr_update_action: fix PAT #2 (amd_vanilla)",
    },
];

// used only when no corecrypto image (xkc.bin) is staged
pub const NOKEXT_PATCHES: &[Patch] = &[Patch {
    va: 0xffff_ff80_00b0_3afd,
    expect: &[0x55, 0x48, 0x89, 0xe5],
    replace: &[0xc3, 0x90, 0x90, 0x90],
    why: "skip exe boothash salt check (no corecrypto image)",
}];

// always applied: StartIOKitMatching() ends with getRegistryRoot()->adjustBusy(1), a busy count the kernel
// holds until the kext daemon reports that it finished launching. on this boot that report never comes, so
// the registry root stays busy and every IOKitWaitQuiet caller without a timeout (WindowServer, bluetoothd)
// blocks forever in IOService::waitQuiet. the patch turns the tail call into adjustBusy(0).
pub const KEXTD_BUSY_PATCHES: &[Patch] = &[Patch {
    va: 0xffff_ff80_009d_42cd,
    expect: &[0xbe, 0x01, 0x00, 0x00, 0x00],
    replace: &[0xbe, 0x00, 0x00, 0x00, 0x00],
    why: "StartIOKitMatching: do not hold the registry root busy waiting for the kext daemon",
}];

// always applied: work_interval_ctl() asks priv_check_cred(PRIV_WORK_INTERVAL) before creating a work
// interval. the privilege is normally granted by a MAC policy from the caller's entitlements; with the amfi
// stand-in nothing grants it, the call returns EPERM, and WindowServer (which does not check) passes the null
// handle to work_interval_instance_alloc and crashes. the patch replaces that one call with "xor eax, eax".
pub const WORK_INTERVAL_PATCHES: &[Patch] = &[Patch {
    va: 0xffff_ff80_0083_9e22,
    expect: &[0xe8, 0xd9, 0x6d, 0xfb, 0xff],
    replace: &[0x31, 0xc0, 0x90, 0x90, 0x90],
    why: "work_interval_ctl: allow creating work intervals without the PRIV_WORK_INTERVAL grant (no amfi to grant it)",
}];

// always applied: the stock macOS 27 x86_64 kernel runs its early memory reservations before
// virtual_space_start/end are set (they stay 0), so the first reserved range is mapped at address 0.
// the stub asks pmap_virtual_space() for the real range first, then continues into the original code.
pub const EARLY_VM_PATCHES: &[Patch] = &[
    Patch {
        va: 0xffff_ff80_0040_2ea0,
        expect: &[0x55, 0x48, 0x89, 0xe5],
        replace: &[0xc3, 0x90, 0x90, 0x90],
        why: "skip commpage_update_mach_approximate_time (interrupt-time write that faults sporadically)",
    },
    Patch {
        va: 0xffff_ff80_0040_2ef0,
        expect: &[0x55, 0x48, 0x89, 0xe5],
        replace: &[0xc3, 0x90, 0x90, 0x90],
        why: "skip commpage_update_mach_continuous_time",
    },
    Patch {
        va: 0xffff_ff80_0026_7de0,
        expect: &[0x55, 0x48, 0x89, 0xe5],
        replace: &[0xc3, 0x90, 0x90, 0x90],
        why: "skip arcade_ast (kills user processes that never register with the arcade daemon)",
    },
    Patch {
        va: 0xffff_ff80_003d_6b20,
        expect: &[0x55, 0x48, 0x89, 0xe5],
        replace: &[0xc3, 0x90, 0x90, 0x90],
        why: "skip x86_64_protect_data_const (kexts that start late write to constant data)",
    },
    Patch {
        va: 0xffff_ff80_0082_6a90,
        expect: &[0x55, 0x48, 0x89, 0xe5],
        replace: &[0xc3, 0x90, 0x90, 0x90],
        why: "skip trust_cache_runtime_init (needs the 27 amfi interface, absent with Tahoe's amfi)",
    },
    Patch {
        va: 0xffffff8000c42700,
        expect: &[0u8; 37],
        replace: &[
            0x50, 0x48, 0x8d, 0x3d, 0xf8, 0x3e, 0x29, 0x00, 0x48, 0x8d, 0x35, 0xf9, 0x3e, 0x29, 0x00, 0xe8,
            0x6c, 0x2e, 0x79, 0xff, 0x58, 0x48, 0xc7, 0x05, 0x68, 0x77, 0x58, 0x00, 0x00, 0x40, 0x00, 0x00,
            0xe9, 0xe8, 0xd2, 0xeb, 0xff,
        ],
        why: "early vm stub",
    },
    Patch {
        va: 0xffffff8000affa02,
        expect: &[0x48, 0xc7, 0x05, 0x7b, 0xa4],
        replace: &[0xe9, 0xf9, 0x2c, 0x14, 0x00],
        why: "early vm entry",
    },
    Patch {
        va: 0xffff_ff80_00af_e504,
        expect: &[0x48, 0x89, 0xde, 0x4c, 0x89, 0xf2],
        replace: &[0x4c, 0x89, 0xf6, 0x48, 0x89, 0xda],
        why: "early kernel map range bounds",
    },
    Patch {
        va: 0xffffff8000c42800,
        expect: &[0u8; 197],
        replace: &[
            0x57, 0x56, 0x52, 0x51, 0x41, 0x50, 0x41, 0x51, 0x50, 0x41, 0x52, 0x41, 0x53, 0x48, 0x8d, 0x05,
            0x1c, 0x00, 0x00, 0x00, 0xff, 0xd0, 0x41, 0x5b, 0x41, 0x5a, 0x58, 0x41, 0x59, 0x41, 0x58, 0x59,
            0x5a, 0x5e, 0x5f, 0x48, 0xb8, 0xe0, 0xe6, 0x3d, 0x00, 0x80, 0xff, 0xff, 0xff, 0xff, 0xe0, 0x00,
            0x48, 0x89, 0xd0, 0x48, 0x29, 0xf0, 0x0f, 0x96, 0xc1, 0x48, 0x3d, 0x01, 0x00, 0x00, 0x10, 0x0f,
            0x93, 0xc0, 0x08, 0xc8, 0x75, 0x7e, 0x55, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55,
            0x41, 0x54, 0x53, 0x50, 0x48, 0x89, 0xd3, 0x49, 0x89, 0xf6, 0x49, 0x89, 0xff, 0x48, 0xb8, 0x30,
            0xaa, 0x3d, 0x00, 0x80, 0xff, 0xff, 0xff, 0x4c, 0x8b, 0xa8, 0xd8, 0xd2, 0xc1, 0x00, 0x4c, 0x8b,
            0xa0, 0xe0, 0xd2, 0xc1, 0x00, 0x49, 0x81, 0xe6, 0x00, 0xf0, 0xff, 0xff, 0xeb, 0x0e, 0x66, 0x90,
            0x49, 0x81, 0xc6, 0x00, 0x10, 0x00, 0x00, 0x49, 0x39, 0xde, 0x73, 0x2a, 0x4c, 0x89, 0xff, 0x4c,
            0x89, 0xf6, 0x48, 0xb8, 0x30, 0xaa, 0x3d, 0x00, 0x80, 0xff, 0xff, 0xff, 0xff, 0xd0, 0x48, 0x3d,
            0x00, 0x10, 0x00, 0x00, 0x72, 0xda, 0x48, 0xc1, 0xe8, 0x0c, 0x4c, 0x39, 0xe8, 0x77, 0xd1, 0x41,
            0x80, 0x24, 0x04, 0xfe, 0xeb, 0xca, 0x48, 0x83, 0xc4, 0x08, 0x5b, 0x41, 0x5c, 0x41, 0x5d, 0x41,
            0x5e, 0x41, 0x5f, 0x5d, 0xc3,
        ],
        why: "early pv repair code",
    },
    Patch {
        va: 0xffffff8000afbc36,
        expect: &[0xe8, 0xa5, 0x2a, 0x8e, 0xff],
        replace: &[0xe8, 0xc5, 0x6b, 0x14, 0x00],
        why: "early pv repair hook",
    },
    Patch {
        va: 0xffff_ff80_00ab_5f10,
        expect: &[0xb8, 0x02, 0x00, 0x00, 0x00],
        replace: &[0xb8, 0x01, 0x00, 0x00, 0x00],
        why: "standalone kernel counts as a static collection",
    },
    Patch {
        va: 0xffff_ff80_0020_0018,
        expect: &[0x01, 0x80, 0x21, 0x00],
        replace: &[0x01, 0x80, 0x21, 0x80],
        why: "kernel header says it is in a collection",
    },
];

/// Applies a single `Patch` inside a flat memory slice whose start maps to `buf_base_va`.
pub fn apply_patch_in_buf(buf: &mut [u8], buf_base_va: u64, patch: &Patch) -> PatchOutcome {
    let Some(off_u64) = patch.va.checked_sub(buf_base_va) else {
        return PatchOutcome::OutOfBounds;
    };
    let Ok(off) = usize::try_from(off_u64) else {
        return PatchOutcome::OutOfBounds;
    };
    if off > buf.len() || buf.len() - off < patch.expect.len() || patch.expect.len() != patch.replace.len() {
        return PatchOutcome::OutOfBounds;
    }
    if &buf[off..off + patch.expect.len()] != patch.expect {
        return PatchOutcome::SkippedBytesDiffer;
    }
    buf[off..off + patch.replace.len()].copy_from_slice(patch.replace);
    PatchOutcome::Applied
}

/// Disables PCIe 10-bit tags in `IOPCIeFamily::probeBusGated` when uniquely matched in `xkc.bin`.
pub fn patch_pci_10bit_tags(kext_blob: &mut [u8]) -> usize {
    const SIG: [u8; 12] = [0x0f, 0xba, 0xe3, 0x11, 0x73, 0x4a, 0x48, 0x8b, 0x41, 0x78, 0x48, 0x8b];
    let hits: Vec<usize> = kext_blob
        .windows(SIG.len())
        .enumerate()
        .filter(|(_, w)| *w == SIG)
        .map(|(i, _)| i)
        .collect();
    if hits.len() == 1 {
        kext_blob[hits[0] + 4] = 0xeb;
    }
    hits.len()
}

/// Patches `tsc_init`'s `mov rcx, [rip + ...]` to `mov ecx, tsc_ratio; nop; nop`.
pub fn patch_tsc_ratio_site(site: &mut [u8], tsc_ratio: u32) -> bool {
    if site.len() < 7 || site[0..3] != [0x48, 0x8b, 0x0d] {
        return false;
    }
    site[0] = 0xb9;
    site[1..5].copy_from_slice(&tsc_ratio.to_le_bytes());
    site[5] = 0x90;
    site[6] = 0x90;
    true
}

/// Installs an `e9 <rel32>` jump at `site` after verifying `want` bytes, padding with `0x90` up to `nop_to`.
pub fn patch_jmp_rel32(
    site: &mut [u8],
    want: &[u8],
    site_addr: u64,
    target_addr: u64,
    nop_to: usize,
) -> bool {
    let need = want.len().max(nop_to).max(5);
    if site.len() < need || &site[..want.len()] != want {
        return false;
    }
    let rel = (target_addr as i64 - (site_addr as i64 + 5)) as i32;
    site[0] = 0xe9;
    site[1..5].copy_from_slice(&rel.to_le_bytes());
    if nop_to > 5 {
        for b in &mut site[5..nop_to] {
            *b = 0x90;
        }
    }
    true
}

/// Largest `xcp2.bin` that [`prepare_commpage_enter_blob`] accepts.
pub const CP2_MAX: usize = 0x3c0;
/// Largest `xcp3.bin` that [`prepare_loadkexts_blob`] accepts.
pub const CP3_MAX: usize = 0x700;
/// Largest single marker cave that [`relocate_marker_cave`] accepts.
pub const MARKER_CAVE_MAX: usize = 160;

/// Replaces every 8-byte `placeholder` in `buf` with `value`.
fn replace_u64(buf: &mut [u8], placeholder: u64, value: u64) {
    let ph = placeholder.to_le_bytes();
    let mut i = 0;
    while i + 8 <= buf.len() {
        if buf[i..i + 8] == ph {
            buf[i..i + 8].copy_from_slice(&value.to_le_bytes());
            i += 8;
        } else {
            i += 1;
        }
    }
}

/// Copies `xcp2.bin` into `out` and relocates its placeholder with `cp_store_va`. Returns the
/// length written. It does not allocate: the loader calls it after `exit_boot_services`, when the
/// UEFI allocator returns null and an allocation panics (and the uefi panic handler then shuts
/// the machine down).
pub fn prepare_commpage_enter_blob(blob: &[u8], cp_store_va: u64, out: &mut [u8]) -> Option<usize> {
    if cp_store_va == 0 || blob.len() < 0x40 || blob.len() > CP2_MAX || out.len() < blob.len() {
        return None;
    }
    let code = &mut out[..blob.len()];
    code.copy_from_slice(blob);
    replace_u64(code, 0x1122_3344_5566_7788, cp_store_va);
    Some(blob.len())
}

/// Copies `xcp3.bin` into `out` and relocates its placeholder with `sbx_va`. Returns the length
/// written. No allocation, for the same reason as [`prepare_commpage_enter_blob`].
pub fn prepare_loadkexts_blob(blob: &[u8], cp_store_va: u64, sbx_va: u64, out: &mut [u8]) -> Option<usize> {
    if cp_store_va == 0 || blob.len() < 0x40 || blob.len() > CP3_MAX || out.len() < blob.len() {
        return None;
    }
    let buf = &mut out[..blob.len()];
    buf.copy_from_slice(blob);
    replace_u64(buf, 0xaabb_ccdd_eeff_1122, sbx_va);
    Some(blob.len())
}

/// Writes the AMD CPUID Haswell spoof cave and patches the check site to jump through it.
pub fn build_amd_cpuid_spoof_cave(
    site: &mut [u8],
    cave: &mut [u8],
    cave_pa: u64,
    site_pa: u64,
    back_pa: u64,
    family_pa: u64,
    model_pa: u64,
    stepping_pa: u64,
) -> bool {
    if site.len() < 7 || cave.len() < 26 || site[0] != 0x80 || site[1] != 0x3d || site[6] != 0x06 {
        return false;
    }
    let r1 = (family_pa as i64 - (cave_pa as i64 + 7)) as i32;
    let r2 = (model_pa as i64 - (cave_pa as i64 + 14)) as i32;
    let r3 = (stepping_pa as i64 - (cave_pa as i64 + 21)) as i32;
    let r4 = (back_pa as i64 - (cave_pa as i64 + 26)) as i32;
    let mut code = [0u8; 26];
    code[0] = 0xc6;
    code[1] = 0x05;
    code[2..6].copy_from_slice(&r1.to_le_bytes());
    code[6] = 0x06;
    code[7] = 0xc6;
    code[8] = 0x05;
    code[9..13].copy_from_slice(&r2.to_le_bytes());
    code[13] = 0x3c;
    code[14] = 0xc6;
    code[15] = 0x05;
    code[16..20].copy_from_slice(&r3.to_le_bytes());
    code[20] = 0x03;
    code[21] = 0xe9;
    code[22..26].copy_from_slice(&r4.to_le_bytes());
    cave[..26].copy_from_slice(&code);
    let to_cave = (cave_pa as i64 - (site_pa as i64 + 5)) as i32;
    site[0] = 0xe9;
    site[1..5].copy_from_slice(&to_cave.to_le_bytes());
    site[5] = 0x90;
    site[6] = 0x90;
    true
}

/// True when a marker cave refers to the framebuffer (the stride or address placeholders that
/// [`relocate_marker_cave`] fills in). Caves that only use port I/O (the CMOS trail) return false.
pub fn marker_cave_uses_fb(raw_cave: &[u8]) -> bool {
    let n = raw_cave.len();
    let mut i = 0;
    while i + 4 <= n {
        let v4 = u32::from_le_bytes([raw_cave[i], raw_cave[i + 1], raw_cave[i + 2], raw_cave[i + 3]]);
        if v4 == 0xdead_0001 || v4 & 0xffff_ff00 == 0x3322_1100 {
            return true;
        }
        if i + 8 <= n {
            let mut e = [0u8; 8];
            e.copy_from_slice(&raw_cave[i..i + 8]);
            if u64::from_le_bytes(e) & 0xffff_ffff_ffff_0000 == 0x1122_3344_5566_0000 {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Copies one early-boot marker cave blob into `out` and relocates it for the active framebuffer
/// and log buffer. Returns the length written. No allocation: it runs after `exit_boot_services`.
pub fn relocate_marker_cave(
    raw_cave: &[u8],
    fb_base: u64,
    fb_stride: u64,
    log_pa: u64,
    out: &mut [u8],
) -> Option<usize> {
    let clen = raw_cave.len();
    if clen > MARKER_CAVE_MAX || out.len() < clen {
        return None;
    }
    let buf = &mut out[..clen];
    buf.copy_from_slice(raw_cave);
    let mut i = 0;
    while i + 4 <= clen {
        let v4 = u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
        if v4 == 0xdead_0001 {
            buf[i..i + 4].copy_from_slice(&((6 * fb_stride) as u32).to_le_bytes());
            i += 4;
            continue;
        }
        if v4 & 0xffff_ff00 == 0x3322_1100 {
            let k = (v4 & 0xff) as u64;
            let v = (fb_base + (k * 10 + 4) * fb_stride * 4) as u32;
            buf[i..i + 4].copy_from_slice(&v.to_le_bytes());
            i += 4;
            continue;
        }
        if i + 8 <= clen {
            let mut e = [0u8; 8];
            e.copy_from_slice(&buf[i..i + 8]);
            let v8 = u64::from_le_bytes(e);
            if v8 & 0xffff_ffff_ffff_0000 == 0x5566_7788_99aa_0000 {
                let k = (v8 >> 8) & 0xff;
                let v = KBASE + log_pa + k;
                buf[i..i + 8].copy_from_slice(&v.to_le_bytes());
                i += 8;
                continue;
            }
            if v8 & 0xffff_ffff_ffff_0000 == 0x1122_3344_5566_0000 {
                let k = (v8 >> 8) & 0xff;
                let mode = v8 & 0xff;
                let mut v = fb_base + (k * 10 + 4) * fb_stride * 4;
                if mode == 1 {
                    v += KBASE;
                }
                buf[i..i + 8].copy_from_slice(&v.to_le_bytes());
                i += 8;
                continue;
            }
        }
        i += 1;
    }
    Some(clen)
}
