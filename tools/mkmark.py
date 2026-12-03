#!/usr/bin/env python3
"""Builds xmark.bin: early-boot progress markers for anathema-xboot.

Each marker is a small cave hooked onto the entry of a kernel function. When the function runs,
the cave loads the marker number and calls a shared routine that:
  * writes the number to CMOS register 1, but only if it is higher than the value already there,
    so the register holds the furthest point reached. anathema-xboot prints it on the next boot as
    "previous boot trail: last marker N" and clears it. CMOS is battery backed, so this also works
    on machines with no serial port and no usable framebuffer, even across a forced power-off;
  * prints "[Mxx]" on COM1 (0x3f8), so the order can be checked in QEMU.
The cave then runs the displaced prologue instructions and jumps back into the function.

Flag hooks (kernel_trap, panic) instead OR a bit into CMOS register 3, shown on the next boot as
"previous boot flags", so a hang can be told apart from a panic that waits for a debugger.

Numbers are stored as BCD (14 -> 0x14): registers 1 and 3 are the RTC seconds and minutes alarms,
and firmware resets them at startup when they do not hold a valid BCD value (OVMF does). BCD keeps
the order, so the "keep the higher marker" compare still works.

The caves use port I/O and the stack only, so they work under any page tables. Only a few known
position-independent prologues are accepted, and sites the loader's own patches touch are skipped.

usage: tools/mkmark.py KERNEL [--patches crates/anathema-xboot/src/patches.rs] [--out xmark.bin]
       [--list]

Blob format (read by install_markers in crates/anathema-xboot/src/main.rs), little endian:
  u32 magic 0x4b52414d ("MARK"), u32 count, then per entry:
  u64 site_pa, u8 site_len, u8[8] expected site bytes, u64 cave_pa, u16 cave_len, cave bytes.
An entry with site_pa 0 only copies its bytes (the shared routine); it comes first.
"""
import argparse
import re
import struct
import sys

KBASE = 0xffffff8000000000
MAGIC = 0x4B52414D

# Marker number -> kernel symbol, numbered in the order a working boot first reaches them (checked
# with the [Mxx] output in QEMU), because CMOS only keeps the highest number seen. Functions whose
# prologue the cave cannot displace (_rtclock_early_init, _console_init, _machine_startup,
# _PE_init_iokit, _mca_cpu_init) are left out.
MARKERS = [
    (1, "_vstart"),
    (2, "_serial_init"),
    (3, "_PE_init_platform"),
    (4, "_cpuid_set_info"),
    (5, "_i386_init"),
    (6, "_tsc_init"),
    (7, "_cpu_init"),
    (8, "_i386_vm_init"),
    (9, "_pmap_bootstrap"),
    (10, "_initialize_screen"),
    (11, "_pmap_startup"),
    (12, "_lapic_init"),
    (13, "_lapic_configure"),
    (14, "_install_real_mode_bootstrap"),
    (15, "_cpu_thread_init"),
    (16, "_mp_cpus_call_cpu_init"),
    (17, "_rtclock_init"),
    (18, "_sched_init_thread"),
    (19, "_kdp_core_init"),
    (20, "_zlib_stage_initialize"),
    (21, "_deflateInit2_"),
    (22, "_buffer_stage_initialize"),
    (23, "_progress_notify_stage_initialize"),
    (24, "_StartIOKitMatching"),
    (25, "_commpage_populate"),
    (26, "_IOKitInitializeTime"),
    (27, "_dlil_init"),
]

# Flag bit -> kernel symbol, OR-ed into CMOS register 3 (bits 0 and 1 only, so the value stays a
# valid BCD minute). The letter goes to COM1 as "[T]" / "[P]".
FLAGS = [
    (1, "_kernel_trap", "T"),
    (2, "_panic", "P"),
]

# Free, executable padding at the end of the kernel's __TEXT segment (after __eh_frame, which
# ends at pa 0xc42698), minus what the loader already uses there: the early vm stub (0xc42700,
# 37 bytes), the early pv repair code (0xc42800, 197 bytes), the commpage stubs (CP_PA 0xc42a00),
# the AMD cpuid cave (0xc42c00), xcp2 (CP2_PA 0xc42c40, up to 0x2f0 bytes) and the boot report's kputc
# cave (KPUTC_CAVE_PA 0xc42f40, under 0x80 bytes; a test in acpi_and_patches.rs holds it to that).
CAVE_WINDOWS = [
    (0xC426A0, 0xC42700),
    (0xC42730, 0xC42800),
    (0xC428D0, 0xC42A00),
    (0xC42FC0, 0xC43000),
]

PUSH_RBP_MOV = bytes([0x55, 0x48, 0x89, 0xE5])  # push rbp; mov rbp, rsp


