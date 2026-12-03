# macOS 27 root on rift's PC (Ryzen 5 5500, WHPX): 2026-12-02 night

Continues tools/m27/HANDOFF.md. Everything here ran on rift's PC under QEMU 11.1 / WHPX, `-cpu EPYC-Rome -smp 4`,
root `E:\stickcopy\m27\target.qcow2` (UUID 2312A4A9-...), booted from sticks built from `m27/stick_m27mc.img`
(no `cpus=1`).

## Where it stands

- 4 cores, WindowServer, loginwindow (decrypted), SystemUIServer and mds stand-ins run on the 27 root.
- Our build of AnathemaAccel loads: `AnathemaAGDC` and `AnathemaGA` attach to the VGA device, IOPresentment opens
  an `IOAccelDisplayPipeUserClient2`, AGDC answers 0x1/0x980/0x2001/0x921/0x711, the compositor creates surfaces.
- **No pixels yet.** No display transaction ever reaches the pipe (`anathema-dp: transaction` never logged).
  `sample WindowServer`: every thread idle in mach_msg (main thread, CA render server, CoreDisplay mach server).
  loginwindow runs but no user session starts (no Dock/Finder); it logs "Error deserializing display system
  state". Next: find why loginwindow does not log in / put up a window (autologin user `anathema`/`anathema`
  now has a real ShadowHash and is admin), e.g. its log after "Error deserializing", and whether CoreDisplay
  reports the display online to clients (`osascript -l JavaScript` with CoreGraphics works for probing; see below).
- AGDC attributes 0x120 / 0x121 / 0x122 that IOPresentment asks last are power telemetry (Intel's
  IntelFBClientControl::doAttribute jump table: 0x120 pmtGetGPUInfo 20 B, 0x121 pmtGetPStateFreqTable 128 B,
  0x122 pmtGetPStateResidency 264 B). Unsupported is fine.
- Network and sound work on this root: `virtio-net-pci` (+ `sysctl net.necp.drop_management_level=0`, see main
  branch docs/notes-qemu-devices.md) and `virtio-sound-pci` ("Apple Virtual Sound Device", `afplay` plays).
- Sleep: `pmset sleepnow` -> 0xe00002e2 (rootDomain refuses), also with "System Boot Complete" set through an
  entitled osascript copy (also 0xe00002e2). Open.

## Building AnathemaAccel on Linux (no Xcode)

