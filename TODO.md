# TODO

Open work, roughly in order. Pick one and say so in a GitHub issue.

## What a stick weakens
Testers should know these checks are relaxed on every boot:
- **APFS key services.** apfs no longer waits for AppleKeyStore (not in the collection) when it needs a volume key; it is told the service is missing. Encrypted volumes, such as a FileVault Data volume on an internal disk, fail to mount and stay locked instead of hanging mount_apfs and the recovery UI. Nothing is unlocked; it only means recovery cannot open them.

## Getting to the installer
- [ ] **WindowServer on real hardware.** The current blocker: launchd's `posix_spawn` of WindowServer fails with errno 2 (`ENOENT`). Suspected cause: the macOS 27 kernel running with a userspace from a different build. Not confirmed. In QEMU WindowServer now starts and stays up; those fixes have not been tried on the real PC.
- [ ] **Real Sandbox policy.** A stand-in Sandbox policy in the loader now keeps launchd's service lookups working. Loading Apple's Sandbox kext still panics ("shenanigans", `evaluate.c`): it needs the platform sandbox profile.
- [ ] **Trusted services.** launchd rejects plists with `_Conclave` (for example WindowServer) because there is no trust cache. We strip the key for now; a proper trust-cache story is better.
- [ ] **Power management.** `pmset`/powerd have nothing to talk to, so the recovery system reboots. We stub `pmset` for now.
- [ ] **Graphics.** The kext collection now includes the graphics kexts it was missing (IONDRVSupport added), and Apple's generic framebuffer driver lets WindowServer draw in QEMU. Next is the NVIDIA driver (built on NullMoth's macOS 27 driver) for real hardware.
- [x] **Kext daemon and LiveFS.** The loader no longer holds the IOKit registry root busy while waiting for the kext daemon, and the LiveFS kext (lifs) is added to the collection and loaded at boot. work_interval_ctl can now create work intervals without the PRIV_WORK_INTERVAL grant.
- [ ] **USB keyboard and mouse** (HID) in the recovery environment. In QEMU, recovery is waiting on this at its setup screen.
- [ ] **Installer app** launching on top of the above.

## Full install (no installer app)
- [ ] **First boot of a full Tahoe 26.7.3 (25G342) install on the TUF.** `tools/m27/tahoe-stage.ps1` stages the system payload and both cryptexes (`anathema-media payload-stage`, `ridiff-decode`, `fs-aa`) on a FAT32 partition; `tools/m27/tahoe-install.sh` lays them down from Recovery. Not booted on the TUF yet. In QEMU the same install logs in automatically and reaches the desktop: menu bar, Control Center, Finder and the Dock. The wallpaper stays white. cryptexd still crashes, and widget and app extensions crash twice each after login.
- [ ] **What that install weakens.** One unsealed APFS volume (no System/Data split, no signed system volume, cryptexes are plain directories under `System/Cryptexes`). Setup Assistant is skipped and user `anathema` (password `anathema`) logs in automatically, so anyone at the keyboard is an admin. The password hash is written straight into the user record because `dscl -passwd` does not work offline. Same AMFI/sandbox stand-ins as Recovery.
- [x] **SecurityAgent's caller check at login.** SecurityAgent only accepts requests from platform binaries, a flag AMFI sets, so login failed with "Unapproved caller". The AMFI signature stand-in below sets that flag, and in QEMU login works without `anxcsrint=1` (Apple-internal mode), which is no longer needed.
- [x] **Relaunching crashed agents.** The macOS 26 libsystem stores the crash count at offset 0xac of the spawn attributes. The 27 kernel checks that offset as a flags word, so launchd's second relaunch of a crashed agent failed with EINVAL forever (xpcproxy exit 78). The loader now skips that check in `posix_spawn`.
- [ ] **AMFI code-requirement stand-in.** libxpc asks AMFI (`__mac_syscall("AMFI", 0x66)`) whether a peer process satisfies a lightweight code requirement. With no AMFI policy the call fails without a result code, and libxpc aborts (Dock crashed at startup). The loader's `xcp3.bin` now registers an "AMFI" policy that answers every such query with "matches". This weakens security: every XPC peer requirement and launch-constraint check made this way passes for any process. Other AMFI calls still fail as before.
- [ ] **AMFI signature stand-in.** The same "AMFI" policy implements `vnode_check_signature`. Every signed binary gets CS_SIGNED, and a binary whose CodeDirectory has a nonzero platform field gets CS_PLATFORM_BINARY and validation category "platform". AMFI sets these after checking the signature against the trust cache or Apple's certificates. Without them, csops refuses the validation category, secinitd cannot identify app-sandboxed agents, and WallpaperAgent, NotificationCenter and others trap at launch. This weakens security: nothing checks the signature, so any binary that claims to be an Apple platform binary is treated as one.
- [ ] **Sandbox extension tokens.** secinitd gives each app-sandboxed agent a sandbox extension token for its container. It gets the token from the Sandbox policy (`__mac_syscall("Sandbox", 5)`), and libsecinit aborts the agent if the token is empty ("invalid container extension"). The Sandbox stand-in in `xcp3.bin` now writes a fixed dummy token. Nothing is enforced either way, since no real sandbox runs.
- [x] **"Is this process sandboxed?"** libxpc aborts an XPC service that asked for a sandbox when `sandbox_check(getpid(), NULL)` says no: every ExtensionKit extension (widgets, wallpapers, Control Center and System Settings modules). The Sandbox stand-in now records the unique id of each process that applies a profile (calls 0, 1, 30) and answers that question from the list. Weakens nothing further: such a process is told it is sandboxed but is not confined. A forked child of a sandboxed process is not in the list. `xcp3.bin` grew past 0x700 bytes, so the loader now puts a bigger stub in the unused plist reserve (up to 0x1000 bytes).
- [ ] **DSMOS page hook.** loginwindow, SystemUIServer and mds have DSMOS-protected (Blowfish-encrypted) code pages. A Mac decrypts them in the kernel with a key from the SMC; with `\anathema\xdsmos.bin` on the ESP (`tools/m27/dsmos.py tables`) the loader's `xcp3.bin` registers a hook that does the same. It decrypts any protected page for any process, as on a Mac. The kernel only maps protected segments for platform binaries, a flag AMFI sets from the trust cache, so the loader also patches that check out (`unprotect_dsmos_segment`): any signed binary may now use DSMOS protection. Without the file the hook is not registered and those three programs fail. Seen working in QEMU: loginwindow and mds run from Apple's unmodified files. `anathema-setup` does not write the file yet.

