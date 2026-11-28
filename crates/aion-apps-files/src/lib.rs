//! Files and Text Editor applications. Owner: G2.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod fat32;

use aion_gui::{App, AppEvent, AppInfo, Host, Painter, Rect, color};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub fn apps() -> Vec<AppInfo> {
    alloc::vec![
        AppInfo {
            id: "files",
            name: "Files",
            create: || Box::new(Files::new())
        },
        AppInfo {
            id: "editor",
            name: "Text Editor",
            create: || Box::new(Editor::new())
        },
    ]
}

struct Files {
    path: String,
    entries: Vec<aion_gui::DirEntry>,
    selected: Option<usize>,
    offset: usize,
    error: String,
    last_click: u64,
    last_item: Option<usize>,
    visible_rows: usize,
    path_editing: bool,
    path_edit: String,
}

impl Files {
    fn new() -> Self {
        Self {
            path: "/".into(),
            entries: Vec::new(),
            selected: None,
            offset: 0,
            error: String::new(),
            last_click: 0,
            last_item: None,
            visible_rows: 13,
            path_editing: false,
            path_edit: String::new(),
        }
    }
    fn refresh(&mut self, host: &mut dyn Host) {
        match host.list_dir(&self.path) {
            Ok(mut entries) => {
                entries.sort_by(|a, b| {
                    b.is_dir.cmp(&a.is_dir).then(
                        a.name
                            .to_ascii_lowercase()
                            .cmp(&b.name.to_ascii_lowercase()),
                    )
                });
                self.entries = entries;
                self.selected = None;
                self.offset = 0;
                self.error.clear();
            }
            Err(error) => {
                self.entries.clear();
                self.error = error;
            }
        }
    }
    fn open_selected(&mut self, host: &mut dyn Host) {
        let Some(entry) = self.selected.and_then(|i| self.entries.get(i)).cloned() else {
            return;
        };
        let path = join_path(&self.path, &entry.name);
        if entry.is_dir {
            self.path = path;
            self.refresh(host);
        } else {
            host.set_setting("editor.open", &path);
            host.open_app("editor");
        }
    }
    fn keep_selected_visible(&mut self) {
        if let Some(index) = self.selected {
            if index < self.offset {
                self.offset = index;
            } else if index >= self.offset.saturating_add(self.visible_rows) {
                self.offset = index + 1 - self.visible_rows;
            }
        }
    }
}

fn join_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

