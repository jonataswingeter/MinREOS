; SPDX-License-Identifier: MIT
; Copyright (c) 2026 Jonatas Wingeter

; =============================================================================
; entry.asm — MinREOS entry point (Minimum Rust Experimental Operating System)
; =============================================================================
;
; This code is called by GRUB, following the Multiboot2 specification — both
; in QEMU and on a real PC (UEFI or BIOS). On arrival at `_start`:
;
;   * CPU in 32-bit protected mode, paging OFF, interrupts disabled
;     (the UEFI firmware has already been "dismissed" by GRUB).
;   * EAX = 0x36D76289 (proof that we were loaded by Multiboot2)
;   * EBX = physical address of the Multiboot2 information structure.
;   * No valid stack (ESP is undefined!).
;
; Our job here is to bring the CPU into long mode (64-bit) and call the
; Rust kernel:
;
;   1. Zero the .bss (we do not trust the bootloader to have done it).
;   2. Set up a stack.
;   3. Check: Multiboot2? CPUID? Long mode (64-bit)?
;   4. Build page tables (long mode REQUIRES paging).
;   5. Enable PAE + EFER.LME + paging  -> CPU enters "compatibility mode".
;   6. Load a 64-bit GDT and do a far jump -> now truly 64-bit.
;   7. Call kernel_main(magic, info) in Rust.
;
; On error, writes "ERR: X" in red to VGA memory (only visible on BIOS boot
; in text mode; on UEFI the machine simply stops).
;   X = '0' -> not loaded by a Multiboot2 bootloader
;   X = '1' -> CPU without the CPUID instruction
;   X = '2' -> CPU without 64-bit support (long mode)
; =============================================================================

MB2_MAGIC       equ 0xE85250D6               ; header "magic number"
MB2_ARCH_I386   equ 0                        ; enter 32-bit protected mode
MB2_BOOT_MAGIC  equ 0x36D76289               ; value the bootloader puts in EAX

PAGE_PRESENT    equ 1 << 0
PAGE_WRITABLE   equ 1 << 1
PAGE_HUGE       equ 1 << 7                   ; large page (2 MiB or 1 GiB)

KERNEL_STACK_SIZE equ 64 * 1024              ; 64 KiB kernel stack

global _start
global identity_map_gib                      ; read by Rust (src/main.rs)
extern kernel_main                           ; defined in src/main.rs
extern __bss_start                           ; defined in linker.ld
extern __bss_end

; -----------------------------------------------------------------------------
; Multiboot2 header: must be within the first 32 KiB of the file, 8-byte
; aligned. It is a list of "tags" with requests to the bootloader.
; -----------------------------------------------------------------------------
section .multiboot
align 8
mb2_header_start:
    dd MB2_MAGIC
    dd MB2_ARCH_I386
    dd mb2_header_end - mb2_header_start
    dd 0x100000000 - (MB2_MAGIC + MB2_ARCH_I386 + (mb2_header_end - mb2_header_start))

    ; "Framebuffer" tag (type 5): asks the bootloader for a graphics mode.
    ; Width/height 0 = "don't care, use the screen's native resolution".
    ; Flag 1 = optional: if it fails, GRUB may hand us text mode instead.
    align 8
    dw 5            ; type
    dw 1            ; flags (optional)
    dd 20           ; tag size
    dd 0            ; width
    dd 0            ; height
    dd 32           ; bits per pixel

    ; End tag (type 0)
    align 8
    dw 0
    dw 0
    dd 8
mb2_header_end:

; -----------------------------------------------------------------------------
; .bss: memory that starts zeroed. Takes no space in the file.
; -----------------------------------------------------------------------------
section .bss
align 4096
pml4_table:   resb 4096      ; level 4: each entry covers 512 GiB
pdpt_table:   resb 4096      ; level 3: each entry covers 1 GiB
pd_tables:    resb 4 * 4096  ; level 2: each entry covers 2 MiB (plan B only)

align 16
stack_bottom: resb KERNEL_STACK_SIZE
stack_top:                   ; the x86 stack grows DOWNWARD

identity_map_gib: resd 1     ; how many GiB were mapped (informational)

; -----------------------------------------------------------------------------
; 64-bit GDT (Global Descriptor Table).
; In long mode segmentation is almost entirely ignored, but the CPU still
; requires a code descriptor with the "L" (64-bit) bit to run 64-bit code.
; -----------------------------------------------------------------------------
section .rodata
align 8
gdt64:
    dq 0                                              ; null descriptor (required)
.code_segment: equ $ - gdt64                          ; selector = 0x08
    dq (1 << 43) | (1 << 44) | (1 << 47) | (1 << 53)  ; executable | code/data | present | 64-bit
.pointer:
    dw $ - gdt64 - 1                                  ; GDT size - 1
    dq gdt64                                          ; GDT address

; =============================================================================
; 32-bit code
; =============================================================================
section .text
bits 32

_start:
    cli                              ; make sure interrupts are disabled
    cld                              ; `rep stos` moves forward

    ; --- 1. Zero the .bss ---------------------------------------------------
    ; `rep stosd` uses EAX (value), ECX (count) and EDI (destination), so we
    ; save the magic in EDX first. EBX (info) is not touched.
    mov edx, eax
    mov edi, __bss_start
    mov ecx, __bss_end
    sub ecx, edi
    shr ecx, 2                       ; bytes -> dwords
    xor eax, eax
    rep stosd

    ; --- 2. Stack -----------------------------------------------------------
    mov esp, stack_top               ; now we can use call/ret

    ; Under the System V calling convention (used by Rust with extern "C"),
    ; RDI and RSI are the 1st and 2nd arguments -> kernel_main(magic, info).
    mov edi, edx
    mov esi, ebx

    ; --- 3. Checks ----------------------------------------------------------
    call check_multiboot
    call check_cpuid
    call check_long_mode

    ; --- 4/5. Paging and long mode ------------------------------------------
    call setup_page_tables
    call enable_paging

    ; --- 6. 64-bit GDT + far jump -------------------------------------------
    lgdt [gdt64.pointer]
    jmp gdt64.code_segment:long_mode_start   ; reloads CS -> 64-bit

