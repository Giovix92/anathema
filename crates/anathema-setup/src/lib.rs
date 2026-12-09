//! The platform-neutral parts of anathema-setup: the FAT32 writer and the files that go on the
//! stick's EFI partition. The Windows GUI (src/app.rs) and the anathema-esp dev tool use them.

pub mod fat32;
pub mod gpt;
pub mod kernel_files;
pub mod stick;
#[cfg(windows)]
pub mod disk;
#[cfg(windows)]
pub mod install;

/// The stubs anathema-xboot installs into the kernel. All three are our own code, not Apple's,
/// built by tools/xcp/mkxcp.sh. This one holds the commpage map stubs (tools/xcp/commpage_stub.c).
pub const XCP: &[u8] = include_bytes!("../assets/xcp.bin");

/// The commpage enter and fixed locator hooks (tools/xcp/commpage_enter.c), which map the commpage
/// into every user task.
pub const XCP2: &[u8] = include_bytes!("../assets/xcp2.bin");

/// Starts tmpfs and the fs compression kexts right before launchd (tools/xcp/loadkexts.c).
pub const XCP3: &[u8] = include_bytes!("../assets/xcp3.bin");

/// Early-boot progress markers (tools/mkmark.py): hooks on kernel boot functions that leave the
/// furthest point reached in CMOS, shown on the next boot as "previous boot trail: last marker N".
pub const XMARK: &[u8] = include_bytes!("../assets/xmark.bin");
