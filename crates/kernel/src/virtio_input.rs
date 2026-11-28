//! Minimal modern virtio-input event queue for QEMU's absolute tablet.
use aion_abi::{Event, EventBus, Service};
use aion_hal::{Bar, PciAddr};
use alloc::boxed::Box;
use core::sync::atomic::{Ordering, fence};

const VENDOR: u16 = 0x1af4;
const DEVICE_INPUT: u16 = 0x1052;
// QEMU drops a whole report (including button edges) when it cannot find
// enough free buffers, so keep plenty posted while a frame is rendering.
const QUEUE: u16 = 64;
const EVENT_BYTES: usize = 8;

pub fn create() -> Option<Box<dyn Service>> {
    let device = crate::pci::get()
        .devices()
        .iter()
        .find(|d| d.vendor == VENDOR && d.device == DEVICE_INPUT)?;
    let addr = device.addr;
    crate::pci::get().enable_bus_master(addr);
    let mut caps = Capabilities::default();
    let mut pos = (crate::pci::read32(addr, 0x34) & 0xff) as u16;
    let mut steps = 0;
    while pos >= 0x40 && steps < 48 {
        let head = crate::pci::read32(addr, pos);
        let id = head as u8;
        let next = (head >> 8) as u8;
        if id == 0x09 {
            let details = crate::pci::read32(addr, pos + 4);
            let bar_index = (details & 0xff) as usize;
            let cfg_type = (head >> 24) as u8;
            let offset = crate::pci::read32(addr, pos + 8) as u64;
            let len = crate::pci::read32(addr, pos + 12) as u64;
            if bar_index < 6 {
                match cfg_type {
                    1 => caps.common = Some((bar_index, offset, len)),
                    2 => {
                        let mult = crate::pci::read32(addr, pos + 16);
                        caps.notify = Some((bar_index, offset, len, mult));
                    }
                    3 => caps.isr = Some((bar_index, offset, len)),
                    _ => {}
                }
            }
        }
        if next == 0 {
            break;
        }
        pos = next as u16;
        steps += 1;
    }
    let common = map_bar(addr, device.bars, caps.common?)?;
    let (notify_base, notify_len, notify_mult) = map_notify(device.bars, caps.notify?)?;
    let _isr = map_bar(addr, device.bars, caps.isr?)?;
    // SAFETY: the capability has been mapped as device MMIO and the kernel is
    // the sole driver during this initialization sequence.
    unsafe {
        common.add(0x14).write_volatile(0); // reset
        common.add(0x14).write_volatile(1); // ACKNOWLEDGE
        common.add(0x14).write_volatile(3); // DRIVER
        common.add(0x00).cast::<u32>().write_volatile(1); // feature page 1
        let features = common.add(0x04).cast::<u32>().read_volatile();
        if features & 1 == 0 {
            return None;
        } // VERSION_1 is required for modern transport.
        common.add(0x08).cast::<u32>().write_volatile(1);
        common.add(0x0c).cast::<u32>().write_volatile(1);
        common.add(0x14).write_volatile(11); // FEATURES_OK
        if common.add(0x14).read_volatile() & 8 == 0 {
            return None;
        }
        common.add(0x16).cast::<u16>().write_volatile(0); // eventq
        let offered = common.add(0x18).cast::<u16>().read_volatile();
        let qsize = offered.min(QUEUE);
        if qsize < 8 || !qsize.is_power_of_two() {
            return None;
        }
        common.add(0x18).cast::<u16>().write_volatile(qsize);
        let notify_off = common.add(0x1e).cast::<u16>().read_volatile();
        let desc_cap = crate::mm::alloc_contiguous(4096, 4096, u64::MAX)?;
        let (phys, ring) = desc_cap;
        // One page: descriptors (16*64), avail (6+2*64), used (6+8*64), events (8*64).
        let avail_phys = phys + 1024;
        let used_phys = phys + 2048;
        let event_phys = phys + 3072;
        let desc = ring.cast::<u8>();
        let avail = ring.add(1024);
        let used = ring.add(2048);
        for i in 0..qsize as usize {
            let d = desc.add(i * 16);
            d.cast::<u64>()
                .write_volatile(event_phys + (i * EVENT_BYTES) as u64);
            d.add(8).cast::<u32>().write_volatile(EVENT_BYTES as u32);
            d.add(12).cast::<u16>().write_volatile(2); // device writes event data
            d.add(14).cast::<u16>().write_volatile(0);
            avail.add(4 + i * 2).cast::<u16>().write_volatile(i as u16);
        }
        avail.cast::<u16>().write_volatile(0);
        avail.add(2).cast::<u16>().write_volatile(qsize);
        common.add(0x20).cast::<u64>().write_volatile(phys);
        common.add(0x28).cast::<u64>().write_volatile(avail_phys);
        common.add(0x30).cast::<u64>().write_volatile(used_phys);
        common.add(0x1c).cast::<u16>().write_volatile(1);
        common.add(0x14).write_volatile(15); // DRIVER_OK
        let notify_off = notify_off as usize * notify_mult as usize;
        if notify_off + 2 > notify_len as usize {
            return None;
        }
        notify_base.add(notify_off).cast::<u16>().write_volatile(0);
        fence(Ordering::SeqCst);
        Some(Box::new(VirtioInput {
            common,
            avail,
            used,
            events: ring.add(3072),
            notify: notify_base.add(notify_off),
            qsize,
            last_used: 0,
            avail_idx: qsize,
            x: 0,
            y: 0,
            buttons: 0,
        }))
    }
}

