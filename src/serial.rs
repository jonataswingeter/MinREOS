// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! COM1 serial port (16550 UART chip).
//!
//! Everything the kernel prints also goes out on the serial port. QEMU, with
//! `-serial stdio`, redirects this port to the Mac's terminal. That makes it
//! possible to copy the output, save logs and test the boot automatically
//! (`make check`) without looking at the window.
//!
//! Modern laptops (like the ThinkPad X1 Carbon) do NOT have a serial port.
//! That is why `init` checks whether the chip exists before using it; if it
//! does not, serial output is simply ignored.

use core::fmt;
use core::hint::spin_loop;

use crate::arch::{inb, outb};
use crate::sync::SpinLock;

const COM1: u16 = 0x3F8;

// UART register offsets from the base port.
const DATA: u16 = 0; // byte to send/receive (or divisor low byte, if DLAB=1)
const INT_ENABLE: u16 = 1; // interrupts (or divisor high byte, if DLAB=1)
const FIFO_CTRL: u16 = 2;
const LINE_CTRL: u16 = 3;
const MODEM_CTRL: u16 = 4;
const LINE_STATUS: u16 = 5;

pub struct SerialPort {
    base: u16,
    present: bool,
}

impl SerialPort {
    const fn new(base: u16) -> SerialPort {
        SerialPort { base, present: false }
    }

    fn init(&mut self) {
        // SAFETY: standard 16550 UART setup sequence.
        unsafe {
            outb(self.base + INT_ENABLE, 0x00); // no interrupts (for now)
            outb(self.base + LINE_CTRL, 0x80); // DLAB=1: the next 2 bytes are the divisor
            outb(self.base + DATA, 0x03); // divisor 3 -> 115200 / 3 = 38400 baud
            outb(self.base + INT_ENABLE, 0x00);
            outb(self.base + LINE_CTRL, 0x03); // 8 bits, no parity, 1 stop bit (8N1)
            outb(self.base + FIFO_CTRL, 0xC7); // enable and clear the queues (FIFO)

            // "Loopback" test: the chip echoes back what we send. If there
            // is no UART at this address, the read returns garbage (0xFF).
            outb(self.base + MODEM_CTRL, 0x1E); // loopback mode
            outb(self.base + DATA, 0xAE);
            if inb(self.base + DATA) != 0xAE {
                return; // no serial port: present stays false
            }
            outb(self.base + MODEM_CTRL, 0x0F); // normal mode (DTR + RTS + OUT1 + OUT2)
        }
        self.present = true;
    }

    fn write_byte(&mut self, byte: u8) {
        if !self.present {
            return;
        }
        // Wait for the transmit register to empty (status bit 5), with a
        // retry limit so the kernel never hangs.
        for _ in 0..100_000 {
            if unsafe { inb(self.base + LINE_STATUS) } & 0x20 != 0 {
                break;
            }
            spin_loop();
        }
        unsafe { outb(self.base + DATA, byte) }
    }
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        // The serial port receives plain UTF-8: accents and box frames show
        // up correctly in the host computer's terminal.
        for byte in s.bytes() {
            if byte == b'\n' {
                self.write_byte(b'\r');
            }
            self.write_byte(byte);
        }
        Ok(())
    }
}

pub static SERIAL: SpinLock<SerialPort> = SpinLock::new(SerialPort::new(COM1));

pub fn init() {
    SERIAL.lock().init();
}

pub fn is_present() -> bool {
    SERIAL.lock().present
}
