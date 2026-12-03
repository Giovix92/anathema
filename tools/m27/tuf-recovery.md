# Tahoe recovery on the 27 kernel: TUF A15 / QEMU WHPX notes (2026-12-02)

Target: Apple's x86_64 recovery (BaseSystem 25G83, macOS 26.6.2) booted with anathema-xboot on the 27.2
kernel (`xnu-13432.41.4~25`). Host: ASUS TUF Gaming A15 FA507NU (Ryzen 7 7735HS), Windows 11, QEMU 11.1
with WHPX (`-machine q35 -accel whpx,kernel-irqchip=off -cpu host -smp 4 -m 8G -vga std`), the stick image
on `usb-storage` behind `qemu-xhci`. The root is the BaseSystem HFS+ volume as GPT p2, found with
`rd=uuid boot-uuid=<GUID>`.

## Where it stands

- Boots to multi-user with 4 CPUs. About 130 launchd services spawn, none are refused as "non-system".
- WindowServer runs and owns the display: a cursor shows at the top left.
- The Aqua session (`gui/0`) exists, but no recovery UI app starts: `recoveryosd` deadlocks in ASL logging
  (section 6).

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

### 6. recoveryosd deadlocks before starting the UI (open)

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
`com.apple.system.opendirectoryd.membership`, which is probably why `check_groups` logs at all. Next: find
out why the ASL pipe gets no reply, or give libinfo a membership service.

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
- **WHPX gdbstub.** Attaching works, but `^C` (interrupt) resets the connection. The QEMU monitor
  (`x /Ngx <kernel va>`) reads kernel memory fine while the guest runs. That's how the AMFI table was
  read: `_amfi` = `0xffffff800295d000`, all slots → `+0x800`.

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
   Add `-s` for single-user.
