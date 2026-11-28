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
    let found = if let Some(expression) = calculator_expression(s) {
        Some((
            "calculate",
            object1("expression", Value::String(expression)),
            96,
        ))
    } else if [
        "open notes",
        "open my notes",
        "open the notes",
        "open the notes app",
        "open notes app",
        "launch notes",
        "launch my notes",
        "launch the notes app",
        "show notes",
        "show my notes",
        "show the notes app",
        "bring up notes",
        "bring up my notes",
        "go to notes",
        "start notes",
        "notes please",
    ]
    .contains(&s)
    {
        Some((
            "open_app",
            object1("app", Value::String("notes".into())),
            96,
        ))
    } else if [
        "aion status",
        "aion system status",
        "system status",
        "check aion status",
        "check system status",
        "how is aion",
        "how is aion doing",
        "status aion",
        "tell me aion status",
        "show system status",
        "aion report",
    ]
    .contains(&s)
    {
        Some(("system_status", empty(), 96))
    } else if s.contains("what is my ip")
        || s.contains("whats my ip")
        || s.contains("tell me my ip")
        || s.contains("network status")
    {
        Some(("network_status", empty(), 90))
    } else if [
        "turn it up",
        "louder",
        "volume up",
        "turn volume up",
        "turn the volume up",
        "increase volume",
        "increase the volume",
        "make it louder",
        "raise volume",
        "raise the volume",
        "volume higher",
        "boost volume",
        "up the volume",
        "more volume",
        "set volume higher",
    ]
    .contains(&s)
    {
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
    } else if s == "shutdown" || s == "shut down" || s == "power off" {
        Some((
            "power",
            object1("action", Value::String("shutdown".into())),
            98,
        ))
    } else if [
        "volume down",
        "turn volume down",
        "make it quieter",
        "quieter",
        "down",
    ]
    .contains(&s)
    {
        Some(("set_volume", object1("level", Value::Number(25.0)), 92))
    } else if [
        "mute",
        "mute volume",
        "silence",
        "mute the volume",
        "be quiet",
        "quiet please",
    ]
    .contains(&s)
    {
        Some(("mute", empty(), 95))
    } else if let Some(app) = s.strip_prefix("open ") {
        let app = app.strip_prefix("the ").unwrap_or(app);
        if ["files", "clock", "monitor", "settings"].contains(&app) {
            Some(("open_app", object1("app", Value::String(app.into())), 88))
        } else if edit_distance(s, "open notes") <= 2 {
            Some((
                "open_app",
                object1("app", Value::String("notes".into())),
                100 - (edit_distance(s, "open notes") * 18) as u8,
            ))
        } else {
            None
        }
    } else if [
        "files",
        "clock",
        "monitor",
        "settings",
        "browser",
        "calculator",
        "terminal",
    ]
    .contains(&s)
    {
        Some(("open_app", object1("app", Value::String(s.into())), 96))
    } else {
        let aliases = [
            ("open notes", "open_app", "notes"),
            ("aion status", "system_status", ""),
            ("system status", "system_status", ""),
            ("launch notes", "open_app", "notes"),
            ("show notes", "open_app", "notes"),
            ("open files", "open_app", "files"),
            ("open clock", "open_app", "clock"),
            ("open monitor", "open_app", "monitor"),
            ("open settings", "open_app", "settings"),
            ("what is my ip", "network_status", ""),
            ("tell me my ip", "network_status", ""),
            ("network status", "network_status", ""),
            ("turn it up", "set_volume", ""),
            ("volume up", "set_volume", ""),
            ("turn volume up", "set_volume", ""),
            ("mute", "mute", ""),
            ("restart", "power", ""),
            ("reboot", "power", ""),
        ];
        aliases
            .iter()
            .filter_map(|(phrase, tool, slot)| {
                let d = edit_distance(s, phrase);
                if d <= 2 && d > 0 {
                    let conf = 100u8.saturating_sub((d * 18) as u8);
                    let args = if slot.is_empty() {
                        empty()
                    } else {
                        object1("app", Value::String((*slot).into()))
                    };
                    Some((d, *tool, args, conf))
                } else {
                    None
                }
            })
            .min_by_key(|(distance, _, _, _)| *distance)
            .map(|(_, tool, args, confidence)| (tool, args, confidence))
    };
    found.map(|(tool, args, confidence)| Intent {
        tool,
        args,
        confidence,
        clarify: if confidence < 100 {
            Some("Did you mean that?".into())
        } else {
            None
        },
        source: Source::NativeVoice,
    })
}
fn edit_distance(a: &str, b: &str) -> usize {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(prev + usize::from(ca != cb));
            prev = old;
        }
    }
    row[b.len()]
}
fn normalize(t: &str) -> String {
    let mut o = String::new();
    for c in t.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric()
            || c == ' '
            || c == '/'
            || c == '.'
            || c == '_'
            || c == '-'
            || c == '+'
            || c == '*'
            || c == '%'
            || c == '^'
            || c == '('
            || c == ')'
        {
            o.push(c)
        } else if c == '\'' {
        } else {
            o.push(' ')
        }
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn calculator_expression(text: &str) -> Option<String> {
    let prefixes = [
        "calculate ",
        "compute ",
        "evaluate ",
        "what is ",
        "whats ",
        "what's ",
        "open calculator and do ",
        "open the calculator and do ",
        "open calc and do ",
        "open a calculator and do ",
        "open a calc and do ",
        "open calculator then do ",
        "open calc then do ",
        "open calculator and calculate ",
        "open the calculator and calculate ",
        "open a calculator and calculate ",
        "open calc and calculate ",
    ];
    let tail = prefixes
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))?;
    let spoken_math = alloc::format!(" {tail} ")
        .replace(" multiplied by ", "*")
        .replace(" divided by ", "/")
        .replace(" times ", "*")
        .replace(" plus ", "+")
        .replace(" minus ", "-")
        .replace(" zero ", " 0 ")
        .replace(" one ", " 1 ")
        .replace(" two ", " 2 ")
        .replace(" three ", " 3 ")
        .replace(" four ", " 4 ")
        .replace(" five ", " 5 ")
        .replace(" six ", " 6 ")
        .replace(" seven ", " 7 ")
        .replace(" eight ", " 8 ")
        .replace(" nine ", " 9 ")
        .replace(" ten ", " 10 ");
    let tail = spoken_math.trim();
    let tail = tail
        .strip_suffix(" please")
        .or_else(|| tail.strip_suffix(" for me"))
        .unwrap_or(tail)
        .trim();
    let start = tail.find(|c: char| c.is_ascii_digit() || c == '.' || c == '(' || c == '-')?;
    let expression = tail[start..].trim();
    if expression.is_empty()
        || !expression
            .chars()
            .all(|c| c.is_ascii_digit() || " +-*/%.^()".contains(c))
        || !expression.chars().any(|c| "+-*/%^".contains(c))
    {
        return None;
    }
    Some(expression.into())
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
    fn keyword_spotter_phrase_coverage() {
        let phrases = [
            ("open notes", "open_app"),
            ("open my notes", "open_app"),
            ("open the notes", "open_app"),
            ("open the notes app", "open_app"),
            ("open notes app", "open_app"),
            ("launch notes", "open_app"),
            ("launch my notes", "open_app"),
            ("launch the notes app", "open_app"),
            ("show notes", "open_app"),
            ("show my notes", "open_app"),
            ("show the notes app", "open_app"),
            ("bring up notes", "open_app"),
            ("bring up my notes", "open_app"),
            ("go to notes", "open_app"),
            ("start notes", "open_app"),
            ("notes please", "open_app"),
            ("turn it up", "set_volume"),
            ("louder", "set_volume"),
            ("volume up", "set_volume"),
            ("turn volume up", "set_volume"),
            ("turn the volume up", "set_volume"),
            ("increase volume", "set_volume"),
            ("increase the volume", "set_volume"),
            ("make it louder", "set_volume"),
            ("raise volume", "set_volume"),
            ("raise the volume", "set_volume"),
            ("volume higher", "set_volume"),
            ("boost volume", "set_volume"),
            ("up the volume", "set_volume"),
            ("more volume", "set_volume"),
            ("set volume higher", "set_volume"),
            ("aion status", "system_status"),
            ("aion system status", "system_status"),
            ("system status", "system_status"),
            ("check aion status", "system_status"),
            ("check system status", "system_status"),
            ("how is aion", "system_status"),
            ("how is aion doing", "system_status"),
            ("status aion", "system_status"),
            ("tell me aion status", "system_status"),
            ("show system status", "system_status"),
            ("aion report", "system_status"),
            ("mute", "mute"),
            ("mute volume", "mute"),
            ("silence", "mute"),
            ("mute the volume", "mute"),
            ("be quiet", "mute"),
            ("quiet please", "mute"),
            ("what is my ip", "network_status"),
            ("whats my ip", "network_status"),
            ("tell me my ip", "network_status"),
            ("network status", "network_status"),
            ("what is my network status", "network_status"),
            ("check network status", "network_status"),
        ];
        assert!(phrases.len() >= 50);
        for (phrase, expected) in phrases {
            assert_eq!(understand(phrase).unwrap().tool, expected, "{phrase}");
        }
        assert_eq!(understand("open notss").unwrap().tool, "open_app");
        assert_eq!(understand("aion statuz").unwrap().tool, "system_status");
    }
    #[test]
    fn bounds_volume() {
        assert!(understand("set volume to 150").is_none());
    }
}
