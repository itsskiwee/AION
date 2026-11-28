//! CP437 text-cell UI service.
use aion_abi::{Event, EventBus, Service};
use aion_ui::{Grid, Ui};
use alloc::{boxed::Box, string::ToString};
use core::fmt::Write;
const SECOND_NS: u64 = 1_000_000_000;
static mut SCREEN_DESCRIPTION: Option<alloc::string::String> = None;

/// Latest text description of the screen, for the `get_screen` tool.
pub fn screen_description() -> alloc::string::String {
    // SAFETY: services run serially on the foreground path; IRQs never touch it.
    unsafe {
        (*core::ptr::addr_of!(SCREEN_DESCRIPTION))
            .clone()
            .unwrap_or_else(|| "AION's screen is starting up.".into())
    }
}

pub fn create() -> Option<Box<dyn Service>> {
    Some(Box::new(UiService::new()))
}
struct UiService {
    ui: Ui,
    grid: Option<Grid>,
    previous: Option<Grid>,
    next_clock: u64,
    dirty: bool,
    scale: usize,
    origin: (usize, usize),
    pointer: (usize, usize),
    buttons: u8,
}
impl UiService {
    fn new() -> Self {
        crate::graphics::set_console_visible(false);
        // Wipe boot console text, including the border outside the grid.
        if let Some(bb) = crate::graphics::back_buffer() {
            bb.pixels.fill(0);
            crate::graphics::flush(0, 0, bb.width, bb.height);
        }
        let (w, h) = crate::graphics::size().unwrap_or((1024, 768));
        let scale = if w >= 1600 { 2 } else { 1 };
        let cols = w / (8 * scale);
        let rows = h / (16 * scale);
        let mut grid = Grid::new(cols, rows);
        grid.fill(b' ', 15, 0);
        let _ = writeln!(
            crate::SerialWriter,
            "AION: UI_READY cols={} rows={} scale={}",
            cols,
            rows,
            scale
        );
        Self {
            ui: Ui::default(),
            grid: Some(Grid::new(cols, rows)),
            previous: Some(Grid::new(cols, rows)),
            next_clock: 0,
            dirty: true,
            scale,
            origin: ((w - cols * 8 * scale) / 2, (h - rows * 16 * scale) / 2),
            pointer: (w / 2, h / 2),
            buttons: 0,
        }
    }
    fn force_redraw(&mut self) {
        // Clear the whole surface once, including the border outside the
        // centred cell grid (boot console text would otherwise remain).
        if let Some(bb) = crate::graphics::back_buffer() {
            bb.pixels.fill(0);
            crate::graphics::flush(0, 0, bb.width, bb.height);
        }
        if let Some(p) = self.previous.as_mut() {
            p.fill(0xff, 0xff, 0xff)
        }
        self.dirty = true
    }
    fn render(&mut self, now: u64) {
        let Some(target) = crate::graphics::back_buffer() else {
            return;
        };
        if target.width == 0 || target.height == 0 || target.stride < target.width {
            return;
        }
        let scale = if target.width >= 1600 { 2 } else { 1 };
        let cols = target.width / (8 * scale);
        let rows = target.height / (16 * scale);
        if self
            .grid
            .as_ref()
            .is_none_or(|g| g.cols != cols || g.rows != rows)
        {
            self.grid = Some(Grid::new(cols, rows));
            self.previous = Some(Grid::new(cols, rows));
            self.origin = (
                (target.width - cols * 8 * scale) / 2,
                (target.height - rows * 16 * scale) / 2,
            );
            self.scale = scale;
            self.force_redraw()
        }
        self.ui.pointer = (
            self.pointer.0.saturating_sub(self.origin.0) / (8 * scale),
            self.pointer.1.saturating_sub(self.origin.1) / (16 * scale),
        );
        // Status-bar clock: RTC wall time when available, else uptime.
        let (hh, mm, ss) = crate::platform::wall_clock();
        self.ui.uptime = if (hh, mm, ss) != (0, 0, 0) {
            u64::from(hh) * 3600 + u64::from(mm) * 60 + u64::from(ss)
        } else {
            now / 1_000_000_000
        };
        let grid = self.grid.as_mut().unwrap();
        self.ui.draw(grid, now);
        let prev = self.previous.as_mut().unwrap();
        let spans = aion_ui::render(
            grid,
            prev,
            self.scale,
            target.pixels,
            target.stride,
            self.origin,
        );
        let rects: alloc::vec::Vec<_> = spans
            .iter()
            .map(|s| {
                (
                    self.origin.0 + s.x * 8 * self.scale,
                    self.origin.1 + s.y * 16 * self.scale,
                    s.width * 8 * self.scale,
                    16 * self.scale,
                )
            })
            .collect();
        drop(target);
        for (x, y, w, h) in rects {
            crate::graphics::flush(x, y, w, h)
        }
        self.dirty = false;
        self.next_clock = now.saturating_add(SECOND_NS)
    }
    fn on_key(&mut self, e: &Event, bus: &mut dyn EventBus) {
        let Event::Key {
            code,
            pressed,
            character,
            ..
        } = e
        else {
            return;
        };
        if !pressed {
            return;
        }
        if let Some(ch) = character {
            if let Some(answer) = self.ui.confirm_answer_key(*ch) {
                bus.publish(answer);
                self.dirty = true;
                return;
            }
        }
        match *code {
            0x58 => {
                let visible = !crate::graphics::console_visible();
                crate::graphics::set_console_visible(visible);
                if !visible {
                    self.force_redraw()
                }
            }
            0x01 => {
                self.ui.close_app();
                self.ui.set_palette(None)
            }
            0x3c => self.ui.cycle_app(),
            0x3b => {
                self.ui.open_app("help");
            }
            0x1c => {
                let s = self.ui.palette().unwrap_or("").to_string();
                if !s.is_empty() {
                    bus.publish(Event::PaletteText(s))
                }
                self.ui.set_palette(None)
            }
            0x0e => {
                let mut chars = self
                    .ui
                    .palette()
                    .unwrap_or("")
                    .chars()
                    .collect::<alloc::vec::Vec<_>>();
                chars.pop();
                self.ui.set_palette(Some(chars.into_iter().collect()))
            }
            _ => {
                if let Some(ch) = character.filter(|c| c.is_ascii_graphic() || *c == b' ') {
                    self.ui.append_palette(ch as char)
                }
            }
        }
        self.dirty = true
    }
    fn click_help(&mut self) {
        if self.ui.current_app() != aion_ui::App::Help {
            return;
        }
        let cols = self.grid.as_ref().map_or(0, |g| g.cols);
        let lw = cols.saturating_sub(3) * 2 / 3;
        let x = self.pointer.0.saturating_sub(self.origin.0) / (8 * self.scale);
        let y = self.pointer.1.saturating_sub(self.origin.1) / (16 * self.scale);
        if x < lw {
            let row = y.saturating_sub(1 + 2 + 5);
            let name = match row {
                0 => "home",
                1 => "notes",
                2 => "files",
                3 => "monitor",
                4 => "settings",
                5 => "help",
                _ => return,
            };
            self.ui.open_app(name);
        }
    }
}
impl Service for UiService {
    fn name(&self) -> &'static str {
        "ui"
    }
    fn poll(&mut self, now: u64, _bus: &mut dyn EventBus) {
        if crate::graphics::console_visible() {
            return;
        }
        if self.dirty || now >= self.next_clock {
            self.render(now)
        }
    }
    fn on_event(&mut self, event: &Event, bus: &mut dyn EventBus) {
        let now = crate::hal::now_ns();
        self.ui.on_event(event, now);
        match event {
            Event::Key { .. } => self.on_key(event, bus),
            Event::Pointer { dx, dy, buttons } => {
                if let Some((w, h)) = crate::graphics::size() {
                    self.pointer.0 = self
                        .pointer
                        .0
                        .saturating_add_signed(*dx as isize)
                        .min(w.saturating_sub(1));
                    self.pointer.1 = self
                        .pointer
                        .1
                        .saturating_add_signed(*dy as isize)
                        .min(h.saturating_sub(1));
                    if buttons & 1 != 0 && self.buttons & 1 == 0 {
                        let cx = (self.pointer.0.saturating_sub(self.origin.0) / (8 * self.scale))
                            as i32;
                        let cy = (self.pointer.1.saturating_sub(self.origin.1) / (16 * self.scale))
                            as i32;
                        if let Some(ans) = self.ui.confirm_answer_at(
                            cx,
                            cy,
                            (w / (8 * self.scale)) as i32,
                            (h / (16 * self.scale)) as i32,
                        ) {
                            bus.publish(ans)
                        } else {
                            self.click_help()
                        }
                    }
                    self.buttons = *buttons
                }
                self.dirty = true
            }
            Event::PointerAbs { x, y, buttons } => {
                if let Some((w, h)) = crate::graphics::size() {
                    // virtio-tablet reports 0..=32767 on both axes.
                    self.pointer = (
                        (*x as usize * w / 32767).min(w.saturating_sub(1)),
                        (*y as usize * h / 32767).min(h.saturating_sub(1)),
                    );
                    if buttons & 1 != 0 && self.buttons & 1 == 0 {
                        let cx = (self.pointer.0.saturating_sub(self.origin.0) / (8 * self.scale))
                            as i32;
                        let cy = (self.pointer.1.saturating_sub(self.origin.1) / (16 * self.scale))
                            as i32;
                        if let Some(ans) = self.ui.confirm_answer_at(
                            cx,
                            cy,
                            (w / (8 * self.scale)) as i32,
                            (h / (16 * self.scale)) as i32,
                        ) {
                            bus.publish(ans)
                        } else {
                            self.click_help()
                        }
                    }
                    self.buttons = *buttons
                }
                self.dirty = true
            }
            _ => self.dirty = true,
        }
        // SAFETY: see `screen_description`.
        unsafe {
            *core::ptr::addr_of_mut!(SCREEN_DESCRIPTION) = Some(self.ui.screen_description());
        }
    }
}
