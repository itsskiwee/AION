use crate::html::{Document, NodeKind};
use aion_gui::{Rect, color};
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[derive(Clone)]
pub enum Item {
    Text {
        x: i32,
        y: i32,
        text: String,
        fg: u32,
        bold: bool,
        scale: i32,
        underline: bool,
        rect: Rect,
        bg: Option<u32>,
    },
    Link {
        rect: Rect,
        url: String,
    },
    Rule {
        rect: Rect,
    },
    Box {
        rect: Rect,
        label: String,
    },
}
impl Item {
    pub fn rect_bg(&self) -> (Rect, Option<u32>) {
        match self {
            Self::Text { rect, bg, .. } => (*rect, *bg),
            Self::Link { rect, .. } | Self::Rule { rect } | Self::Box { rect, .. } => (*rect, None),
        }
    }
}
#[derive(Clone, Copy)]
struct Style {
    color: u32,
    bg: Option<u32>,
    bold: bool,
    underline: bool,
    scale: i32,
    align: bool,
    display: bool,
    display_mode: u8,
    margin: i32,
    pad: i32,
    pre: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            color: color::TEXT,
            bg: None,
            bold: false,
            underline: false,
            scale: 1,
            align: false,
            display: true,
            display_mode: 0,
            margin: 0,
            pad: 0,
            pre: false,
        }
    }
}
pub fn layout(doc: &Document, width: i32) -> (Vec<Item>, i32) {
    let mut out = Vec::new();
    let mut cx = 8;
    let mut y = 8;
    let mut line_h = 18;
    walk(
        doc,
        doc.root,
        Style::default(),
        &mut out,
        &mut cx,
        &mut y,
        &mut line_h,
        width.max(32),
        &mut Vec::new(),
        None,
    );
    if cx > 8 {
        y += line_h
    }
    (out, y + 8)
}
fn walk(
    doc: &Document,
    id: usize,
    mut st: Style,
    out: &mut Vec<Item>,
    cx: &mut i32,
    y: &mut i32,
    lh: &mut i32,
    w: i32,
    anc: &mut Vec<usize>,
    link: Option<String>,
) {
    let Some(n) = doc.nodes.get(id) else { return };
    let tag = match &n.kind {
        NodeKind::Element(t) => Some(t.as_str()),
        NodeKind::Text(_) => None,
    };
    if let Some(t) = tag {
        if matches!(t, "head" | "script" | "meta" | "link" | "style" | "title") {
            return;
        }
        let mut block = [
            "html",
            "body",
            "div",
            "p",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "ul",
            "ol",
            "li",
            "pre",
            "blockquote",
            "table",
            "tr",
            "hr",
            "center",
            "form",
        ]
        .contains(&t);
        let css = style_for(doc, id, anc);
        apply_css(&mut st, &css);
        if !st.display {
            return;
        }
        if matches!(t, "h1" | "h2") {
            st.scale = 2;
            st.bold = true;
            st.margin = 10;
        } else if matches!(t, "h3" | "h4" | "h5" | "h6") {
            st.bold = true;
            st.margin = 6;
        } else if matches!(t, "b" | "strong") {
            st.bold = true
        } else if matches!(t, "a") {
            st.color = color::LINK;
            st.underline = true
        } else if t == "pre" {
            st.pre = true
        } else if t == "center" {
            st.align = true
        } else if t == "blockquote" {
            *cx += 24
        }
        apply_css(&mut st, &css);
        if let Some(v) = attr(doc, id, "style") {
            apply_css(&mut st, v)
        }
        if !st.display {
            return;
        }
        if st.display_mode == 1 {
            block = false;
        }
        if st.display_mode == 2 {
            block = true;
        }
        if block && *cx > 8 {
            *cx = 8;
            *y += *lh;
            *lh = 18;
        }
        if block {
            *cx += st.pad;
        }
        if let Some(bg) = st.bg {
            out.push(Item::Text {
                x: 0,
                y: *y,
                text: String::new(),
                fg: st.color,
                bold: false,
                scale: 1,
                underline: false,
                rect: Rect::new(0, *y, w, 1),
                bg: Some(bg),
            })
        }
        if t == "hr" {
            *y += 8;
            out.push(Item::Rule {
                rect: Rect::new(8, *y, w - 16, 1),
            });
            *y += 10;
            return;
        }
        if t == "br" {
            *cx = 8;
            *y += *lh;
            *lh = 18;
            return;
        }
        if t == "img" {
            let alt = doc.attr(id, "alt").unwrap_or("image");
            let s = alloc::format!("[image: {}]", alt);
            out.push(Item::Box {
                rect: Rect::new(*cx, *y, ((s.len() as i32) * 8 + 10).min(w - 16), 22),
                label: s,
            });
            *cx += (alt.len() as i32 + 10) * 8 + 12;
            if *cx > w - 16 {
                *cx = 8;
                *y += 24
            }
            return;
        }
        if t == "input" || t == "button" {
            let label = doc
                .attr(id, "value")
                .or_else(|| doc.attr(id, "placeholder"))
                .unwrap_or("       ");
            out.push(Item::Box {
                rect: Rect::new(*cx, *y, (label.len() as i32 * 8 + 12).max(44), 22),
                label: label.into(),
            });
            *cx += label.len() as i32 * 8 + 16;
            return;
        }
        if matches!(t, "ul" | "ol") {
            *cx += 10;
        }
        if t == "li" {
            let bullet = if let Some(p) = n.parent {
                if doc.tag(p) == Some("ol") {
                    "1. "
                } else {
                    "* "
                }
            } else {
                "* "
            };
            emit_text(bullet, st.clone(), out, cx, y, lh, w, link.as_deref());
        }
        let next_link = if t == "a" {
            doc.attr(id, "href").map(ToString::to_string).or(link)
        } else {
            link
        };
        anc.push(id);
        for &child in &n.children {
            walk(doc, child, st, out, cx, y, lh, w, anc, next_link.clone())
        }
        anc.pop();
        if block {
            *cx = 8;
            *y += *lh + st.margin;
            *lh = 18
        }
        if t == "blockquote" {
            *cx = 8
        }
    } else if let NodeKind::Text(text) = &n.kind {
        let decoded = collapse(text, st.pre);
        if !decoded.is_empty() {
            emit_text(&decoded, st, out, cx, y, lh, w, link.as_deref())
        }
    }
}
fn emit_text(
    s: &str,
    st: Style,
    out: &mut Vec<Item>,
    cx: &mut i32,
    y: &mut i32,
    lh: &mut i32,
    w: i32,
    url: Option<&str>,
) {
    let charw = 8 * st.scale;
    if st.pre {
        let mut lines = s.split('\n').peekable();
        while let Some(line) = lines.next() {
            if !line.is_empty() {
                let width = line.chars().count() as i32 * charw;
                let x = if st.align {
                    8 + ((w - 16 - width) / 2).max(0)
                } else {
                    *cx
                };
                let r = Rect::new(x, *y, width, 16 * st.scale);
                out.push(Item::Text {
                    x,
                    y: *y,
                    text: line.into(),
                    fg: st.color,
                    bold: st.bold,
                    scale: st.scale,
                    underline: st.underline,
                    rect: r,
                    bg: st.bg,
                });
                if let Some(u) = url {
                    out.push(Item::Link {
                        rect: r,
                        url: u.into(),
                    });
                }
            }
            *cx = 8;
            if lines.peek().is_some() {
                *y += (*lh).max(18);
            }
        }
        *lh = (*lh).max(18);
        return;
    }
    let mut line = String::new();
    let mut line_width = 0;
    let flush = |line: &mut String,
                 line_width: &mut i32,
                 out: &mut Vec<Item>,
                 cx: &mut i32,
                 y: &mut i32| {
        if !line.is_empty() {
            let draw_x = if st.align && *cx <= 8 {
                *cx + ((w - 16 - *line_width) / 2).max(0)
            } else {
                *cx
            };
            let r = Rect::new(draw_x, *y, *line_width, 16 * st.scale);
            out.push(Item::Text {
                x: draw_x,
                y: *y,
                text: core::mem::take(line),
                fg: st.color,
                bold: st.bold,
                scale: st.scale,
                underline: st.underline,
                rect: r,
                bg: st.bg,
            });
            if let Some(u) = url {
                out.push(Item::Link {
                    rect: r,
                    url: u.into(),
                });
            }
            *cx = draw_x + *line_width;
            *line_width = 0;
        }
    };
    for word in s.split_inclusive(' ') {
        if word == "\n" || word.ends_with('\n') {
            let txt = word.trim_end_matches('\n');
            let ww = txt.chars().count() as i32 * charw;
            if *cx + line_width + ww > w - 8 && *cx > 8 {
                flush(&mut line, &mut line_width, out, cx, y);
                *cx = 8;
                *y += *lh;
            }
            line.push_str(txt);
            line_width += ww;
            flush(&mut line, &mut line_width, out, cx, y);
            *cx = 8;
            *y += *lh;
            continue;
        }
        let ww = word.chars().count() as i32 * charw;
        if *cx + line_width + ww > w - 8 && (*cx > 8 || line_width > 0) {
            flush(&mut line, &mut line_width, out, cx, y);
            *cx = 8;
            *y += *lh;
        }
        line.push_str(word);
        line_width += ww;
    }
    flush(&mut line, &mut line_width, out, cx, y);
    *lh = (*lh).max(16 * st.scale + 2);
}

