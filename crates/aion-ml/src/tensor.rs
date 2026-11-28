use alloc::vec::Vec;
#[derive(Clone, Debug)]
pub struct Tensor {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}
impl Tensor {
    pub fn new(shape: Vec<usize>, data: Vec<f32>) -> Option<Self> {
        let n = shape.iter().try_fold(1usize, |a, &b| a.checked_mul(b))?;
        if n != data.len() {
            None
        } else {
            Some(Self { shape, data })
        }
    }
    pub fn matmul(a: &Self, b: &Self) -> Option<Self> {
        if a.shape.len() != 2 || b.shape.len() != 2 || a.shape[1] != b.shape[0] {
            return None;
        }
        let (m, k, n) = (a.shape[0], a.shape[1], b.shape[1]);
        let mut d = alloc::vec![0.0;m*n];
        for i in 0..m {
            for p in 0..k {
                let x = a.data[i * k + p];
                for j in 0..n {
                    d[i * n + j] += x * b.data[p * n + j];
                }
            }
        }
        Self::new(alloc::vec![m, n], d)
    }
    pub fn layer_norm(&mut self, eps: f32) {
        if self.data.is_empty() {
            return;
        }
        let mean = self.data.iter().sum::<f32>() / self.data.len() as f32;
        let var = self
            .data
            .iter()
            .map(|x| (x - mean) * (x - mean))
            .sum::<f32>()
            / self.data.len() as f32;
        let den = libm::sqrtf(var + eps);
        for x in &mut self.data {
            *x = (*x - mean) / den;
        }
    }
    pub fn gelu(&mut self) {
        for x in &mut self.data {
            let v = *x;
            *x = 0.5 * v * (1.0 + libm::tanhf(0.7978846 * (v + 0.044715 * v * v * v)));
        }
    }
    pub fn softmax(&mut self) {
        if self.data.is_empty() {
            return;
        }
        let max = self.data.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut sum = 0.0;
        for x in &mut self.data {
            *x = libm::expf(*x - max);
            sum += *x;
        }
        if sum > 0.0 {
            for x in &mut self.data {
                *x /= sum;
            }
        }
    }
    pub fn conv1d_k3(
        input: &[f32],
        channels: usize,
        filters: usize,
        weights: &[f32],
        bias: &[f32],
    ) -> Option<Vec<f32>> {
        if channels == 0
            || filters == 0
            || !input.len().is_multiple_of(channels)
            || weights.len() != filters * channels * 3
            || bias.len() != filters
        {
            return None;
        }
        let len = input.len() / channels;
        if len < 3 {
            return Some(Vec::new());
        }
        let mut out = alloc::vec![0.0;filters*(len-2)];
        for f in 0..filters {
            for t in 0..len - 2 {
                let mut acc = bias[f];
                for c in 0..channels {
                    for k in 0..3 {
                        acc += input[c * len + t + k] * weights[(f * channels + c) * 3 + k];
                    }
                }
                out[f * (len - 2) + t] = acc;
            }
        }
        Some(out)
    }
}

