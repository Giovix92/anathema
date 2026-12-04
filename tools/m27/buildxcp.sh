#!/bin/bash
# Builds the loader's kernel caves (xcp.bin, xcp2.bin, xcp3.bin) from this worktree's tools/ sources into
# D:\anathema-cache\xcp-m27, in WSL (bash /mnt/d/anathema-wt/tools/m27/buildxcp.sh). The sources are copied with
# CR stripped first, since the Windows checkout has CRLF line endings.
set -e
cd /mnt/d/anathema-wt
rm -rf /tmp/xt; mkdir -p /tmp/xt /mnt/d/anathema-cache/xcp-m27
for f in mkxcp.sh commpage_stub.c commpage_enter.c loadkexts.c xcplink.py; do tr -d '\r' < tools/$f > /tmp/xt/$f; done
bash /tmp/xt/mkxcp.sh /mnt/d/anathema-cache/xcp-m27
ls -l /mnt/d/anathema-cache/xcp-m27
md5sum /mnt/d/anathema-cache/xcp-m27/* crates/anathema-setup/assets/xcp*.bin
grep -a -c "Sandbox stand-in" /mnt/d/anathema-cache/xcp-m27/xcp3.bin
