//! Minimal poll-driven virtio-net PCI driver (split virtqueues).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use aion_hal::{Bar, DmaBuf, Hal, NetDevice, Pci, PciAddr, PciDevice};
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{Ordering, fence};

const VIRTIO_VENDOR: u16 = 0x1af4;
const NET_TRANSITIONAL: u16 = 0x1000;
const NET_MODERN: u16 = 0x1041;
const VIRTIO_PCI_CAP_COMMON: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY: u8 = 2;
const VIRTIO_PCI_CAP_DEVICE: u8 = 4;
const VIRTIO_STATUS_ACKNOWLEDGE: u8 = 1;
const VIRTIO_STATUS_DRIVER: u8 = 2;
const VIRTIO_STATUS_DRIVER_OK: u8 = 4;
const VIRTIO_STATUS_FEATURES_OK: u8 = 8;
const VIRTIO_F_VERSION_1: u32 = 1 << 0;
const VIRTIO_NET_F_MAC: u32 = 1 << 5;
const VQ_SIZE: usize = 128;
const HEADER: usize = 12;
const FRAME_CAP: usize = 1514;
const BUFFER_CAP: usize = HEADER + FRAME_CAP;
const DESC_SIZE: usize = 16;
const USED_ELEM_SIZE: usize = 8;
const E1000_VENDOR: u16 = 0x8086;
const E1000_DEVICE: u16 = 0x100e;
const E1000_RING: usize = 128;
const E1000_BUFFER: usize = 2048;

#[derive(Clone, Copy)]
struct Region {
    virt: *mut u8,
    phys: u64,
    len: usize,
}

impl Region {
    fn from_dma(buf: DmaBuf) -> Self {
        Self {
            virt: buf.virt,
            phys: buf.phys,
            len: buf.len,
        }
    }
    fn ptr(&self, offset: usize) -> *mut u8 {
        if offset < self.len {
            // SAFETY: the offset is within the DMA allocation represented by this region.
            unsafe { self.virt.add(offset) }
        } else {
            ptr::null_mut()
        }
    }
}

struct Queue {
    desc: Region,
    avail: Region,
    used: Region,
    notify: *mut u8,
    queue_id: u16,
    size: u16,
    avail_idx: u16,
    used_idx: u16,
    buffers: Vec<Region>,
    inflight: [bool; VQ_SIZE],
}

#[derive(Clone, Copy)]
struct NotifyRegion {
    base: *mut u8,
    len: u64,
    multiplier: u32,
}

impl Queue {
    fn publish_available(&mut self, id: u16) {
        // SAFETY: these ring offsets are within the allocated available ring.
        unsafe {
            let slot = 4 + (self.avail_idx as usize % self.size as usize) * 2;
            write16(self.avail.ptr(slot), id);
            fence(Ordering::Release);
            self.avail_idx = self.avail_idx.wrapping_add(1);
            write16(self.avail.ptr(2), self.avail_idx);
        }
    }

    fn next_used(&mut self) -> Option<(usize, usize)> {
        // SAFETY: these ring offsets are within the allocated used ring.
        unsafe {
            fence(Ordering::Acquire);
            let idx = read16(self.used.ptr(2));
            if self.used_idx == idx {
                return None;
            }
            let slot = (self.used_idx as usize % self.size as usize) * USED_ELEM_SIZE;
            let id = read32(self.used.ptr(4 + slot)) as usize;
            let len = read32(self.used.ptr(8 + slot)) as usize;
            self.used_idx = self.used_idx.wrapping_add(1);
            Some((id, len))
        }
    }
}

pub struct VirtioNet {
    common: *mut u8,
    device_cfg: *mut u8,
    mac: [u8; 6],
    rx: Queue,
    tx: Queue,
    _dma: Vec<DmaBuf>,
    rx_cursor: u16,
}

impl VirtioNet {
    /// Probe the first QEMU virtio-net PCI function (transitional or modern).
    pub fn probe(pci: &'static dyn Pci, hal: &'static dyn Hal) -> Option<Self> {
        let dev = pci.devices().iter().find(|d| {
            d.vendor == VIRTIO_VENDOR && (d.device == NET_TRANSITIONAL || d.device == NET_MODERN)
        })?;
        Self::open(pci, hal, dev)
    }

