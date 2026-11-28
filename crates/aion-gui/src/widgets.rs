//! Shared widgets. G6 owns this module and grows it (list view, scroll bar,
//! menu, checkbox, slider, tabs...). Apps should use these instead of
//! drawing their own controls, so everything looks the same.

use crate::{GLYPH_H, Painter, Rect, color, text_width};
use alloc::string::String;

/// A push button. Draw with `paint`, test clicks with `hit`.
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
    pub fn paint(&self, p: &mut Painter) {
        let r = self.rect;
        p.fill(r, color::FACE);
        p.rect(r, color::BLACK);
        p.bevel(r.inset(1), !self.pressed);
        let tx = r.x + (r.w - text_width(&self.label)) / 2 + i32::from(self.pressed);
        let ty = r.y + (r.h - GLYPH_H) / 2 + i32::from(self.pressed);
        p.text(tx, ty, &self.label, color::TEXT);
    }
}

/// A single-line text field with a cursor at the end.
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
    /// Apply a typed character / backspace. Returns true if changed.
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
