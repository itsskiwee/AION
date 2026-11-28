//! Small classic desktop controls shared by AION applications.
use crate::{GLYPH_H, Painter, Rect, color};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetResult {
    None,
    Changed,
    Selected(usize),
    Activated(usize),
    Ok,
    Cancel,
    Yes,
    No,
}

pub struct Button {
    pub rect: Rect,
    pub label: String,
    pub pressed: bool,
}
impl Button {
    pub fn new(rect: Rect, label: &str) -> Self {
        Self {
            rect,
            label: label.into(),
            pressed: false,
        }
    }
    pub fn hit(&self, x: i32, y: i32) -> bool {
        self.rect.contains(x, y)
    }
    pub fn click(&self, x: i32, y: i32) -> WidgetResult {
        if self.hit(x, y) {
            WidgetResult::Activated(0)
        } else {
            WidgetResult::None
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        let r = self.rect;
        p.fill(r, color::FACE);
        p.rect(r, color::BLACK);
        p.bevel(r.inset(1), !self.pressed);
        let d = i32::from(self.pressed);
        p.text(
            r.x + (r.w - self.label.len() as i32 * 8) / 2 + d,
            r.y + (r.h - GLYPH_H) / 2 + d,
            &self.label,
            color::TEXT,
        );
    }
}

pub struct TextField {
    pub rect: Rect,
    pub text: String,
    pub focused: bool,
}
impl TextField {
    pub fn new(rect: Rect) -> Self {
        Self {
            rect,
            text: String::new(),
            focused: false,
        }
    }
    pub fn key(&mut self, ch: Option<char>, code: u8) -> bool {
        match (ch, code) {
            (_, 0x0e) => self.text.pop().is_some(),
            (Some(c), _) if !c.is_control() => {
                self.text.push(c);
                true
            }
            _ => false,
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        let r = self.rect;
        p.fill(r, color::WHITE);
        p.bevel(r, false);
        let visible = ((r.w - 8) / 8).max(0) as usize;
        let skip = self.text.chars().count().saturating_sub(visible);
        let shown: String = self.text.chars().skip(skip).collect();
        let w = p.text(r.x + 4, r.y + (r.h - GLYPH_H) / 2, &shown, color::TEXT);
        if self.focused {
            p.vline(r.x + 4 + w, r.y + 3, r.h - 6, color::TEXT);
        }
    }
}

pub struct Label {
    pub rect: Rect,
    pub text: String,
    pub color: u32,
}
impl Label {
    pub fn new(rect: Rect, text: &str) -> Self {
        Self {
            rect,
            text: text.into(),
            color: color::TEXT,
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        p.text(self.rect.x, self.rect.y, &self.text, self.color);
    }
}

pub struct Checkbox {
    pub rect: Rect,
    pub label: String,
    pub checked: bool,
}
impl Checkbox {
    pub fn new(rect: Rect, label: &str, checked: bool) -> Self {
        Self {
            rect,
            label: label.into(),
            checked,
        }
    }
    pub fn click(&mut self, x: i32, y: i32) -> WidgetResult {
        if self.rect.contains(x, y) {
            self.checked = !self.checked;
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        let r = Rect::new(self.rect.x, self.rect.y + 2, 14, 14);
        p.fill(r, color::WHITE);
        p.bevel(r, false);
        if self.checked {
            p.text(r.x + 2, r.y - 1, "X", color::BLACK);
        }
        p.text(r.x + 20, self.rect.y, &self.label, color::TEXT);
    }
}

pub struct RadioGroup {
    pub rect: Rect,
    pub labels: Vec<String>,
    pub selected: usize,
}
impl RadioGroup {
    pub fn new(rect: Rect, labels: &[&str], selected: usize) -> Self {
        Self {
            rect,
            labels: labels.iter().map(|s| (*s).into()).collect(),
            selected: selected.min(labels.len().saturating_sub(1)),
        }
    }
    pub fn click(&mut self, x: i32, y: i32) -> WidgetResult {
        if !self.rect.contains(x, y) {
            return WidgetResult::None;
        }
        let row = ((y - self.rect.y) / 20).max(0) as usize;
        if row < self.labels.len() && row != self.selected {
            self.selected = row;
            WidgetResult::Selected(row)
        } else {
            WidgetResult::None
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        for (i, label) in self.labels.iter().enumerate() {
            let y = self.rect.y + i as i32 * 20;
            p.fill(Rect::new(self.rect.x, y + 2, 14, 14), color::WHITE);
            p.rect(Rect::new(self.rect.x, y + 2, 14, 14), color::SHADOW);
            if i == self.selected {
                p.fill(Rect::new(self.rect.x + 4, y + 6, 6, 6), color::TITLE);
            }
            p.text(self.rect.x + 20, y, label, color::TEXT);
        }
    }
}

pub struct Slider {
    pub rect: Rect,
    pub value: u8,
    pub dragging: bool,
}
impl Slider {
    pub fn new(rect: Rect, value: u8) -> Self {
        Self {
            rect,
            value: value.min(100),
            dragging: false,
        }
    }
    fn set_at(&mut self, x: i32) -> WidgetResult {
        let w = (self.rect.w - 12).max(1);
        let v = (((x - self.rect.x - 6).clamp(0, w) * 100) / w) as u8;
        if v != self.value {
            self.value = v;
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn down(&mut self, x: i32, y: i32) -> WidgetResult {
        if self.rect.contains(x, y) {
            self.dragging = true;
            self.set_at(x)
        } else {
            WidgetResult::None
        }
    }
    pub fn motion(&mut self, x: i32, _y: i32) -> WidgetResult {
        if self.dragging {
            self.set_at(x)
        } else {
            WidgetResult::None
        }
    }
    pub fn up(&mut self) {
        self.dragging = false
    }
    pub fn key(&mut self, code: u8) -> WidgetResult {
        let v = match code {
            0x4b => self.value.saturating_sub(1),
            0x4d => (self.value + 1).min(100),
            0x49 => (self.value + 10).min(100),
            0x51 => self.value.saturating_sub(10),
            _ => self.value,
        };
        if v != self.value {
            self.value = v;
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        let r = self.rect;
        let cy = r.y + r.h / 2;
        p.fill(
            Rect::new(r.x + 4, cy - 2, (r.w - 8).max(0), 4),
            color::SHADOW,
        );
        let x = r.x + 6 + (r.w - 12).max(1) * self.value as i32 / 100;
        p.fill(Rect::new(x - 5, cy - 7, 11, 15), color::FACE);
        p.bevel(Rect::new(x - 5, cy - 7, 11, 15), true);
        p.text(r.x, r.y + r.h, "0", color::TEXT);
        p.text(r.x + r.w - 16, r.y + r.h, "100", color::TEXT);
    }
}

/// Rows are vectors of cell strings. `click` returns `Activated` on a second
/// click of the same row within 500 ms.
pub struct ListView {
    pub rect: Rect,
    pub columns: Vec<i32>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub selected: Option<usize>,
    pub offset: usize,
    pub row_height: i32,
    last_click: Option<(usize, u64)>,
}
impl ListView {
    pub fn new(rect: Rect, columns: &[i32]) -> Self {
        Self {
            rect,
            columns: columns.to_vec(),
            headers: (0..columns.len())
                .map(|i| alloc::format!("Column {}", i + 1))
                .collect(),
            rows: Vec::new(),
            selected: None,
            offset: 0,
            row_height: 20,
            last_click: None,
        }
    }
    pub fn set_rows(&mut self, rows: Vec<Vec<String>>) {
        self.rows = rows;
        self.offset = self.offset.min(self.max_offset());
        if self.selected.is_some_and(|n| n >= self.rows.len()) {
            self.selected = None
        }
    }
    pub fn set_headers(&mut self, headers: &[&str]) {
        self.headers = headers.iter().map(|s| (*s).into()).collect();
    }
    fn visible(&self) -> usize {
        ((self.rect.h - 20).max(0) / self.row_height) as usize
    }
    fn max_offset(&self) -> usize {
        self.rows.len().saturating_sub(self.visible())
    }
    pub fn click(&mut self, x: i32, y: i32, now_ms: u64) -> WidgetResult {
        if !self.rect.contains(x, y) {
            return WidgetResult::None;
        }
        let row = self.offset + ((y - self.rect.y - 20).max(0) / self.row_height) as usize;
        if y < self.rect.y + 20 || row >= self.rows.len() {
            return WidgetResult::None;
        }
        let double = self
            .last_click
            .is_some_and(|(n, t)| n == row && now_ms.saturating_sub(t) <= 500);
        self.selected = Some(row);
        self.last_click = Some((row, now_ms));
        if double {
            WidgetResult::Activated(row)
        } else {
            WidgetResult::Selected(row)
        }
    }
    pub fn wheel(&mut self, delta: i32) -> WidgetResult {
        let old = self.offset;
        self.offset = if delta > 0 {
            self.offset
                .saturating_add(delta as usize)
                .min(self.max_offset())
        } else {
            self.offset.saturating_sub(delta.unsigned_abs() as usize)
        };
        if old != self.offset {
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn key(&mut self, code: u8) -> WidgetResult {
        let current = self.selected.unwrap_or(0);
        let n = match code {
            0x48 => current.saturating_sub(1),
            0x50 => (current + 1).min(self.rows.len().saturating_sub(1)),
            0x49 => current.saturating_sub(self.visible()),
            0x51 => (current + self.visible()).min(self.rows.len().saturating_sub(1)),
            0x1c => {
                return self
                    .selected
                    .map_or(WidgetResult::None, WidgetResult::Activated);
            }
            _ => return WidgetResult::None,
        };
        self.selected = if self.rows.is_empty() { None } else { Some(n) };
        if n < self.offset {
            self.offset = n
        } else if n >= self.offset + self.visible() {
            self.offset = n.saturating_sub(self.visible().saturating_sub(1));
        }
        WidgetResult::Selected(n)
    }
    pub fn paint(&self, p: &mut Painter) {
        p.fill(self.rect, color::WHITE);
        p.bevel(self.rect, false);
        let mut x = self.rect.x + 2;
        for (i, w) in self.columns.iter().enumerate() {
            let mut cell = p.sub(Rect::new(x, self.rect.y + 2, *w, 18));
            cell.fill(Rect::new(0, 0, *w, 18), color::FACE);
            cell.bevel(Rect::new(0, 0, *w, 18), true);
            let title = self.headers.get(i).map(String::as_str).unwrap_or("");
            cell.text(3, 1, title, color::TEXT);
            x += *w;
        }
        for vis in 0..self.visible() {
            let idx = self.offset + vis;
            if idx >= self.rows.len() {
                break;
            }
            let y = self.rect.y + 20 + vis as i32 * self.row_height;
            let c = if self.selected == Some(idx) {
                color::SELECTION
            } else {
                color::WHITE
            };
            p.fill(
                Rect::new(self.rect.x + 2, y, self.rect.w - 4, self.row_height),
                c,
            );
            let fg = if self.selected == Some(idx) {
                color::SELECTION_TEXT
            } else {
                color::TEXT
            };
            let mut xx = self.rect.x + 4;
            for (i, w) in self.columns.iter().enumerate() {
                if i > 0 {
                    p.vline(xx - 2, y, self.row_height, color::SHADOW);
                }
                if let Some(v) = self.rows[idx].get(i) {
                    let mut cell = p.sub(Rect::new(xx, y, *w, self.row_height));
                    cell.text(8, 2, v, fg);
                }
                xx += *w;
            }
        }
    }
}

pub struct ScrollBar {
    pub rect: Rect,
    pub value: usize,
    pub max: usize,
    pub dragging: bool,
}
impl ScrollBar {
    pub fn new(rect: Rect, max: usize, value: usize) -> Self {
        Self {
            rect,
            value: value.min(max),
            max,
            dragging: false,
        }
    }
    fn track(&self) -> i32 {
        (self.rect.h - 32).max(1)
    }
    pub fn down(&mut self, x: i32, y: i32) -> WidgetResult {
        if !self.rect.contains(x, y) {
            return WidgetResult::None;
        }
        let old = self.value;
        if y < self.rect.y + 16 {
            self.value = self.value.saturating_sub(1)
        } else if y >= self.rect.y + self.rect.h - 16 {
            self.value = (self.value + 1).min(self.max)
        } else {
            let thumb =
                self.rect.y + 16 + (self.track() as usize * self.value / self.max.max(1)) as i32;
            self.dragging = true;
            if y < thumb {
                self.value = self.value.saturating_sub(1)
            } else if y >= thumb + 16 {
                self.value = (self.value + 1).min(self.max)
            }
        }
        if old != self.value {
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn key(&mut self, code: u8) -> WidgetResult {
        let old = self.value;
        match code {
            0x48 => self.value = self.value.saturating_sub(1),
            0x50 => self.value = self.value.saturating_add(1).min(self.max),
            0x49 => self.value = self.value.saturating_sub(10),
            0x51 => self.value = self.value.saturating_add(10).min(self.max),
            _ => return WidgetResult::None,
        }
        if old != self.value {
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn motion(&mut self, y: i32) -> WidgetResult {
        if !self.dragging {
            return WidgetResult::None;
        }
        let v = (((y - self.rect.y - 32).max(0) as usize) * self.max / self.track() as usize)
            .min(self.max);
        if v != self.value {
            self.value = v;
            WidgetResult::Changed
        } else {
            WidgetResult::None
        }
    }
    pub fn up(&mut self) {
        self.dragging = false
    }
    pub fn paint(&self, p: &mut Painter) {
        p.fill(self.rect, color::FACE);
        p.bevel(self.rect, false);
        p.text(self.rect.x + 4, self.rect.y, "^", color::TEXT);
        p.text(
            self.rect.x + 4,
            self.rect.y + self.rect.h - 16,
            "v",
            color::TEXT,
        );
        let ty = self.rect.y + 16 + (self.track() as usize * self.value / self.max.max(1)) as i32;
        p.fill(
            Rect::new(self.rect.x + 2, ty, self.rect.w - 4, 16),
            color::FACE,
        );
        p.bevel(Rect::new(self.rect.x + 2, ty, self.rect.w - 4, 16), true);
    }
}

pub struct TabBar {
    pub rect: Rect,
    pub tabs: Vec<String>,
    pub selected: usize,
}
impl TabBar {
    pub fn new(rect: Rect, tabs: &[&str], selected: usize) -> Self {
        Self {
            rect,
            tabs: tabs.iter().map(|s| (*s).into()).collect(),
            selected: selected.min(tabs.len().saturating_sub(1)),
        }
    }
    pub fn click(&mut self, x: i32, y: i32) -> WidgetResult {
        if !self.rect.contains(x, y) {
            return WidgetResult::None;
        }
        let mut xx = self.rect.x;
        for (i, t) in self.tabs.iter().enumerate() {
            let w = t.len() as i32 * 8 + 20;
            if x >= xx && x < xx + w && i != self.selected {
                self.selected = i;
                return WidgetResult::Selected(i);
            }
            xx += w;
        }
        WidgetResult::None
    }
    pub fn paint(&self, p: &mut Painter) {
        let mut x = self.rect.x;
        for (i, t) in self.tabs.iter().enumerate() {
            let w = t.len() as i32 * 8 + 20;
            let y = if i == self.selected {
                self.rect.y
            } else {
                self.rect.y + 3
            };
            p.fill(
                Rect::new(x, y, w, self.rect.h - y + self.rect.y),
                color::FACE,
            );
            p.bevel(Rect::new(x, y, w, self.rect.h - y + self.rect.y), true);
            p.text(x + 10, y + 3, t, color::TEXT);
            x += w;
        }
    }
}

pub struct GroupBox {
    pub rect: Rect,
    pub title: String,
}
impl GroupBox {
    pub fn new(rect: Rect, title: &str) -> Self {
        Self {
            rect,
            title: title.into(),
        }
    }
    pub fn paint(&self, p: &mut Painter) {
        let y = self.rect.y + 8;
        p.hline(self.rect.x, y, 6, color::SHADOW);
        p.hline(
            self.rect.x + 6 + self.title.len() as i32 * 8,
            y,
            self.rect.w - 6 - self.title.len() as i32 * 8,
            color::SHADOW,
        );
        p.vline(self.rect.x, y, self.rect.h - y + self.rect.y, color::SHADOW);
        p.hline(
            self.rect.x,
            self.rect.y + self.rect.h - 1,
            self.rect.w,
            color::HIGHLIGHT,
        );
        p.vline(
            self.rect.x + self.rect.w - 1,
            y,
            self.rect.h - y + self.rect.y,
            color::HIGHLIGHT,
        );
        p.text(self.rect.x + 8, self.rect.y, &self.title, color::TEXT);
    }
}

pub struct MenuBar {
    pub rect: Rect,
    pub menus: Vec<(String, Vec<String>)>,
    pub open: Option<usize>,
    pub selected: Option<usize>,
}
impl MenuBar {
    pub fn new(rect: Rect, menus: &[(&str, &[&str])]) -> Self {
        Self {
            rect,
            menus: menus
                .iter()
                .map(|(n, items)| ((*n).into(), items.iter().map(|s| (*s).into()).collect()))
                .collect(),
            open: None,
            selected: None,
        }
    }
    pub fn click(&mut self, x: i32, y: i32) -> WidgetResult {
        if let Some(m) = self.open
            && y >= self.rect.y + self.rect.h
        {
            let i = ((y - self.rect.y - self.rect.h) / 20) as usize;
            let width = self.menus[m]
                .1
                .iter()
                .map(|s| s.len() as i32 * 8)
                .max()
                .unwrap_or(40)
                + 16;
            if x >= self.rect.x && x < self.rect.x + width && i < self.menus[m].1.len() {
                self.selected = Some(i);
                self.open = None;
                return WidgetResult::Activated(i);
            }
            self.open = None;
            return WidgetResult::Changed;
        }
        if y < self.rect.y || y >= self.rect.y + self.rect.h {
            return WidgetResult::None;
        }
        let mut xx = self.rect.x;
        for (i, (name, _)) in self.menus.iter().enumerate() {
            let w = name.len() as i32 * 8 + 20;
            if x >= xx && x < xx + w {
                self.open = if self.open == Some(i) { None } else { Some(i) };
                return WidgetResult::Changed;
            }
            xx += w;
        }
        WidgetResult::None
    }
    pub fn paint(&self, p: &mut Painter) {
        p.fill(self.rect, color::FACE);
        let mut x = self.rect.x + 6;
        for (i, (n, _)) in self.menus.iter().enumerate() {
            if self.open == Some(i) {
                p.fill(
                    Rect::new(
                        x - 4,
                        self.rect.y + 1,
                        n.len() as i32 * 8 + 12,
                        self.rect.h - 2,
                    ),
                    color::TITLE,
                );
                p.text(x, self.rect.y + 3, n, color::WHITE);
            } else {
                p.text(x, self.rect.y + 3, n, color::TEXT);
            }
            x += n.len() as i32 * 8 + 20;
        }
        if let Some(m) = self.open {
            let w = self.menus[m]
                .1
                .iter()
                .map(|s| s.len() as i32 * 8)
                .max()
                .unwrap_or(40)
                + 16;
            let r = Rect::new(
                self.rect.x,
                self.rect.y + self.rect.h,
                w,
                self.menus[m].1.len() as i32 * 20 + 4,
            );
            p.fill(r, color::FACE);
            p.bevel(r, true);
            for (i, item) in self.menus[m].1.iter().enumerate() {
                p.text(r.x + 8, r.y + 2 + i as i32 * 20, item, color::TEXT);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageChoice {
    OkCancel,
    YesNo,
}
pub struct MessageBox {
    pub rect: Rect,
    pub message: String,
    pub choice: MessageChoice,
}
impl MessageBox {
    pub fn new(rect: Rect, message: &str, choice: MessageChoice) -> Self {
        Self {
            rect,
            message: message.into(),
            choice,
        }
    }
    pub fn click(&self, x: i32, y: i32) -> WidgetResult {
        if !self.rect.contains(x, y) {
            return WidgetResult::None;
        }
        let left = self.rect.x + self.rect.w / 2 - 72;
        let right = left + 80;
        if y >= self.rect.y + self.rect.h - 34 {
            if self.choice == MessageChoice::OkCancel {
                if x >= left && x < left + 64 {
                    return WidgetResult::Ok;
                }
                if x >= right && x < right + 64 {
                    return WidgetResult::Cancel;
                }
            } else {
                if x >= left && x < left + 64 {
                    return WidgetResult::Yes;
                }
                if x >= right && x < right + 64 {
                    return WidgetResult::No;
                }
            }
        }
        WidgetResult::None
    }
    pub fn paint(&self, p: &mut Painter) {
        p.fill(self.rect, color::FACE);
        p.bevel(self.rect, true);
        p.text(
            self.rect.x + 14,
            self.rect.y + 18,
            &self.message,
            color::TEXT,
        );
        let a = if self.choice == MessageChoice::OkCancel {
            "OK"
        } else {
            "Yes"
        };
        let b = if self.choice == MessageChoice::OkCancel {
            "Cancel"
        } else {
            "No"
        };
        Button::new(
            Rect::new(
                self.rect.x + self.rect.w / 2 - 72,
                self.rect.y + self.rect.h - 30,
                64,
                22,
            ),
            a,
        )
        .paint(p);
        Button::new(
            Rect::new(
                self.rect.x + self.rect.w / 2 + 8,
                self.rect.y + self.rect.h - 30,
                64,
                22,
            ),
            b,
        )
        .paint(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Surface;

    #[test]
    fn widgets_snapshot_and_interactions() {
        let mut s = Surface::new(640, 480);
        let mut list = ListView::new(Rect::new(12, 145, 260, 120), &[90, 150]);
        list.set_headers(&["Name", "Description"]);
        list.set_rows(alloc::vec![
            alloc::vec!["Clock".into(), "Time and date".into()],
            alloc::vec!["Settings".into(), "System options".into()],
            alloc::vec!["Task Manager".into(), "Open applications".into()],
        ]);
        list.selected = Some(2);
        let mut menu = MenuBar::new(
            Rect::new(12, 290, 260, 24),
            &[
                ("File", &["Open", "Save", "Exit"]),
                ("Edit", &["Copy", "Paste"]),
            ],
        );
        menu.open = Some(0);
        {
            let mut p = s.painter();
            p.clear(color::FACE);
            Button::new(Rect::new(12, 10, 100, 28), "Button").paint(&mut p);
            Label::new(Rect::new(130, 16, 120, 18), "Label control").paint(&mut p);
            Checkbox::new(Rect::new(12, 48, 150, 20), "Checked option", true).paint(&mut p);
            RadioGroup::new(Rect::new(12, 78, 120, 52), &["Radio one", "Radio two"], 1)
                .paint(&mut p);
            Slider::new(Rect::new(160, 55, 230, 22), 65).paint(&mut p);
            list.paint(&mut p);
            ScrollBar::new(Rect::new(280, 145, 20, 120), 12, 4).paint(&mut p);
            TabBar::new(
                Rect::new(320, 145, 250, 26),
                &["General", "Advanced", "About"],
                1,
            )
            .paint(&mut p);
            GroupBox::new(Rect::new(320, 185, 260, 86), "Group box").paint(&mut p);
            menu.paint(&mut p);
            MessageBox::new(
                Rect::new(320, 300, 280, 130),
                "Save your changes?",
                MessageChoice::YesNo,
            )
            .paint(&mut p);
        }
        std::fs::create_dir_all("../../build/ui-snapshots").ok();
        std::fs::write(
            "../../build/ui-snapshots/widgets.png",
            crate::png::encode(&s),
        )
        .unwrap();

        let mut check = Checkbox::new(Rect::new(0, 0, 40, 20), "", false);
        assert_eq!(check.click(1, 1), WidgetResult::Changed);
        let mut slider = Slider::new(Rect::new(0, 0, 110, 20), 50);
        assert_eq!(slider.key(0x4d), WidgetResult::Changed);
        assert_eq!(slider.value, 51);
        let mut bar = ScrollBar::new(Rect::new(0, 0, 16, 120), 20, 4);
        assert_eq!(bar.key(0x50), WidgetResult::Changed);
        assert_eq!(bar.value, 5);
        assert_eq!(menu.click(20, 320), WidgetResult::Activated(0));
        assert_eq!(list.click(20, 170, 1000), WidgetResult::Selected(0));
        assert_eq!(list.click(20, 170, 1200), WidgetResult::Activated(0));
    }
}
