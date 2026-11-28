//! Intel High Definition Audio controller and codec discovery.
//!
//! This module deliberately separates MMIO access (`RegisterIo`) from the
//! controller logic so the command-ring and codec discovery paths can be
//! exercised by host tests without mapping physical hardware.
use aion_hal::{Bar, DmaBuf, Hal, Pci, PciAddr, PciDevice};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};

const GCAP: usize = 0x00;
const GCTL: usize = 0x08;
const STATESTS: usize = 0x0e;
const CORBLBASE: usize = 0x40;
const CORBUBASE: usize = 0x44;
const CORBWP: usize = 0x48;
const CORBRP: usize = 0x4a;
const CORBCTL: usize = 0x4c;
const CORBSIZE: usize = 0x4e;
const RIRBLBASE: usize = 0x50;
const RIRBUBASE: usize = 0x54;
const RIRBWP: usize = 0x58;
const RINTCNT: usize = 0x5a;
const RIRBCTL: usize = 0x5c;
const RIRBSTS: usize = 0x5d;
const RIRBSIZE: usize = 0x5e;
const ICOI: usize = 0x60;
const ICII: usize = 0x64;
const ICIS: usize = 0x68;
const STREAM_BASE: usize = 0x80;
const STREAM_STRIDE: usize = 0x20;
const STREAM_CTL: usize = 0x00;
const STREAM_LPIB: usize = 0x04;
const STREAM_CBL: usize = 0x08;
const STREAM_LVI: usize = 0x0c;
const STREAM_FMT: usize = 0x12;
const STREAM_BDPL: usize = 0x18;
const STREAM_BDPU: usize = 0x1c;
const STREAM_RUN: u32 = 2;
const STREAM_RESET: u32 = 1;
const PERIOD_BYTES: usize = 480 * 4; // 10 ms, 48 kHz, stereo, 16-bit
const PERIODS: usize = 4;

const GCTL_CRST: u32 = 1;
const CORB_RUN: u32 = 2;
const RIRB_RUN: u32 = 2;
const RIRB_RESPONSE: u32 = 1;
const ICIS_BUSY: u32 = 1;
const ICIS_VALID: u32 = 2;
const RING_BYTES: usize = 256 * 4;
/// Converter/stream format: 48 kHz, 16 bits, 2 channels.
const FORMAT_48K_16_STEREO: u16 = 0x0011;
const POLL_LIMIT: usize = 200_000;
/// Codec verbs answer within microseconds; 20 ms (2000 x 10 us) is generous.
const VERB_POLL_LIMIT: usize = 2_000;

/// MMIO register interface used by the controller; mocks may emulate codec
/// responses and ring position changes without real hardware.
pub trait RegisterIo {
    fn read8(&self, offset: usize) -> u8;
    fn read16(&self, offset: usize) -> u16;
    fn read32(&self, offset: usize) -> u32;
    fn write8(&self, offset: usize, value: u8);
    fn write16(&self, offset: usize, value: u16);
    fn write32(&self, offset: usize, value: u32);
    fn delay_us(&self, us: u64);
}

