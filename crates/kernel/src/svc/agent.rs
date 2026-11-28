//! `agent` service glue. Owner: see TASKS.md. Replace the stub with the real
//! service; the registry in `svc/mod.rs` calls `create()` once at boot.

use aion_abi::Service;
use alloc::boxed::Box;

pub fn create() -> Option<Box<dyn Service>> {
    Some(Box::new(super::Stub("agent")))
}
