# QEMU devices: network, sound, sleep (2026-12-02)

Status of the "GPU acceleration, Wi-Fi, audio, Bluetooth, sleep" row in QEMU (WHPX on the Ryzen 5 5500 PC,
QEMU 11.1, `-cpu EPYC-Rome -smp 4`). Everything here uses Apple's own drivers from the KDKs.

## Ethernet: works (virtio-net)

- Device: `-netdev user,id=n0 -device virtio-net-pci,netdev=n0`.
- Driver: `com.apple.driver.AppleVirtIO` (x86_64 build in the KDK, it has a PCI transport for vendor 0x1af4 and
  `AppleVirtIONetwork`). It attaches, `en0` gets QEMU's MAC and link.
- vmxnet3 (`AppleVmxnet3Ethernet`) also attaches and had the same problem as below. QEMU's `usb-net` comes up as
  RNDIS, which macOS has no driver for.
- **The blocker was NECP, not the driver.** Every send failed with `EHOSTUNREACH` before `ip_output` ran (no ARP
  for the gateway, `0 packet sent from this host`), even with a static ARP entry and with the netagent off.
  `necp_drop_management_level` is 3 and NECP drops traffic from processes without the network management
  entitlement; with the AMFI stand-in no process has any entitlement. `sysctl net.necp.drop_management_level=0`
  fixes it at once.
- Loader patch (always applied): `_necp_drop_management_level` at `0xffffff8000e8abf0` (`__DATA,__data`, initial
  value 3) is set to 0. Added to `ALWAYS_PATCHES` in the loader tree the sticks are built from
  (`~/anathema-work/kextd-src`, same source that built `stick_dk.img`'s BOOTX64.EFI byte for byte) and to
  `NECP_PATCHES` in this repo's `patches.rs`.
- Result in the Tahoe recovery on the 27 kernel, address set by hand (`ifconfig en0 10.0.2.15/24`, default route
  10.0.2.2): ping 0% loss, HTTP to 17.253.144.10 answers, a TLS handshake to Apple completes. `ipconfig set en0
  DHCP` hangs in recovery (its IPConfiguration agent never answers), so DHCP is not shown yet.

## Audio: works (virtio-sound)

- Device: `-audiodev ...,id=snd0 -device virtio-sound-pci,audiodev=snd0`.
- Kernel side: `AppleVirtIOSound` (same kext). User side: `/System/Library/Audio/Plug-Ins/HAL/AppleVirtIOSound.driver`
  (x86_64 in the macOS 27 root).
- On the macOS 27 userspace root (headless, display still blocked, see tools/m27/HANDOFF.md on the m27-userspace
  branch): `system_profiler SPAudioDataType` lists "Apple Virtual Sound Device" as default input and output,
  2 ch 48 kHz; `afplay /System/Library/Sounds/Glass.aiff` plays and QEMU's wav backend records it (peak 6451),
  followed by louder audio (peak about 24800).
- USB audio (`usb-audio`): the device enumerates but `AppleUSBAudio` does not attach.
- The Tahoe recovery has `coreaudiod` but no `afplay`; with the HAL plug-in copied in and 27's `afplay`, playback
  hangs. Not pursued: the recovery is not where people play audio.

## Sleep: not yet

- With `-global ICH9-LPC.disable_s3=0` the kernel reports `ACPI: sleep states S3 S4 S5`.
- Recovery: `pmset sleepnow` does nothing (`PMRD: Sleep failure code 0xffffffff`).
- macOS 27 root: `pmset sleepnow` returns `0xe00002e2` (kIOReturnNotPermitted) from the root domain, also after loginwindow runs. The root domain reports `IOSleepSupported = Yes`. Setting "System Boot Complete" on it from JavaScript for Automation (`osascript -l JavaScript`, IOKit through the ObjC bridge) returns the same error, also from an osascript copy ad-hoc signed with `com.apple.private.iokit.rootdomain-set-property` (the entitlement the kernel checks for that). So the refusal is not the entitlement; still open. Next: find
  which of IOPMrootDomain's sleep-disable reasons is set (`pmset -g sysload`, `ioreg -p IOPower`, the rootDomain
  properties `SleepDisabled` / `System Capabilities`).

## Not possible in QEMU

- **Wi-Fi**: QEMU has no Wi-Fi device to emulate.
- **Bluetooth**: no emulated controller; only USB passthrough of a real dongle, which on Windows needs the
  dongle's driver replaced with WinUSB.
- **GPU acceleration**: no QEMU display device has a macOS Metal driver. Display goes through IONDRV
  (unaccelerated framebuffer); macOS 27's WindowServer additionally needs an IOAccelerator, see the
  AnathemaAccel software accelerator on the m27-userspace branch.

## Kext collections used

Built with `~/anathema-work/mkkc.sh` (= tools/mkkc.sh options). The recovery collection is reproduced byte for
byte from `ndrv/xkc_hid.bin.map` by passing its 64 bundle ids as roots in order; new roots are appended so no
existing kext moves:
- `xkc_av.bin`: + `AppleVmxnet3Ethernet`, `AppleUSBAudio`
- `xkc_net.bin`: + `usb.cdc`, `usb.cdc.ecm`, `usb.cdc.ncm`
- `xkc_vio.bin`: + `AppleVirtIO` (on `oc/stick_necp.img` with the NECP loader patch)
