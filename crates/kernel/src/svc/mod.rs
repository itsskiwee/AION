//! Kernel-resident services, polled by the main loop (PLAN.md §2).
//!
//! Each subsystem owns one file here and exports
//! `pub fn create() -> Option<Box<dyn Service>>`. The loop calls every
//! service's `poll` each iteration (at least once per 1 ms timer tick), then
//! delivers every event published during that pass to every service's
//! `on_event`. Services must not block. Interrupt handlers call `wake()`.
//!
//! Hooks for services: `crate::hal::get()`, `crate::pci::get()`,
//! `crate::mm::{phys_to_virt, map_mmio}`, `crate::graphics::{back_buffer,
//! flush, set_console_visible}`, `aion_x86_io::{com2_read_byte, com2_write}`.

use aion_abi::{Event, EventBus, QueueBus, Service};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub mod agent;
pub mod audio;
pub mod desktop;
pub mod mcp;
pub mod net;
pub mod stt;
pub mod ui;

static WAKE: AtomicBool = AtomicBool::new(false);

/// Ask the main loop to run another pass instead of halting. Safe to call
/// from interrupt handlers.
pub fn wake() {
    WAKE.store(true, Relaxed);
}

pub(crate) fn take_wake() -> bool {
    WAKE.swap(false, Relaxed)
}

/// Placeholder until a subsystem's owner replaces its `create()`.
pub struct Stub(pub &'static str);

impl Service for Stub {
    fn name(&self) -> &'static str {
        self.0
    }
    fn poll(&mut self, _now_ns: u64, _bus: &mut dyn EventBus) {}
}

pub struct Services {
    list: Vec<Box<dyn Service>>,
    bus: QueueBus,
    delivering: Vec<Event>,
}

impl Services {
    pub fn start() -> Self {
        let mut list: Vec<Box<dyn Service>> = Vec::new();
        let constructors: [fn() -> Option<Box<dyn Service>>; 7] = [
            net::create,
            audio::create,
            stt::create,
            agent::create,
            mcp::create,
            crate::virtio_input::create,
            desktop::create,
        ];
        let mut log = crate::SerialWriter;
        for create in constructors {
            if let Some(service) = create() {
                let _ = writeln!(log, "AION: SVC_READY name={}", service.name());
                list.push(service);
            }
        }
        Self {
            list,
            bus: QueueBus::default(),
            delivering: Vec::new(),
        }
    }

    /// Inject an event from the kernel (input, etc.).
    pub fn publish(&mut self, event: Event) {
        self.bus.publish(event);
    }

    /// One pass: poll every service, then deliver pending events. Returns
    /// true when anything was delivered (the loop should not sleep).
    pub fn run_once(&mut self, now_ns: u64) -> bool {
        for service in &mut self.list {
            service.poll(now_ns, &mut self.bus);
        }
        if self.bus.pending.is_empty() {
            return false;
        }
        core::mem::swap(&mut self.delivering, &mut self.bus.pending);
        for event in self.delivering.drain(..) {
            for service in &mut self.list {
                service.on_event(&event, &mut self.bus);
            }
        }
        true
    }
}
