# Boot report for real hardware

When a test PC shows no boot text and has no serial port, the loader can still tell you how far the kernel got.
One failed boot is usually enough.

## Use it

1. Create an empty file `\anathema\xreport` on the stick's ESP.
2. Boot Anathema as usual. If the kernel panics, the PC now restarts by itself instead of hanging.
3. Boot Anathema once more. Before "leaving boot services" it writes `\anathema\report.txt` about the previous run.
   You can switch the PC off after that.
4. Attach `report.txt` to your issue.

A hang without a panic does not restart the PC, and switching it off clears the RAM, so there is no report for it.
Take a photo of the screen instead (with `-v`, and without `serial=` on a PC that has no COM1 port, or the screen
stops at `kdp_core zlib memory`).

## What the report contains

- CPU model, family and x2APIC state, firmware vendor and revision, RAM size, framebuffer, boot args.
- How the run ended: which reset hook ran (a panic exit) or none (the machine reset itself, often a triple fault).
- About 110 checkpoints: the kernel's boot path from `i386_init` into IOKit (the direct callees of the early boot
  functions, listed with `tools/callgraph.py`) plus the trap, interrupt and machine-check entries. For each: reached
  or not and how often, then the last one entered and the order of the last 256 entries.
- The panic text, and the last 80 lines of the kernel log and of the kernel's serial (`kprintf`) output.

Network hardware addresses and UUIDs are replaced, and lines that name serial numbers are dropped, so the report
can go into a public issue. Read it once before posting anyway. `\anathema\kernel-prev.log` holds the same logs
unfiltered and is meant for local use only.

## How it works

The loader moves the kernel's log buffers (`msgbuf`, the panic buffer) and a copy of its `kprintf` output into a
fixed area at 48 MiB that it reports as part of the kernel image. The next start reads that area before anything
else and writes the report. Checkpoints are 5-byte jumps at function starts into small routines that count the
entry and run the moved instructions; functions whose first instructions cannot move are listed as not hooked.
Panic exits get a jump into a routine that records its number, writes the caches back to RAM (`wbinvd`; a warm
reset drops dirty cache lines, and with them the panic text) and resets the machine.

## For debugging: `\anathema\xstop`

Whitespace-separated tokens, kernel VAs in hex:

- `R<va>` reset there (shows up as the next reset hook number in the report)
- `P<va>` `ud2` there, to test the panic path
- `<va>` `jmp $` there (hang = reached)
- `L<n>` spin at loader stage n after boot services are gone (1: right after exit, 4: right before the jump)
- `A<va>` checkpoint right after the `call rel32` at that VA returns (listed as "after the call at ..." in the report)
- `B<va>=<hex>` write those bytes (up to 16) over kernel code at that VA, after every other patch, to try a fix
  without rebuilding the loader
