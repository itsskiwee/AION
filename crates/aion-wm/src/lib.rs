//! Small, host-testable desktop and window manager.
#![cfg_attr(not(test), no_std)]

extern crate alloc;
use aion_gui::{App, AppEvent, AppInfo, Host, LEFT, Painter, RIGHT, Rect, Surface, color};
use alloc::{boxed::Box, vec, vec::Vec};

const BAR: i32 = 28;
const TITLE: i32 = 22;
const BORDER: i32 = 3;

pub struct Window {
    pub id: u32,
    pub app: Box<dyn App>,
    pub rect: Rect,
    pub surface: Surface,
    pub z: u32,
    pub minimized: bool,
    pub maximized: bool,
    pub restore_rect: Rect,
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct MouseInput {
    pub x: i32,
    pub y: i32,
    pub buttons: u8,
}

#[derive(Clone, Copy)]
enum Drag {
    Move(u32, i32, i32),
    Resize(u32, i32, i32),
}

pub struct Desktop {
    pub width: i32,
    pub height: i32,
    pub background: u32,
    pub status_text: alloc::string::String,
    pub apps: Vec<AppInfo>,
    pub windows: Vec<Window>,
    pub focused: Option<u32>,
    pub start_open: bool,
    pub context_open: bool,
    pub pointer: (i32, i32),
    pub buttons: u8,
    next_id: u32,
    cascade: u32,
    drag: Option<Drag>,
    modifiers: (bool, bool, bool), // shift, ctrl, alt
    last_tick: u64,
    last_click: Option<(u32, i32, i32, u64)>,
    damage: Vec<Rect>,
}

impl Desktop {
    pub fn new(w: i32, h: i32, apps: Vec<AppInfo>) -> Self {
        Self {
            width: w.max(1),
            height: h.max(1),
            background: 0x071a45,
            status_text: alloc::string::String::from("NET offline  12:00"),
            apps,
            windows: Vec::new(),
            focused: None,
            start_open: false,
            context_open: false,
            pointer: (w.max(1) / 2, h.max(1) / 2),
            buttons: 0,
            next_id: 1,
            cascade: 0,
            drag: None,
            modifiers: (false, false, false),
            last_tick: 0,
            last_click: None,
            damage: vec![Rect::new(0, 0, w.max(1), h.max(1))],
        }
    }
    pub fn open(&mut self, app_id: &str) -> Option<u32> {
        let info = self.apps.iter().find(|a| a.id == app_id)?;
        if matches!(app_id, "settings" | "taskmgr" | "about") {
            if let Some(id) = self
                .windows
                .iter()
                .find(|w| w.app.id() == app_id)
                .map(|w| w.id)
            {
                self.focus(id);
                return Some(id);
            }
        }
        let app = (info.create)();
        let (w, h) = app.default_size();
        let offset = (self.cascade % 12) as i32 * 24;
        self.cascade += 1;
        let rect = clamp_rect(
            Rect::new(
                64 + offset,
                48 + offset,
                w.max(154) + BORDER * 2,
                h.max(100) + TITLE + BORDER * 2,
            ),
            self.width,
            self.height,
        );
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let cw = (rect.w - BORDER * 2).max(1);
        let ch = (rect.h - TITLE - BORDER * 2).max(1);
        let mut win = Window {
            id,
            app,
            rect,
            surface: Surface::new(cw, ch),
            z: id,
            minimized: false,
            maximized: false,
            restore_rect: rect,
            dirty: true,
        };
        let mut host = aion_gui::MockHost::default();
        let mut p = win.surface.painter();
        win.app.paint(&mut p, true);
        let _ = &mut host;
        self.windows.push(win);
        self.focused = Some(id);
        self.damage.push(rect);
        Some(id)
    }
    pub fn set_background(&mut self, rgb: u32) {
        let value = rgb & 0x00ff_ffff;
        if self.background != value {
            self.background = value;
            self.damage.push(Rect::new(0, 0, self.width, self.height));
        }
    }
    pub fn set_status_text(&mut self, text: &str) {
        if self.status_text != text {
            self.status_text = text.into();
            self.damage
                .push(Rect::new(0, self.height - BAR, self.width, BAR));
        }
    }
    pub fn invalidate_all(&mut self) {
        self.damage.push(Rect::new(0, 0, self.width, self.height));
    }
    pub fn close(&mut self, id: u32) {
        if let Some(i) = self.windows.iter().position(|w| w.id == id) {
            self.damage.push(self.windows[i].rect);
            self.windows.remove(i);
            if self.focused == Some(id) {
                self.focused = self
                    .windows
                    .iter()
                    .filter(|w| !w.minimized)
                    .max_by_key(|w| w.z)
                    .map(|w| w.id);
            }
        }
    }
    pub fn focus(&mut self, id: u32) {
        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
            if w.minimized {
                w.minimized = false;
            }
            let old = w.rect;
            self.damage.push(old);
            w.z = self.next_id;
            self.next_id = self.next_id.wrapping_add(1).max(1);
            self.focused = Some(id);
            w.dirty = true;
        }
    }
    fn app_event(&mut self, id: u32, ev: AppEvent, host: &mut dyn Host) {
        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
            if w.app.event(&ev, host) {
                let mut p = w.surface.painter();
                w.app.paint(&mut p, Some(id) == self.focused);
                w.dirty = false;
                self.damage.push(w.rect);
            }
        }
    }
    pub fn send_focused_event(&mut self, event: AppEvent, host: &mut dyn Host) {
        if let Some(id) = self.focused {
            self.app_event(id, event, host);
        }
    }
    pub fn handle_input(
        &mut self,
        mouse: MouseInput,
        key: Option<(u8, Option<char>, bool, bool)>,
        now_ns: u64,
        host: &mut dyn Host,
    ) {
        let old_pointer = self.pointer;
        self.pointer = (
            mouse.x.clamp(0, self.width - 1),
            mouse.y.clamp(0, self.height - 1),
        );
        let old_buttons = self.buttons;
        self.buttons = mouse.buttons;
        if let Some(id) = self.focused {
            if let Some(w) = self.windows.iter().find(|w| w.id == id && !w.minimized) {
                let cx = self.pointer.0 - w.rect.x - BORDER;
                let cy = self.pointer.1 - w.rect.y - TITLE - BORDER;
                if cx >= 0
                    && cy >= 0
                    && cx < w.surface.w
                    && cy < w.surface.h
                    && (old_buttons != mouse.buttons || old_pointer != self.pointer)
                {
                    self.app_event(
                        id,
                        AppEvent::MouseMove {
                            x: cx,
                            y: cy,
                            buttons: mouse.buttons,
                        },
                        host,
                    );
                }
                if old_buttons & LEFT != 0 && mouse.buttons & LEFT == 0 && cx >= 0 && cy >= 0 {
                    self.app_event(
                        id,
                        AppEvent::MouseUp {
                            x: cx,
                            y: cy,
                            button: LEFT,
                        },
                        host,
                    );
                }
            }
        }
        if old_pointer != self.pointer {
            self.damage
                .push(Rect::new(old_pointer.0, old_pointer.1, 26, 36));
            self.damage
                .push(Rect::new(self.pointer.0, self.pointer.1, 26, 36));
        }
        if let Some((code, ch, pressed, extended)) = key {
            match code {
                0x2a | 0x36 => self.modifiers.0 = pressed,
                0x1d => self.modifiers.1 = pressed,
                0x38 => self.modifiers.2 = pressed,
                _ => {}
            }
            let (shift, ctrl, alt) = self.modifiers;
            if pressed && ctrl && code == 0x01 {
                self.start_open = true;
                self.damage.push(self.menu_rect());
            } else if pressed && alt && code == 0x0f {
                self.cycle_focus();
            } else if pressed && alt && code == 0x3e {
                if let Some(id) = self.focused {
                    self.close(id);
                }
            } else if let Some(id) = self.focused {
                self.app_event(
                    id,
                    AppEvent::Key {
                        code: if extended { code | 0x80 } else { code },
                        ch,
                        pressed,
                        ctrl,
                        shift,
                        alt,
                    },
                    host,
                );
            }
        }
        if let Some(Drag::Move(id, dx, dy)) = self.drag {
            if mouse.buttons & LEFT != 0 {
                if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
                    let old = w.rect;
                    w.rect = clamp_rect(
                        Rect::new(mouse.x - dx, mouse.y - dy, w.rect.w, w.rect.h),
                        self.width,
                        self.height,
                    );
                    self.damage.extend([old, w.rect]);
                }
            }
        }
        if let Some(Drag::Resize(id, ox, oy)) = self.drag {
            if mouse.buttons & LEFT != 0 {
                if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
                    let old = w.rect;
                    w.rect.w = (mouse.x - w.rect.x + ox).max(160).min(self.width);
                    w.rect.h = (mouse.y - w.rect.y + oy)
                        .max(100 + TITLE + BORDER * 2)
                        .min(self.height - BAR);
                    resize_window(w, host);
                    self.damage.extend([old, w.rect]);
                }
            }
        }
        if old_buttons & LEFT == 0 && mouse.buttons & LEFT != 0 {
            self.mouse_down(host, now_ns);
        }
        if old_buttons & LEFT != 0 && mouse.buttons & LEFT == 0 {
            self.drag = None;
        }
        if old_buttons & RIGHT == 0 && mouse.buttons & RIGHT != 0 {
            self.start_open = false;
            self.context_open = true;
            self.damage
                .push(Rect::new(self.pointer.0, self.pointer.1, 150, 54));
        }
        if self.last_tick == 0 || now_ns.saturating_sub(self.last_tick) >= 100_000_000 {
            self.last_tick = now_ns;
            let ids: Vec<u32> = self.windows.iter().map(|w| w.id).collect();
            for id in ids {
                self.app_event(id, AppEvent::Tick { now_ns }, host);
            }
        }
    }
    fn mouse_down(&mut self, host: &mut dyn Host, now_ns: u64) {
        let (x, y) = self.pointer;
        if y >= self.height - BAR {
            if x < 78 {
                self.start_open = !self.start_open;
                self.damage.push(self.menu_rect());
                return;
            }
            let mut bx = 82;
            for w in &mut self.windows {
                if w.minimized || true {
                    let width = 132;
                    if x >= bx && x < bx + width {
                        let id = w.id;
                        if self.focused == Some(id) && !w.minimized {
                            w.minimized = true;
                            self.damage.push(w.rect);
                        } else {
                            self.focus(id);
                        }
                        return;
                    }
                    bx += width;
                }
            }
            return;
        }
        if self.start_open {
            let r = self.menu_rect();
            if r.contains(x, y) {
                let row = ((y - r.y - 8) / 24).max(0) as usize;
                if row < self.apps.len() {
                    let id = self.apps[row].id;
                    self.open(id);
                } else if row == self.apps.len() {
                    host.power("shutdown");
                } else if row == self.apps.len() + 1 {
                    host.power("reboot");
                }
                self.start_open = false;
                self.damage.push(r);
                return;
            }
            self.start_open = false;
        }
        if self.context_open {
            let r = self.context_rect();
            if r.contains(x, y) {
                let row = (y - r.y - 5) / 24;
                match row {
                    0 => {
                        self.open("settings");
                    }
                    1 => {
                        self.open("about");
                    }
                    _ => {}
                }
            }
            self.context_open = false;
            self.damage.push(r);
            return;
        }
        let top = self
            .windows
            .iter()
            .filter(|w| !w.minimized)
            .max_by_key(|w| w.z)
            .map(|w| w.id);
        let target = self
            .windows
            .iter()
            .filter(|w| !w.minimized && w.rect.contains(x, y))
            .max_by_key(|w| w.z)
            .map(|w| w.id);
        if let Some(id) = target {
            self.focus(id);
            let wi = self.windows.iter().position(|w| w.id == id).unwrap();
            let r = self.windows[wi].rect;
            if y < r.y + TITLE + BORDER {
                if x >= r.x + r.w - 26 {
                    self.close(id);
                    return;
                }
                if x >= r.x + r.w - 50 {
                    self.maximize(id, host);
                    return;
                }
                if x >= r.x + r.w - 74 {
                    self.windows[wi].minimized = true;
                    self.damage.push(r);
                    return;
                }
                if let Some((last, lx, ly, t)) = self.last_click {
                    if last == id
                        && (x - lx).abs() < 4
                        && (y - ly).abs() < 4
                        && now_ns.saturating_sub(t) < 500_000_000
                    {
                        self.maximize(id, host);
                        self.last_click = None;
                        return;
                    }
                }
                self.last_click = Some((id, x, y, now_ns));
                self.drag = Some(Drag::Move(id, x - r.x, y - r.y));
            } else if x >= r.x + r.w - 14 && y >= r.y + r.h - 14 {
                self.drag = Some(Drag::Resize(id, r.x + r.w - x, r.y + r.h - y));
            } else {
                let cx = x - r.x - BORDER;
                let cy = y - r.y - TITLE - BORDER;
                self.app_event(
                    id,
                    AppEvent::MouseDown {
                        x: cx,
                        y: cy,
                        button: LEFT,
                    },
                    host,
                );
            }
        } else if top.is_some() {
        }
    }
    fn maximize(&mut self, id: u32, host: &mut dyn Host) {
        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
            let old = w.rect;
            if w.maximized {
                w.rect = w.restore_rect;
            } else {
                w.restore_rect = w.rect;
                w.rect = Rect::new(0, 0, self.width, self.height - BAR);
            }
            w.maximized = !w.maximized;
            resize_window(w, host);
            self.damage.extend([old, w.rect]);
        }
    }
    fn cycle_focus(&mut self) {
        let mut ids: Vec<(u32, u32)> = self
            .windows
            .iter()
            .filter(|w| !w.minimized)
            .map(|w| (w.id, w.z))
            .collect();
        ids.sort_by_key(|p| p.1);
        if ids.is_empty() {
            return;
        }
        let pos = ids
            .iter()
            .position(|p| Some(p.0) == self.focused)
            .unwrap_or(0);
        self.focus(ids[(pos + 1) % ids.len()].0);
    }
    fn menu_rect(&self) -> Rect {
        let h = ((self.apps.len() as i32 + 2) * 24 + 16).min(self.height - BAR);
        Rect::new(4, self.height - BAR - h, 230, h)
    }
    fn context_rect(&self) -> Rect {
        Rect::new(self.pointer.0, self.pointer.1, 150, 56).intersect(&Rect::new(
            0,
            0,
            self.width,
            self.height - BAR,
        ))
    }
    pub fn render(&mut self, screen: &mut Surface) -> Vec<Rect> {
        if screen.w != self.width || screen.h != self.height {
            self.width = screen.w;
            self.height = screen.h;
            self.damage.push(Rect::new(0, 0, self.width, self.height));
        }
        if self.damage.is_empty() {
            return Vec::new();
        }
        let damage = core::mem::take(&mut self.damage);
        let mut p = screen.painter();
        draw_wallpaper(&mut p, self.width, self.height - BAR, self.background);
        // Desktop icons in the standard left column.
        for (i, a) in self.apps.iter().enumerate() {
            let x = 14;
            let y = 14 + i as i32 * 72;
            draw_app_icon(&mut p, a.id, x + 11, y, 24);
            let label = a.name;
            p.text(x, y + 32, label, color::WHITE);
        }
        let mut order: Vec<usize> = (0..self.windows.len()).collect();
        order.sort_by_key(|&i| self.windows[i].z);
        for i in order {
            let w = &mut self.windows[i];
            if w.minimized {
                continue;
            }
            let r = w.rect;
            p.fill(r, color::FACE);
            p.bevel(r, true);
            let title = if Some(w.id) == self.focused {
                color::TITLE
            } else {
                color::TITLE_INACTIVE
            };
            p.fill(
                Rect::new(r.x + BORDER, r.y + BORDER, r.w - 2 * BORDER, TITLE),
                title,
            );
            draw_app_icon(&mut p, w.app.id(), r.x + 6, r.y + 5, 14);
            p.text(r.x + 25, r.y + 5, &w.app.title(), color::TITLE_TEXT);
            for (x, s) in [
                (r.x + r.w - 72, "_"),
                (r.x + r.w - 48, "□"),
                (r.x + r.w - 24, "X"),
            ] {
                p.fill(Rect::new(x, r.y + 4, 20, 15), color::FACE);
                p.bevel(Rect::new(x, r.y + 4, 20, 15), true);
                p.text(x + 5, r.y + 3, s, color::BLACK);
            }
            p.blit(
                r.x + BORDER,
                r.y + TITLE + BORDER,
                w.surface.w,
                w.surface.h,
                &w.surface.pixels,
            );
            p.bevel(Rect::new(r.x + r.w - 12, r.y + r.h - 12, 9, 9), true);
        }
        let by = self.height - BAR;
        p.fill(Rect::new(0, by, self.width, BAR), color::FACE);
        p.bevel(Rect::new(0, by, self.width, BAR), true);
        p.fill(Rect::new(5, by + 4, 67, 20), color::FACE);
        p.bevel(Rect::new(5, by + 4, 67, 20), true);
        p.text(12, by + 6, "AION", color::BLACK);
        let mut bx = 82;
        for w in &self.windows {
            p.fill(Rect::new(bx, by + 4, 132, 20), color::FACE);
            p.bevel(Rect::new(bx, by + 4, 132, 20), Some(w.id) == self.focused);
            draw_app_icon(&mut p, w.app.id(), bx + 5, by + 5, 18);
            p.text(bx + 27, by + 6, &w.app.title(), color::BLACK);
            bx += 136;
        }
        let status_x = (self.width - self.status_text.len() as i32 * 8 - 10).max(bx + 4);
        p.text(status_x, by + 6, &self.status_text, color::BLACK);
        if self.start_open {
            let r = self.menu_rect();
            p.fill(r, color::FACE);
            p.bevel(r, true);
            for (i, a) in self.apps.iter().enumerate() {
                let iy = r.y + 4 + i as i32 * 24;
                draw_app_icon(&mut p, a.id, r.x + 8, iy, 18);
                p.text(r.x + 34, r.y + 8 + i as i32 * 24, a.name, color::BLACK);
            }
            p.text(
                r.x + 10,
                r.y + 8 + self.apps.len() as i32 * 24,
                "Shut down...",
                color::BLACK,
            );
            p.text(
                r.x + 10,
                r.y + 8 + (self.apps.len() as i32 + 1) * 24,
                "Restart...",
                color::BLACK,
            );
        }
        if self.context_open {
            let r = self.context_rect();
            p.fill(r, color::FACE);
            p.bevel(r, true);
            p.text(r.x + 10, r.y + 7, "Settings", color::BLACK);
            p.text(r.x + 10, r.y + 31, "About", color::BLACK);
        }
        // High-contrast 2x arrow cursor, drawn last for visibility at 1080p.
        let (cx, cy) = self.pointer;
        p.line(cx, cy, cx, cy + 28, color::BLACK);
        p.line(cx, cy + 28, cx + 8, cy + 21, color::BLACK);
        p.line(cx + 8, cy + 21, cx + 15, cy + 34, color::BLACK);
        p.line(cx + 15, cy + 34, cx + 21, cy + 31, color::BLACK);
        p.line(cx + 21, cy + 31, cx + 14, cy + 18, color::BLACK);
        p.line(cx + 14, cy + 18, cx + 24, cy + 17, color::BLACK);
        p.line(cx + 24, cy + 17, cx, cy, color::BLACK);
        p.line(cx + 3, cy + 6, cx + 18, cy + 16, color::WHITE);
        p.line(cx + 3, cy + 10, cx + 3, cy + 22, color::WHITE);
        p.line(cx + 4, cy + 24, cx + 9, cy + 19, color::WHITE);
        p.line(cx + 10, cy + 22, cx + 15, cy + 30, color::WHITE);
        damage
    }
}

