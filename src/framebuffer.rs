// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! Graphical display (framebuffer) — what exists when booting via UEFI.
//!
//! The firmware (through GRUB) hands us a memory region where each screen
//! pixel takes 3 or 4 bytes. To write text, we draw each character pixel by
//! pixel using an 8x8 bitmap font (crate `font8x8`):
//!
//! ```text
//!   'A' = [0x0C, 0x1E, 0x33, 0x33, 0x3F, 0x33, 0x33, 0x00]
//!
//!          bit 0 ... bit 7       (bit 0 = leftmost pixel)
//!   0x0C   . . # # . . . .
//!   0x1E   . # # # # . . .
//!   0x33   # # . . # # . .
//!   0x33   # # . . # # . .
//!   0x3F   # # # # # # . .
//!   0x33   # # . . # # . .
//!   0x33   # # . . # # . .
//!   0x00   . . . . . . . .
//! ```
//!
//! Each terminal cell is 8x10 "dots" (8 for the glyph + 1 of spacing above
//! and below). On large screens, each dot becomes a `scale` x `scale` square
//! of pixels, so the text does not end up tiny.

use font8x8::{BASIC_FONTS, BLOCK_FONTS, BOX_FONTS, LATIN_FONTS, UnicodeFonts};

use crate::multiboot::{FramebufferInfo, FramebufferKind};
use crate::terminal::{Cell, Color};

const CELL_WIDTH: usize = 8;
const CELL_HEIGHT: usize = 10;
const GLYPH_TOP: usize = 1; // cell row where the glyph starts

pub struct Framebuffer {
    addr: usize,
    pitch: usize,
    width: usize,
    height: usize,
    bytes_per_pixel: usize,
    scale: usize,
    palette: [u32; 16], // the 16 colors already converted to the pixel format
}

impl Framebuffer {
    /// Only RGB framebuffers with 24 or 32 bits per pixel are accepted.
    pub fn new(info: &FramebufferInfo) -> Option<Framebuffer> {
        let FramebufferKind::Rgb { red, green, blue } = info.kind else {
            return None;
        };
        if info.bpp != 24 && info.bpp != 32 {
            return None;
        }

        // Scale: 1 dot per pixel up to ~1500 px wide, 2 on Full HD,
        // 3 on 2560/2880, 4 on 4K.
        let scale = ((info.width as usize + 500) / 1000).max(1);

        let mut palette = [0u32; 16];
        for (slot, color) in palette.iter_mut().zip(Color::ALL) {
            let (r, g, b) = color.rgb();
            *slot = encode(r, red) | encode(g, green) | encode(b, blue);
        }

        Some(Framebuffer {
            addr: info.addr as usize,
            pitch: info.pitch as usize,
            width: info.width as usize,
            height: info.height as usize,
            bytes_per_pixel: info.bpp as usize / 8,
            scale,
            palette,
        })
    }

    /// (columns, rows) of text that fit on the screen.
    pub fn size_in_cells(&self) -> (usize, usize) {
        (self.width / (CELL_WIDTH * self.scale), self.height / (CELL_HEIGHT * self.scale))
    }

    fn put_pixel(&mut self, x: usize, y: usize, color: u32) {
        let offset = self.addr + y * self.pitch + x * self.bytes_per_pixel;
        // SAFETY: (x, y) is inside the screen; the framebuffer is mapped by
        // entry.asm (main.rs checks this before creating the display).
        unsafe {
            if self.bytes_per_pixel == 4 {
                (offset as *mut u32).write_volatile(color);
            } else {
                let p = offset as *mut u8;
                p.write_volatile(color as u8);
                p.add(1).write_volatile((color >> 8) as u8);
                p.add(2).write_volatile((color >> 16) as u8);
            }
        }
    }

    /// Draws one text cell. `cursor` = underline on the last row.
    pub fn draw_cell(&mut self, row: usize, col: usize, cell: Cell, cursor: bool) {
        let glyph = glyph(cell.ch);
        let stretch = is_box_drawing(cell.ch); // box frames join with the neighboring cell
        let fg = self.palette[cell.fg as usize];
        let bg = self.palette[cell.bg as usize];
        let s = self.scale;
        let (x0, y0) = (col * CELL_WIDTH * s, row * CELL_HEIGHT * s);

        for dot_y in 0..CELL_HEIGHT {
            // Which row of the 8x8 glyph corresponds to this row of the cell?
            let bits = match dot_y.checked_sub(GLYPH_TOP) {
                Some(g) if g < 8 => glyph[g],
                Some(_) if stretch => glyph[7], // repeat the last row
                None if stretch => glyph[0],    // repeat the first row
                _ => 0,
            };
            let underline = cursor && dot_y == CELL_HEIGHT - 1;

            for py in 0..s {
                for dot_x in 0..CELL_WIDTH {
                    let on = underline || (bits >> dot_x) & 1 != 0;
                    let color = if on { fg } else { bg };
                    for px in 0..s {
                        self.put_pixel(x0 + dot_x * s + px, y0 + dot_y * s + py, color);
                    }
                }
            }
        }
    }
}

/// Converts an 8-bit color component to the pixel's field.
/// `field` = (field position in bits, size in bits), as reported by the bootloader.
fn encode(value: u8, (position, size): (u8, u8)) -> u32 {
    let max = (1u32 << size) - 1;
    (value as u32 * max / 255) << position
}

/// Looks up the glyph in the font tables: ASCII, Latin-1 (accents),
/// box drawing and blocks. Anything missing becomes '?'.
fn glyph(c: char) -> [u8; 8] {
    if c == '\0' || c == ' ' {
        return [0; 8];
    }
    BASIC_FONTS
        .get(c)
        .or_else(|| LATIN_FONTS.get(c))
        .or_else(|| BOX_FONTS.get(c))
        .or_else(|| BLOCK_FONTS.get(c))
        .unwrap_or([0x1E, 0x33, 0x30, 0x18, 0x0C, 0x00, 0x0C, 0x00]) // '?'
}

fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257F}').contains(&c)
}
