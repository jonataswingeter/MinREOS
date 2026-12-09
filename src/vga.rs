// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! VGA text mode display (legacy BIOS boot).
//!
//! The video card continuously reads a buffer (normally at 0xB8000).
//! Each cell takes 2 bytes:
//!
//! ```text
//!   byte 0: the character (in the "code page 437" table, not Unicode!)
//!   byte 1: the color  -> 4 bits background | 4 bits foreground
//! ```
//!
//! Writing to this buffer = drawing on the screen. The blinking cursor is
//! controlled separately, through I/O ports of the VGA controller (0x3D4/0x3D5).
//!
//! Note: on UEFI machines (like the ThinkPad X1 Carbon) this mode does NOT
//! exist; there the terminal uses `framebuffer.rs`.

use crate::arch::outb;
use crate::terminal::Cell;

pub struct VgaText {
    addr: usize, // stored as a number: raw pointers are not `Send`
    pitch: usize,
    cols: usize,
    rows: usize,
}

impl VgaText {
    pub fn new(addr: u64, pitch: u32, cols: u32, rows: u32) -> VgaText {
        VgaText { addr: addr as usize, pitch: pitch as usize, cols: cols as usize, rows: rows as usize }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    pub fn draw(&mut self, row: usize, col: usize, cell: Cell) {
        let attribute = (cell.bg as u16) << 4 | cell.fg as u16;
        let value = attribute << 8 | to_cp437(cell.ch) as u16;
        let ptr = (self.addr + row * self.pitch + col * 2) as *mut u16;
        // SAFETY: (row, col) is inside the screen and the buffer is mapped.
        // `write_volatile` stops the compiler from "optimizing away" the write:
        // nothing in the program reads this memory — but the video card does!
        unsafe { ptr.write_volatile(value) }
    }

    /// Positions the hardware blinking cursor.
    pub fn move_cursor(&mut self, row: usize, col: usize) {
        let pos = (row * self.cols + col) as u16;
        // SAFETY: 0x3D4 (index) and 0x3D5 (data) are the VGA CRTC registers.
        unsafe {
            outb(0x3D4, 0x0F); // register 0x0F: position low byte
            outb(0x3D5, (pos & 0xFF) as u8);
            outb(0x3D4, 0x0E); // register 0x0E: position high byte
            outb(0x3D5, (pos >> 8) as u8);
        }
    }
}

/// Converts a Unicode character to the VGA character table
/// (code page 437). Anything missing becomes '■'.
fn to_cp437(c: char) -> u8 {
    match c {
        '\0' => b' ',
        ' '..='~' => c as u8,
        // Accented letters that exist in CP437
        'Ç' => 0x80, 'ü' => 0x81, 'é' => 0x82, 'â' => 0x83, 'ä' => 0x84,
        'à' => 0x85, 'ç' => 0x87, 'ê' => 0x88, 'è' => 0x8A, 'î' => 0x8C,
        'É' => 0x90, 'ô' => 0x93, 'ö' => 0x94, 'û' => 0x96, 'Ü' => 0x9A,
        'á' => 0xA0, 'í' => 0xA1, 'ó' => 0xA2, 'ú' => 0xA3, 'ñ' => 0xA4,
        // Accented letters that do NOT exist: approximate with the plain letter
        'ã' => b'a', 'õ' => b'o', 'Ã' | 'Á' | 'À' | 'Â' => b'A',
        'Õ' | 'Ó' | 'Ô' => b'O', 'Í' => b'I', 'Ú' => b'U', 'Ê' => b'E',
        // Box drawing and blocks
        '─' => 0xC4, '│' => 0xB3, '┌' => 0xDA, '┐' => 0xBF, '└' => 0xC0, '┘' => 0xD9,
        '═' => 0xCD, '║' => 0xBA, '╔' => 0xC9, '╗' => 0xBB, '╚' => 0xC8, '╝' => 0xBC,
        '█' => 0xDB, '░' => 0xB0, '▒' => 0xB1, '▓' => 0xB2, '•' => 0x07, '→' => 0x1A,
        _ => 0xFE,
    }
}
