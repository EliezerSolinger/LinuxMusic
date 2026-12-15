//! Minimum-phase versions of the model's linear-phase and delayed filters, for the LOW LATENCY mode: the same magnitude
//! response (so the same band, ripple and stopband, up to the truncation) with the delay taken out. Made once, off the
//! audio thread, by the cepstral method.

use std::f64::consts::PI;

/// A complex number (re, im)
type C = (f64, f64);

fn mul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// In-place iterative radix-2 FFT of a power-of-two length (`inverse` unscaled)
fn fft(x: &mut [C], inverse: bool) {
    let n = x.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            x.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = 2.0 * PI / len as f64 * if inverse { 1.0 } else { -1.0 };
        let w = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let mut t = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (x[start + k], mul(x[start + k + len / 2], t));
                x[start + k] = (a.0 + b.0, a.1 + b.1);
                x[start + k + len / 2] = (a.0 - b.0, a.1 - b.1);
                t = mul(t, w);
            }
        }
        len <<= 1;
    }
}

/// The minimum-phase filter with the magnitude response of `h`, `keep` taps (the cepstral method on an FFT of `size`, a
/// power of two well above the response's length: the cepstrum's aliasing falls with it). Magnitudes under
/// `floor` (relative to the peak) are lifted to it, so a stopband's zeros do not send the logarithm to minus infinity.
pub fn minimum_phase(h: &[f32], keep: usize, size: usize, floor: f64) -> Vec<f32> {
    let mut x: Vec<C> = vec![(0.0, 0.0); size];
    for (i, v) in h.iter().enumerate() {
        x[i] = (f64::from(*v), 0.0);
    }
    fft(&mut x, false);
    let peak = x.iter().map(|c| c.0.hypot(c.1)).fold(0.0, f64::max);
    for c in &mut x {
        *c = (c.0.hypot(c.1).max(peak * floor).ln(), 0.0);
    }
    // the real cepstrum, folded onto the causal side
    fft(&mut x, true);
    let scale = 1.0 / size as f64;
    let mut folded: Vec<C> = vec![(0.0, 0.0); size];
    folded[0] = (x[0].0 * scale, 0.0);
    for i in 1..size / 2 {
        folded[i] = (2.0 * x[i].0 * scale, 0.0);
    }
    folded[size / 2] = (x[size / 2].0 * scale, 0.0);
    fft(&mut folded, false);
    // exp of the spectrum
    for c in &mut folded {
        let m = c.0.exp();
        *c = (m * c.1.cos(), m * c.1.sin());
    }
    fft(&mut folded, true);
    folded.iter().take(keep).map(|c| (c.0 * scale) as f32).collect()
}

/// The group delay (samples) of `h`, averaged over `lo` to `hi` (fractions of the sample rate) weighted by the
/// squared magnitude: where the filter delays what it passes
pub fn band_delay(h: &[f32], lo: f64, hi: f64) -> f64 {
    let size = (4 * h.len()).next_power_of_two().max(1 << 14);
    let mut a: Vec<C> = vec![(0.0, 0.0); size];
    let mut b: Vec<C> = vec![(0.0, 0.0); size];
    for (i, v) in h.iter().enumerate() {
        a[i] = (f64::from(*v), 0.0);
        b[i] = (i as f64 * f64::from(*v), 0.0);
    }
    fft(&mut a, false);
    fft(&mut b, false);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 0..size / 2 {
        let f = k as f64 / size as f64;
        if f < lo || f > hi {
            continue;
        }
        let w = a[k].0 * a[k].0 + a[k].1 * a[k].1;
        // tau = Re(B / A)
        let tau = (b[k].0 * a[k].0 + b[k].1 * a[k].1) / w.max(1e-300);
        num += w * tau;
        den += w;
    }
    num / den.max(1e-300)
}
