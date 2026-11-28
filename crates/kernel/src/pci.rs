//! PCI enumeration through configuration mechanism #1 (ports 0xCF8/0xCFC),
//! which every x86 chipset and QEMU machine supports for offsets < 256.
//! Covers BAR sizing (32/64-bit, I/O) and bridge recursion. ECAM (extended
//! config space) can be added later behind the same `Pci` trait.
//!
//! Drivers get the device list and config access with `crate::pci::get()`.

use aion_hal::{Bar, Pci, PciAddr, PciDevice};
use aion_x86_io::{inl, outl};
use alloc::vec::Vec;
use core::fmt::Write;

const CONFIG_ADDRESS: u16 = 0xcf8;
const CONFIG_DATA: u16 = 0xcfc;

pub struct KernelPci {
    devices: Vec<PciDevice>,
}

static mut PCI: Option<KernelPci> = None;

pub fn get() -> &'static dyn Pci {
    // SAFETY: written once by `init` before any service runs.
    match unsafe { (*core::ptr::addr_of!(PCI)).as_ref() } {
        Some(pci) => pci,
        None => &EMPTY,
    }
}

static EMPTY: KernelPci = KernelPci {
    devices: Vec::new(),
};

fn address(a: PciAddr, offset: u16) -> u32 {
    0x8000_0000
        | (u32::from(a.bus) << 16)
        | (u32::from(a.dev) << 11)
        | (u32::from(a.func) << 8)
        | u32::from(offset & 0xfc)
}

pub fn read32(a: PciAddr, offset: u16) -> u32 {
    // SAFETY: the kernel owns the configuration ports; single boot CPU.
    unsafe {
        outl(CONFIG_ADDRESS, address(a, offset));
        inl(CONFIG_DATA)
    }
}

pub fn write32(a: PciAddr, offset: u16, value: u32) {
    // SAFETY: the kernel owns the configuration ports; single boot CPU.
    unsafe {
        outl(CONFIG_ADDRESS, address(a, offset));
        outl(CONFIG_DATA, value);
    }
}

/// Enumerate every function reachable from bus 0 and log it.
pub fn init() {
    let mut devices = Vec::new();
    let mut visited = [false; 256];
    scan_bus(0, &mut devices, &mut visited);
    let mut log = crate::SerialWriter;
    for d in &devices {
        let _ = writeln!(
            log,
            "AION: PCI addr={:02x}:{:02x}.{} vendor={:04x} device={:04x} class={:02x}.{:02x}.{:02x}",
            d.addr.bus, d.addr.dev, d.addr.func, d.vendor, d.device, d.class, d.subclass, d.prog_if
        );
    }
    let _ = writeln!(log, "AION: PCI_READY devices={}", devices.len());
    // SAFETY: single initialization before services start.
    unsafe { *core::ptr::addr_of_mut!(PCI) = Some(KernelPci { devices }) };
}

fn scan_bus(bus: u8, devices: &mut Vec<PciDevice>, visited: &mut [bool; 256]) {
    if visited[bus as usize] {
        return;
    }
    visited[bus as usize] = true;
    for dev in 0..32u8 {
        let first = PciAddr { bus, dev, func: 0 };
        if read32(first, 0) & 0xffff == 0xffff {
            continue;
        }
        let multifunction = (read32(first, 0x0c) >> 16) & 0x80 != 0;
        for func in 0..if multifunction { 8 } else { 1 } {
            let addr = PciAddr { bus, dev, func };
            let id = read32(addr, 0);
            if id & 0xffff == 0xffff {
                continue;
            }
            let class_reg = read32(addr, 0x08);
            let header = (read32(addr, 0x0c) >> 16) & 0x7f;
            let mut device = PciDevice {
                addr,
                vendor: id as u16,
                device: (id >> 16) as u16,
                class: (class_reg >> 24) as u8,
                subclass: (class_reg >> 16) as u8,
                prog_if: (class_reg >> 8) as u8,
                bars: [Bar::None; 6],
            };
            if header == 0 {
                device.bars = size_bars(addr, 6);
            } else if header == 1 {
                device.bars = size_bars(addr, 2);
                let secondary = (read32(addr, 0x18) >> 8) as u8;
                devices.push(device);
                if secondary != 0 {
                    scan_bus(secondary, devices, visited);
                }
                continue;
            }
            devices.push(device);
        }
    }
}

fn size_bars(addr: PciAddr, count: usize) -> [Bar; 6] {
    let mut bars = [Bar::None; 6];
    let command = read32(addr, 0x04);
    // Disable decoding while probing sizes so the device never claims the
    // all-ones address.
    write32(addr, 0x04, command & !0x3);
    let mut index = 0;
    while index < count {
        let offset = 0x10 + index as u16 * 4;
        let original = read32(addr, offset);
        if original & 1 == 1 {
            write32(addr, offset, u32::MAX);
            let mask = read32(addr, offset) & !0x3;
            write32(addr, offset, original);
            let len = (!mask).wrapping_add(1) & 0xffff;
            if mask != 0 {
                bars[index] = Bar::Io {
                    port: (original & !0x3) as u16,
                    len: len as u16,
                };
            }
            index += 1;
            continue;
        }
        let is64 = (original >> 1) & 0x3 == 0x2;
        let prefetch = original & 0x8 != 0;
        write32(addr, offset, u32::MAX);
        let low_mask = read32(addr, offset) & !0xf;
        write32(addr, offset, original);
        let (phys, len) = if is64 && index + 1 < count {
            let high_original = read32(addr, offset + 4);
            write32(addr, offset + 4, u32::MAX);
            let high_mask = read32(addr, offset + 4);
            write32(addr, offset + 4, high_original);
            let mask = (u64::from(high_mask) << 32) | u64::from(low_mask);
            let phys = (u64::from(high_original) << 32) | u64::from(original & !0xf);
            (phys, (!mask).wrapping_add(1))
        } else {
            let len = u64::from((!low_mask).wrapping_add(1));
            (u64::from(original & !0xf), len)
        };
        if low_mask != 0 && phys != 0 {
            bars[index] = Bar::Mem {
                phys,
                len,
                prefetch,
            };
        }
        index += if is64 { 2 } else { 1 };
    }
    write32(addr, 0x04, command);
    bars
}

impl Pci for KernelPci {
    fn devices(&self) -> &[PciDevice] {
        &self.devices
    }

    fn read32(&self, addr: PciAddr, offset: u16) -> u32 {
        read32(addr, offset)
    }

    fn write32(&self, addr: PciAddr, offset: u16, value: u32) {
        write32(addr, offset, value)
    }

    fn enable_bus_master(&self, addr: PciAddr) {
        // Memory space + I/O space + bus master; leave INTx enabled.
        let command = read32(addr, 0x04);
        write32(addr, 0x04, command | 0x7);
    }

    fn alloc_irq(&self, addr: PciAddr, handler: fn()) -> Option<u8> {
        let device = self.devices.iter().find(|d| d.addr == addr)?;
        crate::irq::alloc_device_irq(device, self, handler)
    }
}
