//! AION desktop contract: how applications draw, receive input and ask the
//! OS for services. Every app (calculator, browser, terminal, files, ...)
//! implements [`App`]; the window manager (`aion-wm`) owns the windows and
//! calls apps; the kernel implements [`Host`].
//!
//! Look: classic desktop (think Windows 95 / System 7): flat grey windows,
//! navy title bars, 1-pixel bevels, the 8x16 bitmap font. No gradients,
//! transparency, rounded corners or animation. See `docs/desktop-spec.md`.
//!
//! Ownership: the main agent defines this contract; G6 extends it with the
//! widget toolkit in `widgets`. Changes to `App`/`Host`/`AppEvent` go through
//! the main agent (status file → Needs). Additive `Host` methods with default
//! bodies are fine.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub mod png;
pub mod widgets;

/// 8x16 code page 437 font shared with the kernel console.
pub static FONT: &[u8; 4096] = include_bytes!("../../kernel/src/font8x16.bin");
pub const GLYPH_W: i32 = 8;
pub const GLYPH_H: i32 = 16;

/// Colours are packed `0x00RRGGBB`.
pub mod color {
    pub const BLACK: u32 = 0x000000;
    pub const WHITE: u32 = 0xffffff;
    pub const DESKTOP: u32 = 0x008080;
    pub const FACE: u32 = 0xc0c0c0;
    pub const SHADOW: u32 = 0x808080;
    pub const DARK: u32 = 0x404040;
    pub const HIGHLIGHT: u32 = 0xffffff;
    pub const TITLE: u32 = 0x000080;
    pub const TITLE_INACTIVE: u32 = 0x808080;
    pub const TITLE_TEXT: u32 = 0xffffff;
    pub const TEXT: u32 = 0x000000;
    pub const SELECTION: u32 = 0x000080;
    pub const SELECTION_TEXT: u32 = 0xffffff;
    pub const LINK: u32 = 0x0000ee;
    pub const ERROR: u32 = 0xaa0000;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
    }
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = (self.x + self.w).max(o.x + o.w);
        let y1 = (self.y + self.h).max(o.y + o.h);
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn inset(&self, d: i32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2 * d, self.h - 2 * d)
    }
}

/// An owned pixel buffer (`0x00RRGGBB`, row-major, `w` pixels per row).
#[derive(Clone)]
pub struct Surface {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u32>,
}

impl Surface {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(0), h.max(0));
        Self {
            w,
            h,
            pixels: vec![color::FACE; (w * h) as usize],
        }
    }
    pub fn resize(&mut self, w: i32, h: i32) {
        *self = Surface::new(w, h);
    }
    pub fn painter(&mut self) -> Painter<'_> {
        let clip = Rect::new(0, 0, self.w, self.h);
        Painter {
            surface: self,
            clip,
            dx: 0,
            dy: 0,
        }
    }
}

/// Clipped drawing into a [`Surface`]. Coordinates are relative to the
/// painter's origin (an app's client area starts at 0,0).
pub struct Painter<'a> {
    surface: &'a mut Surface,
    clip: Rect,
    dx: i32,
    dy: i32,
}

