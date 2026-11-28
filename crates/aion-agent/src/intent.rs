use aion_abi::{Source, json::Value};
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Intent {
    pub tool: &'static str,
    pub args: Value,
    pub confidence: u8,
    pub clarify: Option<String>,
    pub source: Source,
}
pub fn understand(text: &str) -> Option<Intent> {
    let normalized = normalize(text);
    let s = normalized.as_str();
    let found = if [
        "open notes",
        "open my notes",
        "launch notes",
        "show notes",
        "show my notes",
    ]
    .contains(&s)
    {
        Some((
            "open_app",
            object1("app", Value::String("notes".into())),
            96,
        ))
    } else if s.contains("what is my ip")
        || s.contains("whats my ip")
        || s.contains("tell me my ip")
        || s.contains("network status")
    {
        Some(("network_status", empty(), 90))
    } else if ["turn it up", "louder", "volume up", "turn volume up"].contains(&s) {
        Some(("set_volume", object1("level", Value::Number(75.0)), 92))
    } else if let Some(n) = s
        .strip_prefix("set volume to ")
        .or_else(|| s.strip_prefix("volume "))
    {
        let n = n.trim_end_matches(" percent").parse::<u8>().ok()?;
        if n > 100 {
            return None;
        }
        Some(("set_volume", object1("level", Value::Number(n as f64)), 98))
    } else if let Some(file) = s
        .strip_prefix("read file ")
        .or_else(|| s.strip_prefix("read the file "))
    {
        Some((
            "read_file",
            object1("path", Value::String(file.to_string())),
            90,
        ))
    } else if let Some(note) = s
        .strip_prefix("take a note that ")
        .or_else(|| s.strip_prefix("take a note "))
    {
        Some((
            "take_note",
            object1("text", Value::String(note.to_string())),
            95,
        ))
    } else if s == "restart" || s == "reboot" || s == "restart computer" {
        Some((
            "power",
            object1("action", Value::String("reboot".into())),
            98,
        ))
    } else if ["mute", "mute volume", "silence"].contains(&s) {
        Some(("mute", empty(), 95))
    } else if let Some(app) = s.strip_prefix("open ") {
        let app = app.strip_prefix("the ").unwrap_or(app);
        if ["files", "clock", "monitor", "settings"].contains(&app) {
            Some(("open_app", object1("app", Value::String(app.into())), 88))
        } else {
            None
        }
    } else {
        None
    };
    found.map(|(tool, args, confidence)| Intent {
        tool,
        args,
        confidence,
        clarify: None,
        source: Source::NativeVoice,
    })
}
fn normalize(t: &str) -> String {
    let mut o = String::new();
    for c in t.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == ' ' || c == '/' || c == '.' || c == '_' || c == '-' {
            o.push(c)
        } else if c == '\'' {
        } else {
            o.push(' ')
        }
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn empty() -> Value {
    Value::Object(Vec::new())
}
fn object1(k: &str, v: Value) -> Value {
    Value::Object(alloc::vec![(k.into(), v)])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn core_phrases() {
        let cases = [
            ("Open my notes", "open_app"),
            ("what's my IP?", "network_status"),
            ("louder", "set_volume"),
            ("set volume to 40 percent", "set_volume"),
            ("read the file /docs/a.txt", "read_file"),
            ("take a note that buy milk", "take_note"),
            ("reboot", "power"),
            ("mute", "mute"),
            ("open settings", "open_app"),
        ];
        for (t, tool) in cases {
            assert_eq!(understand(t).unwrap().tool, tool, "{}", t)
        }
    }
    #[test]
    fn bounds_volume() {
        assert!(understand("set volume to 150").is_none());
    }
}