; --- Checks ------------------------------------------------------------------

check_multiboot:
    cmp edi, MB2_BOOT_MAGIC
    jne .fail
    ret
.fail:
    mov al, '0'
    jmp error

; CPUID exists if we can flip bit 21 (ID) of the EFLAGS register.
check_cpuid:
    pushfd
    pop eax
    mov ecx, eax                     ; copy of the original
    xor eax, 1 << 21                 ; flip the ID bit
    push eax
    popfd
    pushfd
    pop eax                          ; read back: did the bit stay flipped?
    push ecx
    popfd                            ; restore the original EFLAGS
    cmp eax, ecx
    je .fail                         ; unchanged -> no CPUID
    ret
.fail:
    mov al, '1'
    jmp error

; Long mode is indicated by bit 29 of EDX in extended leaf 0x80000001.
check_long_mode:
    mov eax, 0x80000000
    cpuid                            ; EAX = highest supported extended leaf
    cmp eax, 0x80000001
    jb .fail
    mov eax, 0x80000001
    cpuid
    test edx, 1 << 29                ; LM bit
    jz .fail
    ret
.fail:
    mov al, '2'
    jmp error

; --- Paging ------------------------------------------------------------------
; Identity mapping: virtual address == physical address. That way the code
; keeps working at the same address after paging is turned on, and the kernel
; can see the video card's framebuffer — which on a real laptop may be well
; above 4 GiB.
;
;   Plan A (modern real CPUs): 1 GiB pages -> maps 512 GiB
;          using only PML4[0] -> PDPT[0..511].
;   Plan B (CPUs without 1 GiB pages, e.g. QEMU's default CPU):
;          2 MiB pages -> maps 4 GiB: PDPT[0..3] -> PD[0..2047].

setup_page_tables:
    mov eax, pdpt_table
    or eax, PAGE_PRESENT | PAGE_WRITABLE
    mov [pml4_table], eax

    mov eax, 0x80000001
    cpuid
    test edx, 1 << 26                ; "Page1GB" bit
    jz .map_2mib

.map_1gib:                           ; PDPT[i] = i * 1 GiB
    xor ecx, ecx
.next_1gib:
    mov eax, ecx
    shl eax, 30                      ; low 32 bits of the address
    or eax, PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE
    mov [pdpt_table + ecx * 8], eax
    mov eax, ecx
    shr eax, 2                       ; high 32 bits of the address (i * 2^30 >> 32)
    mov [pdpt_table + ecx * 8 + 4], eax
    inc ecx
    cmp ecx, 512
    jne .next_1gib
    mov dword [identity_map_gib], 512
    ret

.map_2mib:
    xor ecx, ecx                     ; PDPT[i] -> PD i  (i = 0..3)
.next_pd:
    mov eax, ecx
    shl eax, 12                      ; i * 4096
    add eax, pd_tables
    or eax, PAGE_PRESENT | PAGE_WRITABLE
    mov [pdpt_table + ecx * 8], eax
    inc ecx
    cmp ecx, 4
    jne .next_pd

    xor ecx, ecx                     ; the 4 PDs are contiguous: 2048 entries
.next_2mib:
    mov eax, ecx
    shl eax, 21                      ; i * 2 MiB
    or eax, PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE
    mov [pd_tables + ecx * 8], eax
    inc ecx
    cmp ecx, 2048
    jne .next_2mib
    mov dword [identity_map_gib], 4
    ret

enable_paging:
    mov eax, pml4_table
    mov cr3, eax                     ; CR3 points to the top-level table

    mov eax, cr4
    or eax, 1 << 5                   ; CR4.PAE (required for long mode)
    mov cr4, eax

    mov ecx, 0xC0000080              ; EFER MSR
    rdmsr
    or eax, 1 << 8                   ; EFER.LME (Long Mode Enable)
    wrmsr

    mov eax, cr0
    or eax, 1 << 31                  ; CR0.PG: enable paging
    mov cr0, eax                     ; from here on: compatibility mode
    ret

; --- Error: write "ERR: X" in white on red and hang --------------------------
error:
    mov dword [0xb8000], 0x4f524f45  ; 'E','R'  (color byte 0x4f)
    mov dword [0xb8004], 0x4f3a4f52  ; 'R',':'
    mov dword [0xb8008], 0x4f204f20  ; ' ',' '
    mov byte  [0xb800a], al          ; error code
.hang:
    hlt
    jmp .hang

; =============================================================================
; 64-bit code
; =============================================================================
bits 64

long_mode_start:
    ; Data segment registers do not matter in 64-bit mode, but zeroing them
    ; clears out stale values from 32-bit mode.
    xor ax, ax
    mov ss, ax
    mov ds, ax
    mov es, ax
    mov fs, ax
    mov gs, ax

    ; On entering long mode, the upper 32 bits of the registers are
    ; undefined. "mov r32, r32" reliably zeroes the upper half.
    mov edi, edi
    mov esi, esi

    call kernel_main                 ; should never return...

.halt:                               ; ...but if it does, hang here.
    cli
    hlt
    jmp .halt
