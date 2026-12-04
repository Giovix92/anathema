<p align="center">
  <img src=".github/assets/anathema-banner.png" alt="Anathema" width="100%">
</p>

<p align="center">
  <a href="https://github.com/riftaway7-code/anathema/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/riftaway7-code/anathema?style=for-the-badge&logo=github&labelColor=000000&color=d11a20"></a>
  <a href="https://github.com/riftaway7-code/anathema/forks"><img alt="Forks" src="https://img.shields.io/github/forks/riftaway7-code/anathema?style=for-the-badge&logo=github&labelColor=000000&color=d11a20"></a>
  <a href="https://discord.gg/ZSQxYC8RT7"><img alt="Discord" src="https://img.shields.io/badge/discord-join-d11a20?style=for-the-badge&logo=discord&logoColor=white&labelColor=000000"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/rust-UEFI-d11a20?style=for-the-badge&logo=rust&logoColor=white&labelColor=000000">
  <img alt="macOS 27.2" src="https://img.shields.io/badge/macOS-27.2-d11a20?style=for-the-badge&logo=apple&logoColor=white&labelColor=000000">
</p>

<p align="center">
  <a href="#this-fork-real-hardware-asus-tuf-a15"><b>TUF A15</b></a> ·
  <a href="#where-it-stands"><b>Status</b></a> ·
  <a href="#how-it-works"><b>How it works</b></a> ·
  <a href="#build-and-test"><b>Build</b></a> ·
  <a href="FAQ.md"><b>FAQ</b></a> ·
  <a href="TODO.md"><b>TODO</b></a> ·
  <a href="CONTRIBUTING.md"><b>Contributing</b></a> ·
  <a href="https://github.com/riftaway7-code/anathema-ideas"><b>Ideas</b></a>
</p>

---

# riftaway7-code here, yes, i am still the owner and developer of Anathema, I have just moved the repository to @thecatthatflies' company and org.

Anathema boots **macOS 27** on a regular PC with **our own boot loader**. No OpenCore. It starts Apple's real Intel macOS 27 kernel from a UEFI loader, loads the kexts it needs, and brings up Apple's real userspace on top.

The native path runs Apple's Intel (x86_64) kernel and userspace directly. **It does not translate or emulate ARM.** The arm64 translator (`anathema-xlat`) and virtual machine (`anathema-rt`) in this repo belong to a separate, older [research track](#research-track-arm64-translation-the-original-approach) and are not used to boot.

<p align="center">
  <img src=".github/assets/recovery-language.png" alt="Apple recovery Language Chooser running on Anathema" width="760">
  <br>
  <sub>Apple's recovery Language Chooser, drawn by the real WindowServer on Anathema (QEMU on a Ryzen PC).</sub>
</p>

> [!WARNING]
> **This is fully vibe coded.** Every line was written by an AI (Claude Code) under human direction. It has bugs, it has not been audited, and a lot of it was found by trial and error against a real macOS kernel. Read it as a research log that happens to work.

## This fork: real hardware (ASUS TUF A15)

<sub>Updated 2026-12-04. This fork's `main` is the `m27-tuf` branch: upstream's `main` and `m27-userspace` plus the work below. Fixes go upstream as separate pull requests; everything from "Where it stands" on is upstream's text.</sub>

Apple's x86_64 Tahoe recovery (BaseSystem 25G83) runs on the macOS 27.2 kernel on an **ASUS TUF Gaming A15 FA507NU** (Ryzen 7 7735HS, 8 cores / 16 threads), booted from a USB stick with our loader. No QEMU.

| On the TUF A15 | |
| --- | :---: |
| Own UEFI loader, kext collection, launchd and Apple's daemons | ✅ |
| All 16 threads, no `cpus=1` | ✅ |
| Recovery UI (Language Chooser, main menu) | ✅ |
| Internal keyboard (PS/2) and trackpad (I2C HID, pointer and multitouch) | ✅¹ |
| Ethernet (Realtek RTL8168): DHCP, ping, HTTPS by IP address | ✅¹ |
| DNS, so Safari | ❌ |
| Installer | ❌ |
| GPU acceleration | ❌ |
| Wi-Fi (MediaTek MT7921) | ➖ |