impl<'a> Painter<'a> {
    /// A painter for a sub-rectangle: origin moves to `r`, drawing is
    /// clipped to it.
    pub fn sub(&mut self, r: Rect) -> Painter<'_> {
        let abs = Rect::new(r.x + self.dx, r.y + self.dy, r.w, r.h);
        Painter {
            clip: self.clip.intersect(&abs),
            dx: abs.x,
            dy: abs.y,
            surface: self.surface,
        }
    }
    pub fn width(&self) -> i32 {
        self.clip.w
    }
    pub fn height(&self) -> i32 {
        self.clip.h
    }
    pub fn pixel(&mut self, x: i32, y: i32, c: u32) {
        let (x, y) = (x + self.dx, y + self.dy);
        if self.clip.contains(x, y) {
            self.surface.pixels[(y * self.surface.w + x) as usize] = c;
        }
    }
    pub fn fill(&mut self, r: Rect, c: u32) {
        let abs = Rect::new(r.x + self.dx, r.y + self.dy, r.w, r.h).intersect(&self.clip);
        for y in abs.y..abs.y + abs.h {
            let row = (y * self.surface.w) as usize;
            self.surface.pixels[row + abs.x as usize..row + (abs.x + abs.w) as usize].fill(c);
        }
    }
    pub fn clear(&mut self, c: u32) {
        let r = Rect::new(
            self.clip.x - self.dx,
            self.clip.y - self.dy,
            self.clip.w,
            self.clip.h,
        );
        self.fill(r, c);
    }
    pub fn hline(&mut self, x: i32, y: i32, w: i32, c: u32) {
        self.fill(Rect::new(x, y, w, 1), c);
    }
    pub fn vline(&mut self, x: i32, y: i32, h: i32, c: u32) {
        self.fill(Rect::new(x, y, 1, h), c);
    }
    /// 1-pixel outline.
    pub fn rect(&mut self, r: Rect, c: u32) {
        self.hline(r.x, r.y, r.w, c);
        self.hline(r.x, r.y + r.h - 1, r.w, c);
        self.vline(r.x, r.y, r.h, c);
        self.vline(r.x + r.w - 1, r.y, r.h, c);
    }
    /// Classic 3D bevel: raised (buttons, windows) or sunken (text fields).
    pub fn bevel(&mut self, r: Rect, raised: bool) {
        let (tl, br) = if raised {
            (color::HIGHLIGHT, color::DARK)
        } else {
            (color::SHADOW, color::HIGHLIGHT)
        };
        self.hline(r.x, r.y, r.w, tl);
        self.vline(r.x, r.y, r.h, tl);
        self.hline(r.x, r.y + r.h - 1, r.w, br);
        self.vline(r.x + r.w - 1, r.y, r.h, br);
    }
    /// Bresenham line.
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u32) {
        let (mut x, mut y) = (x0, y0);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.pixel(x, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    /// Draw one CP437 byte.
    pub fn glyph(&mut self, x: i32, y: i32, byte: u8, fg: u32, bg: Option<u32>) {
        let base = byte as usize * GLYPH_H as usize;
        for row in 0..GLYPH_H {
            let bits = FONT[base + row as usize];
            for col in 0..GLYPH_W {
                if bits & (0x80 >> col) != 0 {
                    self.pixel(x + col, y + row, fg);
                } else if let Some(bg) = bg {
                    self.pixel(x + col, y + row, bg);
                }
            }
        }
    }
    /// Draw text (ASCII; other chars become '?'); returns the width drawn.
    /// `y` is the top of the 16-pixel line.
    pub fn text(&mut self, x: i32, y: i32, s: &str, fg: u32) -> i32 {
        let mut cx = x;
        for ch in s.chars() {
            let b = if ch.is_ascii() { ch as u8 } else { b'?' };
            self.glyph(cx, y, b, fg, None);
            cx += GLYPH_W;
        }
        cx - x
    }
    pub fn text_bg(&mut self, x: i32, y: i32, s: &str, fg: u32, bg: u32) -> i32 {
        let mut cx = x;
        for ch in s.chars() {
            let b = if ch.is_ascii() { ch as u8 } else { b'?' };
            self.glyph(cx, y, b, fg, Some(bg));
            cx += GLYPH_W;
        }
        cx - x
    }
    /// Copy a pixel block (e.g. an image or a cached render).
    pub fn blit(&mut self, x: i32, y: i32, w: i32, h: i32, src: &[u32]) {
        for row in 0..h {
            for col in 0..w {
                if let Some(&c) = src.get((row * w + col) as usize) {
                    self.pixel(x + col, y + row, c);
                }
            }
        }
    }
}

pub fn text_width(s: &str) -> i32 {
    s.chars().count() as i32 * GLYPH_W
}

/// Mouse buttons.
pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const MIDDLE: u8 = 4;

/// Input delivered to the focused app. Mouse coordinates are relative to
/// the app's client area (inside the window frame).
#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    /// `code` is the PS/2 set-1 scan code (`aion_abi::keys`); `ch` the
    /// typed character (already shifted), if any.
    Key {
        code: u8,
        ch: Option<char>,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    MouseMove {
        x: i32,
        y: i32,
        buttons: u8,
    },
    MouseDown {
        x: i32,
        y: i32,
        button: u8,
    },
    MouseUp {
        x: i32,
        y: i32,
        button: u8,
    },
    /// Positive = scroll down.
    Wheel(i32),
    /// Sent about every 100 ms to every app (timers, polling network).
    Tick {
        now_ns: u64,
    },
    /// The client area changed size.
    Resize {
        w: i32,
        h: i32,
    },
    /// Set an app's primary display to a computed result.
    SetDisplay(String),
    /// Load a URL (browser).
    Navigate(String),
    Focus(bool),
}

/// An application. Apps live inside the kernel (no user mode yet) and must
/// never block: long work (network) is started through `Host` and polled on
/// `Tick`.
pub trait App {
    /// Stable id, e.g. "calculator". Used by `Host::open_app`.
    fn id(&self) -> &'static str;
    /// Window title (may change, e.g. the browser's page title).
    fn title(&self) -> String;
    /// Preferred client size (w, h) in pixels when first opened.
    fn default_size(&self) -> (i32, i32);
    /// Handle input; return true when the app needs repainting.
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool;
    /// Paint the whole client area (0,0 .. painter.width/height).
    fn paint(&mut self, p: &mut Painter, focused: bool);
}

/// Registry entry exported by each app crate as `pub fn apps() -> Vec<AppInfo>`.
#[derive(Clone, Copy)]
pub struct AppInfo {
    pub id: &'static str,
    /// Name shown in the start menu.
    pub name: &'static str,
    pub create: fn() -> Box<dyn App>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SystemInfo {
    pub uptime_ns: u64,
    pub mem_total: u64,
    pub mem_free: u64,
    pub heap_used: u64,
    pub heap_total: u64,
    pub cpu: String,
    pub screen: (i32, i32),
    pub pci_devices: u32,
    /// "offline", "connecting" or the IPv4 address.
    pub network: String,
    pub audio: String,
    /// Wall clock (h, m, s), or uptime when there is no RTC.
    pub clock: (u8, u8, u8),
    pub volume: u8,
}

#[derive(Clone, Debug, Default)]
pub struct WindowInfo {
    pub id: u32,
    pub app_id: &'static str,
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Final URL after redirects.
    pub url: String,
}

#[derive(Clone, Debug)]
pub enum HttpPoll {
    Pending,
    Done(HttpResponse),
    Failed(String),
}

pub type RequestId = u32;

/// OS services for apps, implemented by the kernel (`crates/kernel/src/desktop/`).
/// Every method has a default so the kernel can grow its support piece by
/// piece; apps must handle the `Err`/fallback paths gracefully.
pub trait Host {
    fn now_ns(&self) -> u64 {
        0
    }
    /// Open (or focus) an app window by id.
    fn open_app(&mut self, _id: &str) {}
    /// Close the calling app's window.
    fn close_self(&mut self) {}
    fn clipboard(&self) -> String {
        String::new()
    }
    fn set_clipboard(&mut self, _text: &str) {}
    fn system_info(&self) -> SystemInfo {
        SystemInfo::default()
    }
    /// Open windows, for the task manager.
    fn windows(&self) -> Vec<WindowInfo> {
        Vec::new()
    }
    fn close_window(&mut self, _id: u32) {}
    /// Files. Paths are absolute, '/'-separated (e.g. "/AION/INIT.ELF").
    fn list_dir(&mut self, _path: &str) -> Result<Vec<DirEntry>, String> {
        Err("file system not available".into())
    }
    fn read_file(&mut self, _path: &str) -> Result<Vec<u8>, String> {
        Err("file system not available".into())
    }
    fn write_file(&mut self, _path: &str, _data: &[u8]) -> Result<(), String> {
        Err("file system is read-only".into())
    }
    /// Start an HTTP(S) request; poll it on `Tick`.
    fn http_request(
        &mut self,
        _method: &str,
        _url: &str,
        _headers: &[(String, String)],
        _body: &[u8],
    ) -> Result<RequestId, String> {
        Err("network not available".into())
    }
    fn http_poll(&mut self, _id: RequestId) -> HttpPoll {
        HttpPoll::Failed("network not available".into())
    }
    /// Run an AION tool from the registry (the same ones VoiceOS uses).
    /// Returns (ok, text).
    fn call_tool(&mut self, _name: &str, _args_json: &str) -> (bool, String) {
        (false, "tools not available".into())
    }
    /// Start one-time enrollment of the built-in offline wake word and commands.
    fn train_voice_commands(&mut self) {}
    fn set_volume(&mut self, _percent: u8) {}
    /// "reboot" or "shutdown".
    fn power(&mut self, _action: &str) {}
    /// Desktop settings (Settings app): background colour, etc.
    fn set_setting(&mut self, _key: &str, _value: &str) {}
    fn setting(&self, _key: &str) -> Option<String> {
        None
    }
}

/// An in-memory host for host-side tests and PNG snapshots.
#[derive(Default)]
pub struct MockHost {
    pub now: u64,
    pub opened: Vec<String>,
    pub closed: bool,
    pub clipboard: String,
    pub files: Vec<(String, Vec<u8>)>,
    pub settings: Vec<(String, String)>,
    pub http: Vec<(String, HttpResponse)>,
    pub requests: Vec<String>,
    pub tool_calls: Vec<(String, String)>,
}

impl Host for MockHost {
    fn now_ns(&self) -> u64 {
        self.now
    }
    fn open_app(&mut self, id: &str) {
        self.opened.push(id.into());
    }
    fn close_self(&mut self) {
        self.closed = true;
    }
    fn clipboard(&self) -> String {
        self.clipboard.clone()
    }
    fn set_clipboard(&mut self, text: &str) {
        self.clipboard = text.into();
    }
    fn system_info(&self) -> SystemInfo {
        SystemInfo {
            uptime_ns: self.now,
            mem_total: 4 << 30,
            mem_free: 3 << 30,
            heap_used: 8 << 20,
            heap_total: 1 << 30,
            cpu: "Mock CPU".into(),
            screen: (1920, 1080),
            pci_devices: 8,
            network: "offline".into(),
            audio: "HDA".into(),
            clock: (12, 0, 0),
            volume: 50,
        }
    }
    fn list_dir(&mut self, path: &str) -> Result<Vec<DirEntry>, String> {
        let prefix = if path.ends_with('/') {
            String::from(path)
        } else {
            alloc::format!("{path}/")
        };
        let mut out: Vec<DirEntry> = Vec::new();
        for (name, data) in &self.files {
            if let Some(rest) = name.strip_prefix(prefix.as_str()) {
                let (first, is_dir) = match rest.find('/') {
                    Some(i) => (&rest[..i], true),
                    None => (rest, false),
                };
                if !out.iter().any(|e| e.name == first) {
                    out.push(DirEntry {
                        name: first.into(),
                        is_dir,
                        size: if is_dir { 0 } else { data.len() as u64 },
                    });
                }
            }
        }
        Ok(out)
    }
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .iter()
            .find(|(n, _)| n == path)
            .map(|(_, d)| d.clone())
            .ok_or_else(|| alloc::format!("{path}: not found"))
    }
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        self.files.retain(|(n, _)| n != path);
        self.files.push((path.into(), data.to_vec()));
        Ok(())
    }
    fn http_request(
        &mut self,
        _method: &str,
        url: &str,
        _headers: &[(String, String)],
        _body: &[u8],
    ) -> Result<RequestId, String> {
        self.requests.push(url.into());
        Ok(self.requests.len() as RequestId)
    }
    fn http_poll(&mut self, id: RequestId) -> HttpPoll {
        let Some(url) = self.requests.get(id as usize - 1) else {
            return HttpPoll::Failed("bad id".into());
        };
        match self.http.iter().find(|(u, _)| u == url) {
            Some((_, r)) => HttpPoll::Done(r.clone()),
            None => HttpPoll::Failed(alloc::format!("{url}: no mock response")),
        }
    }
    fn call_tool(&mut self, name: &str, args: &str) -> (bool, String) {
        self.tool_calls.push((name.into(), args.into()));
        (true, alloc::format!("{name} ok (mock)"))
    }
    fn set_setting(&mut self, key: &str, value: &str) {
        self.settings.retain(|(k, _)| k != key);
        self.settings.push((key.into(), value.into()));
    }
    fn setting(&self, key: &str) -> Option<String> {
        self.settings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }
}

