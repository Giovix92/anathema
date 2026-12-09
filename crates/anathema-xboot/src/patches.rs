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
// xnu-13432.41.4 RELEASE_X86_64: `struct msgbuf msgbuf` (magic, size, bufx, bufr, bufc) and
// `debug_buf_base`/`debug_buf_ptr` (panic text) sit at fixed places in the kernel's __DATA, and so do the
// buffers they point to, so the next loader start can read the previous run's log out of RAM.
pub const MSGBUF_PA: u64 = 0xe8_fee8;
pub const MSG_MAGIC: u32 = 0x06_3061;
pub const DEBUG_BUF_BASE_PA: u64 = 0xe9_9b08;
// the loader points both buffers at this area instead (and reports it as part of the kernel image), away from
// the static ones that firmware reuses while it starts again. layout: 4 KB header with LOG_AREA_MAGIC, the
// msgbuf ring, then the panic buffer.
pub const LOG_AREA_PA: u64 = 0x300_0000;
pub const LOG_AREA_MAGIC: &[u8; 8] = b"ANXLOG01";
pub const LOG_RING_LEN: u64 = 0x8_0000;
pub const LOG_PANIC_LEN: u64 = 0x4000;
// kprintf text (what a serial port would show), a power-of-two ring; its byte count sits at header + 8
pub const LOG_SERIAL_LEN: u64 = 0x4_0000;
// header: magic, counters, checkpoint ring and trampolines (see report.rs), then the three text buffers
pub const LOG_HDR_LEN: u64 = 0x8000;
pub const LOG_AREA_LEN: u64 = LOG_HDR_LEN + LOG_RING_LEN + LOG_PANIC_LEN + LOG_SERIAL_LEN;
// kprintf passes PE_kputc to _doprnt with `mov PE_kputc(%rip), %rdx`; the loader makes it `lea cave(%rip), %rdx`
pub const KPUTC_SITE_PA: u64 = 0xab_6f0b;
pub const KPUTC_SITE_BYTES: [u8; 7] = [0x48, 0x8b, 0x15, 0x5e, 0x4a, 0x5a, 0x00];
pub const PE_KPUTC_PA: u64 = 0x105_b970;
// free text after the xcp2.bin stub (0xc42c40 + 747 bytes) up to the end of __TEXT at 0xc43000
pub const KPUTC_CAVE_PA: u64 = 0xc4_2f40;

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
        va: 0xffffff80003e8185,
        expect: &[0x41, 0x8b, 0x86, 0x94, 0x01, 0x00, 0x00],
        replace: &[0x41, 0x8b, 0x86, 0x90, 0x01, 0x00, 0x00],
        why: "cpu topology: logical threads per core = cores / cores (1), not cpuid logical cpus / cores (16 / 1 on zen 5)",
    },
    Patch {
        va: 0xffffff80003e81c2,
        expect: &[0x41, 0x8b, 0x86, 0xcc, 0x00, 0x00, 0x00],
        replace: &[0x41, 0x8b, 0x86, 0xc8, 0x00, 0x00, 0x00],
        why: "cpu topology: physical threads per core = cores / cores (1), or the 1-thread shared cache above divides to 0 and then by zero",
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

// always applied, before KEXTD_BUSY_PATCHES (the platform uuid patch rewrites the code around that site and
// keeps its bytes). recovered from the loader on rift's stick (2026-11-28 build), not yet in the repo.
pub const AMFI_STANDIN_PATCHES: &[Patch] = &[
    Patch {
        va: 0xffffff80008a2799,
        expect: &[0x0f, 0x84, 0x9a, 0x0c, 0x00, 0x00],
        replace: &[0x90, 0x90, 0x90, 0x90, 0x90, 0x90],
        why: "shared_region_map_and_slide_setup: map a shared cache whose file lacks the SF_RESTRICTED flag. nothing here sets SIP file flags, the root is unpacked from a tar",
    },
    Patch {
        va: 0xffffff80007b959b,
        expect: &[0x31, 0xd2, 0x40, 0xf6, 0xc6, 0x08, 0x74, 0x18, 0x8b, 0x80, 0x98, 0x04, 0x00, 0x00, 0x89, 0xc6, 0x81, 0xe6, 0xff, 0x1f, 0x00, 0x00, 0x89, 0xf2, 0x83, 0xca, 0x08, 0xa8, 0x11, 0x0f, 0x44, 0xd6],
        replace: &[0xba, 0x02, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90],
        why: "csrctl: programs are told allow-unrestricted-fs, else launchd refuses apple daemons and notifyd crashes. the kernel's own csr checks are unchanged",
    },
    Patch {
        va: 0xffffff80007df8c5,
        expect: &[0x0f, 0x83, 0x23, 0x02, 0x00, 0x00],
        replace: &[0x90, 0x90, 0x90, 0x90, 0x90, 0x90],
        why: "exec: never send the code signature upcall to taskgated, same path as when no task access port is set. with the port set every exec waits on it, including taskgated's own",
    },
    Patch {
        va: 0xffffff80007f712e,
        expect: &[0x81, 0xe2, 0x00, 0x00, 0x00, 0x20, 0x0f, 0x84, 0xf3, 0x03, 0x00, 0x00],
        replace: &[0x81, 0xe2, 0x00, 0x00, 0x00, 0x20, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90],
        why: "csops: let programs read their own entitlements. nothing marks processes CS_SIGNED without amfi, so every program was told it has none. the kernel still checks the entitlements hash against the code directory, nothing checks the signature itself",
    },
    Patch {
        va: 0xffffff8000a35b65,
        expect: &[0x48, 0x8b, 0x03, 0x48, 0x8d, 0x35, 0x86, 0x5a, 0x20, 0x00, 0x48, 0x89, 0xdf, 0x4c, 0x89, 0xfa, 0xff, 0x90, 0x68, 0x02, 0x00, 0x00, 0xc6, 0x05, 0x3e, 0xcb, 0x61, 0x00, 0x01, 0x49, 0x8b, 0x07, 0x4c, 0x89, 0xff, 0xff, 0x50, 0x28],
        replace: &[0x48, 0x8b, 0x03, 0x48, 0x8d, 0x35, 0x86, 0x5a, 0x20, 0x00, 0x48, 0x89, 0xdf, 0x4c, 0x89, 0xfa, 0xff, 0x90, 0x68, 0x02, 0x00, 0x00, 0x48, 0x8d, 0x3d, 0x73, 0x5a, 0x20, 0x00, 0x4c, 0x89, 0xfe, 0xe8, 0xa6, 0xd5, 0xfb, 0xff, 0x90],
        why: "platform uuid: publish it as soon as it is made. normally only the nvram driver publishes it, there is none here, so gethostuuid waited forever and the keychain timed out into a reboot",
    },
    Patch {
        va: 0xffffff80009d42a9,
        expect: &[0x48, 0x85, 0xc0, 0x74, 0x2c, 0x48, 0x8b, 0x03, 0x48, 0x89, 0xdf, 0x31, 0xf6, 0xff, 0x90, 0xb0, 0x05, 0x00, 0x00, 0x48, 0x8b, 0x3d, 0x4d, 0xdd, 0x70, 0x00, 0x48, 0x8b, 0x07, 0x48, 0x8b, 0x80, 0x30, 0x06, 0x00, 0x00, 0xbe, 0x01, 0x00, 0x00, 0x00, 0x48, 0x83, 0xc4, 0x08, 0x5b, 0x5d, 0xff, 0xe0, 0x48, 0x8d, 0x3d, 0x27, 0xd7, 0x25, 0x00, 0x48, 0x8d, 0x35, 0xe4, 0xd6, 0x25, 0x00, 0xba, 0xbb, 0x00, 0x00, 0x00, 0x31, 0xc0, 0xe8, 0x28, 0x01, 0x12, 0x00],
        replace: &[0x48, 0x85, 0xc0, 0x90, 0x90, 0xe8, 0x27, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90, 0xff, 0x90, 0xb0, 0x05, 0x00, 0x00, 0x48, 0x8b, 0x3d, 0x4d, 0xdd, 0x70, 0x00, 0x48, 0x8b, 0x07, 0x48, 0x8b, 0x80, 0x30, 0x06, 0x00, 0x00, 0xbe, 0x01, 0x00, 0x00, 0x00, 0x48, 0x83, 0xc4, 0x08, 0x5b, 0x5d, 0xff, 0xe0, 0x48, 0x83, 0xec, 0x08, 0x48, 0x89, 0xdf, 0xe8, 0x7a, 0x14, 0x06, 0x00, 0x48, 0x83, 0xc4, 0x08, 0x48, 0x8b, 0x03, 0x48, 0x89, 0xdf, 0x31, 0xf6, 0xc3, 0xcc],
        why: "platform uuid: make it before iokit matching starts. nothing in the kernel calls ConfigureIOKit, so the uuid was never made. the unused panic path below holds the call",
    },
    Patch {
        va: 0xffffff8000266d8a,
        expect: &[0xb8, 0x2e, 0x00, 0x00, 0x00],
        replace: &[0xb8, 0x14, 0x00, 0x00, 0x00],
        why: "mach_port_is_connection_for_service: with no sandbox message filter answer 20 (no label) not 46 (not supported), libxpc drops every service check-in on 46. the port origin check this stands for is not done",
    },
    Patch {
        va: 0xffffff80007dfe34,
        expect: &[0xe8, 0x47, 0xfd, 0x2d, 0x00],
        replace: &[0x31, 0xc0, 0x90, 0x90, 0x90],
        why: "exec: skip the sandbox jit question asked while the new process is not current yet (the real sandbox panics on that). the answer only picked which discarded entitlement lookups ran, the result is the large-file-virtual-addressing entitlement either way",
    },
    Patch {
        va: 0xffffff8000828f27,
        expect: &[0x75, 0x21],
        replace: &[0xeb, 0x21],
        why: "get_lockdown_mode_state: do not sleep until lockdown mode init is done. on x86 that init waits for the IONVRAM resource, there is no nvram driver here, so every caller (getifaddrs in mDNSResponder, so all name lookups) slept forever. the state stays 0 (off). 26B131 address of upstream 72ff462",
    },
    Patch {
        va: 0xffffff800088424f,
        expect: &[0x75, 0x39],
        replace: &[0x90, 0x90],
        why: "unprotect_dsmos_segment: map DSMOS-protected segments (loginwindow, SystemUIServer, mds) without the platform binary flag on the code signature. amfi sets that flag from the trust cache and there is neither here, so those execs failed with LOAD_FAILURE before a page was decrypted. a signature is still required",
    },
    Patch {
        va: 0xffffff80007daa02,
        expect: &[0x0f, 0x84, 0xaa, 0x01, 0x00, 0x00],
        replace: &[0x90, 0xe9, 0xaa, 0x01, 0x00, 0x00],
        why: "posix_spawn: skip the 27 kernel's check of spawnattr offset 0xac against 0x1f01. the 26 libsystem keeps psa_crash_count there, so once launchd relaunches a crashed agent for the second time (count 2) every spawn of it failed with EINVAL (xpcproxy exit 78: Dock, WallpaperAgent). nothing else in posix_spawn reads that offset",
    },
];

// always applied: StartIOKitMatching() ends with getRegistryRoot()->adjustBusy(1), a busy count the kernel
// holds until the kext daemon reports that it finished launching. on this boot that report never comes, so
// the registry root stays busy and every IOKitWaitQuiet caller without a timeout (WindowServer, bluetoothd)
// blocks forever in IOService::waitQuiet. the patch turns the tail call into adjustBusy(0).
//
// the second patch is the other half of the same handshake. IOService::initialize() creates
// gIOMatchDeferList (OSKext::iokitDaemonAvailable() is inlined as true), and every personality with
// IOMatchDefer (IOUSBHostHIDDevice, IOHIDEventDriver, ...) parks its provider there until
// iokitDaemonLaunched() -> startDeferredMatches(). that never runs, so usb keyboards and mice got no
// driver. skipping the store leaves the list NULL, and xnu then matches without deferring
// (matchDeferred = gIOMatchDeferList && ...), as on a kernel with no IOKit daemon.
pub const KEXTD_BUSY_PATCHES: &[Patch] = &[
    Patch {
        va: 0xffff_ff80_009d_42cd,
        expect: &[0xbe, 0x01, 0x00, 0x00, 0x00],
        replace: &[0xbe, 0x00, 0x00, 0x00, 0x00],
        why: "StartIOKitMatching: do not hold the registry root busy waiting for the kext daemon",
    },
    Patch {
        va: 0xffff_ff80_009f_1000,
        expect: &[0x48, 0x89, 0x1d, 0xe1, 0x0e, 0x6f, 0x00],
        replace: &[0x0f, 0x1f, 0x80, 0x00, 0x00, 0x00, 0x00],
        why: "IOService::initialize: leave gIOMatchDeferList NULL, IOMatchDefer drivers (usb hid) wait for a kext daemon that never reports",
    },
];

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

// always applied: necp drops socket traffic on interfaces it treats as management interfaces unless the
// process holds the management entitlement. with the amfi stand-in no process holds it, so every send fails with
// EHOSTUNREACH (ping, curl) and nothing reaches the NIC. necp_drop_management_level starts at 3 in __DATA;
// 0 turns the drop off, the same as `sysctl net.necp.drop_management_level=0`.
pub const NECP_PATCHES: &[Patch] = &[Patch {
    va: 0xffff_ff80_00e8_abf0,
    expect: &[0x03, 0x00, 0x00, 0x00],
    replace: &[0x00, 0x00, 0x00, 0x00],
    why: "necp_drop_management_level: 0, so programs without the management entitlement can use the network",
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

// opt-in (xargs.txt has anxcsrint=1), applied after AMFI_STANDIN_PATCHES since it rewrites its csrctl stub.
// 27's SecurityAgent accepts any caller when csr_check(CSR_ALLOW_APPLE_INTERNAL) passes, so our ad-hoc
// loginwindow gets in while SecurityAgent stays Apple-signed, which authd requires.
pub const CSR_INTERNAL_PATCHES: &[Patch] = &[Patch {
    va: 0xffff_ff80_007b_959b,
    expect: &[0xba, 0x02, 0x00, 0x00, 0x00],
    replace: &[0xba, 0x12, 0x00, 0x00, 0x00],
    why: "csrctl: programs are also told allow-apple-internal",
}];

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

/// A host resources probe in IOUSBHostFamily (Tahoe 25G342) that waits forever once it finds an ACPI EC.
pub struct WaitForeverProbe {
    pub name: &'static str,
    /// the probe's first bytes
    pub sig: &'static [u8],
    /// where its `mov rsi, -1` (no timeout) for `waitForMatchingService` sits
    pub wait_off: usize,
}
/// `mov rsi, -1`
pub const WAIT_FOREVER: [u8; 7] = [0x48, 0xc7, 0xc6, 0xff, 0xff, 0xff, 0xff];

/// Both Type-C host resources probes look for the ACPI embedded controller (PNP0C09, every laptop has one) and then
/// wait with no timeout: TypeC for AppleSMC, TypeCBPC for an IOACPIPlatformDevice named exactly "EC" (a Mac's name;
/// the TUF A15's is EC0). Neither ever comes here, so IOResources matching stops in that probe for good: apfs, hfs,
/// AppleImage4 and HID never load and the boot disk is never found ("Still waiting for root device").
pub const USB_HOST_RESOURCES_PROBES: [WaitForeverProbe; 2] = [
    WaitForeverProbe {
        name: "AppleUSBHostResourcesTypeC",
        sig: &[
            0x55, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x53, 0x48, 0x83, 0xec, 0x18, 0x48,
            0x89, 0xd3, 0x48, 0x89, 0x75, 0xc8, 0x49, 0x89, 0xff,
        ],
        wait_off: 0xac,
    },
    WaitForeverProbe {
        name: "AppleUSBHostResourcesTypeCBPC",
        sig: &[
            0x55, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x53, 0x50, 0x49, 0x89, 0xd6, 0x48,
            0x89, 0x75, 0xd0, 0x49, 0x89, 0xff,
        ],
        wait_off: 0xb5,
    },
];

/// Makes `probe` return NULL at once (`xor eax, eax; ret`), so the plain AppleUSBHostResources wins, as on a machine
/// without an EC. Returns the number of sites found; patches only a single one whose wait is where it should be.
pub fn patch_wait_forever_probe(kext_blob: &mut [u8], probe: &WaitForeverProbe) -> usize {
    let hits: Vec<usize> = kext_blob
        .windows(probe.sig.len())
        .enumerate()
        .filter(|(i, w)| {
            *w == probe.sig && kext_blob.get(i + probe.wait_off..i + probe.wait_off + WAIT_FOREVER.len()) == Some(&WAIT_FOREVER[..])
        })
        .map(|(i, _)| i)
        .collect();
    if hits.len() == 1 {
        kext_blob[hits[0]..hits[0] + 3].copy_from_slice(&[0x31, 0xc0, 0xc3]);
    }
    hits.len()
}

/// In `AppleBusPowerController::start` (Tahoe 25G342): the end of the EC search and its `je no_ec` (rel32 0x25a).
pub const BUS_POWER_EC_SIG: [u8; 26] = [
    0x4d, 0x85, 0xff, 0x74, 0x09, 0x49, 0x8b, 0x07, 0x4c, 0x89, 0xff, 0xff, 0x50, 0x28, 0x4d, 0x85, 0xe4, 0x0f, 0x84,
    0x5a, 0x02, 0x00, 0x00, 0x48, 0x8d, 0x3d,
];
/// The `je` within the signature, and its two waits with no timeout after it (for "EC", then for AppleSMC).
pub const BUS_POWER_JE_OFF: usize = 17;
pub const BUS_POWER_WAITS: [usize; 2] = [0x29, 0xf5];

/// `AppleBusPowerController::start` finds the ACPI EC (PNP0C09) and then waits with no timeout for an
/// IOACPIPlatformDevice named "EC" and for AppleSMC, from the IOResources matching thread, like the Type-C host
/// resources probes. Its `je` to the no-EC path ("no SMCEC device", start fails, as in QEMU) becomes a `jmp`.
/// Returns the number of sites found; patches only a single verified one.
pub fn patch_bus_power_no_ec(kext_blob: &mut [u8]) -> usize {
    let hits: Vec<usize> = kext_blob
        .windows(BUS_POWER_EC_SIG.len())
        .enumerate()
        .filter(|(i, w)| {
            *w == BUS_POWER_EC_SIG
                && BUS_POWER_WAITS.iter().all(|&o| {
                    let at = i + BUS_POWER_JE_OFF + o;
                    kext_blob.get(at..at + WAIT_FOREVER.len()) == Some(&WAIT_FOREVER[..])
                })
        })
        .map(|(i, _)| i)
        .collect();
    if hits.len() == 1 {
        // je rel32 (6 bytes, target = end + 0x25a) -> jmp rel32 (5 bytes, so rel32 + 1) + nop
        let je = hits[0] + BUS_POWER_JE_OFF;
        kext_blob[je..je + 6].copy_from_slice(&[0xe9, 0x5b, 0x02, 0x00, 0x00, 0x90]);
    }
    hits.len()
}

/// One byte of a kext's code, found by a signature that must occur exactly once.
pub struct ByteEdit {
    pub name: &'static str,
    pub sig: &'static [u8],
    /// the byte to change, as an offset into `sig`; the signature holds its old value
    pub off: usize,
    pub new: u8,
}

/// AppleUSBXHCI (Tahoe 25G342) points the transfer TRBs of control, bulk and interrupt requests at interrupter 1
/// (Interrupter Target, TRB dword 2 bits 31:22) and isochronous ones at interrupter 2. With a single MSI message it
/// runs every interrupter off that one vector, and Intel xHCs raise it for any interrupter. The AMD Rembrandt xHCs
/// (one MSI message, one MSI-X vector) only raise it for interrupter 0: transfer events then wait in interrupter
/// 1's ring until something lands on interrupter 0, usually the MFINDEX wrap every 2.048 s, so each USB transfer
/// takes about 2 s. These edits give those TRBs interrupter 0, as Linux and Windows do; `primaryInterrupt` handles
/// transfer events like `ioInterrupt`. Isochronous TRBs keep interrupter 2.
pub const XHCI_PRIMARY_INTERRUPTER: [ByteEdit; 6] = [
    // AppleUSBXHCIRequest::prepare, setup stage: movl $0x400008, 8(%rcx)
    ByteEdit {
        name: "setup trb",
        sig: &[
            0x48, 0x8b, 0x00, 0x49, 0x8b, 0x0f, 0x48, 0x89, 0x01, 0xc7, 0x41, 0x08, 0x08, 0x00, 0x40, 0x00, 0x49, 0x8b, 0x04,
            0x24, 0x4c, 0x89, 0xe7, 0xff, 0x90,
        ],
        off: 14,
        new: 0x00,
    },
    // zero-length normal trb: movl $0x400000, 8(%rax,%rcx), then movl $0x421, 12(%rax,%rcx)
    ByteEdit {
        name: "zero-length trb",
        sig: &[
            0x48, 0xc7, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00, 0xc7, 0x44, 0x08, 0x08, 0x00, 0x00, 0x40, 0x00, 0xc7, 0x44,
            0x08, 0x0c, 0x21, 0x04, 0x00, 0x00,
        ],
        off: 14,
        new: 0x00,
    },
    // normal trbs, last one: movl $0x400000, %ecx (or'ed with the length)
    ByteEdit {
        name: "last data trb",
        sig: &[
            0x4c, 0x89, 0xe7, 0xff, 0x90, 0x70, 0x01, 0x00, 0x00, 0xb9, 0x00, 0x00, 0x40, 0x00, 0x4c, 0x89, 0xad, 0xc0,
            0xfe, 0xff, 0xff, 0x49, 0x39, 0xc5, 0x73,
        ],
        off: 12,
        new: 0x00,
    },
    // normal trbs, the others: orl $32, %ecx; shll $17, %ecx (td size | interrupter 1 << 5, at bit 17)
    ByteEdit {
        name: "data trb",
        sig: &[
            0xb8, 0x1f, 0x00, 0x00, 0x00, 0x0f, 0x43, 0xc8, 0x83, 0xc9, 0x20, 0xc1, 0xe1, 0x11, 0x4d, 0x8d, 0x2c, 0x2f,
            0x49, 0x81, 0xc5, 0xe0, 0xfe, 0xff,
        ],
        off: 10,
        new: 0x00,
    },
    // status stage: movl $0x400000, 8(%rax,%rbx)
    ByteEdit {
        name: "status trb",
        sig: &[
            0x48, 0xc7, 0x04, 0x18, 0x00, 0x00, 0x00, 0x00, 0xc7, 0x44, 0x18, 0x08, 0x00, 0x00, 0x40, 0x00, 0x49, 0x8b,
            0x04, 0x24, 0x4c, 0x89, 0xe7, 0xff,
        ],
        off: 14,
        new: 0x00,
    },
    // AppleUSBXHCISparseRequest::prepare: movl $0x400000, %r8d (its event data and link trbs)
    ByteEdit {
        name: "sparse request",
        sig: &[
            0x48, 0xc1, 0xe7, 0x04, 0x31, 0xc9, 0x48, 0x89, 0x0c, 0x3e, 0x41, 0xb8, 0x00, 0x00, 0x40, 0x00, 0x44, 0x89,
            0x44, 0x3e, 0x08, 0xc7, 0x44, 0x3e, 0x0c, 0x20,
        ],
        off: 14,
        new: 0x00,
    },
];

/// Applies every edit or none: each signature must occur exactly once. Returns the edits applied, or the name and
/// hit count of the first one that did not match.
pub fn apply_byte_edits(kext_blob: &mut [u8], edits: &[ByteEdit]) -> Result<usize, (&'static str, usize)> {
    let mut at = Vec::with_capacity(edits.len());
    for e in edits {
        let hits: Vec<usize> = kext_blob
            .windows(e.sig.len())
            .enumerate()
            .filter(|(_, w)| *w == e.sig)
            .map(|(i, _)| i)
            .take(2)
            .collect();
        if hits.len() != 1 {
            return Err((e.name, hits.len()));
        }
        at.push(hits[0] + e.off);
    }
    for (e, i) in edits.iter().zip(at) {
        kext_blob[i] = e.new;
    }
    Ok(edits.len())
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

/// Relocates the `xcp2.bin` placeholder with `cp_store_va`.
/// A fixed-size copy of a stub blob. The install steps run after ExitBootServices, when the UEFI pool allocator
/// is gone, so they must not allocate.
#[derive(Clone, Copy)]
pub struct Blob {
    buf: [u8; 0x1000],
    len: usize,
}

impl Blob {
    fn copy_of(src: &[u8]) -> Option<Self> {
        if src.len() > 0x1000 {
            return None;
        }
        let mut buf = [0u8; 0x1000];
        buf[..src.len()].copy_from_slice(src);
        Some(Blob { buf, len: src.len() })
    }
}

impl core::ops::Deref for Blob {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::ops::DerefMut for Blob {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.buf[..self.len]
    }
}

pub fn prepare_commpage_enter_blob(blob: &[u8], cp_store_va: u64) -> Option<Blob> {
    if cp_store_va == 0 || blob.len() < 0x40 || blob.len() > 0x3c0 {
        return None;
    }
    let mut code = Blob::copy_of(blob)?;
    let ph = 0x1122_3344_5566_7788u64.to_le_bytes();
    let mut i = 0;
    while i + 8 <= code.len() {
        if code[i..i + 8] == ph {
            code[i..i + 8].copy_from_slice(&cp_store_va.to_le_bytes());
            i += 8;
        } else {
            i += 1;
        }
    }
    Some(code)
}

/// Relocates the `xcp3.bin` placeholders: the sandbox tables at `sbx_va`, and the DSMOS key schedule at `dsmos_va`
/// (0 when the ESP has no `xdsmos.bin`, so the stub registers no page hook).
pub fn prepare_loadkexts_blob(blob: &[u8], cp_store_va: u64, sbx_va: u64, dsmos_va: u64) -> Option<Blob> {
    if cp_store_va == 0 || blob.len() < 0x40 || blob.len() > 0x1000 {
        return None;
    }
    let mut buf = Blob::copy_of(blob)?;
    let marks = [(0xaabb_ccdd_eeff_1122u64, sbx_va), (0x6a09_e667_f3bc_c908u64, dsmos_va)];
    let mut i = 0;
    while i + 8 <= buf.len() {
        match marks.iter().find(|(ph, _)| buf[i..i + 8] == ph.to_le_bytes()) {
            Some(&(_, va)) => {
                buf[i..i + 8].copy_from_slice(&va.to_le_bytes());
                i += 8;
            }
            None => i += 1,
        }
    }
    Some(buf)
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

/// Relocates one early-boot marker cave blob for the active framebuffer and log buffer.
pub fn relocate_marker_cave(
    raw_cave: &[u8],
    fb_base: u64,
    fb_stride: u64,
    log_pa: u64,
) -> Option<Blob> {
    let clen = raw_cave.len();
    if clen > 160 {
        return None;
    }
    let mut buf = Blob::copy_of(raw_cave)?;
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
    Some(buf)
}

fn rel32(from_next: u64, to: u64) -> [u8; 4] {
    ((to as i64 - from_next as i64) as i32).to_le_bytes()
}

/// putc stand-in for kprintf: appends `dil` to the serial ring at `ring_pa` (count at `count_pa`, ring length a power
/// of two), then tail-calls the kernel's own PE_kputc if it is set. All addresses are physical; code runs at
/// KBASE + pa, so the rip-relative offsets are the same. Clobbers only rax, rcx, rdx (caller-saved).
pub fn build_kputc_cave(cave_pa: u64, count_pa: u64, ring_pa: u64, ring_len: u64, kputc_ptr_pa: u64) -> Vec<u8> {
    let mut c: Vec<u8> = Vec::new();
    let at = |c: &Vec<u8>, extra: usize| cave_pa + (c.len() + extra) as u64;
    c.extend([0x48, 0x8b, 0x05]); // mov rax, [rip+count]
    let r = rel32(at(&c, 4), count_pa);
    c.extend(r);
    c.extend([0x89, 0xc1]); // mov ecx, eax
    c.extend([0x81, 0xe1]); // and ecx, ring_len - 1
    c.extend(((ring_len - 1) as u32).to_le_bytes());
    c.extend([0x48, 0x8d, 0x15]); // lea rdx, [rip+ring]
    let r = rel32(at(&c, 4), ring_pa);
    c.extend(r);
    c.extend([0x40, 0x88, 0x3c, 0x0a]); // mov [rdx+rcx], dil
    c.extend([0x48, 0xff, 0xc0]); // inc rax
    c.extend([0x48, 0x89, 0x05]); // mov [rip+count], rax
    let r = rel32(at(&c, 4), count_pa);
    c.extend(r);
    c.extend([0x48, 0x8b, 0x05]); // mov rax, [rip+PE_kputc]
    let r = rel32(at(&c, 4), kputc_ptr_pa);
    c.extend(r);
    c.extend([0x48, 0x85, 0xc0, 0x74, 0x02, 0xff, 0xe0, 0xc3]); // test rax,rax; jz ret; jmp rax; ret
    c
}

/// `lea cave(%rip), %rdx` for the kprintf site, replacing `mov PE_kputc(%rip), %rdx` (both 7 bytes).
pub fn kputc_site_patch(site_pa: u64, cave_pa: u64) -> [u8; 7] {
    let r = rel32(site_pa + 7, cave_pa);
    [0x48, 0x8d, 0x15, r[0], r[1], r[2], r[3]]
}
