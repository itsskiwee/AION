//! Agent tool registry used by MCP and other front ends.

use aion_abi::{
    Card, Event, EventBus, NetState, ToolCall, ToolHost, ToolResult, ToolSpec, UiCommand,
    json::{self, Value},
};
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

pub struct AgentTools {
    notes: Vec<String>,
    network: NetState,
    pending: Vec<Event>,
    next_call_id: u64,
    pending_confirmation: Option<ToolCall>,
    pending_power: Option<(u64, PowerAction)>,
}

#[derive(Clone, Copy)]
enum PowerAction {
    Reboot,
    Shutdown,
}

impl AgentTools {
    pub fn new() -> Self {
        Self {
            notes: Vec::new(),
            network: NetState::Offline,
            pending: Vec::new(),
            next_call_id: 1,
            pending_confirmation: None,
            pending_power: None,
        }
    }

    pub fn observe(&mut self, event: &Event) {
        if let Event::Net(state) = event {
            self.network = *state;
        }
        if let Event::ConfirmAnswer { call_id, yes } = event
            && let Some(call) = self.pending_confirmation.take()
        {
            if call.id == *call_id {
                if *yes {
                    self.execute_and_finish(call);
                } else {
                    self.pending.push(Event::ToolFinished {
                        id: call.id,
                        result: err("Action canceled"),
                    });
                }
            } else {
                self.pending_confirmation = Some(call);
            }
        }
    }

    pub fn route_text(&mut self, text: &str, source: aion_abi::Source) {
        if source == aion_abi::Source::Palette {
            self.route_palette(text);
            return;
        }
        self.log_input(text, source);
        let Some(intent) = aion_agent::intent::understand(text) else {
            return;
        };
        let call = ToolCall {
            id: self.next_call_id,
            name: intent.tool.into(),
            args_json: json::stringify(&intent.args),
            source,
        };
        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
        if intent.confidence < 80 {
            self.pending_confirmation = Some(call.clone());
            self.pending.push(Event::ToolStarted(call.clone()));
            self.pending.push(Event::ToolFinished {
                id: call.id,
                result: ToolResult {
                    ok: true,
                    text: intent
                        .clarify
                        .unwrap_or_else(|| "Confirm this action".into()),
                    card: Some(Card::Confirm {
                        title: "Confirm voice command".into(),
                        body: format!("Did you mean {}?", call.name),
                        call_id: call.id,
                    }),
                },
            });
        } else {
            let _ = self.call(call);
        }
    }

    fn route_palette(&mut self, text: &str) {
        let input = text.trim();
        let lower = input.to_ascii_lowercase();
        let call = if lower == "help" {
            Some(("help", Value::Object(Vec::new())))
        } else if lower == "status" {
            Some(("system_status", Value::Object(Vec::new())))
        } else if lower == "notes" {
            Some(("list_notes", Value::Object(Vec::new())))
        } else if lower == "mute" {
            Some(("mute", Value::Object(Vec::new())))
        } else if lower == "reboot" {
            Some(("power", object1("action", Value::String("reboot".into()))))
        } else if let Some(app) = lower.strip_prefix("open ") {
            if ["notes", "files", "clock", "monitor", "settings"].contains(&app) {
                Some(("open_app", object1("app", Value::String(app.into()))))
            } else {
                None
            }
        } else if let Some(note) = input
            .strip_prefix("note ")
            .or_else(|| input.strip_prefix("Note "))
        {
            (!note.trim().is_empty())
                .then(|| ("take_note", object1("text", Value::String(note.into()))))
        } else if let Some(level) = lower.strip_prefix("volume ") {
            level
                .parse::<u8>()
                .ok()
                .filter(|level| *level <= 100)
                .map(|level| ("set_volume", object1("level", Value::Number(level as f64))))
        } else {
            aion_agent::intent::understand(input).map(|intent| (intent.tool, intent.args))
        };
        if let Some((name, args)) = call {
            let tool_call = ToolCall {
                id: 0,
                name: name.into(),
                args_json: json::stringify(&args),
                source: aion_abi::Source::Palette,
            };
            let _ = self.call(tool_call);
        } else {
            let id = self.next_call_id;
            self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
            let call = ToolCall {
                id,
                name: alloc::format!("palette: {}", first_line(input, 42)),
                args_json: json::stringify(&Value::String(input.into())),
                source: aion_abi::Source::Palette,
            };
            self.pending.push(Event::ToolStarted(call));
            self.pending.push(Event::ToolFinished {
                id,
                result: err("I didn't understand. Type help."),
            });
        }
    }

