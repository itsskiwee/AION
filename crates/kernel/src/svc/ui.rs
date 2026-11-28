//! AION's framebuffer compositor and input routing.

use aion_abi::{Event, EventBus, Service};
use aion_ui::{Canvas, Ui};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use core::fmt::Write;

static mut SCREEN_DESCRIPTION: Option<String> = None;

/// Last UI-owned description, read synchronously by the `get_screen` tool.
pub fn screen_description() -> String {
    // Services run serially on the foreground kernel path; IRQ handlers never access this value.
    unsafe {
        (*core::ptr::addr_of!(SCREEN_DESCRIPTION))
            .as_ref()
            .cloned()
            .unwrap_or_else(|| "AION screen is initializing".into())
    }
}

const ACTIVE_FRAME_NS: u64 = 16_666_667;

pub fn create() -> Option<Box<dyn Service>> {
    Some(Box::new(UiService::new()))
}

struct UiService {
    ui: Ui,
    canvas: Option<Canvas>,
    previous: Vec<u32>,
    next_frame_ns: u64,
    pointer: (i32, i32),
    buttons: u8,
}

impl UiService {
    fn new() -> Self {
        crate::graphics::set_console_visible(false);
        let (width, height) = crate::graphics::size().unwrap_or((1024, 768));
        let _ = writeln!(crate::SerialWriter, "AION: UI_READY {}x{}", width, height);
        Self {
            ui: Ui::default(),
            canvas: None,
            previous: Vec::new(),
            next_frame_ns: 0,
            pointer: (width as i32 / 2, height as i32 / 2),
            buttons: 0,
        }
    }

    fn render(&mut self, now_ns: u64) {
        let Some(target) = crate::graphics::back_buffer() else {
            return;
        };
        if target.width == 0 || target.height == 0 || target.stride < target.width {
            return;
        }
        let len = target.width.saturating_mul(target.height);
        if self
            .canvas
            .as_ref()
            .is_none_or(|c| c.width != target.width || c.height != target.height)
        {
            self.canvas = Some(Canvas::new(target.width, target.height));
            self.previous = vec![0; len];
        }
        let canvas = self.canvas.as_mut().unwrap();
        self.ui.pointer = self.pointer;
        self.ui.render(now_ns, canvas);
        let mut dirty: Option<(usize, usize, usize, usize)> = None;
        for y in 0..target.height {
            for x in 0..target.width {
                let index = y * target.width + x;
                let pixel = canvas.pixels[y * canvas.stride + x] & 0x00ff_ffff;
                if self.previous[index] != pixel {
                    self.previous[index] = pixel;
                    target.pixels[y * target.stride + x] = pixel;
                    dirty = Some(match dirty {
                        Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)),
                        None => (x, y, x + 1, y + 1),
                    });
                }
            }
        }
        if let Some((left, top, right, bottom)) = dirty {
            drop(target);
            crate::graphics::flush(left, top, right - left, bottom - top);
        }
    }

    fn save_screen_description(&self) {
        let description = self.ui.screen_description();
        // Services are single-threaded and IRQ handlers do not touch UI state.
        unsafe {
            let slot = core::ptr::addr_of_mut!(SCREEN_DESCRIPTION);
            drop((*slot).replace(description));
        }
    }

    fn on_key(&mut self, event: &Event, bus: &mut dyn EventBus) {
        let Event::Key {
            code,
            pressed,
            character,
            ..
        } = event
        else {
            return;
        };
        if !pressed {
            return;
        }
        if let Some(answer) = character.and_then(|key| self.ui.confirm_answer_for_key(key)) {
            bus.publish(answer);
            return;
        }
        if *code == 0x58 {
            self.previous.fill(u32::MAX);
            self.next_frame_ns = 0;
            return;
        }
        match *code {
            0x01 => {
                // Escape
                self.ui.close_app();
                self.ui.set_palette(None);
            }
            0x1c => {
                // Enter submits typed command text to the agent bus.
                if let Some(text) = self
                    .ui
                    .palette()
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                {
                    bus.publish(Event::PaletteText(text));
                }
                self.ui.set_palette(None);
            }
            0x0e => {
                if let Some(value) = self.ui.palette().map(String::from) {
                    let mut chars = value.chars().collect::<Vec<_>>();
                    chars.pop();
                    self.ui.set_palette(Some(chars.into_iter().collect()));
                }
            }
            _ => {
                if let Some(ch) = character.filter(|c| c.is_ascii_graphic() || *c == b' ') {
                    if self.ui.palette().is_none() {
                        self.ui.set_palette(Some(String::new()));
                    }
                    self.ui.append_palette(ch as char);
                }
            }
        }
    }
}

