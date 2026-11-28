//! Minimal polled modern virtio-blk driver (one request at a time).
//! All methods run on the foreground kernel path; no IRQ handler touches it.

use aion_hal::{Bar, DmaBuf, PciAddr};
use core::{
    ptr::{read_volatile, write_volatile},
    sync::atomic::{AtomicBool, Ordering},
};

const VIRTIO_VENDOR: u16 = 0x1af4;
const DEVICE_IDS: [u16; 2] = [0x1042, 0x1001];
const STATUS_ACK: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_DRIVER_OK: u8 = 4;
const STATUS_FEATURES_OK: u8 = 8;
const FEATURE_VERSION_1: u32 = 1;
const QUEUE_BYTES: usize = 4096;
const QUEUE_SIZE: u16 = 8;
const DESC_OFFSET: usize = 0;
const AVAIL_OFFSET: usize = 128;
const USED_OFFSET: usize = 256;
const DATA_OFFSET: usize = 512;
const HEADER_OFFSET: usize = 1536;
const STATUS_OFFSET: usize = 1544;
const SECTOR_SIZE: usize = 512;
const POLL_LIMIT: usize = 5_000_000;

struct Driver {
    queue: DmaBuf,
    common: *mut u8,
    notify: *mut u8,
    notify_multiplier: u32,
    queue_index: u16,
    queue_size: u16,
    sectors: u64,
    avail_idx: u16,
    used_idx: u16,
}

static mut DRIVER: Option<Driver> = None;
static READY: AtomicBool = AtomicBool::new(false);

pub fn init() -> bool {
    if READY.load(Ordering::Acquire) {
        return true;
    }
    let pci = crate::pci::get();
    let Some(device) = pci
        .devices()
        .iter()
        .find(|d| d.vendor == VIRTIO_VENDOR && DEVICE_IDS.contains(&d.device))
        .copied()
    else {
        return false;
    };
    let Some((common, notify, device_cfg, notify_multiplier)) =
        capabilities(device.addr, &device.bars)
    else {
        return false;
    };
    pci.enable_bus_master(device.addr);
    // SAFETY: capability offsets are within mapped virtio PCI BAR regions.
    unsafe {
        write_volatile(common.add(20), 0);
        let mut reset = false;
        for _ in 0..POLL_LIMIT {
            if read_volatile(common.add(20)) == 0 {
                reset = true;
                break;
            }
        }
        if !reset {
            return false;
        }
        write_volatile(common.add(20), STATUS_ACK);
        write_volatile(common.add(20), STATUS_ACK | STATUS_DRIVER);

        write_volatile(common, 1); // device_feature_select = high 32 bits
        let high = read_volatile(common.add(4) as *const u32);
        if high & FEATURE_VERSION_1 == 0 {
            return false;
        }
        write_volatile(common.add(8), 0);
        write_volatile(common.add(12) as *mut u32, 0);
        write_volatile(common.add(8), 1);
        write_volatile(common.add(12) as *mut u32, 1); // VIRTIO_F_VERSION_1
        write_volatile(
            common.add(20),
            STATUS_ACK | STATUS_DRIVER | STATUS_FEATURES_OK,
        );
        if read_volatile(common.add(20)) & STATUS_FEATURES_OK == 0 {
            return false;
        }

        write_volatile(common.add(22) as *mut u16, 0); // queue_select
        let offered = read_volatile(common.add(24) as *const u16);
        let queue_size = offered.min(QUEUE_SIZE);
        if queue_size < 3 {
            return false;
        }
        let Some(queue) = crate::hal::get().dma_alloc(QUEUE_BYTES, 4096) else {
            return false;
        };
        core::ptr::write_bytes(queue.virt, 0, queue.len);
        write_volatile(common.add(24) as *mut u16, queue_size);
        write_volatile(common.add(32) as *mut u64, queue.phys + DESC_OFFSET as u64);
        write_volatile(common.add(40) as *mut u64, queue.phys + AVAIL_OFFSET as u64);
        write_volatile(common.add(48) as *mut u64, queue.phys + USED_OFFSET as u64);
        write_volatile(common.add(28) as *mut u16, 1); // queue_enable
        let capacity_low = read_volatile(device_cfg as *const u32) as u64;
        let capacity_high = read_volatile(device_cfg.add(4) as *const u32) as u64;
        let sectors = (capacity_high << 32) | capacity_low;
        let status = read_volatile(common.add(20));
        if sectors == 0 || status & STATUS_FEATURES_OK == 0 {
            return false;
        }
        write_volatile(common.add(20), status | STATUS_DRIVER_OK);
        let driver = Driver {
            queue,
            common,
            notify,
            notify_multiplier,
            queue_index: 0,
            queue_size,
            sectors,
            avail_idx: 0,
            used_idx: 0,
        };
        let status_ptr = driver.queue.virt.add(STATUS_OFFSET);
        write_volatile(status_ptr, 0xff);
        // SAFETY: single foreground initialization, before the desktop can issue disk I/O.
        *core::ptr::addr_of_mut!(DRIVER) = Some(driver);
    }
    READY.store(true, Ordering::Release);
    let mut log = crate::SerialWriter;
    // SAFETY: the driver was published immediately above and is immutable here.
    let _ = core::fmt::Write::write_fmt(
        &mut log,
        format_args!("AION: DISK_READY sectors={}\n", unsafe {
            (*core::ptr::addr_of!(DRIVER))
                .as_ref()
                .map_or(0, |d| d.sectors)
        }),
    );
    true
}

pub fn sectors() -> Option<u64> {
    // SAFETY: driver is initialized once before callers use it.
    unsafe { (*core::ptr::addr_of!(DRIVER)).as_ref().map(|d| d.sectors) }
}

