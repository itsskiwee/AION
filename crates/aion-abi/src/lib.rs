//! OS-wide contract: Tool Registry, events and services. Every front-end
//! (VoiceOS over MCP, native voice agent, command palette) calls tools
//! through `ToolHost`. Owned by G5 together with G1; changes go through the
//! main agent. Kept dependency-free: tool arguments travel as JSON text.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod json;
pub mod registry;
pub mod tools;

use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema (object) for the arguments.
    pub input_schema: &'static str,
    /// Destructive or sensitive: needs a confirmation card before running.
    pub confirm: bool,
    pub read_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    VoiceOs,
    NativeVoice,
    Palette,
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: u64,
    pub name: String,
    /// JSON object text, validated against the tool's schema by the handler.
    pub args_json: String,
    pub source: Source,
}

#[derive(Clone, Debug)]
pub enum Card {
    Text {
        title: String,
        body: String,
    },
    List {
        title: String,
        items: Vec<String>,
    },
    Confirm {
        title: String,
        body: String,
        call_id: u64,
    },
}

#[derive(Clone, Debug)]
pub struct ToolResult {
    pub ok: bool,
    pub text: String,
    pub card: Option<Card>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenState {
    Idle,
    Listening,
    Thinking,
    Speaking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetState {
    Offline,
    Connecting,
    Online { ip: [u8; 4] },
}

#[derive(Clone, Debug)]
pub enum Event {
    Listening(ListenState),
    Transcript {
        text: String,
        is_final: bool,
    },
    /// Mic level 0..=100 for meters.
    MicLevel(u8),
    /// One VAD-segmented utterance, 16 kHz mono.
    Utterance(Vec<i16>),
    ToolStarted(ToolCall),
    ToolFinished {
        id: u64,
        result: ToolResult,
    },
    /// A short-lived or persistent service status for the UI status bar and Monitor.
    Status {
        key: &'static str,
        value: String,
    },
    /// User answered a Confirm card (voice or click).
    ConfirmAnswer {
        call_id: u64,
        yes: bool,
    },
    Net(NetState),
    Notify {
        title: String,
        body: String,
    },
    /// Typed text from the command palette.
    PaletteText(String),
    /// PS/2 set-1 scan code; `character` is the decoded ASCII byte, if any.
    Key {
        code: u8,
        pressed: bool,
        extended: bool,
        character: Option<u8>,
    },
    /// UI actions requested by tools (open_app, show_message, ...), handled
    /// by the UI service.
    UiCommand(UiCommand),
    Pointer {
        dx: i32,
        dy: i32,
        buttons: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCommand {
    OpenApp(String),
    CloseApp,
    ShowMessage { title: String, body: String },
    Scroll(i32),
    Type(String),
    ShowFiles(Vec<(String, usize)>),
}

pub trait EventBus {
    fn publish(&mut self, event: Event);
}

/// Simple bus: the kernel loop drains `pending` and fans events out to every
/// service on the next iteration.
#[derive(Default)]
pub struct QueueBus {
    pub pending: Vec<Event>,
}

impl EventBus for QueueBus {
    fn publish(&mut self, event: Event) {
        self.pending.push(event);
    }
}

pub trait Service {
    fn name(&self) -> &'static str;
    /// Called every loop iteration and after every IRQ wakeup. Must not block.
    fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus);
    /// Every published event is delivered to every service once.
    fn on_event(&mut self, _event: &Event, _bus: &mut dyn EventBus) {}
}

pub trait ToolHost {
    fn specs(&self) -> Vec<ToolSpec>;
    fn call(&mut self, call: ToolCall) -> ToolResult;
}
