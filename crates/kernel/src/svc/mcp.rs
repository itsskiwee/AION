//! MCP JSON-RPC service on COM2. QEMU can expose this UART as TCP port 7778.

use aion_abi::{Event, EventBus, Service};
use alloc::{boxed::Box, string::String};

const MAX_LINE: usize = 4096;

struct McpService {
    line: [u8; MAX_LINE],
    len: usize,
    tools: super::agent::AgentTools,
    com2_ready: bool,
    status_reported: bool,
}

impl Service for McpService {
    fn name(&self) -> &'static str {
        "mcp"
    }

    fn poll(&mut self, _now_ns: u64, bus: &mut dyn EventBus) {
        if !self.status_reported {
            bus.publish(Event::Notify {
                title: "VOICEOS MCP".into(),
                body: if self.com2_ready {
                    "COM2 UART ready; HTTP :7777 status unavailable".into()
                } else {
                    "COM2 unavailable; HTTP :7777 status unavailable".into()
                },
            });
            self.status_reported = true;
        }
        while let Some(byte) = aion_x86_io::com2_read_byte() {
            if byte == b'\n' {
                self.handle_line(bus);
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
    fn handle_line(&mut self, bus: &mut dyn EventBus) {
        if self.len == 0 || self.len >= self.line.len() {
            return;
        }
        let Ok(request) = core::str::from_utf8(&self.line[..self.len]) else {
            return;
        };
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
        status_reported: false,
    }))
}
