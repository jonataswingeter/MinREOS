/* SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Jonatas Wingeter */

/*
 * linker.ld — Layout of the kernel in memory
 *
 * The kernel is loaded at physical address 2 MiB (0x200000). Below 1 MiB
 * there are reserved PC areas (BIOS, VGA memory at 0xB8000, etc.), and on
 * UEFI machines the firmware sometimes uses the region right above 1 MiB —
 * 2 MiB is a safer starting point on real hardware.
 *
 * Resulting map:
 *
 *   0x200000  .boot    Multiboot2 header (must be within the first 32 KiB)
 *             .text    code (assembly + Rust)
 *             .rodata  constants (strings, font, GDT)
 *             .data    initialized global variables
 *             .bss     zeroed variables: page tables, stack, terminal
 */

ENTRY(_start)

SECTIONS
{
    . = 2M;
    __kernel_start = .;

    .boot : ALIGN(8)
    {
        KEEP(*(.multiboot))    /* KEEP: the linker must not discard this */
    }

    .text : ALIGN(4K)
    {
        *(.text .text.*)
    }

    .rodata : ALIGN(4K)
    {
        *(.rodata .rodata.*)
    }

    .data : ALIGN(4K)
    {
        *(.data .data.*)
    }

    .bss : ALIGN(4K)
    {
        __bss_start = .;       /* entry.asm zeroes from __bss_start to __bss_end */
        *(COMMON)
        *(.bss .bss.*)
        . = ALIGN(4);
        __bss_end = .;
    }

    __kernel_end = .;

    /* Information we do not need inside the kernel. */
    /DISCARD/ :
    {
        *(.comment)
        *(.note .note.*)
        *(.eh_frame .eh_frame_hdr)    /* no unwinding: panic = "abort" */
    }
}
