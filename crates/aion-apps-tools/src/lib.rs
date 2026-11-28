//! Command Prompt and Calculator for the AION desktop.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod expr;
use aion_gui::{App, AppEvent, AppInfo, Host, Painter, Rect, color, widgets::Button};
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};

pub fn apps() -> Vec<AppInfo> {
    alloc::vec![
        AppInfo {
            id: "terminal",
            name: "Command Prompt",
            create: || Box::new(Terminal::new())
        },
        AppInfo {
            id: "calculator",
            name: "Calculator",
            create: || Box::new(Calculator::new())
        },
    ]
}

const CALC_KEYS: [&str; 30] = [
    "MC", "MR", "M+", "M-", "/", "7", "8", "9", "*", "C", "4", "5", "6", "-", "CE", "1", "2", "3",
    "+", "←", "+/-", "0", ".", "=", "%", "√", "1/x", "", "", " ",
];
pub struct Calculator {
    display: String,
    entry: String,
    accumulator: Option<f64>,
    pending: Option<char>,
    replace: bool,
    memory: f64,
    error: bool,
    width: i32,
    height: i32,
}
impl Calculator {
    fn new() -> Self {
        Self {
            display: "0".into(),
            entry: "0".into(),
            accumulator: None,
            pending: None,
            replace: true,
            memory: 0.0,
            error: false,
            width: 310,
            height: 390,
        }
    }
    fn number(&self) -> f64 {
        self.entry.parse().unwrap_or(0.0)
    }
    fn show_num(&mut self, n: f64) {
        self.display = expr::format(n);
        self.entry = self.display.clone();
        self.replace = true;
        self.error = false;
    }
    fn digit(&mut self, c: char) {
        if self.error {
            self.clear();
        }
        if self.replace {
            self.entry = if c == '.' { "0.".into() } else { c.to_string() };
            self.replace = false;
        } else if c == '.' {
            if !self.entry.contains('.') {
                self.entry.push('.');
            }
        } else if self.entry == "0" {
            self.entry = c.to_string();
        } else if self.entry.len() < 24 {
            self.entry.push(c);
        }
        self.display = self.entry.clone();
    }
    fn clear(&mut self) {
        self.display = "0".into();
        self.entry = "0".into();
        self.accumulator = None;
        self.pending = None;
        self.replace = true;
        self.error = false;
    }
    fn operation(&mut self, op: char) {
        let n = self.number();
        if let (Some(a), Some(old)) = (self.accumulator, self.pending) {
            if !self.replace {
                if let Some(v) = arithmetic(a, n, old) {
                    self.show_num(v);
                    self.accumulator = Some(v);
                } else {
                    self.fail();
                    return;
                }
            }
        } else {
            self.accumulator = Some(n);
        }
        self.pending = Some(op);
        self.replace = true;
    }
    fn equals(&mut self) {
        if let (Some(a), Some(op)) = (self.accumulator, self.pending) {
            let b = self.number();
            if let Some(v) = arithmetic(a, b, op) {
                self.show_num(v);
                self.accumulator = None;
                self.pending = None;
            } else {
                self.fail();
            }
        }
    }
    fn fail(&mut self) {
        self.display = "Error".into();
        self.error = true;
        self.accumulator = None;
        self.pending = None;
        self.replace = true;
    }
    fn press(&mut self, key: &str) {
        match key {
            "=" => self.equals(),
            "C" => self.clear(),
            "CE" => {
                self.entry = "0".into();
                self.display = "0".into();
                self.replace = true;
                self.error = false;
            }
            "←" => {
                if !self.replace && !self.error {
                    self.entry.pop();
                    if self.entry.is_empty() || self.entry == "-" {
                        self.entry = "0".into();
                    }
                    self.display = self.entry.clone();
                }
            }
            "+/-" => {
                let n = -self.number();
                self.show_num(n);
                self.replace = false;
            }
            "%" => {
                let n = self.number() / 100.0;
                self.show_num(n);
                self.replace = false;
            }
            "√" => {
                let n = self.number();
                if n < 0.0 {
                    self.fail()
                } else {
                    self.show_num(libm::sqrt(n));
                }
            }
            "1/x" => {
                let n = self.number();
                if n == 0.0 {
                    self.fail()
                } else {
                    self.show_num(1.0 / n);
                }
            }
            "MC" => self.memory = 0.0,
            "MR" => self.show_num(self.memory),
            "M+" => self.memory += self.number(),
            "M-" => self.memory -= self.number(),
            _ => {}
        }
    }
    fn buttons(&self, w: i32, h: i32) -> Vec<Button> {
        let cols: usize = 5;
        let gap = 4;
        let top = 70;
        let bw = ((w - 16 - gap * (cols as i32 - 1)) / (cols as i32)).max(24);
        let bh = ((h - top - 12 - gap * 5) / 6).max(24);
        CALC_KEYS
            .iter()
            .enumerate()
            .filter(|(_, k)| !k.is_empty())
            .map(|(i, k)| {
                let row = i / cols;
                let col = i % cols;
                Button::new(
                    Rect::new(
                        8 + col as i32 * (bw + gap),
                        top + row as i32 * (bh + gap),
                        bw,
                        bh,
                    ),
                    k,
                )
            })
            .collect()
    }
}
fn arithmetic(a: f64, b: f64, op: char) -> Option<f64> {
    let v = match op {
        '+' => a + b,
        '-' => a - b,
        '*' => a * b,
        '/' => {
            if b == 0.0 {
                return None;
            } else {
                a / b
            }
        }
        _ => return None,
    };
    v.is_finite().then_some(v)
}
impl App for Calculator {
    fn id(&self) -> &'static str {
        "calculator"
    }
    fn title(&self) -> String {
        "Calculator".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (310, 390)
    }
    fn event(&mut self, ev: &AppEvent, _: &mut dyn Host) -> bool {
        match ev {
            AppEvent::MouseDown { x, y, button: 1 } => {
                for b in self.buttons(self.width, self.height) {
                    if b.hit(*x, *y) {
                        self.press(&b.label);
                        return true;
                    }
                }
                false
            }
            AppEvent::Resize { w, h } => {
                self.width = (*w).max(160);
                self.height = (*h).max(100);
                true
            }
            AppEvent::SetDisplay(value) => {
                self.display = value.clone();
                self.entry = value.clone();
                self.accumulator = None;
                self.pending = None;
                self.replace = true;
                self.error = false;
                true
            }
            AppEvent::Key {
                ch,
                code,
                pressed: true,
                ..
            } => {
                if let Some(c) = ch {
                    if c.eq_ignore_ascii_case(&'c') {
                        self.clear();
                        return true;
                    }
                    if c.is_ascii_digit() || *c == '.' {
                        self.digit(*c);
                        return true;
                    }
                    if "+-*/".contains(*c) {
                        self.operation(*c);
                        return true;
                    }
                    if *c == '%' {
                        self.press("%");
                        return true;
                    }
                }
                match *code {
                    0x1c => self.equals(),
                    0x01 => self.clear(),
                    0x0e => self.press("←"),
                    _ => return false,
                }
                true
            }
            _ => false,
        }
    }
    fn paint(&mut self, p: &mut Painter, _: bool) {
        let w = p.width();
        let h = p.height();
        p.clear(color::FACE);
        p.fill(Rect::new(8, 8, w - 16, 48), color::WHITE);
        p.bevel(Rect::new(8, 8, w - 16, 48), false);
        if self.memory != 0.0 {
            p.text(14, 12, "M", color::TEXT);
        }
        let shown: &str = if self.error { "Error" } else { &self.display };
        let x = (w - 18 - (shown.len() as i32 * 8)).max(12);
        p.text(x, 30, shown, color::TEXT);
        for b in self.buttons(w, h) {
            b.paint(p)
        }
    }
}

