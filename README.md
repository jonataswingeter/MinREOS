# MinREOS — Minimum Rust Experimental Operating System

An experimental operating system written in **Assembly (NASM) + Rust**, built
to learn the basic concepts of an OS hands-on.

**Author:** Jonatas Wingeter · **License:** [MIT](LICENSE)

- **Development:** Mac mini M1 (ARM) — cross-compiles and tests in QEMU.
- **Real target:** Lenovo ThinkPad X1 Carbon (Intel Core i5, x86_64, UEFI) — boots from a USB stick.

```
╔══════════════════════════════════════════╗
║   MinREOS v0.1.0  - experimental kernel  ║
╚══════════════════════════════════════════╝

[ OK ] Firmware UEFI, bootloader GRUB 2.12
[ OK ] CPU: QEMU TCG CPU version 2.5+
[ OK ] Long mode (64-bit); RAM identity-mapped from 0 to 512 GiB (1 GiB pages)
[ OK ] Kernel at 0x200000..0x26b0c0 (428 KiB)
[ OK ] Available RAM: 505 MiB
[ OK ] Video: framebuffer 800x600, 24 bpp at 0x80000000 -> text 100x60
[ OK ] Serial port COM1 active

Kernel initialized. Keyboard and commands arrive in v0.2/v0.3.

minreos> _
```

On the ThinkPad, the CPU line shows the real processor (e.g. `Intel(R) Core(TM) i5-...`),
the video line shows the screen's native resolution, and the serial port shows as "not found".

## Roadmap

| Version | Goal                       | Status      |
|---------|----------------------------|-------------|
| 0.1     | Boot and minimal kernel    | ✅ done     |
| 0.2     | Interactive terminal       | ⏳          |
| 0.3     | Interrupts and keyboard    | ⏳          |
| 0.4     | Memory management          | ⏳          |
| 0.5     | Processes                  | ⏳          |
| 0.6     | Disk and files             | ⏳          |

**v0.1 includes:** initialization (GRUB/Multiboot2 → 32-bit → 64-bit), a Rust
kernel without `std`, text output (UEFI graphical framebuffer, VGA text mode
and serial port) and a simple terminal (colors, line wrapping, scrolling,
tabs, backspace and cursor).

---

## 1. Installation (on the Mac)

