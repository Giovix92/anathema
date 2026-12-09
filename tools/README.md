# tools/

Scripts, C stubs, and helpers used to build the kext collection, stage disk/root images, run QEMU tests, and inspect Apple archives. Note that KDK download/extraction and `xkc.bin` linking have also been ported to Rust in `crates/anathema-kc` and `crates/anathema-setup`.

## Top level: kext collection & payload mount
These stay at the top of `tools/` because the Rust build reads `tools/kc-roots.txt` and another branch uses these paths.

- `kcbuild.py` — Links Intel kexts from KDK extension trees into `xkc.bin` (Rust port: `crates/anathema-kc`).
- `mkkc.sh` — Wrapper around `kcbuild.py` using `kc-roots.txt`.
- `kc-roots.txt` — Root kext bundle IDs included in `xkc.bin`.
- `kc_parity.sh` — Verifies that `anathema-kc` and `kcbuild.py` produce identical `xkc.bin` output.
- `mountpayload.sh` / `payload.plist` — Guest-side script and launchd plist that mount the payload partition.

## `xcp/`: loader stubs
- `mkxcp.sh` / `xcplink.py` — Builds and links the three flat x86_64 C stubs (`commpage_stub.c`, `commpage_enter.c`, `loadkexts.c`) into `xcp*.bin` for `anathema-xboot`.

## `images/`: disk & root image staging
- `mkdisk.sh` / `mkdisk3.sh` / `mkdisk4.sh` — Build GPT disk images (ESP + helper/payload HFS+ + APFS recovery container). `mkdisk4.sh` is the latest layout with optional helper and payload partitions.
- `mkroot.sh` / `mkfill.sh` — Populate HFS+ root images or replace `/sbin/launchd` in an image.
- `patchroot.sh` / `patchroot2.sh` — Patch the recovery root image (`patchroot2.sh` is the newer script).
- `finalize.sh` — Builds the final USB image from `/tmp/full.img`, test-boots it, and copies it to `E:`.

## `qemu/`: boot & parallel test runners
- `xrun.sh` / `xrun_usb.sh` — Build `anathema-xboot`, create a test disk, and boot in QEMU.
- `xrun_esp.sh` — Boot an ESP image (e.g. from `anathema-esp`) in QEMU on Linux or macOS and print the debug buffer/serial log.
- `rundisk.sh` / `rundisk2.sh` — Boot a full GPT disk image in QEMU (`rundisk2.sh` adds parallel-safe disk snapshots and early-exit support).
- `run_parallel.sh` — Runs multiple `rundisk2.sh` QEMU boots in parallel using shared read-only snapshots.
- `qemu_runroot_oc.ps1` / `qemu_runroot_shot.ps1` / `qemu_runroot_ui.ps1` — Windows PowerShell helpers for running QEMU with USB/UI/screenshot capture.

## `extract/`: Apple archive, KDK & DMG extraction
- `kdk_xar_extract.py` / `kdk_pbzx.py` / `kdk_cpio_extract.py` — Extract `.xar`, `pbzx`, and `cpio` payloads from Apple KDK packages.
- `pbzxcat.py` / `udif.py` / `yaaextract.py` — Unpack `pbzx` streams, uncompressed UDIF `.dmg` partitions, and Apple Archive (`YAA1`) streams.
- `ridiff_probe.py` — Decode `RIDIFF10` full-replacement patches.
- `fixlinks.py` — Fix symlinks extracted from a ramdisk `.dmg`.

## `windowserver/`: WindowServer & guest diagnostics
- `wsdiag.sh` / `com.anathema.wsdiag.plist` — Guest-side launchd daemon for bisecting WindowServer `ENOENT`.
- `diag_sample.sh` / `startws.sh` / `boot.sh` — Guest-side diagnostic and WindowServer restart helpers.
- `ws_neutralize_conclave.py` / `ws_decmpfs_patch.py` / `stick_ws_byte_patch.py` — Experimental scripts for neutralizing WindowServer's `conclave-host` entitlement in binaries or decmpfs-compressed APFS containers.
- `patcher.plist` / `hello.plist` — Launchd plists for guest-side test/patch jobs.
- `stack/` — GDB/QEMU tracing scripts and memory snapshot readers for WindowServer hangs and crashes.

## `init/`: early userspace test binaries
- `mkinit.py` / `mkinit_commpage.py` / `mkinit_console.py` — Generate minimal static `x86_64` Mach-O executables for early userspace bring-up.
