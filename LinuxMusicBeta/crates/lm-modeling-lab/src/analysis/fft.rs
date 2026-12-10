//! A small f64 complex FFT for the lab (radix-2, in place). Offline only: speed matters little, correctness a lot.

use core::f64::consts::PI;
use core::ops::{Add, Mul, Sub};

/// A complex number in f64.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cx {
    pub re: f64,
    pub im: f64,
}

impl Cx {
    pub const ZERO: Cx = Cx { re: 0.0, im: 0.0 };
    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    pub fn conj(self) -> Self {
        Self { re: self.re, im: -self.im }
    }
    pub fn norm_sqr(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    pub fn abs(self) -> f64 {
        libm::hypot(self.re, self.im)
    }
    pub fn arg(self) -> f64 {
        libm::atan2(self.im, self.re)
    }
    pub fn scale(self, s: f64) -> Self {
        Self { re: self.re * s, im: self.im * s }
    }
    /// `exp(j theta)`.
    pub fn cis(theta: f64) -> Self {
        Self { re: libm::cos(theta), im: libm::sin(theta) }
    }
}

impl Add for Cx {
    type Output = Cx;
    fn add(self, o: Cx) -> Cx {
        Cx { re: self.re + o.re, im: self.im + o.im }
    }
}
impl Sub for Cx {
    type Output = Cx;
    fn sub(self, o: Cx) -> Cx {
        Cx { re: self.re - o.re, im: self.im - o.im }
    }
}
impl Mul for Cx {
    type Output = Cx;
    fn mul(self, o: Cx) -> Cx {
        Cx { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
}

/// Smallest power of two `>= n` (at least 1).
pub fn next_pow2(n: usize) -> usize {
    n.max(1).next_power_of_two()
}

/// In-place FFT of a power-of-two length buffer; `inverse` applies the conjugate transform and the `1/n` scale.
/// Panics if the length is not a power of two.
pub fn fft_in_place(buf: &mut [Cx], inverse: bool) {
    let n = buf.len();
    assert!(n.is_power_of_two(), "fft length must be a power of two");
    if n <= 1 {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * PI / len as f64 * if inverse { 1.0 } else { -1.0 };
        let w_len = Cx::cis(ang);
        let mut start = 0;
        while start < n {
            let mut w = Cx::new(1.0, 0.0);
            for k in 0..len / 2 {
                let a = buf[start + k];
                let b = buf[start + k + len / 2] * w;
                buf[start + k] = a + b;
                buf[start + k + len / 2] = a - b;
                // accurate twiddles: recompute periodically instead of accumulating error
                w = if k % 64 == 63 { Cx::cis(ang * (k + 1) as f64) } else { w * w_len };
            }
            start += len;
        }
        len <<= 1;
    }
    if inverse {
        let s = 1.0 / n as f64;
        for v in buf.iter_mut() {
            *v = v.scale(s);
        }
    }
}

/// FFT of a real signal zero-padded to `n` points (a power of two `>= x.len()`); returns all `n` bins.
pub fn fft_real_padded(x: &[f64], n: usize) -> Vec<Cx> {
    assert!(n.is_power_of_two() && n >= x.len());
    let mut buf = vec![Cx::ZERO; n];
    for (b, &v) in buf.iter_mut().zip(x) {
        b.re = v;
    }
    fft_in_place(&mut buf, false);
    buf
}

/// Inverse FFT returning the real part.
pub fn ifft_real(spec: &[Cx]) -> Vec<f64> {
    let mut buf = spec.to_vec();
    fft_in_place(&mut buf, true);
    buf.into_iter().map(|c| c.re).collect()
}

/// A Hann window of `n` points (periodic form, for spectral analysis).
pub fn hann(n: usize) -> Vec<f64> {
    (0..n).map(|i| 0.5 - 0.5 * libm::cos(2.0 * PI * i as f64 / n as f64)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_a_naive_dft_and_inverts() {
        let n = 64;
        let x: Vec<f64> = (0..n).map(|i| libm::sin(0.37 * i as f64) + 0.1 * (i as f64 % 7.0)).collect();
        let fast = fft_real_padded(&x, n);
        for k in 0..n {
            let mut s = Cx::ZERO;
            for (i, &v) in x.iter().enumerate() {
                s = s + Cx::cis(-2.0 * PI * (k * i) as f64 / n as f64).scale(v);
            }
            assert!((s - fast[k]).abs() < 1e-9, "bin {k}");
        }
        let back = ifft_real(&fast);
        for (a, b) in x.iter().zip(&back) {
            assert!((a - b).abs() < 1e-12);
        }
    }
}
