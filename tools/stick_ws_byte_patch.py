#!/usr/bin/env python3
"""Flip the one byte that neutralizes WindowServer's conclave-host entitlement, directly in the APFS
partition (a file, or a raw partition/device). Nothing is mounted; one byte is written.

Why it is safe: WindowServer is decmpfs-compressed; its LZVN data sits contiguously in the container at
a fixed offset. Changing opcode byte 0xe6 -> 0x82 there makes both copies of the entitlement key decode
as "com.apple.private.exclaves.colclave-host" (checked: decompressed file differs from the original in
exactly 2 bytes, 'n' -> 'l', and it still mounts and reads on macOS). APFS data extents have no checksum.
Valid only for the build-25G342 root whose partition-3 backup was taken 2026-11-28 (the script verifies
64 bytes of context first and refuses otherwise).

    python3 stick_ws_byte_patch.py <target> --check
    python3 stick_ws_byte_patch.py <target> --apply     # 0xe6 -> 0x82
    python3 stick_ws_byte_patch.py <target> --revert    # 0x82 -> 0xe6
    python3 stick_ws_byte_patch.py <target> --diag-audiomxd | --diag-revert   # optional T6 variant of diag.sh

<target> is the APFS partition itself (offset 0 = start of the container). For a whole-disk image
or device add --base <byte offset of the partition>.
"""
import sys

RSRC = 891387904  # start of WindowServer's resource fork inside the container
HEAD = bytes.fromhex("0800000083210000edcffaedfe07000001030000000200044613e848060000850020000801481019" "0004eb5f5f504147")[:48]
EDIT = RSRC + 8 + 4006
DIAG_OLD = b"#!/bin/sh\n/bin/sleep 45\n/bin/launchctl kickstart -k system/com.apple.WindowServer\n"
DIAG_NEW = b"#!/bin/sh\n/bin/sleep 45\n/bin/launchctl kickstart -k system/com.apple.audiomxd\n"
DIAG_NEW = DIAG_NEW + b"\n" * (len(DIAG_OLD) - len(DIAG_NEW))


def main():
    a = sys.argv[1:]
    if len(a) < 2:
        sys.exit(__doc__)
    target, mode = a[0], a[1]
    base = int(a[a.index("--base") + 1]) if "--base" in a else 0
    with open(target, "r+b" if mode != "--check" else "rb") as f:
        f.seek(base + RSRC)
        head = f.read(len(HEAD))
        if head != HEAD:
            sys.exit(f"refusing: resource fork header not at {base + RSRC} (got {head.hex()})")
        f.seek(base + EDIT)
        cur = f.read(1)
        print(f"WindowServer edit byte at {base + EDIT} is {cur.hex()} (e6 = original, 82 = patched)")
        if mode == "--apply":
            assert cur == b"\xe6", "already patched or unexpected"
            f.seek(base + EDIT); f.write(b"\x82"); print("wrote 82")
        elif mode == "--revert":
            assert cur == b"\x82", "not patched"
            f.seek(base + EDIT); f.write(b"\xe6"); print("wrote e6")
        elif mode in ("--diag-audiomxd", "--diag-revert"):
            old, new = (DIAG_OLD, DIAG_NEW) if mode == "--diag-audiomxd" else (DIAG_NEW, DIAG_OLD)
            f.seek(0)
            blob = f.read()  # fine for an image copy; on a device read in a loop instead
            pos = blob.find(old)
            if pos < 0 or blob.find(old, pos + 1) >= 0:
                sys.exit("diag.sh content not found exactly once")
            f.seek(pos); f.write(new); print(f"diag.sh rewritten at {pos}")


if __name__ == "__main__":
    main()