/// A low-resolution tribute to the blue Windows 10 light-beam wallpaper.
/// Everything is drawn in coarse square pixels so it fits AION's pixel-art UI.
fn draw_wallpaper(p: &mut Painter, width: i32, height: i32, base: u32) {
    p.fill(Rect::new(0, 0, width, height), base);
    // Broad stepped rays converge behind the four-pane mark.
    let grid = 16;
    let cx = (width * 3 / 4 / grid * grid).max(grid);
    let cy = height / 2;
    for row in -9..=9 {
        let y = cy + row * grid;
        let distance = row.abs();
        let band = match distance {
            0..=2 => 0x1769d2,
            3..=5 => 0x104fa8,
            6..=9 => 0x0b3477,
            _ => continue,
        };
        let start = (cx - width / 2 + distance * grid).max(0);
        let end = (cx + width / 3 - distance * grid / 2).min(width);
        if end > start {
            p.fill(
                Rect::new(start / grid * grid, y / grid * grid, end - start, grid),
                band,
            );
        }
    }
    // Four crisp panes with a slight perspective lean, built from 16 px steps.
    let logo_w = (width / 5 / grid).clamp(7, 16) * grid;
    let logo_h = (height * 2 / 5 / grid).clamp(7, 18) * grid;
    let gap = grid;
    let left = (cx - logo_w - gap / 2).clamp(grid, (width - 2 * logo_w - gap - grid).max(grid));
    let top = ((cy - logo_h - gap / 2) / grid * grid).max(grid);
    for (pane_x, pane_y, pane_w, pane_h, shade) in [
        (left, top, logo_w, logo_h, 0x8ad7ff),
        (
            left + logo_w + gap,
            top - grid / 2,
            logo_w,
            logo_h,
            0x5cbaff,
        ),
        (left, top + logo_h + gap, logo_w, logo_h, 0x63baff),
        (
            left + logo_w + gap,
            top + logo_h + gap - grid / 2,
            logo_w,
            logo_h,
            0x3296f0,
        ),
    ] {
        for y in (pane_y..pane_y + pane_h).step_by(grid as usize) {
            let progress = (y - pane_y) / grid;
            let inset = progress * grid / 12;
            p.fill(
                Rect::new(pane_x + inset, y, pane_w - inset, grid - 2),
                shade,
            );
            p.fill(
                Rect::new(pane_x + inset, y + grid - 2, pane_w - inset, 2),
                0xd4f1ff,
            );
        }
    }
}

