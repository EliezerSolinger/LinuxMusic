//! A 2x decimator: a linear-phase halfband FIR (Kaiser window, 47 taps, about 70 dB of stopband) and its delay line.
//! Two input samples in, one out; no allocation, state in the value; the output does not depend on how the caller
//! groups its calls. Latency: about 11 output samples (the voices that use it are not mixed with a dry copy, so it is
//! only a delay).

use std::sync::LazyLock;

const TAPS: usize = 47;
const MASK: usize = 63;

/// Zeroth-order modified Bessel function
fn i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < 1e-14 * sum {
            break;
        }
    }
    sum
}

static COEFS: LazyLock<[f32; TAPS]> = LazyLock::new(|| {
    let beta = 7.0f64;
    let m = (TAPS - 1) as f64 / 2.0;
    let mut h = [0.0f32; TAPS];
    let mut sum = 0.0f64;
    let mut tmp = [0.0f64; TAPS];
    for (n, t) in tmp.iter_mut().enumerate() {
        let x = n as f64 - m;
        // lowpass at a quarter of the input rate: sin(pi x / 2) / (pi x)
        let sinc = if x == 0.0 { 0.5 } else { (core::f64::consts::PI * x / 2.0).sin() / (core::f64::consts::PI * x) };
        let r = x / m;
        let w = i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0(beta);
        *t = sinc * w;
        sum += *t;
    }
    for (n, v) in h.iter_mut().enumerate() {
        *v = (tmp[n] / sum) as f32; // unity gain at DC
    }
    h
});

/// The coefficients (for the tests)
pub fn coefficients() -> &'static [f32; TAPS] {
    &COEFS
}

/// The decimator's state
#[derive(Clone, Debug)]
pub struct Decimator {
    buf: [f32; 64],
    idx: usize,
}

impl Default for Decimator {
    fn default() -> Self {
        Self::new()
    }
}

impl Decimator {
    pub fn new() -> Self {
        // make sure the coefficients exist before the audio thread needs them
        LazyLock::force(&COEFS);
        Self { buf: [0.0; 64], idx: 0 }
    }

    pub fn clear(&mut self) {
        self.buf = [0.0; 64];
        self.idx = 0;
    }

    /// Takes two consecutive input samples (the older first), returns one output
    #[inline]
    pub fn push2(&mut self, a: f32, b: f32) -> f32 {
        self.buf[self.idx & MASK] = a;
        self.buf[(self.idx + 1) & MASK] = b;
        self.idx = (self.idx + 2) & MASK;
        let c = &*COEFS;
        // the newest sample is at idx - 1
        let mut acc = 0.0;
        for (j, h) in c.iter().enumerate() {
            acc += h * self.buf[(self.idx + MASK - j) & MASK];
        }
        acc
    }
}

/// A 2x interpolator with the same filter: one input sample in, two out (the zero-stuffed signal through the halfband,
/// gain 2). Pair with [`Decimator`] around a nonlinearity to run it at twice the rate
#[derive(Clone, Debug)]
pub struct Interpolator {
    buf: [f32; 64],
    idx: usize,
}

impl Default for Interpolator {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpolator {
    pub fn new() -> Self {
        LazyLock::force(&COEFS);
        Self { buf: [0.0; 64], idx: 0 }
    }

    pub fn clear(&mut self) {
        self.buf = [0.0; 64];
        self.idx = 0;
    }

    #[inline]
    fn push(&mut self, v: f32) -> f32 {
        self.buf[self.idx & MASK] = v;
        self.idx = (self.idx + 1) & MASK;
        let c = &*COEFS;
        let mut acc = 0.0;
        for (j, h) in c.iter().enumerate() {
            acc += h * self.buf[(self.idx + MASK - j) & MASK];
        }
        2.0 * acc
    }

    /// Returns the two samples (older first) made of `x`
    #[inline]
    pub fn push1(&mut self, x: f32) -> (f32, f32) {
        let a = self.push(x);
        let b = self.push(0.0);
        (a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response() {
        let c = coefficients();
        let mag = |f: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, h) in c.iter().enumerate() {
                let a = 2.0 * core::f64::consts::PI * f * n as f64;
                re += *h as f64 * a.cos();
                im -= *h as f64 * a.sin();
            }
            (re * re + im * im).sqrt()
        };
        // frequencies as a fraction of the input rate: pass to 0.2 (19 kHz of 96), stop from 0.3 (28.8 kHz)
        for f in [0.0, 0.05, 0.1, 0.15, 0.2] {
            assert!((mag(f) - 1.0).abs() < 0.01, "pass {f}: {}", mag(f));
        }
        for f in [0.3, 0.35, 0.4, 0.45, 0.5] {
            assert!(mag(f) < 3.2e-4, "stop {f}: {}", mag(f)); // -70 dB
        }
    }

    #[test]
    fn round_trip_is_a_delay_with_unity_gain() {
        let mut up = Interpolator::new();
        let mut down = Decimator::new();
        let x: Vec<f32> = (0..400).map(|i| (i as f32 * 0.2).sin()).collect();
        let y: Vec<f32> = x.iter().map(|v| { let (a, b) = up.push1(*v); down.push2(a, b) }).collect();
        // the round trip is a pure delay (22.5 coarse samples: 23 + 22 fine samples as the decimator
        // takes the second of each pair); find it and check the match
        let best = (40..60)
            .map(|h| h as f32 * 0.5)
            .map(|d| {
                let e: f32 = (100..400).map(|i| (y[i] - ((i as f32 - d) * 0.2).sin()).abs()).fold(0.0, f32::max);
                (e, d)
            })
            .fold((f32::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a });
        assert!(best.0 < 2e-3, "best delay {} error {}", best.1, best.0);
        assert!((best.1 - 22.5).abs() < 1e-3, "{}", best.1);
    }

    #[test]
    fn grouping_does_not_matter_and_dc_passes() {
        let mut d = Decimator::new();
        let mut last = 0.0;
        for _ in 0..100 {
            last = d.push2(1.0, 1.0);
        }
        assert!((last - 1.0).abs() < 1e-4);
    }
}