pub struct Terminal {
    lines: Vec<String>,
    input: String,
    cursor: usize,
    history: Vec<String>,
    history_at: Option<usize>,
    cwd: String,
    scroll: usize,
    pending: Vec<(u32, String)>,
}
impl Terminal {
    fn new() -> Self {
        let mut t = Self {
            lines: Vec::new(),
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_at: None,
            cwd: "/DATA".into(),
            scroll: 0,
            pending: Vec::new(),
        };
        t.print("AION Command Prompt [Version 1.0]");
        t.print("Type help for available commands.");
        t
    }
    fn print(&mut self, s: &str) {
        for line in s.lines() {
            self.lines.push(line.into());
        }
        if s.is_empty() {
            self.lines.push(String::new());
        }
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        if self.lines.len() > 1000 {
            let n = self.lines.len() - 1000;
            self.lines.drain(..n);
        }
    }
    fn prompt(&self) -> String {
        alloc::format!("AION:{}> ", self.cwd)
    }
    fn command(&mut self, host: &mut dyn Host) {
        let line = self.input.trim().to_string();
        self.print(&alloc::format!("{}{}", self.prompt(), line));
        self.input.clear();
        self.cursor = 0;
        self.history_at = None;
        if line.is_empty() {
            return;
        }
        if (line.eq_ignore_ascii_case("y") || line.eq_ignore_ascii_case("n"))
            && let Some(pos) = self.pending.iter().position(|(id, _)| *id == u32::MAX)
        {
            let (_, action) = self.pending.remove(pos);
            if line.eq_ignore_ascii_case("y") {
                host.power(&action);
                self.print(&alloc::format!("{} requested", action));
            } else {
                self.print("Canceled");
            }
            return;
        }
        self.history.push(line.clone());
        let mut parts = line.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest = parts.next().unwrap_or("").trim_start();
        let output=match cmd.as_str(){
 "help"=>Some("help clear cls echo ver date time uptime mem sysinfo ls dir cd pwd cat type write apps open ps kill calc curl volume tools tool reboot shutdown exit".into()),
 "clear"|"cls"=>{self.lines.clear();None},"echo"=>Some(rest.into()),"ver"=>Some("AION x86-64 Desktop 1.0".into()),
 "date"|"time"=>{let (h,m,s)=host.system_info().clock;Some(alloc::format!("{h:02}:{m:02}:{s:02}"))},
 "uptime"=>Some(alloc::format!("{} seconds",host.system_info().uptime_ns/1_000_000_000)),
 "mem"=>{let i=host.system_info();Some(alloc::format!("Memory: {} MiB total, {} MiB free; heap {} / {} MiB",i.mem_total>>20,i.mem_free>>20,i.heap_used>>20,i.heap_total>>20))},
 "sysinfo"=>{let i=host.system_info();Some(alloc::format!("CPU: {}\nScreen: {}x{}\nPCI devices: {}\nNetwork: {}\nAudio: {}\nVolume: {}%",i.cpu,i.screen.0,i.screen.1,i.pci_devices,i.network,i.audio,i.volume))},
 "pwd"=>Some(self.cwd.clone()),"ls"|"dir"=>{let path=self.path(rest);match host.list_dir(&path){Ok(entries)=>Some(entries.iter().map(|e|if e.is_dir{alloc::format!("{}/",e.name)}else{alloc::format!("{}  {} bytes",e.name,e.size)}).collect::<Vec<_>>().join("\n")),Err(e)=>Some(e)}},
 "cd"=>{let path=self.path(rest);match host.list_dir(&path){Ok(_)=>{self.cwd=path;None},Err(e)=>Some(e)}},
 "cat"|"type"=>{let path=self.path(rest);match host.read_file(&path){Ok(b)=>Some(String::from_utf8_lossy(&b).into_owned()),Err(e)=>Some(e)}},
 "write"=>{let mut p=rest.splitn(2,char::is_whitespace);let name=p.next().unwrap_or("");let text=p.next().unwrap_or("").trim_start();if name.is_empty(){Some("Usage: write <file> <text>".into())}else{let path=self.path(name);match host.write_file(&path,text.as_bytes()){Ok(())=>Some("Written".into()),Err(e)=>Some(e)}}},
 "apps"=>Some("about browser calculator clock editor files settings taskmgr terminal".into()),
 "open"=>{if rest.is_empty(){Some("Usage: open <app>".into())}else{host.open_app(rest);Some(alloc::format!("Opening {rest}"))}},
 "ps"=>Some(host.windows().iter().map(|w|alloc::format!("{}  {} ({})",w.id,w.title,w.app_id)).collect::<Vec<_>>().join("\n")),
 "kill"=>match rest.parse::<u32>(){Ok(id)=>{host.close_window(id);Some(alloc::format!("Closed window {id}"))},Err(_)=>Some("Usage: kill <id>".into())},
 "calc"=>match expr::eval(rest){Ok(v)=>Some(expr::format(v)),Err(e)=>Some(alloc::format!("{}: {}",e.message(),match e{expr::Error::UnknownName(ref n)=>n.as_str(),_=>""}))},
 "curl"=>match host.http_request("GET",rest,&[],&[]){Ok(id)=>{self.pending.push((id,rest.into()));Some(alloc::format!("Request {id} started"))},Err(e)=>Some(e)},
 "volume"=>match rest.parse::<u8>(){Ok(n) if n<=100=>{host.set_volume(n);Some(alloc::format!("Volume set to {n}%"))},_=>Some("Usage: volume <0-100>".into())},
 "tools"=>Some("help system_status network_status list_files read_file search_files open_app close_app show_message take_note set_volume mute speak type_text ui_scroll power run_program".into()),
 "tool"=>{let mut p=rest.splitn(2,char::is_whitespace);let name=p.next().unwrap_or("");let args=p.next().unwrap_or("{}").trim();if name.is_empty(){Some("Usage: tool <name> [json]".into())}else{let(ok,msg)=host.call_tool(name,args);Some(if ok{msg}else{alloc::format!("Error: {msg}")})}},
 "exit"=>{host.close_self();None},"reboot"|"shutdown"=>{self.print(&alloc::format!("Confirm {}? Type y or n.",cmd));Some(alloc::format!("__confirm:{}",cmd))},
 _=>Some(alloc::format!("'{}' is not recognized. Type help.",cmd)),};
        if let Some(out) = output {
            if let Some(action) = out.strip_prefix("__confirm:") {
                self.pending.push((u32::MAX, action.into()));
            } else {
                self.print(&out)
            }
        }
    }
    fn path(&self, p: &str) -> String {
        let p = p.trim();
        let joined = if p.starts_with('/') {
            p.into()
        } else if p.is_empty() {
            self.cwd.clone()
        } else if self.cwd == "/" {
            alloc::format!("/{p}")
        } else {
            alloc::format!("{}/{p}", self.cwd)
        };
        let mut stack: Vec<&str> = Vec::new();
        for part in joined.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    stack.pop();
                }
                _ => stack.push(part),
            }
        }
        alloc::format!("/{}", stack.join("/"))
    }
    fn key(&mut self, ch: Option<char>, code: u8, ctrl: bool, host: &mut dyn Host) {
        match code {
            0x1c => self.command(host),
            0x0e => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.input.remove(self.cursor);
                }
            }
            0x53 => {
                if self.cursor < self.input.len() {
                    self.input.remove(self.cursor);
                }
            }
            0x47 => self.cursor = 0,
            0x4f => self.cursor = self.input.len(),
            0x4b => self.cursor = self.cursor.saturating_sub(1),
            0x4d => self.cursor = (self.cursor + 1).min(self.input.len()),
            0x49 => self.scroll = (self.scroll + 10).min(self.lines.len()),
            0x51 => self.scroll = self.scroll.saturating_sub(10),
            0x48 => {
                if let Some(i) = self.history_at {
                    if i > 0 {
                        self.history_at = Some(i - 1);
                        self.input = self.history[i - 1].clone();
                        self.cursor = self.input.len();
                    }
                } else if !self.history.is_empty() {
                    let i = self.history.len() - 1;
                    self.history_at = Some(i);
                    self.input = self.history[i].clone();
                    self.cursor = self.input.len();
                }
            }
            0x50 => {
                if let Some(i) = self.history_at {
                    if i + 1 < self.history.len() {
                        self.history_at = Some(i + 1);
                        self.input = self.history[i + 1].clone();
                    } else {
                        self.history_at = None;
                        self.input.clear();
                    }
                    self.cursor = self.input.len();
                }
            }
            _ => {
                if ctrl && ch.is_some_and(|c| c.eq_ignore_ascii_case(&'c')) {
                    self.print("^C");
                    self.input.clear();
                    self.cursor = 0;
                    self.pending.clear();
                } else if ctrl && ch.is_some_and(|c| c.eq_ignore_ascii_case(&'l')) {
                    self.lines.clear();
                } else if let Some(c) = ch.filter(|c| !c.is_control() && c.is_ascii()) {
                    self.input.insert(self.cursor, c);
                    self.cursor += 1;
                }
            }
        }
    }
}
impl App for Terminal {
    fn id(&self) -> &'static str {
        "terminal"
    }
    fn title(&self) -> String {
        "Command Prompt".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (640, 400)
    }
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool {
        match ev {
            AppEvent::Key {
                ch,
                code,
                pressed: true,
                ctrl,
                ..
            } => {
                self.key(*ch, *code, *ctrl, host);
                true
            }
            AppEvent::Wheel(delta) => {
                self.scroll =
                    (self.scroll + (*delta).unsigned_abs() as usize).min(self.lines.len());
                true
            }
            AppEvent::Tick { .. } => {
                let mut keep = Vec::new();
                let pending = core::mem::take(&mut self.pending);
                for (id, url) in pending {
                    if id == u32::MAX {
                        keep.push((id, url));
                        continue;
                    }
                    match host.http_poll(id) {
                        aion_gui::HttpPoll::Pending => keep.push((id, url)),
                        aion_gui::HttpPoll::Failed(e) => self.print(&alloc::format!("curl: {e}")),
                        aion_gui::HttpPoll::Done(r) => {
                            self.print(&alloc::format!("HTTP {} {}", r.status, r.url));
                            let n = r.body.len().min(2048);
                            self.print(
                                core::str::from_utf8(&r.body[..n])
                                    .unwrap_or("[response body is not UTF-8]"),
                            );
                            if r.body.len() > n {
                                self.print("[body truncated to 2 KB]");
                            }
                        }
                    }
                }
                self.pending = keep;
                true
            }
            _ => false,
        }
    }
    fn paint(&mut self, p: &mut Painter, focused: bool) {
        let h = p.height();
        p.clear(color::BLACK);
        let visible = ((h - 24) / 16).max(1) as usize;
        let end = self.lines.len().saturating_sub(self.scroll);
        let start = end.saturating_sub(visible.saturating_sub(1));
        for (row, line) in self.lines.iter().enumerate().skip(start).take(end - start) {
            p.text(4, 4 + (row - start) as i32 * 16, line, color::FACE);
        }
        let y = h - 20;
        p.text(4, y, &self.prompt(), color::FACE);
        let px = 4 + self.prompt().len() as i32 * 8;
        p.text(px, y, &self.input, color::FACE);
        if focused {
            let cx = px + self.input[..self.cursor.min(self.input.len())].len() as i32 * 8;
            p.fill(Rect::new(cx, y + 14, 8, 2), color::FACE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aion_gui::{MockHost, png};
    #[test]
    fn calculator_buttons_and_keyboard() {
        let mut app = Calculator::new();
        let mut h = MockHost::default();
        for (c, code) in [('2', 0), ('+', 0), ('3', 0)] {
            app.event(
                &AppEvent::Key {
                    code,
                    ch: Some(c),
                    pressed: true,
                    ctrl: false,
                    shift: false,
                    alt: false,
                },
                &mut h,
            );
        }
        app.event(
            &AppEvent::Key {
                code: 0x1c,
                ch: None,
                pressed: true,
                ctrl: false,
                shift: false,
                alt: false,
            },
            &mut h,
        );
        assert_eq!(app.display, "5");
    }
    #[test]
    fn terminal_commands() {
        let mut app = Terminal::new();
        let mut h = MockHost::default();
        app.input = "calc 2+2".into();
        app.cursor = 8;
        app.command(&mut h);
        assert_eq!(app.lines.last().map(String::as_str), Some("4"));
        h.write_file("/DATA/a.txt", b"ok").unwrap();
        app.input = "cat a.txt".into();
        app.command(&mut h);
        assert_eq!(app.lines.last().map(String::as_str), Some("ok"));
    }
    #[test]
    fn snapshots() {
        let mut c = Calculator::new();
        let mut t = Terminal::new();
        std::fs::create_dir_all("../../build/ui-snapshots").ok();
        std::fs::write(
            "../../build/ui-snapshots/calculator.png",
            png::encode(&aion_gui::render_app(&mut c, true)),
        )
        .ok();
        std::fs::write(
            "../../build/ui-snapshots/terminal.png",
            png::encode(&aion_gui::render_app(&mut t, true)),
        )
        .ok();
    }
}