def prologue_len(b):
    """Length of the displaced bytes (>= 5, whole instructions, position independent), or None."""
    if b[:4] != PUSH_RBP_MOV:
        return None
    rest = b[4:]
    if rest[0] in (0x41,) and 0x54 <= rest[1] <= 0x57:  # push r12-r15
        return 6
    if 0x50 <= rest[0] <= 0x57:  # push rax-rdi
        return 5
    if rest[0] == 0x48 and rest[1] == 0x83 and rest[2] == 0xEC:  # sub rsp, imm8
        return 8
    if rest[0] == 0x48 and rest[1] == 0x81 and rest[2] == 0xEC:  # sub rsp, imm32
        return 11
    return None


def parse_kernel(data):
    assert struct.unpack_from("<I", data, 0)[0] == 0xFEEDFACF, "not a 64-bit Mach-O"
    ncmds = struct.unpack_from("<I", data, 16)[0]
    off, segs, symtab = 32, [], None
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", data, off)
        if cmd == 0x19:
            vmaddr, vmsize, fileoff, filesize = struct.unpack_from("<QQQQ", data, off + 24)
            segs.append((vmaddr, filesize, fileoff))
        elif cmd == 0x2:
            symtab = struct.unpack_from("<IIII", data, off + 8)
        off += size
    syms = {}
    symoff, nsyms, stroff, _ = symtab
    for i in range(nsyms):
        strx, ntype, _, _, value = struct.unpack_from("<IBBHQ", data, symoff + i * 16)
        if ntype & 0xE0 or (ntype & 0x0E) != 0x0E or value == 0:
            continue
        end = data.index(b"\0", stroff + strx)
        syms.setdefault(data[stroff + strx:end].decode(errors="replace"), value)
    return segs, syms


def read_va(data, segs, va, n):
    for vmaddr, filesize, fileoff in segs:
        if vmaddr <= va and va + n <= vmaddr + filesize:
            o = fileoff + (va - vmaddr)
            return data[o:o + n]
    return None


def patched_ranges(path):
    """(start_pa, end_pa) of every loader patch, from patches.rs."""
    text = open(path, encoding="utf-8").read()
    out = []
    for m in re.finditer(r"va:\s*(0x[0-9a-fA-F_]+),\s*expect:\s*&(\[[^\]]*\])", text):
        va = int(m.group(1).replace("_", ""), 16)
        body = m.group(2)
        rep = re.match(r"\[\s*0u8\s*;\s*(\d+)\s*\]", body)
        n = int(rep.group(1)) if rep else len([x for x in body.strip("[]").split(",") if x.strip()])
        out.append((va - KBASE, va - KBASE + n))
    return out


def bcd(n):
    assert 0 <= n < 60
    return int(str(n), 16)


def shared_code():
    """Entered with the BCD marker number in al (rax saved by the caller): keep the higher value in
    CMOS register 1 and print "[Mxx]" on COM1."""
    c = bytearray()
    c += bytes([0x52])                          # push rdx
    c += bytes([0x88, 0xC2])                    # mov dl, al
    c += bytes([0xB0, 0x01, 0xE6, 0x70])        # mov al, 1; out 0x70, al
    c += bytes([0xE4, 0x71])                    # in al, 0x71
    c += bytes([0x38, 0xD0])                    # cmp al, dl
    c += bytes([0x73, 0x08])                    # jae +8 (keep the higher marker)
    c += bytes([0xB0, 0x01, 0xE6, 0x70])        # mov al, 1; out 0x70, al
    c += bytes([0x88, 0xD0, 0xE6, 0x71])        # mov al, dl; out 0x71, al
    c += bytes([0x88, 0xD4])                    # mov ah, dl
    c += bytes([0x66, 0xBA, 0xF8, 0x03])        # mov dx, 0x3f8
    c += bytes([0xB0, ord("["), 0xEE])          # mov al, '['; out dx, al
    c += bytes([0xB0, ord("M"), 0xEE])          # mov al, 'M'; out dx, al
    c += bytes([0x88, 0xE0, 0xC0, 0xE8, 0x04])  # mov al, ah; shr al, 4
    c += bytes([0x04, 0x30, 0xEE])              # add al, '0'; out dx, al
    c += bytes([0x88, 0xE0, 0x24, 0x0F])        # mov al, ah; and al, 0x0f
    c += bytes([0x04, 0x30, 0xEE])              # add al, '0'; out dx, al
    c += bytes([0xB0, ord("]"), 0xEE])          # mov al, ']'; out dx, al
    c += bytes([0x5A, 0xC3])                    # pop rdx; ret
    return bytes(c)


def back_jump(c, site_pa, slen, cave_pa):
    back = (site_pa + slen) - (cave_pa + len(c) + 5)
    return bytes([0xE9]) + struct.pack("<i", back)  # jmp back into the function