    fn open(pci: &'static dyn Pci, hal: &'static dyn Hal, dev: &PciDevice) -> Option<Self> {
        pci.enable_bus_master(dev.addr);
        let mut common = None;
        let mut notify_cap = None;
        let mut notify_len = 0u64;
        let mut device_cfg = None;
        let mut notify_mult = 0u32;
        let mut cap = (pci.read32(dev.addr, 0x34) & 0xff) as u8;
        let mut visited = [false; 256];
        while cap >= 0x40 && !visited[cap as usize] {
            visited[cap as usize] = true;
            let next = cfg8(pci, dev.addr, cap as u16 + 1);
            // Skip non-vendor capabilities (MSI-X etc. come first on QEMU).
            if cfg8(pci, dev.addr, cap as u16) != 0x09 {
                cap = next;
                continue;
            }
            let len = cfg8(pci, dev.addr, cap as u16 + 2);
            let cfg_type = cfg8(pci, dev.addr, cap as u16 + 3);
            let bar_idx = cfg8(pci, dev.addr, cap as u16 + 4) as usize;
            if bar_idx < 6
                && let Bar::Mem {
                    phys, len: bar_len, ..
                } = dev.bars[bar_idx]
            {
                let offset = cfg32(pci, dev.addr, cap as u16 + 8) as u64;
                let region_len = cfg32(pci, dev.addr, cap as u16 + 12) as u64;
                if offset
                    .checked_add(region_len)
                    .is_some_and(|end| end <= bar_len)
                {
                    let base = hal.map_mmio(phys + offset, region_len as usize);
                    if !base.is_null() {
                        match cfg_type {
                            VIRTIO_PCI_CAP_COMMON if region_len >= 56 => common = Some(base),
                            VIRTIO_PCI_CAP_NOTIFY if len >= 20 && region_len >= 2 => {
                                notify_cap = Some(base);
                                notify_len = region_len;
                                notify_mult = cfg32(pci, dev.addr, cap as u16 + 16);
                            }
                            VIRTIO_PCI_CAP_DEVICE if region_len >= 6 => device_cfg = Some(base),
                            _ => {}
                        }
                    }
                }
            }
            cap = next;
        }
        let common = common?;
        let notify_base = notify_cap?;
        let device_cfg = device_cfg?;
        // SAFETY: these pointers are mapped from validated virtio PCI capabilities.
        unsafe {
            write8(common.add(0x14), 0);
            write8(common.add(0x14), VIRTIO_STATUS_ACKNOWLEDGE);
            write8(
                common.add(0x14),
                VIRTIO_STATUS_ACKNOWLEDGE | VIRTIO_STATUS_DRIVER,
            );
            write32(common.add(0x00), 0);
            let offered = read32(common.add(0x04));
            if offered & VIRTIO_NET_F_MAC == 0 {
                return None;
            }
            write32(common.add(0x08), 0);
            write32(common.add(0x0c), offered & VIRTIO_NET_F_MAC);
            write32(common.add(0x00), 1);
            let offered_hi = read32(common.add(0x04));
            if offered_hi & VIRTIO_F_VERSION_1 == 0 {
                return None;
            }
            write32(common.add(0x08), 1);
            write32(common.add(0x0c), VIRTIO_F_VERSION_1);
            write8(
                common.add(0x14),
                VIRTIO_STATUS_ACKNOWLEDGE | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK,
            );
            if read8(common.add(0x14)) & VIRTIO_STATUS_FEATURES_OK == 0 {
                return None;
            }
        }
        let mut dma = Vec::new();
        let notify_region = NotifyRegion {
            base: notify_base,
            len: notify_len,
            multiplier: notify_mult,
        };
        let rx = setup_queue(hal, common, notify_region, 0, &mut dma, true)?;
        let tx = setup_queue(hal, common, notify_region, 1, &mut dma, false)?;
        let mut mac = [0u8; 6];
        // SAFETY: the device configuration capability was mapped with at least six bytes.
        unsafe {
            for (i, b) in mac.iter_mut().enumerate() {
                *b = read8(device_cfg.add(i));
            }
        }
        // SAFETY: common points to a mapped common configuration capability of at least 56 bytes.
        unsafe {
            write8(
                common.add(0x14),
                VIRTIO_STATUS_ACKNOWLEDGE
                    | VIRTIO_STATUS_DRIVER
                    | VIRTIO_STATUS_FEATURES_OK
                    | VIRTIO_STATUS_DRIVER_OK,
            );
        }
        // SAFETY: the RX queue notify pointer is validated inside the mapped capability.
        unsafe { notify(&rx) };
        Some(Self {
            common,
            device_cfg,
            mac,
            rx,
            tx,
            _dma: dma,
            rx_cursor: 0,
        })
    }