<sub>✅ works · ❌ not yet · ➖ no macOS driver exists · ¹ third-party kexts linked into the collection: VoodooPS2Controller 2.3.7, VoodooI2C 2.9.1, RealtekRTL8111 3.0.0 (`tools/m27/mkkc-tuf.sh`)</sub>

What this fork adds, in the loader unless noted:

* **Boot report for machines without a serial port**: `serial=` is dropped when there is no COM1, the previous run's kernel log is read back from RAM, `boot.log` is written to the stick, and a timed warm reset (`\anathema\xstop`, `T<seconds>`) keeps the log of a hang that never panics. Upstream PRs #26 and #27.
* **AMD with more than one CPU**: the topology divide-by-zero fix from upstream PR #25.
* **USB on a PC**: the Type-C host resources probe and `AppleBusPowerController` no longer wait forever for an SMC or EC, `AppleUSBXHCI` transfer events go to interrupter 0, the xHCI controllers are taken from the firmware and an AMD IOMMU the firmware left on is turned off.
* **Kext collection** (`anathema-kc`): reserved vtable slots filled from the parent class (upstream PR #35) and a 2 MB prelink plist reserve.
* **A Mac identity for the installer**: `\anathema\xboardid` (`board-id model`, e.g. `Mac-E1008331FDC96864 MacBookPro16,1`) puts the board-id on the device tree root and renames the system and baseboard products in a copy of the SMBIOS tables, which AppleSMBIOS reads.
* **`/chosen/boot-uuid`** from the `boot-uuid=` boot argument (from upstream's `m27-userspace`), so `kern.bootuuid` exists.
* **Tools for the stick on Windows** (`tools/m27`): `write-tuf-stick.ps1` writes the image, `tuf-esp.ps1` swaps the loader, kext collection, boot args and identity and copies the logs back, and `dump.sh` and `stuck.sh` collect diagnostics from the Recovery Terminal.

Open on the TUF:

* The installer says "macOS Tahoe cannot be installed on this computer" even with a supported Mac identity (`hw.model` reads MacBookPro16,1). It is not the board check: the launcher cannot load its `IA.bundle` plugin, and the reason goes to a log that nothing collects in this recovery.
* `mDNSResponder` and `timed` hang in an uninterruptible wait from boot, so name lookups fail (the router itself answers DNS) and Safari opens nothing.
* A 30 s IORTC wait and an 8 s ACPI stall slow the boot; the clock is read as UTC while Windows keeps local time.

The notes, run by run: [tools/m27/tuf-recovery.md](tools/m27/tuf-recovery.md).

## Where it stands

<sub>Updated 2026-11-29.</sub>

Most of what follows was tested in QEMU (UEFI, USB stick, SATA and NVMe disks). In QEMU, **WindowServer now starts and stays up**, and the recovery environment gets as far as its "connect a keyboard or mouse" setup screen. First tests on a real PC (AMD Ryzen) have started: there the kernel boots and launchd and most daemons start, but WindowServer did not. The new fixes have not been tried there, so **there is no installer screen on real hardware yet**.

| | QEMU | Real PC (Ryzen 5 5500) |
| --- | :---: | :---: |
| Own UEFI loader starts the macOS 27.2 kernel | ✅ | ✅ |
| Our kext collection (storage, USB, APFS, ...) | ✅ | ✅ |
| launchd, dyld and most of Apple's daemons | ✅ | ✅ |
| Apple's recovery environment | ✅ | 🟡 |
| WindowServer | ✅ | ❌ |
| Setup screen ("connect a keyboard or mouse") | ✅ | ❌ |
| Keyboard and mouse in recovery | ✅¹ | ❌ |
| Recovery main menu | ✅¹ | ❌ |
| Installer | ✅¹ | ❌ |
| Ethernet (QEMU `virtio-net`) | ✅³ | ❌ |
| Audio (QEMU `virtio-sound`) | ✅⁴ | ❌ |
| Sleep | ❌ | ❌ |
| GPU acceleration | ❌⁵ | ❌ |
| Wi-Fi, Bluetooth | ➖⁵ | ❌ |
| AMD multi-core | ✅² | ❌ |

<sub>✅ works · 🟡 partly · ❌ not yet · ➖ not possible there · ¹ needs boot-arg `dk=0x8001` (DriverKit HID) and the QEMU setup in [docs/notes-windowserver.md](docs/notes-windowserver.md), updates 22 to 24</sub>

² 4 cores (`-smp 4`, EPYC-Rome) reach the Language Chooser once boot-arg `cpus=1` is removed. The kernel sees each core as its own package, which works but is not the real topology. Not tried on the Ryzen yet.

³ Apple's `AppleVirtIO` driver. Needed a loader patch: NECP dropped all traffic from programs without a network entitlement, and with our AMFI stand-in no program has one. Ping, HTTP and a TLS handshake with Apple's servers work from the recovery shell (address set by hand; DHCP not yet). [docs/notes-qemu-devices.md](docs/notes-qemu-devices.md)

⁴ Apple's `AppleVirtIOSound` kext and CoreAudio plug-in. Tested on the macOS 27 userspace (no display yet): it shows up as "Apple Virtual Sound Device" and `afplay` plays through it. Not in the Tahoe recovery.

⁵ Not possible in QEMU: it has no Wi-Fi device and no Bluetooth controller to emulate, and none of its graphics devices has a macOS GPU driver.

> [!WARNING]
> **Anathema is still in development.** Do not expect it to work.

> [!NOTE]
> Reaching that setup screen takes more than what is on `main`: the `lifs` kext from the `xboot-kextd-busy` branch (not merged yet), a QEMU-only workaround that unloads `bluetoothd`, and one WindowServer restart from a diagnostic script. These runs also used a loader built from a newer, uncommitted tree; a loader built from `main` alone has not completed this boot.

### Open blockers

* **WindowServer does not start on real hardware.** launchd's `posix_spawn` of WindowServer fails with errno 2 (`ENOENT`). The suspected cause is a mismatch: the macOS 27 kernel running with a userspace from a different build. This is not confirmed, and the QEMU fixes have not been tried on that PC.
* **Keyboard and mouse need extra setup.** In QEMU they work with boot-arg `dk=0x8001` and reach the recovery main menu; not tried on real hardware yet.

### Working

* 🥾 **Own UEFI loader** (`crates/anathema-xboot`) starts the macOS 27.2 Intel kernel (`xnu-13432.41.4`, build 26B131) from a USB stick: memory map, device tree, boot args, patches, and the UEFI framebuffer for on-screen boot text.
* 🧩 **Kext collection built by us** (`tools/kcbuild.py` and `crates/anathema-kc`): links Apple's Intel kexts from the Tahoe and macOS 27 KDKs into one block the kernel loads. Storage (AHCI, NVMe, USB mass storage), USB, ACPI, APFS/HFS+, tmpfs and filesystem compression.
* 🍎 **Real userspace**: Apple's launchd, syslogd, bash, dyld and the real dyld shared cache run on the kernel. The commpage is mapped by a loader hook, and a stand-in Sandbox policy keeps launchd's service lookups working.
* 🛟 **Apple's recovery environment** (the x86_64 BaseSystem, APFS) boots and stays up.
* 🖥️ **WindowServer in QEMU** starts and stays up, with two loader patches and Apple's generic framebuffer driver (`IONDRVSupport`) in the kext collection.
* 🧠 **CPUs**: Intel (Haswell to Cascade Lake in QEMU) and AMD (the loader detects it and patches CPU identification and timing; 4 cores in QEMU without `cpus=1`, one core on the real PC for now).
* 💾 A `tools/` kit to build a GPT USB image: ESP with the loader, kernel and kexts, plus a root partition.

### In progress

* **macOS 27 userspace (not just the kernel).** Apple ships no Intel macOS 27, so this root is assembled from the x86_64 libraries macOS 27 carries for Rosetta, with Tahoe builds filling in the Apple-silicon-only programs. In QEMU it boots on 4 cores; WindowServer and loginwindow run, and network and sound work. Our software display driver loads, but nothing is drawn yet: loginwindow cannot read the display state and opens no window. Work is on the `m27-userspace` and `m27-rift-pc` branches.
* **Graphics and the installer window.** The NVIDIA GPU driver by NullMoth (RTX 20/30/40/50, separate noncommercial license) is being wired in; WindowServer and the installer need it on real hardware.
* **USB keyboard and mouse** in the recovery environment: working in QEMU with boot-arg `dk=0x8001`, not tried on real hardware yet.
* **Real hardware tests** (`crates/anathema-setup` builds the `anathema-xboot` USB stick ESP on Windows).

## How it works

```
UEFI firmware -> anathema-xboot (loader) -> macOS 27 Intel kernel
                     |                          |
                     |  patches + stand-ins     |  our kext collection
                     v                          v
              commpage, sandbox,          storage, USB, APFS, ...
              amfi, runtime services            |
                                                v
                                   Apple's launchd, dyld, recovery
```

The loader gives the kernel what a Mac's firmware normally would (a fake EFI environment and kernel-collection header), applies a short list of byte patches for things the Intel kernel expects from Apple hardware, and adds small stand-ins in code space for pieces we can't run (trust cache, AMFI, sandbox). `TODO.md` lists what each stand-in should become.

## Build and test

```sh
# the loader (also builds on Apple silicon Macs)
cargo build --release -p anathema-xboot --target x86_64-unknown-uefi
# result: target/x86_64-unknown-uefi/release/anathema-xboot.efi

# host unit tests; anathema-boot can't build for the host, so leave it out
cargo test --workspace --exclude anathema-boot
```

The unit tests need no Apple software. A few tests that need a real KDK or the network are marked `#[ignore]`.

## Try it / help

* 🔌 Test on real hardware and report in the Discord `hardware-support` channel.
* 🛠️ Pick a task from [TODO.md](TODO.md) and say so in `dev-talk`.
* 📦 The repo contains no Apple software: the tools download what they need.

Issues and patches are welcome, and outside review especially. If you find a bug, an issue with the file and line and a short explanation is already a big help. For anything larger, open an issue first so work doesn't overlap. New tests are always welcome, especially for parsers and the instruction decoder.

<p align="center">
  <a href="https://discord.gg/ZSQxYC8RT7"><img alt="Join the Discord" src="https://img.shields.io/badge/join%20the%20discord-d11a20?style=for-the-badge&logo=discord&logoColor=white"></a>
</p>

---

## Research track: arm64 translation (the original approach)

Anathema started as an attempt to boot the *arm64* macOS 27 VM kernel on an x86-64 PC by translating arm64 to x86-64. That work (the crates below) is kept as a research track; the native Intel path above is what's moving fast.

<details>
<summary><b>What it is</b></summary>

<br>

Anathema targets the **VirtualMac2,1 (`vma2macosap`)** build of macOS 27.2. That is the kernel Apple ships for macOS virtual machines. It has no SPTM and no TXM, runs on a fairly plain virtual platform (GICv3, PL011 UART, PL031 RTC, virtio PCIe devices) and is the easiest arm64 macOS to bring up without Apple silicon.

The pieces:

| crate | what it does |
| --- | --- |
| `anathema-xlat` | AArch64 to x86-64 translator. Decoder, x86 emitter, block translator and runner. `no_std`. Fuzzed instruction by instruction against `qemu-user` as an oracle. |
| `anathema-rt` | The runtime: a virtual arm64 machine built around the translator, plus the `rt-boot` test harness and a `no_std` `Vm` library. |
| `anathema-boot` | A UEFI application: boot menu, hardware report, readiness check, bring-up test, and a "Boot macOS" entry that runs the runtime inside the loader. |
| `anathema-media` | IPSW tooling: update feed and ranged download, zip, plist, IM4P, AEA decryption, APFS reader, dyld shared cache reader. |
| `anathema-setup` | Windows installer that prepares the USB stick (targets `anathema-xboot` ESP). |

</details>

<details>
<summary><b>The translator</b> (<code>anathema-xlat</code>)</summary>

<br>

* Decodes arm64 (integer, FP, a large part of NEON, atomics, exclusives, crypto) and emits x86-64.
* On the macOS kernel's `__TEXT_EXEC` the output measured about 9.7 bytes of x86 per arm instruction, and translation ran at roughly 106 to 128 ns per instruction in our benchmark. These are our numbers on our machine, nothing more.
* Every translated instruction is checked against `qemu-user` with random state (`rt-boot fbcheck`). Several real bugs were found this way (SHA-256/512 schedule mistakes, flag handling around indirect branches, and others).
* The runtime uses the "exit" memory model: every load and store leaves translated code and goes through a software MMU. That is simple and correct and also slow. Faster memory models are future work.

</details>

<details>
<summary><b>The runtime</b> (<code>anathema-rt</code>)</summary>

<br>

A virtual machine around the translator:

* software MMU with a 16K granule walker, TLB, permission and access-flag faults, AT/PAR_EL1, DC ZVA
* EL0 and EL1, exception entry and `eret`, `svc`, SP_EL0/SP_EL1 banking, PAN, exclusive monitor
* GICv3 (distributor, redistributor, ICC system registers, MSI frame) and the ARM generic timer, with Apple style FIQ timer delivery
* PL011 UART (the kernel's verbose boot log comes out here), framebuffer
* PCIe host (ECAM) with a virtio-blk device, MSI-X into the GIC
* the Apple AES engine (key, IV and data commands over the FIFO, real AES with DMA)
* NVRAM image, boot_args and device tree builder, Mach-O loader with chained fixups, RAM disk hand-off
* hand-written NEON/crypto fallbacks for instructions the translator does not cover yet, all verified against qemu

`rt-boot` is the Linux harness. It has a lot of env-var debug knobs (`RT_HIST`, `RT_EXC`, `RT_RDWATCH`, `RT_WSEARCH`, ...). They are documented only by the code.

</details>

<details>
<summary><b>The loader</b> (<code>anathema-boot</code>)</summary>

<br>

* UEFI application for a USB stick.
* Hardware report and readiness check (ACPI, PCI, CPU features, display).
* Bring-up test: own GDT, IDT, paging, APIC, SMP (all cores), AMD-Vi takeover, read-only NVMe and GPT reader. This ran on a real Ryzen 5 5500.
* **Boot macOS** entry: loads the kernel and device tree from the ESP, reads the RAM disk from an exFAT data partition with a built-in read-only exFAT reader, runs the runtime and blits the guest framebuffer to the screen with the kernel log underneath.

</details>

<details>
<summary><b>Status of the arm64 research track</b></summary>

<br>

What works, measured:

* The vma2 kernel (`xnu-13432.41.4`, `RELEASE_ARM64_VMAPPLE`) boots under the translator in the Linux harness, through early boot, the FIPS self test, NVRAM, IOKit startup, PCI enumeration, the AES accelerator, AMFI and the sandbox policies.
* The kernel finds our virtio disk, and the restore RAM disk (`141-12288-175.dmg` from the IPSW) is recognised as the boot device. APFS mounts it as the root filesystem.
* The kernel then tries to run `/sbin/launchd` as PID 1.

Where it stops:

* `exec` of `/sbin/launchd` fails with `errno 8` (exec format error) and the kernel panics. The binary is present and valid in the image, so the suspect is how the kernel reads it back, not the file. This is the current work item.
* So no user-mode code has run yet. All the arm64 that has run so far is kernel code.

What does not work or does not exist yet:

* **Graphics.** macOS VMs use Apple's paravirtualized GPU. Its guest protocol is private to Apple's host framework. The kernel talks to it through a command ring and waits for answers we cannot give. For now the device is removed from the device tree and the kernel runs headless. There is no desktop and no installer UI, and getting one would need an equivalent of Apple's host-side renderer, which is a very large project.
* **Speed.** All memory access is interpreted. The harness takes minutes to reach the point above. Real performance work is still ahead.
* One CPU only. No networking, USB, audio, or sound.
* The "Boot macOS" loader path has only been exercised under QEMU/OVMF, not on a real PC yet.

</details>

<details>
<summary><b>Building and testing the research track</b></summary>

<br>

```sh
# harness (Linux)
cargo build --release -p anathema-rt
# fuzz the arm64 emulation against qemu-user (needs qemu-aarch64 and cross libs)
./target/release/rt-boot fbcheck 2000

# UEFI loader
rustup target add x86_64-unknown-uefi
cargo build --release -p anathema-boot --target x86_64-unknown-uefi
# result: target/x86_64-unknown-uefi/release/anathema-boot.efi
```

The toolchain is pinned in `rust-toolchain.toml`.

Unit tests run on any host, including Apple silicon Macs. They need no Apple software, no QEMU and no network:

```sh
cargo test -p anathema-media                   # IPSW parsers: plist, zip, IM4P/DER, LZSS, device tree
cargo test -p anathema-xlat                    # arm64 decoder and x86-64 emitter (the QEMU diff test is skipped off x86-64 Linux)
cargo test -p anathema-rt --test mmu_and_memory   # software MMU, guest loads/stores, device tree builder
```

The parser tests feed each parser corrupt input as well as good input. A bad file must give an error, never a panic.

Tests marked `#[ignore = "known bug: ..."]` describe a bug that is known and not fixed yet. `cargo test -- --ignored` runs them, and they should fail until the bug is fixed. Remove the `ignore` in the same change as the fix.

Two kinds of check need more:

* `cargo test -p anathema-xlat --test diff` (built only on x86-64 Linux) and `rt-boot fbcheck` run translated code and compare it with `qemu-aarch64`. They need an x86-64 Linux host with `qemu-aarch64` and `aarch64-linux-gnu-objdump` installed.
* The boot path itself (the harness reaching `launchd`) needs your own IPSW, see below.

</details>

<details>
<summary><b>Checking the translator against real arm64 hardware</b></summary>

<br>

QEMU is a good oracle, but it is still an emulator. `anathema-hwcheck` uses a real Apple silicon CPU instead. It generates random programs with the same generator as the QEMU diff tests, runs each one directly on the Mac's CPU, and saves inputs and outputs to a corpus file. The same programs are then replayed through the translator on x86-64 Linux, and every difference is printed.

On an Apple silicon Mac:

```sh
cargo run --release -p anathema-hwcheck -- selftest                       # checks the recording harness itself
cargo run --release -p anathema-hwcheck -- record --cases 5000 --out hw-corpus.bin
cargo run --release -p anathema-hwcheck -- info hw-corpus.bin             # counts, and instructions the CPU refused
```

Copy `hw-corpus.bin` to an x86-64 Linux machine, then:

```sh
cargo run --release -p anathema-hwcheck -- replay hw-corpus.bin --model identity
```

`record --fp-specials` seeds the vector registers with ±0, ±infinity and quiet and signalling NaNs, which the stock generator never produces. `--model` can be `identity`, `kernel` (the runtime's register pinning), `biased` or `checked`. `--strict` also counts differences that are only in NaN payloads or signs, which the default comparison hides.

A case the CPU rejected with SIGILL but the translator ran anyway means the decoder accepts an encoding that real hardware treats as undefined. Those are reported too. Corpora aren't committed (`hw-corpus*.bin` is gitignored). Recording 5000 cases takes well under a second.

</details>

<details>
<summary><b>Running the harness</b></summary>

<br>

The repo contains no Apple software. You need a macOS 27 IPSW that you obtained yourself and you need to extract from it:

* `kernelcache.release.vma2` (an IM4P holding a Mach-O)
* `DeviceTree.vma2macosap` (an IM4P)
* the restore RAM disk (`141-12288-175.dmg`, an IM4P holding a raw APFS container)

`anathema-media` can read the IPSW and unwrap IM4P files. Then:

```sh
RT_VIDEO=1 RT_RAMDISK=ramdisk.bin RT_BOOTARGS="-v serial=3 debug=0x14e rd=md0" \
  rt-boot kc-vm.macho dt-vm.bin
```

The kernel log appears on stdout. The preparation steps are rougher than they should be and the docs are thin. Issues and patches welcome.

</details>

---

## Legal

Anathema contains no Apple code, firmware or images. macOS is licensed by Apple for use on Apple branded hardware. This repository is research into how the platform works. What you do with it is your responsibility.

## Credits and license

MIT, see `LICENSE`. QEMU's vmapple machine was the reference for what the platform looks like. The AES device model in `crates/anathema-rt/src/aesdev.rs` is our own implementation of that device's behaviour, not a copy of QEMU's code. Stela is a separate project and was looked at only for ideas. Anathema is not a fork of it.

<p align="center">
  <img src=".github/assets/emblem.png" alt="" width="96">
</p>

<p align="center">
  <a href="https://star-history.com/#riftaway7-code/anathema&Date">
    <img alt="Star history" src="https://api.star-history.com/svg?repos=riftaway7-code/anathema&type=Date&theme=dark" width="600">
  </a>
</p>
