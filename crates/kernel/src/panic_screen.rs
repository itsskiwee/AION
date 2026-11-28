//! Last-resort framebuffer panel for fatal kernel exceptions.

use core::fmt::Write;

pub fn fatal(message: &str, file: &str, line: u32, registers: &[(&str, u64)]) {
    if let Some(screen) = crate::graphics::back_buffer() {
        screen.pixels.fill(0x00a8_1010);
        let (width, height) = (screen.width, screen.height);
        drop(screen);
        crate::graphics::flush(0, 0, width, height);
    }
    crate::graphics::print(format_args!(
        "FATAL KERNEL ERROR\n{}\n{}:{}\n",
        message, file, line
    ));
    for (name, value) in registers {
        let mut writer = crate::SerialWriter;
        let _ = writeln!(writer, "{} = {:#018x}", name, value);
    }
    for (name, value) in registers {
        crate::graphics::print(format_args!("{} = {:#018x}\n", name, value));
    }
}
