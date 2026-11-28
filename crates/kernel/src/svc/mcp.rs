//! MCP JSON-RPC service on COM2. QEMU can expose this UART as TCP port 7778.

use aion_abi::{Event, EventBus, Service};
use alloc::{boxed::Box, string::String};

const MAX_LINE: usize = 4096;

struct McpService {
    line: [u8; MAX_LINE],
    len: usize,
    tools: super::agent::AgentTools,
    com2_ready: bool,
    last_valid_request_ns: Option<u64>,
    reported_link: Option<bool>,
    mode_reported: bool,
}

impl Service for McpService {
    fn name(&self) -> &'static str {
        "mcp"
    }

    fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus) {
        let linked = self.com2_ready
            && self
                .last_valid_request_ns
                .is_some_and(|seen| now_ns.saturating_sub(seen) < 60_000_000_000);
        if self.reported_link != Some(linked) {
            bus.publish(Event::Status {
                key: "voiceos",
                value: if linked { "COM2 OK" } else { "NO LINK" }.into(),
            });
            self.reported_link = Some(linked);
        }
        if !self.mode_reported {
            bus.publish(Event::Status {
                key: "mode",
                value: "Offline".into(),
            });
            self.mode_reported = true;
        }
        while let Some(byte) = aion_x86_io::com2_read_byte() {
            if byte == b'\n' {
                self.handle_line(now_ns, bus);
                self.len = 0;
            } else if self.len < self.line.len() {
                self.line[self.len] = byte;
                self.len += 1;
            } else {
                // Drop an overlong frame through the next newline.
                self.len = self.line.len();
            }
        }
        self.tools.publish_pending(bus);
    }

    fn on_event(&mut self, event: &Event, _bus: &mut dyn EventBus) {
        self.tools.observe(event);
    }
}

impl McpService {
    fn handle_line(&mut self, now_ns: u64, bus: &mut dyn EventBus) {
        if self.len == 0 || self.len >= self.line.len() {
            return;
        }
        let Ok(request) = core::str::from_utf8(&self.line[..self.len]) else {
            return;
        };
        if valid_json_rpc_request(request) {
            self.last_valid_request_ns = Some(now_ns);
            if self.reported_link != Some(true) {
                bus.publish(Event::Status {
                    key: "voiceos",
                    value: "COM2 OK".into(),
                });
                self.reported_link = Some(true);
            }
        }
        let response = aion_mcp::rpc::handle(&mut self.tools, request);
        self.tools.publish_pending(bus);
        if response == "null" {
            return;
        }
        let mut output = String::from(response.as_str());
        output.push('\n');
        aion_x86_io::com2_write(output.as_bytes());
    }
}

pub fn create() -> Option<Box<dyn Service>> {
    let com2_ready = aion_x86_io::com2_init();
    Some(Box::new(McpService {
        line: [0; MAX_LINE],
        len: 0,
        tools: super::agent::AgentTools::new(),
        com2_ready,
        last_valid_request_ns: None,
        reported_link: None,
        mode_reported: false,
    }))
}

fn valid_json_rpc_request(request: &str) -> bool {
    use aion_abi::json::Value;
    let Ok(Value::Object(fields)) = aion_abi::json::parse(request) else {
        return false;
    };
    let has_version = fields.iter().any(|(key, value)| {
        key == "jsonrpc" && matches!(value, Value::String(version) if version == "2.0")
    });
    let has_method = fields
        .iter()
        .any(|(key, value)| key == "method" && matches!(value, Value::String(_)));
    has_version && has_method
}
