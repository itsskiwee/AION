//! aion-wm: the desktop and window manager. Owned by G1 (prompts/round5/G1-wm.md).
//! Composes windows onto a screen-sized `aion_gui::Surface`, routes input to
//! the focused app, and draws the taskbar and start menu. Pure logic: the
//! kernel glue lives in `crates/kernel/src/svc/desktop.rs`.
#![cfg_attr(not(test), no_std)]

extern crate alloc;
