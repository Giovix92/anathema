#!/usr/bin/env python3
"""Rename the exclaves entitlements inside a WindowServer binary so the kernel no longer sees them.

Experiment for the WindowServer errno 2 (see docs/notes-windowserver.md): WindowServer carries
com.apple.private.exclaves.conclave-host, an entitlement Intel Macs never have. This changes the
last character of that key (same length, so every offset, the XML entitlements and the DER
entitlements blob stay well-formed). The code signature hash no longer matches, which does not
matter here because the trust cache is skipped and the AMFI stand-in returns 0.

Works on a thin or fat Mach-O. Writes to a NEW file; never touches the input.

    python3 ws_neutralize_conclave.py <in-WindowServer> <out-WindowServer>
"""
import sys

KEYS = [b"com.apple.private.exclaves.conclave-host"]


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    src, dst = sys.argv[1:]
    data = bytearray(open(src, "rb").read())
    total = 0
    for key in KEYS:
        bad = key[:-1] + b"x"
        assert len(bad) == len(key)
        n = data.count(key)
        total += n
        data = data.replace(key, bad)
        print(f"{key.decode()}: {n} occurrence(s) renamed")
    if not total:
        sys.exit("nothing to patch (key not found), output not written")
    open(dst, "wb").write(data)
    print(f"wrote {dst} ({len(data)} bytes)")


if __name__ == "__main__":
    main()
