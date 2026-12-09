#!/bin/sh
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Jonatas Wingeter

# =============================================================================
# qemu-check.sh — boots the kernel in QEMU without a window and checks the
# serial output.
#
# Usage: scripts/qemu-check.sh <log-file> <timeout-in-seconds> <qemu> [args...]
#
# The kernel must be built with the `qemu-exit` feature: when boot finishes it
# writes 0x10 to port 0xF4, and QEMU exits with status 33.
# If something hangs, the watchdog kills QEMU after the timeout.
# =============================================================================
set -u

log=$1
timeout=$2
shift 2

rm -f "$log"
"$@" -display none -serial "file:$log" &
qemu_pid=$!

( sleep "$timeout" && kill "$qemu_pid" 2>/dev/null ) &
watchdog_pid=$!

wait "$qemu_pid"
status=$?
{ kill "$watchdog_pid" && wait "$watchdog_pid"; } 2>/dev/null

# The full log includes firmware and GRUB messages; show only the kernel's
# part (from the banner onward).
sed -n '/╔/,$p' "$log" 2>/dev/null
echo

if [ "$status" -eq 33 ] && grep -q "Kernel initialized" "$log"; then
    echo "==> OK: the kernel booted correctly."
    exit 0
else
    echo "==> FAILED (QEMU status: $status; 33 = success, anything else = error/timeout)"
    exit 1
fi
