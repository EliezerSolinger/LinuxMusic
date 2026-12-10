//! Physical and perceptual metrics (6.4): pitch error in cents, T60 from a decay, [`bark`] band spectral distance,
//! [`mfcc`] distance with DTW, [`loudness`] (ITU-R BS.1770 / EBU R128).

pub mod bark;
pub mod loudness;
pub mod mfcc;

use core::f64::consts::LN_10;

/// Pitch error in cents of `measured_hz` against `reference_hz`: `1200 log2(measured / reference)`.
/// Positive means sharp. Both must be positive and finite, else NaN.
pub fn cents_error(measured_hz: f64, reference_hz: f64) -> f64 {
    if !(measured_hz > 0.0 && reference_hz > 0.0 && measured_hz.is_finite() && reference_hz.is_finite()) {
        return f64::NAN;
    }
    1200.0 * libm::log2(measured_hz / reference_hz)
}

/// T60 in seconds from a decaying envelope (linear amplitude, one value per sample at `rate_hz`): a least-squares
/// line through `20 log10(env)` over the samples whose level is above `floor_db` relative to the first sample,
/// extrapolated to -60 dB. `None` if fewer than 3 usable samples or the slope is not negative.
pub fn t60_from_envelope(env: &[f64], rate_hz: f64, floor_db: f64) -> Option<f64> {
    let first = *env.first()?;
    if first <= 0.0 {
        return None;
    }
    let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
    for (i, &v) in env.iter().enumerate() {
        if v <= 0.0 {
            continue;
        }
        let db = 20.0 * libm::log10(v / first);
        if db < floor_db {
            continue;
        }
        let x = i as f64 / rate_hz;
        n += 1.0;
        sx += x;
        sy += db;
        sxx += x * x;
        sxy += x * db;
    }
    if n < 3.0 {
        return None;
    }
    let den = n * sxx - sx * sx;
    if den.abs() < 1e-300 {
        return None;
    }
    let slope = (n * sxy - sx * sy) / den; // dB per second
    if slope >= 0.0 {
        return None;
    }
    let _ = LN_10;
    Some(-60.0 / slope)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cents_of_known_intervals() {
        assert!(cents_error(440.0, 440.0).abs() < 1e-12);
        assert!((cents_error(880.0, 440.0) - 1200.0).abs() < 1e-9);
        assert!((cents_error(220.0, 440.0) + 1200.0).abs() < 1e-9);
        // equal-tempered semitone, and 1 cent
        assert!((cents_error(440.0 * libm::pow(2.0, 1.0 / 12.0), 440.0) - 100.0).abs() < 1e-9);
        assert!((cents_error(440.0 * libm::pow(2.0, 1.0 / 1200.0), 440.0) - 1.0).abs() < 1e-9);
        assert!(cents_error(0.0, 440.0).is_nan());
        assert!(cents_error(440.0, f64::NAN).is_nan());
    }

    #[test]
    fn t60_of_a_synthetic_exponential_decay() {
        let rate = 48_000.0;
        for t60 in [0.2, 1.0, 4.5] {
            let tau = t60 / (60.0 / (20.0 * core::f64::consts::LOG10_E)); // amplitude e-folding time
            let n = (rate * t60 * 0.8) as usize;
            let env: Vec<f64> = (0..n).map(|i| libm::exp(-(i as f64) / rate / tau)).collect();
            let got = t60_from_envelope(&env, rate, -50.0).unwrap();
            assert!((got - t60).abs() / t60 < 1e-6, "{got} vs {t60}");
        }
    }

    #[test]
    fn t60_rejects_nonsense() {
        assert_eq!(t60_from_envelope(&[], 48_000.0, -50.0), None);
        assert_eq!(t60_from_envelope(&[0.0, 0.0, 0.0], 48_000.0, -50.0), None);
        assert_eq!(t60_from_envelope(&[1.0, 1.0, 1.0, 1.0], 48_000.0, -50.0), None, "no decay");
        assert_eq!(t60_from_envelope(&[1.0, 0.5], 48_000.0, -50.0), None, "too few points");
    }
}