#[derive(Default)]
struct Capabilities {
    common: Option<(usize, u64, u64)>,
    notify: Option<(usize, u64, u64, u32)>,
    isr: Option<(usize, u64, u64)>,
}
fn bar_phys(bars: [Bar; 6], index: usize) -> Option<u64> {
    match bars.get(index)? {
        Bar::Mem { phys, .. } => Some(*phys),
        _ => None,
    }
}
fn map_bar(addr: PciAddr, bars: [Bar; 6], cap: (usize, u64, u64)) -> Option<*mut u8> {
    let (bar, off, len) = cap;
    let base = bar_phys(bars, bar)?;
    let blen = match bars.get(bar)? {
        Bar::Mem { len, .. } => *len,
        _ => return None,
    };
    if off.checked_add(len)? > blen {
        return None;
    }
    let ptr = crate::mm::map_mmio(base, blen as usize)?;
    let _ = addr; // SAFETY: capability bounds were checked against its BAR.
    Some(unsafe { ptr.add(off as usize) })
}
fn map_notify(bars: [Bar; 6], cap: (usize, u64, u64, u32)) -> Option<(*mut u8, usize, u32)> {
    let (bar, off, len, mult) = cap;
    let base = bar_phys(bars, bar)?;
    let blen = match bars.get(bar)? {
        Bar::Mem { len, .. } => *len as usize,
        _ => return None,
    };
    let end = off.checked_add(len)?;
    if end > blen as u64 {
        return None;
    }
    let ptr = crate::mm::map_mmio(base, blen)?; // SAFETY: the offset and length were checked against the BAR.
    Some((unsafe { ptr.add(off as usize) }, len as usize, mult))
}

struct VirtioInput {
    common: *mut u8,
    avail: *mut u8,
    used: *mut u8,
    events: *mut u8,
    notify: *mut u8,
    qsize: u16,
    last_used: u16,
    avail_idx: u16,
    x: u32,
    y: u32,
    buttons: u8,
}
// SAFETY: this service is polled only on the foreground CPU; IRQs do not use it.
unsafe impl Send for VirtioInput {}
impl Service for VirtioInput {
    fn name(&self) -> &'static str {
        "virtio-input"
    }
    fn poll(&mut self, _now: u64, bus: &mut dyn EventBus) {
        // SAFETY: used-ring memory is DMA shared with the device; volatile
        // reads and the acquire fence observe completed event descriptors.
        unsafe {
            fence(Ordering::Acquire);
            let idx = self.used.add(2).cast::<u16>().read_volatile();
            while self.last_used != idx {
                let slot = (self.last_used % self.qsize) as usize;
                let elem = self.used.add(4 + slot * 8);
                let id = elem.cast::<u32>().read_volatile() as usize;
                if id < self.qsize as usize {
                    let event = self.events.add(id * EVENT_BYTES);
                    let kind = event.cast::<u16>().read_volatile();
                    let code = event.add(2).cast::<u16>().read_volatile();
                    let value = event.add(4).cast::<u32>().read_volatile();
                    match (kind, code) {
                        (3, 0) => self.x = value,
                        (3, 1) => self.y = value,
                        (1, 0x110) => {
                            if value != 0 {
                                self.buttons |= 1
                            } else {
                                self.buttons &= !1
                            }
                        }
                        (1, 0x111) => {
                            if value != 0 {
                                self.buttons |= 2
                            } else {
                                self.buttons &= !2
                            }
                        }
                        (0, 0) => bus.publish(Event::PointerAbs {
                            x: self.x,
                            y: self.y,
                            buttons: self.buttons,
                        }),
                        _ => {}
                    }
                    self.avail
                        .add(4 + (self.avail_idx % self.qsize) as usize * 2)
                        .cast::<u16>()
                        .write_volatile(id as u16);
                    self.avail_idx = self.avail_idx.wrapping_add(1);
                }
                self.last_used = self.last_used.wrapping_add(1);
            }
            if self.avail.add(2).cast::<u16>().read_volatile() != self.avail_idx {
                fence(Ordering::Release);
                self.avail
                    .add(2)
                    .cast::<u16>()
                    .write_volatile(self.avail_idx);
                fence(Ordering::SeqCst);
                self.notify.cast::<u16>().write_volatile(0);
            }
            let _ = self.common;
        }
        let _ = (&mut self.x, &mut self.y, &mut self.buttons, bus);
    }
    fn on_event(&mut self, _event: &Event, _bus: &mut dyn EventBus) {}
}