fn draw_app_icon(p: &mut Painter, id: &str, x: i32, y: i32, size: i32) {
    let s = size.max(16);
    let q = s / 4;
    let mid = s / 2;
    let pad = (s / 6).max(2);
    let thick = (s / 10).max(1);
    let (tile, accent) = match id {
        "browser" => (0x1769aa, 0xb8efff),
        "calculator" => (0x39485a, 0x76d4a5),
        "terminal" => (0x17251f, 0x7cf29a),
        "files" => (0x2676be, 0xffd34e),
        "editor" => (0xeef4ff, 0x3374d4),
        "settings" => (0x596579, 0xd6e1ef),
        "taskmgr" => (0x263247, 0x62d49b),
        "clock" => (0xf6f8fb, 0x3574cf),
        "about" => (0x234b9b, 0xffffff),
        _ => (0x5b6472, 0xffffff),
    };
    p.fill(Rect::new(x, y, s, s), tile);
    p.rect(Rect::new(x, y, s, s), color::BLACK);

    match id {
        "browser" => {
            // Globe with meridians and latitude lines.
            p.rect(
                Rect::new(x + pad, y + pad, s - 2 * pad, s - 2 * pad),
                accent,
            );
            p.vline(x + mid, y + pad, s - 2 * pad, tile);
            p.hline(x + pad, y + mid, s - 2 * pad, tile);
            p.line(x + pad + 1, y + q + 1, x + s - pad - 1, y + q + 1, tile);
            p.line(
                x + pad + 1,
                y + s - q - 1,
                x + s - pad - 1,
                y + s - q - 1,
                tile,
            );
        }
        "calculator" => {
            p.fill(Rect::new(x + pad, y + pad, s - 2 * pad, q), 0x101820);
            let cell = (s - 2 * pad - 2) / 3;
            for row in 0..3 {
                for col in 0..3 {
                    let bx = x + pad + col * (cell + 1);
                    let by = y + pad + q + 2 + row * (cell + 1);
                    if by + cell < y + s - 1 {
                        p.fill(
                            Rect::new(bx, by, cell, cell),
                            if row == 2 && col == 2 {
                                accent
                            } else {
                                0xb7c2ce
                            },
                        );
                    }
                }
            }
        }
        "terminal" => {
            p.line(x + pad, y + pad, x + mid, y + mid, accent);
            p.line(x + mid, y + mid, x + pad, y + s - pad, accent);
            p.fill(
                Rect::new(x + mid, y + s - pad - thick, s - mid - pad, thick),
                accent,
            );
        }
        "files" => {
            let folder_top = y + q;
            p.fill(Rect::new(x + pad, folder_top, mid - pad / 2, q), 0xffc83d);
            p.fill(
                Rect::new(x + pad, folder_top + thick, s - 2 * pad, s / 2),
                accent,
            );
            p.fill(
                Rect::new(x + pad + 2, folder_top + thick + 2, s - 2 * pad - 4, thick),
                0xffe27b,
            );
            p.fill(
                Rect::new(x + pad + 2, folder_top + thick * 2 + 3, s / 3, thick),
                0xffefad,
            );
            p.line(x + pad, folder_top, x + mid, folder_top, 0xfff0a0);
            p.line(
                x + pad,
                folder_top + thick,
                x + s - pad,
                folder_top + thick,
                0xffffbb,
            );
        }
        "editor" => {
            p.fill(Rect::new(x + q, y + pad, s - 2 * q, s - 2 * pad), 0xffffff);
            p.rect(Rect::new(x + q, y + pad, s - 2 * q, s - 2 * pad), accent);
            for row in 0..3 {
                p.hline(x + q + 2, y + q + row * thick * 3, s - 2 * q - 4, 0x8bb8ef);
            }
            p.line(x + s - q, y + mid, x + s - pad, y + s - pad, 0xe65b57);
            p.line(
                x + s - pad,
                y + s - pad,
                x + s - q + thick,
                y + s - pad - thick,
                0xe65b57,
            );
        }
        "settings" => {
            p.fill(
                Rect::new(x + mid - thick, y + pad, thick * 2, s - 2 * pad),
                accent,
            );
            p.fill(
                Rect::new(x + pad, y + mid - thick, s - 2 * pad, thick * 2),
                accent,
            );
            p.fill(
                Rect::new(x + pad + 1, y + pad + 1, thick * 2, thick * 2),
                accent,
            );
            p.fill(
                Rect::new(
                    x + s - pad - thick * 2 - 1,
                    y + pad + 1,
                    thick * 2,
                    thick * 2,
                ),
                accent,
            );
            p.fill(
                Rect::new(
                    x + pad + 1,
                    y + s - pad - thick * 2 - 1,
                    thick * 2,
                    thick * 2,
                ),
                accent,
            );
            p.fill(
                Rect::new(
                    x + s - pad - thick * 2 - 1,
                    y + s - pad - thick * 2 - 1,
                    thick * 2,
                    thick * 2,
                ),
                accent,
            );
            p.fill(Rect::new(x + mid - q / 2, y + mid - q / 2, q, q), tile);
            p.rect(
                Rect::new(x + mid - q / 2, y + mid - q / 2, q, q),
                color::WHITE,
            );
        }
        "taskmgr" => {
            p.fill(
                Rect::new(x + pad, y + pad, s - 2 * pad, s - 2 * pad),
                0xf2f5f8,
            );
            p.rect(
                Rect::new(x + pad, y + pad, s - 2 * pad, s - 2 * pad),
                0x101820,
            );
            let base = y + s - pad - 2;
            for (i, height, shade) in [
                (0, q, 0x39a96b),
                (1, mid, 0xe8b84a),
                (2, q + thick, 0xe36a5c),
            ] {
                p.fill(
                    Rect::new(x + pad + 2 + i * (q - 1), base - height, thick + 1, height),
                    shade,
                );
            }
        }
        "clock" => {
            p.fill(
                Rect::new(x + pad, y + pad, s - 2 * pad, s - 2 * pad),
                0xffffff,
            );
            p.rect(
                Rect::new(x + pad, y + pad, s - 2 * pad, s - 2 * pad),
                accent,
            );
            p.vline(x + mid, y + pad + 2, s - 2 * pad - 4, 0x8aa7c9);
            p.hline(x + pad + 2, y + mid, s - 2 * pad - 4, 0x8aa7c9);
            p.line(x + mid, y + mid, x + mid, y + q, 0x17365f);
            p.line(x + mid, y + mid, x + s - q, y + mid, 0x17365f);
            p.fill(Rect::new(x + mid - 1, y + mid - 1, 3, 3), 0xd65252);
        }
        "about" => {
            p.line(x + pad, y + s - pad, x + mid, y + pad, accent);
            p.line(x + mid, y + pad, x + s - pad, y + s - pad, accent);
            p.hline(x + q, y + mid + thick, s - 2 * q, accent);
            p.hline(x + q, y + s - pad, s - 2 * q, accent);
        }
        _ => {
            p.line(x + pad, y + pad, x + s - pad, y + s - pad, accent);
            p.line(x + s - pad, y + pad, x + pad, y + s - pad, accent);
        }
    }
}

