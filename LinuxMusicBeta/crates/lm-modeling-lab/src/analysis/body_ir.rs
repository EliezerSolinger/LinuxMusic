//! Body impulse response (6.2, 4.11): deconvolution of a recording by a known excitation (a regularised inverse in the
//! frequency domain, Tikhonov), the minimum-phase part of an IR (homomorphic / cepstral) with its excess delay, and a
//! modal extraction (spectral peaks of the IR with their T60s).

use super::fft::{Cx, fft_in_place, fft_real_padded, ifft_real, next_pow2};
use super::partials::stft_peaks;
use super::t60::{T60Options, partial_t60};

/// `h` such that `recorded = excitation * h` (convolution), by `H = Y X* / (|X|^2 + eps max|X|^2)` with relative
/// regularisation `eps_rel` (e.g. `1e-6`). `h` has the length of `recorded`.
pub fn deconvolve(recorded: &[f64], excitation: &[f64], eps_rel: f64) -> Vec<f64> {
    let n = next_pow2(recorded.len() + excitation.len());
    let y = fft_real_padded(recorded, n);
    let x = fft_real_padded(excitation, n);
    let max_x2 = x.iter().map(|c| c.norm_sqr()).fold(0.0, f64::max);
    let eps = eps_rel * max_x2;
    let h: Vec<Cx> = y.iter().zip(&x).map(|(yy, xx)| (*yy * xx.conj()).scale(1.0 / (xx.norm_sqr() + eps))).collect();
    let mut out = ifft_real(&h);
    out.truncate(recorded.len());
    out
}

/// Plain convolution (direct, for tests and the commuted method's checks); output length `a + b - 1`.
pub fn convolve(a: &[f64], b: &[f64]) -> Vec<f64> {
    let n = next_pow2(a.len() + b.len());
    let fa = fft_real_padded(a, n);
    let fb = fft_real_padded(b, n);
    let prod: Vec<Cx> = fa.iter().zip(&fb).map(|(p, q)| *p * *q).collect();
    let mut out = ifft_real(&prod);
    out.truncate(a.len() + b.len() - 1);
    out
}

/// The commuted-synthesis excitation: the recorded pluck divided by the string's own response
/// (`recorded = string_response * excitation`); same operation as [`deconvolve`], named for the use.
pub fn commuted_excitation(recorded: &[f64], string_response: &[f64], eps_rel: f64) -> Vec<f64> {
    deconvolve(recorded, string_response, eps_rel)
}

/// The minimum-phase impulse response with the same magnitude response as `ir` (homomorphic method: fold the real
/// cepstrum). `fft_len` is rounded up to a power of two at least `4 ir.len()` so the cepstral aliasing is small.
pub fn minimum_phase(ir: &[f64]) -> Vec<f64> {
    let n = next_pow2(4 * ir.len());
    let spec = fft_real_padded(ir, n);
    let mut logmag: Vec<Cx> = spec
        .iter()
        .map(|c| Cx::new(libm::log(c.abs().max(1e-12 * spec.iter().map(|d| d.abs()).fold(0.0, f64::max))), 0.0))
        .collect();
    fft_in_place(&mut logmag, true);
    // fold: c_min[0] = c[0], c_min[k] = 2 c[k] (0 < k < n/2), c_min[n/2] = c[n/2], rest 0
    for k in 1..n / 2 {
        logmag[k] = logmag[k].scale(2.0);
    }
    for v in logmag.iter_mut().skip(n / 2 + 1) {
        *v = Cx::ZERO;
    }
    fft_in_place(&mut logmag, false);
    let mut h: Vec<Cx> = logmag.iter().map(|c| Cx::cis(c.im).scale(libm::exp(c.re))).collect();
    fft_in_place(&mut h, true);
    h.iter().take(ir.len()).map(|c| c.re).collect()
}

/// The excess delay of an IR: index of the first sample whose magnitude exceeds `rel` of the peak.
pub fn onset_delay(ir: &[f64], rel: f64) -> usize {
    let peak = ir.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    ir.iter().position(|v| v.abs() >= rel * peak).unwrap_or(0)
}

/// One extracted mode of the body.
#[derive(Clone, Copy, Debug)]
pub struct Mode {
    pub freq: f64,
    pub amp: f64,
    /// T60 in seconds (`None` if it could not be measured).
    pub t60: Option<f64>,
}

