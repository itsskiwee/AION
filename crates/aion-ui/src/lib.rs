//! Hand-built CP437 text-cell interface for AION.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
use aion_abi::{Card, Event, ListenState, NetState, UiCommand};
use alloc::{format, string::String, vec, vec::Vec};
pub const PALETTE: [u32; 16] = [
    0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xaa5500, 0xaaaaaa, 0x555555,
    0x5555ff, 0x55ff55, 0x55ffff, 0xff5555, 0xff55ff, 0xffff55, 0xffffff,
];
pub const FONT: &[u8; 4096] = include_bytes!("../../kernel/src/font8x16.bin");
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub ch: u8,
    pub fg: u8,
    pub bg: u8,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}
impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); cols.saturating_mul(rows)],
        }
    }
    fn index(&self, x: usize, y: usize) -> Option<usize> {
        (x < self.cols && y < self.rows).then_some(y * self.cols + x)
    }
    pub fn get(&self, x: usize, y: usize) -> Option<Cell> {
        self.index(x, y).map(|i| self.cells[i])
    }
    pub fn put_cp437(&mut self, x: usize, y: usize, ch: u8, fg: u8, bg: u8) {
        if let Some(i) = self.index(x, y) {
            self.cells[i] = Cell {
                ch,
                fg: fg & 15,
                bg: bg & 15,
            };
        }
    }
    pub fn put_str(&mut self, x: usize, y: usize, s: &str, fg: u8, bg: u8) {
        for (i, ch) in s.chars().enumerate() {
            self.put_cp437(
                x.saturating_add(i),
                y,
                if ch.is_ascii() { ch as u8 } else { b'?' },
                fg,
                bg,
            )
        }
    }
    pub fn fill(&mut self, ch: u8, fg: u8, bg: u8) {
        self.cells.fill(Cell {
            ch,
            fg: fg & 15,
            bg: bg & 15,
        })
    }
    pub fn hline(&mut self, x: usize, y: usize, n: usize, ch: u8, fg: u8, bg: u8) {
        for d in 0..n {
            self.put_cp437(x.saturating_add(d), y, ch, fg, bg)
        }
    }
    pub fn vline(&mut self, x: usize, y: usize, n: usize, ch: u8, fg: u8, bg: u8) {
        for d in 0..n {
            self.put_cp437(x, y.saturating_add(d), ch, fg, bg)
        }
    }
    pub fn frame(&mut self, r: Rect, double: bool, title: &str) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let (tl, hr, tr, vr, bl, br) = if double {
            (0xc9, 0xcd, 0xbb, 0xba, 0xc8, 0xbc)
        } else {
            (0xda, 0xc4, 0xbf, 0xb3, 0xc0, 0xd9)
        };
        let (fg, bg) = self.get(r.x, r.y).map_or((15, 0), |c| (c.fg, c.bg));
        self.put_cp437(r.x, r.y, tl, fg, bg);
        self.put_cp437(r.x + r.w - 1, r.y, tr, fg, bg);
        self.put_cp437(r.x, r.y + r.h - 1, bl, fg, bg);
        self.put_cp437(r.x + r.w - 1, r.y + r.h - 1, br, fg, bg);
        self.hline(r.x + 1, r.y, r.w - 2, hr, fg, bg);
        self.hline(r.x + 1, r.y + r.h - 1, r.w - 2, hr, fg, bg);
        self.vline(r.x, r.y + 1, r.h - 2, vr, fg, bg);
        self.vline(r.x + r.w - 1, r.y + 1, r.h - 2, vr, fg, bg);
        if !title.is_empty() && r.w > 4 {
            self.put_str(r.x + 2, r.y, &format!(" {} ", title), fg, bg)
        }
    }
    pub fn meter(&mut self, x: usize, y: usize, w: usize, value: u8, fg: u8, bg: u8) {
        let units = (value.min(100) as usize)
            .saturating_mul(w)
            .saturating_mul(4);
        let full = units / 400;
        let rem = ((units % 400) + 50) / 100;
        for i in 0..w {
            let q = if i < full {
                4
            } else if i == full {
                rem.min(4)
            } else {
                0
            };
            self.put_cp437(
                x + i,
                y,
                match q {
                    0 => 0xb0,
                    1 => 0xb0,
                    2 => 0xb1,
                    3 => 0xb2,
                    _ => 0xdb,
                },
                fg,
                bg,
            )
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowSpan {
    pub y: usize,
    pub x: usize,
    pub width: usize,
}
pub fn render(
    g: &Grid,
    prev: &mut Grid,
    scale: usize,
    out: &mut [u32],
    stride: usize,
    origin: (usize, usize),
) -> Vec<RowSpan> {
    let s = scale.clamp(1, 2);
    let mut spans = Vec::new();
    if prev.cols != g.cols || prev.rows != g.rows {
        *prev = Grid::new(g.cols, g.rows)
    }
    let height = if stride == 0 { 0 } else { out.len() / stride };
    for y in 0..g.rows {
        let mut x = 0;
        while x < g.cols {
            let idx = y * g.cols + x;
            if g.cells[idx] == prev.cells[idx] {
                x += 1;
                continue;
            }
            let start = x;
            while x < g.cols && g.cells[y * g.cols + x] != prev.cells[y * g.cols + x] {
                let c = g.cells[y * g.cols + x];
                let fg = PALETTE[(c.fg & 15) as usize];
                let bg = PALETTE[(c.bg & 15) as usize];
                let glyph = &FONT[c.ch as usize * 16..c.ch as usize * 16 + 16];
                let ox = origin.0 + x * 8 * s;
                let oy = origin.1 + y * 16 * s;
                for gy in 0..16 {
                    for gx in 0..8 {
                        let color = if glyph[gy] & (0x80 >> gx) != 0 {
                            fg
                        } else {
                            bg
                        };
                        for sy in 0..s {
                            let py = oy + gy * s + sy;
                            if py < height {
                                for sx in 0..s {
                                    let px = ox + gx * s + sx;
                                    if px < stride {
                                        let i = py * stride + px;
                                        if i < out.len() {
                                            out[i] = color
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                prev.cells[y * g.cols + x] = c;
                x += 1
            }
            spans.push(RowSpan {
                y,
                x: start,
                width: x - start,
            })
        }
    }
    spans
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Home,
    Notes,
    Files,
    Monitor,
    Settings,
    Help,
}
#[derive(Clone)]
struct Activity {
    first: String,
    second: String,
}
#[derive(Clone)]
struct Confirm {
    call_id: u64,
    question: String,
}
pub struct Ui {
    pub listen: ListenState,
    pub net: NetState,
    pub mic_level: u8,
    pub volume: u8,
    pub pointer: (usize, usize),
    pub uptime: u64,
    pub memory: String,
    pub nic: String,
    pub voiceos: String,
    pub audio: String,
    pub stt: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub pci_count: u32,
    pub notes: Vec<String>,
    pub files: Vec<String>,
    pub templates: u32,
    pub mode: String,
    pub palette: String,
    pub transcript: String,
    pub app: App,
    activity: Vec<Activity>,
    toast: Option<(String, u64)>,
    confirm: Option<Confirm>,
}
impl Default for Ui {
    fn default() -> Self {
        Self {
            listen: ListenState::Idle,
            net: NetState::Offline,
            mic_level: 0,
            volume: 50,
            pointer: (64, 24),
            uptime: 0,
            memory: "--".into(),
            nic: "--".into(),
            voiceos: "COM2 OK".into(),
            audio: "--".into(),
            stt: "--".into(),
            rx_bytes: 0,
            tx_bytes: 0,
            pci_count: 0,
            notes: Vec::new(),
            files: Vec::new(),
            templates: 0,
            mode: "Offline".into(),
            palette: String::new(),
            transcript: String::new(),
            app: App::Home,
            activity: Vec::new(),
            toast: None,
            confirm: None,
        }
    }
}
impl Ui {
    pub fn open_app(&mut self, n: &str) -> bool {
        self.app = match n {
            "notes" => App::Notes,
            "files" => App::Files,
            "clock" | "monitor" => App::Monitor,
            "settings" => App::Settings,
            "help" => App::Help,
            "home" => App::Home,
            _ => return false,
        };
        true
    }
    pub fn handle_command(&mut self, c: &UiCommand) {
        match c {
            UiCommand::OpenApp(n) => {
                self.open_app(n);
            }
            UiCommand::Calculate(_) => {}
            UiCommand::CloseApp(_) => self.app = App::Home,
            UiCommand::Browse(_) => {}
            UiCommand::ShowFiles(entries) => {
                self.files = entries
                    .iter()
                    .map(|(name, size)| format!("{:<16} {:>9}", name, size))
                    .collect();
                if self.files.is_empty() {
                    self.files.push("(empty)".into());
                }
                self.app = App::Files;
            }
            UiCommand::ShowMessage { title, body } => {
                self.log(title.clone(), body.clone());
                self.toast = Some((format!("{}: {}", title, body), self.uptime));
            }
            UiCommand::Type(text) => self.palette.push_str(text),
            UiCommand::Scroll(_) => {}
        }
    }
    pub fn close_app(&mut self) {
        self.app = App::Home
    }
    pub fn current_app(&self) -> App {
        self.app
    }
    pub fn palette(&self) -> Option<&str> {
        Some(&self.palette)
    }
    pub fn set_palette(&mut self, p: Option<String>) {
        self.palette = p.unwrap_or_default()
    }
    pub fn append_palette(&mut self, c: char) {
        self.palette.push(c)
    }
    pub fn set_volume(&mut self, v: u8) {
        self.volume = v.min(100)
    }
    pub fn add_note(&mut self, n: &str) {
        self.notes.push(n.into())
    }
    fn log(&mut self, a: String, b: String) {
        self.activity.insert(
            0,
            Activity {
                first: a,
                second: b,
            },
        );
        self.activity.truncate(50)
    }
    pub fn confirm_answer_at(&self, x: i32, y: i32, w: i32, h: i32) -> Option<Event> {
        let c = self.confirm.as_ref()?;
        let left = (w - 40) / 2 + 2;
        let top = (h - 9) / 2 + 7;
        if y == top && (left..left + 4).contains(&x) {
            Some(Event::ConfirmAnswer {
                call_id: c.call_id,
                yes: true,
            })
        } else if y == top && (left + 8..left + 12).contains(&x) {
            Some(Event::ConfirmAnswer {
                call_id: c.call_id,
                yes: false,
            })
        } else {
            None
        }
    }
    pub fn confirm_answer_key(&self, key: u8) -> Option<Event> {
        let c = self.confirm.as_ref()?;
        match key.to_ascii_lowercase() {
            b'y' => Some(Event::ConfirmAnswer {
                call_id: c.call_id,
                yes: true,
            }),
            b'n' => Some(Event::ConfirmAnswer {
                call_id: c.call_id,
                yes: false,
            }),
            _ => None,
        }
    }
    pub fn on_event(&mut self, e: &Event, now: u64) {
        match e {
            Event::Listening(s) => self.listen = *s,
            Event::MicLevel(v) => self.mic_level = (*v).min(100),
            Event::Net(n) => self.net = *n,
            Event::Transcript { text, is_final } => {
                self.transcript = text.clone();
                if *is_final {
                    self.log("Voice".into(), format!("\"{}\"", text))
                }
            }
            Event::PaletteText(s) => self.log("Palette".into(), s.clone()),
            Event::ToolStarted(c) => {
                self.log(format!("{:?} {}", c.source, c.name), c.args_json.clone());
                if c.name == "set_volume" {
                    if let Ok(aion_abi::json::Value::Object(f)) =
                        aion_abi::json::parse(&c.args_json)
                    {
                        if let Some((_, aion_abi::json::Value::Number(n))) =
                            f.iter().find(|(k, _)| k == "level")
                        {
                            self.volume = (*n as i64).clamp(0, 100) as u8;
                        }
                    }
                }
                if c.name == "take_note" {
                    if let Ok(aion_abi::json::Value::Object(f)) =
                        aion_abi::json::parse(&c.args_json)
                    {
                        if let Some((_, aion_abi::json::Value::String(n))) =
                            f.iter().find(|(k, _)| k == "text")
                        {
                            self.add_note(n)
                        }
                    }
                }
            }
            Event::ToolFinished { id, result } => {
                self.log(format!("Tool {}", id), result.text.clone());
                if self.app == App::Files {
                    self.files = result.text.lines().map(String::from).collect();
                }
                if let Some(Card::Confirm { call_id, body, .. }) = &result.card {
                    self.confirm = Some(Confirm {
                        call_id: *call_id,
                        question: body.clone(),
                    })
                }
            }
            Event::ConfirmAnswer { .. } => self.confirm = None,
            Event::Notify { title, body } => {
                self.toast = Some((format!("{}: {}", title, body), now));
                let t = title.to_ascii_uppercase();
                if t.contains("NET") || t.contains("NIC") {
                    self.nic = body.clone()
                }
                if t.contains("VOICEOS") {
                    self.voiceos = body.clone()
                }
                if t.contains("AUDIO") {
                    self.audio = body.clone()
                }
                if t.contains("STT") {
                    self.stt = body.clone()
                }
                if t.contains("MEM") {
                    self.memory = body.clone()
                }
                if t.contains("COUNTERS") {
                    self.rx_bytes = metric(body, "RX=");
                    self.tx_bytes = metric(body, "TX=")
                }
            }
            Event::Pointer { dx, dy, .. } => {
                self.pointer.0 = self.pointer.0.saturating_add_signed(*dx as isize);
                self.pointer.1 = self.pointer.1.saturating_add_signed(*dy as isize)
            }
            Event::UiCommand(c) => {
                // ShowMessage toasts need the current time.
                self.uptime = now;
                self.handle_command(c)
            }
            Event::Status { key, value } => match *key {
                "voiceos" => self.voiceos = value.clone(),
                "mode" => self.mode = value.clone(),
                "audio" => self.audio = value.clone(),
                "stt" => self.stt = value.clone(),
                "net" | "nic" => self.nic = value.clone(),
                _ => {}
            },
            _ => {}
        }
    }
    pub fn screen_description(&self) -> String {
        let mut text = format!(
            "AION is showing the {:?} app. Voice: {:?}. Network: {:?}. Mode: {}. VoiceOS: {}.",
            self.app, self.listen, self.net, self.mode, self.voiceos
        );
        if self.app == App::Notes && !self.notes.is_empty() {
            text.push_str(" Notes:");
            for (i, n) in self.notes.iter().enumerate() {
                text.push_str(&format!(" {}. {}", i + 1, n));
            }
        }
        if let Some(a) = self.activity.first() {
            text.push_str(&format!(" Latest activity: {} {}.", a.first, a.second));
        }
        text
    }
    pub fn cycle_app(&mut self) {
        self.app = match self.app {
            App::Home => App::Notes,
            App::Notes => App::Files,
            App::Files => App::Monitor,
            App::Monitor => App::Settings,
            App::Settings => App::Help,
            App::Help => App::Home,
        }
    }
    pub fn draw(&self, g: &mut Grid, now: u64) {
        g.fill(b' ', 15, 0);
        let (cols, rows) = (g.cols, g.rows);
        if cols == 0 || rows < 2 {
            return;
        }
        let clk = format!(
            "{:02}:{:02}:{:02}",
            (self.uptime / 3600) % 24,
            (self.uptime / 60) % 60,
            self.uptime % 60
        );
        let net = match self.net {
            NetState::Offline => "OFFLINE".into(),
            NetState::Connecting => "CONNECTING".into(),
            NetState::Online { ip } => format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]),
        };
        let st = format!(" AION 0.1   {}   NET: {}   MIC: ", clk, net);
        g.put_str(0, 0, &st, 15, 1);
        g.meter(st.len(), 0, 10, self.mic_level, 10, 1);
        let tail = format!("   VOICEOS: {}   VOL: {}%", self.voiceos, self.volume);
        g.put_str(cols.saturating_sub(tail.len()), 0, &tail, 15, 1);
        if let Some((t, born)) = &self.toast {
            if now.saturating_sub(*born) < 5_000_000_000 {
                g.put_str(
                    st.len() + 11,
                    0,
                    &clip(t, cols.saturating_sub(st.len() + 11)),
                    0,
                    14,
                )
            }
        }
        let lw = cols.saturating_sub(3) * 2 / 3;
        let rx = lw + 1;
        let h = rows.saturating_sub(2);
        let l = Rect {
            x: 0,
            y: 1,
            w: lw,
            h,
        };
        let r = Rect {
            x: rx,
            y: 1,
            w: cols.saturating_sub(rx),
            h,
        };
        g.frame(l, true, name(self.app));
        g.frame(r, false, "ACTIVITY");
        self.draw_app(g, l);
        let mut y = 2;
        for a in self.activity.iter().take(h.saturating_sub(2) / 2) {
            if y + 1 >= r.y + r.h - 1 {
                break;
            }
            g.put_str(rx + 1, y, &clip(&a.first, r.w.saturating_sub(2)), 7, 0);
            y += 1;
            g.put_str(rx + 1, y, &clip(&a.second, r.w.saturating_sub(2)), 8, 0);
            y += 1
        }
        let cy = rows - 1;
        g.hline(0, cy, cols, b' ', 0, 7);
        let (label, fg) = match self.listen {
            ListenState::Idle => ("[ IDLE ]", 0),
            ListenState::Listening => ("[ LISTENING ]", 10),
            ListenState::Thinking => ("[ THINKING ]", 14),
            ListenState::Speaking => ("[ SPEAKING ]", 11),
        };
        g.put_str(1, cy, label, fg, 7);
        let px = label.len() + 3;
        g.put_str(px, cy, "> ", 0, 7);
        let hints = " F1 HELP   F2 APPS   F12 CONSOLE ";
        let cap = cols.saturating_sub(px + 2 + hints.len());
        g.put_str(px + 2, cy, &clip(&self.palette, cap), 0, 7);
        g.put_cp437(
            (px + 2 + self.palette.len()).min(cols.saturating_sub(hints.len() + 1)),
            cy,
            0xdb,
            0,
            7,
        );
        g.put_str(cols.saturating_sub(hints.len()), cy, hints, 0, 7);
        let (mx, my) = self.pointer;
        if let Some(mut c) = g.get(mx, my) {
            core::mem::swap(&mut c.fg, &mut c.bg);
            g.put_cp437(mx, my, c.ch, c.fg, c.bg)
        }
        if let Some(c) = &self.confirm {
            self.draw_confirm(g, c)
        }
    }
    fn draw_app(&self, g: &mut Grid, r: Rect) {
        if r.w < 4 || r.h < 4 {
            return;
        }
        let (x, y, w) = (r.x + 2, r.y + 2, r.w.saturating_sub(4));
        match self.app {
            App::Home => {
                let art = [
                    " XXX   XXXXX   XXX   X   X",
                    "X   X    X    X   X  XX  X",
                    "XXXXX    X    X   X  X X X",
                    "X   X    X    X   X  X  XX",
                    "X   X  XXXXX   XXX   X   X",
                ];
                let ox = x + w.saturating_sub(art[0].len()) / 2;
                for (i, line) in art.iter().enumerate() {
                    for (dx, ch) in line.bytes().enumerate() {
                        g.put_cp437(ox + dx, y + i, if ch == b'X' { 0xdb } else { b' ' }, 10, 0);
                    }
                }
                g.put_str(x, y + 7, "Say \"AION\" or type a command below.", 15, 0);
                g.put_str(
                    x,
                    y + 9,
                    "VoiceOS: aion-voiceos-bridge --serial 127.0.0.1:7778",
                    7,
                    0,
                );
                g.put_str(x, y + 11, &format!("Last: {}", self.transcript), 11, 0)
            }
            App::Notes => {
                if self.notes.is_empty() {
                    g.put_str(x, y, "No notes. Say 'take a note ...'", 7, 0)
                }
                for (i, s) in self.notes.iter().enumerate() {
                    g.put_str(x, y + i, &format!("{}. {}", i + 1, s), 15, 0)
                }
            }
            App::Files => {
                g.put_str(x, y, "NAME.EXT          SIZE", 15, 0);
                for (i, s) in self.files.iter().enumerate() {
                    g.put_str(x, y + i + 1, s, 7, 0)
                }
            }
            App::Monitor => {
                let lines = [
                    format!("Uptime: {} seconds", self.uptime),
                    format!("Memory: {}", self.memory),
                    "Heap: --".into(),
                    format!("PCI devices: {}", self.pci_count),
                    format!("NIC: {}", self.nic),
                    format!("RX/TX: {}/{} bytes", self.rx_bytes, self.tx_bytes),
                    format!("Audio: {}", self.audio),
                    format!("Mic level: {}%", self.mic_level),
                    format!("STT: {}", self.stt),
                    "MCP channel: COM2".into(),
                ];
                for (i, s) in lines.iter().enumerate() {
                    g.put_str(x, y + i, s, 7, 0)
                }
            }
            App::Settings => {
                g.put_str(x, y, "Volume:", 15, 0);
                g.meter(x + 8, y, 10, self.volume, 10, 0);
                g.put_str(x + 20, y, &format!("{}%  (-/+)", self.volume), 15, 0);
                g.put_str(x, y + 2, &format!("Mode: {}", self.mode), 7, 0);
                g.put_str(
                    x,
                    y + 4,
                    &format!("Voice templates: {} recorded  (T to train)", self.templates),
                    7,
                    0,
                )
            }
            App::Help => {
                let lines = [
                    "F1 HELP   F2 APPS   Esc HOME   F12 CONSOLE",
                    "Say: \"open notes\", \"open files\", \"status\"",
                    "Tools: take_note  list_dir  open_app  status",
                    "Click an app name to open it:",
                ];
                for (i, s) in lines.iter().enumerate() {
                    g.put_str(x, y + i, s, 7, 0)
                }
                for (i, s) in ["HOME", "NOTES", "FILES", "MONITOR", "SETTINGS", "HELP"]
                    .iter()
                    .enumerate()
                {
                    g.put_str(x, y + 5 + i, s, 11, 0)
                }
            }
        }
    }
    fn draw_confirm(&self, g: &mut Grid, c: &Confirm) {
        let (w, h) = (40.min(g.cols), 9.min(g.rows));
        if w < 8 || h < 5 {
            return;
        }
        let r = Rect {
            x: (g.cols - w) / 2,
            y: (g.rows - h) / 2,
            w,
            h,
        };
        for yy in r.y..r.y + r.h {
            g.hline(r.x, yy, r.w, b' ', 15, 4)
        }
        g.frame(r, true, "CONFIRM");
        g.put_str(r.x + 2, r.y + 2, &clip(&c.question, w - 4), 15, 4);
        g.put_str(r.x + 2, r.y + h - 2, "[Y] Yes   [N] No", 15, 4)
    }
}
fn metric(s: &str, p: &str) -> u64 {
    s.split_whitespace()
        .find_map(|v| v.strip_prefix(p)?.parse().ok())
        .unwrap_or(0)
}
fn clip(s: &str, n: usize) -> String {
    s.chars()
        .take(n)
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}
fn name(a: App) -> &'static str {
    match a {
        App::Home => "HOME",
        App::Notes => "NOTES",
        App::Files => "FILES",
        App::Monitor => "MONITOR",
        App::Settings => "SETTINGS",
        App::Help => "HELP",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_title_and_edges() {
        let mut g = Grid::new(12, 5);
        g.fill(32, 15, 0);
        g.frame(
            Rect {
                x: 1,
                y: 1,
                w: 10,
                h: 3,
            },
            true,
            "T",
        );
        assert_eq!(g.get(1, 1).unwrap().ch, 0xc9);
        assert_eq!(g.get(10, 1).unwrap().ch, 0xbb);
        assert_eq!(g.get(1, 3).unwrap().ch, 0xc8);
        assert_eq!(g.get(10, 3).unwrap().ch, 0xbc);
        assert_eq!(g.get(4, 1).unwrap().ch, b'T')
    }
    #[test]
    fn meter_rounding() {
        let mut g = Grid::new(5, 1);
        g.meter(0, 0, 5, 50, 15, 0);
        assert_eq!(
            g.cells.iter().map(|c| c.ch).collect::<Vec<_>>(),
            [0xdb, 0xdb, 0xb1, 0xb0, 0xb0]
        )
    }
    #[test]
    fn clipping() {
        let mut g = Grid::new(3, 2);
        g.put_str(1, 0, "éZ", 15, 0);
        assert_eq!(g.get(1, 0).unwrap().ch, b'?');
        assert_eq!(g.get(2, 0).unwrap().ch, b'Z');
        g.put_cp437(0, 2, 88, 1, 0);
        assert_eq!(g.get(0, 1).unwrap(), Cell::default())
    }
    #[test]
    fn renderer_spans() {
        let mut g = Grid::new(2, 1);
        g.put_cp437(1, 0, 88, 15, 0);
        let mut p = Grid::new(2, 1);
        let mut o = vec![0; 256];
        assert_eq!(
            render(&g, &mut p, 1, &mut o, 16, (0, 0)),
            vec![RowSpan {
                y: 0,
                x: 1,
                width: 1
            }]
        );
        assert!(render(&g, &mut p, 1, &mut o, 16, (0, 0)).is_empty())
    }
    #[test]
    fn snapshots() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/ui-snapshots");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, w, h, s) in [
            ("g6-1024x768", 1024usize, 768usize, 1usize),
            ("g6-1920x1080", 1920, 1080, 2),
        ] {
            let (c, r) = (w / (8 * s), h / (16 * s));
            let mut g = Grid::new(c, r);
            Ui::default().draw(&mut g, 0);
            let mut p = Grid::new(c, r);
            let mut out = vec![0; w * h];
            render(
                &g,
                &mut p,
                s,
                &mut out,
                w,
                ((w - c * 8 * s) / 2, (h - r * 16 * s) / 2),
            );
            std::fs::write(dir.join(format!("{name}.png")), png(w, h, &out)).unwrap()
        }
    }
    fn png(w: usize, h: usize, p: &[u32]) -> Vec<u8> {
        let mut raw = Vec::with_capacity((w * 3 + 1) * h);
        for y in 0..h {
            raw.push(0);
            for x in 0..w {
                let v = p[y * w + x];
                raw.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8])
            }
        }
        let mut z = vec![0x78, 1];
        let mut i = 0;
        while i < raw.len() {
            let n = (raw.len() - i).min(65535);
            z.push((i + n == raw.len()) as u8);
            z.extend_from_slice(&(n as u16).to_le_bytes());
            z.extend_from_slice(&(!(n as u16)).to_le_bytes());
            z.extend_from_slice(&raw[i..i + n]);
            i += n
        }
        let (mut a, mut b) = (1u32, 0u32);
        for byte in &raw {
            a = (a + *byte as u32) % 65521;
            b = (b + a) % 65521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ih = Vec::new();
        ih.extend_from_slice(&(w as u32).to_be_bytes());
        ih.extend_from_slice(&(h as u32).to_be_bytes());
        ih.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ih);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
    fn chunk(o: &mut Vec<u8>, k: &[u8; 4], d: &[u8]) {
        o.extend_from_slice(&(d.len() as u32).to_be_bytes());
        o.extend_from_slice(k);
        o.extend_from_slice(d);
        let mut c = 0xffff_ffffu32;
        for b in k.iter().chain(d) {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    (c >> 1) ^ 0xedb88320
                } else {
                    c >> 1
                }
            }
        }
        o.extend_from_slice(&(!c).to_be_bytes())
    }
}
