# Tahoe recovery on the 27 kernel: TUF A15 / QEMU WHPX notes (2026-12-02)

Target: Apple's x86_64 recovery (BaseSystem 25G83, macOS 26.6.2) booted with anathema-xboot on the 27.2
kernel (`xnu-13432.41.4~25`). Host: ASUS TUF Gaming A15 FA507NU (Ryzen 7 7735HS), Windows 11, QEMU 11.1
with WHPX (`-machine q35 -accel whpx,kernel-irqchip=off -cpu host -smp 4 -m 8G -vga std`), the stick image
on `usb-storage` behind `qemu-xhci`. The root is the BaseSystem HFS+ volume as GPT p2, found with
`rd=uuid boot-uuid=<GUID>`.

## Where it stands

- Boots to multi-user with 4 CPUs. About 130 launchd services spawn, none are refused as "non-system".
- WindowServer runs and owns the display.
- **The recovery UI works in QEMU** (2026-12-03). The Language Chooser appears at about 5 minutes. A USB
  keyboard and tablet work through the in-kernel HID drivers. One Return opens the Recovery main menu: Restore
  from Time Machine, Reinstall macOS Tahoe, Web Browser, Disk Utility.
  - There is no WindowServer restart and no DriverKit, unlike upstream's update 23/24.
  - Screenshots: `tuf-language-chooser.png`, `tuf-recovery-menu.png`.
- What it takes, on top of `m27-userspace`:
  - the loader patches in this branch (fixes 3, 4, 8);
  - the kc roots (fixes 5, 8);
  - on the root: bluetoothd's plist moved out (fix 7).

## Fixes, in the order the boot hit them

### 1. Services froze in exec: taskgated upcall (already upstream)

Every xpcproxy `SETEXEC` spawn stayed in `task_wait_to_return`: `TCRW_CLEAR_FINAL_WAIT` was never cleared.
The exec code-signature upcall to taskgated never returns. It also happens for taskgated's own exec.
`AMFI_STANDIN_PATCHES` on `m27-userspace` fix it: the exec upcall patch, plus SF_RESTRICTED, csrctl,
csops entitlements, platform uuid, `mach_port_is_connection_for_service` and the sandbox JIT skip.

### 2. The trust catch-22: launchd vs notifyd (already upstream)

launchd marks a job as a system service from `rootless_check_trusted`. In `libsystem_sandbox` that
function answers "trusted" if `csr_check(CSR_ALLOW_UNRESTRICTED_FS)` allows. Otherwise it checks the
path, and otherwise it asks `__sandbox_ms("Sandbox", 2, …)`.
- Without the trust answer: "Non-system service tried to claim …", and notifyd SIGILLs.
- With it (marked restricted paths): services hit freeze 1.

Upstream's csrctl patch answers allow-unrestricted-fs to programs, which settles both.

### 3. AMD topology divide by zero with more than one CPU (PR #25)

```
cpu_threads.c: 201 Zero divisor: topoParms.maxSharingLLC / topoParms.nPThreadsPerCore
Kernel trap at 0xffffff80003e827b, type = 0=divide error
```

Hit with `-smp 4` and no `cpus=1`. The two patches from riftaway7-code/anathema#25 (threads per core =
cores / cores) fix it; with them CPUs 1–3 start. The TUF stick needs this too unless it boots `cpus=1`.

### 4. Every IOKit entitlement lookup returned "none" (new: `write_amfi_standin`)

The loader's AMFI interface stand-in is a table of 256 pointers to `xor eax, eax; ret`. Two kernel paths
read it:

| slot | caller | meaning of `eax == 0` | result |
|---|---|---|---|
| +456 | `IOTaskHasEntitlement` | has the entitlement | every task "has" every boolean entitlement |
| +488 | `IOUserClient::copyClientEntitlement`, `IOTaskGetEntitlement` | success, value in `*out` | `*out` never written → NULL |

So any kext that asks for an entitlement *value* refused everyone:

- **analyticsd → panic.** "CoreAnalyticsUserClient::checkEntitlement: analyticsd is not entitled", then a
  page fault in `IORegistryEntry::setProperty` from `is_io_service_open_extended` on the half-made client.
- **WindowServer → exit(1) in a loop.** In SkyLight: "IOServiceOpen failed e00002bd", then "Cannot open the
  HID and display/cursor system". IOHIDSystem refused its user client.

Fix: slot +488 now stores the OSBoolean true singleton in `*out` and returns 0. That's
`movabs rax, 0xffffff80010e0b50; mov rax, [rax]; mov [rdx], rax; xor eax, eax; ret` at page +0x810.
- It's the same answer slot +456 already gives.
- It's also what the m27 `ext_ovr` shim does by renaming the import to `OSBoolean::withBoolean`, but it
  covers every kext at once.
- Use `gOSBooleanTrue` (`0xffffff80010e0b50`, what `withBoolean` loads), not `_kOSBooleanTrue`. The latter
  is a C++ reference, so one level more indirect. The first try returned `&gOSBooleanTrue` and the kernel
  jumped to 0 during `load_init_program` (`exec_setup_vfs_resolve_flags` → `IOTaskGetEntitlement`).

With it, analyticsd runs and WindowServer gets through HID setup: "Successfully opened the IOHIDSession".

### 5. WindowServer waits for AppleGPUWrangler (fixed: kc roots)

`tools/kc-roots.txt` now also has `com.apple.AppleGPUWrangler`, `com.apple.AppleGraphicsDeviceControl`
(both plug-ins of AppleGraphicsControl.kext), `com.apple.iokit.IOAcceleratorFamily2` and
`com.apple.iokit.IOSurface`.
- The collection links 73 kexts and grows from 9.8 to 10.7 MB.
- Without the new roots, the link is byte-identical to setup's `xkc.bin`.
- WindowServer then finishes `WSInitialize` and idles in `server_loop`. It owns the display: a cursor
  appears at the top left.