impl App for Files {
    fn id(&self) -> &'static str {
        "files"
    }
    fn title(&self) -> String {
        "Files".into()
    }
    fn default_size(&self) -> (i32, i32) {
        (520, 400)
    }
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool {
        match ev {
            AppEvent::Focus(true) | AppEvent::Tick { .. }
                if self.entries.is_empty() && self.error.is_empty() =>
            {
                self.refresh(host);
                true
            }
            AppEvent::MouseDown { x, y, button: 1 } => {
                if *y < 28 {
                    self.path_editing = false;
                    if *x < 52 {
                        self.path = parent_path(&self.path);
                        self.refresh(host);
                    } else if *x < 124 {
                        self.refresh(host);
                    }
                    return true;
                }
                if (28..50).contains(y) {
                    self.path_editing = true;
                    self.path_edit = self.path.clone();
                    return true;
                }
                self.path_editing = false;
                if *y < 78 {
                    return true;
                }
                let row = ((*y - 78) / 22) as usize + self.offset;
                if row < self.entries.len() {
                    let now = host.now_ns();
                    self.selected = Some(row);
                    if self.last_item == Some(row)
                        && now.saturating_sub(self.last_click) < 500_000_000
                    {
                        self.open_selected(host);
                    }
                    self.last_item = Some(row);
                    self.last_click = now;
                }
                true
            }
            AppEvent::Wheel(delta) => {
                self.offset = scroll(self.offset, *delta, self.entries.len());
                true
            }
            AppEvent::Resize { h, .. } => {
                self.visible_rows = ((*h - 100) / 22).max(1) as usize;
                true
            }
            AppEvent::Key {
                code,
                ch,
                pressed: true,
                ..
            } if self.path_editing => {
                match code {
                    0x1c => {
                        if self.path_edit.starts_with('/') && self.path_edit.is_ascii() {
                            self.path = self.path_edit.clone();
                            self.refresh(host);
                        } else {
                            self.error = "Path must be absolute ASCII".into();
                        }
                        self.path_editing = false;
                    }
                    0x0e => {
                        self.path_edit.pop();
                    }
                    0x01 => self.path_editing = false,
                    _ => {
                        if let Some(c) = ch.filter(|c| !c.is_control()) {
                            self.path_edit.push(c);
                        }
                    }
                }
                true
            }
            AppEvent::Key {
                code,
                pressed: true,
                ..
            } => match code {
                0x48 => {
                    self.selected = Some(self.selected.unwrap_or(0).saturating_sub(1));
                    self.keep_selected_visible();
                    true
                }
                0x50 => {
                    let next = self.selected.map_or(0, |i| i.saturating_add(1));
                    self.selected = Some(next.min(self.entries.len().saturating_sub(1)));
                    self.keep_selected_visible();
                    true
                }
                0x0e => {
                    self.path = parent_path(&self.path);
                    self.refresh(host);
                    true
                }
                0x1c => {
                    self.open_selected(host);
                    true
                }
                0x3c => {
                    self.refresh(host);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }
    fn paint(&mut self, p: &mut Painter, _focused: bool) {
        p.clear(color::FACE);
        for (x, label) in [(4, "Up"), (56, "Refresh"), (132, "New Folder")] {
            let r = Rect::new(x, 3, if x == 56 { 72 } else { 76 }, 22);
            p.fill(r, color::FACE);
            p.rect(r, color::BLACK);
            p.bevel(r.inset(1), true);
            p.text(r.x + 5, r.y + 3, label, color::TEXT);
        }
        p.fill(Rect::new(4, 28, p.width() - 8, 22), color::WHITE);
        p.bevel(Rect::new(4, 28, p.width() - 8, 22), false);
        p.text(
            9,
            31,
            if self.path_editing {
                &self.path_edit
            } else {
                &self.path
            },
            color::TEXT,
        );
        if self.path_editing {
            p.vline(
                9 + aion_gui::text_width(&self.path_edit),
                31,
                15,
                color::TEXT,
            );
        }
        p.fill(Rect::new(4, 56, p.width() - 8, 20), color::FACE);
        p.text(10, 58, "Name", color::TEXT);
        p.text((p.width() - 120).max(160), 58, "Size", color::TEXT);
        p.text((p.width() - 65).max(220), 58, "Type", color::TEXT);
        p.hline(4, 76, p.width() - 8, color::SHADOW);
        let rows = ((p.height() - 100) / 22).max(0) as usize;
        for visible in 0..rows {
            let idx = self.offset + visible;
            let Some(entry) = self.entries.get(idx) else {
                break;
            };
            let y = 78 + visible as i32 * 22;
            let bg = if self.selected == Some(idx) {
                color::SELECTION
            } else {
                color::WHITE
            };
            let fg = if self.selected == Some(idx) {
                color::SELECTION_TEXT
            } else {
                color::TEXT
            };
            p.fill(Rect::new(5, y, p.width() - 10, 21), bg);
            p.text(10, y + 2, if entry.is_dir { "[DIR]" } else { "     " }, fg);
            p.text(52, y + 2, &entry.name, fg);
            if !entry.is_dir {
                p.text(
                    (p.width() - 120).max(160),
                    y + 2,
                    &entry.size.to_string(),
                    fg,
                );
            }
            p.text(
                (p.width() - 65).max(220),
                y + 2,
                if entry.is_dir {
                    "Folder"
                } else {
                    extension_type(&entry.name)
                },
                fg,
            );
        }
        if !self.error.is_empty() {
            p.fill(
                Rect::new(4, p.height() - 20, p.width() - 8, 18),
                color::FACE,
            );
            p.text(8, p.height() - 19, &self.error, color::ERROR);
        }
    }
}

fn extension_type(name: &str) -> &str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) {
        Some(ext) if ext == "txt" || ext == "md" || ext == "log" => "Text",
        Some(ext) if ext == "png" || ext == "bmp" => "Image",
        Some(ext) if ext == "elf" => "Program",
        Some(_) => "File",
        None => "File",
    }
}
fn parent_path(path: &str) -> String {
    if path == "/" {
        return "/".into();
    }
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].into(),
    }
}
fn scroll(offset: usize, delta: i32, len: usize) -> usize {
    if delta > 0 {
        offset
            .saturating_add(delta as usize)
            .min(len.saturating_sub(1))
    } else {
        offset.saturating_sub(delta.unsigned_abs() as usize)
    }
}

