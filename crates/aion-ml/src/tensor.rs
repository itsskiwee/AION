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
}
