//! Desktop access to the same tool registry and handlers used by VoiceOS.
//! Owner: G5.

use alloc::string::String;

pub fn names() -> alloc::vec::Vec<String> {
    aion_abi::tools::TOOL_SPECS
        .iter()
        .map(|spec| String::from(spec.name))
        .collect()
}

pub fn call_tool(name: &str, args_json: &str) -> (bool, String) {
    match crate::svc::agent::call_desktop_tool(name, args_json) {
        result => (result.ok, result.text),
    }
}
