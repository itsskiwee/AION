//! Framebuffer text console.
//!
//! A plain terminal: an 8x16 bitmap font, light grey text on black, lines
//! written top to bottom, scrolling when the screen is full.
//!
//! The console never reads back from the framebuffer (video memory reads are
//! very slow). It keeps the characters on screen in a small text buffer and
//! redraws from that when it scrolls.

use aunivra_boot_protocol::{BootInfo, FramebufferFormat};
use core::fmt::{self, Write};
use core::ptr;

/// Standard VGA 8x16 font, code page 437 (256 glyphs, 16 bytes each).
/// Taken from the SeaBIOS VGA BIOS fonts, which are public domain.
static FONT: &[u8; 4096] = include_bytes!("font8x16.bin");
const GLYPH_WIDTH: usize = 8;
const GLYPH_HEIGHT: usize = 16;

/// Largest text grid kept in memory: 1600x1200 at 8x16 cells.
const MAX_COLUMNS: usize = 200;
const MAX_ROWS: usize = 75;

const FOREGROUND: Rgb = Rgb(0xaa, 0xaa, 0xaa);
const BACKGROUND: Rgb = Rgb(0x00, 0x00, 0x00);

static mut CONSOLE: Option<Console> = None;
/// Characters currently on screen, used to redraw when scrolling. Kept out
/// of `Console` so it lives in .bss rather than on the 32 KiB kernel stack.
static mut TEXT: [[u8; MAX_COLUMNS]; MAX_ROWS] = [[0; MAX_COLUMNS]; MAX_ROWS];

/// Set up the console from the loader's framebuffer description and print the
/// boot banner. Returns false when there is no usable framebuffer.
pub fn initialize(info: &BootInfo) -> bool {
    // SAFETY: the loader maps the described framebuffer at
    // `framebuffer_virtual_base` and nothing else writes to it.
    let Some(screen) = (unsafe { Screen::from_boot_info(info) }) else {
        return false;
    };
    let console = Console::new(screen);
    console.screen.fill_rect(
        0,
        0,
        console.screen.width,
        console.screen.height,
        BACKGROUND,
    );
    // SAFETY: the kernel is single-threaded with interrupts disabled, so there
    // is no concurrent access to the console.
    unsafe { *ptr::addr_of_mut!(CONSOLE) = Some(console) };

    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        "i686"
    };
    print(format_args!(
        "Aunivra {} ({})\n",
        env!("CARGO_PKG_VERSION"),
        arch
    ));
    print(format_args!(
        "Framebuffer: {}x{}, {} bpp\n",
        info.framebuffer_width,
        info.framebuffer_height,
        bytes_per_pixel(info.framebuffer_format).unwrap_or(0) * 8
    ));
    print(format_args!("Boot complete.\n"));
    true
}

/// Write formatted text to the console. Does nothing before `initialize`.
pub fn print(args: fmt::Arguments<'_>) {
    // SAFETY: only the foreground kernel context touches the console.
    if let Some(console) = unsafe { (*ptr::addr_of_mut!(CONSOLE)).as_mut() } {
        let _ = console.write_fmt(args);
    }
}

/// Erase the character immediately before the console cursor.
pub fn backspace() {
    // SAFETY: only the foreground kernel context touches the console.
    if let Some(console) = unsafe { (*ptr::addr_of_mut!(CONSOLE)).as_mut() } {
        console.backspace();
    }
}

#[derive(Clone, Copy)]
struct Rgb(u8, u8, u8);

fn bytes_per_pixel(format: u32) -> Option<usize> {
    match format {
        f if f == FramebufferFormat::Rgbx8888 as u32 || f == FramebufferFormat::Bgrx8888 as u32 => {
            Some(4)
        }
        f if f == FramebufferFormat::Rgb888 as u32 || f == FramebufferFormat::Bgr888 as u32 => {
            Some(3)
        }
        _ => None,
    }
}

struct Screen {
    base: *mut u8,
    width: usize,
    height: usize,
    pitch: usize,
    bytes_per_pixel: usize,
    red_first: bool,
    aligned_pixels: bool,
}

impl Screen {
    unsafe fn from_boot_info(info: &BootInfo) -> Option<Self> {
        let bytes_per_pixel = bytes_per_pixel(info.framebuffer_format)?;
        let width = info.framebuffer_width as usize;
        let height = info.framebuffer_height as usize;
        let pitch = info.framebuffer_pitch as usize;
        let size = usize::try_from(info.framebuffer_size).ok()?;
        let base = usize::try_from(info.framebuffer_virtual_base).ok()?;
        base.checked_add(size)?;
        if base == 0
            || width < GLYPH_WIDTH
            || height < GLYPH_HEIGHT
            || pitch < width.checked_mul(bytes_per_pixel)?
            || pitch.checked_mul(height)? > size
        {
            return None;
        }
        let red_first = info.framebuffer_format == FramebufferFormat::Rgbx8888 as u32
            || info.framebuffer_format == FramebufferFormat::Rgb888 as u32;
        Some(Self {
            base: base as *mut u8,
            aligned_pixels: bytes_per_pixel == 4 && (base | pitch) & 3 == 0,
            width,
            height,
            pitch,
            bytes_per_pixel,
            red_first,
        })
    }