    fn answer_confirmation(&mut self, text: &str) {
        let answer = match text.trim().to_ascii_lowercase().as_str() {
            "yes" | "yeah" | "yep" | "confirm" => Some(true),
            "no" | "nope" | "cancel" => Some(false),
            _ => None,
        };
        if let (Some(yes), Some(call)) = (answer, self.pending_confirmation.as_ref()) {
            self.pending.push(Event::ConfirmAnswer {
                call_id: call.id,
                yes,
            });
        }
    }

    fn log_input(&mut self, text: &str, source: aion_abi::Source) {
        let id = self.next_call_id;
        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
        let (label, shown) = match source {
            aion_abi::Source::VoiceOs => ("mcp", text),
            aion_abi::Source::Palette => ("palette", text),
            aion_abi::Source::NativeVoice => ("voice", text),
        };
        let call = ToolCall {
            id,
            name: alloc::format!("{label}: {}", first_line(text, 42)),
            args_json: aion_abi::json::stringify(&Value::String(shown.into())),
            source,
        };
        self.pending.push(Event::ToolStarted(call));
        self.pending.push(Event::ToolFinished {
            id,
            result: ok(format_result(&format!("Received {label} command",))),
        });
    }

    pub fn publish_pending(&mut self, bus: &mut dyn EventBus) {
        for event in self.pending.drain(..) {
            bus.publish(event);
        }
    }

    fn run_due_power(&mut self, now_ns: u64) {
        if let Some((deadline, action)) = self.pending_power
            && now_ns >= deadline
        {
            self.pending_power = None;
            match action {
                PowerAction::Reboot => crate::platform::reboot(),
                PowerAction::Shutdown => crate::platform::shutdown(),
            }
        }
    }

    fn execute_and_finish(&mut self, call: ToolCall) -> ToolResult {
        let args = match json::parse(&call.args_json) {
            Ok(Value::Object(_)) => json::parse(&call.args_json).unwrap_or(Value::Null),
            _ => Value::Null,
        };
        let mut result = self.run(&call.name, &args);
        result.text = format_result(&result.text);
        self.pending.push(Event::ToolFinished {
            id: call.id,
            result: result.clone(),
        });
        result
    }

