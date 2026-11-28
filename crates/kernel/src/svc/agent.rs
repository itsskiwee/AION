//! Agent tool registry used by MCP and other front ends.

use aion_abi::{
    Card, Event, EventBus, NetState, ToolCall, ToolHost, ToolResult, ToolSpec, UiCommand,
    json::{self, Value},
};
use alloc::{boxed::Box, format, string::String, vec::Vec};

pub struct AgentTools {
    notes: Vec<String>,
    network: NetState,
    pending: Vec<Event>,
    next_call_id: u64,
}

impl AgentTools {
    pub fn new() -> Self {
        Self {
            notes: Vec::new(),
            network: NetState::Offline,
            pending: Vec::new(),
            next_call_id: 1,
        }
    }

    pub fn observe(&mut self, event: &Event) {
        if let Event::Net(state) = event {
            self.network = *state;
        }
    }

    pub fn publish_pending(&mut self, bus: &mut dyn EventBus) {
        for event in self.pending.drain(..) {
            bus.publish(event);
        }
    }

    fn run(&mut self, name: &str, args: &Value) -> ToolResult {
        let result = match name {
            "system_status" => ok("AION is running"),
            "network_status" => ok(match self.network {
                NetState::Offline => "Network offline".into(),
                NetState::Connecting => "Network connecting".into(),
                NetState::Online { ip } => {
                    format!("Network online; IP {}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
                }
            }),
            "open_app" => match string_arg(args, "app") {
                Some(app) => {
                    self.pending
                        .push(Event::UiCommand(UiCommand::OpenApp(app.into())));
                    ok(format!("Opened {app}"))
                }
                None => err("missing app name"),
            },
            "close_app" => {
                self.pending.push(Event::UiCommand(UiCommand::CloseApp));
                ok("Closed app")
            }
            "show_message" => match string_arg(args, "text") {
                Some(body) => {
                    self.pending.push(Event::UiCommand(UiCommand::ShowMessage {
                        title: "VoiceOS".into(),
                        body: body.into(),
                    }));
                    ok("Displayed message")
                }
                None => err("missing message text"),
            },
            "take_note" => match string_arg(args, "text") {
                Some(note) => {
                    self.notes.push(note.into());
                    ok("Saved note")
                }
                None => err("missing note text"),
            },
            "list_notes" => ok(if self.notes.is_empty() {
                "No notes".into()
            } else {
                self.notes.join("\n")
            }),
            "set_volume" | "mute" => err("audio control is not available yet"),
            "power" | "run_program" => ToolResult {
                ok: true,
                text: "This action needs confirmation on AION".into(),
                card: Some(Card::Confirm {
                    title: "Confirm action".into(),
                    body: format!("Allow {name}?"),
                    call_id: 0,
                }),
            },
            _ => err("tool is not implemented yet"),
        };
        result
    }
}

impl Default for AgentTools {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolHost for AgentTools {
    fn specs(&self) -> Vec<ToolSpec> {
        aion_abi::tools::TOOL_SPECS.to_vec()
    }

    fn call(&mut self, mut call: ToolCall) -> ToolResult {
        call.id = self.next_call_id;
        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
        self.pending.push(Event::ToolStarted(call.clone()));
        let args = match json::parse(&call.args_json) {
            Ok(Value::Object(_)) => json::parse(&call.args_json).unwrap_or(Value::Null),
            _ => Value::Null,
        };
        let mut result = self.run(&call.name, &args);
        if let Some(Card::Confirm { call_id, .. }) = &mut result.card {
            *call_id = call.id;
        }
        self.pending.push(Event::ToolFinished {
            id: call.id,
            result: result.clone(),
        });
        result
    }
}

fn string_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    let Value::Object(fields) = args else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| {
            if let Value::String(text) = value {
                Some(text.as_str())
            } else {
                None
            }
        })
}

fn ok(text: impl Into<String>) -> ToolResult {
    ToolResult {
        ok: true,
        text: text.into(),
        card: None,
    }
}
fn err(text: impl Into<String>) -> ToolResult {
    ToolResult {
        ok: false,
        text: text.into(),
        card: None,
    }
}

pub fn create() -> Option<Box<dyn aion_abi::Service>> {
    Some(Box::new(super::Stub("agent")))
}