/// Render an app into a surface the size of its default window, for tests.
pub fn render_app(app: &mut dyn App, focused: bool) -> Surface {
    let (w, h) = app.default_size();
    let mut s = Surface::new(w, h);
    let mut p = s.painter();
    app.paint(&mut p, focused);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_and_sub_painters() {
        let mut s = Surface::new(20, 10);
        let mut p = s.painter();
        p.fill(Rect::new(-5, -5, 100, 100), 1);
        let mut q = p.sub(Rect::new(5, 5, 4, 4));
        q.fill(Rect::new(0, 0, 50, 50), 2);
        assert_eq!(s.pixels[0], 1);
        assert_eq!(s.pixels[5 * 20 + 5], 2);
        assert_eq!(s.pixels[9 * 20 + 9], 1);
    }

    #[test]
    fn text_draws_glyph_pixels() {
        let mut s = Surface::new(16, 16);
        let w = s.painter().text(0, 0, "A", color::BLACK);
        assert_eq!(w, 8);
        assert!(s.pixels.iter().any(|&c| c == color::BLACK));
    }

    #[test]
    fn mock_fs_lists_directories() {
        let mut h = MockHost::default();
        h.write_file("/DOCS/A.TXT", b"hi").unwrap();
        h.write_file("/DOCS/SUB/B.TXT", b"x").unwrap();
        let l = h.list_dir("/DOCS").unwrap();
        assert_eq!(l.len(), 2);
        assert!(l.iter().any(|e| e.name == "SUB" && e.is_dir));
    }
}