No per-kext entitlement shim was needed, because of fix 4.

### 6. recoveryosd deadlocks before starting the UI (fixed: analyticsd must run)

`recoveryosd` (pid ~67) does several things, then stops logging:
- creates the `loginwindow/67` domain;
- turns it into `gui/0` (Aqua);
- sets up root's keychain;
- connects to WindowServer and launchservicesd.

It never starts RecoveryOS Agent or Language Chooser. `loginwindowLite` is refused with error 152, but
that's expected: it's `_LimitLoadToBootMode = fvunlock`.

`sample recoveryosd`:
- main thread: `NSColorSetUserAccentColor → MobileGestalt → os_log → _os_log_mirror_syslog → asl_open →
  _asl_notify_open → pthread_mutex wait`;
- the thread holding the lock: `libinfo check_groups → asl_log → _asl_mt_shim_send_message →
  _xpc_pipe_routine → mach_msg`, with no reply.

`syslogd` itself is idle, its receive loop is in `mach_msg`. Every process also logs failed lookups of
`com.apple.system.opendirectoryd.membership`, which is probably why `check_groups` logs at all.

Cause:
- `_asl_mt_shim_send_message` is the MessageTracer shim. It forwards over an XPC pipe to
  `com.apple.analyticsd.messagetracer` and waits for the reply.
- analyticsd's plist declares that service, so launchd holds the port. But analyticsd itself never ran:
  xpcproxy exited 78. During the fix 4 work I had renamed the binary to `analyticsd.off` and never renamed it
  back.
- So the message sat in the queue forever.

With the binary back (and fix 4, so analyticsd survives its `CoreAnalyticsUserClient` open), recoveryosd
idles in its run loop. RecoveryOS Agent then starts `launchprogresswindow` (the Apple logo and bar) and
Language Chooser.

Lesson: on this root, a daemon that is "disabled" by renaming its binary still owns its Mach services, and
every client of them hangs. Move the plist instead (as in fix 7).

### 7. Language Chooser hangs on bluetoothd (worked around: plist moved out)

`sample "Language Chooser"`: `-[NSApplication _postDidFinishNotification]` → `+[IOBluetoothHostController
defaultController]` → `-[CBPairingAgent initWithParentManager:]` → `xpc_connection_send_message_with_reply_sync`.
- bluetoothd runs but never answers, because there is no Bluetooth controller.
- Upstream found the same chain (notes-windowserver update 22) and boots bluetoothd out at 75 s.
- Here `/System/Library/LaunchDaemons/com.apple.bluetoothd.plist` is moved to `/usr/local/` on the root.
  The lookup then fails at once ("XPC connection invalid"), and Language Chooser goes on
  ("centralManagerDidUpdateState: Unsupported").
- The TUF needs the same: its MediaTek Bluetooth has no macOS driver.

### 8. No driver for USB keyboards and mice: matching deferred forever (new loader patch)

With bluetoothd out, Language Chooser shows the "turn on your mouse" pairing screen instead
(`support.apple.com/macsetup`; log: `setNotifyOnMouse:1`, `IOBluetoothAutomaticDeviceSetup`).
- `ioreg`: the QEMU keyboard's and tablet's `IOUSBHostInterface@0` have no children. There's no
  `IOHIDEventService` at all.
- No dext ever starts either. `kernelmanagerd` runs, `kernelmanager_helper` keeps burning CPU, and no `DK:`
  lines appear.

Two things were missing:

1. **The kexts.** The normal in-kernel personalities only match a boot-protocol keyboard. The generic ones live
   in the SafeBoot codeless kexts: any class-3 interface → `IOUSBHostHIDDevice`, and
   "HID Pointing/Consumer/System Control Driver" → `IOHIDEventDriver`. Roots added:
   - `com.apple.driver.usb.IOUSBHostHIDDevice`
   - `com.apple.driver.usb.IOUSBHostHIDDeviceSafeBoot`
   - `com.apple.iokit.IOHIDEventDriver`
   - `com.apple.iokit.IOHIDEventDriverSafeBoot`

   The collection grows to 77 kexts, 58 with code.
2. **`IOMatchDefer`.** The kernel then printed `IOUSBHostInterface(0x…): matching deferred by
   IOUSBHostHIDDevice`.
   - `IOService::initialize()` creates `gIOMatchDeferList` when `OSKext::iokitDaemonAvailable()`. That call is
     inlined as `true` in this kernel.
   - Matches with `IOMatchDefer = true` wait in the list until `iokitDaemonLaunched()` →
     `startDeferredMatches()`.
   - That is the same daemon report `KEXTD_BUSY_PATCHES` already works around, and it never comes.
   - New entry in `KEXTD_BUSY_PATCHES`: NOP the store `movq %rbx, gIOMatchDeferList(%rip)` at
     `0xffffff80009f1000` (`48 89 1d e1 0e 6f 00`). The list stays NULL, and xnu matches without deferring
     (`matchDeferred = gIOMatchDeferList && …`).

After both: `IOUSBHostHIDDevice → IOHIDInterface → IOHIDEventDriver` under the keyboard and the tablet, with
`IOHIDEventServiceUserClient`s attached. Language Chooser shows the language list.

Upstream instead got HID from the DriverKit dexts (`dk=0x8001`), which arrive late. Their Language Chooser
had already decided there was no mouse, so they needed a WindowServer restart. The in-kernel path doesn't
wait on kernelmanagerd at all. On the TUF it would cover a plugged-in USB keyboard or mouse; the built-in
keyboard and touchpad (I2C/PS2 behind the EC) have no macOS driver either way.

