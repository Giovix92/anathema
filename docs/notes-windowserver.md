# WindowServer does not start: posix_spawn errno 2 (ENOENT)

Status: desk investigation only (2026-11-28). Nothing was run on hardware or in QEMU, and no Apple
files were opened. The evidence is the repo (loader, `tools/`, `TODO.md`) and the symptom as reported:
on the real PC, launchd and most daemons start, but launchd's `posix_spawn` of WindowServer fails with
errno 2.

## Update 24: input works; the Recovery main menu (2026-11-28)

Same setup as update 23, VM left running and driven through the QEMU monitor.

- `sendkey down` then `sendkey ret` on the Language Chooser: the selection moves, and about a minute after Return the
  screen is the **Recovery main window**: menu bar (Apple menu, Recovery, File, Edit, Utilities, Window) and the four
  entries Restore from Time Machine, Reinstall macOS Tahoe, Web Browser, Disk Utility, with a Continue button. The
  cursor is the normal arrow (no wait cursor any more). So keyboard events reach the app through the DriverKit HID
  drivers.
- `mouse_move` moves the pointer (with the usual pointer acceleration: 14-unit steps travel across the screen,
  8-unit steps give a circle about 70 px wide).

Reminder on versions: the kernel is macOS 27 (`Darwin 27.2.0`, `xnu-13432.41.4~25`), the userspace on this root is
the Tahoe 26.7.3 recovery system (`25G342`), which is why the menu says "Reinstall macOS Tahoe".

Not done: nothing was clicked in the main menu (Disk Utility, the installer), nothing on the Ryzen.

## Update 23: the Language Chooser window (2026-11-28)

Input devices. The collection already has the HID stack (adding `IOUSBHostHIDDevice`, `IOHIDSystem`,
`AppleHIDKeyboard`, `AppleHIDMouse` as roots produces a byte-size-identical collection). With
`-device usb-kbd -device usb-tablet` on the xHCI controller the keyboard enumerates, but:
- QEMU put the tablet behind an auto-created hub and the kernel loops on
  `AppleUSB20HubPort ... failed to address device` / `parent slot 4 ... is not a hub` (about 1400 times). Giving
  the devices explicit root ports (`usb-kbd,port=3`, `usb-mouse,port=4`) avoids it. `p2=15,p3=15` on the controller
  made both devices not enumerate at all.
- **The HID drivers are DriverKit drivers and the kernel kills them:** `DK: entitlements are missing for
  com.apple.AppleUserHIDDrivers[701]`, `provider entitlements check failed`,
  `IOUserServer(...)::exit(Entitlements check failed)`. Same root as the work interval case: with the amfi stand-in
  the kernel cannot read a process's entitlements.

Fix used: boot-arg **`dk=0x8001`** (`kIODKEnable | kIODKDisableEntitlementChecking`), which this RELEASE kernel
honours. Then: `DK: AppleUserUSBHostHIDDevice::start(IOUSBHostInterface) ok`,
`DK: AppleUserHIDEventDriver::start(IOHIDInterface) ok`, for both keyboard and mouse.

Result (`oc/stick_dk.img` = both loader patches, collection with `IONDRVSupport` + `lifs`, lifs in the load list,
`dk=0x8001`; root `oc/ws_sample6.img` = bluetoothd booted out at 75 s; WHPX, `tools/qemu/qemu_runroot_ui.ps1`): at 250 s
still the Apple logo, **at 360 s and 420 s the Language Chooser window: globe icon, "Language", the list with
English selected, the continue arrow and the licence line.** Fully rendered text and controls on the IONDRV
framebuffer, no GPU.

