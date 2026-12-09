// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Jonatas Wingeter

//! Text terminal: character grid, cursor, colors, scrolling.
//!
//! The terminal cannot draw anything by itself. It keeps a copy of the screen
//! in memory (`cells`) and sends every changed cell to a "display":
//!
//! * `Display::Framebuffer` — graphical screen (pixels). This is what exists
//!   when booting via **UEFI**, as on the ThinkPad. Each character is drawn
//!   with a bitmap font (see `framebuffer.rs`).
//! * `Display::VgaText` — 80x25 VGA text mode at 0xB8000. Only exists when
//!   booting via legacy **BIOS** (see `vga.rs`).
//!
//! Keeping the copy in memory has two advantages: scrolling only redraws the
//! cells that actually changed, and we never need to READ from video memory
//! (which is very slow on real hardware).

use core::fmt;

use crate::framebuffer::Framebuffer;
use crate::sync::SpinLock;
use crate::vga::VgaText;

/// Maximum grid size (limits the memory reserved for `cells`).
const MAX_COLS: usize = 256;
const MAX_ROWS: usize = 128;

/// The 16 colors of the classic VGA palette (also used on the framebuffer).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Color {
    Black = 0,
    Blue = 1,
    Green = 2,
    Cyan = 3,
    Red = 4,
    Magenta = 5,
    Brown = 6,
    LightGray = 7,
    DarkGray = 8,
    LightBlue = 9,
    LightGreen = 10,
    LightCyan = 11,
    LightRed = 12,
    Pink = 13,
    Yellow = 14,
    White = 15,
}

impl Color {
    /// All colors, in the order of their numbers.
    pub const ALL: [Color; 16] = [
        Color::Black, Color::Blue, Color::Green, Color::Cyan,
        Color::Red, Color::Magenta, Color::Brown, Color::LightGray,
        Color::DarkGray, Color::LightBlue, Color::LightGreen, Color::LightCyan,
        Color::LightRed, Color::Pink, Color::Yellow, Color::White,
    ];

    /// (R, G, B) value of the color in the standard VGA palette.
    pub const fn rgb(self) -> (u8, u8, u8) {
        match self {
            Color::Black => (0x00, 0x00, 0x00),
            Color::Blue => (0x00, 0x00, 0xAA),
            Color::Green => (0x00, 0xAA, 0x00),
            Color::Cyan => (0x00, 0xAA, 0xAA),
            Color::Red => (0xAA, 0x00, 0x00),
            Color::Magenta => (0xAA, 0x00, 0xAA),
            Color::Brown => (0xAA, 0x55, 0x00),
            Color::LightGray => (0xAA, 0xAA, 0xAA),
            Color::DarkGray => (0x55, 0x55, 0x55),
            Color::LightBlue => (0x55, 0x55, 0xFF),
            Color::LightGreen => (0x55, 0xFF, 0x55),
            Color::LightCyan => (0x55, 0xFF, 0xFF),
            Color::LightRed => (0xFF, 0x55, 0x55),
            Color::Pink => (0xFF, 0x55, 0xFF),
            Color::Yellow => (0xFF, 0xFF, 0x55),
            Color::White => (0xFF, 0xFF, 0xFF),
        }
    }
}

/// One grid position: character + colors.
/// All zeros ('\0', black, black) = empty cell — that is why the whole grid
/// can live in .bss (zeroed memory) without taking space in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
}

impl Cell {
    const EMPTY: Cell = Cell { ch: '\0', fg: Color::Black, bg: Color::Black };
}

/// Where the terminal draws. `repr(u8)` guarantees that `None` is the value zero.
#[repr(u8)]
pub enum Display {
    None,
    VgaText(VgaText),
    Framebuffer(Framebuffer),
}

impl Display {
    /// (columns, rows)
    fn size(&self) -> (usize, usize) {
        match self {
            Display::None => (0, 0),
            Display::VgaText(vga) => vga.size(),
            Display::Framebuffer(fb) => fb.size_in_cells(),
        }
    }

    fn draw(&mut self, row: usize, col: usize, cell: Cell) {
        match self {
            Display::None => {}
            Display::VgaText(vga) => vga.draw(row, col, cell),
            Display::Framebuffer(fb) => fb.draw_cell(row, col, cell, false),
        }
    }

    fn show_cursor(&mut self, row: usize, col: usize, cell: Cell) {
        match self {
            Display::None => {}
            // In text mode, the blinking cursor is drawn by the video card itself.
            Display::VgaText(vga) => vga.move_cursor(row, col),
            // On the framebuffer, we draw an underline in the cell.
            Display::Framebuffer(fb) => fb.draw_cell(row, col, cell, true),
        }
    }

    fn hide_cursor(&mut self, row: usize, col: usize, cell: Cell) {
        if let Display::Framebuffer(fb) = self {
            fb.draw_cell(row, col, cell, false);
        }
    }
}

pub struct Terminal {
    display: Display,
    cols: usize,
    rows: usize,
    row: usize,
    col: usize,
    fg: Color,
    bg: Color,
    cursor_visible: bool,
    cursor_row: usize,
    cursor_col: usize,
    cells: [[Cell; MAX_COLS]; MAX_ROWS],
}

