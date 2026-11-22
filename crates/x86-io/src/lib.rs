#![no_std]

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

// PC COM1 and NS16550A DLAB, FIFO, and line-status register definitions.
const COM1: u16 = 0x3f8;
const DATA: u16 = COM1;
const INTERRUPT_ENABLE: u16 = COM1 + 1;
const FIFO_CONTROL: u16 = COM1 + 2;
const LINE_CONTROL: u16 = COM1 + 3;
const MODEM_CONTROL: u16 = COM1 + 4;
const LINE_STATUS: u16 = COM1 + 5;
const TX_EMPTY: u8 = 1 << 5;
const TX_WAIT_LIMIT: usize = 10_000;
static UART_FAILED: AtomicBool = AtomicBool::new(false);

pub fn serial_init() {
    // SAFETY: the loader and kernel run at ring 0 and own COM1 exclusively.
    unsafe {
        outb(INTERRUPT_ENABLE, 0);
        outb(LINE_CONTROL, 0x80);
        outb(DATA, 1);
        outb(INTERRUPT_ENABLE, 0);
        outb(LINE_CONTROL, 0x03);
        outb(FIFO_CONTROL, 0xc7);
        outb(MODEM_CONTROL, 0x0b);
    }
}

pub fn serial_byte(byte: u8) {
    if UART_FAILED.load(Relaxed) {
        return;
    }
    for _ in 0..TX_WAIT_LIMIT {
        // SAFETY: COM1 is initialized and owned by the ring-0 caller.
        unsafe {
            let status = inb(LINE_STATUS);
            if status == u8::MAX {
                break;
            }
            if status & TX_EMPTY != 0 {
                outb(DATA, byte);
                return;
            }
        }
        core::hint::spin_loop();
    }
    UART_FAILED.store(true, Relaxed);
}

/// # Safety
/// The caller must be permitted to access the specified I/O port, and the
/// read must be valid for the current device state.
pub unsafe fn inb(port: u16) -> u8 {
    let value;
    // SAFETY: the caller establishes I/O privilege and device ownership.
    unsafe {
        core::arch::asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags));
    }
    value
}

/// # Safety
/// The caller must be permitted to access the specified I/O port, and the
/// write must be valid for the current device state.
pub unsafe fn outb(port: u16, value: u8) {
    // SAFETY: the caller establishes I/O privilege and device ownership.
    unsafe {
        core::arch::asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
    }
}

/// # Safety
/// The caller must be permitted to access the specified I/O port.
pub unsafe fn inw(port: u16) -> u16 {
    let value;
    unsafe {
        core::arch::asm!("in ax, dx", in("dx") port, out("ax") value, options(nomem, nostack, preserves_flags));
    }
    value
}

/// # Safety
/// The caller must be permitted to access the specified I/O port.
pub unsafe fn outw(port: u16, value: u16) {
    unsafe {
        core::arch::asm!("out dx, ax", in("dx") port, in("ax") value, options(nomem, nostack, preserves_flags));
    }
}
