//! Pixel desktop service: owns the WM and bridges kernel events/framebuffer.
use aion_abi::{Event, EventBus, Service, UiCommand};
use aion_gui::{AppEvent, AppInfo, Host, Surface, WindowInfo};
use aion_wm::{Desktop, MouseInput};
use alloc::{boxed::Box, string::String, vec::Vec};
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
    notice: Option<(String, u64)>,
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
            notice: None,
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
        let now = crate::hal::now_ns();
        if let Some((message, until)) = &self.notice
            && now < *until
        {
            self.desktop.set_status_text(message);
        } else {
            self.notice = None;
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
        }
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
            Event::Notify { title, body } => {
                self.notice = Some((
                    alloc::format!("{}: {}", title, body),
                    now.saturating_add(5_000_000_000),
                ));
                self.dirty = true;
            }
            Event::Listening(aion_abi::ListenState::Listening) => {
                self.notice = Some(("LISTENING".into(), now.saturating_add(5_000_000_000)));
                self.dirty = true;
            }
            Event::ToolFinished { result, .. } => {
                self.notice = Some((result.text.clone(), now.saturating_add(5_000_000_000)));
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
                if name == "home" {
                    return;
                }
                if self.desktop.open(app_id(name)).is_some() {
                    self.dirty = true;
                }
            }
            Event::UiCommand(UiCommand::Calculate(result)) => {
                if self.desktop.open("calculator").is_some() {
                    let mut host = self.host();
                    self.desktop
                        .send_focused_event(AppEvent::SetDisplay(result.clone()), &mut host);
                    self.requests(host);
                    self.dirty = true;
                }
            }
            Event::UiCommand(UiCommand::CloseApp(name)) => {
                // Close the named app's windows, not whatever has focus.
                let ids: Vec<u32> = if name.is_empty() {
                    self.desktop.focused.into_iter().collect()
                } else {
                    let app = app_id(name);
                    self.desktop
                        .windows
                        .iter()
                        .filter(|w| w.app.id() == app)
                        .map(|w| w.id)
                        .collect()
                };
                for id in ids {
                    self.desktop.close(id);
                    self.dirty = true;
                }
            }
            Event::UiCommand(UiCommand::Browse(url)) => {
                let existing = self
                    .desktop
                    .windows
                    .iter()
                    .rev()
                    .find(|w| w.app.id() == "browser")
                    .map(|w| w.id);
                let opened = match existing {
                    Some(id) => {
                        self.desktop.focus(id);
                        true
                    }
                    None => self.desktop.open("browser").is_some(),
                };
                if opened {
                    let mut host = self.host();
                    self.desktop
                        .send_focused_event(AppEvent::Navigate(url.clone()), &mut host);
                    self.requests(host);
                    self.dirty = true;
                }
            }
            Event::UiCommand(UiCommand::Type(text)) => {
                // Replay as key presses so any app (editor, terminal, browser
                // address bar) receives it like typed input.
                let mut host = self.host();
                for ch in text.chars() {
                    let (code, ch) = match ch {
                        '\n' => (aion_abi::keys::ENTER, None),
                        c => (0, Some(c)),
                    };
                    for pressed in [true, false] {
                        self.desktop.send_focused_event(
                            AppEvent::Key {
                                code,
                                ch,
                                pressed,
                                ctrl: false,
                                shift: false,
                                alt: false,
                            },
                            &mut host,
                        );
                    }
                }
                self.requests(host);
                self.dirty = true;
            }
            _ => {}
        }
    }
}

/// Map spoken/tool app names onto desktop app ids.
fn app_id(name: &str) -> &str {
    match name {
        "notes" | "text editor" | "notepad" => "editor",
        "monitor" | "task manager" => "taskmgr",
        "command prompt" | "cmd" | "shell" => "terminal",
        "file manager" | "file explorer" => "files",
        "web browser" | "internet" => "browser",
        other => other,
    }
}