impl Terminal {
    const fn new() -> Terminal {
        Terminal {
            display: Display::None,
            cols: 0,
            rows: 0,
            row: 0,
            col: 0,
            fg: Color::Black, // `init` sets the real colors
            bg: Color::Black,
            cursor_visible: false,
            cursor_row: 0,
            cursor_col: 0,
            cells: [[Cell::EMPTY; MAX_COLS]; MAX_ROWS],
        }
    }

    fn init(&mut self, display: Display) {
        let (cols, rows) = display.size();
        self.display = display;
        self.cols = cols.min(MAX_COLS);
        self.rows = rows.min(MAX_ROWS);
        self.fg = Color::LightGray;
        self.bg = Color::Black;
        self.clear();
    }

    fn blank(&self) -> Cell {
        Cell { ch: ' ', fg: self.fg, bg: self.bg }
    }

    fn clear(&mut self) {
        self.cursor_visible = false;
        let blank = self.blank();
        for row in 0..self.rows {
            for col in 0..self.cols {
                self.cells[row][col] = blank;
                self.display.draw(row, col, blank); // draw everything, without comparing
            }
        }
        self.row = 0;
        self.col = 0;
        self.show_cursor();
    }

    /// Changes a cell and redraws it — only if it changed.
    fn set_cell(&mut self, row: usize, col: usize, cell: Cell) {
        if self.cells[row][col] != cell {
            self.cells[row][col] = cell;
            self.display.draw(row, col, cell);
        }
    }

    fn put_char(&mut self, c: char) {
        if self.cols == 0 {
            return; // no screen
        }
        match c {
            '\n' => self.new_line(),
            '\r' => self.col = 0,
            '\t' => {
                for _ in 0..(4 - self.col % 4) {
                    self.put_char(' ');
                }
            }
            '\x08' => {
                // backspace: move back one column and erase
                if self.col > 0 {
                    self.col -= 1;
                    self.set_cell(self.row, self.col, self.blank());
                }
            }
            c => {
                if self.col >= self.cols {
                    self.new_line();
                }
                let cell = Cell { ch: c, fg: self.fg, bg: self.bg };
                self.set_cell(self.row, self.col, cell);
                self.col += 1;
            }
        }
    }

    fn new_line(&mut self) {
        self.col = 0;
        if self.row + 1 < self.rows {
            self.row += 1;
        } else {
            self.scroll_up();
        }
    }

    /// Moves every row up by one and clears the last one.
    fn scroll_up(&mut self) {
        for row in 1..self.rows {
            for col in 0..self.cols {
                let cell = self.cells[row][col];
                self.set_cell(row - 1, col, cell);
            }
        }
        let blank = self.blank();
        for col in 0..self.cols {
            self.set_cell(self.rows - 1, col, blank);
        }
    }

    fn show_cursor(&mut self) {
        if self.cols == 0 {
            return;
        }
        let (row, col) = (self.row, self.col.min(self.cols - 1));
        self.display.show_cursor(row, col, self.cells[row][col]);
        self.cursor_visible = true;
        self.cursor_row = row;
        self.cursor_col = col;
    }

    fn hide_cursor(&mut self) {
        if self.cursor_visible {
            let (row, col) = (self.cursor_row, self.cursor_col);
            self.display.hide_cursor(row, col, self.cells[row][col]);
            self.cursor_visible = false;
        }
    }
}

impl fmt::Write for Terminal {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.hide_cursor();
        for c in s.chars() {
            self.put_char(c);
        }
        self.show_cursor();
        Ok(())
    }
}

/// The global terminal. The lock ensures that two pieces of code do not
/// write to the screen at the same time (important once interrupts arrive).
pub static TERMINAL: SpinLock<Terminal> = SpinLock::new(Terminal::new());

/// Attaches the terminal to a display and clears the screen.
pub fn init(display: Display) {
    TERMINAL.lock().init(display);
}

/// (columns, rows) of the terminal.
pub fn size() -> (usize, usize) {
    let term = TERMINAL.lock();
    (term.cols, term.rows)
}

pub fn set_color(foreground: Color, background: Color) {
    let mut term = TERMINAL.lock();
    term.fg = foreground;
    term.bg = background;
}

/// Runs `f` with the foreground color changed, then restores the previous color.
pub fn with_color(foreground: Color, f: impl FnOnce()) {
    let previous = core::mem::replace(&mut TERMINAL.lock().fg, foreground);
    // (the lock has already been released here, before `f` prints)
    f();
    TERMINAL.lock().fg = previous;
}

/// Used by the `print!`/`println!` macros: writes to the screen AND to the
/// serial port (the serial output shows up in the Mac's terminal when running QEMU).
#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    use fmt::Write;
    let _ = TERMINAL.lock().write_fmt(args);
    let _ = crate::serial::SERIAL.lock().write_fmt(args);
}

#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => ($crate::terminal::_print(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! println {
    () => ($crate::print!("\n"));
    ($($arg:tt)*) => ($crate::print!("{}\n", format_args!($($arg)*)));
}