struct Mmio {
    base: *mut u8,
    hal: &'static dyn Hal,
}
impl RegisterIo for Mmio {
    fn read8(&self, o: usize) -> u8 {
        unsafe { read_volatile(self.base.add(o)) }
    }
    fn read16(&self, o: usize) -> u16 {
        unsafe { read_volatile(self.base.add(o).cast()) }
    }
    fn read32(&self, o: usize) -> u32 {
        unsafe { read_volatile(self.base.add(o).cast()) }
    }
    fn write8(&self, o: usize, v: u8) {
        unsafe { write_volatile(self.base.add(o), v) }
    }
    fn write16(&self, o: usize, v: u16) {
        unsafe { write_volatile(self.base.add(o).cast(), v) }
    }
    fn write32(&self, o: usize, v: u32) {
        unsafe { write_volatile(self.base.add(o).cast(), v) }
    }
    fn delay_us(&self, us: u64) {
        self.hal.delay_us(us);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecRoute {
    pub afg: u8,
    pub output_dac: Option<u8>,
    pub output_pin: Option<u8>,
    pub input_adc: Option<u8>,
    pub input_pin: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecInfo {
    pub address: u8,
    pub vendor_id: u32,
    pub route: CodecRoute,
}

/// Controller state, including 256-entry DMA command/response rings.
pub struct HdaController {
    io: Box<dyn RegisterIo>,
    hal: &'static dyn Hal,
    pci: &'static dyn Pci,
    pci_addr: PciAddr,
    corb: DmaBuf,
    rirb: DmaBuf,
    corb_wp: u16,
    last_rirb_wp: u16,
    pub gcap: u16,
    pub codecs: Vec<CodecInfo>,
    streams: Vec<HdaStream>,
}

struct HdaStream {
    register: usize,
    bdl: DmaBuf,
    samples: DmaBuf,
    capture: bool,
    last_position: u32,
}

extern crate alloc;
use alloc::boxed::Box;

impl HdaController {
    /// Find and initialize the first PCI HDA controller.
    pub fn probe(pci: &'static dyn Pci, hal: &'static dyn Hal) -> Option<Self> {
        let device = pci.devices().iter().find(|d| is_hda(d))?;
        let bar = device.bars[0];
        let (phys, len) = match bar {
            Bar::Mem { phys, len, .. } => (phys, len),
            _ => return None,
        };
        let base = hal.map_mmio(phys, len as usize);
        if base.is_null() {
            return None;
        }
        pci.enable_bus_master(device.addr);
        let io = Mmio { base, hal };
        let gcap = io.read16(GCAP);
        let corb = hal.dma_alloc(RING_BYTES, 128)?;
        let rirb = match hal.dma_alloc(RING_BYTES * 2, 128) {
            Some(b) => b,
            None => {
                hal.dma_free(corb);
                return None;
            }
        };
        let mut ctl = Self {
            io: Box::new(io),
            hal,
            pci,
            pci_addr: device.addr,
            corb,
            rirb,
            corb_wp: 0,
            last_rirb_wp: 0,
            gcap,
            codecs: Vec::new(),
            streams: Vec::new(),
        };
        if !ctl.reset() || !ctl.start_rings() {
            return None;
        }
        ctl.discover_codecs();
        Some(ctl)
    }

    /// Construct around a register mock. DMA still comes from `Hal`.
    pub fn with_io(
        io: Box<dyn RegisterIo>,
        hal: &'static dyn Hal,
        pci: &'static dyn Pci,
        addr: PciAddr,
        gcap: u16,
        corb: DmaBuf,
        rirb: DmaBuf,
    ) -> Self {
        Self {
            io,
            hal,
            pci,
            pci_addr: addr,
            corb,
            rirb,
            corb_wp: 0,
            last_rirb_wp: 0,
            gcap,
            codecs: Vec::new(),
            streams: Vec::new(),
        }
    }

    fn reset(&mut self) -> bool {
        // Clear stale codec wake bits *before* the reset: QEMU's intel-hda
        // latches them when CRST drops, real controllers after it rises.
        // Clearing between the two edges loses QEMU's codecs.
        self.io.write16(STATESTS, 0x7fff);
        self.io.write32(GCTL, self.io.read32(GCTL) & !GCTL_CRST);
        if !self.wait_bits(GCTL, GCTL_CRST, false) {
            return false;
        }
        // HDA spec 5.5.1.2: hold reset at least 100 us.
        self.io.delay_us(100);
        self.io.write32(GCTL, self.io.read32(GCTL) | GCTL_CRST);
        self.wait_bits(GCTL, GCTL_CRST, true) && self.wait_state()
    }
    fn wait_state(&self) -> bool {
        for _ in 0..POLL_LIMIT {
            if self.io.read16(STATESTS) != 0 {
                return true;
            }
            self.io.delay_us(10);
        }
        false
    }
    fn wait_bits(&self, reg: usize, mask: u32, set: bool) -> bool {
        for _ in 0..POLL_LIMIT {
            if (self.io.read32(reg) & mask != 0) == set {
                return true;
            }
            self.io.delay_us(10);
        }
        false
    }
    fn start_rings(&mut self) -> bool {
        self.io.write8(CORBCTL, 0);
        self.io.write8(RIRBCTL, 0);
        if !self.wait_bits(CORBCTL, CORB_RUN, false) || !self.wait_bits(RIRBCTL, RIRB_RUN, false) {
            return false;
        }
        self.zero_dma(self.corb);
        self.zero_dma(self.rirb);
        // 256 entries: capability bit 6 (SZCAP), select with size bits 1:0 = 0b10.
        if self.io.read8(CORBSIZE) & 0x40 == 0 || self.io.read8(RIRBSIZE) & 0x40 == 0 {
            return false;
        }
        self.io
            .write8(CORBSIZE, (self.io.read8(CORBSIZE) & !0x03) | 0x02);
        self.io
            .write8(RIRBSIZE, (self.io.read8(RIRBSIZE) & !0x03) | 0x02);
        self.io.write32(CORBLBASE, self.corb.phys as u32);
        self.io.write32(CORBUBASE, (self.corb.phys >> 32) as u32);
        self.io.write32(RIRBLBASE, self.rirb.phys as u32);
        self.io.write32(RIRBUBASE, (self.rirb.phys >> 32) as u32);
        self.io.write16(CORBRP, 0x8000);
        self.io.write16(CORBWP, 0);
        self.io.write16(RIRBWP, 0x8000);
        self.io.write16(RINTCNT, 1);
        self.corb_wp = 0;
        self.last_rirb_wp = 0;
        self.io
            .write8(RIRBCTL, RIRB_RESPONSE as u8 | RIRB_RUN as u8);
        self.io.write8(CORBCTL, CORB_RUN as u8);
        true
    }
    fn zero_dma(&self, b: DmaBuf) {
        unsafe {
            core::ptr::write_bytes(b.virt, 0, b.len);
        }
    }

    pub fn discover_codecs(&mut self) {
        let present = self.io.read16(STATESTS);
        for addr in 0..15u8 {
            if present & (1 << addr) == 0 {
                continue;
            }
            let vendor_id = self.verb(addr, 0, 0xf00, 0).unwrap_or(0);
            if vendor_id == 0 || vendor_id == u32::MAX {
                continue;
            }
            let root_nodes = self.verb(addr, 0, 0xf00, 4).unwrap_or(0);
            let fg_start = (root_nodes >> 16) as u8;
            let fg_count = root_nodes as u8;
            let mut selected = None;
            for afg in fg_start..fg_start.saturating_add(fg_count) {
                if self.verb(addr, afg, 0xf00, 5).unwrap_or(0) & 0xff == 1 {
                    selected = Some((afg, self.find_route(addr, afg)));
                    break;
                }
            }
            if let Some((afg, route)) = selected {
                self.configure_route(addr, route);
                self.codecs.push(CodecInfo {
                    address: addr,
                    vendor_id,
                    route: CodecRoute { afg, ..route },
                });
            }
        }
    }

    fn find_route(&mut self, codec: u8, afg: u8) -> CodecRoute {
        let nodes = self.verb(codec, afg, 0xf00, 4).unwrap_or(0);
        let start = (nodes >> 16) as u8;
        let count = nodes as u8;
        let mut widgets = Vec::new();
        for nid in start..start.saturating_add(count) {
            let caps = self.verb(codec, nid, 0xf00, 9).unwrap_or(0);
            let kind = ((caps >> 20) & 0xf) as u8;
            let conn = self.connections(codec, nid);
            let pin_caps = if kind == 4 {
                self.verb(codec, nid, 0xf00, 0xc).unwrap_or(0)
            } else {
                0
            };
            widgets.push(Widget {
                nid,
                kind,
                pin_caps,
                conn,
            });
        }
        let mut route = CodecRoute {
            afg,
            output_dac: None,
            output_pin: None,
            input_adc: None,
            input_pin: None,
        };
        // Prefer line out, speaker and headphone pins; traverse connection lists
        // backwards from pins to DACs and forwards from ADCs to input pins.
        let mut output_pins = Vec::new();
        for w in widgets
            .iter()
            .filter(|w| w.kind == 4 && w.pin_caps & (1 << 4) != 0)
        {
            let dev = (self.verb(codec, w.nid, 0xf1c, 0).unwrap_or(0) >> 20) & 0xf;
            let rank = match dev {
                0 => 3,
                1 => 2,
                2 => 1,
                _ => 0,
            };
            if rank == 0 {
                continue;
            }
            if let Some(dac) = walk_to_type(&widgets, w.nid, 0) {
                output_pins.push((rank, w.nid, dac));
            }
        }
        output_pins.sort_by_key(|p| core::cmp::Reverse(p.0));
        if let Some((_, pin, dac)) = output_pins.first() {
            route.output_pin = Some(*pin);
            route.output_dac = Some(*dac);
        }
        // Input: prefer mic (0xA), then line-in (0x8), then any input pin.
        // Paths run ADC -> [selector/mixer] -> pin through the ADC's
        // connection lists, so search from each ADC.
        let mut input_pins = Vec::new();
        for w in widgets
            .iter()
            .filter(|w| w.kind == 4 && w.pin_caps & (1 << 5) != 0)
        {
            let dev = (self.verb(codec, w.nid, 0xf1c, 0).unwrap_or(0) >> 20) & 0xf;
            let rank = match dev {
                10 => 3,
                8 => 2,
                _ => 1,
            };
            input_pins.push((rank, w.nid));
        }
        input_pins.sort_by_key(|p| core::cmp::Reverse(p.0));
        'pins: for (_, pin) in input_pins {
            for adc in widgets.iter().filter(|w| w.kind == 1) {
                if reaches(&widgets, adc.nid, pin) {
                    route.input_pin = Some(pin);
                    route.input_adc = Some(adc.nid);
                    break 'pins;
                }
            }
        }
        route
    }
    fn connections(&mut self, codec: u8, nid: u8) -> Vec<u8> {
        let info = self.verb(codec, nid, 0xf00, 0xe).unwrap_or(0);
        let long = info & (1 << 7) != 0;
        let count = (info & 0x7f) as usize;
        let mut result = Vec::new();
        let mut index = 0usize;
        while index < count {
            let packed = self.verb(codec, nid, 0xf02, index as u16).unwrap_or(0);
            for shift in (0..32).step_by(if long { 16 } else { 8 }) {
                let item = (packed >> shift) & if long { 0x7fff } else { 0x7f };
                let val = item as u8;
                let repeat = item & if long { 0x8000 } else { 0x80 } != 0;
                if repeat {
                    let previous = result.last().copied().unwrap_or(val);
                    for n in previous.saturating_add(1)..=val {
                        result.push(n);
                    }
                } else {
                    result.push(val);
                }
                index += 1;
                if index >= count {
                    break;
                }
            }
        }
        result
    }
    fn configure_route(&mut self, codec: u8, r: CodecRoute) {
        for nid in [r.output_dac, r.output_pin, r.input_adc, r.input_pin]
            .into_iter()
            .flatten()
        {
            let _ = self.verb(codec, nid, 0x705, 0); // SetPowerState D0
        }
        if let Some(pin) = r.output_pin {
            if let Some(dac) = r.output_dac {
                self.select_connection(codec, pin, dac);
            }
            let _ = self.verb(codec, pin, 0x707, 0x40); // output enable
            let _ = self.verb(codec, pin, 0x70c, 0x02); // EAPD enable
            self.unmute(codec, pin, true);
        }
        if let Some(nid) = r.output_dac {
            self.unmute(codec, nid, true);
            let _ = self.verb(codec, nid, 0x2, FORMAT_48K_16_STEREO);
        }
        if let Some(pin) = r.input_pin {
            // The ADC's connection list names its sources (the pin), not
            // the other way around.
            if let Some(adc) = r.input_adc {
                self.select_connection(codec, adc, pin);
            }
            let _ = self.verb(codec, pin, 0x707, 0x20); // input enable
            self.unmute(codec, pin, false);
        }
        if let Some(nid) = r.input_adc {
            self.unmute(codec, nid, false);
            let _ = self.verb(codec, nid, 0x2, FORMAT_48K_16_STEREO);
        }
    }

    /// Configure one output and one input stream using four cyclic 10 ms DMA
    /// buffers. The caller can poll `stream_position` until interrupt routing
    /// is wired up.
    pub fn start_duplex(&mut self) -> bool {
        if self.streams.len() >= 2 {
            return true;
        }
        let route = self.codecs.first().copied();
        if let Some(codec) = route {
            if let Some(dac) = codec.route.output_dac {
                let _ = self.verb(codec.address, dac, 0x706, 0x10);
            }
            if let Some(adc) = codec.route.input_adc {
                let _ = self.verb(codec.address, adc, 0x706, 0x20);
            }
        }
        // GCAP: ISS in bits 11:8, OSS in bits 15:12. Stream descriptors are
        // laid out inputs first, then outputs (HDA spec 3.3.2).
        let inputs = ((self.gcap >> 8) & 0xf) as usize;
        let outputs = ((self.gcap >> 12) & 0xf) as usize;
        if outputs == 0 {
            return false;
        }
        let out = self.start_stream(inputs, false, 1);
        let has_input = route.is_some_and(|c| c.route.input_adc.is_some());
        let input = if inputs > 0 && has_input {
            self.start_stream(0, true, 2)
        } else {
            true
        };
        out && input
    }

    fn start_stream(&mut self, index: usize, capture: bool, tag: u8) -> bool {
        let reg = STREAM_BASE + index * STREAM_STRIDE;
        let Some(bdl) = self.hal.dma_alloc(PERIODS * 16, 128) else {
            return false;
        };
        let Some(samples) = self.hal.dma_alloc(PERIOD_BYTES * PERIODS, 128) else {
            self.hal.dma_free(bdl);
            return false;
        };
        self.zero_dma(bdl);
        self.zero_dma(samples);
        for i in 0..PERIODS {
            let entry = unsafe { bdl.virt.cast::<u32>().add(i * 4) };
            let phys = samples.phys + (i * PERIOD_BYTES) as u64;
            unsafe {
                write_volatile(entry, phys as u32);
                write_volatile(entry.add(1), (phys >> 32) as u32);
                write_volatile(entry.add(2), PERIOD_BYTES as u32);
                write_volatile(entry.add(3), 1); // interrupt on completion
            }
        }
        self.io.write32(reg + STREAM_CTL, STREAM_RESET);
        for _ in 0..POLL_LIMIT {
            if self.io.read32(reg + STREAM_CTL) & STREAM_RESET != 0 {
                break;
            }
            self.io.delay_us(10);
        }
        self.io.write32(reg + STREAM_CTL, 0);
        self.io
            .write32(reg + STREAM_CBL, (PERIOD_BYTES * PERIODS) as u32);
        self.io.write8(reg + STREAM_LVI, (PERIODS - 1) as u8);
        self.io.write16(reg + STREAM_FMT, 0x0011); // 48 kHz, 16-bit, stereo
        self.io.write32(reg + STREAM_BDPL, bdl.phys as u32);
        self.io.write32(reg + STREAM_BDPU, (bdl.phys >> 32) as u32);
        // Stream tag occupies CTL[23:20].
        let ctl = self.io.read32(reg + STREAM_CTL) & !(0xf << 20) | ((tag as u32 & 0xf) << 20);
        self.io.write32(reg + STREAM_CTL, ctl | STREAM_RUN);
        self.streams.push(HdaStream {
            register: reg,
            bdl,
            samples,
            capture,
            last_position: 0,
        });
        true
    }

    /// Current byte position within the cyclic DMA buffer for the requested
    /// stream direction, read from LPIB.
    pub fn stream_position(&self, capture: bool) -> Option<u32> {
        let stream = self.streams.iter().find(|s| s.capture == capture)?;
        Some(self.io.read32(stream.register + STREAM_LPIB))
    }

    /// Place a one-shot 16 kHz mono earcon into the output DMA ring, upsampled
    /// by 3 and duplicated to stereo. Remaining ring samples stay silent.
    pub fn queue_boot_chime(&mut self, pcm_16k: &[i16]) -> bool {
        let Some(stream) = self.streams.iter_mut().find(|s| !s.capture) else {
            return false;
        };
        let out = unsafe {
            core::slice::from_raw_parts_mut(
                stream.samples.virt.cast::<i16>(),
                PERIODS * PERIOD_BYTES / 2,
            )
        };
        let max_frames = out.len() / 2;
        for (i, &sample) in pcm_16k.iter().take(max_frames / 3).enumerate() {
            let base = i * 6;
            for j in 0..3 {
                out[base + 2 * j] = sample;
                out[base + 2 * j + 1] = sample;
            }
        }
        true
    }

    /// Copy newly completed capture frames since the last poll. LPIB wrap is
    /// handled by walking the ring in one or two slices.
    pub fn read_capture_bytes(&mut self, output: &mut [u8]) -> usize {
        let Some(stream) = self.streams.iter_mut().find(|s| s.capture) else {
            return 0;
        };
        let position =
            self.io.read32(stream.register + STREAM_LPIB) as usize % (PERIOD_BYTES * PERIODS);
        let old = stream.last_position as usize;
        let available = (position + PERIOD_BYTES * PERIODS - old) % (PERIOD_BYTES * PERIODS);
        let count = available.min(output.len());
        let first = count.min(PERIOD_BYTES * PERIODS - old);
        unsafe {
            core::ptr::copy_nonoverlapping(
                stream.samples.virt.add(old),
                output.as_mut_ptr(),
                first,
            );
            if first < count {
                core::ptr::copy_nonoverlapping(
                    stream.samples.virt,
                    output.as_mut_ptr().add(first),
                    count - first,
                );
            }
        }
        stream.last_position = ((old + count) % (PERIOD_BYTES * PERIODS)) as u32;
        count
    }
    /// Unmute both channels of a widget's output (or input) amplifier at its
    /// 0 dB step, read from the amp capabilities (HDA spec 7.3.4.10).
    fn unmute(&mut self, codec: u8, nid: u8, output: bool) {
        let caps_param = if output { 0x12 } else { 0x0d };
        let caps = self.verb(codec, nid, 0xf00, caps_param).unwrap_or(0);
        let gain = (caps & 0x7f) as u16; // offset = 0 dB step
        // bit15 output / bit14 input, bit13 left, bit12 right, bit7 mute=0.
        let payload = if output { 0xb000 } else { 0x7000 } | gain;
        let _ = self.verb(codec, nid, 0x3, payload);
    }

    fn select_connection(&mut self, codec: u8, node: u8, source: u8) {
        if let Some(index) = self
            .connections(codec, node)
            .iter()
            .position(|&n| n == source)
        {
            let _ = self.verb(codec, node, 0x701, index as u16);
        }
    }

    /// Send a codec verb. CORB is preferred; on a stalled ring, retry through
    /// the controller's immediate-command registers.
    pub fn verb(&mut self, codec: u8, nid: u8, verb: u16, payload: u16) -> Option<u32> {
        let cmd = make_verb(codec, nid, verb, payload);
        if let Some(r) = self.corb_verb(cmd) {
            return Some(r);
        }
        self.immediate_verb(cmd)
    }
    fn corb_verb(&mut self, cmd: u32) -> Option<u32> {
        let next = (self.corb_wp + 1) & 0xff;
        unsafe {
            write_volatile(self.corb.virt.cast::<u32>().add(next as usize), cmd);
        }
        self.corb_wp = next;
        self.io.write16(CORBWP, next);
        for _ in 0..VERB_POLL_LIMIT {
            let wp = self.io.read16(RIRBWP) & 0xff;
            if wp != self.last_rirb_wp {
                self.last_rirb_wp = wp;
                let entry = unsafe { read_volatile(self.rirb.virt.cast::<u64>().add(wp as usize)) };
                // Acknowledge the response interrupt (RINTFL) and overrun
                // (RIRBOIS): controllers stop fetching CORB entries once
                // RINTCNT responses are pending unacknowledged.
                self.io.write8(RIRBSTS, 0x05);
                return Some(entry as u32);
            }
            self.io.delay_us(10);
        }
        None
    }
    fn immediate_verb(&mut self, cmd: u32) -> Option<u32> {
        self.io.write32(ICIS, ICIS_VALID);
        for _ in 0..VERB_POLL_LIMIT {
            if self.io.read32(ICIS) & ICIS_BUSY == 0 {
                break;
            }
            self.io.delay_us(10);
        }
        if self.io.read32(ICIS) & ICIS_BUSY != 0 {
            return None;
        }
        self.io.write32(ICOI, cmd);
        self.io.write32(ICIS, ICIS_BUSY);
        for _ in 0..VERB_POLL_LIMIT {
            let status = self.io.read32(ICIS);
            if status & ICIS_BUSY == 0 && status & ICIS_VALID != 0 {
                return Some(self.io.read32(ICII));
            }
            self.io.delay_us(10);
        }
        None
    }
}

impl Drop for HdaController {
    fn drop(&mut self) {
        self.io.write8(CORBCTL, 0);
        self.io.write8(RIRBCTL, 0);
        for stream in &self.streams {
            self.io.write32(stream.register + STREAM_CTL, 0);
            self.hal.dma_free(stream.bdl);
            self.hal.dma_free(stream.samples);
        }
        self.hal.dma_free(self.corb);
        self.hal.dma_free(self.rirb);
        let _ = (&self.pci, self.pci_addr);
    }
}

#[derive(Clone)]
struct Widget {
    nid: u8,
    kind: u8,
    pin_caps: u32,
    conn: Vec<u8>,
}
/// Whether `target` is reachable from `from` through connection lists.
fn reaches(widgets: &[Widget], from: u8, target: u8) -> bool {
    let mut frontier = Vec::new();
    frontier.push(from);
    let mut seen = [false; 256];
    while let Some(nid) = frontier.pop() {
        if nid == target {
            return true;
        }
        if seen[nid as usize] {
            continue;
        }
        seen[nid as usize] = true;
        if let Some(w) = widgets.iter().find(|w| w.nid == nid) {
            frontier.extend(w.conn.iter().copied());
        }
    }
    false
}

fn walk_to_type(widgets: &[Widget], from: u8, wanted: u8) -> Option<u8> {
    let mut frontier = Vec::new();
    frontier.push(from);
    let mut seen = [false; 256];
    while let Some(nid) = frontier.pop() {
        if seen[nid as usize] {
            continue;
        }
        seen[nid as usize] = true;
        let w = widgets.iter().find(|w| w.nid == nid)?;
        if w.kind == wanted {
            return Some(nid);
        }
        frontier.extend(w.conn.iter().copied());
    }
    None
}

pub const fn make_verb(codec: u8, nid: u8, verb: u16, payload: u16) -> u32 {
    let head = ((codec as u32 & 0xf) << 28) | ((nid as u32) << 20);
    if verb <= 0xf {
        head | ((verb as u32) << 16) | payload as u32
    } else {
        head | ((verb as u32 & 0xfff) << 8) | (payload as u32 & 0xff)
    }
}
fn is_hda(d: &&PciDevice) -> bool {
    d.class == 0x04 && d.subclass == 0x03 && d.prog_if == 0x00
}

#[cfg(test)]
mod tests {
    use super::*;
    use aion_hal::{DmaBuf, PciDevice};
    use core::sync::atomic::{AtomicU64, Ordering};

    struct MockIo {
        regs: core::cell::UnsafeCell<[u32; 64]>,
    }
    impl MockIo {
        fn new() -> Self {
            let mut r = [0; 64];
            r[STATESTS / 4] = 1;
            Self {
                regs: core::cell::UnsafeCell::new(r),
            }
        }
    }
    impl RegisterIo for MockIo {
        fn read8(&self, o: usize) -> u8 {
            unsafe { ((*self.regs.get())[o / 4] >> ((o % 4) * 8)) as u8 }
        }
        fn read16(&self, o: usize) -> u16 {
            if o == STATESTS {
                1
            } else {
                unsafe { ((*self.regs.get())[o / 4] >> ((o % 4) * 8)) as u16 }
            }
        }
        fn read32(&self, o: usize) -> u32 {
            if o == ICII {
                0xdecafbad
            } else {
                unsafe { (*self.regs.get())[o / 4] }
            }
        }
        fn write8(&self, o: usize, v: u8) {
            let s = (o % 4) * 8;
            unsafe {
                let r = &mut *self.regs.get();
                r[o / 4] = (r[o / 4] & !(0xff << s)) | ((v as u32) << s);
            }
        }
        fn write16(&self, _o: usize, _v: u16) {}
        fn write32(&self, o: usize, v: u32) {
            // Model the immediate-command engine completing synchronously.
            unsafe {
                (*self.regs.get())[o / 4] = if o == ICIS && v == ICIS_BUSY {
                    ICIS_VALID
                } else {
                    v
                };
            }
        }
        fn delay_us(&self, _us: u64) {}
    }

    struct MockHal {
        next: AtomicU64,
    }
    impl Hal for MockHal {
        fn dma_alloc(&self, len: usize, _align: usize) -> Option<DmaBuf> {
            let layout = std::alloc::Layout::from_size_align(len, 128).ok()?;
            let ptr = unsafe { std::alloc::alloc_zeroed(layout) };
            if ptr.is_null() {
                return None;
            }
            let phys = self.next.fetch_add(len as u64, Ordering::Relaxed);
            Some(DmaBuf {
                virt: ptr,
                phys,
                len,
            })
        }
        fn dma_free(&self, b: DmaBuf) {
            if let Ok(layout) = std::alloc::Layout::from_size_align(b.len, 128) {
                unsafe {
                    std::alloc::dealloc(b.virt, layout);
                }
            }
        }
        fn map_mmio(&self, _phys: u64, _len: usize) -> *mut u8 {
            core::ptr::null_mut()
        }
        fn now_ns(&self) -> u64 {
            0
        }
        fn delay_us(&self, _us: u64) {}
        fn random_u64(&self) -> u64 {
            0
        }
    }
    struct MockPci;
    impl Pci for MockPci {
        fn devices(&self) -> &[PciDevice] {
            &[]
        }
        fn read32(&self, _a: PciAddr, _o: u16) -> u32 {
            0
        }
        fn write32(&self, _a: PciAddr, _o: u16, _v: u32) {}
        fn enable_bus_master(&self, _a: PciAddr) {}
        fn alloc_irq(&self, _a: PciAddr, _h: fn()) -> Option<u8> {
            None
        }
    }

    #[test]
    fn verb_packing_matches_hda_command_layout() {
        assert_eq!(make_verb(2, 0x14, 0xf00, 4), 0x214f_0004);
        assert_eq!(make_verb(0, 3, 0x705, 0), 0x0037_0500);
        assert_eq!(make_verb(0, 3, 0x3, 0x006f), 0x0033_006f);
    }
    #[test]
    fn route_walk_follows_widgets_and_avoids_cycles() {
        let ws = [
            Widget {
                nid: 2,
                kind: 0,
                pin_caps: 0,
                conn: alloc::vec![3],
            },
            Widget {
                nid: 3,
                kind: 4,
                pin_caps: 0,
                conn: alloc::vec![2],
            },
        ];
        assert_eq!(walk_to_type(&ws, 2, 4), Some(3));
        assert_eq!(walk_to_type(&ws, 3, 1), None);
    }

    #[test]
    fn mock_registers_cover_reset_and_immediate_verb_fallback() {
        let hal = Box::leak(Box::new(MockHal {
            next: AtomicU64::new(0x1000),
        }));
        let pci = Box::leak(Box::new(MockPci));
        let dma = hal.dma_alloc(1024, 128).unwrap();
        let ctrl = hal.dma_alloc(1024, 128).unwrap();
        let mut hda = HdaController::with_io(
            Box::new(MockIo::new()),
            hal,
            pci,
            PciAddr {
                bus: 0,
                dev: 0,
                func: 0,
            },
            0,
            dma,
            ctrl,
        );
        assert!(hda.reset());
        assert_eq!(
            hda.immediate_verb(make_verb(0, 0, 0xf00, 0)),
            Some(0xdecafbad)
        );
    }
}