    fn reclaim_tx(&mut self) {
        while let Some((id, _)) = self.tx.next_used() {
            if id < self.tx.inflight.len() {
                self.tx.inflight[id] = false;
            }
        }
    }
}

impl NetDevice for VirtioNet {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link_up(&self) -> bool {
        !self.common.is_null() && !self.device_cfg.is_null()
    }
    fn transmit(&mut self, frame: &[u8]) -> bool {
        if frame.len() > FRAME_CAP {
            return false;
        }
        self.reclaim_tx();
        let Some(id) = self.tx.inflight.iter().position(|v| !*v) else {
            return false;
        };
        let buf = self.tx.buffers[id];
        // SAFETY: id is selected from this queue's bounded buffer vector and storage is DMA-backed.
        unsafe {
            ptr::write_bytes(buf.virt, 0, HEADER);
            ptr::copy_nonoverlapping(frame.as_ptr(), buf.virt.add(HEADER), frame.len());
            let d = self.tx.desc.ptr(id * DESC_SIZE);
            write64(d, buf.phys);
            write32(d.add(8), (HEADER + frame.len()) as u32);
            write16(d.add(12), 0);
            write16(d.add(14), 0);
            self.tx.inflight[id] = true;
            self.tx.publish_available(id as u16);
            notify(&self.tx);
        }
        true
    }
    fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
        if let Some((id, len)) = self.rx.next_used() {
            // SAFETY: the used ring returns ownership of the buffer; id is bounds checked.
            unsafe {
                if id >= self.rx.buffers.len() {
                    return None;
                }
                let n = len.saturating_sub(HEADER).min(FRAME_CAP).min(out.len());
                if len >= HEADER {
                    ptr::copy_nonoverlapping(
                        self.rx.buffers[id].virt.add(HEADER),
                        out.as_mut_ptr(),
                        n,
                    );
                }
                self.rx.publish_available(id as u16);
                notify(&self.rx);
                self.rx_cursor = self.rx_cursor.wrapping_add(1);
                if len < HEADER {
                    return None;
                }
                Some(n)
            }
        } else {
            None
        }
    }
}

/// Intel 82540EM (QEMU e1000) compatibility driver.
pub struct E1000 {
    hal: &'static dyn Hal,
    regs: *mut u8,
    mac: [u8; 6],
    rx_desc: Region,
    tx_desc: Region,
    rx_buf: Region,
    tx_buf: Region,
    rx_index: usize,
    tx_index: usize,
    dma: Vec<DmaBuf>,
}