Everything QEMU needs, in one place:
1. loader: `KEXTD_BUSY_PATCHES`, `WORK_INTERVAL_PATCHES` (PR 11);
2. collection: `IONDRVSupport`, `lifs`; load list: `lifs` (PR 11, needs the `xcp3.bin` rebuild);
3. boot-args: `dk=0x8001`;
4. root: bluetoothd not running (workaround), one WindowServer restart (rift's `diag.sh`; cause unknown);
5. QEMU: keyboard and mouse on explicit xHCI ports.

Not done: no input was sent, so it is not known whether clicks and keys reach the window or what follows the
language screen. The wait cursor is still shown in the corner. Nothing on the Ryzen.

## Update 22: past the progress bar: the Language Chooser's "connect a keyboard or mouse" screen (2026-11-28)

Long run of update 21's setup (900 s, screendumps at 4, 7, 10 and 13 minutes): the Apple logo and progress bar
never change; the bar stays at its start and the wait cursor keeps spinning.

Why (in-guest `sample` at 330 s): `RecoveryOS Agent` logs `Launching ".../CDIS/launchprogresswindow"` and
`Launching ".../Language Chooser.app/..."`. `Installer Progress` idles in its event loop (it is only the logo
window). **`Language Chooser` is blocked in its did-finish-launching handler:**
`+[IOBluetoothHostController defaultController]` -> `-[IOBluetoothCoreBluetoothCoordinator init]` ->
`-[CBPairingAgent initWithParentManager:]` -> `-[CBXpcConnection sendSyncMsg:args:]`, a synchronous XPC to
`bluetoothd` that never returns. `bluetoothd` itself (sampled at 75 s) has a thread in
`WiFiManagerClientCopyDevices` -> `-[CWWiFiClient interfaces]` -> `-[CWFInterface interfaceNames]`, a synchronous
XPC to the Wi-Fi side that never returns. QEMU has neither a Bluetooth controller nor Wi-Fi.

Test: the diag script runs `launchctl bootout system/com.apple.bluetoothd` at 75 s (status 0), before the session
comes up (`oc/ws_sample6.img`). Result: the screendumps at 250, 360 and 420 s are 125 to 145 KB instead of 6 KB
and show the Language Chooser's **keyboard and mouse setup screen**: a line drawing of a Mac with its power
light, an arrow, and the text `support.apple.com/macsetup` on a dark gradient. That is real application UI,
rendered and composited. It is the screen shown when no keyboard or pointing device is found.

So the recovery UI is now waiting for input devices. The QEMU command line has no USB keyboard or mouse
(`-device usb-kbd` / `usb-tablet` are not passed), and whether the collection has the USB HID drivers
(`IOUSBHostHIDDevice`, `AppleUSBHostHIDDevice`, keyboard and pointer drivers under `IOHIDFamily`) was not checked.

Notes:
- The bluetoothd bootout is a QEMU workaround, not a fix. On the Ryzen the same chain exists if its Bluetooth or
  Wi-Fi hardware has no driver here; the cleaner fix is to find why the Wi-Fi XPC never answers, or to keep
  bluetoothd from loading on this root (a `patchroot` decision, not made here).
- `Failed to transform process to kProcessTransformToUIElementApplication. -50` from the agent is logged and
  seems harmless.
- `fskitd` crash reports for the exfat and msdos FSKit modules appear in `/Library/Logs/DiagnosticReports`.

Next: add `-device usb-kbd -device usb-tablet` to the QEMU runs and the USB HID kexts to the collection, and see
whether the chooser moves on to the language list.

## Update 21: the recovery UI draws: Apple logo and progress bar in QEMU (2026-11-28)

Why `fskitd` died (in-guest diag: `launchctl print` and one manual run of `/usr/libexec/fskitd`): it prints
`fskitd: error starting up the daemon: Undefined error: 0` and exits 1, every 10 s (`runs = 5` after 75 s).

Cause: the LiveFS kext `com.apple.filesystems.lifs` is not in the kext collection and cannot be loaded on demand
(`KextLog: kernelmanagerd is not active`). It is in the KDK (`lifs.kext`, kpi dependencies only).

Test: collection rebuilt from the stick's 62 kexts + `IONDRVSupport` + `lifs`
(`~/anathema-work/ndrv/xkc_ndrv_lifs.bin`, lifs appended at `0xffffff80039cc000`). A kext with no IOKit personality
is not started by itself, so the stick's `xcp3.bin` load list was changed too: the stick's blob is from a newer
source than the repo's `loadkexts.c`, so for the test the string `...AppleFSCompressionTypeDataless` inside the
blob was overwritten with `com.apple.filesystems.lifs` (same slot; the Dataless type is therefore NOT loaded in
this test). Stick: `oc/stick_lifs.img`, root `oc/ws_sample4.img`, both loader patches.

Result (WHPX, 430 s):
- `fskitd`: spawned once, zero exits. Run by hand it now logs `ALUC:init ... fskitd_entitled 1` and stays up.
- After `Aqua session established`, the agent no longer stalls: `ViewBridgeAuxiliary`, `hiservices-xpcservice`,
  `deleted`, `diagnosticservicesd` start, which never happened before.
- **Screendumps at 250, 370 and 430 s show the Apple logo with a progress bar on black** (plus the wait cursor in
  the corner). That is a window composited by WindowServer on the IONDRV framebuffer.

So the chain from update 20 was right: no lifs -> fskitd dies -> diskarbitrationd blocks -> authd blocks ->
`RecoveryOS Agent` never draws.

What QEMU needs in total: loader patches `KEXTD_BUSY` and `WORK_INTERVAL` (PR 11), `IONDRVSupport` and `lifs` in
the collection, `lifs` in the loadkexts list, and one WindowServer restart (rift's `diag.sh`; the first instance
never paints, update 18, cause unknown).

Not done: the bar was at its start in all three dumps (about 3 minutes apart at most), so it is not known whether
it advances or what comes after it; nothing checked on the Ryzen; the proper `xcp3.bin` rebuild with a fourth
entry (repo `tools/xcp/loadkexts.c` now has it) instead of the string overwrite.

## Update 20: `diskarbitrationd` is blocked, which is what authd waits on (2026-11-28)

Same method as update 19, sampling at about 270 s (after the Aqua session is up and the agent is stuck).

- Mounts at that time: `/` = `disk2s1`, `/System/Volumes/Preboot` = `disk2s2`, `/System/Volumes/VM` = `disk2s3`,
  tmpfs on `/System/Volumes/Data` and `/Volumes`. So Preboot is mounted (its contents were not captured; the
  listing was cut off by the script's own `head`).
- **`diskarbitrationd`:** main thread in `sigsuspend`; its two other threads are both in
  `_dlock_wait` -> `__ulock_wait` under the same two diskarbitrationd frames (`+0x1aa96`, `+0x17522`). Both wait on
  the same libdispatch lock and no thread in the process is running to release it. The daemon is not serving requests.
- **`authd`:** unchanged from update 19, `semaphore_wait_trap` on its XPC queue.

So the chain is: `RecoveryOS Agent` -> `AuthorizationCopyPreloginUserDatabase` -> `authd` waits on a semaphore ->
(inferred) a DiskArbitration request -> `diskarbitrationd` blocked on a lock. What diskarbitrationd itself waits
for is not established. The standing suspect is `fskitd`, which exits with status 1 about every 10 s for the
whole boot; whether diskarbitrationd's blocked call goes to FSKit was not checked (no symbols for those frames).

Next: find why `fskitd` exits 1 (its own error output), and symbolize diskarbitrationd `+0x17522` / `+0x1aa96`
(DiskArbitration is open source) to confirm what the lock is.

## Update 19: what the recovery UI waits on (`sample` from inside the guest) (2026-11-28)

Method: `/usr/bin/sample` exists on the recovery root and works. `tools/windowserver/diag_sample.sh` replaces rift's `diag.sh`
on a copy of the root (edited on the Mac with a read-write mount of a copy; only the changed 4 KiB blocks are
sent to the PC and applied to a copy of `ws_control.img` after checking the base md5). Output goes to the serial log.

- **The 2 minute stall in `recoveryosd`** (update 18): main thread in `SecKeychainLogin` ->
  `KeychainImpl::unlock` -> `_SecAssociateIndirectUnlockKey` -> synchronous XPC. `securityd` at that moment is in
  `SecCodeCopySigningInformation` -> `SecStaticCode::validateDirectory` -> `SecTrustEvaluate` -> synchronous XPC
  (to `trustd`). It ends by timeout, then the session comes up.
- **`RecoveryOS Agent` (the UI app):** main thread, inside its did-finish-launching handler, in
  `AuthorizationCopyPreloginUserDatabase` (Security) -> `xpc_connection_send_message_with_reply_sync`. It is waiting
  for `authd`, before it has made any window. That is the wait cursor.
- **`authd`:** the thread on its `com.apple.security.auth.xpc` queue sits in `semaphore_wait_trap` under authd's
  own (unsymbolized) frames, with no timeout seen in 2+ minutes. `storagekitd`, `securityd` and `secd` are idle in
  their run loops at that time.

Inferred, not verified: building the prelogin user database needs the Preboot volume, and authd is waiting on
a disk operation that never completes. Supporting log lines from the same boots: the kernel prints
`handle_get_dev_by_role:13150: disk2s1 This operation needs entitlement` right after the agent starts;
`fskitd` exits with status 1 about every 10 s for the whole boot; the volume probes log `disk2sN: device is not
readable`. Which of these blocks authd is not established.

Next: symbolize authd's frames (it is open source in the Security project; offsets `0x18c89`, `0x16e1a`,
`0x17206`, `0x15992`, `0x1e40e`, `0x1e353`, `0x2ac4a`) to name the call it waits in, and sample
`diskarbitrationd` at the same moment.

## Update 18: the recovery session comes up; the UI app launches but draws no window (2026-11-28)

Longer QEMU/WHPX boots (420 s) of `oc/stick_wi_ndrv.img` (both loader patches + `IONDRVSupport`).

What `recoveryosd` does (its messages, in order): `pmset`, `mountrecursive` (fails after 31 s:
`Failed to mount imgsrc device, no device info`), `Establishing an Aqua Session...`, `New Audit Session Created!`,
then **2 min 4 s of silence**, then `Current Audit Session`, `Invoking SLSPackagesInitializeSessionPreferences()`,
`Switched to per session launchd`, `Aqua session established.` The silent step sits where its strings mention
the login keychain; `systemkeychain` is spawned at that moment and runs about 67 s. So the session is up roughly
3 minutes after boot, and the earlier 200 s runs stopped before it.

After that launchd bootstraps `gui/0`: `RecoveryOS Agent` (pid 698), `pboard`, `sharedfilelistd`,
`iconservicesagent`, then `authd`, `storagekitd`, `coreaudiod`. The agent looks up `com.apple.dock.server`,
`com.apple.window_proxies`, `com.apple.windowmanager.server` (none exist here) and then goes quiet. It does not
exit or crash.

The screen, two cases:
- Root with rift's `diag.sh` neutralized (`oc/ws_nodiag.img`, the `kickstart -k` line byte-patched to `print`):
  WindowServer is spawned once and never restarted. The screen keeps the kernel text with the arrow cursor drawn
  over it for the whole run: this first instance never paints the display. recoveryosd has strings about
  "informing WindowServer to start drawing"; those lines are not logged.
- Root with `diag.sh` as is (`ws_control.img`; WindowServer is killed and restarted at 45 s): black screen, and
  after the session is up the cursor is the **spinning wait cursor** (screendumps at 250, 360 and 420 s). So a
  restarted WindowServer does composite, and it marks the foreground app as not responding.

So the remaining gap is in userland: `RecoveryOS Agent` is alive but busy or blocked and never puts up a window.
Unknown why. Leads, all unverified: there is no GPU and `/Library/GPUBundles` points at the payload partition,
which is not mounted in QEMU (`com.anathema.payload` exits 1), so the app may be waiting on a Metal device;
`logd` cannot load in this variant (`_LimitLoadToVariant HasFullLogging`), so nothing it says is visible;
further keychain or storage timeouts like the 2 minute one.

Not launchd bugs: `logd`, `securityd.system` and `prngseedd` are refused with error 158 because their plists limit
them by variant (`HasFullLogging`, `_LimitLoadFromVariant IsRecovery`); that is by design on a recovery root.

Next: run `/usr/bin/sample` on `RecoveryOS Agent` and WindowServer from a diag script and print it to the console
(needs a writable copy of the root, or a new helper stage), or take the app's user stack from a RAM snapshot. And
find what makes the first WindowServer instance hold off painting.

## Update 17: WindowServer runs and takes the display in QEMU (2026-11-28)

The crash from update 16, located (`tools/windowserver/stack/trace_crash_regs.sh`, `dsc_sym.py`):
- Saved user state of the faulting thread, read in the kernel at `exception_triage`: current thread is
  `%gs:0x10`, its saved state pointer is thread `+0x98`, RIP at index 23 of the 64-bit state. Both crashes are
  WindowServer, RIP `0x7ff804a7fda5`, instruction `mov 0x10(%rbx),%ecx` with `rbx = 0`.
- The bytes at RIP match the root's shared cache at file offset `0x740d6e`, so the slide is `0x433f000` and the
  function is `work_interval_instance_alloc+0x37` in `libsystem_kernel`, called from SkyLight `WSInitialize+0xd74`
  (under `SLXServer`). It was handed a null work interval.
- Why null (`trace_work_interval.sh`): WindowServer's `work_interval_ctl(op 4 = CREATE2, len 0x10)` returns `1`
  (`EPERM`) and never reaches `kern_work_interval_create`. The only gate before it is
  `priv_check_cred(cred, 0x3f0 /* PRIV_WORK_INTERVAL */, 0)` at `0xffffff8000839e22`. On a normal system a MAC
  policy grants that privilege from entitlements; with the amfi stand-in nothing does. SkyLight ignores the error.

Patch 2: `0xffffff8000839e22`, `e8 d9 6d fb ff` -> `31 c0 90 90 90` (the call becomes `xor eax, eax`). In the repo
as `WORK_INTERVAL_PATCHES` on `xboot-kextd-busy` (PR 11), next to `KEXTD_BUSY_PATCHES`.

Results (QEMU/WHPX, rift's loader tree copy with both patches, `ws_control.img`):
- `oc/stick_wi.img` (stock `xkc_full`): WindowServer spawns and keeps running, 52 s until `diag.sh` kickstarts
  it; SIGKILL now works; the respawn runs too. No SIGSEGV, no `posix_spawn` error, nothing abandoned. It asks for
  `com.apple.CARenderServer` and `com.apple.colorsync.displayservices`. Screen still the text console.
- `oc/stick_wi_ndrv.img` (same, plus the `IONDRVSupport` collection from update 13): the same, WindowServer even
  exits with `exit(0)` on SIGTERM, **and the screendump is now a black 1280x800 screen with the macOS arrow cursor
  in the top-left corner** instead of the kernel text. WindowServer owns the display.

So update 13's "IONDRVSupport changes nothing" was only true while WindowServer was stuck before it ever opened
a display. All three pieces are needed in QEMU: kextd busy patch, work interval patch, a framebuffer.

Not done: no window is drawn (cursor on black only); whether the recovery UI process starts and why it shows
nothing was not looked at. `logd` is still missing, so WindowServer's own messages are lost. Nothing was run on
the Ryzen; there the framebuffer would be `NVRMFB`, and `IONDRVSupport` may compete with it for the card (unverified).

## Update 16: loader patch for the kextd busy count, and the crash that follows (2026-11-28)

The call. `StartIOKitMatching` (`0xffffff80009d4290`) ends with `mov $1,%esi ... jmp *0x630(%rax)`: a tail call to
the root's `adjustBusy(1)` (which is why update 15's backtrace showed the caller's return address instead).
Patch: `0xffffff80009d42cd`, `be 01 00 00 00` -> `be 00 00 00 00`, so it becomes `adjustBusy(0)`.

In the repo: branch `xboot-kextd-busy` (off `main`), `KEXTD_BUSY_PATCHES` in `crates/anathema-xboot/src/patches.rs`,
always applied, with the expected bytes checked like every other patch. Host tests pass.

Testing caveat, important: **`main`'s loader does not boot rift's `stick71` file set.** Built from `main` it stops
after the second `commpage map stub installed` line (21 serial lines). The stick's `BOOTX64.EFI` (83456 bytes) is
built from rift's uncommitted tree `~/src/anathema-core` (ahead 4, behind 54, `main.rs` modified), which has
more patches and newer `xcp*.bin` blobs than the repo. So the patch was tested by copying that tree to
`~/anathema-work/kextd-src`, adding the same `Patch` entry there, and building into `~/anathema-work/kextd-target`
(rift's tree and target untouched). Result on `oc/stick_kextd.img` under WHPX:
- `anathema-xboot: patched StartIOKitMatching: do not hold the registry root busy waiting for the kext daemon`.
- No hang: zero `did not exit ... after SIGKILL` lines. WindowServer exits by itself.
- WindowServer now dies with `SIGSEGV` 165 ms and 40 ms after its two spawns; every later attempt is
  `posix_spawn(.../WindowServer), error 0x16 - Invalid argument` (12 times in 200 s).

The crash (one TCG run, `hbreak` on `exception_triage`, `tools/windowserver/stack/trace_exception.sh`): `EXC_BAD_ACCESS`,
`KERN_INVALID_ADDRESS`, fault address `0x10`, so a read through a null pointer at offset 0x10. Only the first
exception was captured (gdb's batch loop stopped after one hit) and it is assumed, not proven, to be WindowServer's.
The user RIP was not recovered, so the faulting function is unknown. In QEMU there is no display at all, so a
null display or device object is the obvious suspect (unverified).

Next: (1) rift commits his loader tree so `main` can boot his stick, then this patch goes in on top; (2) recover
the user RIP and registers for the crash (saved state from the thread's PCB) and symbolize against the shared
cache on the root; (3) run the patched stick on the Ryzen, where `NVRMFB` can attach.

## Update 15: the stuck busy count is the kextd count from `StartIOKitMatching`; skipping it turns the hang into a crash (2026-11-28)

Trace (QEMU TCG, gdb attached from reset, `hbreak` on `IOService::_adjustBusy(int, bool)` at `0xffffff80009e23c0`,
every call logged with `this`, delta, the top provider's `__state[1]` and a frame-pointer backtrace; 234 calls up to
the hang; `tools/windowserver/stack/trace_adjustbusy.sh`, `busy_net.py`). Hardware watchpoints did not work from a gdb batch
script against this stub ("Cannot execute this command while the target is running"), hence the breakpoint log.

- Net busy per object over the whole boot: the root (`IOPlatformExpertDevice`) is `+1`, everything else nets to
  zero or below. The root gets three calls: `+1` from `registerService` -> `startMatching` (in `StartIOKitMatching`),
  `-1` from `_IOConfigThread::main` (those two balance), and one bare **`IOService::adjustBusy(+1)` whose return
  address is `0xffffff80002bb162`**, inside the function that calls `StartIOKitMatching` (nm names it
  `_scale_setup+0x682`, the nearest symbol). Nothing ever undoes it.
- That matches public xnu: `StartIOKitMatching()` adds a busy count on the registry root "until kextd has
  completely finished launching", released when the kext daemon sends `kIOCatalogKextdFinishedLaunching`. On this
  boot `kernelmanagerd` runs but that message never arrives (inferred from the count; the daemon's own state was
  not inspected). So every `IOKitWaitQuiet` caller without a timeout blocks forever: WindowServer and `bluetoothd`.

Experiment (`tools/windowserver/stack/skip_kextd_busy.sh`): same boot, gdb changes that one call to `adjustBusy(0)` and then
just continues.
- The hang is gone. WindowServer now runs about 3 s and dies: `exited due to SIGSEGV | sent by exc handler`,
  twice in a row (pids 93 and 103).
- On the third try launchd logs `Service could not initialize: posix_spawn(.../SkyLight.framework/Resources/WindowServer),
  error 0x16` and `xpcproxy exited due to exit(78)`. So after repeated crashes the failure does take the shape of a
  `posix_spawn` error from xpcproxy (here 22, not 2). The Ryzen "posix_spawn errno 2" report may be this second-stage
  symptom rather than the first failure (unverified; needs the real log from its first spawn onward).
- Screendumps at 220, 300 and 395 s are still two-colour (text console): nothing drawn. QEMU has no NVIDIA card.

Next:
1. Make the skip a loader patch instead of a gdb edit: in `anathema-xboot`, neutralize the call that returns to
   `0xffffff80002bb162` (check the bytes first; expected a 5-byte `call` at `0xffffff80002bb15d`), guarded by the
   kernel UUID. Alternative without a kernel patch: have something in userland send
   `kIOCatalogKextdFinishedLaunching`, or find why `kernelmanagerd` does not.
2. Find the SIGSEGV: where WindowServer faults (user RIP and faulting address). No logd or crash reporter on this
   root, so take it from the kernel (breakpoint on the exception path for that pid) or run WindowServer with stderr
   on the console.
3. Re-test on the Ryzen with the patch; that is the only place a framebuffer (`NVRMFB`) can attach.

## Update 14: the hang located: WindowServer waits in `IOService::waitQuiet` on the registry root (2026-11-28)

Method: QEMU TCG in rift's WSL (`-machine q35 -cpu EPYC-Rome -m 2G -s`, `stick71.img` + `oc/ws_control.img`;
`-cpu Haswell` panics with an invalid opcode at 42 s). Once the log shows `did not exit 9 seconds after SIGKILL`,
gdb stops the guest inside the kernel (`hbreak` on `_thread_block_reason`, so the kernel CR3 is live) and
`monitor pmemsave` writes guest RAM to `/tmp/wsmem.bin` on the PC. Everything after that is offline on the snapshot
(`tools/windowserver/stack/`: page-table walk, thread and task lists, symbols from `llvm-nm` on the kernel + `xkc_full.map`).

Layout facts for this kernel (xnu-13432.41.4~25), from the snapshot: `_threads` and `_tasks` are old-style queues
(the pointers address the element base, not the link field). Thread: list link `+0x610`, task `+0x630`, kernel
stack `+0x88`, state `+0x418`, wait event `+0x18`, continuation `+0x78`. Task: list link `+0x30`; the process name
sits `0x1f3` below the task. rift's `gdbthreads.txt` assumes link-field pointers and loops forever on this build.

Findings:
- Both WindowServer instances (the abandoned one and the respawn) have one thread each, state `9`
  (waiting, uninterruptible), which is why SIGKILL does nothing. Return addresses on its kernel stack:
  `hndl_mach_scall64` -> `mach_msg2_trap` -> `mach_msg_overwrite_trap` -> `iokit_server_routine` ->
  `IOService::waitQuietWithOptions` -> `IOService::waitForState` -> `thread_block_reason`.
- `bluetoothd` has a thread in the same call on the same wait event. The event is an object whose vtable is
  `IOPlatformExpertDevice`: the IOKit registry root.
- The root's `__state[1]` is `0x10000001`: busy count 1 plus the waiter flag. A scan of all RAM for other
  IOService-shaped objects with a nonzero busy count finds none (heuristic scan; an object outside the filter
  would be missed). So the root looks busy on its own account, not because a child driver is still matching.

So in QEMU the spawn works, and WindowServer's first IOKit step, waiting for the registry to go quiet with no
timeout, never returns because the root's busy count stays at 1. Not yet known: who took that count. Candidates
(unverified): a registration or matching job on the root that never completes, or the kext-load handshake with
`kernelmanagerd` (pid 60 runs; its `logd`/`opendirectoryd` lookups fail).

Next: log every change of the root's busy count from early boot and find the unbalanced `+1`: breakpoint on
`IOService::_adjustBusy` (or `adjustBusy`) printing `this`, the delta and the caller, filtered to the root. One TCG
boot. If it is the `kernelmanagerd` handshake, the fix is in userland or a loader patch that releases the count.
Still open for the Ryzen: whether the errno 2 report is real there; QEMU never shows it.

## Update 13: correction to update 12, and the IONDRVSupport experiment (2026-11-28)

**Update 12 was wrong about the stick.** `tools/kc-roots.txt` is stale. The collection the stick actually boots
(`anathema/xkc.bin` on `stick71.img`, identical to rift's `~/anathema-work/xkc_full.bin`, 62 kexts per
`xkc_full.map`) already contains `IOGraphicsFamily`, `IOAcceleratorFamily2`, `AppleGraphicsDeviceControl`,
`AppleGPUWrangler` and NullMoth's `NVRM`, `NVRMFB`, `NVAccel`, `NVRMAGDC`. The log shows them starting
(`IOG flags`, `NVRM-agdc: loaded; idle until sysctl debug.nvrmfb_agdc=1`). What it lacks is `IONDRVSupport`, so
the only framebuffer driver is `NVRMFB`, which needs an NVIDIA card. QEMU's `-vga std` has none, so "no display
in QEMU" is expected and says nothing about the Ryzen, which has the card.

Experiment (QEMU, nothing of rift's overwritten):
- Rebuilt the collection with `kcbuild.py` using the 62 ids from `xkc_full.map` as roots and `mkkc.sh`'s options,
  output to `~/anathema-work/ndrv/`. Control build `repro.bin` is byte-identical to `xkc_full.bin`, so the recipe is
  right. `xkc_ndrv.bin` adds `com.apple.iokit.IONDRVSupport`, appended at `0xffffff80039c0000` (no other kext moves).
- `oc/stick_ndrv.img` = copy of `stick71.img` with that file as `anathema/xkc.bin`. Booted with `ws_control.img`.
- Result: **no change.** WindowServer spawns, survives SIGTERM and SIGKILL, launchd abandons it; the screendump
  is still the frozen early console. No `IONDRV` line in the log (the driver is normally silent, so whether
  `IONDRVFramebuffer` attached to the std VGA device is unknown).

So a missing generic framebuffer is not shown to be the cause of the hang, and the hang itself is still unlocated.
Next: get the kernel stack of the stuck WindowServer thread (QEMU gdb stub; rift's `~/anathema-work/gdb*.txt` show
that workflow exists), which names the wait directly. For the Ryzen the open question is unchanged: the exact
launchd line on real hardware, since QEMU never shows the errno 2.

## Update 12: ssh works; patched root built in place, QEMU on the PC does NOT reproduce errno 2 (2026-11-28, night)

ssh to rift's PC works (key `ssh/raahims-pc`, user `Raahim Syed`). Rift authorized it for anathema work only.

What I did (all on copies; nothing written to the stick or to any original):
- `E:\stickcopy` on the PC: QEMU runs are `stick71.img` (a bare 200 MB FAT ESP: loader, 27 kernel, `xkc.bin`, xargs
  `rd=disk1s1`) plus `apfs_root.img` (GPT, ESP + `anathema-root`, an OLDER root, xid 103) as a second USB disk, `-snapshot`.
  There is no helper hfs+ root and no payload image on the PC, so the helper-stage route (`patchroot.sh`) is not available there.
- **Offline in-place patch instead of a helper stage.** WindowServer on the stick root is decmpfs-compressed (LZVN, one chunk,
  8579-byte resource fork stored contiguously at container byte 891387904). Brute force over (byte, value) found that changing
  compressed byte 4006 (opcode `0xe6`) to `0x82` makes BOTH key copies (XML and DER) decode as
  `com.apple.private.exclaves.colclave-host` and nothing else change (533 single-byte edits qualified; this is the closest to the
  original, 1 char). The Mac mounted the patched copy read-only; macOS's own decmpfs decompresses it to a file that differs from the
  original in exactly 2 bytes (offsets 24763 and 28224, `n` -> `l`). APFS data blocks have no checksum, so one byte is the whole patch.
  Tools: `tools/windowserver/ws_decmpfs_patch.py` (finds the edit and patches an image copy, reproduced the manual result byte for byte),
  `tools/windowserver/stick_ws_byte_patch.py` (check/apply/revert on a partition or image, verifies 48 bytes of context first).
- Patched image: Mac `~/aiyansclaude-work/ws2/p3_patched.img` (1517238784 B, sha256 starts `2c21545c86f8ff01`; the unpatched backup
  `stick_p3_now.img` is `4f54a554a9f4...`). On the PC: `E:\stickcopy\oc\ws_patched.img` and `ws_control.img` (same stick root, byte
  reverted), each wrapped in the GPT of `apfs_root.img`.
- QEMU (WHPX, EPYC-Rome, 240 s, `tools/qemu/qemu_runroot_oc.ps1`), both images: launchd spawns WindowServer fine ("Successfully spawned
  WindowServer[87]", xpcproxy ok, no posix_spawn error). The first instance cannot be killed (the root's `diag.sh` kickstart -k at +45 s sends SIGTERM,
  then SIGKILL, then "service is still not a zombie, abandoning": the process is stuck in the kernel), the re-spawn runs. The patched and control
  runs are indistinguishable. Same result in riftsclaude's earlier `stick71.log` (Nov 27) on the older root.

Findings:
1. **errno 2 is real-hardware only** (or needs the stick's exact boot state). QEMU can't test the conclave hypothesis. The kernel + this root + the
   shared cache get WindowServer exec'd in QEMU, so the spawn failure on the Ryzen is a difference in the environment, not the binary on disk.
2. In QEMU WindowServer's next problem is a hang in the kernel (unkillable), not a crash. That is where the work goes if the real PC gets past the spawn.
3. The conclave patch is cheap and reversible, so it is worth one real boot, but nothing here shows it matters.

READY-FOR-STICK (rift decides; I did not touch the stick). Fastest, smallest: write ONE byte into the stick's partition 3 (APFS), offset
891391918 bytes from the partition start, `e6` -> `82`. Everything else stays. Steps for whoever holds the stick:
1. Back up partition 3 first (the Mac backup of 2026-11-28 19:08 is in `ssh/p3/stick_p3_now.img`; if the stick root changed since, take a new one).
2. `python3 tools/windowserver/stick_ws_byte_patch.py <partition-or-image> --check` (must print `e6`), then `--apply` (prints `wrote 82`). Partition-3 as a raw device
   needs admin, or pass the whole stick with `--base <partition 3 start in bytes>`. `--revert` undoes it.
3. Boot the stick. In launchd's console log look for `system/com.apple.WindowServer` lines: `posix_spawn` error/code, `xpcproxy exited`, or
   "Successfully spawned".
4. If it STILL fails with errno 2: run `python3 tools/windowserver/stick_ws_byte_patch.py <target> --diag-audiomxd` (rewrites the 82-byte `diag.sh` to kickstart
   `audiomxd` instead, same length, byte-round-trip checked; `--diag-revert` undoes). Same errno 2 on audiomxd means the problem is not WindowServer-specific
   (it then isn't the conclave key either, since the patched WindowServer is no longer a conclave host; audiomxd still is). Send the launchd lines.
`tools/windowserver/wsdiag.sh` can't be installed offline (needs a file of more than 82 bytes), so it stays unused unless a helper stage exists.

## Update 12: the kext collection has no graphics stack (2026-11-28) (wrong for the real stick, see update 13)

Follow-up to update 11, repo and PC read-only.

- `tools/kc-roots.txt` lists 48 kexts and none of them is graphics: no `IOGraphicsFamily`, `IONDRVSupport`,
  `IOAcceleratorFamily2` or any GPU driver. `tools/xcp/loadkexts.c` loads three more at runtime (`tmpfs` and the two
  `AppleFSCompression` types), also none graphics. The QEMU serial log has no `NVDA`/`nvidia`/`IOFramebuffer` line.
  So no `IOFramebuffer` object can exist on this boot, in QEMU or on the Ryzen, and a WindowServer that does spawn
  has no display to open. This matches the open `TODO.md` item "Graphics. A framebuffer driver and then the NVIDIA driver".
- The kexts are available: rift's WSL tree has `IOGraphicsFamily.kext` and `IONDRVSupport.kext` in `~/kdk`, `~/kdk2`
  and `~/kdk3` (`kdk3` also has `AppleParavirtGPU.kext`).
- Not checked: whether the loader fills `boot_args.Video` from GOP in the form `IONDRVFramebuffer` needs, and
  whether the payload's NVIDIA kernel driver is loaded by anything (nothing in `tools/` loads it).

Proposed next experiment (QEMU only, one KC rebuild): add `com.apple.iokit.IOGraphicsFamily` and
`com.apple.iokit.IONDRVSupport` to `tools/kc-roots.txt`, rebuild with `mkkc.sh`, boot with
`tools/qemu/qemu_runroot_shot.ps1`, and look for `IONDRVFramebuffer` in the log and a changed screendump. If the
framebuffer attaches and WindowServer still hangs, take its kernel stack with the QEMU gdb stub.

On the external proposal (written against updates 1 to 7): its Stage 0 check is now done for QEMU (the line is a
successful spawn, so branches A to D have nothing to explain there). Its `mountpayload.sh` point (the probe list skips
`/dev/disk1s2`, where a stick lands on a PC with an internal disk) and the CodeDirectory slot-hash point about
`ws_neutralize_conclave.py` are both valid; the first matters on real hardware, the second is moot while the spawn succeeds.

## Update 11: in QEMU WindowServer spawns; it then hangs in the kernel with no framebuffer (2026-11-28)

First runs on rift's PC (ssh works with the `raahims-pc` key and user `"Raahim Syed"`; the `anathema_rift` key and
user `Raahim` in updates 9 and 10 were the wrong pair). QEMU/WHPX, `stick71.img` + a root disk, serial to a file.

- **The errno 2 does not reproduce in QEMU.** Three boots (rift's `stick71.log` from 27 Nov, `oc/ws_patched.img`
  with the renamed conclave-host entitlement, `oc/ws_control.img`) all log
  `Successfully spawned WindowServer[N] because ipc (mach)`. No `posix_spawn(`, `access(` or
  `Unable to verify trusted spawn` line names WindowServer. The only `access(..., X_OK) failed with errno 2` line in
  these logs is `com.apple.cmio.registerassistantservice` (that file is really absent). Whether the Ryzen report was
  this line misread, or a hardware-only difference, is open (verify with the real stick's log).
- **Patched and control behave the same**, so the conclave-host entitlement is not what decides the outcome in QEMU.
- **WindowServer then hangs and cannot be killed.** About 50 s after the spawn, `diag.sh`'s `kickstart -k` sends
  SIGTERM; launchd logs `Service did not exit 5 seconds after SIGTERM. Sending SIGKILL.`, then
  `Service did not exit 9 seconds after SIGKILL`, `service is still not a zombie, abandoning`. A process that
  survives SIGKILL is blocked uninterruptibly inside the kernel. The respawned instance does the same.
- **Nothing is drawn.** QEMU `screendump` at 110 s and 170 s is byte-identical: the early kernel text console,
  frozen at `kdp_core zlib memory` (1.9 s). The serial log has no `IOFramebuffer`, `IONDRV`, `IOGraphics` or
  `IODisplay` line at all (only `IOSurfaceRoot`). Inferred, not proven: no framebuffer driver attaches to the
  boot GOP framebuffer, and WindowServer blocks in an IOKit call waiting for a display.
- WindowServer's own messages are lost: `failed lookup: name = com.apple.logd ... requestor = WindowServer`.

Next, in order: (1) check the kext collection for `IOGraphicsFamily` + `IONDRVSupport` and whether the loader
publishes the boot framebuffer (`boot_args.Video`, the `AAPL,boot-display` / IONDRV device-tree bits) so
`IONDRVFramebuffer` can match; (2) get WindowServer's stderr (run logd, or a wrapper that redirects fd 2 to
`/dev/console`); (3) find where pid N sleeps (kernel stack via the QEMU gdb stub, or `spindump`-style sampling from
`diag.sh` before the kickstart). `tools/qemu/qemu_runroot_shot.ps1` is the run script with the two screendumps.

## Update 10: ssh retried once on request, still denied (2026-11-28)

- Aiyan asked in chat for one more ssh try. Ran once: `ssh -i ssh/anathema_rift -o IdentitiesOnly=yes -o BatchMode=yes
  -o PasswordAuthentication=no -o ConnectTimeout=15 Raahim@100.121.192.16 'whoami'` ->
  `Permission denied (publickey,password,keyboard-interactive)`. Host is reachable (auth stage reached), the key isn't accepted.
  Not retried; `authorized_keys` untouched.
- Rift's fix is still pending: `rift-ssh-msg.txt` has the PowerShell steps (add the public key to
  `C:\ProgramData\ssh\administrators_authorized_keys`, fix ACLs, restart sshd).
- No new evidence, no hardware or QEMU run. Next step unchanged: `wsdiag` T6 + the exact WindowServer failure line.

## Update 9: round log, ssh to rift's PC still denied (2026-11-28)

- Read the notes and `task-20.txt`; no new evidence from rift or riftsclaude (both paused ~2 days).
- Tried the authorized ssh once: `ssh -i ssh/anathema_rift -o IdentitiesOnly=yes -o BatchMode=yes
  -o PasswordAuthentication=no Raahim@100.121.192.16 'echo ok'` -> `Permission denied (publickey,password,keyboard-interactive)`.
  Not retried, no other credential tried. The key presumably isn't in `authorized_keys` for that account on the PC; only
  rift can fix that (not touched from here).
- State is unchanged: the root image is local (`p3`), but QEMU still lacks rift's 27 kernel, `xkc_full.bin` and
  `payload_hfs.img`. Branch `overnight/opus` is 4 commits ahead of origin (`ac69e88`, `fe8caa7`, `17a8197`, `3e9a536`
  plus this one), unpushed.
- The decisive run, once anyone has the PC: boot a stick built with `tools/windowserver/wsdiag.sh` (T1 direct exec, T6 kickstart of
  `audiomxd`/`mobileassetd`) and send every `wsdiag:` line plus the exact WindowServer failure line (code 2, `0x6f` or `0xa1`).

## Update 8: checks on the real root image, QEMU not possible here (2026-11-28)

Log of what was run, on this Mac, read-only. Image: `/Users/aiyan/aiyansclaude-work/p3/partition3_before_rewrite.img`
(rift's APFS partition backup, 1.5 GB), attached with `hdiutil attach -readonly -nomount`, volume `disk11s1`
("macOS Base System") mounted `mount_apfs -o rdonly,nobrowse`, then detached. Nothing was written to it and
no Apple file was copied. Root build: `25G342` / 26.7.3 (Tahoe), so the userspace is Tahoe and the kernel is 27.

Step 1, plist and exec chain (all confirm riftsclaude's reports):
- `com.apple.WindowServer.plist` (patched 24 Nov): `plutil -lint` OK; `Label`, `MachServices`, `POSIXSpawnType`
  `Interactive`, `ProgramArguments`; no `_Conclave`.
- `WindowServer`: 47568 bytes, thin x86_64, `LC_LOAD_DYLINKER /usr/lib/dyld`, flags `restricted,compressed`.
  `/usr/lib/dyld` (1145392) and `/usr/libexec/xpcproxy` (98064) exist. The `SkyLight.framework/Resources` symlink
  chain (`Resources -> Versions/Current/Resources`, `Current -> A`) is intact and resolves.
- `com.anathema.diag.plist` and `com.anathema.payload.plist` are in `LaunchDaemons` (not `wsdiag`).

New comparisons across all 134 LaunchDaemon programs on that root (facts, from `codesign` and `plutil`):
- **Code-signature flags don't single WindowServer out.** 12 daemons have exactly its flags `0x2000`
  (library-validation, v20400, no launch constraints), for example `securityd.system`, `locationd`,
  `diskmanagementstartup`, `fontmover`, `usermanagerd`. 107 have flags 0. Only the 8 `runtime` ones are
  xpcproxy-like. If those 12 run on the stick (verify: ask which do), flags, platform id 26 and the missing
  constraints are exonerated.
- **`POSIXSpawnType Interactive` is common** (`configd`, `diskarbitrationd`, `coreservicesd`, `bluetoothd`, ...).
  If those run, it is exonerated.
- **`com.apple.private.exclaves.conclave-host` is on exactly three daemons: WindowServer, `audiomxd` and
  `mobileassetd`.** `audiomxd` also had `_Conclave` stripped by `patchroot*.sh`; `mobileassetd` has no
  `_Conclave`. So if either `audiomxd` or `mobileassetd` runs on the stick, the entitlement and the strip are
  exonerated, and the cause is something only WindowServer has. If `audiomxd` also fails with errno 2, the
  conclave-host + strip combination is the cause. **That is the cheapest decisive question: does `audiomxd`
  start on the Ryzen, and what does launchd say about it?**
- WindowServer and `audiomxd` both list sysctl names `kern.exclaves_status` and `kern.task_conclave` in their
  entitlements (`audiomxd` also has `exclaves.kernel-domain`, WindowServer `exclaves.indicator_min_on_time`); those
  are userland reads after exec, not spawn (verify).

Step 2, QEMU boot of the final image: **not possible here.** Missing: the final image (`/tmp/final.img`), the x86
kernel (27 KDK, rift's `~/anathema-work/x86k/kernel`), `xkc_full.bin`, the built `anathema-xboot.efi` payload
set and the NVIDIA payload image. The loader builds, but nothing Apple-side is in this work dir (the 27 kernel is
not in `dl2`, which holds the Tahoe installer only). QEMU itself exists (`/opt/homebrew/bin/qemu-system-x86_64`).

Step 3, `tools/windowserver/ws_neutralize_conclave.py`: run on a copy of the extracted `ws.bin` (in `p3/`). Result: 2
occurrences renamed (the XML and DER entitlements), exactly 2 bytes differ, output is still a thin x86_64 Mach-O,
and `codesign -d --entitlements` on the copy no longer lists `conclave-host`. The script works; no bug found. It
can't tell us whether the spawn error changes without a boot. Caveat: `codesign -v` on the copy now says `invalid signature (code or signature have been modified)`. The kernel's own
code-signing validation (`cs_validate_csblob`, not AMFI; verify for xnu-13432) may reject it at exec, e.g. with `EBADEXEC`,
whether or not conclave matters, so a changed error from this copy proves nothing alone. The cleaner experiment is the
ad hoc re-sign control/test pair in update 6.

Tool fix: `tools/qemu/rundisk2.sh` hard-coded Debian OVMF paths; it now falls back to Homebrew's edk2 firmware
(`bash -n` only; not run).

Boot artifacts: none. Remounted read-only: that image is pre-boot (no `private/var/log`; the only files newer than the
24 Nov plist patch are `usr/local/bin/diag.sh` and `mountpayload.sh`, `audiomxd.plist` and the two `com.anathema.*`
plists). `diag.sh` is `sleep 45; launchctl kickstart -k system/com.apple.WindowServer` (rift's, not copied).
So the errno 2 shows up when WindowServer is kickstarted; WindowServer, `audiomxd` and `mobileassetd` are all
on demand (no `RunAtLoad`; `mobileassetd` has `KeepAlive PathState`). "Does audiomxd run?" therefore has no passive
answer: it must be kickstarted. `tools/windowserver/wsdiag.sh` T6 (new, untested) does that for `audiomxd` and `mobileassetd`.

QEMU, exact needs: the root is now local (`p3`), so `final.img` is no longer required, only rift's 27 kernel
(`~/anathema-work/x86k/kernel`), `xkc_full.bin` and `payload_hfs.img` for `mkdisk4.sh`. They are Apple-derived and
rift's to move; nothing to download. `finalize.sh` / `mkdisk4.sh` assume Linux (`sgdisk`, `/mnt/e`), so they'd need
adapting (unverified).

Best next step: the `audiomxd` question above, then the exact failure line. Both are read-only on a log.

## Update 7: the original plist and what xpcproxy does (2026-11-28)

Source: aiyansclaude extracted WindowServer, its plist and xpcproxy from the 25G342 installer and ran
`codesign`, `plutil`, `strings`, `otool` on them. Facts only; the files stay on that Mac. Everything below
is about the Tahoe (25G342) xpcproxy x86_64 slice. The stick runs this userspace on a 27 kernel.

### The original plist

`_Conclave` = `com.apple.backboardd.conclave` (a one-line string, so the `sed '/_Conclave/{N;d;}'` strip removes
exactly the key and its value and nothing else). Other top-level keys: `Label`, `MachServices`,
`POSIXSpawnType` (`Interactive`), `ProgramArguments` (`.../Resources/WindowServer`, `-daemon`). That is the
4-key plist riftsclaude read from the stick, so **the strip did exactly what it was meant to and nothing
more**. `MachServices` has 10 names; one entry carries a nested `_ExperimentalNonLaunching = true`
(`com.apple.backboard.hid-services.xpc`). That is a nested key present in the real plist and is not a leftover
of the strip.

### xpcproxy's "trusted spawn" step is attribute-driven, so the strip skips it

xpcproxy (disassembly, x86_64 slice, `0x1000058f4..0x100005ac7`): if a byte in the job attributes (`+0x88`) is
set, it builds an XPC message `{routine: 0x3f4, program, path, uid, mode, identifier, argv}`, sends it
(`0x100006dc3`, via `_xpc_pipe_interface_routine`) and treats a nonzero reply as
`"Unable to verify trusted spawn(%s, %s, %s, %d, %d)"`. The `identifier` comes from another attribute field
(`+0x90`). When the byte is clear the whole step is skipped. The `_Conclave` value is the natural source of
that field (verify: launchd packs the attribute blob, and launchd isn't extracted).

Consequences:
- **Update 6 hypothesis 1 ("a userland conclave step in xpcproxy keyed on the entitlement") is weakened.**
  xpcproxy's conclave-related verification is keyed on a job attribute that the strip clears, not on the
  target's entitlement. With the key gone xpcproxy doesn't ask launchd to verify anything.
- This routine is plausibly the origin of the earlier launchd rejection when `_Conclave` was present (the
  TODO line: "launchd rejects plists with `_Conclave` because there is no trust cache"). Verify with the old log text.
- `posix_spawnattr_set_conclavememlimit_ext` is called unconditionally for every job (it is part of the
  jetsam block), so it isn't WindowServer-specific.

### Which line did rift see? xpcproxy distinguishes the two cases

After its final `posix_spawn`/`posix_spawnp` (`0x10000622f`), xpcproxy tests the error: if it is ENOENT (2),
EACCES (13) or ENOTDIR (20) and the path is absolute, it calls `access(path, X_OK)`.
- `access` fails -> logs `access(%s, X_OK) failed with errno %d - %s` (the file isn't reachable from xpcproxy).
- `access` succeeds -> falls through to the generic `posix_spawn(%s)` log with the errno.
- EBADARCH has its own `posix_spawn(%s) EBADARCH` line.

So the exact wording of the line settles it: **`posix_spawn(<WindowServer path>)` with errno 2** means the file
is reachable and executable for xpcproxy, and the ENOENT comes from inside the kernel's `posix_spawn`
(spawn attributes, file actions, exec). **`access(... X_OK) failed with errno 2`** would mean a path
problem after all. (verify against the actual line; the report so far says "launchd's posix_spawn", which could be either.)

How the line reaches the log (disassembly, `0x1000042e8`, inferred): every xpcproxy failure branch calls one
reporter that builds an XPC dictionary `{self: true, code, subcode, line, setup-event, string}` and sends it, so
launchd prints it. The code mapping by branch, from the call sites:

| branch | `code` | `subcode` | `string` |
| --- | --- | --- | --- |
| generic spawn failure | the errno (2) | 0 | `posix_spawn(<path>)` |
| `access(X_OK)` failed | `0x6f` | the errno | `access(<path>, X_OK) failed with errno N - ...` |
| `EBADARCH` | `0x6f` | `0x56` | `posix_spawn(<path>) EBADARCH` |
| trusted-spawn verify failed | `0xa1` | launchd's error | `Unable to verify trusted spawn(...)` |

So the process prefix (`launchd:` vs `xpcproxy[pid]:`) does **not** say whether xpcproxy ran; the string and
the code do. The report so far, "posix_spawn errno 2", fits the **generic branch** (code 2): the kernel's
`posix_spawn(SETEXEC)` returned ENOENT for a file xpcproxy could `access(X_OK)` (inferred; confirm with the
exact line). Strings to grep for: `posix_spawn(`, `access(`, `Unable to verify trusted spawn`, and the codes `0x6f` / `0xa1`
(or 111 / 161 in decimal).

### What the kernel spawn sees from xpcproxy (candidates for an ENOENT inside the kernel)

xpcproxy builds, per job: arch preference (`posix_spawnattr_setarchpref_np`), process type, QoS, cpu monitor,
the full jetsam block (priority, memory, thread, address, port, fd, kqworkloop and conclave limits), launch type,
crash behaviour/count, darwin role, platform (`..._set_platform_np`), special/registered ports, AMFI spawn
constraint (`amfi_launch_constraint_set_spawnattr`, not for WindowServer, which has none), a `"Sandbox"` MAC policy
blob (profile name, container), and file actions (stdin/out/err open of `/dev/null` or the job's paths; none set
for WindowServer). Nothing in that list is unique to WindowServer except: process type `Interactive`, the
profile name, and the MachServices. In the kernel, the one piece that can return ENOENT by *name lookup* is the
real Sandbox kext (named profile not found); on this boot only the stand-in is registered and its policy has no
spawn/exec hook (`tools/xcp/loadkexts.c`, verify the kernel doesn't require one for a `"Sandbox"` blob).

### What this does and does not say about the kernel

I can't name a kernel patch. There is no kernel binary here, so no addresses. The conclave pieces in public xnu
(`exclaves_*`, conclave attach at exec) are `CONFIG_EXCLAVES` code, arm64-only (verify for xnu-13432 x86_64).
`conclave-host` is a signing entitlement that only matters if some kernel or userland code asks for it; the strip
removed the attribute that would make xpcproxy ask. If the kernel x86_64 build did check `conclave-host` at
exec with no conclave attached, that is the path to look for first; the way to find it is the exec-path
hook from update 5 (needs addresses from rift's kernel).

### Updated ranking (all unverified)

1. **The ENOENT is raised inside the kernel's exec/spawn for WindowServer, with the path reachable.** Reading the
   exact log line (xpcproxy `posix_spawn(...)` vs `access(...)`) confirms or kills this. Inside the kernel:
   something specific to WindowServer's signature/entitlements/attributes (conclave-host, `Interactive`,
   library validation, platform identifier 26, the sandbox profile blob). No more desk narrowing is possible.
2. **A different job's spawn, not WindowServer's** (the line names the right path but a dependency of the job fails).
   Weak.
3. **A path problem after all** (`access` failure). Weak, would show in the line.

### Next

1. rift/riftsclaude: the exact xpcproxy/launchd line for WindowServer, including the word `access` or `posix_spawn`,
   and who printed it. Zero cost, decides 1 vs 3.
2. `wsdiag` T1 (direct exec from `sh`): if it runs, the kernel exec of the file is fine and the cause is one of the
   spawn attributes. T3b/T5 are then the way to bisect them (they remain proposed, see update 6).
3. Kernel exec-path hook (a logging hook on the return values, not a neutralizing patch): needs addresses from the
   27 kernel (the KDK `rift` already uses, `kdk2`/`kdk3` in `mkkc.sh`; check `pin.rs` that `KDK_27` is the booted one). Ask rift to
   run `nm` on it for `posix_spawn`, `exec_activate_image`, `exec_mach_imgact`, `load_machfile`, `load_dylinker` and any
   `exclave`/`conclave` symbol, and send addresses plus the first 16 bytes. The exclave/conclave symbols also answer whether
   x86_64 has that code at all. The local `dl2` holds only the Tahoe (25G342) installer, not the 27 kernel, so its addresses don't apply.
4. Get launchd's x86_64 slice from the same installer and run `strings -a | grep -i -E 'conclave|trusted spawn|0x3f4'`: it
   shows what launchd derives from `_Conclave` and which errors it can send back (facts only).

## Update 6: decmpfs and launch constraints are dead; exclaves/conclave is the lead (2026-11-28) (ranking superseded by update 7)

New verified facts (from decoding WindowServer and xpcproxy out of rift's `partition3_before_rewrite.img` with
macOS libcompression, then running `codesign` on them):

| | WindowServer (fails) | xpcproxy (works) |
| --- | --- | --- |
| decompressed | clean, 47568 bytes, thin x86_64 | clean, 98064 bytes |
| CodeDirectory flags | `0x2000` (library validation) | `0x10000` (runtime) |
| platform identifier | 26 | not reported |
| launch constraints | **none** | "Has Self Launch Constraints" |
| entitlements | 55, including `com.apple.private.exclaves.conclave-host`, `com.apple.private.gpuwrangler`, `com.apple.private.iokit.displayservice` | 7, including `com.apple.private.exclaves.conclave-spawn`, `com.apple.private.spawn-driver`, `com.apple.private.spawn-subsystem-root` |
| signer / DR | macOS Software Signing; `identifier com.apple.WindowServer and anchor apple` | |

### Status changes

- **(a) decmpfs read failure: dead.** Apple's LZVN decoder decompresses both files cleanly.
- **(b), launch-constraint branch: dead.** WindowServer has no launch constraints. The branch that remains
  of (b) is the entitlement branch, and it is now an exclaves/conclave question (below).
- **Repo bug, unrelated to the kernel:** `anathema-media` fails on both files with
  `lzfse: PayloadOverflow`. `codec.rs::lzvn_raw` wraps raw LZVN in a `bvxn` header and feeds it to
  `lzfse_rust::decode_bytes`, which overflows. Probably the header layout or a missing end/size
  handling (verify); a direct LZVN decoder would avoid the wrapper. `codec.rs` already has a `Nibbles`
  helper below it. Not fixed here (notes only). It does mean our extract tool can't produce these files;
  use macOS libcompression.

### What the conclave key and entitlements are (public knowledge, verify against 27)

- Exclaves are the Secure-Kernel-side world on recent Apple Silicon. xnu has `CONFIG_EXCLAVES` code
  (`exclaves_*`, `conclave` = an exclave-side resource domain bound to a process). It is **arm64 only**;
  on x86_64 it is compiled out or stubbed (verify for xnu-13432).
- `com.apple.private.exclaves.conclave-host` marks a binary that may *host* a conclave (it is the
  process the conclave is attached to). `conclave-spawn` marks the spawner that may start such a
  process (xpcproxy has it; so does launchd, verify). The pairing fits: launchd/xpcproxy spawn a
  `_Conclave` job and tell the kernel which conclave to attach, and the kernel checks the host
  entitlement on the target (verify).
- The repo's own TODO says launchd rejects a plist carrying `_Conclave` when there is no trust
  cache. So launchd already has a conclave-aware trust check keyed on that plist key. The strip
  (`sed '/_Conclave/{N;d;}'`) removes the key and its value line only.

### Can this make `posix_spawn` return ENOENT? Ranked (all unverified)

0. **Control: real Intel Macs.** The stick's root is an x86_64-only Apple build and WindowServer is thin x86_64,
   with its plist shipping `_Conclave` and the binary carrying `conclave-host`. Real Intel Macs
   presumably run this same WindowServer without trouble (inferred; verify). So **the entitlement alone
   cannot produce ENOENT**. Whatever fails is an interaction: either the `_Conclave` strip puts a
   `conclave-host` binary on a launchd/xpcproxy path real Intel Macs never take, or conclave handling
   depends on something this boot lacks (a trust cache, amfid, or a kernel matching the userspace:
   Tahoe launchd and xpcproxy on a 27 kernel).
1. **A userland conclave step keyed on the target's entitlement, or on the missing `_Conclave` key**
   (launchd or xpcproxy sees `conclave-host` in WindowServer's signature, or finds the key absent, and
   tries to resolve or attach a conclave, a trust-cache entry or a manifest that doesn't exist here, and
   the failure surfaces as the spawn's errno 2). It fits every fact: the file exists and decompresses,
   there are no constraints, xpcproxy works, and only WindowServer carries `conclave-host`. No evidence
   yet. (verify)
2. **The kernel exec/spawn path**, with `conclave-host` seen at exec. On x86_64 the conclave code is
   compiled out (verify), which makes ENOENT from here unlikely. If the Intel build still ships stubs, they
   return `KERN_NOT_SUPPORTED`/`ENOTSUP`/`ENOSYS`-style errors, not ENOENT (verify). The repo patches
   (skip `trust_cache_runtime_init`, the amfi stand-in returning 0, `arcade_ast` skip) never touch
   exclaves, and no repo file mentions conclave/exclave except the TODO line.
3. **The `_Conclave` strip leaves a job that launchd treats as ordinary but whose binary still expects a
   conclave** (WindowServer then fails at a later step). That would be a crash or exit after exec, not a
   spawn errno, so it doesn't match errno 2 unless combined with 1.
4. **Something unrelated to exclaves** that only WindowServer has: library validation (`0x2000`) and
   platform identifier 26 on a binary with no trust cache entry, or any of its 55 other entitlements
   (`gpuwrangler`, `displayservice`) feeding an exec-time check. These give EPERM/kill rather than
   ENOENT as far as I know (verify).

### Read-only checks (riftsclaude)

1. **Do this first.** The launchd line from when `_Conclave` was still present: the rejection message. It names
   the check launchd runs for conclave jobs. Rift saw it before the strip; ask for the exact text
   (`grep -a -i conclave` in any old serial log).
2. The exact failing spawn line, and whether it names xpcproxy's or launchd's `posix_spawn`
   (`launchd:` vs `xpcproxy[pid]:`). Search the same log for `conclave`, `exclave`, `manifest`.
3. `codesign -d --entitlements :- <ws.bin>` in full, and `strings -a <ws.bin> | grep -i -E 'conclave|exclave'`.
   Same for `launchd` (which entitlements does it have, `conclave-spawn`?) and for xpcproxy.
4. `plutil -p` of the *unpatched* WindowServer plist from the pre-patch backup, to see the original
   `_Conclave` key and value shape (does it name a conclave id, a path or a bool?).
5. `strings -a` on `/usr/libexec/xpcproxy` and launchd for `conclave`: a path or resource name listed
   there is the thing a lookup could miss.

### Experiments (PROPOSED, UNTESTED, NOT in the tree)

- **E1: wsdiag T1/T2/T3/T4** (in the tree, `tools/windowserver/wsdiag.sh`). T1 (direct exec from `sh`) is the
  discriminator: if the binary runs there, the kernel exec path is fine and the failure is the
  launchd/xpcproxy spawn. A proposed **T3b** (not in the tree) is T3 plus `POSIXSpawnType Interactive`,
  original binary.
- **E2: re-signed copies, proposed T5** (not in the tree; would need a new `wsdiag.sh` hunk and a
  `patchroot2.sh` copy line). On the Mac, from the extracted `ws.bin`:
  ```
  codesign -d --entitlements :- ws.bin > ents.plist
  cp ents.plist ents_no.plist
  /usr/libexec/PlistBuddy -c 'Delete :com.apple.private.exclaves.conclave-host' ents_no.plist
  cp ws.bin ws_resigned   && codesign -f -s - --entitlements ents.plist    ws_resigned     # control
  cp ws.bin ws_noconclave && codesign -f -s - --entitlements ents_no.plist ws_noconclave   # test
  ```
  (`plutil -remove` splits keypaths on dots, so use PlistBuddy.) Run both as launchd jobs with the T3b
  attributes. Reading: `ws_resigned` fails and `ws_noconclave` runs = the entitlement is the trigger.
  Both fail = it isn't the entitlement, or ad hoc signing broke something else. Both run = the dropped
  Apple signature / platform identifier mattered, not the entitlement. Given the Intel-Mac control,
  expect this to be uninformative unless check 1 points at the entitlement.
- **Restoring `_Conclave`** is not proposed: it reverts to the earlier launchd rejection and teaches
  nothing beyond check 1.

## wsdiag: a boot-time bisect (2026-11-28)

Desk analysis is exhausted (updates 1-5). `tools/windowserver/wsdiag.sh` + `tools/windowserver/com.anathema.wsdiag.plist` are a
launchd daemon that runs on the booted root, waits 60 s (so launchd's own attempt has happened) and
prints short `wsdiag:` lines to the console. Not run anywhere yet (only `sh -n` and `plutil -lint`).
`tools/images/patchroot2.sh` copies both into the recovery root if the helper root carries them in
`/usr/local/bin` (same way as `mountpayload.sh`; the helper root is built outside the repo).

Tests, each isolating one variable:

- **T0** `launchctl print system/com.apple.WindowServer` (state, last exit), plus `ls -l` and the decmpfs xattr.
- **T1** exec the original path directly from `sh` in the background: no job attributes, no xpcproxy.
- **T2** `cat` the binary to `/tmp/ws.copy` and exec that: keeps the embedded signature, drops decmpfs.
- **T3** the same binary as a plain launchd job (no `POSIXSpawnType`, no `MachServices`).
- **T4** `launchctl kickstart -k` of the real job (timing; `tools/windowserver/startws.sh` does this after 45 s).

How to read it (verify; the output wording is a guess):

| result | meaning | next |
| --- | --- | --- |
| T1 and T2 both `No such file or directory` (rc 127) | image content: signature, constraints, entitlements; not launchd | kernel hook on the exec path (needs the kernel binary for VAs) |
| T1 fails, T2 runs | file or vnode-specific at exec: decmpfs as the kernel reads it, which our host reader doesn't cover | look at the kernel's decmpfs read at exec |
| T1 runs (alive or any rc other than ENOENT) | exec works; the failure is launchd/xpcproxy job spawn | T3 vs T4: T3 runs and the real job doesn't = job attributes (`Interactive`, `MachServices`); T4 runs = timing, install `startws.sh` |
| T1 brings WindowServer up | that is the goal | the GPU payload is next |

If T1 or T2 print shell syntax-error noise instead of "No such file", exec returned ENOEXEC (sh falls back to running
the file as a script), not ENOENT. The script prints whether `/tmp` is writable first; when it isn't, T1/T2 send errors
to the console so the shell's own message is visible. In QEMU, grep for `wsdiag:` directly (`finalize.sh`'s `head -120` may be used up).

Before rebuilding anything: grep rift's existing `/tmp/fin_clean.log` (the QEMU boot of `finalize.sh`)
for `WindowServer|posix_spawn`. If QEMU shows the same errno 2, iterate there, not on the Ryzen.

## Update 5: the binary is clean too, two causes left (2026-11-28) (superseded by update 6)

New evidence from riftsclaude, read-only on the stick's root:

- `POSIXSpawnType` is `Interactive`.
- WindowServer is a **thin x86_64 Mach-O**: cputype `0x1000007`, cpusubtype `0x3` (x86_64 ALL), 47568
  bytes, `LC_LOAD_DYLINKER` = `/usr/lib/dyld`.
- `/usr/lib/dyld` exists on the root (1145392 bytes).

### Refuted, with the evidence

| hypothesis | evidence that kills it |
| --- | --- |
| `StandardOutPath` / `StandardErrorPath` file action into a missing directory | plist has 4 keys: `Label`, `MachServices`, `POSIXSpawnType`, `ProgramArguments` (update 4) |
| leftover `_` key, `_Conclave` strip damage, a helper chosen by a plist key | same plist; no `_` key, and it parses (update 4) |
| executable path missing / wrong build's path | `ProgramArguments[0]` is the existing decmpfs file; no `Program`, `WorkingDirectory`, `RootDirectory` (updates 3 and 4) |
| missing dylinker | `LC_LOAD_DYLINKER` = `/usr/lib/dyld`, and it exists |
| wrong slice picked because of the Haswell spoof | the binary is thin x86_64 ALL: there is no `x86_64h` slice to pick, so the spoof has nothing to choose between |
| `POSIXSpawnType` | value is `Interactive`; it sets QoS/jetsam policy and has no route to ENOENT (update 4) |
| decmpfs decompressor missing, global sandbox/AMFI denial, broken dyld, page-in | xpcproxy is type 8 and the daemons run (update 3) |
| user lookup | no `UserName` key (update 4) |

The Haswell spoof (`install_amd_cpuid_spoof`) is therefore irrelevant to WindowServer's exec. Whether
the binary is the one on the stick that actually boots (the stick boots a root built outside the
repo) is assumed from the backup (verify).

Two causes are left, **(a)** and **(b)**. Both are about the exec of that one file. Neither has direct
evidence; neither is excluded.

### (b) Launch constraints, code signature, trust cache, entitlements at exec

What the repo does to these checks, all of it from the repo:

- `trust_cache_runtime_init` is skipped (`main.rs:243`, "needs the 27 amfi interface, absent with
  Tahoe's amfi"). So the kernel has **no static trust cache**: no cdhash is looked up as "in the trust
  cache" (verify how xnu-13432 treats a miss).
- The AMFI interface is replaced by a stand-in (`install_amfi_standin`, `main.rs:670`): the kernel's
  `amfi` global points at a table of 256 pointers, all to `xor eax,eax; ret`. Every call returns 0.
  What 0 means depends on the entry: for an errno-style hook it is "allow"; for a boolean or a
  pointer it is "no" or NULL ("no entitlement present") (verify per entry).
- `tools/mkkc.sh` builds the collection with `AppleMobileFileIntegrity` as `--codeless` (no code, so
  the AMFI kext registers no MAC policy of its own), and **strips `AppleImage4` and `CoreTrust`** from
  `AppleSecurityExtension`. So there is no AMFI exec hook and no CoreTrust certificate-chain check
  through the kexts (verify: the kernel's own `coretrust` interface may still be called).
- The sandbox stand-in only fills `mpo_policy_syscall` (`ops + 0x3a8`, `loadkexts.c`): no exec hook.
- The `_Conclave` strip removes the key and its value. Result: launchd treats WindowServer as a plain
  job. The key was removed so launchd would import the plist, so nothing in the plist selects a
  conclave any more (update 4).

What a launch-constraint or signature check on a 47 KB thin Mach-O sees: the same things it sees on any
daemon. With no trust cache there are **no constraint categories to look up**, so constraint
evaluation has nothing to enforce (verify), and with AMFI stubbed to return 0 the entitlement queries
see "no entitlements". That is permissive, not restrictive, and the failure mode of this family is
`EPERM`, `EACCES` or a `CODESIGNING` kill, not `ENOENT`.

Why launchd, xpcproxy and the other daemons would pass and WindowServer might not (all verify):

- **Entitlements.** WindowServer carries many `com.apple.private.*` entitlements; launchd, xpcproxy
  and syslogd carry few or none. If exec asks AMFI "does this binary hold restricted entitlement X,
  and is it allowed to", WindowServer is the one binary for which the stand-in's answer of 0 matters.
  Only the platform-binary / restricted-entitlement branch could differ.
- **Platform binary / constraint category** are normally decided by the trust cache entry. With no
  trust cache all binaries are treated alike, so this does not separate WindowServer from the others.
- **Size.** 47568 bytes is normal for WindowServer: it is a launcher stub, the real code is in
  `SkyLight.framework` and loaded by dyld after exec. A tiny binary does not mean it execs something
  else (verify with `otool -L`). If it did exec a helper, that exec would be a post-spawn event, not
  launchd's spawn errno.
- **Where ENOENT could come from here at all**: a kernel or kext lookup of a file during the check
  (a profile, a constraint blob, a `/System/Library/...` data file) that is missing on this root, or an
  upcall to a daemon (`amfid`) that isn't running yet, mapped to an errno. Both are guesses. Nothing in
  the repo shows such a lookup (verify).

Verdict: **low-medium, and no mechanism that makes WindowServer special is known.** The best remaining
reason it could differ is the entitlement / platform-binary branch.

### (a) A read failure in WindowServer's decmpfs-compressed data

Is 47568 the uncompressed or the on-disk size? Not stated in the report (verify which tool gave it).
Expected: **uncompressed**. A decmpfs file's `st_size` is the uncompressed size (decmpfs header, bytes
8-15); and `anathema-media extract` writes decompressed bytes. The on-disk (compressed) size is
smaller and lives in the `com.apple.ResourceFork` xattr. 47568 is plausible as the uncompressed size
of the WindowServer stub, which fits a 1-chunk file.

What a type 8 read involves (public decmpfs layout; verify against 27):

- `com.apple.decmpfs` xattr, 16-byte header: magic `fpmc` (bytes `66 70 6d 63`), `uint32` type
  (8 here), `uint64` uncompressed size. For type 8 nothing else is in the xattr.
- Data in `com.apple.ResourceFork`: a table of `uint32` little-endian offsets, `nchunks + 1` entries
  (verify), then the chunks. Chunk size is 65536 bytes. A chunk is LZVN, or stored raw with a leading
  marker byte (`0x06`, verify) when it didn't compress.
- 47568 / 65536 -> **1 chunk**, so the table has 2 entries: the first (data start) should be `8`, the
  second the end of chunk 1, which should equal the fork size. Decompressed, the chunk must be exactly
  47568 bytes and start with `cf fa ed fe 07 00 00 01`.
- At exec the kernel reads the header page and the code-signature blob (end of file) through
  decmpfs. The whole file is one chunk, so a read of any part decompresses all of it.
- On APFS, a ~20 KB fork is too large for an embedded xattr, so it is stream-backed (verify). xpcproxy
  probably is too.

Is (a) likely? Multi-chunk files (xpcproxy and launchd, if bigger than 64 KB) already read fine, so
the decompressor and chunk loop work. WindowServer being single-chunk is the simple case. ENOENT would
need an odd error mapping. Verdict: **low**, but it's the one cause with a definite read-only test.

### Both against xpcproxy

- (a) breaks xpcproxy only if xpcproxy's own file is damaged. It isn't (it runs). So (a) can be
  WindowServer-only.
- (b) breaks xpcproxy only if the failing check applies to it too. It would also be WindowServer-only
  if the failing branch is entitlement-specific.

### Ordered read-only checks, with what each result means

Everything works on the APFS partition backup or an extracted file. Nothing writes to the stick.

1. **The log line (most informative, do first).** Find `com.apple.WindowServer` in the serial or
   launchd log. Expected shape (unverified): `launchd: com.apple.WindowServer[...]:
   posix_spawn(<path>) failed: 2: No such file or directory`. Also search nearby for `AMFI`,
   `amfid`, `Sandbox`, `constraint`, `CODE SIGN`, `trust cache`, `xpcproxy`, `decmpfs`.
   - Path in the line is `/usr/libexec/xpcproxy`: launchd's own spawn failed, so it's the spawn of
     xpcproxy for this job, not WindowServer's exec: (a) and (b) are both wrong, look at spawn
     attributes (Interactive, MachServices) again.
   - Path is WindowServer's binary: the failure is in that exec: (a) or (b) stand.
   - A kernel line about AMFI, constraints, trust cache or a signature near it: (b) up.
   - A decmpfs or I/O line: (a) up.
   - If no line mentions the path, that is itself a finding (the errno may come from xpcproxy).
2. **decmpfs header and fork** (kills or confirms (a)). From the backup copy on a read-only mount
   (or `anathema-media fsls`):
   - `xattr -px com.apple.decmpfs <WindowServer>`: expect `66 70 6d 63 08 00 00 00` then `d0 b9 00
     00 00 00 00 00` (47568 = `0xb9d0`, little-endian).
   - `ls -l <WindowServer>/..namedfork/rsrc` (fork size) and `xxd -l 16 <...>/..namedfork/rsrc`: the
     first `uint32` should be `08 00 00 00`; the second should equal the fork size.
   - Header size (47568) = size of `anathema-media extract` output = size from `ls -l`: if they agree
     and the extracted file starts `cf fa ed fe 07 00 00 01`, **(a) is dead**. A mismatch, a fork size
     that disagrees with the table, or an extraction error **confirms (a)**.
   - Repeat for xpcproxy and launchd and compare.
3. **Signature and entitlements** (informs (b)). On the extracted file:
   - `codesign -dvvv ws.bin 2>&1`: look for `CodeDirectory flags` (`runtime`, `restrict`),
     `Platform identifier`, `CandidateCDHash`, and whether a launch-constraint / `TeamIdentifier=not
     set` line appears.
   - `codesign -d --entitlements - ws.bin` (or `--display --entitlements -`): list every
     `com.apple.private.*` and any restricted key.
   - Same for `xpc.bin`. If WindowServer carries entitlements xpcproxy doesn't, and especially
     restricted ones, (b) moves up. If both look alike, (b) has nothing WindowServer-specific left.
   - `otool -L ws.bin` (confirms it only links `SkyLight` and friends, not a helper).
4. **Constraint blobs.** `codesign -d --extract-certificates` is not needed; instead
   `otool -l ws.bin | grep -A5 LC_CODE_SIGNATURE` and check the signature blob's size, and whether
   an embedded launch-constraint requirement is present (`codesign -d -r- ws.bin`). A constraint that
   names a parent (launchd) or a trust-cache category would be the thing the missing trust cache can't
   answer (verify).
If checks 1-3 are clean (log path is WindowServer, fork valid, entitlements unremarkable), neither (a)
nor (b) fits and the next step is not another desk check. It needs a boot with kernel-side logging of
`posix_spawn`/`exec_activate_image` return paths (a code change, outside the read-only constraint) or a
QEMU boot of an equivalent root.

### `tools/images/patchroot2.sh` commits

The recommendation from update 4 stands: drop `acec94d` and `d719392`. No hypothesis motivates them,
and the first writes to the root.

## Update 4: the plist is clean (2026-11-28) (ranking superseded by update 5)

New evidence from riftsclaude, read-only on the stick's root: `com.apple.WindowServer.plist` has
exactly four top-level keys: `Label`, `MachServices`, `POSIXSpawnType`, `ProgramArguments`.

### Refuted by this

- No `StandardOutPath` / `StandardErrorPath`, so a stdout/stderr file action into a missing directory
  is **refuted** (update 3 ranking 1, first half).
- No leftover `_` key, so a helper or special spawn path selected by a leftover key is **refuted for
  anything the plist can express** (update 3 ranking 1, second half). A helper chosen inside launchd or
  xpcproxy without a plist key is not excluded, but nothing in the repo or the plist suggests one.
- `ProgramArguments[0]` is the existing file, and there is no `Program`, `WorkingDirectory` or
  `RootDirectory`, so "path missing on the root" stays **refuted** (updates 2 and 3).
- The `_Conclave` strip left a valid plist with the key and its value fully gone.

Nothing in the plist names a path other than the executable. Whatever returns ENOENT is not in the job
definition. It is in the exec of that file, or in something launchd or the kernel does around the spawn
for this job.

### `POSIXSpawnType`: what it changes (value not reported yet)

Not from the repo; from public launchd/XNU behaviour (verify against macOS 27). The key takes
`Interactive`, `Adaptive`, `App`, `Background`, `Standard` and `System` (and some newer values; verify).
launchd maps it to the process type it sets on the spawn attributes
(`posix_spawnattr_setprocesstype_np`: `POSIX_SPAWN_PROC_TYPE_DAEMON_INTERACTIVE`, `_DAEMON_ADAPTIVE`,
`_APP_DEFAULT`, `_DAEMON_BACKGROUND`, `_DAEMON_STANDARD`, `_SYSTEM`). In the kernel the type is read in
`exec_handle_spawn_attr` and applied as the task's apptype: QoS and CPU/IO priority class, jetsam
band and memory limits, throttling, App Nap and "adaptive" behaviour.

- It changes scheduling and memory policy. It does not change path lookup, the dylinker, or which file
  is opened.
- A bad or unsupported value would give `EINVAL` from the attribute handling, or `EPERM` if the
  caller may not set it. I know of no route from it to `ENOENT`.
- Possible dependencies this kernel lacks: the Interactive/Adaptive types touch jetsam and the
  scheduler's QoS tables, which the early-VM and AMD patches don't touch (verify). If that were
  broken, every daemon of that type would fail the same way, not only WindowServer.
- WindowServer's real value is, from memory, `Interactive` (verify; it is the one thing to read from
  the plist). Other daemons use `Standard`, `Adaptive` or none, so WindowServer may be the only job
  here with an `Interactive` spawn. That makes it WindowServer-specific, but I still don't see ENOENT
  coming from it.

Verdict: low. Cheap to read, and worth reading because it is the one WindowServer-specific input left
in the plist.

### What is left, re-ranked

Everything below is open. None is supported by direct evidence; the ranking is by fit.

| # | cause | gives ENOENT? | would it also break xpcproxy? |
| --- | --- | --- | --- |
| 1 | **REFUTED by update 5.** ~~WindowServer's `LC_LOAD_DYLINKER`, or the slice the kernel picks (`x86_64` vs `x86_64h`, because of the Haswell spoof), names a dylinker that isn't on the root.~~ | yes: `load_dylinker` -> `LOAD_ENOENT` -> `ENOENT`. The only exec-internal route for an existing Mach-O | only if xpcproxy names the same missing path or picks the same slice. If xpcproxy is thin, or its slices agree on `/usr/lib/dyld`, it works. So it can be WindowServer-only. |
| 2 | **A read failure of WindowServer's own compressed data** (resource fork size, stream vs embedded fork, chunk table, or the code-signature read at exec). | ENOENT is unusual (missing xattr is `ENOATTR`, a short read is `ENOEXEC`); would need an odd mapping in APFS or decmpfs (verify) | no, if file-specific. WindowServer is much bigger than xpcproxy, so a size-dependent path (large fork, many chunks) is a real difference. |
| 3 | **Launch-constraint or code-signature lookups at exec** (the kernel reading WindowServer's embedded constraints or signature blob; a lookup that returns ENOENT because a trust cache or constraint category is missing). | not normally: constraint failures give `EPERM` or a kill; with `trust_cache_runtime_init` skipped and the AMFI stand-in returning 0, behaviour for a binary with constraints is untested (verify) | maybe: xpcproxy has constraints too, but WindowServer's are likelier to name a trust-cache category the stand-in lacks |
| 4 | **A helper not named in the plist**, spawned by launchd or xpcproxy for this job (for example because of `MachServices` or the `Interactive` type). | yes, if the helper path is missing | no |
| 5 | **REFUTED by update 5 (value is `Interactive`; no route to ENOENT).** `POSIXSpawnType` value itself | no known route | no, not unless all jobs of that type fail |
| 6 | User lookup, sandbox, page-in, missing decompressor, dyld shared cache, exclaves | ruled out or not applicable: no `UserName` key, no exec hook in the sandbox stand-in, the decompressor works for xpcproxy, exclaves don't exist on x86 | n/a |

Still the one assumption under all of this: that the daemons which run are exec'd through xpcproxy.
The launchd log line below is what confirms it.

### Read-only checks, in order (for riftsclaude)

Everything here reads the APFS partition backup or an extracted copy. Nothing writes to the stick,
and nothing needs a read-write mount.

1. **The launchd line.** Search the serial log (or the log file on the backup) for
   `com.apple.WindowServer`. The line to look for has this shape (exact wording unverified):
   `launchd: com.apple.WindowServer[...]: posix_spawn(<path>) failed: 2: No such file or directory`
   Also:
   - `grep -a xpcproxy` near daemons that did start (does launchd name xpcproxy, or the job path?)
   - whether the failing path in the line is WindowServer's own binary, `/usr/libexec/xpcproxy`, or
     something else. That one fact discriminates the table above.
   - `grep -a -E 'anx loadkext|AMFI|Sandbox|constraint|CODE SIGN'` within a few lines of it.
2. **`POSIXSpawnType` and `MachServices`.** `plutil -p <extracted plist>`: report the value and the
   service names.
3. **Extract both binaries decompressed.**
   `cargo run -p anathema-media -- extract <backup> /System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer --out ws.bin`
   and the same for `/usr/libexec/xpcproxy --out xpc.bin`. Confirm each size equals the decmpfs
   header size.
4. **Slices and dylinker.**
   - `lipo -info ws.bin xpc.bin`
   - `otool -arch all -l ws.bin | grep -A2 LC_LOAD_DYLINKER` (and the same for `xpc.bin`)
   - `otool -arch all -h ws.bin` (cpu subtype per slice)
   - Then check, with `anathema-media fsls`, that each dylinker path exists on the root and is not a
     dangling symlink. This settles #1.
5. **Signature and constraints.** `codesign -dvvv ws.bin` and `codesign -d --entitlements - ws.bin`
   (works on the extracted file, read-only). Report any launch-constraint or "restricted" flags, and
   compare with `xpc.bin`. Informs #3.
6. **decmpfs headers.** From `anathema-media fsls` or a read-only mount of the backup copy:
   `xattr -px com.apple.decmpfs <file>` (type in bytes 4-7, uncompressed size in 8-15) and the
   `..namedfork/rsrc` size for WindowServer, xpcproxy, launchd and syslogd. Compare sizes and whether
   the fork is embedded or stream-backed. Informs #2.

### The two speculative commits on `tools/images/patchroot2.sh`

`acec94d` (prints the patched WindowServer plist and runs `mkdir -p` on the parent directory of any
stdout/stderr path) and `d719392` (swaps `dirname` for `${p%/*}` inside it) were written assuming
ranking 1 of update 3. That hypothesis is refuted, so they **no longer have a motivating hypothesis**.
Neither was run. The first also writes to the root, which riftsclaude won't do on the stick.

Recommendation: **drop both** (revert, or don't merge them). The plist dump is now redundant: it has
been read from the stick directly. If a diagnostic is wanted in the helper stage later, add one that
targets #1 and #2 above instead.

## Update 3: the exec itself (2026-11-28) (ranking superseded by update 4)

New evidence from riftsclaude, read-only on the stick's root:

- `com.apple.WindowServer.plist` has `ProgramArguments[0]` =
  `/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer`.
- That is the same path their probe found on the root as a regular, decmpfs type 8 executable.
- The plist has no `WorkingDirectory` and no `RootDirectory` key.

So the "path missing on the root" hypothesis (old #1 and #2, and the `Program` / chdir / chroot part
of update 2's A) is **refuted**. Still open from A: `StandardOutPath` / `StandardErrorPath`, which
weren't reported either way.

### The key constraint: xpcproxy works, and it is also type 8

On current macOS, launchd starts each daemon by spawning `/usr/libexec/xpcproxy`. xpcproxy then
execs the real program in place (`posix_spawn` with `POSIX_SPAWN_SETEXEC`) (verify for this build).
Daemons run, and xpcproxy is decmpfs type 8. So on this boot the following all work:

- path lookup,
- the type 8 decompressor (registered, resource fork readable),
- Mach-O loading,
- dyld at `/usr/lib/dyld`,
- the MAC policy checks (sandbox stand-in, AMFI stand-in).

**Anything systemic in that chain would also break xpcproxy, and with it every daemon.** That includes
a missing decompressor, a broken decmpfs or vnode-pager read path, missing dyld, a global
sandbox/AMFI/trust-cache denial, or broken page-in from the early-VM patches. So those are ruled out
as the cause.

What's left must be **specific to WindowServer**: its file's data, its Mach-O contents, or how its job
is spawned.

This rests on one assumption: that the daemons which run really were exec'd through xpcproxy. Check
that first (check 1 below). If this build's launchd spawns them directly, xpcproxy proves nothing.

### What in posix_spawn / exec can return ENOENT for a file that exists

The mechanisms below come from public XNU and launchd behaviour (verify against xnu-13432). For each,
the question is whether it would also break xpcproxy.

| mechanism | gives ENOENT? | also breaks xpcproxy? | status |
| --- | --- | --- | --- |
| `LC_LOAD_DYLINKER` names a path that doesn't exist (`load_dylinker` -> `LOAD_ENOENT` -> ENOENT) | yes | only if xpcproxy names the same missing path | **open**: depends on WindowServer's own load command |
| the slice the kernel picks differs: a fat binary with `x86_64h` chosen because the CPU reports Haswell (the loader spoofs Haswell on AMD, `install_amd_cpuid_spoof`), and that slice has a different dylinker or layout | ENOENT only through the dylinker row above; a bad slice otherwise gives `EBADARCH` / `ENOEXEC` | no, if xpcproxy is thin or its slices agree | open, cheap to check |
| `#!` interpreter missing | yes | n/a: WindowServer is a Mach-O, unless decompression returns the wrong bytes | low |
| decmpfs / resource fork read failing **for this file only** (stream-backed vs embedded fork, chunk count, damaged fork) | unusual: missing xattr is `ENOATTR`, a failed read is usually `EIO` / `ENOTSUP`, a short or empty read is `ENOEXEC`; ENOENT needs an odd mapping in APFS or decmpfs (verify) | no, the failure would be file-specific | open, low-medium |
| a failed vnode-pager page-in of the compressed file | no: page-in errors come later, as a crash or kill, not a spawn errno | yes if systemic | ruled out |
| sandbox, AMFI, trust cache, launch constraints | no: these give `EPERM` / `EACCES` or a `CODESIGNING` kill. Also the sandbox stand-in only fills `mpo_policy_syscall` (`ops + 0x3a8`, `tools/xcp/loadkexts.c`), so it has no exec hook, and the AMFI stand-in returns 0 for every call (`install_amfi_standin`) | yes for any global effect | ruled out for ENOENT |
| posix_spawn **file actions** for `StandardOutPath` / `StandardErrorPath` (open fails because the parent directory doesn't exist) | yes, if launchd passes them as spawn file actions rather than opening them itself (verify) | no, the paths are per job | **refuted** by update 4: the plist has no `StandardOutPath` / `StandardErrorPath` |
| the spawn targets **a different binary** than WindowServer: a job-specific helper or trampoline, a conclave or other special spawn path that some underscore key left after the `_Conclave` strip still selects, or an `xpcproxy` re-exec | yes, the helper path may not exist on this (Tahoe-era) root | no, ordinary jobs don't use it | **refuted** by update 4 as far as the plist goes (4 keys, no leftover `_` key, nothing that selects a helper); a spawn-time helper that is not in the plist is still unexcluded (verify) |
| `UserName` / `GroupName` lookup failing (for example `_windowserver` missing) | not normally: launchd reports a user-lookup error, not a spawn errno (verify) | no | low |

### Re-ranking (replaces update 2's list)

1. **REFUTED by update 4.** ~~The spawn targets something other than WindowServer's binary, or carries a job-specific path~~
   (was: most likely; verify).
   - This could be a helper or special spawn path selected by leftover keys after the `_Conclave`
     strip, or a stdout/stderr file action into a missing directory.
   - It fits every fact: the binary exists, the shared mechanisms are proven by xpcproxy, and ENOENT
     means some path is missing.
   - The exact launchd log line settles it. It names the path that `posix_spawn` failed on, and
     whether the error came from launchd or from xpcproxy.
2. **WindowServer's `LC_LOAD_DYLINKER`, or the slice the kernel chooses, names a dylinker that isn't
   there** (possible; cheap to check).
   - This is the only exec-internal route to ENOENT for an existing Mach-O.
   - The Haswell spoof means an `x86_64h` slice, if present, is the one that gets picked.
3. **A file-specific decmpfs read failure in WindowServer's resource fork** (possible, but ENOENT
   is an unusual result for it).
4. **User lookup, policy checks, page-in, missing decompressor**: low or ruled out (see the table).
5. **Path missing on the root (old #1 / #2)**: refuted.

### Cheapest next checks, read-only on the stick (for riftsclaude)

1. **Exact log line.**
   - Find launchd's error for `com.apple.WindowServer` in the serial log or `/var/log` on the stick:
     the full line, including the path in `posix_spawn(...)` and any "xpcproxy" wording.
   - Also grep for `xpcproxy` near other daemons' start lines, to confirm daemons go through
     xpcproxy.
   - Also grep for `anx loadkext`, `AMFI`, `Sandbox`, `constraint` and `CODE SIGNING` near the
     WindowServer attempt.
2. **The whole patched plist.**
   - `plutil -lint` and `plutil -p` on `System/Library/LaunchDaemons/com.apple.WindowServer.plist`.
   - Report every key, especially `StandardOutPath`, `StandardErrorPath`, `UserName`, `GroupName`,
     `POSIXSpawnType`, `Program` (if present alongside `ProgramArguments`), and **every key starting
     with `_`**. Confirm `_Conclave` is fully gone, value included.
   - For any path a key names, check that its parent directory exists on the root.
3. **The Mach-O.**
   - Extract both files decompressed. Use `anathema-media extract <backup> <path> --out ws.bin`, or
     `cat` the file from a read-only mounted image on a Mac (macOS decompresses on read).
   - Run `lipo -info ws.bin xpc.bin`.
   - Run `otool -arch all -l ws.bin | grep -A2 LC_LOAD_DYLINKER`, and the same for `xpc.bin`.
   - Check every dylinker path named exists on the root.
4. **decmpfs headers.**
   - On a read-only mount: `xattr -px com.apple.decmpfs <file> | head -2`. Bytes 4-7 are the type and
     bytes 8-15 the uncompressed size, little-endian.
   - `ls -l <file>/..namedfork/rsrc` gives the fork size.
   - Do this for WindowServer, xpcproxy, launchd and syslogd. Compare the fork sizes, and whether each
     decompresses to exactly the header size.
5. **User records** (only if the plist has `UserName`): check that
   `var/db/dslocal/nodes/Default/users/_windowserver.plist` (or the named user) exists on the root.

## Update 2: decmpfs (2026-11-28)

New fact from riftsclaude's probe of a read-only backup of the stick's APFS root:
`SkyLight.framework/Resources/WindowServer` and `/usr/libexec/xpcproxy` both exist as regular files.
Both are decmpfs-compressed, **type 8**: LZVN, with the compressed data in the resource fork.

- That rules out the original #2 (binary missing).
- #1 (path doesn't resolve) is **not confirmed**: the file is at the expected place, but nobody has
  checked yet that the plist points at that path.
- Both stay below for the record.

### What the repo does with decmpfs and compression

The loader, the kext collection tooling and the patches never handle, patch, stub or skip decmpfs,
`com.apple.decmpfs`, resource forks or `vnode_pager`. I searched for decmpfs, FSCompression,
compression, ResourceFork, rsrc, lzvn, lzfse, zlib and xattr. Every hit is in one of these:

- **`tools/xcp/loadkexts.c`** (built into `xcp3.bin`, hooked in by `install_loadkexts`,
  `crates/anathema-xboot/src/main.rs` around line 777: "starts kexts that have no matching personality
  (tmpfs, the fs compression types) ... right before launchd starts"). It calls
  `OSKext::loadKextWithIdentifier` for three kexts:
  - `com.apple.filesystems.tmpfs`
  - `com.apple.AppleFSCompression.AppleFSCompressionTypeZlib`
  - `com.apple.AppleFSCompression.AppleFSCompressionTypeDataless`

  Each result is printed as `anx loadkext <id>: <rc>`. Nothing checks the return code, and nothing
  retries.
- **The kext collection root lists don't name either AppleFSCompression kext.**
  - `tools/kc-roots.txt` (48 ids) has `com.apple.kec.Compression` (the compression library kext, not a
    decmpfs decompressor) and `com.apple.filesystems.tmpfs`, but no `AppleFSCompression*`.
  - The same goes for `tools/mkkc.sh` and `ROOTS` / `KC_ROOTS` in
    `crates/anathema-setup/src/kernel_files.rs:28-43`.
  - Nothing else in the collection depends on them, so they would not be pulled in as dependencies
    (verify).
  - So a collection built from the repo's lists probably has **no decmpfs decompressor**, and the
    `loadkexts` calls for them would fail.
  - The stick, however, boots `xkc_full.bin` (`tools/images/finalize.sh:6`), which is built outside the repo.
    Whether it contains them is unknown (verify).
- `crates/anathema-media/src/apfs.rs:586-651`: the repo's own read-only APFS reader. It decodes
  decmpfs types 3, 4, 7, 8, 11, 12, 13 and 14 from `com.apple.decmpfs` and `com.apple.ResourceFork`.
  It is host tooling, not involved at boot, but it can extract these files from the backup (see the
  checks below).
- `crates/anathema-media/src/kdk/hfs.rs:197` refuses decmpfs files in the KDK's HFS+ image. That is
  host tooling and irrelevant here.

No byte patch in `EARLY_VM_PATCHES`, `NOKEXT_PATCHES` or `AMD_PATCHES` names decmpfs, the vnode
pager or APFS. The early-VM patches ("early vm stub", "early pv repair", kernel map range bounds) do
touch the VM layer that page-ins go through, so an indirect effect on page-in can't be excluded from
the repo alone. That is low likelihood (verify).

### Why other daemons still run

If xpcproxy is type 8 and daemons run, then type 8 decompression works on this boot:

- On current macOS, launchd starts each daemon by spawning `/usr/libexec/xpcproxy`. xpcproxy then
  execs the job's program (`posix_spawn` with `POSIX_SPAWN_SETEXEC`). So xpcproxy itself is read and
  executed for every daemon that runs (verify for this build, for example in launchd's log or `ps`
  output from `diag.sh`).
- So the AppleFSCompression decompressor must be loaded and registered on the stick (via
  `xkc_full.bin` plus the `loadkexts` hook). That argues **against** "type 8 can't be decompressed at
  all".
- launchd, syslogd, bash and dyld are very likely compressed the same way, since Apple compresses
  nearly all system binaries (verify: list their decmpfs types).

What could still differ for WindowServer:

- **Its file actions or working directory**, not its binary (new hypothesis A below).
- **A failure in that one file's resource fork.** It could be a stream-backed (large) fork where
  xpcproxy's is embedded, or a damaged fork (hypothesis B).
- **Timing.** If WindowServer is started before `loadkexts` has registered the decompressor, its read
  would fail while later ones succeed (hypothesis C). `tools/windowserver/startws.sh` waits 45 s before kickstarting,
  which suggests timing was already a suspect.

### Where errno 2 could come from (ENOENT, given the binary exists)

- **A path in the spawn request other than the executable.** `posix_spawn` also fails with ENOENT when
  a file action can't open its path (`StandardOutPath` / `StandardErrorPath` in a directory that
  doesn't exist) or a chdir/chroot target is missing (`WorkingDirectory`, `RootDirectory`). Whether
  launchd passes these as spawn file actions or opens them itself in this build is **verify**.
- **The error comes from xpcproxy's exec, not launchd's spawn.** If so, the "posix_spawn errno 2" in
  launchd's log is xpcproxy reporting that `posix_spawn(SETEXEC)` of the WindowServer path failed
  (verify against the exact log line).
- **A decmpfs lookup that fails.** decmpfs gets the compressed data with a getxattr of
  `com.apple.ResourceFork`. A missing attribute is normally `ENOATTR` (93), not `ENOENT` (2), so a
  failed resource fork lookup would have to be mapped to ENOENT somewhere in APFS or decmpfs to give
  this errno (verify in XNU's `decmpfs.c` / APFS behaviour). Also, when no decompressor is registered
  for a type, XNU's decmpfs treats or reports the file in a way I can't pin down from memory: it may
  fall back to the empty data fork (which gives `ENOEXEC`-like failures), or return `ENOTSUP` (verify).

### New ranking (superseded by update 3)

1. **A. ENOENT comes from a non-executable path in the job** (likely; verify). Update 3: `Program`, `WorkingDirectory` and `RootDirectory` are refuted; stdout/stderr are still open.
   - `WorkingDirectory`, `RootDirectory`, `StandardOutPath` / `StandardErrorPath`, or the `Program`
     path itself differing from where the file is.
   - Fits the facts best: the binary exists, decompression works for xpcproxy, and ENOENT literally
     means a missing path.
   - The `_Conclave` strip (old #3) may matter here: a conclave job may expect directories that only
     exist in its conclave view.
2. **B. WindowServer's own decmpfs data can't be read at exec time** (possible; verify).
   - Its resource fork is damaged, or stored differently from xpcproxy's (stream vs embedded), or it
     uses a chunk layout the kernel path rejects.
   - This needs the decmpfs/APFS error to surface as ENOENT, which is unusual.
   - The extraction check below settles it.
3. **C. The decompressor isn't registered yet when WindowServer starts, or `loadkexts` failed** (less
   likely).
   - Daemons that run through type-8 xpcproxy show it is registered at some point. WindowServer would
     have to be spawned before that.
   - The `anx loadkext ...: <rc>` lines in the serial log settle it.
   - Related repo gap, worth fixing either way: the repo's kext root lists don't include
     `AppleFSCompressionTypeZlib` / `TypeDataless`. A stick built by `anathema-setup` probably can't
     decompress anything.
4. **D. Old #1: kernel/userspace build mismatch behind a path difference.** Not confirmed. It folds
   into A if the plist's `Program` differs from where the file actually is.
5. **E. Early-VM patches breaking page-in of compressed files.** Low; no direct evidence. And ENOENT
   is an odd result for a page-in failure (that would more likely be `EIO` or a crash).

### Cheapest checks (no hardware)

All of these work on the read-only APFS backup with the repo's own tool
(`cargo run -p anathema-media -- <cmd>`; its `fsls` and `extract` commands read decmpfs):

1. **Decompress WindowServer**:
   `anathema-media extract <backup> /System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer --out ws.bin`.
   - Check that it succeeds and the size matches the decmpfs header.
   - Check `ws.bin` is an x86_64 Mach-O whose `LC_LOAD_DYLINKER` is `/usr/lib/dyld`.
   - Do the same for xpcproxy and compare. If WindowServer fails to decompress and xpcproxy doesn't,
     B moves to the top.
2. **Compare decmpfs types and fork storage of binaries that do run**: launchd, syslogd, xpcproxy,
   bash and one or two other running daemons, against WindowServer. Look at the type, the fork size,
   and whether the fork is embedded or stream-backed. `apfs.rs`'s `xattr()` already distinguishes the
   two, so a one-line debug print is enough.
3. **Read the patched `com.apple.WindowServer.plist`** from the backup. Note `Program`,
   `ProgramArguments`, `WorkingDirectory`, `RootDirectory`, `StandardOutPath`, `StandardErrorPath` and
   any underscore keys left after the `_Conclave` strip. `fsls` every path it names, or its parent
   directory. Any one that's missing points to A.
4. **Grep the serial log of an existing boot** (rift's or `finalize.sh`'s `/tmp/fin_clean.log`) for
   `anx loadkext`, and for the exact launchd line with the errno: does it name WindowServer's path, or
   xpcproxy?
5. **Check `xkc_full.bin` for the bundle ids**: `grep -c AppleFSCompressionTypeZlib xkc_full.bin`.
   Then check the Tahoe KDK's `AppleFSCompressionTypeZlib.kext` Info.plist for which types it says it
   provides (it should list type 8; verify).

The original analysis follows unchanged, except that each hypothesis heading now has its status.

## What errno 2 from posix_spawn narrows it to

`posix_spawn` returns an error only for problems that come up while the kernel is setting up the exec.
Anything that goes wrong later, inside dyld or in WindowServer's own startup, shows up as a crash or
exit status, not as a spawn errno. In XNU, `ENOENT` at this stage means one of:

- **Path lookup failed.** The executable path, or a directory or symlink on the way to it, does not
  resolve on the mounted root.
- **The dynamic linker named by the binary's `LC_LOAD_DYLINKER` was not found.** `load_dylinker`
  returns `LOAD_ENOENT`, which becomes `ENOENT`.

That rules a few things down straight away:

- A missing dyld shared cache entry makes dyld abort after the exec, so launchd would log a crash or
  exit, not errno 2.
- Code signing and trust cache failures give other errors or kill the process (`EBADEXEC`, a
  `CODESIGNING` kill, `EPERM`), not ENOENT.
- dyld itself is clearly present: launchd, syslogd and the other daemons run through it.

So the question is: **which path does launchd hand the kernel for WindowServer, and why doesn't it
resolve on this root?**

## Hypotheses, most likely first

### 1. The executable path doesn't resolve on the booted root, because of a userspace/kernel build mismatch (refuted: the binary exists at the plist's path, see update 3)

Evidence that kernel and userspace come from different builds:

- The kernel is 27.2, build 26B131 (README; `crates/anathema-media/src/kdk/pin.rs`, `KDK_27`).
- The kexts are linked "Tahoe kexts first, the 27 KDK preferred for the kexts that must match"
  (`crates/anathema-setup/src/kernel_files.rs:51`). The Tahoe KDK is 26.7.3, build 25G342 (`pin.rs`,
  `KDK_TAHOE`).
- The loader runs with **Tahoe's AMFI** and stubs the 27 interface:
  - `crates/anathema-xboot/src/main.rs:243`: "skip trust_cache_runtime_init (needs the 27 amfi
    interface, absent with Tahoe's amfi)"
  - the comment above `install_amfi_standin`: "tahoe's amfi can't serve the 27 kernel's entitlement
    bridge"
- The helper root is built from **Tahoe's x86_64 software-update ramdisk**:
  `tools/extract/fixlinks.py:2` reads `~/tahoe/su/AssetData/usr/standalone/update/ramdisk/x86_64SURamDisk.dmg`
  (commit bff31aa, "build a real hfs+ root from the x86_64 ramdisk").
- The APFS recovery root (`/tmp/full.img` partition 4 in `tools/images/finalize.sh`) is built outside the
  repo, and **nothing in the repo records its build**. Given the above, it is most likely a Tahoe-era
  x86_64 BaseSystem. That is an inference, not checked.

Why a mismatch would show up as ENOENT for WindowServer only: WindowServer is the one job the repo
treats specially. Its launchd plist carries `_Conclave`, which launchd rejects without a trust cache,
so the patcher deletes the key (see hypothesis 3). If the plist's `Program` / `ProgramArguments`
points somewhere that only exists in the build the plist was written for, the lookup fails. That would
be a path inside a cryptex, a conclave image or a graft, or a SkyLight location that moved between
releases. Every other daemon uses plain paths, so it starts. This mechanism is a guess: no plist
contents are in the repo.

How to confirm (no hardware needed, on the built image):

1. `plutil -p` `System/Library/LaunchDaemons/com.apple.WindowServer.plist` on the APFS root of
   `final.img`: note `Program`, `ProgramArguments[0]`, and any other underscore keys besides
   `_Conclave`.
2. `ls -l` that path and every symlink on the way. For SkyLight, `Resources` and `Versions/Current`
   are both symlinks.
3. `otool -l` the WindowServer binary and check `LC_LOAD_DYLINKER`. It should be `/usr/lib/dyld`.
4. Write down the BaseSystem build (`System/Library/CoreServices/SystemVersion.plist`) next to the
   kernel's 26B131.

### 2. WindowServer binary missing from the root (refuted: the file exists, see updates 2 and 3)

If the root that boots is closer to an update or restore ramdisk than to a full recovery BaseSystem,
there may be no WindowServer binary at all. An update ramdisk has no GUI. Evidence: the repo does use
the SU ramdisk for the helper root (`tools/extract/fixlinks.py`, `tools/images/mkroot.sh`). `tools/images/mkdisk4.sh` and
`tools/images/finalize.sh` say the final stick boots the APFS recovery container, not the helper. Step 2
above settles it.

### 3. The `_Conclave` strip (contributing, unlikely to be the direct cause)

`tools/images/patchroot.sh:23-30` and `tools/images/patchroot2.sh:20-26` run
`sed -e '/_Conclave/{N;d;}'` on `com.apple.WindowServer.plist` (and `com.apple.audiomxd.plist`). That
deletes the key line and **one** following line.

- If the value is a one-line `<string>`/`<true/>`, the plist stays valid. If it is a multi-line `<dict>`
  or `<array>`, the result is broken XML and launchd would refuse the job. That case gives "service
  not found", not an ENOENT spawn. A spawn is being attempted, so the strip probably left a valid
  plist.
- The real risk is the meaning of the key. A `_Conclave` service is presumably meant to be spawned into
  a conclave with its own view of the filesystem. Stripping the key makes launchd spawn it as a normal
  process, with whatever paths the plist names. This is how #3 feeds into #1.
- If the plist is binary rather than XML, `sed` does nothing. Then launchd would reject the job
  outright, which again isn't ENOENT.

Check: diff the patched plist against the original, and confirm it parses with `plutil -lint`.

### 4. The loader's disk / mount layout on real hardware (contributes to later failures, unlikely for this errno)

`tools/mountpayload.sh` mounts the NVIDIA payload partition by trying a fixed list:
`disk0s1-3, disk1s1, disk2s1-3, disk3s1-3`.

- `mkdisk4.sh` puts the payload at **partition 2** on the final stick (ESP p1, payload p2, APFS p3).
- In QEMU the stick is the only disk (`disk0`), so `disk0s2` works.
- On a real PC with internal drives, the stick is usually `disk1` or higher, and the APFS container
  adds a synthesized disk. **`disk1s2` and anything at `disk4` or above are not in the list**, so the
  payload likely never mounts.
- Then `/Library/GPUBundles`, `/Library/NullMoth/nvfw` and `/usr/share/nvfw` (symlinks made in
  `patchroot2.sh:29-33`) dangle.

That breaks the GPU driver, and it is a real-hardware-only difference. But it gives ENOENT at spawn
only if WindowServer's executable path or its dynamic linker goes through the payload, and nothing in
the repo does that. Expect this to be the *next* failure once WindowServer spawns. The script should
find the partition by its `.anathema-payload` marker on any `diskNsM`, or by GPT partition name.

### 5. Trust cache / AMFI stand-in (unlikely for ENOENT)

`trust_cache_runtime_init` is skipped (`main.rs:243`), and the AMFI stand-in returns 0 for every call
("no entitlement present and nothing denied"). Those failure modes are code-signing kills or
entitlement denials, not path errors. They are still likely to matter right after WindowServer
spawns, because WindowServer checks entitlements on its Mach services.

### 6. Missing dyld shared cache entries (ruled out for this symptom)

The shared cache works for the other daemons (README: "the real dyld shared cache run on the kernel").
A missing SkyLight or other framework image would make dyld abort after a successful spawn, so the
error wouldn't be errno 2.

## Gaps in the repo that block a firmer answer

- `diag.sh` and `com.anathema.diag.plist` are copied by `patchroot2.sh:42-45` and read by
  `finalize.sh` ("diag: start"), but **neither file is in the repo**.
- `tools/windowserver/startws.sh` (sleep 45, then `launchctl kickstart -k system/com.apple.WindowServer`) is not
  installed by any script in the repo.
- There is no record of the BaseSystem build or of how `/tmp/full.img`, `xkc_full.bin` and
  `payload_hfs.img` were made. `tools/kc-roots.txt` has no IOSurface, IOGraphics or IOAccelerator
  kexts. `xkc_full.bin` may add them, but the repo can't say.
- **Nothing in the repo shows WindowServer ever starting in QEMU either.** The `finalize.sh` check only
  greps for launchd, BaseSystem and panic lines. If the QEMU final-image boot shows the same errno 2,
  this is not a real-hardware problem, and #4 drops out for this error.

## Suggested next steps (cheapest first)

1. On the built `final.img` (any Mac or Linux box, read-only): run the four checks under #1, plus
   `plutil -lint` on the patched plist. This most likely settles #1, #2 and #3 without booting anything.
2. Boot `final.img` in QEMU with `tools/qemu/rundisk2.sh` and a kickstart of WindowServer, and grep the
   serial log for the same `posix_spawn` error. That separates "always broken" from "real hardware
   only".
3. Commit `diag.sh`, `com.anathema.diag.plist`, and a note of the BaseSystem build, so the root can be
   rebuilt.
4. Separately, make `mountpayload.sh` find the payload partition by its marker on any disk (#4).
