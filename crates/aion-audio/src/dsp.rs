//! Small, allocation-conscious audio primitives for the voice pipeline.
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// Convert interleaved stereo samples to mono using a rounded average.
pub fn stereo_to_mono(input: &[i16], output: &mut Vec<i16>) {
    output.clear();
    let (pairs, _) = input.as_chunks::<2>();
    output.extend(
        pairs
            .iter()
            .map(|p| ((p[0] as i32 + p[1] as i32) / 2) as i16),
    );
}

/// Windowed-sinc resampler. A fixed 32-tap Blackman-windowed kernel avoids
/// aliasing while keeping work bounded per output sample.
pub struct Resampler {
    in_rate: u32,
    out_rate: u32,
    phase: u64,
}
impl Resampler {
    pub const fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            in_rate,
            out_rate,
            phase: 0,
        }
    }
    pub fn process(&mut self, input: &[i16], output: &mut Vec<i16>) {
        if self.in_rate == 0 || self.out_rate == 0 || input.len() < 32 {
            return;
        }
        let step = ((self.in_rate as u64) << 32) / self.out_rate as u64;
        let mut pos = self.phase;
        while (pos >> 32) as usize + 16 < input.len() {
            let center = (pos >> 32) as isize;
            let frac = (pos as u32 as f64) / 4294967296.0;
            let cutoff = (self.out_rate as f64 / self.in_rate as f64).min(1.0) * 0.94;
            let mut sum = 0.0;
            let mut norm = 0.0;
            for tap in 0..32 {
                let idx = center + tap as isize - 15;
                if idx < 0 || idx as usize >= input.len() {
                    continue;
                }
                let x = (tap as f64 - 15.0 - frac) * cutoff;
                let sinc = if x.abs() < 1e-9 {
                    1.0
                } else {
                    libm::sin(core::f64::consts::PI * x) / (core::f64::consts::PI * x)
                };
                let w = 0.42 - 0.5 * libm::cos(2.0 * core::f64::consts::PI * tap as f64 / 31.0)
                    + 0.08 * libm::cos(4.0 * core::f64::consts::PI * tap as f64 / 31.0);
                let k = sinc * w * cutoff;
                sum += input[idx as usize] as f64 * k;
                norm += k;
            }
            if norm.abs() > 1e-9 {
                output.push(libm::round(sum / norm).clamp(i16::MIN as f64, i16::MAX as f64) as i16);
            }
            pos = pos.saturating_add(step);
        }
        self.phase = pos.saturating_sub((input.len().saturating_sub(32) as u64) << 32);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VadEvent {
    SpeechStart,
    SpeechEnd,
}
/// Energy/ZCR VAD with adaptive noise floor, 300 ms pre-roll and 500 ms hangover.
pub struct Vad {
    noise: f32,
    active: bool,
    silence_ms: u32,
    preroll: VecDeque<i16>,
    utterance: Vec<i16>,
    frame_ms: u32,
}
impl Vad {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            noise: 80.0,
            active: false,
            silence_ms: 0,
            preroll: VecDeque::with_capacity(sample_rate as usize * 3 / 10),
            utterance: Vec::new(),
            frame_ms: 20,
        }
    }
    pub fn process(&mut self, frame: &[i16]) -> (f32, Option<VadEvent>, Option<Vec<i16>>) {
        let rms = if frame.is_empty() {
            0.0
        } else {
            libm::sqrtf(
                frame.iter().map(|x| (*x as f32) * (*x as f32)).sum::<f32>() / frame.len() as f32,
            )
        };
        let zcr = frame
            .windows(2)
            .filter(|w| (w[0] < 0) != (w[1] < 0))
            .count() as f32
            / frame.len().max(1) as f32;
        let voiced = rms > (self.noise * 2.8).max(180.0) && zcr < 0.45;
        if !self.active && !voiced {
            self.noise = self.noise * 0.98 + rms.min(self.noise * 2.0) * 0.02;
        }
        let mut event = None;
        let mut finished = None;
        if voiced {
            self.silence_ms = 0;
            if !self.active {
                self.active = true;
                self.utterance.extend(self.preroll.iter().copied());
                event = Some(VadEvent::SpeechStart);
            }
            self.utterance.extend_from_slice(frame);
        } else if self.active {
            self.utterance.extend_from_slice(frame);
            self.silence_ms = self.silence_ms.saturating_add(self.frame_ms);
            if self.silence_ms >= 500 {
                self.active = false;
                event = Some(VadEvent::SpeechEnd);
                finished = Some(core::mem::take(&mut self.utterance));
            }
        } else {
            self.preroll.extend(frame.iter().copied());
            let max = frame.len().saturating_mul(15);
            while self.preroll.len() > max {
                self.preroll.pop_front();
            }
        }
        (rms, event, finished)
    }
}

