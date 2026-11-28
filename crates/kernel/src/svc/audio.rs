//! HDA capture/playback service and audio controls used by tools.
use aion_abi::{Event, EventBus, ListenState, Service};
use aion_audio::{
    dsp::{self, Earcon, Resampler, Vad, VadEvent},
    hda::HdaController,
};
use aion_hal::{AudioDevice, Hal, Pci};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::fmt::Write;
use core::sync::atomic::{AtomicU8, Ordering};

static VOLUME: AtomicU8 = AtomicU8::new(75);
static EARCON: AtomicU8 = AtomicU8::new(0);
static AVAILABLE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Current playback volume, 0..=100.
pub fn volume() -> u8 {
    VOLUME.load(Ordering::Relaxed)
}

/// Whether an HDA controller and codec came up.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

/// Set the playback gain used for queued audio and earcons.
pub fn set_volume(percent: u8) {
    VOLUME.store(percent.min(100), Ordering::Relaxed);
}

/// Queue one of the built-in earcons for the next audio service pass.
pub fn play_earcon(kind: Earcon) {
    let id = match kind {
        Earcon::Listen => 1,
        Earcon::Success => 2,
        Earcon::Error => 3,
        Earcon::Confirm => 4,
    };
    EARCON.store(id, Ordering::Relaxed);
}

pub fn create() -> Option<Box<dyn Service>> {
    let hal: &'static dyn Hal = crate::hal::get();
    let pci: &'static dyn Pci = crate::pci::get();
    let mut controller = HdaController::probe(pci, hal);
    let reason = match controller.as_mut() {
        None => Some("no_hda_controller"),
        Some(ctl) if ctl.codecs.is_empty() => Some("no_codec"),
        Some(ctl) => (!ctl.start_duplex()).then_some("stream_start_failed"),
    };
    if let Some(reason) = reason {
        let _ = writeln!(
            crate::SerialWriter,
            "AION: AUDIO_UNAVAILABLE reason={reason}"
        );
        controller = None;
    }
    let audio_status = if controller.is_some() {
        pci.devices()
            .iter()
            .find(|d| d.class == 0x04 && d.subclass == 0x03 && d.prog_if == 0)
            .map(|d| format!("HDA {:04x}:{:04x} out+in", d.vendor, d.device))
            .unwrap_or_else(|| "HDA out+in".into())
    } else {
        "no device".into()
    };
    let mut log = crate::SerialWriter;
    if let Some(ctl) = controller.as_mut() {
        let codec = ctl.codecs[0];
        let _ = writeln!(
            log,
            "AION: HDA codec={:04x}:{:04x} afg={} out=dac:{:?},pin:{:?} in=adc:{:?},pin:{:?}",
            (codec.vendor_id >> 16) as u16,
            codec.vendor_id as u16,
            codec.route.afg,
            codec.route.output_dac,
            codec.route.output_pin,
            codec.route.input_adc,
            codec.route.input_pin
        );
        let chime = dsp::earcon(Earcon::Listen);
        let _ = ctl.queue_boot_chime(&chime);
        let _ = writeln!(log, "AION: AUDIO_READY");
        AVAILABLE.store(true, Ordering::Relaxed);
    }
    Some(Box::new(AudioService {
        controller,
        audio_status,
        resampler: Resampler::new(48_000, 16_000),
        vad: Vad::new(16_000),
        capture: [0u8; 1920],
        mono: Vec::with_capacity(480),
        resampled: Vec::with_capacity(192),
        frame: Vec::with_capacity(320),
        pending_capture: Vec::with_capacity(960),
        device_capture: Vec::with_capacity(32_000),
        volume: VOLUME.load(Ordering::Relaxed),
        next_level_ns: 0,
        last_level: 0,
        last_rms_log_ns: 0,
        listening: false,
        status_reported: false,
    }))
}

struct AudioService {
    controller: Option<HdaController>,
    audio_status: String,
    resampler: Resampler,
    vad: Vad,
    capture: [u8; 1920],
    mono: Vec<i16>,
    resampled: Vec<i16>,
    frame: Vec<i16>,
    pending_capture: Vec<i16>,
    device_capture: Vec<i16>,
    volume: u8,
    next_level_ns: u64,
    last_level: u8,
    last_rms_log_ns: u64,
    listening: bool,
    status_reported: bool,
}