    fn run(&mut self, name: &str, args: &Value) -> ToolResult {
        let result = match name {
            "help" => {
                let body = "Commands: help, status, notes, open <app>, note <text>, volume <0-100>, mute, reboot";
                self.pending.push(Event::UiCommand(UiCommand::ShowMessage {
                    title: "HELP".into(),
                    body: body.into(),
                }));
                ok(body)
            }
            "system_status" => ok("AION is running"),
            "network_status" => ok(match self.network {
                NetState::Offline => "Network offline".into(),
                NetState::Connecting => "Network connecting".into(),
                NetState::Online { ip } => {
                    format!("Network online; IP {}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
                }
            }),
            "list_files" => match string_arg(args, "path") {
                Some(path) => match crate::boot_files::Volume::open() {
                    Ok(volume) => match volume.list_entries(path.as_bytes()) {
                        Ok(entries) => {
                            self.pending
                                .push(Event::UiCommand(UiCommand::ShowFiles(entries.clone())));
                            let text = entries
                                .iter()
                                .map(|(name, size)| format!("{name}  {size} bytes"))
                                .collect::<Vec<_>>()
                                .join("\n");
                            ok(if text.is_empty() {
                                "Directory is empty".into()
                            } else {
                                text
                            })
                        }
                        Err(error) => err(format!("Could not list {path}: {error:?}")),
                    },
                    Err(error) => err(format!("Filesystem unavailable: {error:?}")),
                },
                None => err("missing path"),
            },
            "read_file" => match string_arg(args, "path") {
                Some(path) => match crate::boot_files::Volume::open() {
                    Ok(volume) => {
                        let mut output = [0u8; 4096];
                        match volume.read_file(path.as_bytes(), &mut output) {
                            Ok(length) => ok(core::str::from_utf8(&output[..length])
                                .unwrap_or("File is not UTF-8 text")
                                .to_string()),
                            Err(error) => err(format!("Could not read {path}: {error:?}")),
                        }
                    }
                    Err(error) => err(format!("Filesystem unavailable: {error:?}")),
                },
                None => err("missing path"),
            },
            "search_files" => match string_arg(args, "query") {
                Some(query) => match crate::boot_files::Volume::open() {
                    Ok(volume) => {
                        let mut output = [0u8; 4096];
                        match volume.list(b"/", &mut output) {
                            Ok(length) => {
                                let names = core::str::from_utf8(&output[..length]).unwrap_or("");
                                let matches: Vec<&str> =
                                    names.lines().filter(|name| name.contains(query)).collect();
                                ok(if matches.is_empty() {
                                    "No matching names in /".into()
                                } else {
                                    matches.join("\n")
                                })
                            }
                            Err(error) => err(format!("Could not search /: {error:?}")),
                        }
                    }
                    Err(error) => err(format!("Filesystem unavailable: {error:?}")),
                },
                None => err("missing query"),
            },
            "open_app" => match string_arg(args, "app") {
                Some(app)
                    if [
                        "calculator",
                        "terminal",
                        "browser",
                        "files",
                        "editor",
                        "settings",
                        "taskmgr",
                        "clock",
                        "about",
                        "notes",
                        "monitor",
                    ]
                    .contains(&app) =>
                {
                    self.pending
                        .push(Event::UiCommand(UiCommand::OpenApp(app.into())));
                    if app == "files"
                        && let Ok(volume) = crate::boot_files::Volume::open()
                    {
                        match volume.list_entries(b"/") {
                            Ok(entries) => self
                                .pending
                                .push(Event::UiCommand(UiCommand::ShowFiles(entries))),
                            Err(error) => {
                                self.pending.push(Event::UiCommand(UiCommand::ShowMessage {
                                    title: "FILES".into(),
                                    body: format!("Could not read boot volume: {error:?}"),
                                }))
                            }
                        }
                    }
                    ok(format!("Opened {app}"))
                }
                Some(_) => err("unknown app"),
                None => err("missing app name"),
            },
            "calculate" => match string_arg(args, "expression") {
                Some(expression) => match aion_apps_tools::expr::eval(expression) {
                    Ok(value) => {
                        let answer = aion_apps_tools::expr::format(value);
                        self.pending
                            .push(Event::UiCommand(UiCommand::Calculate(answer.clone())));
                        ok(format!("{expression} = {answer}"))
                    }
                    Err(error) => err(format!("{}", error.message())),
                },
                None => err("missing expression"),
            },
            "close_app" => {
                let app = string_arg(args, "app").unwrap_or("");
                self.pending
                    .push(Event::UiCommand(UiCommand::CloseApp(app.into())));
                ok(if app.is_empty() {
                    "Closed the focused app".into()
                } else {
                    format!("Closed {app}")
                })
            }
            "browse" => match string_arg(args, "url") {
                Some(url) => {
                    self.pending
                        .push(Event::UiCommand(UiCommand::Browse(url.into())));
                    ok(format!("Opened {url} in AION's browser"))
                }
                None => err("missing url"),
            },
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
            "get_screen" => ok(crate::svc::ui::screen_description()),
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
            "set_volume" => match number_arg(args, "level") {
                Some(level) => {
                    super::audio::set_volume(level);
                    ok(format!("Volume set to {level}"))
                }
                None => err("level must be an integer from 0 to 100"),
            },
            "mute" => {
                super::audio::set_volume(0);
                ok("Muted")
            }
            "speak" => match string_arg(args, "text") {
                Some(text) => {
                    super::audio::play_earcon(aion_audio::dsp::Earcon::Success);
                    ok(format!("Spoke: {text}"))
                }
                None => err("missing text"),
            },
            "type_text" => match string_arg(args, "text") {
                Some(text) => {
                    self.pending
                        .push(Event::UiCommand(UiCommand::Type(text.into())));
                    ok("Typed into the focused AION app")
                }
                None => err("missing text"),
            },
            "ui_scroll" => {
                let direction = string_arg(args, "direction");
                let amount = number_arg(args, "amount").unwrap_or(1).max(1) as i32;
                match direction {
                    Some("up") => {
                        self.pending
                            .push(Event::UiCommand(UiCommand::Scroll(-amount)));
                        ok("Scrolled up")
                    }
                    Some("down") => {
                        self.pending
                            .push(Event::UiCommand(UiCommand::Scroll(amount)));
                        ok("Scrolled down")
                    }
                    _ => err("direction must be up or down"),
                }
            }
            "power" => match string_arg(args, "action") {
                Some("reboot") => {
                    self.pending_power = Some((
                        crate::hal::now_ns().saturating_add(750_000_000),
                        PowerAction::Reboot,
                    ));
                    ok("Rebooting")
                }
                Some("shutdown") => {
                    self.pending_power = Some((
                        crate::hal::now_ns().saturating_add(750_000_000),
                        PowerAction::Shutdown,
                    ));
                    ok("Shutting down")
                }
                _ => err("power action must be reboot or shutdown"),
            },
            "run_program" => match string_arg(args, "program") {
                Some(program) => {
                    let filename = if program.to_ascii_uppercase().ends_with(".ELF") {
                        program.to_string()
                    } else {
                        alloc::format!("{program}.ELF")
                    };
                    match crate::modules::get(&filename) {
                        Some(image) if crate::user_process::run_image(image) => {
                            ok(format!("Program {program} exited"))
                        }
                        Some(_) => err(format!("Could not start {program}")),
                        None => err(format!("Program {program} is not installed")),
                    }
                }
                None => err("missing program name"),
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
        if call.id == 0 {
            call.id = self.next_call_id;
            self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
        } else {
            self.next_call_id = self.next_call_id.max(call.id.wrapping_add(1)).max(1);
        }
        self.pending.push(Event::ToolStarted(call.clone()));
        let needs_confirmation = aion_abi::tools::TOOL_SPECS
            .iter()
            .any(|spec| spec.name == call.name && spec.confirm);
        if needs_confirmation && call.source != aion_abi::Source::VoiceOs {
            let result = ToolResult {
                ok: true,
                text: "Waiting for confirmation".into(),
                card: Some(Card::Confirm {
                    title: "Confirm action".into(),
                    body: alloc::format!("Allow {}?", call.name),
                    call_id: call.id,
                }),
            };
            self.pending_confirmation = Some(call.clone());
            self.pending.push(Event::ToolFinished {
                id: call.id,
                result: result.clone(),
            });
            return result;
        }
        self.execute_and_finish(call)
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

fn object1(key: &str, value: Value) -> Value {
    Value::Object(alloc::vec![(key.into(), value)])
}

fn number_arg(args: &Value, key: &str) -> Option<u8> {
    let Value::Object(fields) = args else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| {
            if let Value::Number(number) = value
                && *number >= 0.0
                && *number <= 100.0
                && (*number as u8) as f64 == *number
            {
                Some(*number as u8)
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

fn first_line(text: &str, max_chars: usize) -> String {
    text.lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(max_chars)
        .collect()
}

/// Keep the activity renderer's first line short while preserving full details below it.
fn format_result(text: &str) -> String {
    let Some((first, rest)) = text.split_once('\n') else {
        let short = first_line(text, 60);
        if short.chars().count() == text.chars().count() {
            return short;
        }
        return alloc::format!("{short}\n{text}");
    };
    let short = first_line(first, 60);
    if short.chars().count() == first.chars().count() {
        alloc::format!("{short}\n{rest}")
    } else {
        alloc::format!("{short}\n{first}\n{rest}")
    }
}

pub fn create() -> Option<Box<dyn aion_abi::Service>> {
    Some(Box::new(AgentService {
        tools: AgentTools::new(),
    }))
}

struct AgentService {
    tools: AgentTools,
}

impl aion_abi::Service for AgentService {
    fn name(&self) -> &'static str {
        "agent"
    }
    fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus) {
        self.tools.publish_pending(bus);
        self.tools.run_due_power(now_ns);
    }
    fn on_event(&mut self, event: &Event, bus: &mut dyn EventBus) {
        self.tools.observe(event);
        match event {
            Event::ToolStarted(call) => bus.publish(Event::Status {
                key: "agent",
                value: call.name.clone(),
            }),
            Event::Transcript {
                text,
                is_final: true,
            } => {
                self.tools.route_text(text, aion_abi::Source::NativeVoice);
                self.tools.answer_confirmation(text);
            }
            Event::PaletteText(text) => self.tools.route_text(text, aion_abi::Source::Palette),
            _ => {}
        }
        self.tools.publish_pending(bus);
    }
}

/// Execute a desktop `tool` command through the same handlers used by MCP.
/// Desktop tools are trusted local calls and therefore bypass confirmation,
/// matching the VoiceOS source policy.
pub fn call_desktop_tool(name: &str, args_json: &str) -> aion_abi::ToolResult {
    let mut tools = AgentTools::new();
    let call = ToolCall {
        id: 0,
        name: name.into(),
        args_json: args_json.into(),
        source: aion_abi::Source::VoiceOs,
    };
    tools.call(call)
}
