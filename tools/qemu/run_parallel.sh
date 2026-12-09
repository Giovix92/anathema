#!/bin/bash
# Run multiple QEMU disk boots in parallel using shared read-only snapshots/overlays.
# usage:
#   IMG=/tmp/full.img CPUS="Haswell EPYC Skylake-Client" WAIT=120 STOP_ON_PANIC=1 tools/qemu/run_parallel.sh
#   IMG=/tmp/full.img REPEAT=4 QCPU=Haswell WAIT=120 tools/qemu/run_parallel.sh
set -e

HERE=$(cd "$(dirname "$0")" && pwd)
IMG=${IMG:-/tmp/two.img}
CPUS=${CPUS:-${QCPU:-Haswell}}
REPEAT=${REPEAT:-1}
JOBS=${JOBS:-4}
PREFIX=${PREFIX:-par}

declare -a PIDS TAGS
RUNNING=0

launch_one() {
  local tag=$1 cpu=$2
  TAG="$tag" IMG="$IMG" QCPU="$cpu" SNAP="${SNAP:-1}" OVERLAY="${OVERLAY:-}" \
    WAIT="${WAIT:-120}" STOP_ON_PANIC="${STOP_ON_PANIC:-1}" UNTIL="${UNTIL:-}" \
    bash "$HERE/rundisk2.sh" &
  PIDS+=($!)
  TAGS+=("$tag")
  RUNNING=$((RUNNING + 1))
  if [ "$RUNNING" -ge "$JOBS" ]; then
    wait "${PIDS[0]}" 2>/dev/null || true
    PIDS=("${PIDS[@]:1}")
    RUNNING=$((RUNNING - 1))
  fi
}

ALL_TAGS=()
for cpu in $CPUS; do
  for r in $(seq 1 "$REPEAT"); do
    safe_cpu=$(printf '%s' "$cpu" | tr '[:upper:]' '[:lower:]' | tr -cs 'a-z0-9_-' '-')
    if [ "$REPEAT" -gt 1 ]; then
      tag="${PREFIX}_${safe_cpu}_r${r}"
    else
      tag="${PREFIX}_${safe_cpu}"
    fi
    ALL_TAGS+=("$tag")
    launch_one "$tag" "$cpu"
  done
done

for pid in "${PIDS[@]}"; do
  wait "$pid" 2>/dev/null || true
done

echo "--- parallel summary (${#ALL_TAGS[@]} runs) ---"
for tag in "${ALL_TAGS[@]}"; do
  log="/tmp/serial_${tag}.log"
  if [ -f "$log" ]; then
    lines=$(wc -l < "$log" | tr -d ' ')
    hit=$(grep -aE 'panic\(cpu|Debugger called:|hello, launchd|BaseSystem environment|anx loadkext' "$log" | tail -1 | cut -c1-120)
    echo "  [$tag] lines=$lines ${hit:+last=\"$hit\"}"
  else
    echo "  [$tag] no serial log"
  fi
done
