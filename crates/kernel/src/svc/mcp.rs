//! MCP over COM2: the VoiceOS channel that works before the network stack.
//!
//! QEMU exposes COM2 as a TCP socket on the host (`-chardev socket,...,
//! port=7778 -device isa-serial`). On the host, `aion-voiceos-bridge
//! --serial 127.0.0.1:7778` turns it into a stdio MCP server for VoiceOS.
//! The wire format is newline-delimited JSON-RPC 2.0; `aion-mcp` handles the
//! protocol and this file implements the tools on top of the kernel.
//!
//! Every call is logged (`AION: MCP_CALL`), printed on the console and
//! published as `ToolStarted`/`ToolFinished` so the UI can show a card.
//! G5 owns this file from here; the HTTP transport (:7777) lands next to it.

use aion_abi::{
    Card, Event, EventBus, Service, Source, ToolCall, ToolHost, ToolResult, ToolSpec, UiCommand,
    json::{self, Value},
};
use aion_x86_io::{com2_present, com2_read_byte, com2_write};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::fmt::Write;

const MAX_LINE: usize = 64 * 1024;
const READ_BUDGET: usize = 8192;

pub fn create() -> Option<Box<dyn Service>> {
    if com2_present() {
        crate::graphics::print(format_args!(
            "VoiceOS link ready on COM2. Host: aion-voiceos-bridge --serial 127.0.0.1:7778\n"
        ));
    }
    Some(Box::new(Mcp {
        line: Vec::new(),
        overflow: false,
        tools: KernelTools::default(),
    }))
}

struct Mcp {
    line: Vec<u8>,
    overflow: bool,
    tools: KernelTools,
}

impl Service for Mcp {
    fn name(&self) -> &'static str {
        "mcp"
    }

    fn poll(&mut self, _now_ns: u64, bus: &mut dyn EventBus) {
        let mut budget = READ_BUDGET;
        while budget > 0 {
            let Some(byte) = com2_read_byte() else { break };
            budget -= 1;
            match byte {
                b'\n' => {
                    if !self.overflow && !self.line.is_empty() {
                        self.process_line();
                    }
                    self.line.clear();
                    self.overflow = false;
                }
                b'\r' => {}
                _ if self.line.len() < MAX_LINE => self.line.push(byte),
                _ => self.overflow = true,
            }
        }
        for event in self.tools.events.drain(..) {
            bus.publish(event);
        }
        if budget == 0 {
            super::wake();
        }
        if let Some(action) = self.tools.pending_power.take() {
            power(action);
        }
    }
}

impl Mcp {
    fn process_line(&mut self) {
        let Ok(text) = core::str::from_utf8(&self.line) else {
            let _ = writeln!(crate::SerialWriter, "AION: MCP_BAD_UTF8");
            return;
        };
        let response = aion_mcp::rpc::handle(&mut self.tools, text);
        // Notifications (and all-notification batches) get no reply.
        if response == "null" || response.chars().all(|c| "[null,]".contains(c)) {
            return;
        }
        com2_write(response.as_bytes());
        com2_write(b"\n");
    }
}

#[derive(Default)]
struct KernelTools {
    notes: Vec<String>,
    recent: Vec<String>,
    events: Vec<Event>,
    next_id: u64,
    volume: Option<u8>,
    muted: bool,
    app: Option<String>,
    pending_power: Option<&'static str>,
}

impl ToolHost for KernelTools {
    fn specs(&self) -> Vec<ToolSpec> {
        aion_abi::tools::TOOL_SPECS.to_vec()
    }

    fn call(&mut self, mut call: ToolCall) -> ToolResult {
        self.next_id += 1;
        call.id = self.next_id;
        call.source = Source::VoiceOs;
        let args = json::parse(&call.args_json).unwrap_or(Value::Null);
        self.events.push(Event::ToolStarted(call.clone()));
        let result = self.run(&call.name, &args);
        let _ = writeln!(
            crate::SerialWriter,
            "AION: MCP_CALL tool={} ok={} text=\"{}\"",
            call.name,
            u8::from(result.ok),
            result.text.replace('"', "'").replace('\n', " | ")
        );
        crate::graphics::print(format_args!("[VoiceOS] {} -> {}\n", call.name, result.text));
        self.recent.push(format!("{}: {}", call.name, result.text));
        if self.recent.len() > 8 {
            self.recent.remove(0);
        }
        self.events.push(Event::ToolFinished {
            id: call.id,
            result: result.clone(),
        });
        result
    }
}

