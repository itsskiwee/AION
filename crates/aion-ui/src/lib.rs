//! Voice-first AION compositor primitives.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use aion_abi::{Card, Event, ListenState, NetState};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// ARGB software canvas. All coordinates are clipped to the canvas; callers
/// render here and copy dirty regions to the framebuffer without reading it.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub pixels: Vec<u32>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        let stride = width;
        Self {
            width,
            height,
            stride,
            pixels: vec![0xff000000; stride.saturating_mul(height)],
        }
    }
    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }
    fn blend(&mut self, x: i32, y: i32, color: u32, coverage: u8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let i = y as usize * self.stride + x as usize;
        let a = ((color >> 24) * coverage as u32 + 127) / 255;
        if a == 255 {
            self.pixels[i] = color;
            return;
        }
        let old = self.pixels[i];
        let inv = 255 - a;
        let channel = |shift| {
            ((((color >> shift) & 255u32) * a + ((old >> shift) & 255u32) * inv + 127u32) / 255u32)
                & 255u32
        };
        self.pixels[i] = 0xff000000u32 | channel(16) << 16 | channel(8) << 8 | channel(0);
    }
    pub fn fill_rect(&mut self, r: Rect, color: u32) {
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = (r.x.saturating_add(r.w)).min(self.width as i32);
        let y1 = (r.y.saturating_add(r.h)).min(self.height as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, color, 255);
            }
        }
    }
    pub fn rounded_rect(&mut self, r: Rect, radius: i32, color: u32) {
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        let rad = radius.max(0).min(r.w.min(r.h) / 2);
        for y in r.y.max(0)..r.y.saturating_add(r.h).min(self.height as i32) {
            for x in r.x.max(0)..r.x.saturating_add(r.w).min(self.width as i32) {
                let cx = if x < r.x + rad {
                    r.x + rad
                } else if x >= r.x + r.w - rad {
                    r.x + r.w - rad - 1
                } else {
                    x
                };
                let cy = if y < r.y + rad {
                    r.y + rad
                } else if y >= r.y + r.h - rad {
                    r.y + r.h - rad - 1
                } else {
                    y
                };
                let dx = x - cx;
                let dy = y - cy;
                let d2 = dx * dx + dy * dy;
                let rr = rad * rad;
                if d2 <= rr {
                    self.blend(x, y, color, 255);
                } else if d2 <= rr + 2 * rad {
                    self.blend(
                        x,
                        y,
                        color,
                        255u8.saturating_sub(((d2 - rr) * 255 / (2 * rad).max(1)) as u8),
                    );
                }
            }
        }
    }
    pub fn circle(&mut self, cx: i32, cy: i32, radius: i32, color: u32) {
        let r2 = radius * radius;
        for y in (cy - radius).max(0)..(cy + radius + 1).min(self.height as i32) {
            for x in (cx - radius).max(0)..(cx + radius + 1).min(self.width as i32) {
                let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d <= r2 {
                    self.blend(x, y, color, 255);
                } else if d <= r2 + radius * 2 {
                    self.blend(
                        x,
                        y,
                        color,
                        (255 - (d - r2) * 255 / (2 * radius).max(1)) as u8,
                    );
                }
            }
        }
    }
    pub fn radial_glow(&mut self, cx: i32, cy: i32, radius: i32, rgb: u32, strength: u8) {
        let r2 = radius.max(1) * radius.max(1);
        for y in (cy - radius).max(0)..(cy + radius + 1).min(self.height as i32) {
            for x in (cx - radius).max(0)..(cx + radius + 1).min(self.width as i32) {
                let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d < r2 {
                    let a = (strength as i32 * (r2 - d) / r2) as u8;
                    self.blend(x, y, (u32::from(a) << 24) | (rgb & 0xffffff), 255);
                }
            }
        }
    }
    pub fn blit(&mut self, x: i32, y: i32, w: usize, h: usize, src: &[u32], src_stride: usize) {
        for sy in 0..h {
            for sx in 0..w {
                let si = sy * src_stride + sx;
                if si < src.len() {
                    self.blend(x + sx as i32, y + sy as i32, src[si], 255);
                }
            }
        }
    }
    pub fn text(&mut self, x: i32, baseline: i32, text: &str, size: u8, color: u32) {
        let atlas: &[u8] = match size {
            0..=17 => include_bytes!(concat!(env!("OUT_DIR"), "/atlas-15.bin")),
            18..=23 => include_bytes!(concat!(env!("OUT_DIR"), "/atlas-20.bin")),
            24..=40 => include_bytes!(concat!(env!("OUT_DIR"), "/atlas-28.bin")),
            _ => include_bytes!(concat!(env!("OUT_DIR"), "/atlas-56.bin")),
        };
        let mut x = x;
        for ch in text.bytes() {
            let mut off = 0usize;
            while off + 7 <= atlas.len() {
                let c = atlas[off];
                let w = atlas[off + 1] as usize;
                let h = atlas[off + 2] as usize;
                let ymin = atlas[off + 4] as i8 as i32;
                let advance = u16::from_le_bytes([atlas[off + 5], atlas[off + 6]]) as i32;
                let start = off + 7;
                let end = start.saturating_add(w * h);
                if end > atlas.len() {
                    break;
                }
                if c == ch {
                    for gy in 0..h {
                        for gx in 0..w {
                            self.blend(
                                x + gx as i32,
                                baseline - ymin - h as i32 + gy as i32,
                                color,
                                atlas[start + gy * w + gx],
                            );
                        }
                    }
                    x += advance;
                    break;
                }
                off = end;
            }
        }
    }
    /// Draw a line clipped to `max_width`, replacing its tail with an ellipsis.
    pub fn text_ellipsis(
        &mut self,
        x: i32,
        baseline: i32,
        text: &str,
        max_width: i32,
        size: u8,
        color: u32,
    ) {
        let limit = (max_width.max(0) as usize) / (size.max(1) as usize * 3 / 5).max(1);
        if text.len() <= limit {
            self.text(x, baseline, text, size, color);
            return;
        }
        let keep = limit.saturating_sub(1).min(text.len());
        let mut end = keep;
        while !text.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        let mut label = alloc::string::String::from(&text[..end]);
        label.push('…');
        self.text(x, baseline, &label, size, color);
    }
    /// Word-wraps text into the supplied pixel width and returns the next baseline.
    pub fn text_wrapped(
        &mut self,
        x: i32,
        baseline: i32,
        text: &str,
        max_width: i32,
        size: u8,
        color: u32,
    ) -> i32 {
        let capacity = (max_width.max(1) as usize) / (size.max(1) as usize * 3 / 5).max(1);
        let mut y = baseline;
        let mut line = alloc::string::String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && line.len() + 1 + word.len() > capacity {
                self.text(x, y, &line, size, color);
                line.clear();
                y += size as i32 + 6;
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            self.text(x, y, &line, size, color);
        }
        y + size as i32 + 6
    }
}