/// Spectral peaks of an IR (strongest first, up to `max_modes`, within `min_db_below_max` of the strongest) with a
/// T60 per mode measured by the sliding envelope. This is a peak-picking modal extraction; for overlapping modes
/// a rational fit (vector fitting) is the next step (not done).
pub fn extract_modes(ir: &[f64], rate: f64, max_modes: usize, min_db_below_max: f64) -> Vec<Mode> {
    let mut peaks = stft_peaks(ir, rate, 4, min_db_below_max);
    peaks.sort_by(|a, b| b.amp.partial_cmp(&a.amp).unwrap());
    peaks.truncate(max_modes);
    let mut freqs: Vec<f64> = peaks.iter().map(|p| p.freq).collect();
    freqs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    peaks
        .iter()
        .map(|p| {
            let near = freqs
                .iter()
                .filter(|&&f| (f - p.freq).abs() > 1e-9)
                .map(|&f| (f - p.freq).abs())
                .fold(f64::MAX, f64::min);
            let res = (0.4 * near).clamp(2.0, 20.0);
            let t60 = partial_t60(ir, rate, p.freq, res).map(|r| r.t60);
            Mode { freq: p.freq, amp: p.amp, t60 }
        })
        .collect()
}

#[allow(dead_code)]
fn _opts() -> T60Options {
    T60Options::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn body(rate: f64) -> Vec<f64> {
        // a few damped modes
        let modes = [(95.0, 0.5, 0.35), (210.0, 0.3, 0.25), (350.0, 0.25, 0.15)];
        (0..(rate * 0.5) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                modes
                    .iter()
                    .map(|&(f, a, t60)| {
                        a * libm::exp(-3.0 * core::f64::consts::LN_10 / t60 * t) * libm::sin(2.0 * PI * f * t)
                    })
                    .sum()
            })
            .collect()
    }

    fn excitation(n: usize) -> Vec<f64> {
        // a short noise burst, fixed seed
        let mut seed = 7u64;
        (0..n)
            .map(|i| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let r = (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
                r * libm::exp(-(i as f64) / 40.0)
            })
            .collect()
    }

    #[test]
    fn deconvolution_recovers_the_body() {
        let rate = 8_000.0;
        let h = body(rate);
        let e = excitation(300);
        let y = convolve(&e, &h);
        let est = deconvolve(&y, &e, 1e-10);
        let err: f64 = est.iter().zip(&h).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
        let en: f64 = h.iter().map(|v| v * v).sum();
        assert!(err / en < 1e-6, "relative error {}", err / en);
    }

    #[test]
    fn deconvolution_with_noise_degrades_gracefully() {
        let rate = 8_000.0;
        let h = body(rate);
        let e = excitation(300);
        let mut y = convolve(&e, &h);
        let mut seed = 3u64;
        for v in y.iter_mut() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *v += ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 1e-4;
        }
        let est = deconvolve(&y, &e, 1e-4);
        let err: f64 = est.iter().zip(&h).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
        let en: f64 = h.iter().map(|v| v * v).sum();
        assert!(err / en < 0.05, "relative error {}", err / en);
    }

    #[test]
    fn minimum_phase_keeps_the_magnitude_and_moves_energy_early() {
        // a delayed, mixed-phase response: its minimum-phase version has the same magnitude and no delay
        let rate = 8_000.0;
        let mut h = vec![0.0; 40];
        h.extend(body(rate).iter().take(2000));
        let mp = minimum_phase(&h);
        let n = 8192;
        let a = fft_real_padded(&h, n);
        let b = fft_real_padded(&mp, n);
        let mut worst: f64 = 0.0;
        for k in 0..n / 2 {
            if a[k].abs() > 1e-3 * a.iter().map(|c| c.abs()).fold(0.0, f64::max) {
                worst = worst.max((libm::log10(a[k].abs()) - libm::log10(b[k].abs())).abs());
            }
        }
        assert!(worst < 0.02, "magnitude differs by {worst} decades");
        assert!(onset_delay(&mp, 0.05) < onset_delay(&h, 0.05));
        // a minimum-phase input comes back unchanged
        let h2: Vec<f64> = (0..400).map(|i| libm::exp(-(i as f64) / 30.0) * libm::cos(0.3 * i as f64)).collect();
        let mp2 = minimum_phase(&h2);
        let err: f64 = h2.iter().zip(&mp2).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
        let en: f64 = h2.iter().map(|v| v * v).sum();
        assert!(err / en < 1e-3, "{}", err / en);
    }

    #[test]
    fn modal_extraction_finds_the_modes_and_their_t60() {
        let rate = 8_000.0;
        let h = body(rate);
        let modes = extract_modes(&h, rate, 3, 30.0);
        assert_eq!(modes.len(), 3, "{modes:?}");
        for (f, t60) in [(95.0, 0.35), (210.0, 0.25), (350.0, 0.15)] {
            let m = modes
                .iter()
                .find(|m| (m.freq - f).abs() < 2.0)
                .unwrap_or_else(|| panic!("no mode near {f}: {modes:?}"));
            let got = m.t60.unwrap();
            assert!((got - t60).abs() / t60 < 0.15, "{f}: {got} vs {t60}");
        }
    }
}
