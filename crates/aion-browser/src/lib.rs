//! A small, allocation-only browser for the AION desktop.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

use aion_gui::{App, AppEvent, AppInfo, Host, HttpPoll, Painter, Rect, RequestId, color};
use alloc::{boxed::Box, string::String, vec::Vec};

mod html;
mod render;

pub use html::{Document, Node, NodeKind, parse_html};

pub fn apps() -> Vec<AppInfo> {
    alloc::vec![AppInfo {
        id: "browser",
        name: "Browser",
        create: || Box::new(Browser::new())
    }]
}

const HOME: &str = "about:home";
const TOOLBAR_H: i32 = 32;
const STATUS_H: i32 = 20;

pub struct Browser {
    address: String,
    title: String,
    status: String,
    doc: Document,
    display: Vec<render::Item>,
    history: Vec<String>,
    history_pos: usize,
    request: Option<RequestId>,
    scroll: i32,
    page_h: i32,
    view_w: i32,
    view_h: i32,
    address_focus: bool,
    /// The whole address is selected: the next typed character replaces it.
    address_selected: bool,
    hover_url: String,
    mouse: (i32, i32),
    cursor: usize,
    dirty: bool,
}

impl Browser {
    pub fn new() -> Self {
        let mut b = Self {
            address: HOME.into(),
            title: "AION Browser".into(),
            status: "Ready".into(),
            doc: parse_html(home_html()),
            display: Vec::new(),
            history: Vec::new(),
            history_pos: 0,
            request: None,
            scroll: 0,
            page_h: 0,
            view_w: 640,
            view_h: 400,
            address_focus: false,
            address_selected: false,
            hover_url: String::new(),
            mouse: (0, 0),
            cursor: 0,
            dirty: true,
        };
        b.history.push(HOME.into());
        b.layout();
        b
    }
    fn layout(&mut self) {
        let out = render::layout(&self.doc, (self.view_w - 16).max(32));
        self.display = out.0;
        self.page_h = out.1;
        self.dirty = true;
        if !self.doc.title.is_empty() {
            self.title = self.doc.title.clone();
        }
    }
    fn navigate(&mut self, raw: &str, host: &mut dyn Host, add_history: bool) {
        let url = normalize_url(raw);
        if url.is_empty() {
            return;
        }
        self.request = None;
        self.scroll = 0;
        self.address = url.clone();
        self.hover_url.clear();
        if add_history {
            self.history.truncate(self.history_pos + 1);
            self.history.push(url.clone());
            self.history_pos = self.history.len() - 1;
        }
        if url == HOME || url == "about:help" || url.starts_with("about:search?") {
            self.doc = parse_html(match url.as_str() {
                "about:help" => help_html(),
                x if x.starts_with("about:search?") => search_html(),
                _ => home_html(),
            });
            self.status = if url.starts_with("about:search?") {
                "Search requires HTTPS support".into()
            } else {
                "Done".into()
            };
            self.layout();
            return;
        }
        if let Some(path) = url.strip_prefix("file://") {
            match host.read_file(path) {
                Ok(bytes) => self.load_bytes(bytes, &url),
                Err(e) => {
                    self.doc = render::error_doc(&e);
                    self.status = e;
                    self.layout();
                }
            }
            return;
        }
        match host.http_request("GET", &url, &[], &[]) {
            Ok(id) => {
                self.request = Some(id);
                self.doc = render::loading_doc();
                self.status = "Loading…".into();
                self.layout();
            }
            Err(e) => {
                self.doc = render::error_doc(&e);
                self.status = e;
                self.layout();
            }
        }
    }
    fn load_bytes(&mut self, bytes: Vec<u8>, final_url: &str) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        self.doc = if text.trim_start().starts_with('<') {
            parse_html(&text)
        } else {
            render::plain_doc(&text)
        };
        self.address = final_url.into();
        self.status = "Done".into();
        self.request = None;
        self.layout();
    }
    fn back(&mut self, host: &mut dyn Host) {
        if self.history_pos > 0 {
            self.history_pos -= 1;
            let u = self.history[self.history_pos].clone();
            self.navigate(&u, host, false);
        }
    }
    fn forward(&mut self, host: &mut dyn Host) {
        if self.history_pos + 1 < self.history.len() {
            self.history_pos += 1;
            let u = self.history[self.history_pos].clone();
            self.navigate(&u, host, false);
        }
    }
    fn max_scroll(&self) -> i32 {
        (self.page_h - self.view_h).max(0)
    }
    fn scroll_by(&mut self, d: i32) {
        self.scroll = (self.scroll + d).clamp(0, self.max_scroll());
        self.dirty = true;
    }
    fn link_at(&self, x: i32, y: i32) -> Option<&str> {
        self.display.iter().find_map(|i| match i {
            render::Item::Link { rect, url, .. } if rect.contains(x, y + self.scroll) => {
                Some(url.as_str())
            }
            _ => None,
        })
    }
    fn paint_page(&self, p: &mut Painter) {
        let page = Rect::new(
            4,
            TOOLBAR_H,
            (self.view_w - 8).max(0),
            (self.view_h - TOOLBAR_H - STATUS_H).max(0),
        );
        let mut q = p.sub(page);
        q.clear(color::WHITE);
        for item in &self.display {
            let (r, bg) = item.rect_bg();
            if r.y + r.h < self.scroll || r.y > self.scroll + page.h {
                continue;
            }
            if let Some(c) = bg {
                q.fill(Rect::new(r.x, r.y - self.scroll, r.w, r.h), c);
            }
            match item {
                render::Item::Text {
                    x,
                    y,
                    text,
                    fg,
                    bold,
                    scale,
                    underline,
                    ..
                } => {
                    let yy = *y - self.scroll;
                    if *scale == 2 {
                        for (n, ch) in text.chars().enumerate() {
                            let xx = *x + n as i32 * 16;
                            let glyph = if ch.is_ascii() { ch as u8 } else { b'?' };
                            for dy in 0..16 {
                                for dx in 0..8 {
                                    let bit = aion_gui::FONT[glyph as usize * 16 + dy]
                                        & (0x80 >> dx)
                                        != 0;
                                    if bit {
                                        q.fill(
                                            Rect::new(xx + dx as i32 * 2, yy + dy as i32 * 2, 2, 2),
                                            *fg,
                                        );
                                    }
                                }
                            }
                        }
                    } else {
                        q.text(*x, yy, text, *fg);
                        if *bold {
                            q.text(*x + 1, yy, text, *fg);
                        }
                        if *underline {
                            q.hline(*x, yy + 15, aion_gui::text_width(text), *fg);
                        }
                    }
                }
                render::Item::Rule { rect } => {
                    q.hline(rect.x, rect.y - self.scroll, rect.w, color::SHADOW)
                }
                render::Item::Box { rect, label } => {
                    let rr = Rect::new(rect.x, rect.y - self.scroll, rect.w, rect.h);
                    q.fill(rr, color::FACE);
                    q.bevel(rr, true);
                    q.text(rr.x + 4, rr.y + 2, label, color::TEXT);
                }
                render::Item::Link { .. } => {}
            }
        }
    }
}
impl Default for Browser {
    fn default() -> Self {
        Self::new()
    }
}
impl App for Browser {
    fn id(&self) -> &'static str {
        "browser"
    }
    fn title(&self) -> String {
        self.title.clone()
    }
    fn default_size(&self) -> (i32, i32) {
        (720, 520)
    }
    fn event(&mut self, ev: &AppEvent, host: &mut dyn Host) -> bool {
        match ev {
            AppEvent::Resize { w, h } => {
                self.view_w = *w;
                self.view_h = *h;
                self.layout();
                true
            }
            AppEvent::Navigate(url) => {
                self.address_focus = false;
                self.navigate(url, host, true);
                true
            }
            AppEvent::Tick { .. } => {
                if let Some(id) = self.request {
                    match host.http_poll(id) {
                        HttpPoll::Pending => return false,
                        HttpPoll::Done(resp) => {
                            let u = if resp.url.is_empty() {
                                self.address.clone()
                            } else {
                                resp.url
                            };
                            self.load_bytes(resp.body, &u);
                        }
                        HttpPoll::Failed(e) => {
                            self.status = e.clone();
                            self.doc = render::error_doc(&e);
                            self.request = None;
                            self.layout();
                        }
                    }
                    true
                } else {
                    false
                }
            }
            AppEvent::Key {
                code,
                ch,
                pressed: true,
                ctrl,
                ..
            } => {
                if *ctrl && (*ch == Some('l') || *ch == Some('L')) {
                    self.address_focus = true;
                    self.address_selected = true;
                    self.cursor = self.address.len();
                    self.dirty = true;
                    return true;
                }
                if self.address_focus {
                    // Typing or Backspace over a selected address replaces it;
                    // Home/End/arrows just drop the selection.
                    if self.address_selected {
                        self.address_selected = false;
                        let typed = ch.is_some_and(|c| c.is_ascii_graphic() || c == ' ');
                        if typed || *code == 0x0e {
                            self.address.clear();
                            self.cursor = 0;
                            if *code == 0x0e {
                                self.dirty = true;
                                return true;
                            }
                        }
                    }
                    match *code {
                        0x1c => {
                            self.address_focus = false;
                            let s = self.address.clone();
                            self.navigate(&s, host, true);
                        }
                        0x0e => {
                            if self.cursor > 0 {
                                self.address.remove(self.cursor - 1);
                                self.cursor -= 1;
                            }
                        }
                        0x47 => self.cursor = 0,
                        0x4f => self.cursor = self.address.len(),
                        _ => {
                            if let Some(c) = ch {
                                if c.is_ascii_graphic() || *c == ' ' {
                                    self.address.insert(self.cursor, *c);
                                    self.cursor += 1;
                                }
                            }
                        }
                    }
                    self.dirty = true;
                    return true;
                }
                match *code {
                    0x3f => {
                        let u = self.address.clone();
                        self.navigate(&u, host, false);
                        true
                    }
                    0x48 => {
                        self.scroll_by(-32);
                        true
                    }
                    0x50 => {
                        self.scroll_by(32);
                        true
                    }
                    0x49 => {
                        self.scroll_by(-self.view_h);
                        true
                    }
                    0x51 => {
                        self.scroll_by(self.view_h);
                        true
                    }
                    0x39 => {
                        self.scroll_by(self.view_h - 24);
                        true
                    }
                    0x47 => {
                        self.scroll = 0;
                        self.dirty = true;
                        true
                    }
                    0x4f => {
                        self.scroll = self.max_scroll();
                        self.dirty = true;
                        true
                    }
                    _ => false,
                }
            }
            AppEvent::Wheel(d) => {
                self.scroll_by(d.saturating_mul(48));
                true
            }
            AppEvent::MouseMove { x, y, .. } => {
                self.mouse = (*x, *y);
                let u = self.link_at(*x - 4, *y - TOOLBAR_H);
                self.hover_url = u.unwrap_or("").into();
                self.dirty = true;
                true
            }
            AppEvent::MouseDown { x, y, button } if *button == aion_gui::LEFT => {
                if *y < TOOLBAR_H {
                    if *x < 36 {
                        self.back(host);
                        return true;
                    }
                    if *x < 68 {
                        self.forward(host);
                        return true;
                    }
                    if *x < 100 {
                        let u = self.address.clone();
                        self.navigate(&u, host, false);
                        return true;
                    }
                    if *x < 132 {
                        self.navigate(HOME, host, true);
                        return true;
                    }
                    if *x >= self.view_w - 48 {
                        let s = self.address.clone();
                        self.navigate(&s, host, true);
                        return true;
                    }
                    // First click selects the whole address (like any browser).
                    self.address_selected = !self.address_focus;
                    self.address_focus = true;
                    self.cursor = self.address.len();
                    self.dirty = true;
                    return true;
                }
                if *x >= self.view_w - 12 && *y >= TOOLBAR_H && *y < self.view_h - STATUS_H {
                    let track_h = (self.view_h - TOOLBAR_H - STATUS_H).max(1);
                    self.scroll = ((*y - TOOLBAR_H) * self.max_scroll() / track_h)
                        .clamp(0, self.max_scroll());
                    return true;
                }
                if let Some(u) = self.link_at(*x - 4, *y - TOOLBAR_H) {
                    let full = resolve_url(&self.address, u);
                    self.navigate(&full, host, true);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
    fn paint(&mut self, p: &mut Painter, _focused: bool) {
        if self.view_w != p.width() || self.view_h != p.height() {
            self.view_w = p.width();
            self.view_h = p.height();
            self.layout()
        }
        p.clear(color::FACE);
        p.fill(Rect::new(0, 0, self.view_w, TOOLBAR_H), color::FACE);
        let buttons = [("<", 4), (">", 36), ("R", 68), ("H", 100)];
        for (label, x) in buttons {
            let r = Rect::new(x, 4, 28, 24);
            p.bevel(r, true);
            p.text(x + 9, 8, label, color::TEXT);
        }
        let ar = Rect::new(132, 4, (self.view_w - 180).max(48), 24);
        p.fill(ar, color::WHITE);
        p.bevel(ar, false);
        if self.address_focus && self.address_selected {
            p.text_bg(
                ar.x + 4,
                8,
                &self.address,
                color::SELECTION_TEXT,
                color::SELECTION,
            );
        } else {
            p.text(ar.x + 4, 8, &self.address, color::TEXT);
        }
        if self.address_focus && !self.address_selected {
            let cx = ar.x
                + 4
                + aion_gui::text_width(&self.address[..self.cursor.min(self.address.len())]);
            p.vline(cx, 7, 17, color::BLACK);
        }
        let go = Rect::new(self.view_w - 44, 4, 40, 24);
        p.bevel(go, true);
        p.text(go.x + 11, 8, "Go", color::TEXT);
        self.paint_page(p);
        let sy = self.view_h - STATUS_H;
        p.hline(0, sy, self.view_w, color::SHADOW);
        let status = if !self.hover_url.is_empty() {
            &self.hover_url
        } else {
            &self.status
        };
        p.text(4, sy + 2, status, color::TEXT);
        if self.max_scroll() > 0 {
            let x = self.view_w - 10;
            let track = Rect::new(x, TOOLBAR_H, 8, self.view_h - TOOLBAR_H - STATUS_H);
            p.fill(track, color::FACE);
            p.bevel(track, false);
            let thumb_h = (track.h * track.h / self.page_h).max(18);
            let y = track.y + (track.h - thumb_h) * self.scroll / self.max_scroll();
            p.fill(Rect::new(x + 1, y, 6, thumb_h), color::SHADOW);
        }
        self.dirty = false;
    }
}

fn normalize_url(s: &str) -> String {
    let s = s.trim();
    if s.contains("://") || s.starts_with("about:") || s.starts_with("file://") {
        s.into()
    } else if s.split_whitespace().count() > 1 || !s.contains('.') {
        let mut q = String::from("about:search?q=");
        for b in s.bytes() {
            if b == b' ' {
                q.push('+')
            } else if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                q.push(b as char)
            } else {
                q.push_str("%20")
            }
        }
        q
    } else {
        alloc::format!("http://{}/", s)
    }
}
fn resolve_url(base: &str, href: &str) -> String {
    if href.contains("://") || href.starts_with("about:") || href.starts_with("file://") {
        return href.into();
    }
    let Some(scheme) = base.find("://") else {
        return href.into();
    };
    let authority_end = base[scheme + 3..]
        .find('/')
        .map(|n| scheme + 3 + n)
        .unwrap_or(base.len());
    if href.starts_with('/') {
        return alloc::format!("{}{}", &base[..authority_end], href);
    }
    if authority_end == base.len() {
        return alloc::format!("{}/{}", base, href);
    }
    let dir_end = base.rfind('/').unwrap_or(authority_end - 1);
    alloc::format!("{}/{}", &base[..dir_end], href)
}

fn home_html() -> &'static str {
    "<title>AION Browser</title><h1>AION Browser</h1><p>Welcome to the AION web.</p><p>Test sites:</p><ul><li><a href=\"http://example.com\">Example Domain</a></li><li><a href=\"http://info.cern.ch\">info.cern.ch</a></li><li><a href=\"http://neverssl.com\">NeverSSL</a></li><li><a href=\"about:help\">Help</a></li></ul>"
}
fn help_html() -> &'static str {
    "<title>Browser Help</title><h1>AION Browser Help</h1><p>Enter a web address in the toolbar. Use Back, Forward, Reload and Home to navigate.</p><p>Use Ctrl+L to focus the address field. Scroll with the wheel, arrow keys, Page Up/Down, Space, Home and End.</p>"
}
fn search_html() -> &'static str {
    "<title>Search</title><h1>Search unavailable</h1><p>Web search requires HTTPS support. You can enter a full website address in the address bar.</p>"
}