#[derive(Clone)]
struct UiCard {
    card: Card,
    born_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Notes,
    Files,
    Monitor,
    Clock,
    Settings,
}

pub struct Ui {
    pub listen: ListenState,
    pub net: NetState,
    pub mic_level: u8,
    transcript: Option<(alloc::string::String, bool, u64)>,
    cards: Vec<UiCard>,
    toast: Option<(alloc::string::String, alloc::string::String, u64)>,
    app: Option<App>,
    pub nic: alloc::string::String,
    pub mac: alloc::string::String,
    pub voiceos: alloc::string::String,
    pub mode: alloc::string::String,
    pub audio: alloc::string::String,
    pub last_tool: alloc::string::String,
    pub stt: alloc::string::String,
    pub memory: alloc::string::String,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub volume: u8,
    pub pointer: (i32, i32),
    palette: Option<alloc::string::String>,
    notes: alloc::string::String,
    files: alloc::string::String,
    scroll_rows: i32,
}

fn parse_metric(body: &str, prefix: &str) -> Option<u64> {
    body.split_whitespace()
        .find_map(|part| part.strip_prefix(prefix)?.parse().ok())
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            listen: ListenState::Idle,
            net: NetState::Offline,
            mic_level: 0,
            transcript: None,
            cards: Vec::new(),
            toast: None,
            app: None,
            nic: alloc::string::String::from("NIC --"),
            mac: alloc::string::String::from("MAC --"),
            voiceos: alloc::string::String::from("VoiceOS: waiting"),
            mode: alloc::string::String::from("Offline"),
            audio: alloc::string::String::from("Audio: unavailable"),
            last_tool: alloc::string::String::from("No tool calls yet"),
            stt: alloc::string::String::from("STT: unavailable"),
            memory: alloc::string::String::from("Memory: --"),
            rx_bytes: None,
            tx_bytes: None,
            volume: 70,
            pointer: (20, 20),
            palette: None,
            notes: alloc::string::String::new(),
            files: alloc::string::String::from("No directory loaded"),
            scroll_rows: 0,
        }
    }
}
impl Ui {
    pub fn open_app(&mut self, name: &str) -> bool {
        self.app = match name {
            "notes" => Some(App::Notes),
            "files" => Some(App::Files),
            "monitor" => Some(App::Monitor),
            "clock" => Some(App::Clock),
            "settings" => Some(App::Settings),
            _ => return false,
        };
        self.scroll_rows = 0;
        true
    }
    pub fn close_app(&mut self) {
        self.app = None;
        self.scroll_rows = 0;
    }
    pub fn current_app(&self) -> Option<App> {
        self.app
    }
    pub fn palette(&self) -> Option<&str> {
        self.palette.as_deref()
    }
    pub fn set_palette(&mut self, value: Option<alloc::string::String>) {
        self.palette = value;
    }
    pub fn append_palette(&mut self, ch: char) {
        if let Some(value) = &mut self.palette {
            value.push(ch);
        }
    }
    pub fn set_volume(&mut self, value: u8) {
        self.volume = value.min(100);
    }
    pub fn add_note(&mut self, value: &str) {
        if !self.notes.is_empty() {
            self.notes.push('\n');
        }
        self.notes.push_str(value);
    }
    pub fn set_files(&mut self, entries: &[(alloc::string::String, usize)]) {
        self.files.clear();
        if entries.is_empty() {
            self.files.push_str("Directory is empty");
            return;
        }
        for (name, size) in entries {
            use core::fmt::Write;
            let _ = writeln!(self.files, "{name:<16} {size:>8} bytes");
        }
    }
    pub fn scroll(&mut self, rows: i32) {
        self.scroll_rows = self.scroll_rows.saturating_add(rows).clamp(-100, 100);
    }
    pub fn confirm_answer_at(&self, x: i32, y: i32, width: i32, height: i32) -> Option<Event> {
        let card = self.cards.last()?;
        let Card::Confirm { call_id, .. } = &card.card else {
            return None;
        };
        let left = width - 430 + 24;
        let top = height / 2 + 32;
        if (top..top + 48).contains(&y) && (left..left + 145).contains(&x) {
            Some(Event::ConfirmAnswer {
                call_id: *call_id,
                yes: true,
            })
        } else if (top..top + 48).contains(&y) && (left + 166..left + 311).contains(&x) {
            Some(Event::ConfirmAnswer {
                call_id: *call_id,
                yes: false,
            })
        } else {
            None
        }
    }
    pub fn confirm_answer_for_key(&self, key: u8) -> Option<Event> {
        let card = self.cards.last()?;
        let Card::Confirm { call_id, .. } = &card.card else {
            return None;
        };
        match key.to_ascii_lowercase() {
            b'y' => Some(Event::ConfirmAnswer {
                call_id: *call_id,
                yes: true,
            }),
            b'n' => Some(Event::ConfirmAnswer {
                call_id: *call_id,
                yes: false,
            }),
            _ => None,
        }
    }
    pub fn animating(&self, now_ns: u64) -> bool {
        self.cards
            .last()
            .is_some_and(|card| now_ns.saturating_sub(card.born_ns) < 240_000_000)
    }
    pub fn screen_description(&self) -> alloc::string::String {
        use alloc::format;
        let mode = match self.listen {
            ListenState::Idle => "idle",
            ListenState::Listening => "listening",
            ListenState::Thinking => "thinking",
            ListenState::Speaking => "speaking",
        };
        if let Some(app) = self.app {
            let name = match app {
                App::Notes => "Notes",
                App::Files => "Files",
                App::Monitor => "Monitor",
                App::Clock => "Clock",
                App::Settings => "Settings",
            };
            return format!(
                "{name} app open; voice state {mode}; mode {}; VoiceOS {}; last tool {}",
                self.mode, self.voiceos, self.last_tool
            );
        }
        format!(
            "AION home; voice state {mode}; network {}; mode {}; VoiceOS {}; last tool {}",
            if matches!(self.net, NetState::Online { .. }) {
                "online"
            } else {
                "offline"
            },
            self.mode,
            self.voiceos,
            self.last_tool
        )
    }
    pub fn on_event(&mut self, event: &Event, now_ns: u64) {
        match event {
            Event::Listening(s) => self.listen = *s,
            Event::MicLevel(level) => self.mic_level = (*level).min(100),
            Event::Net(state) => self.net = *state,
            Event::Status { key, value } => match *key {
                "voiceos" => self.voiceos = alloc::format!("VoiceOS: {value}"),
                "mode" => self.mode = value.clone(),
                "agent" => self.last_tool = value.clone(),
                _ => {}
            },
            Event::Transcript { text, is_final } => {
                self.transcript = Some((text.clone(), *is_final, now_ns))
            }
            Event::ToolFinished { result, .. } => {
                self.last_tool = alloc::format!("{}: {}", self.last_tool, result.text);
                if let Some(card) = &result.card {
                    self.cards.push(UiCard {
                        card: card.clone(),
                        born_ns: now_ns,
                    });
                    if self.cards.len() > 4 {
                        self.cards.remove(0);
                    }
                } else if let Some(UiCard {
                    card: Card::Text { title, body },
                    born_ns,
                }) = self.cards.last_mut()
                {
                    if title == "TOOL RUNNING" {
                        *title = alloc::string::String::from("TOOL COMPLETE");
                        *body = result.text.clone();
                        *born_ns = now_ns;
                    }
                }
            }
            Event::ConfirmAnswer { call_id, .. } => {
                self.cards.retain(|entry| {
                    !matches!(entry.card, Card::Confirm { call_id: id, .. } if id == *call_id)
                });
            }
            Event::Notify { title, body } => {
                if title.contains("COUNTERS") {
                    self.rx_bytes = parse_metric(body, "RX=");
                    self.tx_bytes = parse_metric(body, "TX=");
                } else if title.contains("NIC") || title.contains("NET") {
                    self.nic = title.clone();
                    self.mac = body.clone();
                } else if title.contains("VOICEOS") || title.contains("MCP") {
                    self.voiceos = alloc::format!("{}: {}", title, body);
                } else if title.contains("AUDIO") || title.contains("MIC") {
                    self.audio = alloc::format!("{}: {}", title, body);
                } else if title.contains("STT") {
                    self.stt = alloc::format!("{}: {}", title, body);
                } else if title.contains("MEM") {
                    self.memory = alloc::format!("{}: {}", title, body);
                }
                self.toast = Some((title.clone(), body.clone(), now_ns))
            }
            Event::ToolStarted(call) => {
                self.last_tool = alloc::format!("Running {}", call.name);
                if call.name == "take_note"
                    && let Ok(aion_abi::json::Value::Object(fields)) =
                        aion_abi::json::parse(&call.args_json)
                    && let Some((_, aion_abi::json::Value::String(note))) =
                        fields.iter().find(|(name, _)| name == "text")
                {
                    self.add_note(note);
                }
                self.cards.push(UiCard {
                    card: Card::Text {
                        title: alloc::string::String::from("TOOL RUNNING"),
                        body: call.name.clone(),
                    },
                    born_ns: now_ns,
                });
                if self.cards.len() > 4 {
                    self.cards.remove(0);
                }
            }
            Event::Pointer { dx, dy, .. } => {
                self.pointer.0 = self.pointer.0.saturating_add(*dx);
                self.pointer.1 = self.pointer.1.saturating_add(*dy);
            }
            _ => {}
        }
    }
    /// Draws a complete frame and returns the screen area changed by this UI.
    pub fn render(&self, now_ns: u64, c: &mut Canvas) -> Vec<Rect> {
        let w = c.width as i32;
        let h = c.height as i32;
        c.clear(0xff0b0e18);
        if let Some(app) = self.app {
            let title = match app {
                App::Notes => "NOTES",
                App::Files => "FILES",
                App::Monitor => "MONITOR",
                App::Clock => "CLOCK",
                App::Settings => "SETTINGS",
            };
            c.rounded_rect(
                Rect {
                    x: 40,
                    y: 36,
                    w: w - 80,
                    h: h - 72,
                },
                30,
                0xff121827,
            );
            c.text(86, 112, title, 28, 0xfff4f6fc);
            c.text(
                86,
                160,
                "Say a command or press Escape to return",
                20,
                0xffa6b1c8,
            );
            match app {
                App::Notes => {
                    c.rounded_rect(
                        Rect {
                            x: 86,
                            y: 205,
                            w: w - 172,
                            h: h - 280,
                        },
                        18,
                        0xff0d1320,
                    );
                    c.text_wrapped(
                        112,
                        246 - self.scroll_rows * 24,
                        &self.notes,
                        w - 224,
                        20,
                        0xffdce4f5,
                    );
                }
                App::Monitor => {
                    c.text_ellipsis(86, 235, &self.nic, w - 172, 20, 0xffdce4f5);
                    c.text_ellipsis(86, 278, &self.mac, w - 172, 20, 0xffa6b1c8);
                    c.text_ellipsis(86, 321, &self.voiceos, w - 172, 20, 0xffdce4f5);
                    c.text_ellipsis(86, 364, &self.audio, w - 172, 20, 0xffdce4f5);
                    c.text_ellipsis(86, 407, &self.stt, w - 172, 20, 0xffdce4f5);
                    c.text_ellipsis(86, 450, &self.memory, w - 172, 20, 0xffa6b1c8);
                    let counters = match (self.rx_bytes, self.tx_bytes) {
                        (Some(rx), Some(tx)) => {
                            alloc::format!("Network RX {} / TX {} bytes", rx, tx)
                        }
                        _ => alloc::string::String::from("Network counters unavailable"),
                    };
                    c.text(86, 493, &counters, 20, 0xffa6b1c8);
                    c.text_ellipsis(86, 536, &self.mode, w - 172, 20, 0xffa6b1c8);
                    c.text_ellipsis(86, 579, &self.last_tool, w - 172, 20, 0xffdce4f5);
                }
                App::Settings => {
                    c.text(
                        86,
                        235,
                        &alloc::format!("Speaker volume: {}%", self.volume),
                        22,
                        0xffdce4f5,
                    );
                    c.rounded_rect(
                        Rect {
                            x: 86,
                            y: 265,
                            w: (w - 172).max(1),
                            h: 22,
                        },
                        11,
                        0xff273149,
                    );
                    c.rounded_rect(
                        Rect {
                            x: 86,
                            y: 265,
                            w: (w - 172).max(1) * self.volume as i32 / 100,
                            h: 22,
                        },
                        11,
                        0xff69d8ff,
                    );
                    c.text(86, 330, "Click the slider to set volume", 18, 0xffa6b1c8);
                }
                App::Clock => {
                    let secs = now_ns / 1_000_000_000;
                    c.text(
                        86,
                        270,
                        &alloc::format!(
                            "Uptime {:02}:{:02}:{:02}",
                            secs / 3600,
                            (secs / 60) % 60,
                            secs % 60
                        ),
                        36,
                        0xffdce4f5,
                    );
                }
                App::Files => {
                    c.text_wrapped(
                        86,
                        235 - self.scroll_rows * 24,
                        &self.files,
                        w - 172,
                        20,
                        0xffdce4f5,
                    );
                }
            }
            c.circle(w - 130, h - 130, 52, 0xff344a83);
            return vec![Rect { x: 0, y: 0, w, h }];
        }
        // Subtle ambient color fields establish depth without a blur pass.
        c.radial_glow(w / 2, h / 2, h / 2, 0x17275a, 45);
        let orb = w.min(h) * 22 / 100;
        let (rgb, alpha) = match self.listen {
            ListenState::Idle => (0x7185ff, 75),
            ListenState::Listening => (0x54d9ff, 130),
            ListenState::Thinking => (0xa07bff, 100),
            ListenState::Speaking => (0x67f0c4, 120),
        };
        c.radial_glow(w / 2, h * 42 / 100, orb * 2, rgb, alpha);
        c.circle(w / 2, h * 42 / 100, orb, 0xff171d35);
        c.circle(w / 2, h * 42 / 100, orb * 9 / 10, 0xff26345f);
        c.circle(w / 2, h * 42 / 100, orb * 7 / 10, 0xff425fa7);
        c.circle(w / 2, h * 42 / 100, orb / 2, 0xff91b7ff);
        // status pill and mic meter
        c.rounded_rect(
            Rect {
                x: 32,
                y: 28,
                w: 220,
                h: 48,
            },
            24,
            0xff171d2b,
        );
        let online = matches!(self.net, NetState::Online { .. });
        c.circle(56, 52, 6, if online { 0xff55ddb0 } else { 0xffffb86b });
        let net_label = match self.net {
            NetState::Offline => "OFFLINE",
            NetState::Connecting => "CONNECTING",
            NetState::Online { .. } => "ONLINE",
        };
        c.text(74, 57, net_label, 15, 0xffdce4f5);
        c.fill_rect(
            Rect {
                x: 78,
                y: 47,
                w: 100,
                h: 8,
            },
            if online { 0xff55ddb0 } else { 0xff657087 },
        );
        c.rounded_rect(
            Rect {
                x: w - 210,
                y: 28,
                w: 178,
                h: 48,
            },
            24,
            0xff171d2b,
        );
        c.rounded_rect(
            Rect {
                x: w - 194,
                y: 47,
                w: 140 * self.mic_level as i32 / 100,
                h: 10,
            },
            5,
            0xff69d8ff,
        );
        let state_label = match self.listen {
            ListenState::Idle => "READY",
            ListenState::Listening => "LISTENING",
            ListenState::Thinking => "THINKING",
            ListenState::Speaking => "SPEAKING",
        };
        c.text(
            w / 2 - 36,
            h * 42 / 100 + orb + 34,
            state_label,
            20,
            0xffdce4f5,
        );
        // Large system-health panel, kept on the idle screen for room viewing.
        let px = 40;
        let py = 112;
        let pw = (w / 3).max(300).min(w - 80);
        c.rounded_rect(
            Rect {
                x: px,
                y: py,
                w: pw,
                h: 340,
            },
            22,
            0xe9161e2d,
        );
        c.text(px + 24, py + 42, "SYSTEM HEALTH", 20, 0xfff4f6fc);
        let ip = match self.net {
            NetState::Online { ip } => alloc::format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]),
            NetState::Connecting => alloc::string::String::from("Connecting"),
            NetState::Offline => alloc::string::String::from("Offline"),
        };
        c.text_ellipsis(
            px + 24,
            py + 82,
            &alloc::format!("{}  {}", self.nic, ip),
            pw - 48,
            16,
            0xffdce4f5,
        );
        c.text_ellipsis(px + 24, py + 116, &self.mac, pw - 48, 15, 0xffa6b1c8);
        c.text_ellipsis(px + 24, py + 158, &self.audio, pw - 48, 16, 0xffdce4f5);
        c.text_ellipsis(px + 24, py + 194, &self.voiceos, pw - 48, 16, 0xffdce4f5);
        c.text_ellipsis(px + 24, py + 236, &self.stt, pw - 48, 15, 0xffa6b1c8);
        c.text_ellipsis(px + 24, py + 273, &self.memory, pw - 48, 15, 0xffa6b1c8);
        c.text_ellipsis(px + 24, py + 311, &self.last_tool, pw - 48, 15, 0xffdce4f5);
        if let Some(palette) = &self.palette {
            c.rounded_rect(
                Rect {
                    x: w / 4,
                    y: h / 5,
                    w: w / 2,
                    h: 230,
                },
                20,
                0xf0253046,
            );
            c.text(w / 4 + 24, h / 5 + 40, "COMMAND", 16, 0xff69d8ff);
            c.text_ellipsis(w / 4 + 24, h / 5 + 76, palette, w / 2 - 48, 22, 0xfff4f6fc);
            let mut shown = 0;
            for spec in aion_abi::tools::TOOL_SPECS {
                if palette.is_empty() || spec.name.contains(palette.as_str()) {
                    c.text(
                        w / 4 + 24,
                        h / 5 + 112 + shown * 25,
                        spec.name,
                        15,
                        0xffa6b1c8,
                    );
                    shown += 1;
                    if shown == 4 {
                        break;
                    }
                }
            }
        }
        c.circle(self.pointer.0, self.pointer.1, 7, 0xffffffff);
        if let Some((text, is_final, _)) = &self.transcript {
            c.rounded_rect(
                Rect {
                    x: w / 2 - 300,
                    y: h * 68 / 100,
                    w: 600,
                    h: 70,
                },
                18,
                0xc91b2234,
            );
            c.text_ellipsis(
                w / 2 - 270,
                h * 68 / 100 + 43,
                text,
                540,
                20,
                if *is_final { 0xfff4f6fc } else { 0xffa6afc2 },
            );
        }
        if !self.cards.is_empty() {
            let card = &self.cards[self.cards.len() - 1];
            let age = (now_ns.saturating_sub(card.born_ns) / 1_000_000).min(240) as i32;
            let x = w - 430 + (240 - age);
            c.rounded_rect(
                Rect {
                    x,
                    y: h / 2 - 100,
                    w: 390,
                    h: 200,
                },
                24,
                0xf01b2232,
            );
            let (title, body) = match &card.card {
                Card::Text { title, body } | Card::Confirm { title, body, .. } => {
                    (title.as_str(), body.as_str())
                }
                Card::List { title, items } => (
                    title.as_str(),
                    items.first().map(|s| s.as_str()).unwrap_or(""),
                ),
            };
            c.text(x + 24, h / 2 - 45, title, 20, 0xfff4f6fc);
            c.text(x + 24, h / 2 - 10, body, 15, 0xffc3cadd);
            if let Card::Confirm { .. } = &card.card {
                c.rounded_rect(
                    Rect {
                        x: x + 24,
                        y: h / 2 + 32,
                        w: 145,
                        h: 48,
                    },
                    14,
                    0xff236c61,
                );
                c.rounded_rect(
                    Rect {
                        x: x + 190,
                        y: h / 2 + 32,
                        w: 145,
                        h: 48,
                    },
                    14,
                    0xff56344c,
                );
                c.text(x + 74, h / 2 + 62, "YES", 15, 0xfff4f6fc);
                c.text(x + 241, h / 2 + 62, "NO", 15, 0xfff4f6fc);
            }
        }
        if let Some((title, body, born)) = &self.toast {
            if now_ns.saturating_sub(*born) < 4_000_000_000 {
                let tw = 360;
                let tx = (w - tw) / 2;
                c.rounded_rect(
                    Rect {
                        x: tx,
                        y: 92,
                        w: tw,
                        h: 82,
                    },
                    18,
                    0xf0253046,
                );
                c.text(tx + 18, 122, title, 20, 0xfff4f6fc);
                c.text(tx + 18, 151, body, 15, 0xffc3cadd);
            }
        }
        vec![Rect { x: 0, y: 0, w, h }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for b in data {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(crc & 1)));
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        let start = out.len() - data.len() - 4;
        out.extend_from_slice(&crc32(&out[start..]).to_be_bytes());
    }
    fn png(c: &Canvas) -> Vec<u8> {
        let mut raw = Vec::with_capacity((c.width * 4 + 1) * c.height);
        for y in 0..c.height {
            raw.push(0);
            for x in 0..c.width {
                raw.extend_from_slice(&c.pixels[y * c.stride + x].to_be_bytes());
            }
        }
        let mut z = vec![0x78, 0x01];
        let mut pos = 0;
        while pos < raw.len() {
            let n = (raw.len() - pos).min(65535);
            z.push(if pos + n == raw.len() { 1 } else { 0 });
            z.extend_from_slice(&(n as u16).to_le_bytes());
            z.extend_from_slice(&(!(n as u16)).to_le_bytes());
            z.extend_from_slice(&raw[pos..pos + n]);
            pos += n;
        }
        let mut a = 1u32;
        let mut b = 0u32;
        for x in &raw {
            a = (a + *x as u32) % 65521;
            b = (b + a) % 65521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(c.width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(c.height as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
    fn snapshot(name: &str, ui: &Ui, now: u64) {
        let mut c = Canvas::new(960, 540);
        ui.render(now, &mut c);
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ui-snapshots");
        fs::create_dir_all(&path).expect("snapshot directory");
        fs::write(path.join(format!("{name}.png")), png(&c)).expect("write snapshot");
    }
    #[test]
    fn clips_and_blends() {
        let mut c = Canvas::new(8, 8);
        c.fill_rect(
            Rect {
                x: -3,
                y: -3,
                w: 6,
                h: 6,
            },
            0xffff0000,
        );
        assert_eq!(c.pixels[0], 0xffff0000);
        assert_eq!(c.pixels[7], 0xff000000);
    }
    #[test]
    fn renders_frame() {
        let mut c = Canvas::new(640, 360);
        Ui::default().render(0, &mut c);
        assert_eq!(c.pixels.len(), 640 * 360);
        assert!(c.pixels.iter().any(|p| *p != 0xff0b0e18));
    }
    #[test]
    fn emits_png_snapshots_for_ui_states() {
        snapshot("idle", &Ui::default(), 0);
        let mut listening = Ui::default();
        listening.listen = ListenState::Listening;
        listening.mic_level = 63;
        snapshot("listening", &listening, 1_000_000_000);
        let mut thinking = Ui::default();
        thinking.listen = ListenState::Thinking;
        snapshot("thinking", &thinking, 2_000_000_000);
        let mut card = Ui::default();
        card.cards.push(UiCard {
            card: Card::Confirm {
                title: "Confirm".into(),
                body: "Continue?".into(),
                call_id: 1,
            },
            born_ns: 0,
        });
        snapshot("confirm", &card, 1_000_000_000);
        let mut offline = Ui::default();
        offline.net = NetState::Offline;
        snapshot("offline", &offline, 0);
    }
}
