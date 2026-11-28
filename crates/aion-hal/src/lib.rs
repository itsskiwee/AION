//! Hardware abstraction contract between the kernel (implementor, G1) and
//! drivers (aion-nic, aion-audio). Changes go through the main agent.
#![cfg_attr(not(test), no_std)]

/// Physically contiguous, zeroed DMA memory.
#[derive(Clone, Copy, Debug)]
pub struct DmaBuf {
    pub virt: *mut u8,
    pub phys: u64,
    pub len: usize,
}

pub trait Hal {
    fn dma_alloc(&self, len: usize, align: usize) -> Option<DmaBuf>;
    fn dma_free(&self, buf: DmaBuf);
    /// Uncached mapping of a device register range.
    fn map_mmio(&self, phys: u64, len: usize) -> *mut u8;
    /// Monotonic nanoseconds since boot.
    fn now_ns(&self) -> u64;
    fn delay_us(&self, us: u64);
    /// RDRAND when available, else a TSC-derived mix. Not for long-term keys without RDRAND.
    fn random_u64(&self) -> u64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciAddr {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    None,
    Mem { phys: u64, len: u64, prefetch: bool },
    Io { port: u16, len: u16 },
}

#[derive(Clone, Copy, Debug)]
pub struct PciDevice {
    pub addr: PciAddr,
    pub vendor: u16,
    pub device: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub bars: [Bar; 6],
}

pub trait Pci {
    fn devices(&self) -> &[PciDevice];
    fn read32(&self, addr: PciAddr, offset: u16) -> u32;
    fn write32(&self, addr: PciAddr, offset: u16, value: u32);
    fn enable_bus_master(&self, addr: PciAddr);
    /// Route the device's interrupt (MSI-X, MSI, else IOAPIC INTx) to `handler`.
    /// Handlers run in interrupt context: acknowledge the device, set a flag, return.
    fn alloc_irq(&self, addr: PciAddr, handler: fn()) -> Option<u8>;
}

pub trait NetDevice {
    fn mac(&self) -> [u8; 6];
    fn link_up(&self) -> bool;
    /// Queue one Ethernet frame (no FCS). Returns false if the TX ring is full.
    fn transmit(&mut self, frame: &[u8]) -> bool;
    /// Non-blocking: copy one received frame into `out` and return its length.
    fn receive(&mut self, out: &mut [u8]) -> Option<usize>;
}

pub trait AudioDevice {
    /// Capture is always delivered as 16 kHz mono i16 (the driver resamples).
    fn start_capture(&mut self) -> bool;
    fn read_capture(&mut self, out: &mut [i16]) -> usize;
    /// Queue 16 kHz mono i16 for playback; returns samples accepted. Non-blocking.
    fn play(&mut self, pcm: &[i16]) -> usize;
    fn stop_playback(&mut self);
    fn set_volume(&mut self, percent: u8);
}
