// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! Low-level access to the x86_64 CPU (instructions Rust does not expose).
//!
//! On x86, some devices do not live in memory but in a separate address
//! space of 65536 "I/O ports", accessed with the `in` and `out`
//! instructions. The serial port and the VGA cursor are examples.

use core::arch::asm;

/// Writes a byte to an I/O port.
///
/// # Safety
/// Writing to the wrong port can reconfigure hardware arbitrarily.
#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
    }
}

/// Reads a byte from an I/O port.
///
/// # Safety
/// Reading some ports has side effects on the device.
#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!("in al, dx", out("al") value, in("dx") port, options(nomem, nostack, preserves_flags));
    }
    value
}

/// CPU brand name, e.g.: "Intel(R) Core(TM) i5-8365U CPU @ 1.60GHz".
///
/// The CPUID instruction, in leaves 0x80000002..0x80000004, returns 48 bytes
/// of text (16 bytes per call, in the EAX, EBX, ECX, EDX registers).
pub fn cpu_brand(buffer: &mut [u8; 48]) -> &str {
    use core::arch::x86_64::__cpuid;

    #[allow(unused_unsafe)] // `__cpuid` is unsafe in some Rust versions
    let max_leaf = unsafe { __cpuid(0x8000_0000) }.eax;
    if max_leaf < 0x8000_0004 {
        return "unknown";
    }
    for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
        #[allow(unused_unsafe)]
        let r = unsafe { __cpuid(leaf) };
        for (j, reg) in [r.eax, r.ebx, r.ecx, r.edx].into_iter().enumerate() {
            let start = i * 16 + j * 4;
            buffer[start..start + 4].copy_from_slice(&reg.to_le_bytes());
        }
    }
    let text = core::str::from_utf8(buffer).unwrap_or("unknown");
    text.trim_matches(|c: char| c == '\0' || c == ' ')
}

/// Disables interrupts and halts the CPU forever.
pub fn halt_loop() -> ! {
    loop {
        // `hlt` sleeps until the next interrupt; since they are disabled,
        // only an NMI could wake the CPU — and then the loop puts it back to sleep.
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Exit codes for QEMU's `isa-debug-exit` device.
/// QEMU exits with status `(code << 1) | 1`: Success -> 33, Failure -> 35.
#[cfg(feature = "qemu-exit")]
#[repr(u32)]
pub enum QemuExitCode {
    Success = 0x10,
    Failure = 0x11,
}

/// Shuts down QEMU (only works with `-device isa-debug-exit,iobase=0xf4,iosize=0x04`).
/// If the device does not exist, the write is ignored and the function returns.
#[cfg(feature = "qemu-exit")]
pub fn qemu_exit(code: QemuExitCode) {
    unsafe {
        asm!("out dx, eax", in("dx") 0xF4u16, in("eax") code as u32, options(nomem, nostack));
    }
}
