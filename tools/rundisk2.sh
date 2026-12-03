#!/bin/bash
# parallel-safe usb boot test with disk snapshot and early-exit support.
# env:
#   TAG          run identifier (default: t1)
#   IMG          primary boot image (raw or qcow2, default: /tmp/two.img)
#   ROOT         optional secondary root disk image (raw or qcow2)
#   QCPU         QEMU -cpu model (default: Haswell)
#   QSMP         QEMU -smp count (default: 1)
#   QMACH        QEMU -machine type (default: pc)
#   WAIT         max seconds to wait (default: 600)
#   SNAP=1       discard disk writes via QEMU -snapshot (parallel-safe)
#   OVERLAY=1    create a persistent qcow2 COW overlay (/tmp/overlay_$TAG.qcow2 or OVERLAY_FILE)
#   SAVEVM=name  save VM+disk snapshot via monitor savevm before exit (implies qcow2 overlay)
#   LOADVM=name  restore VM+disk snapshot via QEMU -loadvm
#   STOP_ON_PANIC=1  exit early once panic(cpu / Debugger called: appears in serial log
#   UNTIL=regex      exit early once serial log matches regex
set -e

TAG=${TAG:-t1}
IMG=${IMG:-/tmp/two.img}

# Firmware discovery: OVMF on Linux, Homebrew/usr-local edk2 on macOS
if [ -z "$OVMF_CODE" ] || [ -z "$OVMF_VARS" ]; then
  for pair in "/usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_VARS_4M.fd" \
              "/usr/share/OVMF/OVMF_CODE.fd /usr/share/OVMF/OVMF_VARS.fd" \
              "/opt/homebrew/share/qemu/edk2-x86_64-code.fd /opt/homebrew/share/qemu/edk2-i386-vars.fd" \
              "/usr/local/share/qemu/edk2-x86_64-code.fd /usr/local/share/qemu/edk2-i386-vars.fd"; do
    set -- $pair
    if [ -f "$1" ] && [ -f "$2" ]; then
      OVMF_CODE=$1
      OVMF_VARS=$2
      break
    fi
  done
fi
[ -f "$OVMF_CODE" ] && [ -f "$OVMF_VARS" ] || { echo "OVMF/edk2 firmware not found" >&2; exit 1; }

detect_fmt() {
  case "$1" in
    *.qcow2|*.QCOW2) echo "qcow2" ;;
    *)
      if [ -f "$1" ] && [ "$(dd if="$1" bs=4 count=1 2>/dev/null | od -An -tx1 | tr -d ' \n')" = "514649fb" ]; then
        echo "qcow2"
      else
        echo "raw"
      fi
      ;;
  esac
}

IMG_FMT=$(detect_fmt "$IMG")
DRIVE_PATH=$IMG
DRIVE_FMT=$IMG_FMT

if [ -n "$SAVEVM" ] && [ -z "$OVERLAY" ] && [ "$IMG_FMT" != "qcow2" ]; then
  OVERLAY=1
fi

if [ -n "$OVERLAY" ]; then
  DRIVE_PATH=${OVERLAY_FILE:-/tmp/overlay_${TAG}.qcow2}
  rm -f "$DRIVE_PATH"
  qemu-img create -f qcow2 -F "$IMG_FMT" -b "$(cd "$(dirname "$IMG")" && pwd)/$(basename "$IMG")" "$DRIVE_PATH" >/dev/null
  DRIVE_FMT="qcow2"
fi

VARS_FILE=/tmp/xvars_${TAG}.fd
VARS_FMT="raw"
if [ -n "$SAVEVM" ] || [ -n "$LOADVM" ]; then
  VARS_FILE=/tmp/xvars_${TAG}.qcow2
  VARS_FMT="qcow2"
  SIDECAR="${DRIVE_PATH}.vars.qcow2"
  if [ -n "$LOADVM" ]; then
    [ -f "$SIDECAR" ] || SIDECAR="${IMG}.vars.qcow2"
    [ -f "$SIDECAR" ] || { echo "missing vars sidecar $SIDECAR for LOADVM=$LOADVM" >&2; exit 1; }
    cp "$SIDECAR" "$VARS_FILE"
  else
    qemu-img convert -f raw -O qcow2 "$OVMF_VARS" "$VARS_FILE"
  fi