`kext/`: clang-21 against Apple's open source headers, then our own linker.
- Headers: xnu-12377.121.6, IOGraphics-600, IOPCIFamily-726.100.6, IOHIDFamily-2238.120.5 (github
  apple-oss-distributions tarballs). `mkhdr.sh` assembles a Kernel.framework-like tree. `stub/` supplies what the
  SDK generates: TargetConditionals.h, os/availability.h, an empty mach/mach_interface.h, and `dkstub.sh` writes
  DriverKit/*.h with empty `X_Methods` / `X_KernelMethods` macros (the iig output is not virtual, see below).
- `cc.sh FILE OUT`: `-target x86_64-apple-macos12.0 -mkernel -fapple-kext`. c_start.c / c_stop.c come from xnu
  libkern/kmod (the kernel runs C++ constructors itself, OSKext.cpp OSRuntimeInitializeCPP(this)).
- `mkkext.py OUT *.o`: links MH_OBJECT files into a kext image kcbuild.py accepts: __TEXT/__DATA with file
  offset == vm, same-named sections contiguous (a section header that spans other sections made the kernel call
  data as constructors: panic in OSRuntimeInitializeCPP), a GOT for GOT_LOAD, internal references resolved,
  pointers to the image as local relocations, references to other images as external relocations
  (64-bit pointer / 32-bit branch), exports = defined externals.
- `vtcheck.py`: vtables of the result against Apple's: AnathemaAccel vs IOAccelerator 266/266 slots and
  AnathemaAGDC vs AppleGraphicsDeviceControl 276/276 match except the overridden methods, so the stubbed
  DriverKit headers do not shift virtual slots.

## Kext collection

`mkovr.py` recreates ext_ovr (the import `IOUserClient::copyClientEntitlement` renamed to `OSBoolean::withBoolean`
in lifs, CoreAnalyticsFamily, IOHIDFamily, IOGraphicsFamily, AppleGPUWrangler, AGDC, IOAcceleratorFamily2).
Without it WindowServer fails `IOServiceOpen ... e00002bd` ("Cannot open the HID and display/cursor system").
`build3.sh`: kcbuild with those overrides, ext_ana first, roots = mkkc.sh + kc-roots.txt + IOSurface,
IOAcceleratorFamily2, AppleGPUWrangler, AGDC, Dont_Steal_Mac_OS_X, AppleVirtIO, net.summyt.anathema.accel, then
the IONDRV timing-id patch. Not byte-identical to debian's xkc_wr2 (corecrypto/IOSurface/IOAccelFamily2 come
from the other KDK), works the same.

## Root changes (fix passes ff8-ff11 through the Tahoe recovery hook)

- ff8: loginwindow, SystemUIServer, mds decrypted with `dsmos.c` (OpenSSL BF_set_key takes the 64-byte key;
  Python's cryptography caps Blowfish at 448 bits) and re-signed ad hoc with their entitlements by the recovery's
  codesign. The DSMOS kext + QEMU `isa-applesmc,osk=...` did load and attach, but exec still failed, so offline
  decryption it is.
- ff9: /usr/local/bin/osax = osascript signed with com.apple.private.iokit.rootdomain-set-property (sleep test).
- ff10: fix40 + fix42 byte patches in the main x86_64 dyld cache; `cachefix.py` rebuilds the cache's current
  4 KiB-page signature from the install tar + s01's sig/hdr (sanity: untouched and pre-patch page hashes match)
  and rehashes pages 30889 and 30945. Original signature region kept at /private/var/anx-cache-sig.orig.
- ff11: fix37 equivalent (ShadowHashData for "anathema", admin).
- ff7: m27diag.sh now runs `run.sh` from a FAT disk labelled ANXCMD (file ANXCMD.TXT present) attached at boot
  and echoes its output to serial as `m27run:` lines, so a new probe is one boot instead of a fix pass.
  `cmd.sh RUNSCRIPT TAG STICK EXTRA` builds that disk and boots.

## Later the same night

- `kext/AnathemaGA.cpp` here adds a 60 Hz `thread_call` that calls `IOAccelDisplayPipe::signalVBLInterrupt`
  (what a GPU's VBL interrupt handler does; it runs queued transactions and wakes VBL waiters).
  IOAccelDisplayPipe vtable: 271 enableVBLInterrupt, 272 disableVBLInterrupt, 273 enableTransactionInterrupt,
  274 disableTransactionInterrupt, 276-279 validate/perform/isComplete/submit, 283 beginTransaction. Ticks run
  (`anathema-dp: vbl tick`), no panic, but still no transaction is ever begun.
- loginwindow is why nothing is drawn: it starts ("Login Window Application Started", WindowServer connection
  made, finishLaunching, user list loading; two minutes late because LaunchServices is seeding), then for
  minutes only logs "No windows open yet". Its one display error at startup:
  `[com.apple.SkyLight:default] Error deserializing display system state`. The SkyLight client in loginwindow
  cannot parse the display state WindowServer publishes, sees no screen, opens no window, so the compositor has
  nothing to present. Next: find that deserializer in SkyLight (x86_64 cache) and what in our display's state
  it rejects (no EDID / vendor / product from the IONDRV display? the AGDC 0x2001 answer?).
- Where that error comes from (x86_64 main cache file, base 0x7ff800000000, file offset = va - base for the
  first mapping): the string is at va 0x7ff805fa7c90, its only reference is `lea rcx` at 0x7ff805b6c9cb inside
  the function starting at 0x7ff805b6b563 (SkyLight). It walks one record per display with a version field
  (`[rbp-0x1b0]`, fields gated on version >= 6 .. 0xa, 0x154-byte records copied into 0x180-byte entries) and
  logs the error when the parse result flag (`bl & 1`) ends up clear. Tools: `xref_cache.py`, `disc.py`.
- **Likely root cause (last finding of the night):** CoreDisplay in WindowServer creates the framebuffer
  ("Created FB 1 of 1", IONDRVFramebuffer, path `S08@1-756e6b6e-717-0`, i.e. vendor 'unkn' product 0x717), but
  every InstallTiming fails 0xe00002c7, `IOFBSetDisplayModeAndDepth` sets "mode 0x0 with depth 0x0 on displayID:
  0x0" and fails to get mode info, then "Found 1 modes for display 0x00000000" and
  "Setting offline display 0x00000000 main in AddCGXDisplayDeviceToDeviceList". The display gets **ID 0** and is
  taken offline, so clients (loginwindow) see no display and the deserializer fails. Next: give the display an
  identity: QEMU std VGA has an `edid` option, or the IONDRV display needs DisplayVendorID/ProductID/serial
  (or an EDID property) so CoreDisplay derives a nonzero display ID; check how Tahoe's userland gets a nonzero
  ID on the same framebuffer. Probe: `probe/r20.sh` (CoreDisplay log minus the timing spam).
- **Correction to the item above.** With a display override (`ff12`: /Library/Displays/.../DisplayVendorID-756e6b6e/
  DisplayProductID-717 with an EDID for 1280x800, S/N 1; it is picked up, the display shows S/N 1), WindowServer
  lists `Display 0x5b81c5c0: Vendor 0x756e6b6e Model 0x717 S/N 1; online enabled, Bounds (0,0)[1280 x 800]`
  (plus five 1x1 offline virtual displays 0x003f003d-41). The "display 0x00000000 offline" lines are the
  virtual-framebuffer placeholders, not our display. So WindowServer does have an online main display, and
  loginwindow still logs "Error deserializing display system state". The problem is the display state
  handed from server to client, not the display ID. Also seen: the startup mode set returns 0xe00002c7
  (IONDRV cannot set modes) and "device_preserves_framebuffer: IOFBNeedsRefresh key not found".
  Next: the deserializer at 0x7ff805b6b563 (see above): which record field check fails for this display.

## 2026-12-02 morning: the display state is fixed

- **Cause of "Error deserializing display system state":** the client reader (SkyLight, function at
  0x7ff805b6b563) and the server writer (CoreDisplay `_CDS_GetDisplaySystemState`, writer body from
  0x7ff807920806, all writes through 0x7ff8078f6016) are different format versions in this cache.
  - Header: the writer writes u32, u64, six u32 (the last is the display count). The reader expects
    u32, u64, five u32, then a u8 flag (plus 16 bytes when the flag is 1), then the count. Everything after
    is shifted by one byte.
  - Per mode: the writer stops at mode version 4; the reader reads extra fields for versions 5 and 6.
  - Per display record tail: the writer stops at record version 3; the reader goes up to 0xa.
- **Fix (ff14, reader side, `cachefix14.py` makes the signature):**
  A. file 95861311 (`call` u8 read of the header flag at 0x7ff805b6ba3f) -> 5-byte nop; the object is zeroed
     before, so the flag stays 0.
  B. file 95863344 (`cmp [rbp-0x290], 5`, mode version gate) imm 5 -> 0x7f.
  C. file 95864744 (`cmp [rbp-0x1b0], 4`, record version gate) imm 4 -> 0x7f.
  (ff13 had nopped the failure check at 0x7ff805b6c95a as a test; ff14 restores it.)
- **Result:** no deserialize error, `NSScreen.screens` = 1 (1280x800), `CGMainDisplayID` = 0x5b81c5c0, and
  `CGWindowListCopyWindowInfo` lists 5 windows, among them a full-screen on-screen "Installer Progress"
  window (layer 994). The screen still shows the boot console: the composited frame never reaches the
  display (no IOAccelDisplayPipe transaction). That is the next and last step for a picture.

## 2026-12-02 morning: kext changes (rift/AnathemaGA.cpp, stick backup E:\stickcopy\m27\stick_m27t4good.img)

- `new2DContext`: WindowServer opens a 2D context (`newUserClient` type 2) and failed with 0xe00002be while it
  returned NULL. `IOAccel2DContext2` is abstract (metaclass alloc returns NULL), so `Ana2DContext` subclasses it
  (0x1100 bytes, parent IOAccelContext2) with blitCopy/blitFill (slots 360/361, the only pure virtuals) as
  no-ops, exactly what AppleParavirtGPU's AppleParavirt2DContext does.
- GPU task: `IOAccelTask::allocate` reads `task+0x168[map type]`, the IORangeAllocator for that GPU address
  space; with `init(..., 0, nullptr)` it was NULL and the first IOAccelMemoryMap panicked (page fault at
  IOAcceleratorFamily2+0x392ee). Now one allocator over 1 TiB with page 0 reserved, like AppleParavirtTask::init.
- `shapeSurface` / `submitSwapCopy` return success. `MPHWCopyPixels` (the only IOAccelSurface user) is a one-time
  copy of the boot framebuffer (the surface is shaped 1280x800 then shrunk to 1x1); with the surface path
  working the screen turns black once (the console is gone), nothing else. `newSurface` returning NULL (as the
  paravirt GPU does) does not move WindowServer onto the display pipe; the console just stays.
- Display wrangler CurrentPowerState 4 (on). `sample WindowServer`: main thread and CA render server idle in
  mach_msg; WindowServer never begins a display transaction.

## 2026-12-02 late morning: display pipe user clients (what WindowServer actually calls)

`AnathemaGA.cpp` now wraps `IOAccelDisplayPipeUserClient2::externalMethod` (vtable slot 266 of 300) and logs
every selector with the calling process (`anathema-uc:` on serial). WindowServer opens three pipe clients:
1. set_pipe_index (sel 0) -> 0, get_capabilities_data (sel 2) -> 0
2. set_pipe_index -> 0, request_notify (sel 3) -> 0 (sets pipe+0x2a0, enables VBL; our 60 Hz tick then
   signals it)
3. set_pipe_index -> 0xe00002c5 kIOReturnExclusiveAccess: setPipeIndex lets the first client with the
   entitlement own the pipe (owner pointer at pipe+0xe8), and client 2 still holds it.
All three are WindowServer. Handing ownership to client 3 (`set_user_client(NULL)` then retry -> 0) changes
nothing: no client ever calls transaction_begin (sel 4). So WindowServer never decides to present a frame.
Open: what WindowServer/IOPresentment waits for before the first transaction (a notification it never gets
through client 2's fence port? a CoreDisplay state such as the failed startup mode set, IOReturn 0xe00002c7
from IONDRV?). Next probe idea: log IOAccelDisplayPipe notify deliveries (signal_notify / fence port
completions) and break down which VBL notifications reach userland.
- **Boots b32 to b38 (no picture yet).**
  - The guest is not frozen. WindowServer's spindump (`probe/r33.sh`) shows the main thread and the
    CoreAnimation render-server thread idle in mach_msg: it is not blocked, it has nothing it thinks it must draw.
  - IOSurfaceRoot (table at +0xd0, count +0xd8, lock +0x138) holds only two 512x512 BGRA surfaces. No screen-sized IOSurface.
  - The 1280x800 buffer is the legacy IOAccelSurface WindowServer shapes on the accel (type 0 client). Its resource
    is type 0x40; backing IOAccelSysMemory at resource+0x88 or +0x80; its IOGeneralMemoryDescriptor at sysmem+0xd0
    (length at sysmem+0x40) = 4096000 bytes. The driver now maps it and copies it to VRAM at 20 Hz (`dp_resBlit`).
    It stays all zero: WindowServer never draws into it. submitSwapCopy / copyToBuffer / 2D blit are never called.
  - With the accelerator: CoreDisplay logs "Failed to create MetalDevice for accelerator" and disables OpenGL.
  - Without the accelerator (`build3n.sh`, stick_m27n.img, b38): software compositor, same 5 windows incl. the
    on-screen Installer Progress, and the framebuffer still shows the boot console. So both paths stop at the same
    point: WindowServer never renders a frame for this display.
  - Left to check: the startup mode set failing (0xe00002c7, IONDRV cannot set modes) as the reason the display is
    never considered drawable; compare with Tahoe's WindowServer on the same framebuffer.

## 2026-12-03 night (b39 to b60, with aiyan's claude on the hub)

- **Installer Progress owns no windows.** The fullscreen "Installer Progress" window is the cinematic boot window it
  borrows from WindowServer ("StartBootWindows"), filled once by MPHWCopyPixels. It never makes its shield windows
  ("No shield windows available", "IASGetCurrentInstallPhaseList: Unable to get phases", "running with no progress set").
- **0 Hz:** IOBootNDRV hardcodes csRefreshRate = 0 (cscGetNextResolution). `mk60.sh` byte-patches it to 60 Hz in the
  built KC, and AnathemaGA hooks IONDRVFramebuffer::getTimingInfoForDisplayMode (vtable slot 327 of 395) to return a
  1280x800 CVT-RB detailed timing. CGDisplayModeGetRefreshRate still reports 0; not the blocker.
- **The silent stop was the prelogin window gate.** SkyLight refuses "untagged windows before login" unless logged in,
  setup-assistant mode (/var/db/.AppleSetupDone missing) or SLSRunningOnInstallerDisk(). On this install-phase target it
  was false (sealed root, /System/Installation can't be made). ff15 (`cachefix15.py`, `ff15/apply.sh`) patches the
  check function at 0x7ff805cca1ca (file 0x5cca1ca) to `b0 01 c3` and re-signs the cache. installerDisk is now true.
- **Next wall: WindowServer aborts (SIGABRT, sent by itself) on the first real window.** Last log lines: order window
  op 1, RunningBoard "AppDrawing" assertion. Same with and without the accel kext (no-accel KC b59), and the same on
  aiyan's debian setup via the setup-assistant route. No .ips: osanalyticshelper's launchd plist is `.plist.off` and
  every crash logs "Failed to send exception EXC_CORPSE_NOTIFY error code 5". dtrace fails (SIP on, darwin.d does not
  compile). Re-signing the stand-in with 27's WindowServer entitlements (aiyan) did not stop the abort.
- Display pipe: "WSDisplayPipeTransactionEnd returned error e00002d8" = kIOReturnNotReady because the pipe is not active
  until init_framebuffer_resource (pipe+0x298); also needs accelerator flag 0xc78 bit 1.

## 2026-12-03 early morning: first frames, macOS 27 Installer on screen

- **WindowServer abort** (found by aiyan via StandardErrorPath): `Assertion failed: (r.update ()->_backdrop_invalidations_finalized),
  function prepare_layers_roi, file ogl-layer.cpp`. Skipping it (aiyan's fix63, here ff17, cache 0x11026c50) only turns it
  into a SIGSEGV further on.
- **Fix: QuartzCore switches** for WindowServer: `CA_DISABLE_DIRTY_REGIONS=1 CA_DISABLE_BACKDROP_CACHE=1
  CA_DISABLE_WINDOW_FLATTENING=1 CA_DISABLE_OCCLUSION_CULLING=1 CA_ALWAYS_RENDER=1` (`launchctl setenv`, then
  `launchctl kill SIGKILL system/com.apple.WindowServer`). b62: first composited frame (red NSWindow + cursor), `shots/`.
  Putting them in the WindowServer plist (ff18) made the boot WindowServer draw nothing on this setup (works on debian);
  ff19 reverts it. Here a WindowServer restart after boot plus one regular-app window first is what works.
- **Page flip**: half-drawn windows until page flip is off: `SLSSetDebugOptions(0x80000048)` from a client signed with
  com.apple.private.CoreGraphics.debugging (ff20: /usr/local/bin/osadbg, osascript copy). Returns 0, full redraw.
- **Installer**: /System/Library/CoreServices/Installer.app with a payload-free flat package built with xar (`pkg/src`,
  `cmd2.sh` puts it on the cmd disk). b74 screenshot: complete "Install Anathema" window, macOS 27 Installer UI.
  Installer Progress on this target is the stock RunAtLoad job, idle without an installer client (IASUnifiedProgress).
- Partial redraws after the first frame: the kext's dp_resBlit was copying an old IOAccel resource over VRAM at 20 Hz;
  disabled.
- **Input does not work yet.** `hidutil list` shows only IOHIDSystem: QEMU's USB mouse/keyboard match as USB devices
  but nothing makes HID services of them. 27 has no kernel USB HID driver (USB HID moved to the DriverKit
  AppleUserHIDDrivers dext), and driverkitd/dexts don't run here. So the cursor never moves and neither QEMU sendkey
  nor CGEventPost reach the Installer. Next: run the HID dext, or add a virtual HID device (IOHIDUserDevice from a
  daemon, or an IOHIDDevice in the kext fed by QEMU input).
- Recipe that shows the Installer today (r68 minus nav): boot, `launchctl setenv` the 5 CA_ vars, kill WindowServer,
  wait 45s, a JXA window first, Installer with the package, then page flip off from osadbg.
- **ff21**: launchd job net.summyt.anathema.showinstaller runs the whole recipe at boot (`ff21/showinstaller.sh`).
  A plain boot of stick_m27r.img (no cmd disk) shows the Installer as the active window about 5 min in (b79).
