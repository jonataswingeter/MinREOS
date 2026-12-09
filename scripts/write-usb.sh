#!/bin/sh
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Jonatas Wingeter

# =============================================================================
# write-usb.sh — writes the MinREOS ISO to a USB stick to boot a real PC.
#
#   WARNING: ALL contents of the USB stick will be ERASED.
#
# Usage:
#   scripts/write-usb.sh build/minreos.iso            # list external disks
#   scripts/write-usb.sh build/minreos.iso /dev/disk4 # macOS
#   scripts/write-usb.sh build/minreos.iso /dev/sdb   # Linux
#
# Safeguards: only accepts external/removable disks and asks for confirmation
# by typing the disk name.
# =============================================================================
set -eu

iso=${1:-}
disk=${2:-}

if [ -z "$iso" ] || [ ! -f "$iso" ]; then
    echo "Usage: $0 <file.iso> [disk]"
    echo "ISO not found. Run 'make' first."
    exit 1
fi

os=$(uname -s)

if [ -z "$disk" ]; then
    echo "External disks found:"
    echo
    if [ "$os" = "Darwin" ]; then
        diskutil list external physical
    else
        lsblk -d -o NAME,SIZE,MODEL,TRAN,RM
    fi
    echo
    echo "Pick the USB stick and run again, e.g.: $0 $iso /dev/disk4"
    exit 0
fi

if [ "$os" = "Darwin" ]; then
    info=$(diskutil info "$disk") || { echo "Disk $disk not found."; exit 1; }
    if ! echo "$info" | grep -Eq "Device Location: +External|Removable Media: +(Removable|Yes)"; then
        echo "Refused: $disk does not look like an external/removable disk."
        exit 1
    fi
    echo "$info" | grep -E "Device / Media Name|Disk Size|Device Location" || true
    raw="/dev/r${disk#/dev/}"   # /dev/rdiskN is much faster than /dev/diskN
else
    name=${disk#/dev/}
    if [ "$(cat "/sys/block/$name/removable" 2>/dev/null)" != "1" ]; then
        echo "Refused: $disk is not a removable disk."
        exit 1
    fi
    lsblk -d -o NAME,SIZE,MODEL "$disk"
    raw=$disk
fi

echo
echo "ALL contents of $disk will be ERASED and replaced by $iso."
printf "To confirm, type the disk name (%s): " "$disk"
read -r answer
if [ "$answer" != "$disk" ]; then
    echo "Cancelled."
    exit 1
fi

if [ "$os" = "Darwin" ]; then
    diskutil unmountDisk "$disk"
    sudo dd if="$iso" of="$raw" bs=4m
    sync
    diskutil eject "$disk"
else
    sudo umount "$disk"* 2>/dev/null || true
    sudo dd if="$iso" of="$raw" bs=4M status=progress conv=fsync
fi

echo "==> Done! You can remove the USB stick and boot the ThinkPad from it (F12)."