struct Editor {
    text: Vec<char>,
    cursor: usize,
    anchor: Option<usize>,
    path: Option<String>,
    modified: bool,
    scroll: usize,
    prompt: Option<&'static str>,
    prompt_text: String,
    error: String,
    loaded: bool,
}
impl Editor {
    fn new() -> Self {
        Self {
            text: Vec::new(),
            cursor: 0,
            anchor: None,
            path: None,
            modified: false,
            scroll: 0,
            prompt: None,
            prompt_text: String::new(),
            error: String::new(),
            loaded: false,
        }
    }
    fn load_start(&mut self, host: &mut dyn Host) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Some(path) = host.setting("editor.open") {
            match host.read_file(&path) {
                Ok(bytes) if bytes.len() <= 1024 * 1024 => {
                    self.text = String::from_utf8_lossy(&bytes).chars().collect();
                    self.path = Some(path);
                }
                Ok(_) => self.error = "File exceeds 1 MiB".into(),
                Err(e) => self.error = e,
            }
        }
    }
    fn replace_selection(&mut self, replacement: &[char]) {
        if let Some(anchor) = self.anchor.take() {
            let a = anchor.min(self.cursor);
            let b = anchor.max(self.cursor);
            self.text.drain(a..b);
            self.cursor = a;
        }
        self.text
            .splice(self.cursor..self.cursor, replacement.iter().copied());
        self.cursor += replacement.len();
        self.modified = true;
    }
    fn save(&mut self, host: &mut dyn Host, target: Option<String>) {
        if let Some(path) = target {
            self.path = Some(path);
        }
        let Some(path) = self.path.clone() else {
            self.prompt = Some("Save As");
            self.prompt_text.clear();
            return;
        };
        let mut bytes = Vec::new();
        for ch in &self.text {
            let mut buf = [0; 4];
            bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
        if bytes.len() > 1024 * 1024 {
            self.error = "File exceeds 1 MiB".into();
            return;
        }
        match host.write_file(&path, &bytes) {
            Ok(()) => {
                self.modified = false;
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }
    fn line_col(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor.min(self.text.len())];
        let line = before.iter().filter(|c| **c == '\n').count();
        let col = before.iter().rev().take_while(|c| **c != '\n').count();
        (line, col)
    }
    fn move_cursor(&mut self, next: usize, shift: bool) {
        if shift {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = next.min(self.text.len());
        let line = self.line_col().0;
        let visible_start = self.scroll;
        if line < visible_start {
            self.scroll = line;
        } else if line >= visible_start.saturating_add(20) {
            self.scroll = line.saturating_sub(19);
        }
    }
    fn line_start(&self, mut i: usize) -> usize {
        while i > 0 && self.text[i - 1] != '\n' {
            i -= 1;
        }
        i
    }
    fn line_end(&self, mut i: usize) -> usize {
        while i < self.text.len() && self.text[i] != '\n' {
            i += 1;
        }
        i
    }
}

impl App for Editor {
    fn id(&self) -> &'static str {
        "editor"
    }
    fn title(&self) -> String {
        format!(
            "{}{}",
            self.path.as_deref().unwrap_or("Untitled"),
            if self.modified { " *" } else { "" }
        )
    }
    fn default_size(&self) -> (i32, i32) {
        (640, 460)
    }
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool {
        self.load_start(host);
        match ev {
            AppEvent::MouseDown { x, y, button: 1 } => {
                if *y >= 28 && *y < 44 {
                    self.cursor = self.cursor_at(*x, *y);
                    self.anchor = None;
                    true
                } else {
                    false
                }
            }
            AppEvent::Wheel(d) => {
                self.scroll = scroll(self.scroll, *d, self.line_count());
                true
            }
            AppEvent::Key {
                code,
                ch,
                pressed: true,
                ctrl,
                shift,
                ..
            } => {
                if self.prompt.is_some() {
                    match code {
                        0x1c => {
                            let target = self.prompt_text.clone();
                            let prompt = self.prompt.take();
                            self.prompt_text.clear();
                            if prompt == Some("Open") {
                                self.open_path(host, target);
                            } else {
                                self.save(host, Some(target));
                            }
                        }
                        0x0e => {
                            self.prompt_text.pop();
                        }
                        _ => {
                            if let Some(c) = ch.filter(|c| !c.is_control()) {
                                self.prompt_text.push(c);
                            }
                        }
                    }
                    return true;
                }
                if *ctrl {
                    match code {
                        0x1f => {
                            self.save(host, None);
                            true
                        }
                        0x18 => {
                            self.prompt = Some("Open");
                            self.prompt_text.clear();
                            true
                        }
                        0x31 => {
                            self.text.clear();
                            self.cursor = 0;
                            self.anchor = None;
                            self.path = None;
                            self.modified = false;
                            self.error.clear();
                            true
                        }
                        0x2e => {
                            host.set_clipboard(&self.copy_selection());
                            true
                        }
                        0x2f => {
                            let chars: Vec<char> = host.clipboard().chars().collect();
                            self.replace_selection(&chars);
                            true
                        }
                        _ => false,
                    }
                } else {
                    self.key(*code, *ch, *shift);
                    true
                }
            }
            _ => false,
        }
    }
    fn paint(&mut self, p: &mut Painter, _focused: bool) {
        p.clear(color::WHITE);
        p.fill(Rect::new(0, 0, p.width(), 24), color::FACE);
        for (x, s) in [(4, "File"), (48, "Edit")] {
            p.text(x, 4, s, color::TEXT);
        }
        let gutter = 44;
        p.fill(Rect::new(0, 24, gutter, p.height() - 48), 0xe8e8e8);
        let visible_lines = ((p.height() - 48) / 16).max(0) as usize;
        let mut index = 0usize;
        for _ in 0..self.scroll {
            while index < self.text.len() && self.text[index] != '\n' {
                index += 1;
            }
            if index < self.text.len() {
                index += 1;
            }
        }
        let max_columns = ((p.width() - gutter - 8) / 8).max(0) as usize;
        for visible in 0..visible_lines {
            let line_number = self.scroll + visible;
            let y = 28 + visible as i32 * 16;
            p.text(6, y, &format!("{}", line_number + 1), color::SHADOW);
            let mut column = 0usize;
            while index < self.text.len() && self.text[index] != '\n' && column < max_columns {
                if index == self.cursor {
                    p.vline(gutter + 4 + column as i32 * 8, y, 15, color::BLACK);
                }
                let selected = self.anchor.is_some_and(|anchor| {
                    index >= anchor.min(self.cursor) && index < anchor.max(self.cursor)
                });
                p.glyph(
                    gutter + 4 + column as i32 * 8,
                    y,
                    if self.text[index].is_ascii() {
                        self.text[index] as u8
                    } else {
                        b'?'
                    },
                    if selected {
                        color::SELECTION_TEXT
                    } else {
                        color::TEXT
                    },
                    selected.then_some(color::SELECTION),
                );
                index += 1;
                column += 1;
            }
            if index == self.cursor {
                p.vline(gutter + 4 + column as i32 * 8, y, 15, color::BLACK);
            }
            if index < self.text.len() && self.text[index] == '\n' {
                index += 1;
            } else if index == self.text.len() {
                break;
            } else if column == max_columns {
                while index < self.text.len() && self.text[index] != '\n' {
                    index += 1;
                }
                if index < self.text.len() {
                    index += 1;
                }
            }
        }
        p.fill(Rect::new(0, p.height() - 20, p.width(), 20), color::FACE);
        p.hline(0, p.height() - 20, p.width(), color::SHADOW);
        let (ln, col) = self.line_col();
        p.text(
            6,
            p.height() - 18,
            &format!(
                "Ln {}, Col {}{}",
                ln + 1,
                col + 1,
                if self.modified { "  Modified" } else { "" }
            ),
            color::TEXT,
        );
        if !self.error.is_empty() {
            p.text(
                (p.width() / 2).max(100),
                p.height() - 18,
                &self.error,
                color::ERROR,
            );
        }
        if let Some(label) = self.prompt {
            p.fill(Rect::new(40, 30, p.width() - 80, 52), color::FACE);
            p.bevel(Rect::new(40, 30, p.width() - 80, 52), true);
            p.text(48, 34, label, color::TEXT);
            p.fill(Rect::new(48, 52, p.width() - 96, 22), color::WHITE);
            p.bevel(Rect::new(48, 52, p.width() - 96, 22), false);
            p.text(52, 55, &self.prompt_text, color::TEXT);
        }
    }
}

impl Editor {
    fn key(&mut self, code: u8, ch: Option<char>, shift: bool) {
        match code {
            0x4b => self.move_cursor(self.cursor.saturating_sub(1), shift),
            0x4d => self.move_cursor((self.cursor + 1).min(self.text.len()), shift),
            0x47 => self.move_cursor(self.line_start(self.cursor), shift),
            0x4f => self.move_cursor(self.line_end(self.cursor), shift),
            0x48 => self.move_cursor(self.vertical_target(-1), shift),
            0x50 => self.move_cursor(self.vertical_target(1), shift),
            0x49 => self.move_cursor(self.vertical_target(-20), shift),
            0x51 => self.move_cursor(self.vertical_target(20), shift),
            0x0e => {
                if self.anchor.is_some() {
                    self.replace_selection(&[]);
                } else if self.cursor > 0 {
                    self.cursor -= 1;
                    self.text.remove(self.cursor);
                    self.modified = true;
                }
            }
            0x53 => {
                if self.anchor.is_some() {
                    self.replace_selection(&[]);
                } else if self.cursor < self.text.len() {
                    self.text.remove(self.cursor);
                    self.modified = true;
                }
            }
            0x1c => self.replace_selection(&['\n']),
            0x0f => self.replace_selection(&['\t']),
            _ => {
                if let Some(c) = ch.filter(|c| !c.is_control()) {
                    self.replace_selection(&[c]);
                }
            }
        }
    }
    fn copy_selection(&self) -> String {
        if let Some(a) = self.anchor {
            let start = a.min(self.cursor);
            let end = a.max(self.cursor);
            self.text[start..end].iter().collect()
        } else {
            let start = self.line_start(self.cursor);
            let end = self.line_end(self.cursor);
            self.text[start..end].iter().collect()
        }
    }
    fn open_path(&mut self, host: &mut dyn Host, path: String) {
        match host.read_file(&path) {
            Ok(bytes) if bytes.len() <= 1024 * 1024 => {
                self.text = String::from_utf8_lossy(&bytes).chars().collect();
                self.cursor = 0;
                self.path = Some(path);
                self.modified = false;
                self.error.clear();
            }
            Ok(_) => self.error = "File exceeds 1 MiB".into(),
            Err(e) => self.error = e,
        }
    }
    fn line_count(&self) -> usize {
        1 + self.text.iter().filter(|c| **c == '\n').count()
    }
    fn vertical_target(&self, rows: i32) -> usize {
        let column = self.cursor - self.line_start(self.cursor);
        let mut start = self.line_start(self.cursor);
        if rows < 0 {
            for _ in 0..rows.unsigned_abs() {
                if start == 0 {
                    break;
                }
                start = self.line_start(start - 1);
            }
        } else {
            for _ in 0..rows as usize {
                let end = self.line_end(start);
                if end == self.text.len() {
                    break;
                }
                start = end + 1;
            }
        }
        (start + column).min(self.line_end(start))
    }
    fn cursor_at(&self, x: i32, y: i32) -> usize {
        let line = (self.scroll as i32 + ((y - 28).max(0) / 16)) as usize;
        let col = ((x - 48).max(0) / 8) as usize;
        let mut current = 0usize;
        let mut column = 0usize;
        for (i, c) in self.text.iter().enumerate() {
            if current == line && column >= col {
                return i;
            }
            if *c == '\n' {
                if current == line {
                    return i;
                }
                current += 1;
                column = 0;
            } else {
                column += 1;
            }
        }
        self.text.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aion_gui::{MockHost, Surface};
    #[test]
    fn files_and_editor_snapshots() {
        std::fs::create_dir_all("../../build/ui-snapshots").ok();
        let mut host = MockHost::default();
        host.files.push((
            "/NOTES.TXT".into(),
            b"Hello from AION\nSecond line".to_vec(),
        ));
        let mut files = Files::new();
        files.refresh(&mut host);
        let mut surface = Surface::new(520, 400);
        files.paint(&mut surface.painter(), true);
        let _ = std::fs::write(
            "../../build/ui-snapshots/files.png",
            aion_gui::png::encode(&surface),
        );
        host.set_setting("editor.open", "/NOTES.TXT");
        let mut editor = Editor::new();
        editor.load_start(&mut host);
        let mut out = Surface::new(640, 460);
        editor.paint(&mut out.painter(), true);
        let _ = std::fs::write(
            "../../build/ui-snapshots/editor.png",
            aion_gui::png::encode(&out),
        );
    }
    #[test]
    fn editor_saves_and_tracks_input() {
        let mut host = MockHost::default();
        let mut e = Editor::new();
        e.loaded = true;
        e.path = Some("/x.txt".into());
        e.event(
            &AppEvent::Key {
                code: 0x1e,
                ch: Some('a'),
                pressed: true,
                ctrl: false,
                shift: false,
                alt: false,
            },
            &mut host,
        );
        e.save(&mut host, None);
        assert_eq!(host.read_file("/x.txt").unwrap(), b"a");
    }

    #[test]
    fn files_double_click_opens_editor_with_shared_path() {
        let mut host = MockHost::default();
        host.files.push(("/NOTE.TXT".into(), b"body".to_vec()));
        let mut files = Files::new();
        files.refresh(&mut host);
        let click = AppEvent::MouseDown {
            x: 80,
            y: 80,
            button: 1,
        };
        files.event(&click, &mut host);
        host.now = 100_000_000;
        files.event(&click, &mut host);
        assert_eq!(host.opened, ["editor"]);
        assert_eq!(host.setting("editor.open").as_deref(), Some("/NOTE.TXT"));
    }

    #[test]
    fn editor_open_prompt_loads_file() {
        let mut host = MockHost::default();
        host.files.push(("/OPEN.TXT".into(), b"loaded".to_vec()));
        let mut editor = Editor::new();
        editor.event(
            &AppEvent::Key {
                code: 0x18,
                ch: Some('o'),
                pressed: true,
                ctrl: true,
                shift: false,
                alt: false,
            },
            &mut host,
        );
        for c in "/OPEN.TXT".chars() {
            editor.event(
                &AppEvent::Key {
                    code: 0,
                    ch: Some(c),
                    pressed: true,
                    ctrl: false,
                    shift: false,
                    alt: false,
                },
                &mut host,
            );
        }
        editor.event(
            &AppEvent::Key {
                code: 0x1c,
                ch: Some('\n'),
                pressed: true,
                ctrl: false,
                shift: false,
                alt: false,
            },
            &mut host,
        );
        assert_eq!(editor.text.iter().collect::<String>(), "loaded");
        assert_eq!(editor.path.as_deref(), Some("/OPEN.TXT"));
    }
}
