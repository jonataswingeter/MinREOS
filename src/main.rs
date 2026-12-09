// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! MinREOS — Minimum Rust Experimental Operating System (v0.1)
//!
//! This is the Rust entry point. When `kernel_main` is called,
//! `boot/entry.asm` has already put the CPU in long mode (64-bit), with:
//!   * a 64 KiB stack;
//!   * paging enabled, with physical memory identity-mapped (virtual == physical);
//!   * interrupts disabled.
//!
//! There is no operating system underneath: no `std`, no allocator, no
//! regular `main()`. Only the `core` library and the hardware.

#![no_std]

#[macro_use]
mod terminal; // must come first: defines print!/println!
mod arch;
mod framebuffer;
mod multiboot;
mod serial;
mod sync;
mod vga;

use core::panic::PanicInfo;

use multiboot::{BootInfo, FramebufferInfo, FramebufferKind};
use terminal::{Color, Display};

const VERSION: &str = env!("CARGO_PKG_VERSION");

unsafe extern "C" {
    // Defined in linker.ld: where the kernel starts and ends in memory.
    static __kernel_start: u8;
    static __kernel_end: u8;
    // Defined in entry.asm: how many GiB of physical memory were mapped.
    static identity_map_gib: u32;
}

/// Called by `entry.asm`. The arguments arrive in RDI and RSI (System V ABI).
///
/// `-> !` means "never returns": a kernel has nowhere to go back to.
#[unsafe(no_mangle)]
pub extern "C" fn kernel_main(multiboot_magic: u32, multiboot_info: u32) -> ! {
    serial::init();

    if multiboot_magic != multiboot::BOOTLOADER_MAGIC {
        panic!("invalid Multiboot2 magic: {:#x}", multiboot_magic);
    }
    // SAFETY: the magic matches, so EBX pointed to a valid structure.
    let info = unsafe { BootInfo::from_addr(multiboot_info) };
    let mapped_gib = unsafe { identity_map_gib } as u64;

    let fb_info = info.framebuffer();
    terminal::init(choose_display(fb_info, mapped_gib));

    print_banner();

    let firmware = if info.booted_via_uefi() { "UEFI" } else { "BIOS" };
    ok(format_args!(
        "Firmware {}, bootloader {}",
        firmware,
        info.bootloader_name().unwrap_or("unknown")
    ));

    let mut brand = [0u8; 48];
    ok(format_args!("CPU: {}", arch::cpu_brand(&mut brand)));

    let page_size = if mapped_gib == 512 { "1 GiB" } else { "2 MiB" };
    ok(format_args!(
        "Long mode (64-bit); RAM identity-mapped from 0 to {} GiB ({} pages)",
        mapped_gib, page_size
    ));

    let start = &raw const __kernel_start as usize;
    let end = &raw const __kernel_end as usize;
    ok(format_args!("Kernel at {:#x}..{:#x} ({} KiB)", start, end, (end - start) / 1024));

    match info.usable_memory_bytes() {
        Some(bytes) => ok(format_args!("Available RAM: {} MiB", bytes / (1024 * 1024))),
        None => ok(format_args!("Memory: not reported by the bootloader")),
    }

    print_video_status(fb_info);

    if serial::is_present() {
        ok(format_args!("Serial port COM1 active"));
    } else {
        note(format_args!("Serial port COM1 not found (normal on laptops)"));
    }

    if let Some(cmdline) = info.cmdline().filter(|c| !c.is_empty()) {
        ok(format_args!("Command line: {}", cmdline));
    }

    println!();
    println!("Kernel initialized. Keyboard and commands arrive in v0.2/v0.3.");
    println!();
    terminal::with_color(Color::LightCyan, || print!("minreos> "));

    #[cfg(feature = "qemu-exit")]
    arch::qemu_exit(arch::QemuExitCode::Success);

    // Nothing left to do: the CPU sleeps forever.
    arch::halt_loop()
}

/// Decides where the terminal will draw, based on what the bootloader reported.
fn choose_display(fb: Option<FramebufferInfo>, mapped_gib: u64) -> Display {
    let Some(fb) = fb else {
        // No video information: most likely BIOS in standard text mode.
        return Display::VgaText(vga::VgaText::new(0xB8000, 160, 80, 25));
    };
    // The framebuffer must lie within the memory mapped by entry.asm.
    let fb_end = fb.addr + fb.pitch as u64 * fb.height as u64;
    if fb_end > mapped_gib << 30 {
        return Display::None;
    }
    match fb.kind {
        FramebufferKind::Rgb { .. } => match framebuffer::Framebuffer::new(&fb) {
            Some(fb) => Display::Framebuffer(fb),
            None => Display::None,
        },
        FramebufferKind::EgaText => Display::VgaText(vga::VgaText::new(fb.addr, fb.pitch, fb.width, fb.height)),
        FramebufferKind::Unsupported => Display::None,
    }
}

fn print_video_status(fb: Option<FramebufferInfo>) {
    let (cols, rows) = terminal::size();
    match fb {
        Some(fb) if matches!(fb.kind, FramebufferKind::Rgb { .. }) => ok(format_args!(
            "Video: framebuffer {}x{}, {} bpp at {:#x} -> text {}x{}",
            fb.width, fb.height, fb.bpp, fb.addr, cols, rows
        )),
        _ => ok(format_args!("Video: VGA text mode {}x{}", cols, rows)),
    }
}

fn print_banner() {
    terminal::with_color(Color::Yellow, || {
        println!("╔══════════════════════════════════════════╗");
        println!("║   MinREOS v{:<7}- experimental kernel  ║", VERSION);
        println!("╚══════════════════════════════════════════╝");
    });
    println!();
}

/// Prints a line in the format "[ OK ] message".
fn ok(msg: core::fmt::Arguments) {
    status(Color::LightGreen, " OK ", msg);
}

/// Prints a line in the format "[ -- ] message" (informational, not an error).
fn note(msg: core::fmt::Arguments) {
    status(Color::DarkGray, " -- ", msg);
}

fn status(color: Color, label: &str, msg: core::fmt::Arguments) {
    print!("[");
    terminal::with_color(color, || print!("{}", label));
    println!("] {}", msg);
}

/// Called by the compiler on any `panic!` (or errors such as an index out of
/// bounds). Shows the message in red and halts the machine.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    // SAFETY: if the panic happened in the middle of a print, the locks may
    // still be held. Since we are about to halt the machine, forcing them
    // open is safe.
    unsafe {
        terminal::TERMINAL.force_unlock();
        serial::SERIAL.force_unlock();
    }
    terminal::set_color(Color::White, Color::Red);
    println!();
    println!("*** KERNEL PANIC ***");
    println!("{}", info);

    #[cfg(feature = "qemu-exit")]
    arch::qemu_exit(arch::QemuExitCode::Failure);

    arch::halt_loop()
}