impl Service for AudioService {
    fn name(&self) -> &'static str {
        "audio"
    }
    fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus) {
        if !self.status_reported {
            bus.publish(Event::Status {
                key: "audio",
                value: self.audio_status.clone(),
            });
            bus.publish(Event::MicLevel(0));
            self.status_reported = true;
        }
        let volume = VOLUME.load(Ordering::Relaxed);
        if volume != self.volume {
            self.volume = volume;
        }
        let earcon = EARCON.swap(0, Ordering::Relaxed);
        if earcon != 0 {
            let kind = match earcon {
                1 => Earcon::Listen,
                2 => Earcon::Success,
                3 => Earcon::Error,
                _ => Earcon::Confirm,
            };
            let pcm = dsp::earcon(kind);
            let mut scaled = Vec::with_capacity(pcm.len());
            dsp::mix(&pcm, self.volume, &mut scaled);
            if let Some(controller) = self.controller.as_mut() {
                let _ = controller.queue_boot_chime(&scaled);
            }
        }
        let n = self
            .controller
            .as_mut()
            .map_or(0, |c| c.read_capture_bytes(&mut self.capture));
        if n == 0 {
            if self.controller.is_none() && self.last_level != 0 && now_ns >= self.next_level_ns {
                self.last_level = 0;
                bus.publish(Event::MicLevel(0));
                self.next_level_ns = now_ns.saturating_add(100_000_000);
            }
            return;
        }
        let samples =
            unsafe { core::slice::from_raw_parts(self.capture.as_ptr().cast::<i16>(), n / 2) };
        dsp::stereo_to_mono(samples, &mut self.mono);
        self.resampled.clear();
        self.resampler.process(&self.mono, &mut self.resampled);
        self.pending_capture.extend_from_slice(&self.resampled);
        self.device_capture.extend_from_slice(&self.resampled);
        if self.device_capture.len() > 64_000 {
            let remove = self.device_capture.len() - 64_000;
            self.device_capture.drain(..remove);
        }
        while self.pending_capture.len() >= 320 {
            self.frame.clear();
            self.frame.extend(self.pending_capture.drain(..320));
            let (rms, vad_event, utterance) = self.vad.process(&self.frame);
            let level = (rms / 160.0).min(100.0) as u8;
            if now_ns >= self.next_level_ns {
                self.next_level_ns = now_ns.saturating_add(100_000_000);
                if level.abs_diff(self.last_level) >= 3 {
                    bus.publish(Event::MicLevel(level));
                    self.last_level = level;
                }
            }
            if rms > 180.0 && now_ns.saturating_sub(self.last_rms_log_ns) >= 1_000_000_000 {
                let mut log = crate::SerialWriter;
                let _ = writeln!(log, "AION: MIC_LEVEL rms={:.0}", rms);
                self.last_rms_log_ns = now_ns;
            }
            if vad_event == Some(VadEvent::SpeechStart) && !self.listening {
                self.listening = true;
                bus.publish(Event::Listening(ListenState::Listening));
            }
            if let Some(pcm) = utterance {
                bus.publish(Event::Utterance(pcm));
                self.listening = false;
                bus.publish(Event::Listening(ListenState::Thinking));
            }
        }
    }

    fn on_event(&mut self, event: &Event, _bus: &mut dyn EventBus) {
        let kind = match event {
            Event::Listening(ListenState::Listening) => Some(Earcon::Listen),
            Event::ToolFinished { result, .. } => Some(
                if matches!(result.card, Some(aion_abi::Card::Confirm { .. })) {
                    Earcon::Confirm
                } else if result.ok {
                    Earcon::Success
                } else {
                    Earcon::Error
                },
            ),
            _ => None,
        };
        if let Some(kind) = kind {
            play_earcon(kind);
        }
    }
}

impl AudioDevice for AudioService {
    fn start_capture(&mut self) -> bool {
        self.controller.is_some()
    }
    fn read_capture(&mut self, out: &mut [i16]) -> usize {
        if self.controller.is_none() {
            return 0;
        }
        let n = out.len().min(self.device_capture.len());
        out[..n].copy_from_slice(&self.device_capture[..n]);
        self.device_capture.drain(..n);
        n
    }
    fn play(&mut self, pcm: &[i16]) -> usize {
        let mut scaled = Vec::with_capacity(pcm.len());
        dsp::mix(pcm, self.volume, &mut scaled);
        if self
            .controller
            .as_mut()
            .is_some_and(|c| c.queue_boot_chime(&scaled))
        {
            pcm.len()
        } else {
            0
        }
    }
    fn stop_playback(&mut self) {}
    fn set_volume(&mut self, percent: u8) {
        self.volume = percent.min(100);
        set_volume(self.volume);
    }
}
