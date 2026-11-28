//! aion-apps-system: owned by G6 (see prompts/round5/). Replace the placeholders
//! with real apps; keep `apps()` as the registry the window manager reads.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use aion_gui::{App, AppEvent, AppInfo, Host, Painter, color};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

pub fn apps() -> Vec<AppInfo> {
    alloc::vec![
        AppInfo {
            id: "settings",
            name: "Settings",
            create: || Box::new(Placeholder("settings", "Settings")),
        },
        AppInfo {
            id: "taskmgr",
            name: "Task Manager",
            create: || Box::new(Placeholder("taskmgr", "Task Manager")),
        },
        AppInfo {
            id: "clock",
            name: "Clock",
            create: || Box::new(Placeholder("clock", "Clock")),
        },
        AppInfo {
            id: "about",
            name: "About AION",
            create: || Box::new(Placeholder("about", "About AION")),
        },
    ]
}

struct Placeholder(&'static str, &'static str);

impl App for Placeholder {
    fn id(&self) -> &'static str {
        self.0
    }
    fn title(&self) -> String {
        self.1.into()
    }
    fn default_size(&self) -> (i32, i32) {
        (360, 200)
    }
    fn event(&mut self, _ev: &AppEvent, _host: &mut dyn Host) -> bool {
        false
    }
    fn paint(&mut self, p: &mut Painter, _focused: bool) {
        p.clear(color::FACE);
        p.text(16, 16, self.1, color::TEXT);
        p.text(16, 40, "Coming soon.", color::SHADOW);
    }
}
