//! AION Settings, Task Manager, Clock, and About desktop applications.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

use aion_gui::{
    App, AppEvent, AppInfo, Host, Painter, Rect, SystemInfo, WindowInfo, color,
    widgets::{Button, ListView, MessageBox, MessageChoice, Slider, TabBar, WidgetResult},
};
use alloc::{boxed::Box, format, string::String, vec::Vec};

pub fn apps() -> Vec<AppInfo> {
    alloc::vec![
        AppInfo {
            id: "settings",
            name: "Settings",
            create: || Box::new(Settings::new())
        },
        AppInfo {
            id: "taskmgr",
            name: "Task Manager",
            create: || Box::new(TaskManager::new())
        },
        AppInfo {
            id: "clock",
            name: "Clock",
            create: || Box::new(Clock::new())
        },
        AppInfo {
            id: "about",
            name: "About AION",
            create: || Box::new(About::new())
        },
    ]
}

fn text(p: &mut Painter, x: i32, y: i32, s: &str) {
    p.text(x, y, s, color::TEXT);
}
fn button(p: &mut Painter, r: Rect, label: &str) {
    Button::new(r, label).paint(p)
}
fn fmt_bytes(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{} MB", n / (1 << 20))
    } else if n >= 1 << 20 {
        format!("{} KB", n / 1024)
    } else {
        format!("{} B", n)
    }
}
fn fmt_uptime(ns: u64) -> String {
    let s = ns / 1_000_000_000;
    format!(
        "{}d {:02}:{:02}:{:02}",
        s / 86400,
        (s / 3600) % 24,
        (s / 60) % 60,
        s % 60
    )
}
fn event_pos(ev: &AppEvent) -> Option<(i32, i32)> {
    match ev {
        AppEvent::MouseDown { x, y, button: 1 } => Some((*x, *y)),
        _ => None,
    }
}