#[derive(Clone, Debug, Default)]
pub struct KvCache {
    pub keys: Vec<Vec<f32>>,
    pub values: Vec<Vec<f32>>,
    capacity: usize,
}
impl KvCache {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            keys: Vec::new(),
            values: Vec::new(),
            capacity,
        }
    }
    pub fn push(&mut self, key: Vec<f32>, value: Vec<f32>) -> bool {
        if key.len() != value.len() || self.keys.len() >= self.capacity {
            return false;
        }
        self.keys.push(key);
        self.values.push(value);
        true
    }
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// Whisper 80-bin log-mel frontend: 400 point Hann-windowed DFT, 160 hop,
/// Slaney-spaced triangular filters, log10 floor and Whisper normalization.
pub fn log_mel_80(pcm: &[i16]) -> Vec<f32> {
    const N: usize = 400;
    const HOP: usize = 160;
    let frames = if pcm.len() < N {
        0
    } else {
        1 + (pcm.len() - N) / HOP
    };
    let mut mel = alloc::vec![0.0;80*frames];
    let hz_to_mel = |hz: f32| {
        let f = hz / 1000.0;
        if f < 1.0 {
            f * 3.0
        } else {
            15.0 + 27.0 * libm::logf(f) / libm::logf(6.4)
        }
    };
    let mel_to_hz = |m: f32| {
        if m < 3.0 {
            m * 1000.0 / 3.0
        } else {
            1000.0 * libm::expf((m - 15.0) * libm::logf(6.4) / 27.0)
        }
    };
    let lo = hz_to_mel(0.0);
    let hi = hz_to_mel(8000.0);
    let edges: Vec<f32> = (0..82)
        .map(|i| mel_to_hz(lo + (hi - lo) * i as f32 / 81.0))
        .collect();
    for t in 0..frames {
        let mut power = [0.0f32; 201];
        for (k, p) in power.iter_mut().enumerate() {
            let mut re = 0.0;
            let mut im = 0.0;
            for n in 0..N {
                let x = pcm[t * HOP + n] as f32 / 32768.0
                    * (0.5
                        - 0.5
                            * libm::cosf(2.0 * core::f32::consts::PI * n as f32 / (N - 1) as f32));
                let a = 2.0 * core::f32::consts::PI * k as f32 * n as f32 / N as f32;
                re += x * libm::cosf(a);
                im -= x * libm::sinf(a);
            }
            *p = re * re + im * im;
        }
        for m in 0..80 {
            let (a, b, c) = (edges[m], edges[m + 1], edges[m + 2]);
            let mut v = 0.0;
            for (k, &power_k) in power.iter().enumerate() {
                let hz = k as f32 * 40.0;
                let w = if hz >= a && hz <= b {
                    (hz - a) / (b - a).max(1e-6)
                } else if hz > b && hz <= c {
                    (c - hz) / (c - b).max(1e-6)
                } else {
                    0.0
                };
                v += power_k * w;
            }
            mel[m * frames + t] = libm::log10f(v.max(1e-10));
        }
    }
    if let Some(max) = mel.iter().copied().reduce(f32::max) {
        let floor = max - 8.0;
        for x in &mut mel {
            *x = ((*x).max(floor) + 4.0) / 4.0;
        }
    }
    mel
}
/// Decode IEEE half precision into f32.
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = (h as u32 & 0x8000) << 16;
    let exp = (h >> 10) & 31;
    let frac = (h & 1023) as u32;
    let bits = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            let mut f = frac;
            let mut e = -14i32;
            while f & 1024 == 0 {
                f <<= 1;
                e -= 1;
            }
            sign | (((e + 127) as u32) << 23) | ((f & 1023) << 13)
        }
    } else if exp == 31 {
        sign | 0x7f800000 | (frac << 13)
    } else {
        sign | ((exp as u32 + 112) << 23) | (frac << 13)
    };
    f32::from_bits(bits)
}
/// Decode blocks of signed q8 values with a little-endian f32 scale per block.
pub fn decode_q8_0(bytes: &[u8], block: usize) -> Option<Vec<f32>> {
    if block == 0 || !bytes.len().is_multiple_of(block + 4) {
        return None;
    }
    let mut out = Vec::new();
    for b in bytes.chunks_exact(block + 4) {
        let scale = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        out.extend(b[4..].iter().map(|x| (*x as i8 as f32) * scale));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matmul_and_layernorm() {
        let a = Tensor::new(alloc::vec![2, 2], alloc::vec![1.0, 2.0, 3.0, 4.0]).unwrap();
        let b = Tensor::new(alloc::vec![2, 1], alloc::vec![2.0, 1.0]).unwrap();
        assert_eq!(Tensor::matmul(&a, &b).unwrap().data, alloc::vec![4.0, 10.0]);
        let mut x = Tensor::new(alloc::vec![2], alloc::vec![1.0, 3.0]).unwrap();
        x.layer_norm(1e-5);
        assert!((x.data[0] + 1.0).abs() < 0.01 && (x.data[1] - 1.0).abs() < 0.01);
    }
    #[test]
    fn half_and_q8_decode() {
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(
            decode_q8_0(&[0, 0, 128, 63, 2, 254], 2).unwrap(),
            alloc::vec![2.0, -2.0]
        );
    }
    #[test]
    fn scalar_ops_and_mel_shape() {
        let mut t = Tensor::new(alloc::vec![3], alloc::vec![0.0, 1.0, 2.0]).unwrap();
        t.softmax();
        assert!((t.data.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert_eq!(
            Tensor::conv1d_k3(&[1.0, 2.0, 3.0, 4.0], 1, 1, &[1.0, 1.0, 1.0], &[0.0]),
            Some(alloc::vec![6.0, 9.0])
        );
        let mel = log_mel_80(&[0; 560]);
        assert_eq!(mel.len(), 80 * 2);
        let mut kv = KvCache::with_capacity(1);
        assert!(kv.push(alloc::vec![1.0], alloc::vec![2.0]));
        assert!(!kv.push(alloc::vec![1.0], alloc::vec![1.0]));
    }
}
