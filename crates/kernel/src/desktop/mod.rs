//! Kernel implementation of `aion_gui::Host`, split by owner so agents never
//! edit the same file:
//!
//! | file        | owner | methods |
//! |-------------|-------|---------|
//! | `mod.rs`    | G1    | struct, now, open_app, close_self, clipboard, system_info, windows, settings, volume, power |
//! | `fs.rs`     | G2    | list_dir, read_file, write_file |
//! | `net.rs`    | G3    | http_request, http_poll |
//! | `tools.rs`  | G5    | call_tool |
//!
//! `KernelHost` is a short-lived context passed to an app call. Requests
//! that affect the window manager (open/close windows) are queued in it and
//! applied by the WM (`svc/desktop.rs`, G1) after the call returns.

use aion_gui::{DirEntry, Host, HttpPoll, RequestId, SystemInfo, WindowInfo};
use alloc::string::String;
use alloc::vec::Vec;

pub mod fs;
pub mod net;
pub mod tools;

/// Settings persisted for the session (G2 may persist them to disk).
static mut SETTINGS: Vec<(String, String)> = Vec::new();
static mut CLIPBOARD: String = String::new();
static mut VOICEOS_STATUS: String = String::new();

pub fn set_voiceos_status(status: &str) {
    // SAFETY: desktop events and app calls run on the single foreground path.
    unsafe { *core::ptr::addr_of_mut!(VOICEOS_STATUS) = status.into() };
}

#[derive(Default)]
pub struct KernelHost {
    /// Window list snapshot provided by the WM before the call.
    pub windows: Vec<WindowInfo>,
    /// Requests for the WM, applied after the app call returns.
    pub open_requests: Vec<String>,
    pub close_self: bool,
    pub close_windows: Vec<u32>,
}

impl Host for KernelHost {
    fn now_ns(&self) -> u64 {
        crate::hal::now_ns()
    }
    fn open_app(&mut self, id: &str) {
        self.open_requests.push(id.into());
    }
    fn close_self(&mut self) {
        self.close_self = true;
    }
    fn clipboard(&self) -> String {
        // SAFETY: desktop calls run on the single foreground kernel path.
        unsafe { (*core::ptr::addr_of!(CLIPBOARD)).clone() }
    }
    fn set_clipboard(&mut self, text: &str) {
        // SAFETY: as above.
        unsafe { *core::ptr::addr_of_mut!(CLIPBOARD) = text.into() };
    }
    fn system_info(&self) -> SystemInfo {
        let allocator = crate::mm::allocator();
        let (heap_used, heap_free) = crate::mm::heap_usage();
        let (h, m, s) = crate::platform::wall_clock();
        SystemInfo {
            uptime_ns: crate::hal::now_ns(),
            mem_total: allocator.managed_bytes(),
            mem_free: allocator.free_bytes(),
            heap_used,
            heap_total: heap_used + heap_free,
            cpu: {
                let brand = crate::platform::cpu_brand();
                String::from(
                    core::str::from_utf8(&brand)
                        .unwrap_or("x86-64")
                        .trim_matches(char::from(0))
                        .trim(),
                )
            },
            screen: crate::graphics::size()
                .map(|(w, h)| (w as i32, h as i32))
                .unwrap_or((0, 0)),
            pci_devices: crate::pci::get().devices().len() as u32,
            network: net::status(),
            audio: String::from(if crate::svc::audio::available() {
                "HDA"
            } else {
                "none"
            }),
            clock: (h, m, s),
            volume: crate::svc::audio::volume(),
        }
    }
    fn windows(&self) -> Vec<WindowInfo> {
        self.windows.clone()
    }
    fn close_window(&mut self, id: u32) {
        self.close_windows.push(id);
    }
    fn list_dir(&mut self, path: &str) -> Result<Vec<DirEntry>, String> {
        fs::list_dir(path)
    }
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String> {
        fs::read_file(path)
    }
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        fs::write_file(path, data)
    }
    fn http_request(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<RequestId, String> {
        net::http_request(method, url, headers, body)
    }
    fn http_poll(&mut self, id: RequestId) -> HttpPoll {
        net::http_poll(id)
    }
    fn call_tool(&mut self, name: &str, args_json: &str) -> (bool, String) {
        tools::call_tool(name, args_json)
    }
    fn train_voice_commands(&mut self) {
        crate::svc::stt::request_training();
    }
    fn set_volume(&mut self, percent: u8) {
        crate::svc::audio::set_volume(percent);
    }
    fn power(&mut self, action: &str) {
        match action {
            "reboot" => crate::platform::reboot(),
            "shutdown" => crate::platform::shutdown(),
            _ => {}
        }
    }
    fn set_setting(&mut self, key: &str, value: &str) {
        // SAFETY: single foreground kernel path.
        let settings = unsafe { &mut *core::ptr::addr_of_mut!(SETTINGS) };
        settings.retain(|(k, _)| k != key);
        settings.push((key.into(), value.into()));
    }
    fn setting(&self, key: &str) -> Option<String> {
        if key == "voiceos.status" {
            // SAFETY: status updates and app calls run serially on the foreground path.
            let status = unsafe { (*core::ptr::addr_of!(VOICEOS_STATUS)).clone() };
            return (!status.is_empty()).then_some(status);
        }
        // SAFETY: single foreground kernel path.
        let settings = unsafe { &*core::ptr::addr_of!(SETTINGS) };
        settings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }
}