## Platform
- [ ] **AMD multi-core.** Update 2026-12-01: in QEMU (WHPX, EPYC-Rome, `-smp 4`) dropping `cpus=1` already works with the current patches: cpus 1 to 3 start and the boot reaches the Language Chooser. Each core shows up as its own package; real topology and the Ryzen are still open. Before: In QEMU the kernel divides by zero while sizing the CPU topology on the EPYC model. The AMD patches avoid it by reporting one core and one thread (`cpus=1`, MSR 0x35 and two topology patches), so real Ryzen runs on one core too. See `docs/notes/amd-patches-review-ee87577.md`.
- [ ] **Real hardware.** First tests on an AMD Ryzen PC: the kernel and launchd boot, WindowServer doesn't (see above). More boards, NVMe and USB wanted, with notes in `hardware-support`.
- [ ] **AMFI.** The AMFI stand-in returns 0 everywhere; a more faithful stub or the real thing would help.
- [ ] **NVRAM and EFI runtime.** Proper runtime services instead of the stub table.
- [ ] **Wi-Fi, audio, Bluetooth.** Not started.

## Tooling
- [x] Rust port of `tools/kcbuild.py` (`crates/anathema-kc`).
- [x] An installer/setup tool (`crates/anathema-setup`) that downloads KDKs, links `xkc.bin`, and writes the `anathema-xboot` ESP on Windows (full root/payload image staging stays in `tools/`).
- [x] Unit tests for the `anathema-xboot` loader (`crates/anathema-xboot`).
- [x] Faster test loop: parallel emulator runs, disk snapshots.

## Good first issues
- [x] **GitHub Actions CI.** Added `.github/workflows/ci.yml` building `anathema-xboot`/`anathema-boot` for UEFI and running host unit/integration tests on Linux, macOS, and Windows.
- [x] **Fix `anathema-setup` Windows debug/test builds.** `crates/anathema-setup/build.rs` now falls back to the placeholder loader when `ANATHEMA_EFI` is unset in debug/test builds (release still requires it).
- [x] **Clean up Cargo & clippy warnings.** Removed the ignored `[profile.release]` in `crates/anathema-setup/Cargo.toml`, fixed the `unreachable pattern` in `anathema-xlat`, and fixed `f32` fallback warnings in `anathema-setup`.
- [x] **Triage `tools/` scripts.** Added `tools/README.md` summarizing the scripts by role (obsolete script archival/removal is still open).
- [x] **Expand `CONTRIBUTING.md`.** Added a quick-start guide covering Rust toolchain setup, running unit tests, building `anathema-xboot`, and a crate overview.
- [ ] **Port remaining `tools/` staging scripts to `anathema-setup`.** `crates/anathema-setup/src/gpt.rs` and `anathema-esp --gpt-out` now handle GPT disk image assembly (porting `tools/images/mkdisk*.sh`). Root/payload image staging (`mkroot.sh`, `patchroot*.sh`) is still open.
- [x] **Hardware summary for `#hardware-support`.** Added `anathema-test hwinfo` to output a copy-pasteable Markdown summary of host CPU, board, memory, GPUs, storage, and USB controllers (`anathema-hwcheck` is for the ARM64 translator).
- [x] **Unit tests for pure-Rust crates.** Added unit tests for `anathema-setup` (`stick.rs`, `gpt.rs`) and `anathema-test` (`hwinfo.rs`), complementing existing suites in `anathema-kc`, `anathema-media`, and `anathema-xlat`.