impl E1000 {
    pub fn probe(pci: &'static dyn Pci, hal: &'static dyn Hal) -> Option<Self> {
        let dev = pci
            .devices()
            .iter()
            .find(|d| d.vendor == E1000_VENDOR && d.device == E1000_DEVICE)?;
        let Bar::Mem { phys, len, .. } = dev.bars[0] else {
            return None;
        };
        if len < 0x6000 {
            return None;
        }
        pci.enable_bus_master(dev.addr);
        let regs = hal.map_mmio(phys, len as usize);
        if regs.is_null() {
            return None;
        }
        // SAFETY: BAR0 was validated as a memory region large enough for the 82540EM registers.
        unsafe {
            reg_write(regs, 0x00d8, u32::MAX);
            let _ = reg_read(regs, 0x00c0);
            reg_write(regs, 0x0000, reg_read(regs, 0x0000) | (1 << 26));
        }
        hal.delay_us(10_000);
        let mut dma = Vec::new();
        let _rx_desc = alloc_region(hal, &mut dma, E1000_RING * 16, 128)?;
        let _tx_desc = alloc_region(hal, &mut dma, E1000_RING * 16, 128)?;
        let _rx_buf = alloc_region(hal, &mut dma, E1000_RING * E1000_BUFFER, 4096)?;
        let _tx_buf = alloc_region(hal, &mut dma, E1000_RING * E1000_BUFFER, 4096)?;
        let rx_desc = Region::from_dma(dma[0]);
        let tx_desc = Region::from_dma(dma[1]);
        let rx_buf = Region::from_dma(dma[2]);
        let tx_buf = Region::from_dma(dma[3]);
        // SAFETY: all register and descriptor locations below are in mapped BAR0 or sized DMA regions.
        unsafe {
            for i in 0..E1000_RING {
                write64(rx_desc.ptr(i * 16), rx_buf.phys + (i * E1000_BUFFER) as u64);
                write64(tx_desc.ptr(i * 16), tx_buf.phys + (i * E1000_BUFFER) as u64);
                write8(tx_desc.ptr(i * 16 + 12), 1);
            }
            reg_write(regs, 0x2800, rx_desc.phys as u32);
            reg_write(regs, 0x2804, (rx_desc.phys >> 32) as u32);
            reg_write(regs, 0x2808, (E1000_RING * 16) as u32);
            reg_write(regs, 0x2810, 0);
            reg_write(regs, 0x2818, (E1000_RING - 1) as u32);
            reg_write(regs, 0x3800, tx_desc.phys as u32);
            reg_write(regs, 0x3804, (tx_desc.phys >> 32) as u32);
            reg_write(regs, 0x3808, (E1000_RING * 16) as u32);
            reg_write(regs, 0x3810, 0);
            reg_write(regs, 0x3818, 0);
            reg_write(regs, 0x0410, 0x0060_200a);
            reg_write(
                regs,
                0x0400,
                (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12),
            );
            reg_write(regs, 0x0100, (1 << 1) | (1 << 15) | (1 << 26));
        }
        let ral = unsafe { reg_read(regs, 0x5400) };
        let rah = unsafe { reg_read(regs, 0x5404) };
        let mac = [
            ral as u8,
            (ral >> 8) as u8,
            (ral >> 16) as u8,
            (ral >> 24) as u8,
            rah as u8,
            (rah >> 8) as u8,
        ];
        if mac == [0; 6] || mac == [0xff; 6] {
            return None;
        }
        Some(Self {
            hal,
            regs,
            mac,
            rx_desc,
            tx_desc,
            rx_buf,
            tx_buf,
            rx_index: 0,
            tx_index: 0,
            dma,
        })
    }
}

impl NetDevice for E1000 {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link_up(&self) -> bool {
        // SAFETY: STATUS is a 32-bit register in the validated MMIO BAR.
        unsafe { reg_read(self.regs, 0x0008) & (1 << 1) != 0 }
    }
    fn transmit(&mut self, frame: &[u8]) -> bool {
        if frame.is_empty() || frame.len() > FRAME_CAP {
            return false;
        }
        let i = self.tx_index;
        // SAFETY: descriptor and packet-buffer offsets are bounded by the 128-entry DMA rings.
        unsafe {
            let d = self.tx_desc.ptr(i * 16);
            if read8(d.add(12)) & 1 == 0 {
                return false;
            }
            let buf = self.tx_buf.ptr(i * E1000_BUFFER);
            ptr::copy_nonoverlapping(frame.as_ptr(), buf, frame.len());
            write16(d.add(8), frame.len() as u16);
            write8(d.add(11), 0x0b); // EOP | IFCS | RS
            write8(d.add(12), 0);
            self.tx_index = (i + 1) % E1000_RING;
            reg_write(self.regs, 0x3818, self.tx_index as u32);
        }
        true
    }
    fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
        let i = self.rx_index;
        // SAFETY: descriptor and packet-buffer offsets are bounded by the 128-entry DMA rings.
        unsafe {
            let d = self.rx_desc.ptr(i * 16);
            if read8(d.add(12)) & 1 == 0 {
                return None;
            }
            let len = read16(d.add(8)) as usize;
            let n = len.min(FRAME_CAP).min(out.len());
            if len <= E1000_BUFFER {
                ptr::copy_nonoverlapping(self.rx_buf.ptr(i * E1000_BUFFER), out.as_mut_ptr(), n);
            }
            write16(d.add(8), 0);
            write8(d.add(12), 0);
            write8(d.add(13), 0);
            self.rx_index = (i + 1) % E1000_RING;
            reg_write(self.regs, 0x2818, i as u32);
            if len == 0 || len > E1000_BUFFER {
                None
            } else {
                Some(n)
            }
        }
    }
}

