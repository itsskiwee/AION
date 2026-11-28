//! Legacy 8259A interrupt-controller setup (Intel 8259A datasheet, ICW1-4).

use aunivra_x86_io::outb;

const MASTER_COMMAND: u16 = 0x20;
const MASTER_DATA: u16 = 0x21;
const SLAVE_COMMAND: u16 = 0xa0;
const SLAVE_DATA: u16 = 0xa1;
const EOI: u8 = 0x20;

pub fn initialize() {
    // SAFETY: boot enters with IF clear; the kernel owns both legacy PICs.
    unsafe {
        outb(MASTER_DATA, 0xff);
        outb(SLAVE_DATA, 0xff);
        for (port, value) in [
            (MASTER_COMMAND, 0x11),
            (SLAVE_COMMAND, 0x11),
            (MASTER_DATA, 0x20),
            (SLAVE_DATA, 0x28),
            (MASTER_DATA, 1 << 2),
            (SLAVE_DATA, 2),
            (MASTER_DATA, 0x01),
            (SLAVE_DATA, 0x01),
            (MASTER_DATA, 0xff),
            (SLAVE_DATA, 0xff),
        ] {
            outb(port, value);
            // Legacy ISA PICs may need time between initialization writes.
            outb(0x80, 0);
        }
    }
}

pub fn unmask(irq: u8) {
    let (port, bit) = if irq < 8 {
        (MASTER_DATA, irq)
    } else {
        (SLAVE_DATA, irq - 8)
    };
    // SAFETY: called during single-CPU initialization with IF clear.
    unsafe {
        let mask = aunivra_x86_io::inb(port);
        outb(port, mask & !(1 << bit));
    }
}

pub fn eoi(irq: u8) {
    // SAFETY: the registered IRQ handler acknowledges its in-service PIC IRQ.
    unsafe {
        if irq >= 8 {
            outb(SLAVE_COMMAND, EOI);
        }
        outb(MASTER_COMMAND, EOI);
    }
}
/// Handle the two vectors the 8259A can emit for spurious IRQs.
pub fn unexpected(irq: u8) -> bool {
    let command = if irq == 7 {
        MASTER_COMMAND
    } else {
        SLAVE_COMMAND
    };
    // OCW3 selects the in-service register. A spurious slave IRQ still
    // leaves the master cascade in service, so acknowledge just the master.
    unsafe {
        outb(command, 0x0b);
        let in_service = aunivra_x86_io::inb(command) & 0x80 != 0;
        outb(command, 0x0a);
        if !in_service && irq == 15 {
            outb(MASTER_COMMAND, EOI);
        }
        if in_service {
            eoi(irq);
        }
        in_service
    }
}