### (old) WindowServer stack before fix 5

`sample WindowServer 3`:

```
WSInitialize → WS::Displays::CoreDisplayManager::initialize() → CGXDisplayDriverInitialize
  → CGXMappedDisplayStart → GPUWranglerOpenWithTimeout → usleep   (1653/1659 samples)
```

IONDRVFramebuffer is attached to the VGA device. The `AAPL,boot-display` device property from `dt.rs`
works for QEMU's `-vga std` slot.

## Other things found on the way

- **Stale `xcp3.bin` in `crates/anathema-setup/assets`.** On `main` it is 405 B and has no Sandbox
  stand-in. Built from `m27-userspace` (`tools/loadkexts.c`) it is 1103 B, with the Sandbox and Quarantine
  stand-ins, `security.mac.sandbox.sentinel`, and EINVAL for sandbox call 4.
- **Recovery has no logd.** `com.apple.logd.plist` has `_LimitLoadToVariant = HasFullLogging`, so launchd
  answers "error 158: cannot be loaded on current os variant". WindowServer's messages go nowhere. Dropping
  the key (and `_PanicOnCrash`) makes logd run, and `log stream` works.
- **launchd loads the on-disk plists.** Edits to the `/System/Library/xpc/launchd.plist` cache had no
  effect. `EnvironmentVariables` didn't reach the job either.
- **Background jobs in `rc.prelogindata` die with the boot task.** The ESP can't be mounted msdos there
  (`mount_msdos: … No such file or directory`, rc 71), and the root is read-only. What worked:
  - a RunAtLoad LaunchDaemon (`com.anathema.anxlog`);
  - writing into a preallocated 1 MiB file on the ESP through `/dev/disk0s1` with `dd seek=<sector>`;
  - reading that file back on the host with `dd`/mtools after the VM stops.

  The sector is FAT32 data start + cluster − 2: here 32 + 2·3151 + 62487 = 68821.

  Watch out: `mcopy -o` over the buffer file **reallocates** it. It moved from cluster 62489 to 85458
  (sector 91790), while the guest kept writing to the old, now free, clusters. Clear the buffer with a raw
  `dd conv=notrunc` into the image instead, and check the location with `mshowfat`.
- **WHPX gdbstub.** Attaching works, but `^C` (interrupt) resets the connection. The QEMU monitor
  (`x /Ngx <kernel va>`) reads kernel memory fine while the guest runs. That's how the AMFI table was
  read: `_amfi` = `0xffffff800295d000`, all slots → `+0x800`.

## Upstream merged in (2026-12-03)

- `origin/main` up to `8b7f396`: NECP management-level patch, setup GPT image builder, hwinfo, CI, docs.
  One conflict, the patch-list imports in `main.rs`.