#[cfg(test)]
mod tests {
    use super::*;
    use aion_gui::{Surface, render_app};
    fn snap(name: &str, s: &Surface) {
        std::fs::create_dir_all("../../build/ui-snapshots").ok();
        std::fs::write(
            alloc::format!("../../build/ui-snapshots/{name}.png"),
            aion_gui::png::encode(s),
        )
        .unwrap();
    }
    fn paint(b: &mut Browser, name: &str) {
        let mut s = Surface::new(720, 520);
        {
            let mut p = s.painter();
            b.paint(&mut p, true)
        }
        snap(name, &s)
    }
    #[test]
    fn browser_home_snapshot() {
        let mut b = Browser::new();
        paint(&mut b, "browser-home");
        assert_eq!(b.address, HOME);
    }
    #[test]
    fn example_and_wiki_snapshots() {
        let mut b = Browser::new();
        let mut h = aion_gui::MockHost::default();
        let example = "<title>Example Domain</title><h1>Example Domain</h1><p>This domain is for use in illustrative examples in documents.</p><p><a href=\"https://www.iana.org/domains/example\">More information...</a></p>";
        h.http.push((
            "http://example.com".into(),
            aion_gui::HttpResponse {
                status: 200,
                body: example.as_bytes().to_vec(),
                url: "http://example.com".into(),
                ..Default::default()
            },
        ));
        b.navigate("http://example.com", &mut h, true);
        b.event(&AppEvent::Tick { now_ns: 0 }, &mut h);
        paint(&mut b, "browser-example");
        assert!(b.title().contains("Example Domain"));
        let wiki = "<title>Earth - Encyclopedia</title><h1>Earth</h1><p><b>Earth</b> is the third planet from the Sun and the only astronomical object known to harbor life.</p><h2>History</h2><p>Earth formed over 4.5 billion years ago. Its surface is divided into continents and oceans.</p><h2>See also</h2><ul><li><a href=\"/wiki/Solar_System\">Solar System</a></li><li>Moon</li></ul>";
        h.http.push((
            "http://example.test/wiki/Earth".into(),
            aion_gui::HttpResponse {
                status: 200,
                body: wiki.as_bytes().to_vec(),
                url: "http://example.test/wiki/Earth".into(),
                ..Default::default()
            },
        ));
        b.navigate("http://example.test/wiki/Earth", &mut h, true);
        b.event(&AppEvent::Tick { now_ns: 1 }, &mut h);
        paint(&mut b, "browser-wiki");
    }
    #[test]
    fn tokenizer_handles_malformed_html_and_entities() {
        let d = parse_html(
            "<!doctype html><!-- c --><p a=unquoted>one &amp; two<p title='x'>three<li>A<li>B<script>if (x < y) {}</script><style>p { color: red }</style>",
        );
        assert!(d.nodes.len() < 30);
        let mut t = String::new();
        d.text_content(d.root, &mut t);
        assert!(t.contains("one & two"));
        assert!(t.contains("if (x < y)"));
    }
    #[test]
    fn parses_and_lays_out_200kb_page() {
        let mut input = String::from("<title>Large</title><h1>Large test</h1><p>");
        for _ in 0..6_200 {
            input.push_str("A readable sentence with words. ")
        }
        input.push_str("</p>");
        let start = std::time::Instant::now();
        let d = parse_html(&input);
        let (items, h) = render::layout(&d, 640);
        assert!(!items.is_empty() && h > 1000);
        assert!(
            start.elapsed().as_millis() < 100,
            "took {:?}",
            start.elapsed()
        );
    }
    #[test]
    fn pre_lines_do_not_wrap_and_center_aligns() {
        let d = parse_html("<center><p>Centered</p></center><pre>01234567890123456789</pre>");
        let (items, _) = render::layout(&d, 120);
        let centered = items
            .iter()
            .find_map(|i| match i {
                render::Item::Text { text, x, .. } if text == "Centered" => Some(*x),
                _ => None,
            })
            .unwrap();
        let pre_width = items
            .iter()
            .find_map(|i| match i {
                render::Item::Text { text, rect, .. } if text.starts_with("012345") => Some(rect.w),
                _ => None,
            })
            .unwrap();
        assert!(centered > 8);
        assert!(pre_width > 64);
    }
    #[test]
    fn relative_links_resolve_from_bare_hosts_and_paths() {
        assert_eq!(
            resolve_url("http://example.com", "next"),
            "http://example.com/next"
        );
        assert_eq!(
            resolve_url("http://example.com/a/page", "next"),
            "http://example.com/a/next"
        );
        assert_eq!(
            resolve_url("http://example.com/a/page", "/next"),
            "http://example.com/next"
        );
    }
    #[test]
    fn plain_words_become_search_page() {
        let mut b = Browser::new();
        let mut h = aion_gui::MockHost::default();
        b.navigate("rust browser", &mut h, true);
        assert!(b.address.starts_with("about:search?q="));
        assert!(b.status.contains("HTTPS"));
    }
    #[test]
    fn registry_has_browser() {
        assert_eq!(apps()[0].id, "browser");
        let _ = render_app(&mut Browser::new(), true);
    }
}