fn collapse(s: &str, pre: bool) -> String {
    if pre {
        return s.into();
    }
    let mut o = String::new();
    let mut ws = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !ws {
                o.push(' ')
            }
            ws = true
        } else {
            o.push(c);
            ws = false
        }
    }
    o
}
fn attr<'a>(d: &'a Document, id: usize, key: &str) -> Option<&'a str> {
    d.attr(id, key)
}
fn style_for(d: &Document, id: usize, anc: &[usize]) -> String {
    let mut css = String::new();
    let Some(tag) = d.tag(id) else { return css };
    match tag {
        "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "pre"
        | "blockquote" | "table" | "tr" | "hr" | "center" | "form" => {
            css.push_str("display:block;")
        }
        "a" => css.push_str("color:blue;text-decoration:underline;"),
        _ => {}
    }
    for node_id in 0..d.nodes.len() {
        if d.tag(node_id) != Some("style") {
            continue;
        }
        let mut raw = String::new();
        d.text_content(node_id, &mut raw);
        for rule in raw.split('}') {
            let Some((sel, decl)) = rule.split_once('{') else {
                continue;
            };
            let sel = sel.trim();
            if sel.is_empty() || sel.contains(',') {
                continue;
            }
            let pieces: Vec<&str> = sel.split_whitespace().collect();
            if pieces.is_empty() || !matches_simple(d, id, pieces[pieces.len() - 1]) {
                continue;
            }
            let mut ai = anc.len();
            let mut ok = true;
            for piece in pieces[..pieces.len() - 1].iter().rev() {
                let mut found = false;
                while ai > 0 {
                    ai -= 1;
                    if matches_simple(d, anc[ai], piece) {
                        found = true;
                        break;
                    }
                }
                if !found {
                    ok = false;
                    break;
                }
            }
            if ok {
                css.push_str(decl);
                css.push(';')
            }
        }
    }
    css
}
fn matches_simple(d: &Document, id: usize, sel: &str) -> bool {
    let tag = d.tag(id).unwrap_or("");
    let (pre, hash) = sel.split_once('#').unwrap_or((sel, ""));
    let (tagpart, class) = pre.split_once('.').unwrap_or((pre, ""));
    if !tagpart.is_empty() && tagpart != "*" && tagpart != tag {
        return false;
    }
    if !hash.is_empty() && d.attr(id, "id") != Some(hash) {
        return false;
    }
    if !class.is_empty()
        && !d
            .attr(id, "class")
            .map(|s| s.split_whitespace().any(|x| x == class))
            .unwrap_or(false)
    {
        return false;
    }
    true
}
fn apply_css(st: &mut Style, s: &str) {
    for decl in s.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let v = v.trim().to_ascii_lowercase();
        match k.trim() {
            "color" => st.color = parse_color(&v).unwrap_or(st.color),
            "background" | "background-color" => st.bg = parse_color(&v),
            "font-weight" => {
                st.bold = v == "bold" || v.parse::<u16>().map(|n| n >= 600).unwrap_or(false)
            }
            "text-decoration" => st.underline = v.contains("underline"),
            "text-align" => st.align = v == "center",
            "margin" => st.margin = pixels(&v),
            "padding" => st.pad = pixels(&v),
            "display" => {
                st.display = v != "none";
                st.display_mode = match v.as_str() {
                    "block" => 2,
                    "inline" => 1,
                    _ => 0,
                };
            }
            _ => {}
        }
    }
}
fn pixels(s: &str) -> i32 {
    s.trim_end_matches("px").parse().unwrap_or(0).clamp(0, 128)
}
fn parse_color(s: &str) -> Option<u32> {
    Some(match s {
        "black" => color::BLACK,
        "white" => color::WHITE,
        "red" => 0xff0000,
        "green" => 0x008000,
        "blue" => color::LINK,
        "gray" | "grey" => 0x808080,
        "navy" => 0x000080,
        _ if s.starts_with('#') && s.len() == 7 => u32::from_str_radix(&s[1..], 16).ok()?,
        _ => return None,
    })
}
pub fn error_doc(message: &str) -> Document {
    crate::parse_html(&alloc::format!(
        "<title>Browser error</title><h2>Unable to load page</h2><p>{}</p>",
        escape(message)
    ))
}
pub fn loading_doc() -> Document {
    crate::parse_html("<h2>Loading…</h2><p>Please wait while the page loads.</p>")
}
pub fn plain_doc(text: &str) -> Document {
    crate::parse_html(&alloc::format!(
        "<title>Text document</title><pre>{}</pre>",
        escape(text)
    ))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