impl Drop for E1000 {
    fn drop(&mut self) {
        // SAFETY: BAR0 remains mapped for the lifetime of the probed device.
        unsafe {
            reg_write(self.regs, 0x0100, 0);
            reg_write(self.regs, 0x0400, 0);
        }
        for buf in self.dma.drain(..) {
            self.hal.dma_free(buf);
        }
    }
}

fn setup_queue(
    hal: &dyn Hal,
    common: *mut u8,
    notify_region: NotifyRegion,
    index: u16,
    dma: &mut Vec<DmaBuf>,
    rx: bool,
) -> Option<Queue> {
    // SAFETY: common is mapped from the validated common capability; queue DMA regions are sized below.
    unsafe {
        write16(common.add(0x16), index);
        let qsz = read16(common.add(0x18)).min(VQ_SIZE as u16);
        if qsz == 0 {
            return None;
        }
        let desc = alloc_region(hal, dma, qsz as usize * DESC_SIZE, 16)?;
        let avail = alloc_region(hal, dma, 6 + qsz as usize * 2, 2)?;
        let used = alloc_region(hal, dma, 6 + qsz as usize * USED_ELEM_SIZE, 4)?;
        let mut buffers = Vec::with_capacity(qsz as usize);
        let inflight = [false; VQ_SIZE];
        for id in 0..qsz as usize {
            let buf = alloc_region(hal, dma, BUFFER_CAP, 16)?;
            buffers.push(buf);
            ptr::write_bytes(buf.virt, 0, BUFFER_CAP);
            let d = desc.ptr(id * DESC_SIZE);
            write64(d, buf.phys);
            write32(d.add(8), BUFFER_CAP as u32);
            write16(d.add(12), if rx { 2 } else { 0 });
            write16(d.add(14), 0);
            if rx {
                write16(avail.ptr(4 + id * 2), id as u16);
            }
        }
        write16(avail.ptr(2), if rx { qsz } else { 0 });
        write16(common.add(0x18), qsz);
        write64(common.add(0x20), desc.phys);
        write64(common.add(0x28), avail.phys);
        write64(common.add(0x30), used.phys);
        let notify_off = read16(common.add(0x1e)) as u32;
        let notify_byte_off = notify_off.checked_mul(notify_region.multiplier)? as u64;
        if notify_byte_off.checked_add(2)? > notify_region.len {
            return None;
        }
        let notify_ptr = notify_region.base.add(notify_byte_off as usize);
        write16(common.add(0x1c), 1);
        Some(Queue {
            desc,
            avail,
            used,
            notify: notify_ptr,
            queue_id: index,
            size: qsz,
            avail_idx: if rx { qsz } else { 0 },
            used_idx: 0,
            buffers,
            inflight,
        })
    }
}