- **#26** (no COM1 → drop `serial=`): applied.
- **#27** (boot report): applied.
  - It collided with this branch's marker caves. `tools/mkmark.py` used `0xc42f30..0xc43000`, and #27's kprintf
    cave sits at `0xc42f40`. The marker code overwrote the hook, and right after `Kernel boot args` the serial
    output turned into a repeating `p`P@0 ` byte pattern and the boot stopped.
  - Fix: the marker window now starts at `0xc42fc0`, a test holds the kputc cave under `0x80` bytes, and
    `xmark.bin` is regenerated. The `_panic` flag no longer fits; the report records panics anyway.
- **#23 / #28** (no allocation after exit_boot_services) and **#24** (framebuffer above 4 GiB): not taken. This
  branch already has its own fixes for both: the `Blob` stack copies (covering `install_markers` too) and
  `set_boot_args_video` with `BA_VIDEO`/`BA_VIDEO_V1`. The two versions conflict line by line.
- After the merge, QEMU reaches the Recovery menu again, with the same image and steps.

## The TUF stick (`tuf.img`)

It's the QEMU image above, prepared for hardware:
- **Root:** the `com.anathema.anxlog` LaunchDaemon is removed, and `/usr/local/bin/anxlog.sh` is now `exit 0`.
  On real hardware `/dev/disk0s1` may well be the internal NVMe's EFI partition, and the logger writes raw
  sectors there.
- **ESP:** the debug leftovers are deleted. `\anathema\xreport` (empty) turns on #27's checkpoints: 109
  checkpoints and 5 panic reset hooks. The next start writes `\anathema\report.txt` and `kernel-prev.log`.
- **xargs:** `-v debug=0x14e kt_fixed_zones=200 kt_var_heaps=6 rd=uuid boot-uuid=6A9E1C42-7D3B-4F5A-9C21-3E8B0D4F7A15`.
  No `serial=`, no `dk=`, no `cpus=1`: the topology fix handles all cores.
- In QEMU with these settings: Language Chooser, then Return opens the Recovery menu.

On the TUF:
- Secure Boot must be off (the loader is unsigned). Pick the stick in the boot menu (Esc/F8).
- Use a USB-A port. The USB-C ports hang off the USB4 controller, which may have no driver.
- Bring a USB keyboard and mouse. The built-in keyboard and touchpad are not USB, and macOS has no driver for
  them.
- If it stops, boot the stick once more (or any OS that can read FAT) and read `\anathema\report.txt`.

What the stick will meet (upstream's `anathema-test hwinfo` plus the Windows PnP tree on this TUF; full
report in `D:\anathema-cache\tuf-hwinfo.txt`):
- **Machine:** FA507NU, Ryzen 7 7735HS, 16 threads, 15 GiB. GPUs: Radeon 680M (iGPU) and RTX 4050. Both have
  no macOS driver; the display is the GOP framebuffer through IONDRV, as in QEMU.
- **USB:** four AMD xHCI functions (`1022:161D/161E` on bus 54, `1022:15D6/15D7` on bus 55), one USB 2.0
  xHCI (`1022:161F`) and the USB4 router (`1022:162E`).
  - The stick was on `1022:161E`, port 2, in the port used to write it.
  - `AppleUSBXHCIPCI` has a generic class personality (`IOPCIClassMatch 0x0c033000`), so the AMD xHCIs should
    get a driver. The USB4 router has none.
- **Disks:** Micron 2400 (Windows, boot) and Lexar NM710, both NVMe. `IONVMeFamily` is in the collection, so
  recovery's Disk Utility will see them. Don't erase anything there.

## TUF CPU SSDT (carried in this branch)

The A15's DSDT declares its processors as `Device (ACPI0007)` objects under `\_SB.PLTF` instead of
`Processor` objects. The loader scans `PLTF` CPUs and builds a `Processor` SSDT from them (`acpi.rs`,
`build_amd_cpu_ssdt`). It prints `acpi: pltf cpus a..b uid x..y`. QEMU's table has real processor objects,
so there it prints "cpu table not needed".

## Repro

1. Loader:
   ```
   cargo build --release -p anathema-xboot --target x86_64-unknown-uefi
   ```
2. Stubs: `tools/mkxcp.sh` (clang in WSL).
3. Stick image: GPT with the ESP (`\EFI\BOOT\BOOTX64.EFI`, `\anathema\{xkernel,xkc.bin,xcp*.bin,xargs.txt}`)
   plus the BaseSystem HFS+ partition.
4. xargs:
   ```
   -v serial=3 debug=0x14e kt_fixed_zones=200 kt_var_heaps=6 rd=uuid boot-uuid=<p2 GUID>
   ```
   Add `-s` for single-user. (`dk=0x8001` was in the runs too but isn't needed for the in-kernel HID path.)
5. Root (BaseSystem HFS+), from a `-s` boot after `mount -uw /`:
   ```
   mv /System/Library/LaunchDaemons/com.apple.bluetoothd.plist /usr/local/bluetoothd.plist.off
   ```
   Make sure `analyticsd` is in place, not renamed (fix 6).
6. QEMU input on explicit root ports of the xHCI controller:
   ```
   -device usb-kbd,bus=xhci.0,port=3 -device usb-tablet,bus=xhci.0,port=4
   ```
   The controller has 4 ports; port 5 is refused. `sendkey ret` on the Language Chooser opens the
   Recovery menu about a minute later.

## On the TUF itself (2026-12-03)

First boot from the stick on the ASUS TUF A15 (Ryzen 7 7735HS, AMI firmware 0x50018): the kernel gets through
ACPI, all 16 threads and both NVMe drives, then sits at `Still waiting for root device` on every USB port.

**Getting the log out without a serial port or a keyboard.** `\anathema\xstop` with
`R0xffffff8000a830f5` puts a reset right after IOFindBSDRoot's first root-wait timeout (60 s) and its
service-plane dump, which `io=0x1000` turns on. The reset is warm, so the next start of the loader finds the kernel
log in RAM and writes `report.txt` and `kernel-prev.log`. `tools/m27/tuf-esp.ps1 -Diag` / `-Get` put those files on
the stick's EFI partition and fetch the report (elevated PowerShell). QEMU/WHPX can't test the second half: any guest
reset kills the vCPU (`WHPX: Unexpected VP exit code 4`).

**What the log shows.** All five xHCI controllers (XHC0/1 on GP17, XHC2/3/4 on GP19) get `AppleUSBXHCIPCI`, but
no ports appear under any of them, and each IOPCIDevice is still `busy 1` four minutes in. In QEMU the same driver
has its AppleUSB20/30XHCIPort children and the PCI device is `busy 0`. So `AppleUSBXHCIPCI::start()` never
returns on the TUF. PCI setup itself is fine: BAR0 assigned, `cmd 0x0007`.

**Fix being tried: xHCI ownership handoff in the loader** (`crates/anathema-xboot/src/xhci.rs`, like OpenCore's
ReleaseUsbOwnership). Before leaving boot services, the loader finds every xHCI through the MCFG table, sets "OS
owned" in USB Legacy Support, waits up to 1 s for the firmware to drop "BIOS owned" (and clears it if it doesn't),
and turns the USB SMIs off. It prints each controller's registers before and after on screen and in boot.log.
`\anathema\xnousbhandoff` turns it off. QEMU's xHCI has no legacy capability, and QEMU still boots from USB.

### IOMMU off, and the real blocker (2026-12-03, later)

- The firmware does leave the AMD IOMMU on (control 0x1405, IVinfo 0x203043). The loader now clears IommuEn after
  exit (`\anathema\xkeepiommu` keeps it). That alone changed nothing: same busy devices, same root wait.
- The service plane shows IOResources `busy 1`, its last child `AppleUSBHostResourcesTypeC`, and none of the
  children QEMU has after AppleUSBHostResources (AppleImage4, apfs, hfs, lifs, IOHIDSystem, AppleFileSystemDriver).
- Tahoe's `AppleUSBHostResourcesTypeC::probe` (the KC takes IOUSBHostFamily from 25G342) looks for an ACPI
  embedded controller (PNP0C09) and then calls `waitForMatchingService(AppleSMC, -1)`. Every laptop has an EC, QEMU
  has none, and there is no SMC: the probe never returns, IOResources matching stops there, no file system ever
  loads. The 30 s IORTC/IONVRAM waits in IOKitInitializeTime also time out behind it (RTC "found" at 140-180 s).
- Fix: `patch_wait_forever_probe` makes that probe return NULL at once (single verified site in xkc.bin), so the
  plain AppleUSBHostResources wins as in QEMU.
- With TypeC out, the next variant, `AppleUSBHostResourcesTypeCBPC`, hung the same way: after finding the EC it
  waits forever for an IOACPIPlatformDevice named exactly "EC" (a Mac's name; the TUF's is EC0), then looks for
  SETP/RQOP. Both probes are now patched (`USB_HOST_RESOURCES_PROBES`).
- Also seen: the DSDT's HPET `_STA` clears HPEN unless the OS answers _OSI("Windows 2006"), so there is no HPET
  ("HPET: map device registers failed"). Not known to matter yet.
- Then `AppleBusPowerController` (IOResources, matches on IORTC) took the same spot: its start finds the EC and waits
  forever for "EC" and then for AppleSMC. `patch_bus_power_no_ec` sends it down its no-EC path ("no SMCEC device",
  start fails, as in QEMU). In the 25G342/26B131 KDKs only AppleACPIPlatform, AppleACPIEC, IOUSBHostFamily and
  AppleBusPowerController mention PNP0C09, so this should be the last of these EC waits.
- With all three patched, USB works (mouse, the stick at 480 Mbps), both NVMe disks show partitions, the root
  volume mounts (`hfs: mounted macOS Base System`) and launchd starts. `ignite() returned 25` (no preboot volume)
  also shows in QEMU and is harmless. After the dyld line nothing else appeared in 10 minutes; QEMU turns graphical
  about 100 s in. The stick is slow under macOS (10-20 s per SCSI step, one MODE_SENSE_06 timeout).
- To see past that without serial: xstop token `T<secs>` (`tuf-esp.ps1 -Timed <secs>`) warm-resets that long
  after the kernel starts, from a prefix on the `_timer_resync_deadlines` checkpoint that compares the tsc with a
  deadline the loader writes at log area + 0x28. A hang that never panics then still leaves its log for `-Get`.

### Why the stick is so slow: xHCI interrupts (2026-12-03, evening)

- In the -140428 run the stick sits on XHC1 (36:00.4, 1022:161e), port PRT2. Every xHCI step there ends in a
  timeout: the three controllers' power-on waits from 4.4 s to 14.9 s ("PM waiting on pmDriverCallout"), the first
  Address Device command times out after 2120 ms and comes back as completion code 25 (Command Aborted), the
  mouse on PRT1 needs 12 s to enumerate and each SCSI step takes 10-30 s. Completions sit in the event ring and are
  only picked up when a timeout runs. The xHCI interrupt never reaches the cpu. NVMe (MSI-X, `interruptType
  0x30000`) gets its interrupts, so this is the xHCI only.
- `AppleUSBXHCIPCI::start` walks the PCI device's interrupt specifiers and takes the first messaged one (MSI or
  MSI-X), falling back to the pin. Windows on this machine says every xHCI supports pin, MSI and MSI-X
  (`DEVPKEY_PciDevice_InterruptSupport` 7) and gives each one message.
- Its log lines ("interrupt %d type", "MSI interrupt %d") need bit 3 of the controller's debug mask; bit 30 sends
  them through IOLog instead of os_log. `AppleUSBHostController::init` reads `<Class>-debug` for every class up the
  hierarchy (AppleUSBCommonDebug::getDebugLoggingMaskForMetaClass), so `AppleUSBXHCIPCI-debug=0x40000008` turns
  them on. Only about 20 sites test bit 3, all in controller start/stop, so nothing floods.
- IOPCIFamily logs MSI enable/disable and legacy interrupt routing under `pci_log` bit 0x40. `pci_log` replaces
  the default flags (0x80000001), so `pci_log=0x41` keeps today's lines. `pci_log_mode` bits: 1 kprintf, 2 IOLog,
  4 os_log (the default, which already reaches the log).
- The timed reset now first saves the first 256 config bytes of every xHCI and NVMe controller, and of the bus-0
  bridges above them, through ports 0xcf8/0xcfc (no mapping needed, so it works from any kernel context), into
  slots at log area + 0x7000. A lock at +0x30 lets only the first cpu dump and parks the others. The next start's
  report.txt decodes them ("PCI config at the timed reset": command/status, pin/line, MSI and MSI-X enable, mask,
  address, data, PM state), so working NVMe can be compared with XHC1 as macOS left them.
- Both T600 runs on the TUF lost their log even though the stick was booted again after the reset: the next loader
  start found no magic in the log area. (A T120 run is inconclusive: the stick was not booted again, and the log
  lives only in RAM until the next loader start writes report.txt.) Every run that kept its log had reset while
  still at "Still waiting for root device"; both T600 runs had mounted root and started launchd. So something macOS
  does after the root mount (a CMOS or NVRAM write are the suspects) seems to make the next reset wipe RAM; the
  windows boots after those runs report a firmware time of 2024-10-17. For the xHCI data, `xa-tuf-noroot.txt` uses
  a boot-uuid that matches nothing, so the kernel keeps waiting for root after the stick enumerates and the timed
  reset fires in the state that kept its log (`tuf-esp.ps1 -ArgsFile xa-tuf-noroot.txt -Timed 120`). After the
  reset, pick the stick in the boot menu again, with no power-off in between.

### The no-root T120 run (2026-12-03, 22:30): interrupts do work

- The log survived (noroot args, T120, stick booted again after the reset). PCI config at the reset: XHC1
  (36:00.4) and both 37:00.x controllers have MSI on, address 0xfee00000, vectors 0x73-0x77, INTx disabled, no
  per-vector masking; the idle XHC0/XHC2 are in D3. These controllers offer one vector only (MSI: 1 message,
  MSI-X: table size 1; Windows also gives each one message). NVMe uses MSI-X. The driver logs "MSI interrupt 1"
  for every controller and IOPCIFamily logs msiEnable 1.
- Interrupts arrive: Enable Slot completes within a few ms, and `executeCommand` sleeps on a deadline (the
  "timeout after" line only on failure), so it was woken by the interrupt path. `AppleUSBXHCI::filterOccurred`
  walks all eight interrupters on every interrupt, so the single vector is handled as designed. The earlier
  "interrupts never arrive" reading was wrong.
- The Address Device that times out comes back as completion code 25 (Command Aborted): the controller really did
  not finish it in 2 s. The retry enumerates the stick 18 s later (PRT1, 480 Mbps), then the SCSI steps take
  12-30 s each (MODE_SENSE_06 fails at 79.7 s, media at 85.8 s). The slowness is in transfers to the device, not
  in noticing completions.
- Separate one-off delay: XHC0, XHC1 and XHC2 all stop in `createPortPropertyTable` from 2.03 s and all go on at
  9.967 s. Their port methods are plain `_UPC`/`_PLD` returns, so they were waiting for the ACPI interpreter while
  something else held it for 8 s. The Type-C controllers (37:00.3/.4) finished their ports in a millisecond.
- Next: the same run with the stick on a Type-C port (other controller) to tell port/controller from stick.

### The event-logging run (2026-12-03, 22:47): transfer events wait for interrupter 0

- Same setup with `AppleUSBXHCIPCI-debug=0x40004048` (event logging and register writes). On XHC1 every bulk
  transfer of the stick goes: `ringDoorbell` at t, then nothing until t + ~2 s, where `ioInterrupt` handles the
  TransferEvent and `primaryInterrupt` handles an MFINDEXWrapEvent in the same pass (22.475/22.513,
  24.519/24.557, 26.563/26.601, ...: one transfer per 2.044 s, the MFINDEX wrap period). Command completions,
  port changes and the one transfer event that landed on interrupter 0 are handled within milliseconds.
- So the earlier "the slowness is in transfers" was wrong: the transfers finish at once, but their events go to
  interrupter 1, and these xHCs raise their single MSI message only for interrupter 0. The events wait in
  interrupter 1's ring until something lands on interrupter 0, almost always the MFINDEX wrap every 2.048 s. A SCSI
  command is three transfers (CBW, data, CSW), hence 6 s per command and the 10-30 s steps; the 2 s Address Device
  timeout (completion code 25) fits too.
- AppleUSBXHCI::start creates min(MaxIntrs, 8) interrupters (3 on AppleIntelUSBXHCI). With one MSI message they
  are `AppleUSBXHCIInterrupter`s sharing the vector: `filterOccurred` clears IMAN.IP on all of them and
  `interruptOccurred` runs `primaryInterrupt`, `ioInterrupt` and `isochronousInterrupt`. Each interrupter gets
  IMOD 80 us and IMAN.IE, so the software side is right; Intel xHCs evidently raise the shared message for any
  interrupter, the AMD ones (1022:161d/161e/161f/15d6/15d7 here) do not.
- Fix (`XHCI_PRIMARY_INTERRUPTER` in patches.rs, six one-byte edits, all or none, each signature unique in
  xkc.bin): the Interrupter Target of control, bulk and interrupt TRBs (setup, data, zero-length and status in
  `AppleUSBXHCIRequest::prepare`, the event data TRB in `AppleUSBXHCISparseRequest::prepare`) becomes 0, as on
  Linux and Windows. `primaryInterrupt` dispatches transfer events through the same device call as
  `ioInterrupt`. Isochronous TRBs keep interrupter 2 (no USB audio or video in Recovery); Link TRBs carry no IOC.
- Result (run 23:04, same no-root setup with the patch): every transfer event now comes through
  `primaryInterrupt` within ~6 ms of its doorbell (most of that is the IOLog itself). The stick enumerates at
  14.6 s, its SCSI unit at 15.2 s and its media at 16.6 s, against 85.8 s and 92.0 s before. The first Address
  Device still times out once (10.58 -> aborted at 12.62, code 25; the retry works), a command-ring matter that
  costs 2-4 s.
- Next fixed delay, the same in every run: nothing happens from the media (16.6 s) until " found RTC service" at
  32.7 s. That is XNU's 30 s wait for IORTC (IOKitInitializeTime) running out from ~2.7 s, so no RTC driver
  publishes in time (the log also says "RTC: lost battery power - time may be invalid" at 1.99 s).

### Recovery boots (2026-12-03, ~23:10)

- With the interrupter patch, the normal boot args (no USB/PCI debug logging) and no timed reset, the TUF boots
  the Tahoe 25G83 Recovery from the stick in the USB-A port, no adapter, to the Recovery UI.
- Left over: the 30 s IORTC wait, the one Address Device retry, the RAM log lost across resets after root mount,
  and the 8 s ACPI interpreter stall in `createPortPropertyTable`.

### Internal keyboard and trackpad (2026-12-03, ~23:50)

- Hardware (Windows): keyboard is PS/2 (`MSFT0001`, compatible `PNP0303`); the trackpad is an I2C HID device
  (`ASUP1205`, compatible `PNP0C50`) on the AMD I2C controller `AMDI0010` with the AMD GPIO controller `AMDI0030`;
  `ITE5570` is a second I2C HID device (ASUS hotkeys and backlight, left for later).
- Kexts: VoodooPS2Controller 2.3.7 (Controller + Keyboard) and VoodooI2C 2.9.1 (VoodooI2C, VoodooI2CServices,
  VoodooGPIO, VoodooInput, VoodooI2CHID), none needs Lilu. VoodooI2C matches `AMDI0010`, VoodooGPIO `AMDI0030`.
  KC: `EXT_FIRST=<dir with the three .kext folders> mkkc.sh OUT` plus their seven bundle ids as extra roots
  (`kc-input.bin`; `mkkc.sh` alone still rebuilds the stick's previous `kc-hid.bin` byte for byte). The extra
  folder must come before the KDKs: `--prefer-last` takes corecrypto, AppleImage4 and the other kec bundles
  from the last `--ext`, which has to stay 26B131. The first try appended `--ext` at the end, got the Tahoe
  corecrypto and AppleImage4, and panicked at 0.29 s in AppleImage4 (page fault at 0). Check a new collection
  by joining its map with the previous one: every shared bundle must keep its size and source path.
- The Voodoo kexts were built against an older IOHIDFamily and name 21 `_RESERVED` padding slots of
  IOHIDDevice and IOHIDEventService that Apple has since filled. anathema-kc pointed those at its return-0 stub;
  it now fills them from the parent class's vtable as kxld does (105 slots), so none are left unresolved.
- The loader now refuses a kext collection that would reach the log area at 48 MB (this one ends near 42.6 MB).
- On the stick (`tuf-esp.ps1 -Loader -Kc kc-input.bin`, normal boot args plus `-vi2c-force-polling`, which makes
  VoodooI2C poll the trackpad unless its ACPI device has a plain APIC interrupt): to be tested.
- Run 2026-12-04 00:30 (no-root args, `-vi2c-force-polling`, T60): VoodooI2C starts on all three AMDI0010
  controllers, finds ASUP1205 (TPD2), ITE5570 (SMKB) and the PS8830 retimers, polls them, and
  VoodooI2CPrecisionTouchpadHIDEventDriver puts ASUP1205 into Precision Touchpad mode without error. The PS/2
  keyboard works in Recovery. The "Magic Trackpad 2 Could not parse multitouch elements" lines come from the
  VoodooInput simulator device and are harmless. What was missing: VoodooI2C's "Custom MT2 Personality" hands the
  simulated Magic Trackpad 2 to `AppleMultitouchTrackpadHIDEventDriver` (AppleTopCaseHIDEventDriver), which was
  not in the collection, so a plain IOHIDEventDriver took it and no pointer events came out.
- Added `com.apple.driver.AppleTopCaseHIDEventDriver` (pulls in AppleMultitouchDriver, AppleInputDeviceSupport,
  IOSlaveProcessor; all 25G342) with `--strip com.apple.driver.AppleTopCaseHIDEventDriver:IOKitPersonalities`:
  its own 16 personalities (123 KB, Apple USB/SPI keyboards and trackpads) push the prelink plist past the
  512 KB reserve (466 KB before, 479 KB now). The VoodooI2C personality carries the match. Roots are in
  `D:/anathema-cache/input-kexts/roots.txt`. The block now ends at 0x2afa000, 5 MB below the log area.
- Result: the trackpad buttons work, the pointer does not move. Movement comes from `MultitouchHID.plugin`
  (inside AppleMultitouchDriver.kext, on the Recovery root), which `hidd` loads from the personality's
  `IOCFPlugInTypes`. It needs IOHIDFamily's event-service user client, which checks entitlements with
  `IOUserClient::copyClientEntitlement`. With no AMFI that returns NULL, so the client is refused. Buttons are
  dispatched by the kernel driver and get through.
- Entitlement shim, as in upstream #34: copies of lifs, CoreAnalyticsFamily, IOHIDFamily and IOGraphicsFamily
  (25G342) in `D:/anathema-cache/input-kexts/ext_ent`, with the import
  `__ZN12IOUserClient21copyClientEntitlementEP4taskPKc` renamed to `__ZN9OSBoolean11withBooleanEb`
  (NUL-padded). Build: `EXT_FIRST="<ext> <ext_ent>" mkkc.sh` with the same roots and `--strip`. Same 69 kexts
  at the same addresses as before. 60 bytes change, all inside those four kexts. The xHCI interrupter
  signatures still match. On the stick as `kc-input-ent.bin` (sha256 aaec8ede4bd82089).
- Run 2026-12-04 03:35 with the shim and with `xnousbhandoff` + `xkeepiommu`: Recovery boots from the USB-A stick
  and USB works, so on the TUF neither the xHCI handoff nor the IOMMU shutdown is needed (the Type-C SMC wait was
  the real blocker). The trackpad buttons work, the pointer still does not move.
- Dumps from the Recovery Terminal (`ioreg -lw0`, `dmesg`; the ESP mounted with `mount_msdos`, `diskutil mount`
  failed; `log show` did not run) show the real cause: VoodooInput 1.1.6's simulator reports `ProductID = 641`
  (the MacBook SPI trackpad), but VoodooI2C 2.9.1's "Custom MT2 Personality" only lists 628. On a normal Tahoe
  system Apple's own "Mac SPI MT - TopCase - 641" personality takes it, but that one is in AppleTopCaseDriverV2,
  whose plist is 1.6 MB, so it does not fit the KC. Without a match, VoodooI2CHID's generic `IOHIDEventDriver`
  (Transport = I2C, score 1300) took the simulated trackpad, so only buttons and relative motion came out.
- Fix: the "Custom MT2 Personality" in `input-kexts/ext/VoodooI2C.kext` is now a copy of Apple's 641 personality
  (ProductIDArray [641], BuildAMDWithMTInit, HIDServiceSupport false, InterfaceAvailableOnDeviceReadyNotification,
  no IOCFPlugInTypes) with VoodooI2C's IOProbeScore 9999. Same layout; plist 492 KB of the 512 KB reserve. On the
  stick as `kc-input-mt.bin` (sha256 6d624655f87c2769).
- Result 2026-12-04: with `kc-input-mt.bin` the trackpad works in Recovery (pointer, buttons). Internal keyboard and
  trackpad are both usable now.

### Ethernet and a bigger plist reserve (2026-12-04)

- The TUF's Ethernet is a Realtek RTL8168 (`10EC:8168`); the Wi-Fi (MediaTek MT7921) has no macOS driver.
  Added Mieze's RealtekRTL8111 v3.0.0 (`com.insanelymac.RealtekRTL8111`, no Lilu) to `input-kexts/ext` and the
  roots; it pulls in IONetworkingFamily (25G342). 2 more reserved vtable slots filled (107, 23 symbols).
- The prelink plist reserve in anathema-kc (and kcbuild.py) is now 2 MB instead of 512 KB. The loader put the
  stand-in sandbox tables at plist offset + 0x80000 - 0x2000 (the reserve's last 8 KB); it now takes them from the
  blob length (blob - spare pages - 8 KB), the same address for old collections, and the linker refuses a plist
  that reaches those 8 KB.
- Collection `kc-input-eth.bin` (sha256 0aa22539b411bcae): 13.13 MB, ends at PA 0x2d22000, 2.87 MB below the log
  area; plist 487 KB of 2040 KB. Loader `xcp-m27/BOOTX64.EFI` sha256 6c780c1a3e2a18c1 (the previous one is kept
  as `BOOTX64-2e973816.EFI`).

### "Cannot be installed on this computer" (2026-12-04)

- Recovery's installer refused the TUF before downloading anything. It names the machine by `IODeviceTree:/`
  `board-id` (or `VMM-x86_64` when `kern.hv_vmm_present` is set) and compares it with
  `/System/Library/CoreServices/PlatformSupport.plist` on the BaseSystem: SupportedBoardIds Mac-E1008331FDC96864,
  Mac-27AD2F918AE68F61, Mac-CFF7D910A743CAAF, Mac-AF89B6D9451A490B, Mac-5F9802EFE386AA28, Mac-A61BADE1FDAD7B05,
  Mac-112818653D3AABFC, VMM-x86_64 (models MacBookPro16,1/16,2/16,4, MacPro7,1, iMac20,1/20,2). Without a T2 it
  installs the `x86legacyap` way, as VMs and OpenCore machines do. The loader published no board-id at all.
- The loader now reads `\anathema\xboardid` and puts that board ID on the device tree root (the model stays
  `Anathema1,1`); boot.log and the screen show it. The TUF stick uses MacBookPro16,1's `Mac-E1008331FDC96864`
  (`tuf-esp.ps1 -BoardId <id>`, `-BoardId off`). Loader sha256 916d3c547aa810f2.
- Run 2026-12-04 14:08 (loader 916d3c547aa810f2, `kc-input-eth.bin`, board-id file): `board-id:
  Mac-E1008331FDC96864` in boot.log. Ethernet works: en0 links at 1 Gbit, DHCP gives 192.168.1.79, `ping 8.8.8.8`
  has no loss (Recovery's menu bar has no wired icon). Safari still cannot open pages and the installer still says
  the Mac is not supported; next run saves `/var/log/install.log`, DNS and curl output. The RTC reads as UTC but
  Windows keeps local time, so the clock is one hour ahead (one earlier boot read the year as 2027).

### SMBIOS identity, the installer plugin, the stuck DNS daemons (2026-12-04, afternoon)

- The device tree board-id alone was not enough: AppleSMBIOS replaces the root's `board-id` and `model` with the
  SMBIOS baseboard (type 2) and system (type 1) product names. `\anathema\xboardid` now takes `board-id model`;
  the loader copies the SMBIOS tables into ACPI-reclaim memory below 4 GB, appends the new names as strings of
  the type 1 and type 2 structures, writes new 2.x and 3.x entry points, and points the SMBIOS and SMBIOS3
  configuration table entries at the copy (`crates/anathema-xboot/src/smbios.rs`). Run 15:57: `hw.model`
  MacBookPro16,1, `board-id` Mac-E1008331FDC96864.
- The installer still refuses. The launcher (`Install macOS Tahoe.app/Contents/MacOS`, InstallAssistant 532)
  checks the OS version, NFS and Rosetta, then `_beginIA` loads `Contents/PlugIns/IA.bundle` and asks for its
  principal class. When that returns nil it shows "%@ cannot be installed on this computer". So the refusal is
  the plugin failing to load, not the board check. The reason goes to NSLog, which is lost here (no logd job).
  `stuck.sh` runs the launcher with `CFLOG_FORCE_STDERR=1` to catch it.
- DNS: `dig` against the router (192.168.1.1) answers, and `curl https://1.1.1.1` completes TLS, so the network
  is fine. `mDNSResponder` (launchd label `com.apple.mDNSResponder.reloaded`) and `timed` sit in state `Us`
  (uninterruptible) from boot and survive `kill -9`. dmesg has "necp_session_open: Only platform-signed binaries
  can open NECP sessions", a suspect, not confirmed. `stuck.sh` saves their kernel stacks (sample, spindump).
- Upstream's `/chosen/boot-uuid` (from `m27-userspace`) is now in this branch: without it `kern.bootuuid` does
  not exist, which broke AppSSODaemon on the macOS 27 root. `stuck.sh` reports whether Recovery has it.
