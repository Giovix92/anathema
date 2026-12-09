# Contributing to the real-hardware fork

This fork of Anathema boots macOS on real PCs with its own loader; see the [README](README.md). Everything happens on GitHub: https://github.com/Giovix92/anathema

## Ways to help
- **Test on real hardware.** Open an issue with your CPU, board or laptop model, GPU, storage, the stick's `boot.log` and a photo of where it stopped. Leave out serial numbers and MAC addresses.
- **Pick something from [TODO.md](TODO.md).** Say in an issue which one you take so nobody doubles up.
- **Report bugs** as issues, with the exact boot text and your hardware.
- Loader fixes that apply to upstream too are also welcome at https://github.com/summythq/anathema.

## Working on the code
- `crates/anathema-xboot` is the UEFI loader that starts the kernel. `tools/` has the scripts that build the kext collection, the root image and the test disks (see [tools/README.md](tools/README.md)).
- QEMU (`tools/xrun.sh`, `tools/rundisk.sh`) is fine for a first check, but a change here is only done once it has booted on a real PC. Say which machine in the pull request.
- Keep changes small and focused, one idea per pull request.
- Commit messages: short and lowercase, for example `xboot: fix tsc ratio on zen`.
- Please don't add Apple binaries or keys to the repo. The build tools fetch what they need.

## Quick start
The Rust toolchain is pinned in `rust-toolchain.toml`.

Run host unit tests (no Apple binaries or QEMU needed):
```sh
cargo test -p anathema-media
cargo test -p anathema-kc
cargo test -p anathema-xlat
cargo test -p anathema-rt --test mmu_and_memory
```

Build the native UEFI loader:
```sh
rustup target add x86_64-unknown-uefi
cargo build --release -p anathema-xboot --target x86_64-unknown-uefi
```

### Crates overview
- **Native x86_64 boot path:**
  - `anathema-xboot` — UEFI bootloader for the macOS 27 Intel kernel.
  - `anathema-kc` — Links Intel kexts from a KDK into `xkc.bin` (Rust port of `tools/kcbuild.py`).
  - `anathema-media` — Parsers and unpackers (plist, zip, IM4P/DER, LZSS, device tree, KDK).
  - `anathema-setup` — Prepares KDKs, `xkc.bin`, and the `anathema-xboot` ESP (`anathema-esp` CLI and Windows GUI).
  - `anathema-test` — Automated test, setup, QEMU boot, and report runner.
- **ARM64 translation research track (not used by the native path):**
  - `anathema-boot`, `anathema-rt`, `anathema-xlat`, `anathema-hwcheck`.

## Releases
Pushing a `v*` tag builds the loaders and host tools and opens a draft GitHub release, which a person checks and publishes. Running the Release workflow by hand only builds the artifacts.

## Licensing
Anathema is open source (see LICENSE). Some pieces we build on, such as the NullMoth NVIDIA driver, have their own licenses and stay separate add-ons with credit.