    /// Byte order in memory for one pixel of `color`.
    fn encode(&self, color: Rgb) -> [u8; 4] {
        if self.red_first {
            [color.0, color.1, color.2, 0]
        } else {
            [color.2, color.1, color.0, 0]
        }
    }

    fn fill_rect(&self, x: usize, y: usize, width: usize, height: usize, color: Rgb) {
        let end_x = x.saturating_add(width).min(self.width);
        let end_y = y.saturating_add(height).min(self.height);
        for row in y..end_y {
            for column in x..end_x {
                self.put_pixel(column, row, color);
            }
        }
    }

    /// Draw one character cell at text position (`column`, `row`).
    fn draw_glyph(&self, column: usize, row: usize, byte: u8) {
        let byte = if byte == 0 { b' ' } else { byte };
        let x0 = column * GLYPH_WIDTH;
        let y0 = row * GLYPH_HEIGHT;
        self.draw_bitmap(
            x0,
            y0,
            &FONT[byte as usize * GLYPH_HEIGHT..][..GLYPH_HEIGHT],
            FOREGROUND,
            BACKGROUND,
        );
    }

    fn draw_bitmap(&self, x: usize, y: usize, bitmap: &[u8], fg: Rgb, bg: Rgb) {
        for (dy, bits) in bitmap.iter().take(GLYPH_HEIGHT).enumerate() {
            for dx in 0..GLYPH_WIDTH {
                let lit = bits & (0x80 >> dx) != 0;
                self.put_pixel(
                    x.saturating_add(dx),
                    y.saturating_add(dy),
                    if lit { fg } else { bg },
                );
            }
        }
    }

    fn put_pixel(&self, x: usize, y: usize, color: Rgb) {
        if x >= self.width || y >= self.height {
            return;
        }
        let pixel = self.encode(color);
        let offset = y * self.pitch + x * self.bytes_per_pixel;
        // SAFETY: x and y are inside the validated width/height, and
        // pitch * height fits in the framebuffer size checked at setup.
        unsafe {
            let at = self.base.add(offset);
            if self.aligned_pixels {
                ptr::write_volatile(at.cast::<u32>(), u32::from_le_bytes(pixel));
            } else {
                for (index, byte) in pixel.iter().take(self.bytes_per_pixel).enumerate() {
                    ptr::write_volatile(at.add(index), *byte);
                }
            }
        }
    }
}

struct Console {
    screen: Screen,
    columns: usize,
    rows: usize,
    column: usize,
    row: usize,
}

impl Console {
    fn new(screen: Screen) -> Self {
        let columns = (screen.width / GLYPH_WIDTH).min(MAX_COLUMNS);
        let rows = (screen.height / GLYPH_HEIGHT).min(MAX_ROWS);
        Self {
            screen,
            columns,
            rows,
            column: 0,
            row: 0,
        }
    }

    fn text(&mut self) -> &mut [[u8; MAX_COLUMNS]; MAX_ROWS] {
        // SAFETY: only the single console instance touches TEXT, and the
        // interrupt handlers do not touch the console.
        unsafe { &mut *ptr::addr_of_mut!(TEXT) }
    }

    fn put_byte(&mut self, byte: u8) {
        match byte {
            b'\n' => self.new_line(),
            b'\r' => self.column = 0,
            byte => {
                if self.column >= self.columns {
                    self.new_line();
                }
                let (row, column) = (self.row, self.column);
                self.text()[row][column] = if byte == b' ' { 0 } else { byte };
                self.screen.draw_glyph(self.column, self.row, byte);
                self.column += 1;
            }
        }
    }

    fn new_line(&mut self) {
        self.column = 0;
        if self.row + 1 < self.rows {
            self.row += 1;
            return;
        }
        // Compare against the current screen before overwriting each row.
        for row in 0..self.rows {
            for column in 0..self.columns {
                let rows = self.rows;
                let text = self.text();
                let byte = if row + 1 == rows {
                    0
                } else {
                    text[row + 1][column]
                };
                if text[row][column] != byte {
                    text[row][column] = byte;
                    self.screen.draw_glyph(column, row, byte);
                }
            }
        }
    }

    fn backspace(&mut self) {
        if self.column == 0 {
            if self.row == 0 {
                return;
            }
            self.row -= 1;
            self.column = self.columns;
        }
        self.column -= 1;
        let (row, column) = (self.row, self.column);
        self.text()[row][column] = 0;
        self.screen.draw_glyph(column, row, b' ');
    }
}

impl Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for character in text.chars() {
            // The font covers code page 437; show anything outside ASCII as '?'.
            let byte = if character.is_ascii() {
                character as u8
            } else {
                b'?'
            };
            self.put_byte(byte);
        }
        Ok(())
    }
}
