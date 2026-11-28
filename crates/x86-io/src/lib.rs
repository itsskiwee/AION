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

/// # Safety
/// The caller must be permitted to access the specified I/O port.
pub unsafe fn inl(port: u16) -> u32 {
    let value;
    unsafe {
        core::arch::asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags));
    }
    value
}

/// # Safety
/// The caller must be permitted to access the specified I/O port.
pub unsafe fn outl(port: u16, value: u32) {
    unsafe {
        core::arch::asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags));
    }
}

// COM2 (0x2F8) is AION's MCP channel to the host: QEMU exposes it as a TCP
// socket (`-chardev socket,...,port=7778 -device isa-serial`). It carries
// newline-delimited JSON-RPC, never log output.
const COM2: u16 = 0x2f8;
static COM2_PRESENT: AtomicBool = AtomicBool::new(false);

/// Initialize COM2 at 115200 8N1. Returns false when no UART answers.
pub fn com2_init() -> bool {
    // SAFETY: ring 0 owns COM2; the scratch register probe is side-effect free.
    unsafe {
        outb(COM2 + 7, 0x5a);
        if inb(COM2 + 7) != 0x5a {
            return false;
        }
        outb(COM2 + 1, 0);
        outb(COM2 + 3, 0x80);
        outb(COM2, 1);
        outb(COM2 + 1, 0);
        outb(COM2 + 3, 0x03);
        outb(COM2 + 2, 0xc7);
        outb(COM2 + 4, 0x0b);
    }
    COM2_PRESENT.store(true, Relaxed);
    true
}

/// Non-blocking read of one received COM2 byte.
pub fn com2_read_byte() -> Option<u8> {
    if !COM2_PRESENT.load(Relaxed) {
        return None;
    }
    // SAFETY: COM2 was initialized by `com2_init`.
    unsafe { (inb(COM2 + 5) & 1 != 0).then(|| inb(COM2)) }
}

/// Write bytes to COM2, waiting (bounded) for the transmitter.
pub fn com2_write(bytes: &[u8]) {
    if !COM2_PRESENT.load(Relaxed) {
        return;
    }
    for &byte in bytes {
        for _ in 0..TX_WAIT_LIMIT * 10 {
            // SAFETY: COM2 was initialized by `com2_init`.
            unsafe {
                if inb(COM2 + 5) & TX_EMPTY != 0 {
                    outb(COM2, byte);
                    break;
                }
            }
            core::hint::spin_loop();
        }
    }
}

/// Whether `com2_init` found a UART at COM2.
pub fn com2_present() -> bool {
    COM2_PRESENT.load(Relaxed)
}
