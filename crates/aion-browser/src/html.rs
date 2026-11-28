use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[derive(Clone, Debug)]
pub enum NodeKind {
    Element(String),
    Text(String),
}
#[derive(Clone, Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub attrs: Vec<(String, String)>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}
#[derive(Clone, Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub root: usize,
    pub title: String,
}
impl Document {
    pub fn attr(&self, n: usize, key: &str) -> Option<&str> {
        self.nodes
            .get(n)?
            .attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
    pub fn tag(&self, n: usize) -> Option<&str> {
        match &self.nodes.get(n)?.kind {
            NodeKind::Element(s) => Some(s),
            _ => None,
        }
    }
    pub fn text_content(&self, n: usize, out: &mut String) {
        if let Some(node) = self.nodes.get(n) {
            match &node.kind {
                NodeKind::Text(s) => out.push_str(s),
                NodeKind::Element(_) => {
                    for &c in &node.children {
                        self.text_content(c, out)
                    }
                }
            }
        }
    }
}
fn add(
    nodes: &mut Vec<Node>,
    kind: NodeKind,
    attrs: Vec<(String, String)>,
    parent: Option<usize>,
) -> usize {
    let id = nodes.len();
    nodes.push(Node {
        kind,
        attrs,
        parent,
        children: Vec::new(),
    });
    if let Some(p) = parent {
        if let Some(n) = nodes.get_mut(p) {
            n.children.push(id)
        }
    }
    id
}
pub fn parse_html(src: &str) -> Document {
    let input = src.as_bytes();
    let mut nodes = Vec::new();
    let root = add(
        &mut nodes,
        NodeKind::Element("document".into()),
        Vec::new(),
        None,
    );
    let mut stack = alloc::vec![root];
    let mut i = 0usize;
    let mut title = String::new();
    while i < input.len() && nodes.len() < 100_000 {
        if input[i] == b'<' {
            if input.get(i..i + 4) == Some(b"<!--") {
                i += 4;
                while i + 2 < input.len() && &input[i..i + 3] != b"-->" {
                    i += 1
                }
                i = (i + 3).min(input.len());
                continue;
            }
            if input
                .get(i..i + 9)
                .map(|s| s.eq_ignore_ascii_case(b"<!doctype"))
                .unwrap_or(false)
            {
                while i < input.len() && input[i] != b'>' {
                    i += 1
                }
                i = (i + 1).min(input.len());
                continue;
            }
            let start = i;
            i += 1;
            let closing = if input.get(i) == Some(&b'/') {
                i += 1;
                true
            } else {
                false
            };
            while input
                .get(i)
                .map(|b| b.is_ascii_whitespace())
                .unwrap_or(false)
            {
                i += 1
            }
            let ns = i;
            while input
                .get(i)
                .map(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b':')
                .unwrap_or(false)
            {
                i += 1
            }
            if ns == i {
                i = start + 1;
                let e = input[i..]
                    .iter()
                    .position(|&b| b == b'<')
                    .map(|n| i + n)
                    .unwrap_or(input.len());
                add(
                    &mut nodes,
                    NodeKind::Text(decode(&input[start..e])),
                    Vec::new(),
                    stack.last().copied(),
                );
                i = e;
                continue;
            }
            let tag = ascii_lower(&input[ns..i]);
            if closing {
                if let Some(pos) = stack.iter().rposition(|&id| {
                    nodes.get(id).and_then(|n| match &n.kind {
                        NodeKind::Element(t) => Some(t.as_str()),
                        _ => None,
                    }) == Some(tag.as_str())
                }) {
                    stack.truncate(pos.max(1));
                }
                while i < input.len() && input[i] != b'>' {
                    i += 1
                }
                i = (i + 1).min(input.len());
                continue;
            }
            if matches!(tag.as_str(), "p" | "li" | "td" | "th" | "tr" | "option") {
                if let Some(pos) = stack.iter().rposition(|&id| {
                    nodes.get(id).and_then(|n| match &n.kind {
                        NodeKind::Element(t) => Some(t.as_str()),
                        _ => None,
                    }) == Some(tag.as_str())
                }) {
                    stack.truncate(pos.max(1));
                }
            }
            let mut attrs = Vec::new();
            let mut selfclose = false;
            while i < input.len() {
                while input
                    .get(i)
                    .map(|b| b.is_ascii_whitespace())
                    .unwrap_or(false)
                {
                    i += 1
                }
                if input.get(i) == Some(&b'>') {
                    i += 1;
                    break;
                }
                if input.get(i) == Some(&b'/') && input.get(i + 1) == Some(&b'>') {
                    i += 2;
                    selfclose = true;
                    break;
                }
                let a = i;
                while input
                    .get(i)
                    .map(|b| !b.is_ascii_whitespace() && *b != b'=' && *b != b'>' && *b != b'/')
                    .unwrap_or(false)
                {
                    i += 1
                }
                if a == i {
                    i += 1;
                    continue;
                }
                let key = ascii_lower(&input[a..i]);
                while input
                    .get(i)
                    .map(|b| b.is_ascii_whitespace())
                    .unwrap_or(false)
                {
                    i += 1
                }
                let mut val = String::new();
                if input.get(i) == Some(&b'=') {
                    i += 1;
                    while input
                        .get(i)
                        .map(|b| b.is_ascii_whitespace())
                        .unwrap_or(false)
                    {
                        i += 1
                    }
                    if let Some(&q @ (b'\'' | b'"')) = input.get(i) {
                        i += 1;
                        let v = i;
                        while i < input.len() && input[i] != q {
                            i += 1
                        }
                        val = decode(&input[v..i]);
                        i = (i + 1).min(input.len())
                    } else {
                        let v = i;
                        while input
                            .get(i)
                            .map(|b| !b.is_ascii_whitespace() && *b != b'>')
                            .unwrap_or(false)
                        {
                            i += 1
                        }
                        val = decode(&input[v..i])
                    }
                }
                attrs.push((key, val));
                if attrs.len() > 128 {
                    break;
                }
            }
            let parent = stack.last().copied().unwrap_or(root);
            let id = add(
                &mut nodes,
                NodeKind::Element(tag.clone()),
                attrs,
                Some(parent),
            );
            if tag == "title" {
                let mut t = String::new();
                while i < input.len() {
                    if input
                        .get(i..i + 8)
                        .map(|s| s.eq_ignore_ascii_case(b"</title>"))
                        .unwrap_or(false)
                    {
                        i += 8;
                        break;
                    }
                    let e = input[i..]
                        .iter()
                        .position(|&b| b == b'<')
                        .map(|n| i + n)
                        .unwrap_or(input.len());
                    t.push_str(&decode(&input[i..e]));
                    i = e;
                    if i < input.len() && input[i] == b'<' {
                        i += 1;
                        while i < input.len() && input[i] != b'>' {
                            i += 1
                        }
                        i = (i + 1).min(input.len());
                        break;
                    }
                }
                title = t.trim().to_string();
                add(
                    &mut nodes,
                    NodeKind::Text(title.clone()),
                    Vec::new(),
                    Some(id),
                );
                continue;
            }
            if tag == "script" || tag == "style" {
                let needle = alloc::format!("</{}", tag);
                let mut end = i;
                while end + needle.len() <= input.len()
                    && !input[end..end + needle.len()].eq_ignore_ascii_case(needle.as_bytes())
                {
                    end += 1
                }
                if end > i {
                    add(
                        &mut nodes,
                        NodeKind::Text(String::from_utf8_lossy(&input[i..end]).into_owned()),
                        Vec::new(),
                        Some(id),
                    );
                }
                i = end;
                while i < input.len() && input[i] != b'>' {
                    i += 1
                }
                i = (i + 1).min(input.len());
                continue;
            }
            if !selfclose
                && !matches!(
                    tag.as_str(),
                    "area"
                        | "base"
                        | "br"
                        | "col"
                        | "embed"
                        | "hr"
                        | "img"
                        | "input"
                        | "link"
                        | "meta"
                        | "param"
                        | "source"
                        | "wbr"
                )
            {
                stack.push(id)
            }
        } else {
            let start = i;
            while i < input.len() && input[i] != b'<' {
                i += 1
            }
            let t = decode(&input[start..i]);
            if !t.is_empty() {
                add(
                    &mut nodes,
                    NodeKind::Text(t),
                    Vec::new(),
                    stack.last().copied(),
                );
            }
        }
    }
    Document { nodes, root, title }
}
fn ascii_lower(b: &[u8]) -> String {
    let mut s = String::new();
    for &c in b {
        s.push(
            (if c.is_ascii() {
                c.to_ascii_lowercase()
            } else {
                b'?'
            }) as char,
        )
    }
    s
}
pub fn decode(b: &[u8]) -> String {
    let raw = String::from_utf8_lossy(b);
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        let rest = &raw[i..];
        if rest.as_bytes().first() == Some(&b'&') {
            if let Some(end) = rest.find(';').filter(|&n| n < 12) {
                let name = &rest[1..end];
                let c = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" | "#39" => Some('\''),
                    "nbsp" => Some(' '),
                    "copy" => Some('©'),
                    "reg" => Some('®'),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    _ => {
                        if let Some(n) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X"))
                        {
                            u32::from_str_radix(n, 16).ok().and_then(char::from_u32)
                        } else {
                            name.strip_prefix('#')
                                .and_then(|n| n.parse::<u32>().ok())
                                .and_then(char::from_u32)
                        }
                    }
                };
                if let Some(ch) = c {
                    out.push(ch);
                    i += end + 1;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap_or('?');
        if ch == '&' {
            out.push('&')
        } else {
            out.push(ch)
        }
        i += ch.len_utf8()
    }
    out
}
