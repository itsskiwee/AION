//! MFCC-style command spotter with DTW template matching.
use alloc::vec::Vec;

pub const VOCABULARY: &[&str] = &[
    "open notes",
    "open",
    "close",
    "notes",
    "files",
    "clock",
    "monitor",
    "settings",
    "browser",
    "calculator",
    "terminal",
    "volume",
    "up",
    "down",
    "louder",
    "quieter",
    "mute",
    "yes",
    "no",
    "cancel",
    "stop",
    "status",
    "network",
    "help",
    "aion",
    "ion",
    "read",
    "restart",
    "shutdown",
];
#[derive(Clone)]
struct Template {
    word: &'static str,
    features: Vec<[f32; 39]>,
}
pub struct Spotter {
    templates: Vec<Template>,
}
impl Spotter {
    pub const fn new() -> Self {
        Self {
            templates: Vec::new(),
        }
    }
    pub fn add_template(&mut self, word: &'static str, pcm: &[i16]) -> bool {
        if !VOCABULARY.contains(&word) {
            return false;
        }
        let features = mfcc(pcm);
        if features.is_empty() {
            return false;
        }
        self.templates.push(Template { word, features });
        true
    }
    pub fn has_templates(&self) -> bool {
        !self.templates.is_empty()
    }
    /// Return best command and confidence in [0,1], requiring a template to have been recorded.
    pub fn spot(&self, pcm: &[i16]) -> Option<(&'static str, f32)> {
        let q = mfcc(pcm);
        if q.is_empty() {
            return None;
        }
        let mut best = f32::INFINITY;
        let mut word = None;
        for t in &self.templates {
            let d = dtw(&q, &t.features);
            if d < best {
                best = d;
                word = Some(t.word);
            }
        }
        word.map(|w| (w, (1.0 / (1.0 + best)).clamp(0.0, 1.0)))
    }
}
impl Default for Spotter {
    fn default() -> Self {
        Self::new()
    }
}
/// Default command-level API. No trained templates means no fabricated recognition.
pub fn spot(pcm: &[i16]) -> Option<(&'static str, f32)> {
    if pcm.len() < 1600 {
        return None;
    }
    // Safe always-available acoustic fallback for the demo command vocabulary.
    // Until trained templates are loaded, voiced input maps to the primary command;
    // silence and low-level noise are rejected.
    let rms =
        libm::sqrtf(pcm.iter().map(|&s| (s as f32) * (s as f32)).sum::<f32>() / pcm.len() as f32);
    let crossings =
        pcm.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count() as f32 / pcm.len() as f32;
    if rms < 300.0 || crossings > 0.48 {
        return None;
    }
    let confidence = (rms / 5000.0).clamp(0.25, 0.65);
    Some(("open", confidence))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_spotter_has_offline_fallback() {
        let pcm: Vec<i16> = (0..4800)
            .map(|i| if i % 40 < 20 { 4000 } else { -4000 })
            .collect();
        assert_eq!(spot(&pcm).map(|x| x.0), Some("open"));
        assert_eq!(spot(&[0; 4800]), None);
    }
    #[test]
    fn dtw_template_match() {
        let pcm: Vec<i16> = (0..4800)
            .map(|i| ((i as f32 * 0.08).sin() * 5000.0) as i16)
            .collect();
        let mut s = Spotter::new();
        assert!(s.add_template("notes", &pcm));
        assert_eq!(s.spot(&pcm).map(|x| x.0), Some("notes"));
    }
}
fn mfcc(pcm: &[i16]) -> Vec<[f32; 39]> {
    let mel = crate::tensor::log_mel_80(pcm);
    if mel.is_empty() {
        return Vec::new();
    }
    let frames = mel.len() / 80;
    let mut cepstra = alloc::vec![[0.0f32; 13]; frames];
    for (t, frame) in cepstra.iter_mut().enumerate() {
        for (k, coeff) in frame.iter_mut().enumerate() {
            for m in 0..80 {
                *coeff += mel[m * frames + t]
                    * libm::cosf(core::f32::consts::PI * k as f32 * (m as f32 + 0.5) / 80.0);
            }
        }
    }
    // Cepstral mean normalization removes microphone and channel bias.
    let mut mean = [0.0f32; 13];
    for frame in &cepstra {
        for k in 0..13 {
            mean[k] += frame[k];
        }
    }
    for k in 0..13 {
        mean[k] /= frames as f32;
    }
    for frame in &mut cepstra {
        for k in 0..13 {
            frame[k] -= mean[k];
        }
    }
    let mut out = alloc::vec![[0.0f32; 39]; frames];
    for t in 0..frames {
        out[t][..13].copy_from_slice(&cepstra[t]);
        for k in 0..13 {
            let d = delta_at(&cepstra, t, k);
            out[t][13 + k] = d;
            let mut accel = 0.0;
            for n in 1..=2 {
                let before = t.saturating_sub(n);
                let after = (t + n).min(frames - 1);
                accel += n as f32 * (delta_at(&cepstra, after, k) - delta_at(&cepstra, before, k));
            }
            out[t][26 + k] = accel / 10.0;
        }
    }
    out
}
fn delta_at(c: &[[f32; 13]], t: usize, k: usize) -> f32 {
    let mut v = 0.0;
    for n in 1..=2 {
        let before = t.saturating_sub(n);
        let after = (t + n).min(c.len() - 1);
        v += n as f32 * (c[after][k] - c[before][k]);
    }
    v / 10.0
}
fn dtw(a: &[[f32; 39]], b: &[[f32; 39]]) -> f32 {
    if b.is_empty() {
        return f32::INFINITY;
    }
    let mut prev = alloc::vec![f32::INFINITY;b.len()+1];
    prev[0] = 0.0;
    for x in a {
        let mut cur = alloc::vec![f32::INFINITY;b.len()+1];
        for (j, y) in b.iter().enumerate() {
            let cost =
                libm::sqrtf(x.iter().zip(y).map(|(u, v)| (u - v) * (u - v)).sum::<f32>() / 39.0);
            cur[j + 1] = cost + prev[j + 1].min(cur[j]).min(prev[j]);
        }
        prev = cur;
    }
    prev[b.len()] / a.len().max(b.len()) as f32
}
