# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Jonatas Wingeter

# =============================================================================
# MinREOS Makefile
#
#   make             builds the kernel and creates build/minreos.iso (UEFI bootable)
#   make run         runs in QEMU with UEFI firmware (same as the ThinkPad)
#   make run-bios    runs in QEMU with legacy BIOS (VGA text mode)
#   make check       automated test: boots via UEFI and BIOS and checks the output
#   make debug       QEMU (UEFI) paused, waiting for GDB/LLDB on port 1234
#   make usb         writes the ISO to a USB stick (asks for confirmation)
#   make setup       installs the Rust target and LLVM tools via rustup
#   make clean       deletes generated files
#
# Build pipeline:
#
#   boot/entry.asm --nasm--> build/entry.o ─┐
#                                            ├─ rust-lld + linker.ld ─> build/kernel.elf
#   src/*.rs --cargo--> libminreos.a ───────┘                                │
#                                                                             │
#   boot/grub.cfg ──────────────────────────── grub-mkrescue ────────────────┤
#                                                                             ▼
#                                                  build/minreos.iso (USB stick / QEMU)
# =============================================================================

TARGET    := x86_64-unknown-none
TOOLCHAIN ?= stable
PROFILE   ?= debug
FEATURES  ?=
BUILD     := build

# Use cargo/rustc from the rustup toolchain by full path, so it does not
# matter if another Rust (Homebrew, MacPorts...) comes first in PATH.
RUSTUP   ?= rustup
SYSROOT  := $(shell $(RUSTUP) run $(TOOLCHAIN) rustc --print sysroot)
HOST     := $(shell $(RUSTUP) run $(TOOLCHAIN) rustc -vV | sed -n 's/^host: //p')
CARGO    := RUSTC=$(SYSROOT)/bin/rustc $(SYSROOT)/bin/cargo
LLVM_BIN := $(SYSROOT)/lib/rustlib/$(HOST)/bin

NASM ?= nasm
LD   := $(LLVM_BIN)/rust-lld -flavor gnu
QEMU ?= qemu-system-x86_64

# GRUB and UEFI firmware (OVMF) for QEMU.
# On macOS (Homebrew) each GRUB package ships a single platform:
#   x86_64-elf-grub -> UEFI,  i686-elf-grub -> BIOS.
# On Linux, grub-mkrescue builds a hybrid ISO (UEFI + BIOS) in one go.
ifeq ($(shell uname -s),Darwin)
  GRUB_MKRESCUE      ?= x86_64-elf-grub-mkrescue
  GRUB_MKRESCUE_BIOS ?= i686-elf-grub-mkrescue
  QEMU_SHARE         ?= $(shell brew --prefix qemu 2>/dev/null)/share/qemu
  OVMF_CODE          ?= $(QEMU_SHARE)/edk2-x86_64-code.fd
  OVMF_VARS_TEMPLATE ?= $(QEMU_SHARE)/edk2-i386-vars.fd
else
  GRUB_MKRESCUE      ?= grub-mkrescue
  GRUB_MKRESCUE_BIOS ?= grub-mkrescue
  OVMF_CODE          ?= /usr/share/OVMF/OVMF_CODE.fd
  OVMF_VARS_TEMPLATE ?= /usr/share/OVMF/OVMF_VARS.fd
endif

CARGO_FLAGS :=
ifeq ($(PROFILE),release)
  CARGO_FLAGS += --release
endif
ifneq ($(FEATURES),)
  CARGO_FLAGS += --features $(FEATURES)
endif

RUST_LIB   := target/$(TARGET)/$(PROFILE)/libminreos.a
ENTRY_OBJ  := $(BUILD)/entry.o
KERNEL_ELF := $(BUILD)/kernel.elf
ISO        := $(BUILD)/minreos.iso
ISO_BIOS   := $(BUILD)/minreos-bios.iso
OVMF_VARS  := $(BUILD)/ovmf-vars.fd

# -cpu max: emulated CPU with every feature (includes 1 GiB pages, like a
#           real Core i5). The BIOS test uses the default CPU (qemu64), which
#           lacks 1 GiB pages, so both paths in entry.asm get tested.
QEMU_COMMON := -m 512M -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04
QEMU_UEFI   := $(QEMU) $(QEMU_COMMON) -cpu max \
               -drive if=pflash,format=raw,readonly=on,file=$(OVMF_CODE) \
               -drive if=pflash,format=raw,file=$(OVMF_VARS) \
               -cdrom $(ISO)
