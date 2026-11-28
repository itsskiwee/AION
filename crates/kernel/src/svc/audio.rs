//! HDA capture/playback service and audio controls used by tools.
use aion_abi::{Event, EventBus, ListenState, Service};
use aion_audio::{
    dsp::{self, Earcon, Resampler, Vad, VadEvent},
    hda::HdaController,
};
use aion_hal::{AudioDevice, Hal, Pci};
use alloc::{boxed::Box, vec::Vec};
use core::fmt::Write;
use core::sync::atomic::{AtomicU8, Ordering};

static VOLUME: AtomicU8 = AtomicU8::new(75);
static EARCON: AtomicU8 = AtomicU8::new(0);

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
    let mut controller = HdaController::probe(pci, hal)?;
    if controller.codecs.is_empty() || !controller.start_duplex() {
        return None;
    }
    let codec = controller.codecs[0];
    let mut log = crate::SerialWriter;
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
    let _ = controller.queue_boot_chime(&chime);
    let _ = writeln!(log, "AION: AUDIO_READY");
    Some(Box::new(AudioService {
        controller,
        resampler: Resampler::new(48_000, 16_000),
        vad: Vad::new(16_000),
        capture: [0u8; 1920],
        mono: Vec::with_capacity(480),
        resampled: Vec::with_capacity(192),
        frame: Vec::with_capacity(320),
        pending_capture: Vec::with_capacity(960),
        device_capture: Vec::with_capacity(32_000),
        volume: VOLUME.load(Ordering::Relaxed),
        last_level_ns: 0,
        last_rms_log_ns: 0,
        listening: false,
        status_reported: false,
    }))
}

struct AudioService {
    controller: HdaController,
    resampler: Resampler,
    vad: Vad,
    capture: [u8; 1920],
    mono: Vec<i16>,
    resampled: Vec<i16>,
    frame: Vec<i16>,
    pending_capture: Vec<i16>,
    device_capture: Vec<i16>,
    volume: u8,
    last_level_ns: u64,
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
            bus.publish(Event::Notify {
                title: "AUDIO".into(),
                body: "HDA capture and playback ready".into(),
            });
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
            let _ = self.controller.queue_boot_chime(&scaled);
        }
        let n = self.controller.read_capture_bytes(&mut self.capture);
        if n == 0 {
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
            if now_ns.saturating_sub(self.last_level_ns) >= 50_000_000 {
                bus.publish(Event::MicLevel(level));
                self.last_level_ns = now_ns;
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
                bus.publish(Event::Listening(ListenState::Idle));
            }
        }
    }
}

impl AudioDevice for AudioService {
    fn start_capture(&mut self) -> bool {
        true
    }
    fn read_capture(&mut self, out: &mut [i16]) -> usize {
        let n = out.len().min(self.device_capture.len());
        out[..n].copy_from_slice(&self.device_capture[..n]);
        self.device_capture.drain(..n);
        n
    }
    fn play(&mut self, pcm: &[i16]) -> usize {
        let mut scaled = Vec::with_capacity(pcm.len());
        dsp::mix(pcm, self.volume, &mut scaled);
        if self.controller.queue_boot_chime(&scaled) {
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
