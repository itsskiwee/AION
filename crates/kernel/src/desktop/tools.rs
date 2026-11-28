//! AION tools for desktop apps (the terminal's `tool` command, Settings).
//! Owner: G5. Route to the same registry VoiceOS uses.

use alloc::string::String;

pub fn call_tool(name: &str, _args_json: &str) -> (bool, String) {
    (
        false,
        alloc::format!("{name}: tools are not wired to the desktop yet"),
    )
}