QEMU_BIOS   := $(QEMU) $(QEMU_COMMON) -cdrom $(ISO_BIOS)

.PHONY: all kernel iso iso-bios run run-bios check check-uefi check-bios debug usb setup clean cargo

all: iso

kernel: $(KERNEL_ELF)
iso: $(ISO)
iso-bios: $(ISO_BIOS)

$(BUILD):
	@mkdir -p $@

# 1) Assembly -> ELF64 object (contains 32- and 64-bit code)
$(ENTRY_OBJ): boot/entry.asm | $(BUILD)
	$(NASM) -f elf64 -g -o $@ $<

# 2) Rust -> static library. Always invoke cargo: it knows by itself
#    whether anything needs rebuilding.
cargo:
	$(CARGO) build $(CARGO_FLAGS)

# 3) Link: combine everything following linker.ld
#    -n            do not page-align sections in the file (smaller kernel,
#                  Multiboot2 header close to the start)
#    --gc-sections drop functions that are never used
$(KERNEL_ELF): $(ENTRY_OBJ) cargo linker.ld
	$(LD) -n --gc-sections -T linker.ld -o $@ $(ENTRY_OBJ) $(RUST_LIB)

# 4) Bootable ISO: GRUB + grub.cfg + kernel. Can be written directly to a
#    USB stick (it is a "hybrid" image).
define make_iso
	@rm -rf $(BUILD)/isodir && mkdir -p $(BUILD)/isodir/boot/grub
	@cp $(KERNEL_ELF) $(BUILD)/isodir/boot/kernel.elf
	@cp boot/grub.cfg $(BUILD)/isodir/boot/grub/grub.cfg
	$(1) -o $(2) $(BUILD)/isodir 2> $(BUILD)/mkrescue.log || (cat $(BUILD)/mkrescue.log; exit 1)
	@echo "==> Image ready: $(2)"
endef

$(ISO): $(KERNEL_ELF) boot/grub.cfg
	$(call make_iso,$(GRUB_MKRESCUE),$@)

$(ISO_BIOS): $(KERNEL_ELF) boot/grub.cfg
	$(call make_iso,$(GRUB_MKRESCUE_BIOS),$@)

# The UEFI firmware stores its settings in a writable "NVRAM" file.
$(OVMF_VARS): | $(BUILD)
	cp $(OVMF_VARS_TEMPLATE) $@

run: $(ISO) $(OVMF_VARS)
	$(QEMU_UEFI) -serial stdio

run-bios: $(ISO_BIOS)
	$(QEMU_BIOS) -serial stdio

# Builds with the `qemu-exit` feature (the kernel shuts QEMU down at the end)
# and checks that the expected message came out on the serial port.
check: check-uefi check-bios

check-uefi: $(OVMF_VARS)
	@$(MAKE) --no-print-directory FEATURES=qemu-exit iso
	@echo "==> UEFI test (OVMF, -cpu max, 1 GiB pages)"
	@sh scripts/qemu-check.sh $(BUILD)/serial-uefi.log 120 $(QEMU_UEFI)

check-bios:
	@$(MAKE) --no-print-directory FEATURES=qemu-exit iso-bios
	@echo "==> BIOS test (SeaBIOS, default CPU, 2 MiB pages)"
	@sh scripts/qemu-check.sh $(BUILD)/serial-bios.log 60 $(QEMU_BIOS)

# Debugging: in another terminal, run
#   lldb build/kernel.elf -o "gdb-remote 1234"      (macOS)
#   gdb build/kernel.elf -ex "target remote :1234"  (Linux)
debug: $(ISO) $(OVMF_VARS)
	@echo "==> QEMU paused, waiting for the debugger on localhost:1234"
	$(QEMU_UEFI) -serial stdio -s -S

# Writes the ISO to a USB stick. Without DEVICE, it only lists external disks.
#   make usb DEVICE=/dev/disk4
usb: $(ISO)
	@sh scripts/write-usb.sh $(ISO) $(DEVICE)

setup:
	$(RUSTUP) toolchain install $(TOOLCHAIN)
	$(RUSTUP) target add $(TARGET) --toolchain $(TOOLCHAIN)
	$(RUSTUP) component add llvm-tools --toolchain $(TOOLCHAIN)

clean:
	$(CARGO) clean
	rm -rf $(BUILD)
