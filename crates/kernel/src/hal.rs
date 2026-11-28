//! `aion_hal::Hal` for drivers: DMA memory, MMIO mappings, a TSC-based
//! monotonic clock and hardware randomness.
//!
//! Drivers and services get it with `crate::hal::get()`.

use aion_hal::{DmaBuf, Hal};
use aion_x86_io::{inb, outb};
use core::arch::x86_64::{__cpuid, _rdtsc};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// DMA buffers stay below 4 GiB so 32-bit-only DMA engines (HDA, e1000) work.
const DMA_LIMIT: u64 = 1 << 32;

static TSC_HZ: AtomicU64 = AtomicU64::new(0);
static TSC_BASE: AtomicU64 = AtomicU64::new(0);
static RDRAND: AtomicU64 = AtomicU64::new(0);

pub struct KernelHal;

static HAL: KernelHal = KernelHal;

pub fn get() -> &'static dyn Hal {
    &HAL
}

/// Calibrate the TSC (CPUID leaf 0x15/0x16, else 50 ms of PIT channel 2).
/// Call once during boot with interrupts disabled.
pub fn init() {
    let hz = cpuid_tsc_hz().unwrap_or_else(pit_calibrate);
    TSC_HZ.store(hz.max(100_000_000), Relaxed);
    // SAFETY: RDTSC is available on every x86-64 CPU.
    TSC_BASE.store(unsafe { _rdtsc() }, Relaxed);
    let rdrand = __cpuid(1).ecx & (1 << 30) != 0;
    RDRAND.store(u64::from(rdrand), Relaxed);
    let mut line = crate::SerialWriter;
    let _ = core::fmt::Write::write_fmt(
        &mut line,
        format_args!(
            "AION: CLOCK tsc_mhz={} rdrand={}\n",
            TSC_HZ.load(Relaxed) / 1_000_000,
            u8::from(rdrand)
        ),
    );
}

pub fn now_ns() -> u64 {
    // SAFETY: RDTSC is available on every x86-64 CPU.
    let ticks = unsafe { _rdtsc() }.wrapping_sub(TSC_BASE.load(Relaxed));
    let hz = TSC_HZ.load(Relaxed).max(1);
    ((ticks as u128 * 1_000_000_000) / hz as u128) as u64
}

fn cpuid_tsc_hz() -> Option<u64> {
    let max = __cpuid(0).eax;
    if max >= 0x15 {
        let leaf = __cpuid(0x15);
        if leaf.eax != 0 && leaf.ebx != 0 && leaf.ecx != 0 {
            return Some(leaf.ecx as u64 * leaf.ebx as u64 / leaf.eax as u64);
        }
    }
    if max >= 0x16 {
        let mhz = __cpuid(0x16).eax & 0xffff;
        if mhz != 0 {
            return Some(mhz as u64 * 1_000_000);
        }
    }
    None
}

fn pit_calibrate() -> u64 {
    // PIT channel 2, gated through port 0x61, one-shot over 50 ms.
    const COUNT: u16 = 59_659; // 1_193_182 Hz * 0.05 s
    // SAFETY: boot CPU owns the PIT and the port-0x61 gate during setup.
    unsafe {
        let gate = inb(0x61);
        outb(0x61, (gate & !0x02) | 0x01);
        outb(0x43, 0xb0);
        outb(0x42, COUNT as u8);
        outb(0x42, (COUNT >> 8) as u8);
        // Reload the counter by toggling the gate.
        let g = inb(0x61);
        outb(0x61, g & !0x01);
        outb(0x61, g | 0x01);
        let start = _rdtsc();
        let mut spins = 0u64;
        while inb(0x61) & 0x20 == 0 {
            spins += 1;
            if spins > 200_000_000 {
                outb(0x61, gate);
                return 2_000_000_000;
            }
        }
        let end = _rdtsc();
        outb(0x61, gate);
        (end - start) * 20
    }
}

fn rdrand64() -> Option<u64> {
    if RDRAND.load(Relaxed) == 0 {
        return None;
    }
    for _ in 0..10 {
        let value: u64;
        let ok: u8;
        // SAFETY: CPUID reported RDRAND support.
        unsafe {
            core::arch::asm!("rdrand {v}", "setc {ok}", v = out(reg) value, ok = out(reg_byte) ok,
                             options(nomem, nostack));
        }
        if ok != 0 {
            return Some(value);
        }
    }
    None
}

impl Hal for KernelHal {
    fn dma_alloc(&self, len: usize, align: usize) -> Option<DmaBuf> {
        let (phys, virt) = crate::mm::alloc_contiguous(len, align.max(4096), DMA_LIMIT)?;
        Some(DmaBuf { virt, phys, len })
    }

    fn dma_free(&self, buf: DmaBuf) {
        crate::mm::free_contiguous(buf.phys, buf.len);
    }

    fn map_mmio(&self, phys: u64, len: usize) -> *mut u8 {
        crate::mm::map_mmio(phys, len).unwrap_or(core::ptr::null_mut())
    }

    fn now_ns(&self) -> u64 {
        now_ns()
    }

    fn delay_us(&self, us: u64) {
        let end = now_ns().saturating_add(us.saturating_mul(1000));
        while now_ns() < end {
            core::hint::spin_loop();
        }
    }

    fn random_u64(&self) -> u64 {
        rdrand64().unwrap_or_else(|| {
            // SplitMix64 over the TSC: unpredictable enough for TCP ISNs and
            // session tokens in a demo; not for long-term keys.
            // SAFETY: RDTSC is available on every x86-64 CPU.
            let mut z = unsafe { _rdtsc() }.wrapping_add(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        })
    }
}

/// Boot self-test through the trait objects drivers use: DMA round trip,
/// an uncached MMIO read of the IOAPIC version register, and randomness.
pub fn self_test() {
    let hal = get();
    let dma = hal.dma_alloc(64 * 1024, 4096).map(|buf| {
        // SAFETY: the buffer is 64 KiB of zeroed, mapped DMA memory.
        let ok = unsafe {
            let words = core::slice::from_raw_parts_mut(buf.virt.cast::<u32>(), buf.len / 4);
            let zeroed = words.iter().all(|&w| w == 0);
            for (i, w) in words.iter_mut().enumerate() {
                *w = i as u32;
            }
            zeroed && words[1234] == 1234 && buf.phys < DMA_LIMIT && buf.phys % 4096 == 0
        };
        hal.dma_free(buf);
        ok
    });
    // IOAPIC at its architectural default; IOREGSEL=1 selects the version register.
    let ioapic = hal.map_mmio(0xfec0_0000, 0x20);
    let version = if ioapic.is_null() {
        None
    } else {
        // SAFETY: the IOAPIC window is mapped uncached; this read is side-effect free.
        unsafe {
            ioapic.cast::<u32>().write_volatile(1);
            Some(ioapic.add(0x10).cast::<u32>().read_volatile())
        }
    };
    let (a, b) = (hal.random_u64(), hal.random_u64());
    let start = hal.now_ns();
    hal.delay_us(1000);
    let elapsed_us = (hal.now_ns() - start) / 1000;
    let mut line = crate::SerialWriter;
    let _ = core::fmt::Write::write_fmt(
        &mut line,
        format_args!(
            "AION: HAL_SELFTEST dma={} mmio_ioapic_ver=0x{:x} random={} delay_1ms_us={}\n",
            match dma {
                Some(true) => "ok",
                Some(false) => "BAD",
                None => "ALLOC_FAIL",
            },
            version.unwrap_or(0) & 0xff,
            if a != b { "ok" } else { "BAD" },
            elapsed_us
        ),
    );
}
