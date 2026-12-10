//! Bark-band spectral distance (6.4): the short-time spectrum of a segment in the 24 critical bands (Zwicker's band
//! edges), levels in dB re full scale (a full-scale sine reads -3 dB), and the RMS difference of the levels between two
//! signals: `sqrt(mean_b (L_a(b) - L_b(b))^2)`.

use crate::analysis::fft::{fft_real_padded, hann, next_pow2};
use crate::analysis::transient::detect_onset;

/// The 25 edges (Hz) of the 24 Bark bands.
pub const BARK_EDGES: [f64; 25] = [
    0.0, 100.0, 200.0, 300.0, 400.0, 510.0, 630.0, 770.0, 920.0, 1080.0, 1270.0, 1480.0, 1720.0, 2000.0, 2320.0,
    2700.0, 3150.0, 3700.0, 4400.0, 5300.0, 6400.0, 7700.0, 9500.0, 12000.0, 15500.0,
];

/// Level floor (dB) so silent bands do not dominate the distance.
pub const FLOOR_DB: f64 = -100.0;

/// The band levels (dB) of `x[start..start + len]` (Hann window, zero-padded FFT). Bands whose upper edge is above the
/// Nyquist frequency are `NaN`. Mean-square power per band by Parseval, so a full-scale sine reads -3 dB in total.
pub fn bark_levels(x: &[f64], rate: f64, start: usize, len: usize) -> [f64; 24] {
    let end = (start + len).min(x.len());
    let seg = if start < end { &x[start..end] } else { &x[0..0] };
    let mut out = [f64::NAN; 24];
    if seg.len() < 16 {
        return out.map(|_| FLOOR_DB);
    }
    let win = hann(seg.len());
    let xw: Vec<f64> = seg.iter().zip(&win).map(|(a, b)| a * b).collect();
    let n = next_pow2(seg.len() * 2);
    let spec = fft_real_padded(&xw, n);
    let sw2: f64 = win.iter().map(|w| w * w).sum();
    let nyq = rate / 2.0;
    for b in 0..24 {
        if BARK_EDGES[b + 1] > nyq {
            continue;
        }
        let (k0, k1) = (
            (BARK_EDGES[b] / rate * n as f64).ceil() as usize,
            ((BARK_EDGES[b + 1] / rate * n as f64).ceil() as usize).min(n / 2),
        );
        let p: f64 = (k0.max(1)..k1).map(|k| 2.0 * spec[k].norm_sqr()).sum::<f64>() / (n as f64 * sw2);
        out[b] = (10.0 * libm::log10(p.max(1e-30))).max(FLOOR_DB);
    }
    out
}

/// RMS difference (dB) over the bands that exist in both (finite).
pub fn bark_distance(a: &[f64; 24], b: &[f64; 24]) -> f64 {
    let (mut s, mut n) = (0.0, 0);
    for i in 0..24 {
        if a[i].is_finite() && b[i].is_finite() {
            s += (a[i] - b[i]).powi(2);
            n += 1;
        }
    }
    if n == 0 { f64::NAN } else { libm::sqrt(s / n as f64) }
}

/// Distances for the three phases of a note (6.4): attack (0-30 ms after the onset), body (30-300 ms) and tail
/// (300 ms to the end, at most 2 s), each from the signals' own onsets.
#[derive(Clone, Copy, Debug)]
pub struct NoteBarkDistance {
    pub attack: f64,
    pub body: f64,
    pub tail: f64,
}

pub fn note_bark_distance(model: &[f64], reference: &[f64], rate: f64) -> Option<NoteBarkDistance> {
    let (om, _) = detect_onset(model, rate, 0.02)?;
    let (or, _) = detect_onset(reference, rate, 0.02)?;
    let s = |t: f64| (t * rate) as usize;
    let d = |t0: f64, t1: f64| {
        let a = bark_levels(model, rate, om + s(t0), s(t1 - t0));
        let b = bark_levels(reference, rate, or + s(t0), s(t1 - t0));
        bark_distance(&a, &b)
    };
    let avail = (model.len() - om).min(reference.len() - or) as f64 / rate;
    if avail < 0.35 {
        return None;
    }
    Some(NoteBarkDistance { attack: d(0.0, 0.03), body: d(0.03, 0.3), tail: d(0.3, avail.min(2.0)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn sine(rate: f64, f: f64, a: f64, secs: f64) -> Vec<f64> {
        (0..(rate * secs) as usize).map(|i| a * libm::sin(2.0 * PI * f * i as f64 / rate)).collect()
    }

    #[test]
    fn a_sine_lands_in_the_right_band_with_the_right_level() {
        let rate = 44_100.0;
        let x = sine(rate, 1000.0, 1.0, 0.5);
        let l = bark_levels(&x, rate, 0, 8192);
        // 1000 Hz is in band 8 (920..1080)
        let (imax, vmax) = l.iter().enumerate().fold((0, f64::MIN), |a, (i, &v)| if v > a.1 { (i, v) } else { a });
        assert_eq!(imax, 8);
        assert!((vmax - (-3.0)).abs() < 0.3, "{vmax}");
        // total power over all bands is the signal's mean square
        let tot: f64 = l.iter().filter(|v| v.is_finite()).map(|v| libm::pow(10.0, v / 10.0)).sum();
        assert!((10.0 * libm::log10(tot) + 3.0).abs() < 0.3);
    }

    #[test]
    fn distance_is_zero_for_equal_symmetric_and_grows_with_level_error() {
        let rate = 44_100.0;
        let x = sine(rate, 440.0, 0.5, 0.5);
        let y: Vec<f64> = x.iter().map(|v| v * 0.5).collect(); // -6.02 dB
        let a = bark_levels(&x, rate, 0, 8192);
        let b = bark_levels(&y, rate, 0, 8192);
        assert_eq!(bark_distance(&a, &a), 0.0);
        assert!((bark_distance(&a, &b) - bark_distance(&b, &a)).abs() < 1e-12);
        // only the band holding the tone (and its leakage floor) differs by 6 dB, others sit at the floor/leakage
        let z: Vec<f64> = sine(rate, 440.0, 0.1, 0.5);
        let c = bark_levels(&z, rate, 0, 8192);
        assert!(bark_distance(&a, &c) > bark_distance(&a, &b));
    }

    #[test]
    fn note_distance_detects_onsets_and_phases() {
        let rate = 22_050.0;
        let mk = |gain: f64, delay: usize| -> Vec<f64> {
            let mut x = vec![0.0; delay];
            x.extend((0..(rate * 2.0) as usize).map(|i| {
                let t = i as f64 / rate;
                gain * libm::exp(-2.0 * t) * (libm::sin(2.0 * PI * 220.0 * t) + 0.3 * libm::sin(2.0 * PI * 1450.0 * t))
            }));
            x
        };
        let r = mk(0.5, 1000);
        let same = note_bark_distance(&mk(0.5, 3000), &r, rate).unwrap();
        assert!(same.attack < 1.5 && same.body < 0.5 && same.tail < 1.0, "{same:?}");
        let louder = note_bark_distance(&mk(1.0, 3000), &r, rate).unwrap();
        assert!(louder.attack > 4.0 && louder.attack < 8.0, "{louder:?}");
    }
}
