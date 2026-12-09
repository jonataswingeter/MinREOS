// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! Parsing of the Multiboot2 information structure.
//!
//! The bootloader hands us (in EBX -> second argument of kernel_main) the
//! address of this structure:
//!
//! ```text
//!   u32 total_size | u32 reserved | tag | tag | ... | end tag (type 0)
//!
//!   each tag:  u32 type | u32 size | data...   (8-byte aligned)
//! ```
//!
//! Specification: https://www.gnu.org/software/grub/manual/multiboot2/multiboot.html

use core::ffi::{CStr, c_char};

pub const BOOTLOADER_MAGIC: u32 = 0x36D7_6289;

// Tag types we use.
const TAG_END: u32 = 0;
const TAG_CMDLINE: u32 = 1;
const TAG_BOOTLOADER_NAME: u32 = 2;
const TAG_MEMORY_MAP: u32 = 6;
const TAG_FRAMEBUFFER: u32 = 8;
const TAG_EFI32_SYSTEM_TABLE: u32 = 11;
const TAG_EFI64_SYSTEM_TABLE: u32 = 12;

/// Reads a value of type `T` at physical address `addr`.
fn read<T: Copy>(addr: usize) -> T {
    // SAFETY: only called with addresses inside the Multiboot2 structure,
    // which lies in memory mapped by entry.asm.
    unsafe { (addr as *const T).read_unaligned() }
}

pub struct BootInfo {
    start: usize,
    end: usize,
}

/// A tag: type + start address (including the 8-byte header).
#[derive(Clone, Copy)]
struct Tag {
    kind: u32,
    addr: usize,
    size: usize,
}

impl BootInfo {
    /// # Safety
    /// `addr` must be the address handed over by a Multiboot2 bootloader.
    pub unsafe fn from_addr(addr: u32) -> BootInfo {
        let start = addr as usize;
        let total_size: u32 = read(start);
        BootInfo { start, end: start + total_size as usize }
    }

    fn tags(&self) -> impl Iterator<Item = Tag> + '_ {
        let mut next = self.start + 8; // skip total_size + reserved
        core::iter::from_fn(move || {
            if next + 8 > self.end {
                return None;
            }
            let tag = Tag { kind: read(next), addr: next, size: read::<u32>(next + 4) as usize };
            if tag.kind == TAG_END || tag.size < 8 {
                return None;
            }
            next += (tag.size + 7) & !7; // next tag: 8-byte aligned
            Some(tag)
        })
    }

    fn find(&self, kind: u32) -> Option<Tag> {
        self.tags().find(|t| t.kind == kind)
    }

    pub fn bootloader_name(&self) -> Option<&'static str> {
        self.find(TAG_BOOTLOADER_NAME).and_then(|t| c_str(t.addr + 8))
    }

    pub fn cmdline(&self) -> Option<&'static str> {
        self.find(TAG_CMDLINE).and_then(|t| c_str(t.addr + 8))
    }

    /// GRUB only passes the "EFI System Table" pointer when booted via UEFI.
    pub fn booted_via_uefi(&self) -> bool {
        self.tags().any(|t| t.kind == TAG_EFI32_SYSTEM_TABLE || t.kind == TAG_EFI64_SYSTEM_TABLE)
    }

    /// Sum of the RAM regions marked as "available" in the memory map.
    pub fn usable_memory_bytes(&self) -> Option<u64> {
        let tag = self.find(TAG_MEMORY_MAP)?;
        let entry_size: u32 = read(tag.addr + 8);
        if entry_size < 24 {
            return None;
        }
        let mut total = 0u64;
        let mut entry = tag.addr + 16;
        while entry + entry_size as usize <= tag.addr + tag.size {
            let length: u64 = read(entry + 8);
            let kind: u32 = read(entry + 16);
            if kind == 1 {
                total += length; // 1 = available RAM
            }
            entry += entry_size as usize;
        }
        Some(total)
    }

    pub fn framebuffer(&self) -> Option<FramebufferInfo> {
        let t = self.find(TAG_FRAMEBUFFER)?;
        let kind = match read::<u8>(t.addr + 29) {
            1 => FramebufferKind::Rgb {
                red: (read(t.addr + 32), read(t.addr + 33)),
                green: (read(t.addr + 34), read(t.addr + 35)),
                blue: (read(t.addr + 36), read(t.addr + 37)),
            },
            2 => FramebufferKind::EgaText,
            _ => FramebufferKind::Unsupported,
        };
        Some(FramebufferInfo {
            addr: read(t.addr + 8),
            pitch: read(t.addr + 16),
            width: read(t.addr + 20),
            height: read(t.addr + 24),
            bpp: read(t.addr + 28),
            kind,
        })
    }
}

/// The "screen" the bootloader set up for us.
#[derive(Clone, Copy, Debug)]
pub struct FramebufferInfo {
    pub addr: u64,  // physical address of the first pixel (or character)
    pub pitch: u32, // bytes per line (may be larger than width * bytes/pixel)
    pub width: u32, // in pixels (or columns, in text mode)
    pub height: u32,
    pub bpp: u8, // bits per pixel
    pub kind: FramebufferKind,
}

#[derive(Clone, Copy, Debug)]
pub enum FramebufferKind {
    /// RGB pixels. Each color: (field position in bits, size in bits).
    Rgb { red: (u8, u8), green: (u8, u8), blue: (u8, u8) },
    /// VGA text mode (2 bytes per character), typical of BIOS boot.
    EgaText,
    Unsupported,
}

/// Reads a C-style (zero-terminated) string.
fn c_str(addr: usize) -> Option<&'static str> {
    // SAFETY: Multiboot2 text tags are zero-terminated strings.
    let s = unsafe { CStr::from_ptr(addr as *const c_char) };
    s.to_str().ok()
}