pub fn read_sector(lba: u64, out: &mut [u8; SECTOR_SIZE]) -> Result<(), ()> {
    request(lba, out.as_mut_ptr(), false)
}

pub fn write_sector(lba: u64, data: &[u8; SECTOR_SIZE]) -> Result<(), ()> {
    request(lba, data.as_ptr() as *mut u8, true)
}

fn request(lba: u64, buffer: *mut u8, write: bool) -> Result<(), ()> {
    if !READY.load(Ordering::Acquire) {
        return Err(());
    }
    // SAFETY: all disk I/O is serialized on the foreground kernel path.
    let driver = unsafe { (*core::ptr::addr_of_mut!(DRIVER)).as_mut().ok_or(())? };
    if lba >= driver.sectors {
        return Err(());
    }
    // SAFETY: the queue and request fields are within the retained DMA allocation.
    unsafe {
        let queue = driver.queue.virt;
        let header = queue.add(HEADER_OFFSET);
        write_volatile(header as *mut u32, if write { 1 } else { 0 });
        write_volatile(header.add(4) as *mut u32, 0);
        write_volatile(header.add(8) as *mut u64, lba);
        write_volatile(queue.add(STATUS_OFFSET), 0xff);
        if write {
            core::ptr::copy_nonoverlapping(buffer, queue.add(DATA_OFFSET), SECTOR_SIZE);
        }

        write_desc(queue, 0, driver.queue.phys + HEADER_OFFSET as u64, 16, 1, 1);
        write_desc(
            queue,
            1,
            driver.queue.phys + DATA_OFFSET as u64,
            SECTOR_SIZE as u32,
            1 | if write { 0 } else { 2 },
            2,
        );
        write_desc(queue, 2, driver.queue.phys + STATUS_OFFSET as u64, 1, 2, 0);
        let ring = queue.add(AVAIL_OFFSET);
        write_volatile(
            ring.add(4 + (driver.avail_idx as usize % driver.queue_size as usize) * 2) as *mut u16,
            0,
        );
        core::sync::atomic::fence(Ordering::Release);
        driver.avail_idx = driver.avail_idx.wrapping_add(1);
        write_volatile(ring.add(2) as *mut u16, driver.avail_idx);
        core::sync::atomic::fence(Ordering::SeqCst);
        let notify_offset =
            read_volatile(driver.common.add(30) as *const u16) as u32 * driver.notify_multiplier;
        let notify_ptr = driver.notify.add(notify_offset as usize) as *mut u16;
        write_volatile(notify_ptr, driver.queue_index);

        let used = queue.add(USED_OFFSET);
        let mut complete = false;
        for _ in 0..POLL_LIMIT {
            core::sync::atomic::fence(Ordering::Acquire);
            let used_idx = read_volatile(used.add(2) as *const u16);
            if used_idx != driver.used_idx {
                driver.used_idx = used_idx;
                complete = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !complete || read_volatile(queue.add(STATUS_OFFSET)) != 0 {
            return Err(());
        }
        if !write {
            core::ptr::copy_nonoverlapping(queue.add(DATA_OFFSET), buffer, SECTOR_SIZE);
        }
    }
    Ok(())
}

// SAFETY: caller provides a live DMA queue allocation and index < 3.
unsafe fn write_desc(queue: *mut u8, index: usize, addr: u64, len: u32, flags: u16, next: u16) {
    // SAFETY: the descriptor table begins at queue and has three 16-byte entries.
    let desc = unsafe { queue.add(index * 16) };
    // SAFETY: all fields are within the descriptor's 16-byte allocation.
    unsafe {
        write_volatile(desc as *mut u64, addr);
        write_volatile(desc.add(8) as *mut u32, len);
        write_volatile(desc.add(12) as *mut u16, flags);
        write_volatile(desc.add(14) as *mut u16, next);
    }
}

fn capabilities(addr: PciAddr, bars: &[Bar; 6]) -> Option<(*mut u8, *mut u8, *mut u8, u32)> {
    let pci = crate::pci::get();
    let mut ptr = (pci.read32(addr, 0x34) & 0xff) as u16;
    let mut common = core::ptr::null_mut();
    let mut notify = core::ptr::null_mut();
    let mut config = core::ptr::null_mut();
    let mut multiplier = 0;
    let mut visited = 0;
    while ptr >= 0x40 && visited < 48 {
        visited += 1;
        let header = pci.read32(addr, ptr);
        let id = header as u8;
        let next = ((header >> 8) & 0xff) as u16;
        let cfg_type = (header >> 24) as u8;
        if id == 0x09 {
            let bar = (pci.read32(addr, ptr + 4) & 0xff) as usize;
            let offset = pci.read32(addr, ptr + 8) as u64;
            let length = pci.read32(addr, ptr + 12) as usize;
            if bar < bars.len() {
                if let Bar::Mem { phys, len, .. } = bars[bar] {
                    if offset
                        .checked_add(length as u64)
                        .is_some_and(|end| end <= len)
                    {
                        // SAFETY: BAR range and PCI capability bounds were validated above.
                        let base = crate::hal::get().map_mmio(phys + offset, length);
                        if !base.is_null() {
                            match cfg_type {
                                1 => common = base,
                                2 => {
                                    notify = base;
                                    multiplier = pci.read32(addr, ptr + 16);
                                }
                                4 => config = base,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        if next == 0 || next == ptr {
            break;
        }
        ptr = next;
    }
    if common.is_null() || notify.is_null() || config.is_null() || multiplier == 0 {
        None
    } else {
        Some((common, notify, config, multiplier))
    }
}