def cave_code(num, site_pa, slen, displaced, cave_pa, shared_pa):
    assert 0 < num < 60
    c = bytearray()
    c += bytes([0x50, 0xB0, bcd(num)])          # push rax; mov al, bcd(num)
    c += bytes([0xE8]) + struct.pack("<i", shared_pa - (cave_pa + len(c) + 5))  # call shared
    c += bytes([0x58])                          # pop rax
    c += displaced                              # the instructions the hook replaced
    return bytes(c + back_jump(c, site_pa, slen, cave_pa))


def flag_code(bit, letter, site_pa, slen, displaced, cave_pa):
    c = bytearray()
    c += bytes([0x50, 0x52])                    # push rax; push rdx
    c += bytes([0xB0, 0x03, 0xE6, 0x70])        # mov al, 3; out 0x70, al
    c += bytes([0xE4, 0x71, 0x0C, bit])         # in al, 0x71; or al, bit
    c += bytes([0x88, 0xC4])                    # mov ah, al
    c += bytes([0xB0, 0x03, 0xE6, 0x70])        # mov al, 3; out 0x70, al
    c += bytes([0x88, 0xE0, 0xE6, 0x71])        # mov al, ah; out 0x71, al
    c += bytes([0x66, 0xBA, 0xF8, 0x03])        # mov dx, 0x3f8
    for ch in "[" + letter + "]":
        c += bytes([0xB0, ord(ch), 0xEE])       # mov al, ch; out dx, al
    c += bytes([0x5A, 0x58])                    # pop rdx; pop rax
    c += displaced                              # the instructions the hook replaced
    return bytes(c + back_jump(c, site_pa, slen, cave_pa))


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("kernel")
    ap.add_argument("--patches", default="crates/anathema-xboot/src/patches.rs")
    ap.add_argument("--out", default="xmark.bin")
    ap.add_argument("--list", action="store_true", help="only print the sites")
    a = ap.parse_args()

    data = open(a.kernel, "rb").read()
    segs, syms = parse_kernel(data)
    patched = patched_ranges(a.patches)
    nums = [n for n, _ in MARKERS]
    assert nums == sorted(nums) and len(set(nums)) == len(nums), "marker numbers must grow"

    windows = [list(w) for w in CAVE_WINDOWS]

    def alloc(size):
        win = next((w for w in windows if w[1] - w[0] >= size), None)
        if win is None:
            return None
        pa = win[0]
        win[0] += size
        return pa

    shared = shared_code()
    shared_pa = alloc(len(shared))
    entries = [(0, b"", shared_pa, shared)]
    print("  shared routine                   cave %#x (%d bytes)" % (shared_pa, len(shared)))

    hooks = [("M%02d" % n, sym, n, None) for n, sym in MARKERS]
    hooks += [("F%d " % b, sym, b, letter) for b, sym, letter in FLAGS]
    for tag, sym, num, letter in hooks:
        va = syms.get(sym)
        if va is None:
            print("  %s %-28s skipped: no such symbol" % (tag, sym))
            continue
        site_pa = va - KBASE
        head = read_va(data, segs, va, 16)
        slen = prologue_len(head) if head else None
        if slen is None:
            got = head[:8].hex(" ") if head else "?"
            print("  %s %-28s skipped: prologue %s not handled" % (tag, sym, got))
            continue
        if any(s < site_pa + slen and site_pa < e for s, e in patched):
            print("  %s %-28s skipped: a loader patch touches its first %d bytes" % (tag, sym, slen))
            continue

        def build(cave_pa):
            if letter is None:
                return cave_code(num, site_pa, slen, head[:slen], cave_pa, shared_pa)
            return flag_code(num, letter, site_pa, slen, head[:slen], cave_pa)

        cave_pa = alloc(len(build(0)))
        if cave_pa is None:
            print("  %s %-28s skipped: no cave space left" % (tag, sym))
            continue
        code = build(cave_pa)
        entries.append((site_pa, head[:slen], cave_pa, code))
        print("  %s %-28s site pa %#x  %s  cave %#x (%d bytes)"
              % (tag, sym, site_pa, head[:slen].hex(" "), cave_pa, len(code)))

    if a.list:
        return
    blob = bytearray(struct.pack("<II", MAGIC, len(entries)))
    for site_pa, displaced, cave_pa, code in entries:
        blob += struct.pack("<QB", site_pa, len(displaced)) + displaced[:8].ljust(8, b"\0")
        blob += struct.pack("<QH", cave_pa, len(code)) + code
    open(a.out, "wb").write(blob)
    print("%s: %d entries, %d bytes" % (a.out, len(entries), len(blob)))


if __name__ == "__main__":
    sys.exit(main())