Requirements: [Homebrew](https://brew.sh), [rustup](https://rustup.rs) and `make` (ships with macOS).

```bash
brew install nasm qemu x86_64-elf-grub i686-elf-grub xorriso mtools
```

```bash
make setup
```

| Tool              | Purpose                                                            |
|-------------------|--------------------------------------------------------------------|
| `nasm`            | Assembles `entry.asm`                                              |
| `rustup` + target `x86_64-unknown-none` | Compiles Rust for "bare metal" x86_64 from the M1 |
| `llvm-tools` (rustup) | `rust-lld` linker (produces x86_64 ELF on the Mac)             |
| `x86_64-elf-grub` | GRUB for **UEFI** — what the ThinkPad uses                         |
| `i686-elf-grub`   | GRUB for **legacy BIOS** — only for QEMU tests                     |
| `xorriso`, `mtools` | Used by `grub-mkrescue` to build the ISO                         |
| `qemu`            | x86_64 emulator (already includes the "OVMF/edk2" UEFI firmware)   |

You **do not need** nightly Rust or a C cross-compiler.

> The Makefile calls rustup's `cargo`/`rustc` by full path, so it works even
> if another Rust (MacPorts, Homebrew) comes first in `PATH`.

<details>
<summary>Linux (Debian/Ubuntu), if you ever build outside the Mac</summary>

```bash
sudo apt install nasm qemu-system-x86 ovmf grub-pc-bin grub-efi-amd64-bin grub-common xorriso mtools make
```

On Linux, `grub-mkrescue` produces a single ISO that boots on UEFI **and** BIOS.
</details>

## 2. Development cycle (on the Mac, with QEMU)

| Command         | What it does                                                               |
|-----------------|----------------------------------------------------------------------------|
| `make`          | Builds and creates `build/minreos.iso` (UEFI bootable)                     |
| `make run`      | QEMU with **UEFI** firmware and a full-featured CPU — closest to the ThinkPad |
| `make run-bios` | QEMU with **legacy BIOS** (creates `build/minreos-bios.iso`)               |
| `make check`    | Automated test: boots via UEFI and BIOS without a window and checks the output |
| `make debug`    | QEMU (UEFI) paused, waiting for the debugger on port 1234                  |
| `make usb`      | Writes the ISO to a USB stick (see section 3)                              |
| `make clean`    | Deletes `target/` and `build/`                                             |

Optimized build: `make PROFILE=release run`.

In QEMU the serial output appears in the Mac's terminal; close the window or press `Ctrl+C` to quit.
The emulated UEFI boot takes ~10–20 s on the M1 (the entire x86 machine is emulated in software).

### Debugging with LLDB

```bash
make debug
```

In another terminal:

```bash
lldb build/kernel.elf -o "gdb-remote 1234"
```

Set a breakpoint on `kernel_main` (`b kernel_main`) and continue (`c`).

## 3. Running on the ThinkPad X1 Carbon

### 3.1 Prepare the laptop (once)

1. Turn on the laptop and press **F1** (or Enter → F1) to enter *BIOS Setup* (it is UEFI).
2. **Security → Secure Boot → Secure Boot: Off.**
   GRUB and the kernel are not digitally signed by Microsoft/Lenovo, so with
   Secure Boot on the firmware rejects the USB stick.
3. **Startup → UEFI/Legacy Boot:** keep *UEFI Only* (the default). CSM/Legacy is not needed.
4. **F10** to save and exit.

> This does not affect the installed Windows/Linux; you can turn Secure Boot back on later.
> If Windows uses BitLocker, it may ask for the recovery key after Secure Boot
> changes — have the key at hand beforehand.

### 3.2 Write the USB stick (on the Mac)

Use a USB stick whose contents can be **erased**.

```bash
make usb
```

Without arguments, this only lists external disks. Identify the USB stick (e.g. `/dev/disk4`) and run:

```bash
make usb DEVICE=/dev/disk4
```

The `scripts/write-usb.sh` script refuses internal disks, asks you to type the
disk name as confirmation, unmounts it, writes it with `dd` (asks for the
`sudo` password) and ejects it.

### 3.3 Boot

1. Plug the USB stick into the ThinkPad, power on and press **F12** (*Boot Menu*).
2. Pick the USB stick.
3. The GRUB menu appears; after 2 s it starts **MinREOS v0.1**.

To get back to the normal system, hold the power button and power on again without the USB stick.

### 3.4 Differences between QEMU and the laptop

| Item               | QEMU on the Mac                  | ThinkPad                                           |
|--------------------|----------------------------------|----------------------------------------------------|
| CPU                | Emulated Intel (TCG)             | Real Core i5 — model shown on screen               |
| Paging             | 1 GiB (`-cpu max`) or 2 MiB      | 1 GiB pages → 512 GiB mapped                       |
| Video              | 800x600, scale 1                 | Native resolution; text at scale 2x (Full HD) to 4x (4K) |
| Serial port        | Present (output in the terminal) | **Does not exist** — everything only on screen     |
| Exit               | `make check` shuts QEMU down     | Hold the power button                              |

If the screen stays black on the laptop, see section 7.

---

## 4. Project structure

| File                     | Role                                                                    |
|--------------------------|-------------------------------------------------------------------------|
| `boot/entry.asm`         | Multiboot2 header, zeroes .bss, checks the CPU, paging, switches to 64-bit |
| `boot/grub.cfg`          | GRUB menu inside the ISO/USB stick                                      |
| `src/main.rs`            | `kernel_main`: Rust kernel entry point, display selection, *panic handler* |
| `src/terminal.rs`        | Text terminal: grid, colors, scrolling, cursor, `print!`/`println!`     |
| `src/framebuffer.rs`     | Draws characters pixel by pixel on the graphical screen (UEFI)          |
| `src/vga.rs`             | 80x25 VGA text mode at `0xB8000` (legacy BIOS)                          |
| `src/serial.rs`          | COM1 serial port (detects whether it exists)                            |
| `src/multiboot.rs`       | Reads GRUB's information: memory, video, firmware, bootloader name      |
| `src/arch.rs`            | CPU instructions: I/O ports (`in`/`out`), `cpuid`, `hlt`, QEMU exit     |
| `src/sync.rs`            | `SpinLock`: minimal lock for global data                                |
| `linker.ld`              | Defines where each kernel section lives in memory (from 2 MiB up)       |
| `Cargo.toml`             | Rust project: static library, `panic = "abort"`, `font8x8` font         |
| `.cargo/config.toml`     | Default target `x86_64-unknown-none`                                    |
| `rust-toolchain.toml`    | Pins the stable toolchain (useful for rust-analyzer)                    |
| `Makefile`               | Builds, assembles the ISO, runs/tests in QEMU, writes the USB stick     |
| `scripts/qemu-check.sh`  | Automated boot test with timeout                                        |
| `scripts/write-usb.sh`   | Safe writing of the ISO to the USB stick                                |

> Why is the Rust code a *library* (`crate-type = ["staticlib"]`)? Because the
> final executable is assembled by **our** linker script, which combines the
> assembly's `entry.o` with the Rust code. `main.rs` is just the root file's name.

### Build pipeline

```
boot/entry.asm ──nasm──▶ build/entry.o ──┐
                                          ├─ rust-lld + linker.ld ─▶ build/kernel.elf
src/*.rs ──cargo──▶ libminreos.a ────────┘                                │
                                                                           │
boot/grub.cfg ─────────────────────────────── grub-mkrescue ──────────────┤
                                                                           ▼
                                                     build/minreos.iso  (QEMU or USB stick)
```

All of this runs on the M1 Mac (ARM), but the result is **x86_64** code: it is
cross-compilation. Rust and `rust-lld` already know how to produce x86_64; NASM only assembles x86.

---

## 5. How booting works

```
 Power on
      │
      ▼
 UEFI firmware (ThinkPad / OVMF in QEMU)  or  BIOS (SeaBIOS in QEMU)
      │   looks for a bootloader on the USB stick/CD: \EFI\BOOT\BOOTX64.EFI
      ▼
 GRUB  ── reads boot/grub.cfg, loads kernel.elf at 2 MiB,
      │   sets up video (requested by the Multiboot2 header),
      │   exits the firmware services and enters 32-bit protected mode
      ▼
 _start  (entry.asm, 32-bit, no paging, EAX=0x36D76289, EBX=info)
      │  1. zeroes .bss
      │  2. sets up the stack (64 KiB)
      │  3. checks Multiboot2, CPUID and 64-bit support
      │  4. builds page tables: 512 GiB with 1 GiB pages
      │     (or 4 GiB with 2 MiB pages, if the CPU lacks support)
      │  5. enables CR4.PAE, EFER.LME and CR0.PG
      │  6. loads the 64-bit GDT and does a far jump
      ▼
 long_mode_start  (64-bit)
      │  zeroes segments, prepares RDI=magic and RSI=info
      ▼
 kernel_main(magic, info)  (Rust)
      │  detects the serial port, reads the Multiboot2 tags,
      │  picks the display (framebuffer or VGA text), prints status and prompt
      ▼
 halt_loop: cli + hlt forever
```

### Why map 512 GiB?

On a real laptop the video card's framebuffer may sit at very high physical
addresses (sometimes above 4 GiB). Since in v0.1 the kernel uses virtual
address = physical address, everything it touches must be mapped. With 1 GiB
pages, 512 GiB fit in a single table (PDPT) — cheap and simple. "Real"
memory management comes in v0.4.

### Memory map (physical == virtual in v0.1)

| Address               | Contents                                       |
|-----------------------|------------------------------------------------|
| `0x00000 – 0x9FFFF`   | Low memory                                     |
| `0xB8000`             | VGA text buffer (BIOS boot only)               |
| `0xC0000 – 0xFFFFF`   | BIOS/video ROMs                                |
| `0x200000` (2 MiB)    | **Kernel**: `.boot`, `.text`, `.rodata`, `.data`, `.bss` (page tables, stack, terminal grid) |
| above the kernel      | Free memory (managed from v0.4 on)             |
| e.g. `0x80000000`     | Framebuffer (the exact address comes from GRUB) |

### Terminal: two kinds of screen

| Display        | When                       | How it draws                                                       |
|----------------|----------------------------|--------------------------------------------------------------------|
| Framebuffer    | UEFI (ThinkPad, `make run`) | Each character becomes pixels, using the 8x8 font from the `font8x8` crate (has accents: ã, õ, ç) |
| VGA text       | BIOS without graphics mode | 2 bytes per character at `0xB8000`, CP437 table (no ã/õ)           |

The terminal keeps a copy of the screen in memory and only redraws what changed.
That way it never **reads** from video memory, which is slow on real hardware.

### `entry.asm` error codes

| Screen     | Meaning                                          |
|------------|--------------------------------------------------|
| `ERR: 0`   | Not loaded by a Multiboot2 bootloader            |
| `ERR: 1`   | CPU lacks the CPUID instruction                  |
| `ERR: 2`   | CPU does not support 64-bit (long mode)          |

These errors only show up on BIOS boot (text mode). On UEFI, the screen stays black.

---

## 6. Concepts exercised by v0.1

- **Firmware (UEFI vs BIOS) and bootloader** — who prepares the machine and loads the kernel.
- **Multiboot2** — the contract between GRUB and the kernel (header, magic, information tags).
- **x86 CPU modes** — protected (32) → long (64).
- **Paging** — mandatory in 64-bit mode; identity map with large pages.
- **CPUID** — finding out what the CPU supports (64-bit, 1 GiB pages, model name).
- **GDT** — still required in 64-bit mode to define the code segment.
- **Calling convention (System V ABI)** — how assembly passes arguments to Rust.
- **Memory-mapped I/O** — framebuffer and VGA, with `write_volatile`.
- **Port I/O** — `in`/`out` for the serial port and the VGA cursor.
- **Rust `no_std`** — no standard library, custom `#[panic_handler]`.
- **Cross-compilation** — producing x86_64 on an ARM Mac.

## 7. Troubleshooting

| Symptom | Likely cause / fix |
|---------|--------------------|
| ThinkPad does not list the USB stick under F12 | Secure Boot is on (section 3.1), or the stick was written incorrectly — write it again with `make usb`. |
| "Secure Boot Violation" / "Image failed to verify" | Turn off Secure Boot (section 3.1). |
| GRUB shows up but the screen goes black on start | Test in QEMU with `make run`. If it works there, note the laptop model/generation: the framebuffer may use an unusual format. |
| `the crate requires edition 2024` | An old `rustc` is being used. Run `make setup` and use `make`. |
| `can't find crate for core` | The target is missing: `make setup`. |
| `x86_64-elf-grub-mkrescue: command not found` | `brew install x86_64-elf-grub xorriso mtools`. |
| `make check` fails with a timeout | See the full log in `build/serial-uefi.log` / `build/serial-bios.log`. |

## 8. Next step: v0.2

Interactive terminal: read keys from the keyboard controller by *polling*, keep
a line buffer, echo characters and interpret simple commands (`help`,
`clear`, `echo`, `info`).

> Note for real hardware: the ThinkPad's internal keyboard is wired to the
> embedded controller (EC), which the firmware usually exposes as PS/2
> (ports `0x60`/`0x64`). External **USB** keyboards rely on the firmware's
> "USB legacy emulation" — which may not exist under UEFI. v0.2 should be
> tested with the internal keyboard.

## License

Copyright (c) 2026 Jonatas Wingeter.

MinREOS is released under the [MIT License](LICENSE).

It uses the [`font8x8`](https://crates.io/crates/font8x8) crate, also MIT-licensed.
