# Anathema: real-hardware fork

A fork of [Anathema](https://github.com/summythq/anathema) that is aimed at one thing: **booting macOS on real PCs**. Every change here is tested on bare metal, not in a virtual machine.

Anathema starts Apple's real Intel macOS kernel from its own UEFI loader, with no OpenCore, then runs Apple's real x86_64 userspace on top. Upstream's work is now mostly macOS 27 in QEMU, built from an Apple silicon Mac. This fork keeps the loader and kext tooling and points them at PC hardware instead:

* **Target: a full macOS Tahoe 26 install on a PC.** Tahoe is the last macOS Apple built for Intel, so its whole userspace is native x86_64. Nothing has to be recompiled, and no Mac is needed to build it.
* **Test machine: ASUS TUF Gaming A15 FA507NU** (AMD Ryzen 7 7735HS, 8 cores / 16 threads), booted from a USB stick.

> [!WARNING]
> **Not usable yet.** It reaches Apple's recovery environment on real hardware, not a desktop. Most of the code was written with an AI (Claude Code) under human direction. It has bugs and has not been audited. Read it as a research log.

## Where it stands

<sub>Updated 2026-12-08. Kernel: macOS 27.2.1 (`xnu-13432.41.4`, 26B131). Userspace: Apple's x86_64 Tahoe recovery (BaseSystem 25G83).</sub>

| On the TUF A15 | |
| --- | :---: |
| Own UEFI loader, kext collection, launchd and Apple's daemons | ✅ |
| All 16 threads, no `cpus=1` | ✅ |
| Recovery UI (Language Chooser, main menu, Terminal) | ✅ |
| Internal keyboard (PS/2) and trackpad (I2C HID, pointer and multitouch) | ✅¹ |
| Ethernet (Realtek RTL8168): DHCP, ping, HTTPS by IP address | ✅¹ |
| DNS, so Safari | 🧪² |
| Installing Tahoe to a disk | 🚧³ |
| Booting an installed Tahoe | ❌ |
| GPU acceleration (Radeon 680M, RTX 4050) | ❌ |
| Wi-Fi (MediaTek MT7921) | ➖ |

<sub>✅ works · 🧪 fix written, not tested yet · 🚧 in progress · ❌ not yet · ➖ no macOS driver exists</sub>

¹ Third-party kexts linked into the collection: VoodooPS2Controller 2.3.7, VoodooI2C 2.9.1, RealtekRTL8111 3.0.0 (`tools/m27/mkkc-tuf.sh`). None of them are in this repo.

² `mDNSResponder` and `timed` hung from boot. The kernel's lockdown-mode setup waits for an NVRAM driver that a PC doesn't have, so every `getifaddrs` slept forever. The loader now skips that wait (the same fix as upstream's for 27.3, ported to the 26B131 kernel).

³ Apple's installer app refuses to run ("cannot be installed on this computer"; its `IA.bundle` plugin fails to load). The way around it: `anathema-media payload-stage` (on the `dev` branch) turns the installer's system payload into pieces that Recovery can read from FAT32, and Recovery writes them to an APFS volume with Apple's own `aa`.

### Next

1. Lay a full Tahoe 25G342 system onto an APFS volume from Recovery, and boot it with the same loader and kernel.
2. Get through first boot: Setup Assistant or a pre-made user, software rendering at the panel's resolution.
3. Then the hard ones: graphics acceleration, audio, battery and sleep.

## What this fork adds

In the loader (`crates/anathema-xboot`) unless noted:

* **Boot report for machines without a serial port.** `serial=` is dropped when there is no COM1. The previous run's kernel log is read back from RAM and `boot.log` is written to the stick. A timed warm reset (`\anathema\xstop`, `T<seconds>`) keeps the log of a hang that never panics.
* **AMD with more than one CPU:** a fix for a divide-by-zero in the CPU topology code.
* **USB on a PC:**
  * The Type-C host resources probe and `AppleBusPowerController` no longer wait forever for an SMC or EC.
  * `AppleUSBXHCI` transfer events go to interrupter 0.
  * The xHCI controllers are taken over from the firmware.
  * An AMD IOMMU the firmware left on is turned off.
* **DNS:** no sleep in `get_lockdown_mode_state` (see ² above).
* **Kext collection** (`anathema-kc`): reserved vtable slots are filled from the parent class, so third-party kexts link. There is also a 2 MB prelink plist reserve.
* **A Mac identity:** `\anathema\xboardid` (`board-id model`, for example `Mac-E1008331FDC96864 MacBookPro16,1`) puts the board-id on the device tree root. It also renames the system and baseboard products in a copy of the SMBIOS tables, which AppleSMBIOS reads.
* **`/chosen/boot-uuid`** from the `boot-uuid=` boot argument, so `kern.bootuuid` exists.
* **Windows tooling** (`tools/m27`):
  * `write-tuf-stick.ps1` writes the stick image.
  * `tuf-esp.ps1` swaps the loader, kext collection, boot args and identity, and copies the logs back.
  * `dump.sh` and `stuck.sh` collect diagnostics from the Recovery Terminal.
* **Tahoe without the installer app** (`anathema-media`, on the `dev` branch): `zip-ls`, `zip-member` and `payload-stage` work on the user's own `InstallAssistant.pkg`.

Two branches: `main` is what the test stick is built from, `dev` is work in progress and is merged into `main` once it has booted.

The notes, run by run: [tools/m27/tuf-recovery.md](tools/m27/tuf-recovery.md).

## How it works

```
UEFI firmware -> anathema-xboot (loader) -> macOS 27.2 Intel kernel
                     |                          |
                     |  patches + stand-ins     |  our kext collection
                     v                          v
              commpage, sandbox,          storage, USB, APFS, input,
              amfi, runtime services      Ethernet
                                                |
                                                v
                                Apple's x86_64 Tahoe userspace:
                                launchd, dyld, WindowServer, recovery
```

The loader does three things:
* It gives the kernel what a Mac's firmware normally would: a fake EFI environment and a kernel-collection header.
* It applies a short list of byte patches. Each patch checks the bytes it expects first and says why it exists.
* It installs small stand-ins for pieces that can't run on a PC: trust cache, AMFI, sandbox.

**Several of these relax macOS security checks:** signatures, entitlements, sandbox, launch constraints. `TODO.md` lists what each stand-in should become.

## Build and test

```sh
# the loader
cargo build --release -p anathema-xboot --target x86_64-unknown-uefi
# result: target/x86_64-unknown-uefi/release/anathema-xboot.efi

# host unit tests (anathema-boot can't build for the host)
cargo test --workspace --exclude anathema-boot
```

The unit tests need no Apple software. Building a bootable stick needs Apple's KDKs and recovery image, which the tools download from Apple's servers. The repo contains no Apple software.

## Hardware reports

Reports from other PCs are the most useful thing you can send. Include:
* CPU, board or laptop model, GPU and storage;
* the loader's `boot.log` from the stick;
* a photo of the screen where it stopped.

Leave out serial numbers and MAC addresses.

## Upstream

This fork tracks [summythq/anathema](https://github.com/summythq/anathema) (formerly riftaway7-code/anathema) and merges its loader fixes. Fixes made here that apply there are offered back as pull requests. The arm64 translation research track (`anathema-xlat`, `anathema-rt`, `anathema-boot`) and the macOS 27 userspace work are upstream's; see their README for those.

## Legal

This repository contains no Apple code, firmware or images. Each user downloads Apple's software from Apple. Apple licenses macOS for Apple-branded computers only; this project is research into how the platform works, and what you do with it is your responsibility.

## License

MIT, see [LICENSE](LICENSE). Copyright the Anathema contributors, including the upstream authors.