fn resize_window(w: &mut Window, host: &mut dyn Host) {
    let cw = (w.rect.w - BORDER * 2).max(1);
    let ch = (w.rect.h - TITLE - BORDER * 2).max(1);
    w.surface.resize(cw, ch);
    w.app.event(&AppEvent::Resize { w: cw, h: ch }, host);
    let mut p = w.surface.painter();
    w.app.paint(&mut p, true);
    w.dirty = true;
}
fn clamp_rect(mut r: Rect, w: i32, h: i32) -> Rect {
    r.w = r.w.min(w).max(1);
    r.h = r.h.min(h - BAR).max(1);
    r.x = r.x.clamp(0, (w - r.w).max(0));
    r.y = r.y.clamp(0, (h - BAR - r.h).max(0));
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Dummy;
    impl App for Dummy {
        fn id(&self) -> &'static str {
            "dummy"
        }
        fn title(&self) -> alloc::string::String {
            "Placeholder".into()
        }
        fn default_size(&self) -> (i32, i32) {
            (260, 170)
        }
        fn event(&mut self, _: &AppEvent, _: &mut dyn Host) -> bool {
            true
        }
        fn paint(&mut self, p: &mut aion_gui::Painter, _: bool) {
            p.clear(color::WHITE);
            p.text(8, 8, "Placeholder app", color::BLACK);
        }
    }
    fn apps() -> Vec<AppInfo> {
        vec![AppInfo {
            id: "dummy",
            name: "Placeholder",
            create: || Box::new(Dummy),
        }]
    }
    #[test]
    fn snapshot_desktop() {
        let mut d = Desktop::new(800, 600, apps());
        d.open("dummy");
        d.open("dummy");
        d.open("dummy");
        let mut s = Surface::new(800, 600);
        let _ = d.render(&mut s);
        std::fs::create_dir_all("../../build/ui-snapshots").ok();
        std::fs::write(
            "../../build/ui-snapshots/desktop.png",
            aion_gui::png::encode(&s),
        )
        .unwrap();
        assert_eq!(d.windows.len(), 3);
    }
    #[test]
    fn opens_moves_and_closes() {
        let mut d = Desktop::new(800, 600, apps());
        let id = d.open("dummy").unwrap();
        let mut host = aion_gui::MockHost::default();
        d.handle_input(
            MouseInput {
                x: 120,
                y: 60,
                buttons: LEFT,
            },
            None,
            1,
            &mut host,
        );
        d.handle_input(
            MouseInput {
                x: 200,
                y: 120,
                buttons: LEFT,
            },
            None,
            2,
            &mut host,
        );
        assert_ne!(d.windows[0].rect.x, 64);
        d.close(id);
        assert!(d.windows.is_empty());
    }
    #[test]
    fn maximize_restore_and_window_hotkeys() {
        let mut d = Desktop::new(800, 600, apps());
        let id = d.open("dummy").unwrap();
        let rect = d.windows[0].rect;
        let mut host = aion_gui::MockHost::default();
        d.handle_input(
            MouseInput {
                x: rect.x + rect.w - 40,
                y: rect.y + 10,
                buttons: LEFT,
            },
            None,
            1,
            &mut host,
        );
        assert!(d.windows[0].maximized);
        d.handle_input(
            MouseInput {
                x: rect.x + rect.w - 40,
                y: rect.y + 10,
                buttons: 0,
            },
            None,
            2,
            &mut host,
        );
        let rect = d.windows[0].rect;
        d.handle_input(
            MouseInput {
                x: rect.x + rect.w - 40,
                y: rect.y + 10,
                buttons: LEFT,
            },
            None,
            3,
            &mut host,
        );
        assert!(!d.windows[0].maximized);
        d.handle_input(
            MouseInput {
                x: 0,
                y: 0,
                buttons: 0,
            },
            Some((0x38, None, true, false)),
            4,
            &mut host,
        );
        d.handle_input(
            MouseInput {
                x: 0,
                y: 0,
                buttons: 0,
            },
            Some((0x3e, None, true, false)),
            5,
            &mut host,
        );
        assert!(d.windows.iter().all(|w| w.id != id));
    }
}