fn alloc_region(hal: &dyn Hal, dma: &mut Vec<DmaBuf>, len: usize, align: usize) -> Option<Region> {
    let b = hal.dma_alloc(len, align)?;
    if b.virt.is_null() || b.len < len {
        hal.dma_free(b);
        return None;
    }
    // SAFETY: HAL returned a live DMA allocation at least `len` bytes long.
    unsafe {
        ptr::write_bytes(b.virt, 0, len);
    }
    let r = Region::from_dma(b);
    dma.push(b);
    Some(r)
}
fn cfg32(p: &dyn Pci, a: PciAddr, off: u16) -> u32 {
    p.read32(a, off & !3)
}
unsafe fn reg_read(regs: *mut u8, offset: usize) -> u32 {
    // SAFETY: caller validates that this offset is within the mapped BAR.
    u32::from_le(unsafe { ptr::read_volatile(regs.add(offset).cast()) })
}
unsafe fn reg_write(regs: *mut u8, offset: usize, value: u32) {
    // SAFETY: caller validates that this offset is within the mapped BAR.
    unsafe { ptr::write_volatile(regs.add(offset).cast(), value.to_le()) };
}
fn cfg16(p: &dyn Pci, a: PciAddr, off: u16) -> u32 {
    (cfg32(p, a, off) >> ((off & 2) * 8)) & 0xffff
}
fn cfg8(p: &dyn Pci, a: PciAddr, off: u16) -> u8 {
    (cfg32(p, a, off) >> ((off & 3) * 8)) as u8
}
unsafe fn read8(p: *mut u8) -> u8 {
    // SAFETY: callers pass a mapped device or allocated DMA pointer.
    unsafe { ptr::read_volatile(p) }
}
unsafe fn read16(p: *mut u8) -> u16 {
    // SAFETY: callers pass aligned mapped device or DMA storage.
    u16::from_le(unsafe { ptr::read_volatile(p.cast()) })
}
unsafe fn read32(p: *mut u8) -> u32 {
    // SAFETY: callers pass aligned mapped device or DMA storage.
    u32::from_le(unsafe { ptr::read_volatile(p.cast()) })
}
unsafe fn write8(p: *mut u8, v: u8) {
    // SAFETY: callers pass a mapped device or allocated DMA pointer.
    unsafe { ptr::write_volatile(p, v) };
}
unsafe fn write16(p: *mut u8, v: u16) {
    // SAFETY: callers pass aligned mapped device or DMA storage.
    unsafe { ptr::write_volatile(p.cast(), v.to_le()) };
}
unsafe fn write32(p: *mut u8, v: u32) {
    // SAFETY: callers pass aligned mapped device or DMA storage.
    unsafe { ptr::write_volatile(p.cast(), v.to_le()) };
}
unsafe fn write64(p: *mut u8, v: u64) {
    // SAFETY: callers pass aligned mapped device or DMA storage.
    unsafe { ptr::write_volatile(p.cast(), v.to_le()) };
}
unsafe fn notify(q: &Queue) {
    // SAFETY: notify points into a mapped virtio notify capability.
    unsafe { write16(q.notify, q.queue_id) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_queue(size: u16) -> (Queue, Box<[u8]>, Box<[u8]>, Box<[u8]>) {
        let desc = vec![0u8; size as usize * DESC_SIZE].into_boxed_slice();
        let avail = vec![0u8; 6 + size as usize * 2].into_boxed_slice();
        let used = vec![0u8; 6 + size as usize * USED_ELEM_SIZE].into_boxed_slice();
        let queue = Queue {
            desc: Region {
                virt: ptr::null_mut(),
                phys: 0,
                len: 0,
            },
            avail: Region {
                virt: avail.as_ptr() as *mut u8,
                phys: 0,
                len: avail.len(),
            },
            used: Region {
                virt: used.as_ptr() as *mut u8,
                phys: 0,
                len: used.len(),
            },
            notify: ptr::null_mut(),
            queue_id: 0,
            size,
            avail_idx: 0,
            used_idx: 0,
            buffers: Vec::new(),
            inflight: [false; VQ_SIZE],
        };
        (queue, desc, avail, used)
    }

    #[test]
    fn available_ring_wraps_and_used_ring_is_reclaimed() {
        let (mut q, _desc, avail, used) = test_queue(2);
        q.avail_idx = u16::MAX;
        q.publish_available(7);
        assert_eq!(q.avail_idx, 0);
        // The first published entry is at slot 1 because the old index was 65535.
        // SAFETY: the test allocated the available ring with an entry at offset 6.
        assert_eq!(unsafe { read16(q.avail.ptr(6)) }, 7);

        // SAFETY: the test allocated a used ring large enough for this element and index.
        unsafe {
            write32(q.used.ptr(4), 3);
            write32(q.used.ptr(8), 99);
            write16(q.used.ptr(2), 1);
        }
        assert_eq!(q.next_used(), Some((3, 99)));
        assert_eq!(q.next_used(), None);
        drop((avail, used));
    }

    #[test]
    fn used_ring_index_wraps() {
        let (mut q, _desc, _avail, _used) = test_queue(4);
        q.used_idx = u16::MAX;
        // SAFETY: the test allocated a used ring with a valid index field.
        unsafe {
            write16(q.used.ptr(2), 0);
        }
        assert_eq!(q.next_used(), Some((0, 0)));
        assert_eq!(q.used_idx, 0);
    }
}