impl Service for UiService {
    fn name(&self) -> &'static str {
        "ui"
    }

    fn poll(&mut self, now_ns: u64, _bus: &mut dyn EventBus) {
        self.save_screen_description();
        if crate::graphics::console_visible() {
            return;
        }
        // Render once when dirty, then only while the 240 ms card entrance is moving.
        if self.next_frame_ns == 0 || now_ns >= self.next_frame_ns {
            self.render(now_ns);
            self.next_frame_ns = if self.ui.animating(now_ns) {
                now_ns.saturating_add(ACTIVE_FRAME_NS)
            } else {
                u64::MAX
            };
        }
    }

    fn on_event(&mut self, event: &Event, bus: &mut dyn EventBus) {
        self.ui.on_event(event, crate::hal::now_ns());
        match event {
            Event::Key { .. } => self.on_key(event, bus),
            Event::Pointer { dx, dy, buttons } => {
                let Some((w, h)) = crate::graphics::size() else {
                    return;
                };
                self.pointer.0 = self.pointer.0.saturating_add(*dx).clamp(0, w as i32 - 1);
                self.pointer.1 = self.pointer.1.saturating_add(*dy).clamp(0, h as i32 - 1);
                if buttons & 1 != 0 && self.buttons & 1 == 0 {
                    if let Some(answer) = self.ui.confirm_answer_at(
                        self.pointer.0,
                        self.pointer.1,
                        w as i32,
                        h as i32,
                    ) {
                        bus.publish(answer);
                    }
                    if self.ui.current_app() == Some(aion_ui::App::Settings)
                        && (250..=310).contains(&self.pointer.1)
                    {
                        let volume = (((self.pointer.0 - 86).clamp(0, w as i32 - 172) * 100)
                            / (w as i32 - 172).max(1)) as u8;
                        self.ui.set_volume(volume);
                        crate::svc::audio::set_volume(volume);
                        bus.publish(Event::PaletteText(alloc::format!("volume {volume}")));
                    }
                }
                self.buttons = *buttons;
            }
            Event::UiCommand(command) => match command {
                aion_abi::UiCommand::OpenApp(name) => {
                    self.ui.open_app(name);
                }
                aion_abi::UiCommand::CloseApp => self.ui.close_app(),
                aion_abi::UiCommand::ShowMessage { title, body } => self.ui.on_event(
                    &Event::Notify {
                        title: title.clone(),
                        body: body.clone(),
                    },
                    crate::hal::now_ns(),
                ),
                aion_abi::UiCommand::Scroll(rows) => self.ui.scroll(*rows),
                aion_abi::UiCommand::Type(text) => {
                    if self.ui.palette().is_none() {
                        self.ui.set_palette(Some(String::new()));
                    }
                    for ch in text.chars() {
                        self.ui.append_palette(ch);
                    }
                }
                aion_abi::UiCommand::ShowFiles(entries) => self.ui.set_files(entries),
            },
            Event::ToolStarted(_) | Event::ToolFinished { .. } => {
                self.next_frame_ns = 0;
            }
            _ => {}
        }
        self.save_screen_description();
        self.next_frame_ns = 0;
    }
}