else
  cp "$OVMF_VARS" "$VARS_FILE"
fi

rm -f "/tmp/qmon_${TAG}.sock" "/tmp/serial_${TAG}.log"
SNAPFLAG=""
[ -n "$SNAP" ] && [ -z "$OVERLAY" ] && [ -z "$SAVEVM" ] && [ -z "$LOADVM" ] && SNAPFLAG="-snapshot"

EXTRA_DRIVES=()
if [ -n "$ROOT" ]; then
  ROOT_FMT=$(detect_fmt "$ROOT")
  ROOT_PATH=$ROOT
  if [ -n "$OVERLAY" ]; then
    ROOT_PATH="/tmp/root_overlay_${TAG}.qcow2"
    rm -f "$ROOT_PATH"
    qemu-img create -f qcow2 -F "$ROOT_FMT" -b "$(cd "$(dirname "$ROOT")" && pwd)/$(basename "$ROOT")" "$ROOT_PATH" >/dev/null
    ROOT_FMT="qcow2"
  fi
  EXTRA_DRIVES+=(-drive "file=$ROOT_PATH,format=$ROOT_FMT,if=none,id=rootdisk" -device "usb-storage,bus=xhci.0,drive=rootdisk")
fi

LOADFLAG=()
[ -n "$LOADVM" ] && LOADFLAG=(-loadvm "$LOADVM")

qemu-system-x86_64 -machine "${QMACH:-pc}" -cpu "${QCPU:-Haswell}" -m "${QMEM:-2G}" -smp "${QSMP:-1}" \
  -accel "${QACCEL:-tcg}" -display none -no-reboot $SNAPFLAG "${LOADFLAG[@]}" \
  -drive "if=pflash,format=raw,readonly=on,file=$OVMF_CODE" \
  -drive "if=pflash,format=$VARS_FMT,file=$VARS_FILE" \
  -device qemu-xhci,id=xhci \
  -drive "file=$DRIVE_PATH,format=$DRIVE_FMT,if=none,id=usbstick" \
  -device usb-storage,bus=xhci.0,drive=usbstick,bootindex=0 \
  "${EXTRA_DRIVES[@]}" \
  -serial "file:/tmp/serial_${TAG}.log" -monitor "unix:/tmp/qmon_${TAG}.sock,server,nowait" >/dev/null 2>&1 &
QPID=$!

MAX_WAIT=${WAIT:-600}
ELAPSED=0
while [ "$ELAPSED" -lt "$MAX_WAIT" ]; do
  kill -0 "$QPID" 2>/dev/null || break
  if [ -n "$UNTIL" ] && [ -f "/tmp/serial_${TAG}.log" ] && grep -qE "$UNTIL" "/tmp/serial_${TAG}.log" 2>/dev/null; then
    break
  fi
  if [ -n "$STOP_ON_PANIC" ] && [ -f "/tmp/serial_${TAG}.log" ] && grep -qE "panic\(cpu|Debugger called:" "/tmp/serial_${TAG}.log" 2>/dev/null; then
    sleep 2
    break
  fi
  sleep 1
  ELAPSED=$((ELAPSED + 1))
done

if [ -n "$SAVEVM" ] && [ -S "/tmp/qmon_${TAG}.sock" ]; then
  python3 - "/tmp/qmon_${TAG}.sock" "$SAVEVM" <<'EOF'
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
s.settimeout(30)
s.sendall(f"savevm {sys.argv[2]}\nquit\n".encode())
time.sleep(2)
while True:
    try:
        data = s.recv(65536)
        if not data:
            break
    except Exception:
        break
EOF
  cp "$VARS_FILE" "${DRIVE_PATH}.vars.qcow2"
fi

kill "$QPID" 2>/dev/null || true
wait "$QPID" 2>/dev/null || true
echo "done $TAG (${ELAPSED}s)"