pub struct Settings {
    tab: usize,
    volume: u8,
    confirm: Option<&'static str>,
    color: usize,
    status: String,
    info: SystemInfo,
    bridge_status: String,
}
impl Settings {
    pub fn new() -> Self {
        Self {
            tab: 0,
            volume: 50,
            confirm: None,
            color: 0,
            status: String::new(),
            info: SystemInfo::default(),
            bridge_status: "Waiting for status".into(),
        }
    }
    fn swatch(i: usize) -> &'static str {
        [
            "008080", "000080", "008000", "800080", "808080", "000000", "FFFFFF", "C0C0C0",
        ][i % 8]
    }
    fn act(&mut self, x: i32, y: i32, h: &mut dyn Host) {
        if let Some(action) = self.confirm {
            let r = Rect::new(100, 100, 300, 110);
            let choice =
                MessageBox::new(r, "Confirm power action?", MessageChoice::YesNo).click(x, y);
            match choice {
                WidgetResult::Yes => {
                    self.confirm = None;
                    h.power(action);
                    self.status = format!("{} requested", action);
                }
                WidgetResult::No => self.confirm = None,
                _ => {}
            }
            return;
        }
        let mut tabs = TabBar::new(
            Rect::new(8, 8, 520, 28),
            &[
                "Display",
                "Sound",
                "Network",
                "Date/Time",
                "VoiceOS",
                "System",
                "Power",
            ],
            self.tab,
        );
        if let WidgetResult::Selected(tab) = tabs.click(x, y) {
            self.tab = tab;
            return;
        }
        match self.tab {
            0 => {
                for i in 0..8 {
                    let sx = 20 + (i % 4) as i32 * 52;
                    let sy = 75 + (i / 4) as i32 * 48;
                    if Rect::new(sx, sy, 36, 30).contains(x, y) {
                        self.color = i;
                        h.set_setting("desktop.color", Self::swatch(i));
                        self.status = format!("Desktop colour {}", Self::swatch(i));
                    }
                }
            }
            1 => {
                if Rect::new(16, 70, 240, 32).contains(x, y) {
                    let v = ((x - 22).clamp(0, 220) * 100 / 220) as u8;
                    self.volume = v;
                    h.set_volume(v);
                }
                if Rect::new(20, 126, 140, 28).contains(x, y) {
                    let (ok, msg) = h.call_tool("speak", "{\"text\":\"AION test chime\"}");
                    self.status = if ok {
                        "Test chime requested".into()
                    } else {
                        msg
                    };
                }
            }
            4 => {
                if Rect::new(20, 132, 220, 30).contains(x, y) {
                    h.train_voice_commands();
                    self.status = "Training started; follow the audio prompts".into();
                }
            }
            6 => {
                if Rect::new(20, 80, 120, 30).contains(x, y) {
                    self.confirm = Some("reboot")
                }
                if Rect::new(160, 80, 120, 30).contains(x, y) {
                    self.confirm = Some("shutdown")
                }
            }
            _ => {}
        }
    }
}
impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}
impl App for Settings {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        "Settings".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (540, 370)
    }
    fn event(&mut self, ev: &AppEvent, h: &mut dyn Host) -> bool {
        if matches!(ev, AppEvent::Tick { .. }) {
            self.info = h.system_info();
            self.volume = self.info.volume;
            self.bridge_status = h
                .setting("voiceos.status")
                .unwrap_or_else(|| "COM2 status unavailable".into());
            if let Some(value) = h.setting("desktop.color")
                && let Some(index) = (0..8).find(|i| Self::swatch(*i) == value)
            {
                self.color = index;
            }
            return true;
        }
        if let Some((x, y)) = event_pos(ev) {
            self.act(x, y, h);
            return true;
        }
        if let AppEvent::MouseMove { x, y, buttons, .. } = ev
            && buttons & 1 != 0
            && self.tab == 1
            && (60..110).contains(y)
        {
            let v = ((x - 22).clamp(0, 220) * 100 / 220) as u8;
            if v != self.volume {
                self.volume = v;
                h.set_volume(v);
                return true;
            }
        }
        false
    }
    fn paint(&mut self, p: &mut Painter, _: bool) {
        p.clear(color::FACE);
        let refs = [
            "Display",
            "Sound",
            "Network",
            "Date/Time",
            "VoiceOS",
            "System",
            "Power",
        ];
        TabBar::new(Rect::new(8, 8, 520, 28), &refs, self.tab).paint(p);
        match self.tab {
            0 => {
                text(p, 20, 48, "Desktop colour:");
                for i in 0..8 {
                    let r = Rect::new(20 + (i % 4) as i32 * 52, 75 + (i / 4) as i32 * 48, 36, 30);
                    p.fill(
                        r,
                        u32::from_str_radix(Self::swatch(i), 16).unwrap_or(color::DESKTOP),
                    );
                    p.rect(
                        r,
                        if i == self.color {
                            color::BLACK
                        } else {
                            color::SHADOW
                        },
                    );
                }
            }
            1 => {
                text(p, 20, 48, &format!("Audio: {}", self.info.audio));
                text(p, 20, 74, &format!("Volume: {}%", self.volume));
                Slider::new(Rect::new(16, 95, 240, 22), self.volume).paint(p);
                button(p, Rect::new(20, 138, 140, 28), "Test chime");
            }
            2 => {
                text(p, 20, 56, &format!("Network: {}", self.info.network));
            }
            3 => text(
                p,
                20,
                58,
                &format!(
                    "Current time: {:02}:{:02}:{:02} (read-only)",
                    self.info.clock.0, self.info.clock.1, self.info.clock.2
                ),
            ),
            4 => {
                text(p, 20, 54, "VoiceOS serial bridge");
                text(p, 20, 78, &format!("Bridge: {}", self.bridge_status));
                text(p, 20, 104, "AION wake word and offline voice commands");
                button(p, Rect::new(20, 132, 220, 30), "Train voice commands");
                text(p, 20, 174, "Say each word when prompted; saved in /DATA.");
            }
            5 => {
                text(p, 20, 48, &format!("CPU: {}", self.info.cpu));
                text(
                    p,
                    20,
                    72,
                    &format!(
                        "Memory: {} total, {} free",
                        fmt_bytes(self.info.mem_total),
                        fmt_bytes(self.info.mem_free)
                    ),
                );
                text(
                    p,
                    20,
                    96,
                    &format!(
                        "Heap: {} / {}",
                        fmt_bytes(self.info.heap_used),
                        fmt_bytes(self.info.heap_total)
                    ),
                );
                text(
                    p,
                    20,
                    120,
                    &format!("Screen: {} x {}", self.info.screen.0, self.info.screen.1),
                );
                text(
                    p,
                    20,
                    144,
                    &format!("PCI devices: {}", self.info.pci_devices),
                );
                text(
                    p,
                    20,
                    168,
                    &format!("Uptime: {}", fmt_uptime(self.info.uptime_ns)),
                );
            }
            _ => {
                text(p, 20, 52, "Power action:");
                button(p, Rect::new(20, 80, 120, 30), "Restart");
                button(p, Rect::new(160, 80, 120, 30), "Shut down");
            }
        }
        if !self.status.is_empty() {
            text(p, 20, 320, &self.status)
        }
        if self.confirm.is_some() {
            MessageBox::new(
                Rect::new(100, 100, 300, 110),
                "Confirm power action?",
                MessageChoice::YesNo,
            )
            .paint(p)
        }
    }
}
pub struct TaskManager {
    tab: usize,
    selected: Option<usize>,
    history: Vec<u64>,
    last_tick: u64,
    windows: Vec<WindowInfo>,
    info: SystemInfo,
    list: ListView,
}
impl TaskManager {
    pub fn new() -> Self {
        Self {
            tab: 0,
            selected: None,
            history: Vec::new(),
            last_tick: 0,
            windows: Vec::new(),
            info: SystemInfo::default(),
            list: {
                let mut list = ListView::new(Rect::new(12, 44, 520, 190), &[360, 140]);
                list.set_headers(&["Application", "ID"]);
                list
            },
        }
    }
    fn click(&mut self, x: i32, y: i32, h: &mut dyn Host) {
        if y < 36 {
            let mut tabs = TabBar::new(
                Rect::new(8, 8, 240, 28),
                &["Applications", "Performance"],
                self.tab,
            );
            if let WidgetResult::Selected(tab) = tabs.click(x, y) {
                self.tab = tab;
            }
            return;
        }
        if self.tab == 0 {
            let result = self.list.click(x, y, h.now_ns() / 1_000_000);
            if let WidgetResult::Selected(i) | WidgetResult::Activated(i) = result {
                self.selected = Some(i);
                return;
            }
            if Rect::new(300, 260, 100, 28).contains(x, y) {
                if let Some(w) = self.selected.and_then(|i| self.windows.get(i)) {
                    h.close_window(w.id);
                    self.selected = None
                }
            } else if Rect::new(408, 260, 100, 28).contains(x, y)
                && let Some(w) = self.selected.and_then(|i| self.windows.get(i))
            {
                h.open_app(w.app_id)
            }
        }
    }
}
impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}
impl App for TaskManager {
    fn id(&self) -> &'static str {
        "taskmgr"
    }
    fn title(&self) -> String {
        "Task Manager".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (560, 390)
    }
    fn event(&mut self, ev: &AppEvent, h: &mut dyn Host) -> bool {
        if let Some((x, y)) = event_pos(ev) {
            self.click(x, y, h);
            return true;
        }
        if let AppEvent::Tick { now_ns } = ev {
            self.windows = h.windows();
            self.info = h.system_info();
            self.list.set_rows(
                self.windows
                    .iter()
                    .map(|w| {
                        alloc::vec![format!("{} ({})", w.title, w.app_id), format!("#{}", w.id)]
                    })
                    .collect(),
            );
            if self.tab == 1 && now_ns.saturating_sub(self.last_tick) >= 1_000_000_000 {
                self.history
                    .push(self.info.mem_total.saturating_sub(self.info.mem_free));
                if self.history.len() > 60 {
                    self.history.remove(0);
                }
                self.last_tick = *now_ns;
            }
            return true;
        }
        if let AppEvent::Wheel(delta) = ev
            && self.tab == 0
        {
            self.list.wheel(*delta);
            return true;
        }
        if let AppEvent::Key {
            code,
            pressed: true,
            ..
        } = ev
            && self.tab == 0
        {
            let r = self.list.key(*code);
            if let WidgetResult::Selected(i) = r {
                self.selected = Some(i);
                return true;
            }
        }
        false
    }
    fn paint(&mut self, p: &mut Painter, _: bool) {
        p.clear(color::FACE);
        TabBar::new(
            Rect::new(8, 8, 240, 28),
            &["Applications", "Performance"],
            self.tab,
        )
        .paint(p);
        if self.tab == 0 {
            self.list.paint(p);
            text(
                p,
                20,
                246,
                &format!("{} open application(s)", self.windows.len()),
            );
            button(p, Rect::new(300, 260, 100, 28), "End Task");
            button(p, Rect::new(408, 260, 100, 28), "Switch To");
        } else {
            text(p, 18, 48, "Memory usage history");
            p.rect(Rect::new(24, 74, 500, 142), color::BLACK);
            if self.history.len() > 1 {
                for i in 1..self.history.len() {
                    let x0 = 26 + (i - 1) as i32 * 496 / 59;
                    let x1 = 26 + i as i32 * 496 / 59;
                    let max = self.history.iter().copied().max().unwrap_or(1).max(1);
                    let y0 = 212 - (self.history[i - 1] * 128 / max) as i32;
                    let y1 = 212 - (self.history[i] * 128 / max) as i32;
                    p.line(x0, y0, x1, y1, color::TITLE);
                }
            }
            text(
                p,
                24,
                234,
                &format!(
                    "Memory used: {}    Free: {}",
                    fmt_bytes(self.info.mem_total.saturating_sub(self.info.mem_free)),
                    fmt_bytes(self.info.mem_free)
                ),
            );
            let total = self.info.mem_total.max(1);
            let used = self
                .info
                .mem_total
                .saturating_sub(self.info.mem_free)
                .min(total);
            p.fill(Rect::new(24, 282, 300, 16), color::WHITE);
            p.bevel(Rect::new(24, 282, 300, 16), false);
            p.fill(
                Rect::new(26, 284, (296 * used / total) as i32, 12),
                color::TITLE,
            );
            p.fill(Rect::new(24, 304, 300, 16), color::WHITE);
            p.bevel(Rect::new(24, 304, 300, 16), false);
            p.fill(
                Rect::new(
                    26,
                    306,
                    (296 * self.info.mem_free.min(total) / total) as i32,
                    12,
                ),
                color::DESKTOP,
            );
            let heap_total = self.info.heap_total.max(1);
            p.fill(Rect::new(24, 326, 300, 16), color::WHITE);
            p.bevel(Rect::new(24, 326, 300, 16), false);
            p.fill(
                Rect::new(
                    26,
                    328,
                    (296 * self.info.heap_used.min(heap_total) / heap_total) as i32,
                    12,
                ),
                color::DARK,
            );
            text(
                p,
                24,
                258,
                &format!(
                    "Heap: {} / {}    Uptime: {}",
                    fmt_bytes(self.info.heap_used),
                    fmt_bytes(self.info.heap_total),
                    fmt_uptime(self.info.uptime_ns)
                ),
            );
            text(p, 340, 282, &format!("{} / 60 samples", self.history.len()));
        }
    }
}
pub struct Clock {
    time: (u8, u8, u8),
}
impl Clock {
    pub fn new() -> Self {
        Self { time: (12, 0, 0) }
    }
}
impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}
impl App for Clock {
    fn id(&self) -> &'static str {
        "clock"
    }
    fn title(&self) -> String {
        "Clock".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (300, 300)
    }
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool {
        if matches!(ev, AppEvent::Tick { .. }) {
            let time = host.system_info().clock;
            if time != self.time {
                self.time = time;
                return true;
            }
        }
        false
    }
    fn paint(&mut self, p: &mut Painter, _: bool) {
        p.clear(color::FACE);
        let (cx, cy) = (150, 135);
        for i in 0..60 {
            let (sx, sy) = clock_xy(i, 95);
            let (ex, ey) = clock_xy(i, if i % 5 == 0 { 84 } else { 90 });
            p.line(cx + sx, cy + sy, cx + ex, cy + ey, color::BLACK)
        }
        let (h, m, s) = self.time;
        let (hx, hy) = clock_xy(((h % 12) * 5 + m / 12) as usize, 48);
        let (mx, my) = clock_xy(m as usize, 68);
        let (sx, sy) = clock_xy(s as usize, 78);
        p.line(cx, cy, cx + hx, cy + hy, color::BLACK);
        p.line(cx, cy, cx + mx, cy + my, color::TITLE);
        p.line(cx, cy, cx + sx, cy + sy, color::ERROR);
        text(p, 108, 246, &format!("{:02}:{:02}:{:02}", h, m, s));
        text(p, 105, 270, "Date unavailable");
    }
}
fn clock_xy(i: usize, r: i32) -> (i32, i32) {
    const X: [i32; 60] = [
        0, 10, 21, 31, 41, 50, 59, 67, 74, 81, 87, 91, 95, 98, 99, 100, 99, 98, 95, 91, 87, 81, 74,
        67, 59, 50, 41, 31, 21, 10, 0, -10, -21, -31, -41, -50, -59, -67, -74, -81, -87, -91, -95,
        -98, -99, -100, -99, -98, -95, -91, -87, -81, -74, -67, -59, -50, -41, -31, -21, -10,
    ];
    const Y: [i32; 60] = [
        -100, -99, -98, -95, -91, -87, -81, -74, -67, -59, -50, -41, -31, -21, -10, 0, 10, 21, 31,
        41, 50, 59, 67, 74, 81, 87, 91, 95, 98, 99, 100, 99, 98, 95, 91, 87, 81, 74, 67, 59, 50,
        41, 31, 21, 10, 0, -10, -21, -31, -41, -50, -59, -67, -74, -81, -87, -91, -95, -98, -99,
    ];
    let i = i % 60;
    (X[i] * r / 100, Y[i] * r / 100)
}

