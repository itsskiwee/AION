//! Pixel desktop service: owns the WM and bridges kernel events/framebuffer.
use aion_abi::{Event, EventBus, Service, UiCommand};
use aion_gui::{AppInfo, Host, Surface, WindowInfo};
use aion_wm::{Desktop, MouseInput};
use alloc::{boxed::Box, vec::Vec};
use core::fmt::Write;

pub fn create() -> Option<Box<dyn Service>> {
    Some(Box::new(DesktopService::new()))
}

struct DesktopService {
    desktop: Desktop,
    pointer: (i32, i32),
    buttons: u8,
    dirty: bool,
    last_tick: u64,
    surface: Surface,
}
impl DesktopService {
    fn new() -> Self {
        crate::graphics::set_console_visible(false);
        let mut apps: Vec<AppInfo> = Vec::new();
        apps.extend(aion_apps_tools::apps());
        apps.extend(aion_browser::apps());
        apps.extend(aion_apps_files::apps());
        apps.extend(aion_apps_system::apps());
        let (w, h) = crate::graphics::size().unwrap_or((1024, 768));
        let desktop = Desktop::new(w as i32, h as i32, apps);
        let _ = writeln!(
            crate::SerialWriter,
            "AION: DESKTOP_READY {}x{} apps={}",
            w,
            h,
            desktop.apps.len()
        );
        Self {
            desktop,
            pointer: (w as i32 / 2, h as i32 / 2),
            buttons: 0,
            dirty: true,
            last_tick: 0,
            surface: Surface::new(w as i32, h as i32),
        }
    }
    fn host(&self) -> crate::desktop::KernelHost {
        let mut host = crate::desktop::KernelHost::default();
        host.windows = self
            .desktop
            .windows
            .iter()
            .map(|w| WindowInfo {
                id: w.id,
                app_id: w.app.id(),
                title: w.app.title(),
            })
            .collect();
        host
    }
    fn requests(&mut self, host: crate::desktop::KernelHost) {
        for id in host.close_windows {
            self.desktop.close(id);
        }
        if host.close_self {
            if let Some(id) = self.desktop.focused {
                self.desktop.close(id);
            }
        }
        for app in host.open_requests {
            self.desktop.open(&app);
        }
    }
    fn draw(&mut self) {
        let host = self.host();
        if let Some(value) = host.setting("desktop.color") {
            let value = value.strip_prefix('#').unwrap_or(&value);
            if value.len() == 6 {
                if let Ok(rgb) = u32::from_str_radix(value, 16) {
                    self.desktop.set_background(rgb);
                }
            }
        }
        let info = host.system_info();
        let voiceos = host
            .setting("voiceos.status")
            .unwrap_or_else(|| "NO LINK".into());
        self.desktop.set_status_text(&alloc::format!(
            "NET {}  VOICEOS {}  {:02}:{:02}",
            info.network,
            voiceos,
            info.clock.0,
            info.clock.1
        ));
        let Some(bb) = crate::graphics::back_buffer() else {
            return;
        };
        let damage = self.desktop.render(&mut self.surface);
        let mut flushes = Vec::new();
        for r in damage {
            let x0 = r.x.max(0) as usize;
            let y0 = r.y.max(0) as usize;
            let x1 = (r.x + r.w).max(0).min(self.surface.w) as usize;
            let y1 = (r.y + r.h).max(0).min(self.surface.h) as usize;
            for y in y0..y1 {
                let source = y * self.surface.w as usize + x0;
                let source_end = y * self.surface.w as usize + x1;
                let target = y * bb.stride + x0;
                let target_end = y * bb.stride + x1;
                if source_end <= self.surface.pixels.len()
                    && target_end <= bb.pixels.len()
                    && source <= source_end
                    && target <= target_end
                {
                    bb.pixels[target..target_end]
                        .copy_from_slice(&self.surface.pixels[source..source_end]);
                }
            }
            flushes.push((x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)));
        }
        drop(bb);
        for (x, y, w, h) in flushes {
            crate::graphics::flush(x, y, w, h);
        }
        self.dirty = false;
    }
    fn input(&mut self, key: Option<(u8, Option<char>, bool, bool)>, now: u64) {
        let mut host = self.host();
        self.desktop.handle_input(
            MouseInput {
                x: self.pointer.0,
                y: self.pointer.1,
                buttons: self.buttons,
            },
            key,
            now,
            &mut host,
        );
        self.requests(host);
        self.dirty = true;
    }
}
impl Service for DesktopService {
    fn name(&self) -> &'static str {
        "desktop"
    }
    fn poll(&mut self, now: u64, _bus: &mut dyn EventBus) {
        if crate::graphics::console_visible() {
            return;
        }
        if now.saturating_sub(self.last_tick) >= 100_000_000 {
            self.last_tick = now;
            self.input(None, now);
        }
        if self.dirty {
            self.draw();
        }
    }
    fn on_event(&mut self, event: &Event, _bus: &mut dyn EventBus) {
        let now = crate::hal::now_ns();
        match event {
            Event::Status {
                key: "voiceos",
                value,
            } => {
                crate::desktop::set_voiceos_status(value);
                self.dirty = true;
            }
            Event::Key {
                code,
                pressed,
                extended,
                character,
            } => {
                if *code == aion_abi::keys::F12 && *pressed {
                    let visible = !crate::graphics::console_visible();
                    crate::graphics::set_console_visible(visible);
                    if !visible {
                        self.desktop.invalidate_all();
                        self.dirty = true;
                    }
                    return;
                }
                if crate::graphics::console_visible() {
                    return;
                }
                self.input(
                    Some((*code, character.map(char::from), *pressed, *extended)),
                    now,
                );
            }
            Event::Pointer { dx, dy, buttons } => {
                if crate::graphics::console_visible() {
                    return;
                }
                let (w, h) = crate::graphics::size()
                    .unwrap_or((self.desktop.width as usize, self.desktop.height as usize));
                self.pointer.0 = self.pointer.0.saturating_add(*dx).clamp(0, w as i32 - 1);
                self.pointer.1 = self.pointer.1.saturating_add(*dy).clamp(0, h as i32 - 1);
                self.buttons = *buttons;
                self.input(None, now);
            }
            Event::PointerAbs { x, y, buttons } => {
                if crate::graphics::console_visible() {
                    return;
                }
                let (w, h) = crate::graphics::size()
                    .unwrap_or((self.desktop.width as usize, self.desktop.height as usize));
                self.pointer = (
                    (*x as u64 * w as u64 / 32767).min(w.saturating_sub(1) as u64) as i32,
                    (*y as u64 * h as u64 / 32767).min(h.saturating_sub(1) as u64) as i32,
                );
                self.buttons = *buttons;
                self.input(None, now);
            }
            // VoiceOS / palette `open_app` and `close_app` drive desktop windows.
            Event::UiCommand(UiCommand::OpenApp(name)) => {
                let id = match name.as_str() {
                    "notes" => "editor",
                    "monitor" => "taskmgr",
                    "command prompt" | "cmd" | "shell" => "terminal",
                    "home" => return,
                    other => other,
                };
                if self.desktop.open(id).is_some() {
                    self.dirty = true;
                }
            }
            Event::UiCommand(UiCommand::CloseApp) => {
                if let Some(id) = self.desktop.focused {
                    self.desktop.close(id);
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }
}