impl KernelTools {
    fn run(&mut self, name: &str, args: &Value) -> ToolResult {
        match name {
            "system_status" => ok(system_status()),
            "network_status" => ok(String::from(
                "AION has no active network driver in this build yet. VoiceOS is connected over \
                 AION's COM2 serial channel.",
            )),
            "open_app" => {
                let app = string_arg(args, "app").unwrap_or("notes");
                self.app = Some(String::from(app));
                self.events
                    .push(Event::UiCommand(UiCommand::OpenApp(String::from(app))));
                card(format!("Opened {app} on AION."), "Opened", app)
            }
            "close_app" => {
                let closed = self
                    .app
                    .take()
                    .unwrap_or_else(|| String::from("the current app"));
                self.events.push(Event::UiCommand(UiCommand::CloseApp));
                ok(format!("Closed {closed}."))
            }
            "show_message" => {
                let text = string_arg(args, "text").unwrap_or("");
                self.events.push(Event::UiCommand(UiCommand::ShowMessage {
                    title: String::from("VoiceOS"),
                    body: String::from(text),
                }));
                card(format!("Showing on AION: {text}"), "Message", text)
            }
            "take_note" => {
                let text = string_arg(args, "text").unwrap_or("").trim();
                if text.is_empty() {
                    return fail("The note was empty.");
                }
                self.notes.push(String::from(text));
                card(
                    format!("Saved note #{} on AION.", self.notes.len()),
                    "Note saved",
                    text,
                )
            }
            "list_notes" => {
                if self.notes.is_empty() {
                    return ok(String::from("There are no notes on AION yet."));
                }
                let mut text = format!("{} note(s) on AION:", self.notes.len());
                for (index, note) in self.notes.iter().enumerate() {
                    let _ = write!(text, "\n{}. {}", index + 1, note);
                }
                ok(text)
            }
            "set_volume" => {
                let level = number_arg(args, "level").unwrap_or(50).min(100) as u8;
                self.volume = Some(level);
                self.muted = false;
                ok(format!(
                    "Volume set to {level}%. (The audio driver is still being built, so AION \
                     stores the level and applies it when audio comes up.)"
                ))
            }
            "mute" => {
                self.muted = !self.muted;
                ok(String::from(if self.muted {
                    "AION is muted."
                } else {
                    "AION is unmuted."
                }))
            }
            "speak" => {
                let text = string_arg(args, "text").unwrap_or("");
                crate::graphics::print(format_args!("AION says: {text}\n"));
                ok(format!(
                    "Displayed on AION's screen (speech output is not ready yet): {text}"
                ))
            }
            "get_screen" => {
                let mut text = String::from("AION is showing its console.");
                if let Some(app) = &self.app {
                    let _ = write!(text, " The requested app is {app}.");
                }
                if !self.recent.is_empty() {
                    text.push_str(" Recent actions:");
                    for item in &self.recent {
                        let _ = write!(text, "\n- {item}");
                    }
                }
                ok(text)
            }
            "power" => match string_arg(args, "action") {
                Some("reboot") => {
                    self.pending_power = Some("reboot");
                    ok(String::from("Rebooting AION now."))
                }
                Some("shutdown") => {
                    self.pending_power = Some("shutdown");
                    ok(String::from("Shutting AION down now."))
                }
                _ => fail("Use action \"reboot\" or \"shutdown\"."),
            },
            "list_files" | "read_file" | "search_files" | "run_program" | "type_text"
            | "ui_scroll" => fail(&format!("{name} is not available in this AION build yet.")),
            other => fail(&format!("Unknown tool {other}.")),
        }
    }
}

fn system_status() -> String {
    let uptime_s = crate::hal::now_ns() / 1_000_000_000;
    let allocator = crate::mm::allocator();
    let (heap_used, heap_free) = crate::mm::heap_usage();
    let mib = |bytes: u64| bytes / (1024 * 1024);
    let screen = crate::graphics::size()
        .map(|(w, h)| format!("{w}x{h}"))
        .unwrap_or_else(|| String::from("none"));
    format!(
        "AION is running. Uptime {}m {}s. Memory: {} MiB managed, {} MiB free; heap {} MiB used of {} \
         MiB. {} PCI devices. Screen {}. VoiceOS link: COM2.",
        uptime_s / 60,
        uptime_s % 60,
        mib(allocator.managed_bytes()),
        mib(allocator.free_bytes()),
        mib(heap_used),
        mib(heap_used + heap_free),
        crate::pci::get().devices().len(),
        screen
    )
}

fn power(action: &str) {
    let _ = writeln!(crate::SerialWriter, "AION: POWER action={action}");
    // SAFETY: deliberate platform reset/power-off requested by the owner.
    unsafe {
        if action == "shutdown" {
            // QEMU q35 ACPI PM1a control (SLP_TYPa=5|SLP_EN); PIIX uses 0xb004.
            // Real hardware needs the ACPI \_S5 path (G1, CORE-10).
            aion_x86_io::outw(0x604, 0x2000);
            aion_x86_io::outw(0xb004, 0x2000);
        }
        // Reset Control Register: full reset.
        aion_x86_io::outb(0xcf9, 0x02);
        aion_x86_io::outb(0xcf9, 0x06);
    }
}

fn ok(text: String) -> ToolResult {
    ToolResult {
        ok: true,
        text,
        card: None,
    }
}

fn card(text: String, title: &str, body: &str) -> ToolResult {
    ToolResult {
        ok: true,
        text,
        card: Some(Card::Text {
            title: String::from(title),
            body: String::from(body),
        }),
    }
}

fn fail(text: &str) -> ToolResult {
    ToolResult {
        ok: false,
        text: String::from(text),
        card: None,
    }
}

fn string_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    let Value::Object(fields) = args else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, v)| match v {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        })
}

fn number_arg(args: &Value, key: &str) -> Option<u64> {
    let Value::Object(fields) = args else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, v)| match v {
            Value::Number(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        })
}