pub struct About {
    info: SystemInfo,
}
impl About {
    pub fn new() -> Self {
        Self {
            info: SystemInfo::default(),
        }
    }
}
impl Default for About {
    fn default() -> Self {
        Self::new()
    }
}
impl App for About {
    fn id(&self) -> &'static str {
        "about"
    }
    fn title(&self) -> String {
        "About AION".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (420, 260)
    }
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool {
        if matches!(ev, AppEvent::Tick { .. }) {
            self.info = host.system_info();
            return true;
        }
        false
    }
    fn paint(&mut self, p: &mut Painter, _: bool) {
        p.clear(color::FACE);
        p.bevel(Rect::new(14, 14, 392, 232), true);
        p.fill(Rect::new(30, 30, 64, 64), color::TITLE);
        text(p, 43, 52, "A");
        text(p, 112, 28, "AION");
        text(p, 112, 52, "AI-first x86-64 operating system");
        text(p, 30, 112, "Version 0.1.0");
        text(
            p,
            30,
            140,
            "A desktop built for voice, tools and useful work.",
        );
        text(
            p,
            30,
            176,
            &format!(
                "{} | {} x {} | {} PCI devices",
                self.info.cpu, self.info.screen.0, self.info.screen.1, self.info.pci_devices
            ),
        );
        text(
            p,
            30,
            208,
            "Credits: AION contributors and the Rust community.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aion_gui::{MockHost, render_app};
    #[test]
    fn all_apps_render_snapshots() {
        for (mut app, name) in [
            (Box::new(Settings::new()) as Box<dyn App>, "settings"),
            (Box::new(TaskManager::new()), "taskmgr"),
            (Box::new(Clock::new()), "clock"),
            (Box::new(About::new()), "about"),
        ] {
            let mut host = MockHost::default();
            app.event(
                &AppEvent::Tick {
                    now_ns: 1_000_000_000,
                },
                &mut host,
            );
            let s = render_app(app.as_mut(), true);
            std::fs::create_dir_all("../../build/ui-snapshots").ok();
            std::fs::write(
                format!("../../build/ui-snapshots/{name}.png"),
                aion_gui::png::encode(&s),
            )
            .unwrap();
        }
        let mut applications = TaskManager::new();
        applications.windows = alloc::vec![
            WindowInfo {
                id: 1,
                app_id: "settings",
                title: "Settings".into()
            },
            WindowInfo {
                id: 2,
                app_id: "clock",
                title: "Clock".into()
            },
            WindowInfo {
                id: 3,
                app_id: "browser",
                title: "Browser".into()
            },
        ];
        applications.list.set_rows(
            applications
                .windows
                .iter()
                .map(|w| alloc::vec![format!("{} ({})", w.title, w.app_id), format!("#{}", w.id)])
                .collect(),
        );
        let sample = render_app(&mut applications, true);
        std::fs::write(
            "../../build/ui-snapshots/taskmgr.png",
            aion_gui::png::encode(&sample),
        )
        .unwrap();
        let mut performance = TaskManager::new();
        performance.tab = 1;
        let mut host = MockHost::default();
        for tick in 1..=3 {
            performance.event(
                &AppEvent::Tick {
                    now_ns: tick * 1_000_000_000,
                },
                &mut host,
            );
        }
        let surface = render_app(&mut performance, true);
        std::fs::write(
            "../../build/ui-snapshots/taskmgr-performance.png",
            aion_gui::png::encode(&surface),
        )
        .unwrap();
        let mut a = Settings::new();
        let mut h = MockHost::default();
        a.event(
            &AppEvent::MouseDown {
                x: 30,
                y: 82,
                button: 1,
            },
            &mut h,
        );
        assert_eq!(
            h.settings
                .iter()
                .find(|(k, _)| k == "desktop.color")
                .unwrap()
                .1,
            "008080"
        );
        let mut sound = Settings::new();
        sound.event(
            &AppEvent::MouseDown {
                x: 100,
                y: 10,
                button: 1,
            },
            &mut h,
        );
        sound.event(
            &AppEvent::MouseDown {
                x: 30,
                y: 145,
                button: 1,
            },
            &mut h,
        );
        assert!(h.tool_calls.iter().any(|(name, _)| name == "speak"));
    }
}