#[derive(Clone, Copy)]
pub enum Earcon {
    Listen,
    Success,
    Error,
    Confirm,
}
/// Synthesize a short mono 16 kHz earcon.
pub fn earcon(kind: Earcon) -> Vec<i16> {
    let (freq, second, dur) = match kind {
        Earcon::Listen => (660.0, None, 0.18),
        Earcon::Success => (880.0, None, 0.22),
        Earcon::Error => (220.0, None, 0.28),
        Earcon::Confirm => (520.0, Some(780.0), 0.34),
    };
    let n = (dur * 16000.0) as usize;
    let mut v = vec![0; n];
    for (i, s) in v.iter_mut().enumerate() {
        let t = i as f32 / 16000.0;
        let (tone, local_t, local_n) = if let Some(second) = second {
            let split = n / 2;
            if i < split {
                (freq, t, split)
            } else {
                (second, (i - split) as f32 / 16000.0, n - split)
            }
        } else {
            (freq, t, n)
        };
        let env = (1.0 - local_t * 16000.0 / local_n as f32).min(local_t * 50.0);
        *s = (libm::sinf(2.0 * core::f32::consts::PI * tone * local_t) * env * 5000.0) as i16;
    }
    v
}
/// Mix scaled samples with soft clipping; percent is clamped to 100.
pub fn mix(input: &[i16], percent: u8, output: &mut Vec<i16>) {
    let gain = percent.min(100) as f32 / 100.0;
    output.clear();
    output.extend(input.iter().map(|&s| {
        let x = s as f32 * gain;
        libm::roundf(x / (1.0 + x.abs() / 32768.0)).clamp(-32768.0, 32767.0) as i16
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_mix_and_resample() {
        let mut mono = Vec::new();
        stereo_to_mono(&[100, -100, 200, 400], &mut mono);
        assert_eq!(mono, vec![0, 300]);
        let input: Vec<i16> = (0..4800)
            .map(|i| ((i as f32 * 0.04).sin() * 10000.0) as i16)
            .collect();
        let mut r = Resampler::new(48000, 16000);
        let mut out = Vec::new();
        r.process(&input, &mut out);
        assert!((out.len() as isize - 1595).abs() < 3);
    }
    #[test]
    fn vad_detects_speech_and_hangover() {
        let mut v = Vad::new(16000);
        let quiet = [0i16; 320];
        for _ in 0..15 {
            v.process(&quiet);
        }
        let loud = [5000i16; 320];
        assert_eq!(v.process(&loud).1, Some(VadEvent::SpeechStart));
        let mut ended = false;
        for _ in 0..25 {
            if v.process(&quiet).2.is_some() {
                ended = true;
                break;
            }
        }
        assert!(ended);
    }
    #[test]
    fn earcon_and_mixer_are_bounded() {
        assert!(!earcon(Earcon::Listen).is_empty());
        let mut out = Vec::new();
        mix(&[i16::MAX, -i16::MAX], 100, &mut out);
        assert_eq!(out, vec![16384, -16384]);
    }
}
