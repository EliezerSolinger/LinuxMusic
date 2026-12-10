//! T60 per partial (6.2): the sliding single-bin envelope of the partial, its power smoothed (an exponential stays an
//! exponential under a moving average, so the decay is unbiased), a weighted log-linear regression on the decay segment,
//! and a double-exponential fit compared by AIC for strings with two polarisations (beating). Plus the Schroeder
//! backward integration for impulse responses.

use super::partials::sliding_envelope;

const LN10: f64 = core::f64::consts::LN_10;

/// Analysis options.
#[derive(Clone, Copy, Debug)]
pub struct T60Options {
    /// Frequency resolution of the envelope: Hann window length `2 / resolution_hz` seconds (null at `resolution_hz`).
    /// Neighbouring partials must be further apart than this.
    pub resolution_hz: f64,
    /// Power smoothing span in seconds (at least one window).
    pub smooth_s: f64,
    /// Dynamic range of the decay segment below its peak (dB).
    pub dynamic_range_db: f64,
}

impl Default for T60Options {
    fn default() -> Self {
        Self { resolution_hz: 10.0, smooth_s: 0.0, dynamic_range_db: 50.0 }
    }
}

/// A two-exponential (double decay) description of the power envelope.
#[derive(Clone, Copy, Debug)]
pub struct DoubleDecay {
    pub t60_fast: f64,
    pub t60_slow: f64,
    /// Fraction of the initial power carried by the fast component.
    pub fast_fraction: f64,
}

#[derive(Clone, Debug)]
pub struct T60Report {
    /// T60 (seconds) of the single exponential fit.
    pub t60: f64,
    /// RMS of the residual in dB (single fit).
    pub rmse_db: f64,
    pub points: usize,
    /// The double decay when AIC prefers it clearly (difference > 10, components >= 5 %, time constants >= 1.3x apart).
    pub double: Option<DoubleDecay>,
    pub aic_single: f64,
    pub aic_double: f64,
    /// Peak amplitude of the partial (linear).
    pub peak_amp: f64,
    /// How far the (smoothed) power fell over the segment the fit used, in dB. A T60 extrapolated from a small drop
    /// (say under 10 dB) is only as good as the line through noise: callers should check it.
    pub drop_db: f64,
    /// The decay segment was cut where the power fell more than 6 dB under the fitted line (a muted note).
    pub truncated: bool,
}

/// T60 of the partial at `freq_hz` with the default options and `resolution_hz`.
pub fn partial_t60(x: &[f64], rate: f64, freq_hz: f64, resolution_hz: f64) -> Option<T60Report> {
    partial_t60_with(x, rate, freq_hz, T60Options { resolution_hz, ..Default::default() })
}

pub fn partial_t60_with(x: &[f64], rate: f64, freq_hz: f64, opt: T60Options) -> Option<T60Report> {
    let window = ((2.0 * rate / opt.resolution_hz) as usize).max(64) & !1usize;
    let hop = (window / 8).max(1);
    let env = sliding_envelope(x, rate, freq_hz, window, hop);
    if env.len() < 12 {
        return None;
    }
    let hop_s = hop as f64 / rate;
    let span = (((opt.smooth_s.max(window as f64 / rate)) / hop_s).round() as usize).max(1).min(env.len() / 2);
    let pow: Vec<f64> = env.iter().map(|(_, c)| c.norm_sqr()).collect();
    // centred moving average of the power over `span` frames (valid positions only)
    let m = pow.len() - span + 1;
    let sm: Vec<f64> = (0..m).map(|i| pow[i..i + span].iter().sum::<f64>() / span as f64).collect();
    let times: Vec<f64> = (0..m).map(|i| env[i].0 + 0.5 * (span - 1) as f64 * hop_s).collect();
    let (pk, &pmax) = sm.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
    if pmax <= 0.0 {
        return None;
    }
    // noise floor from the last tenth of the record
    let tail = &sm[m - (m / 10).max(2)..];
    let noise = tail.iter().cloned().fold(f64::MAX, f64::min);
    let floor = (pmax * libm::pow(10.0, -opt.dynamic_range_db / 10.0)).max(10.0 * noise);
    let mut end = pk;
    while end + 1 < m && sm[end + 1] > floor {
        end += 1;
    }
    if end - pk < 6 {
        return None;
    }
    let mut ts: Vec<f64> = times[pk..=end].iter().map(|t| t - times[pk]).collect();
    let mut ps: Vec<f64> = sm[pk..=end].to_vec();
    // weighted (by power) least squares of ln P = a + b t
    let wls = |ts: &[f64], ps: &[f64]| -> Option<(f64, f64)> {
        let (mut sw, mut swx, mut swy, mut swxx, mut swxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (&t, &p) in ts.iter().zip(ps) {
            let (w, y) = (p, libm::log(p));
            sw += w;
            swx += w * t;
            swy += w * y;
            swxx += w * t * t;
            swxy += w * t * y;
        }
        let den = sw * swxx - swx * swx;
        if den.abs() < 1e-300 {
            return None;
        }
        let b = (sw * swxy - swx * swy) / den;
        Some(((swy - b * swx) / sw, b))
    };
    let (mut a, mut b) = wls(&ts, &ps)?;
    // a note that is muted (or otherwise stops decaying exponentially) falls away from the line: cut the segment at
    // the first point more than 6 dB under the fit and refit, up to three times
    let mut truncated = false;
    for _ in 0..3 {
        let knee = (4..ts.len()).find(|&i| libm::log(ps[i]) < a + b * ts[i] - 1.3816);
        match knee {
            Some(k) if k >= 12 => {
                ts.truncate(k);
                ps.truncate(k);
                truncated = true;
                match wls(&ts, &ps) {
                    Some((na, nb)) => (a, b) = (na, nb),
                    None => break,
                }
            }
            _ => break,
        }
    }
    let ps: &[f64] = &ps;
    if b >= 0.0 {
        return None;
    }
    let sigma = -b / 2.0; // amplitude decay rate
    let t60 = 3.0 * LN10 / sigma;
    let rss1: f64 = ts.iter().zip(ps).map(|(&t, &p)| (libm::log(p) - (a + b * t)).powi(2)).sum();
    let n = ts.len() as f64;
    let rmse_db = libm::sqrt(rss1 / n) * 10.0 / LN10;
    let aic1 = n * libm::log((rss1 / n).max(1e-300)) + 2.0 * 2.0;

    // double exponential: P = A1 exp(-t/tau1) + A2 exp(-t/tau2), grid + refinement, relative-error LS
    let tau_s = 1.0 / (2.0 * sigma);
    let mut best = (f64::MAX, 0.0, 0.0, 0.0, 0.0); // rel rss, tau1, tau2, A1, A2
    let (mut lo, mut hi) = (tau_s / 8.0, tau_s * 8.0);
    for round in 0..4 {
        let g = if round == 0 { 40 } else { 14 };
        let (llo, lhi) = (libm::log(lo), libm::log(hi));
        let tau_at = |i: usize| libm::exp(llo + (lhi - llo) * i as f64 / (g - 1) as f64);
        for i in 0..g {
            for j in i + 1..g {
                let (t1, t2) = (tau_at(i), tau_at(j));
                let (mut s11, mut s12, mut s22, mut r1, mut r2) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for (&t, &p) in ts.iter().zip(ps) {
                    let (e1, e2) = (libm::exp(-t / t1) / p, libm::exp(-t / t2) / p);
                    s11 += e1 * e1;
                    s12 += e1 * e2;
                    s22 += e2 * e2;
                    r1 += e1;
                    r2 += e2;
                }
                let d = s11 * s22 - s12 * s12;
                if d.abs() < 1e-300 {
                    continue;
                }
                let (a1, a2) = ((r1 * s22 - r2 * s12) / d, (s11 * r2 - s12 * r1) / d);
                if a1 < 0.0 || a2 < 0.0 {
                    continue;
                }
                let rss: f64 = ts
                    .iter()
                    .zip(ps)
                    .map(|(&t, &p)| {
                        let m = a1 * libm::exp(-t / t1) + a2 * libm::exp(-t / t2);
                        (libm::log(p) - libm::log(m.max(1e-300))).powi(2)
                    })
                    .sum();
                if rss < best.0 {
                    best = (rss, t1, t2, a1, a2);
                }
            }
        }
        if best.0 == f64::MAX {
            break;
        }
        let w = (hi / lo).powf(0.35);
        lo = (best.1.min(best.2) / w).max(1e-6);
        hi = best.1.max(best.2) * w;
    }
    let aic2 = if best.0 < f64::MAX { n * libm::log((best.0 / n).max(1e-300)) + 2.0 * 4.0 } else { f64::MAX };
    let mut double = None;
    if best.0 < f64::MAX {
        let (t1, t2, a1, a2) = (best.1, best.2, best.3, best.4);
        let frac_fast = a1 / (a1 + a2);
        if aic2 < aic1 - 10.0 && frac_fast > 0.05 && frac_fast < 0.95 && t2 / t1 >= 1.3 {
            double =
                Some(DoubleDecay { t60_fast: 6.0 * LN10 * t1, t60_slow: 6.0 * LN10 * t2, fast_fraction: frac_fast });
        }
    }
    Some(T60Report {
        t60,
        rmse_db,
        points: ts.len(),
        double,
        aic_single: aic1,
        aic_double: aic2,
        peak_amp: libm::sqrt(pmax),
        drop_db: 10.0 * libm::log10(ps[0] / ps[ps.len() - 1].max(1e-300)),
        truncated,
    })
}

/// The Schroeder backward-integrated energy decay curve in dB (0 dB at the start) of an impulse response.
pub fn schroeder_curve_db(ir: &[f64]) -> Vec<f64> {
    let mut acc = 0.0;
    let mut e = vec![0.0; ir.len()];
    for i in (0..ir.len()).rev() {
        acc += ir[i] * ir[i];
        e[i] = acc;
    }
    let tot = e.first().copied().unwrap_or(0.0).max(1e-300);
    e.iter().map(|v| 10.0 * libm::log10((v / tot).max(1e-300))).collect()
}

/// T60 of an impulse response from the Schroeder curve: a line fitted between `from_db` and `to_db` (e.g. -5 and -35),
/// extrapolated to -60 dB. `None` if the curve does not reach `to_db` or the slope is not negative.
pub fn t60_schroeder(ir: &[f64], rate: f64, from_db: f64, to_db: f64) -> Option<f64> {
    let c = schroeder_curve_db(ir);
    let i0 = c.iter().position(|&v| v <= from_db)?;
    let i1 = c.iter().position(|&v| v <= to_db)?;
    if i1 <= i0 + 2 {
        return None;
    }
    let n = (i1 - i0 + 1) as f64;
    let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    for i in i0..=i1 {
        let x = i as f64 / rate;
        sx += x;
        sy += c[i];
        sxx += x * x;
        sxy += x * c[i];
    }
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    if slope >= 0.0 { None } else { Some(-60.0 / slope) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn decaying(rate: f64, f: f64, t60: f64, secs: f64) -> Vec<f64> {
        let s = 3.0 * LN10 / t60;
        (0..(rate * secs) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                libm::exp(-s * t) * libm::sin(2.0 * PI * f * t + 0.7)
            })
            .collect()
    }

    #[test]
    fn single_exponential_t60_is_recovered() {
        for (f, t60) in [(110.0, 2.0), (440.0, 0.8), (880.0, 4.0)] {
            let x = decaying(32_000.0, f, t60, 4.0);
            let r = partial_t60(&x, 32_000.0, f, 20.0).unwrap();
            assert!((r.t60 - t60).abs() / t60 < 0.01, "f={f}: {} vs {t60}", r.t60);
            assert!(r.double.is_none(), "false double decay: {:?}", r.double);
        }
    }

    #[test]
    fn works_in_noise() {
        let mut seed = 12345u64;
        let mut noise = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2e-3
        };
        let x: Vec<f64> = decaying(32_000.0, 220.0, 1.5, 4.0).into_iter().map(|v| v + noise()).collect();
        let r = partial_t60(&x, 32_000.0, 220.0, 20.0).unwrap();
        assert!((r.t60 - 1.5).abs() / 1.5 < 0.05, "{}", r.t60);
    }

    #[test]
    fn double_decay_is_detected_and_measured() {
        // two polarisations: a fast and a slow decay at slightly different frequencies (beating)
        let rate = 32_000.0;
        let a = decaying(rate, 200.0, 2.0, 10.0);
        let b = decaying(rate, 204.0, 8.0, 10.0);
        let x: Vec<f64> = a.iter().zip(&b).map(|(p, q)| p + 0.6 * q).collect();
        let o = T60Options { resolution_hz: 20.0, smooth_s: 0.25, dynamic_range_db: 55.0 };
        let r = partial_t60_with(&x, rate, 202.0, o).unwrap();
        let d = r.double.expect("a double decay");
        assert!((d.t60_fast - 2.0).abs() < 0.5 && (d.t60_slow - 8.0).abs() < 2.0, "{d:?}");
    }

    #[test]
    fn schroeder_matches_an_exponential_ir() {
        let rate = 16_000.0;
        let t60 = 0.9;
        let s = 3.0 * LN10 / t60;
        let mut seed = 99u64;
        let ir: Vec<f64> = (0..(rate * 2.5) as usize)
            .map(|i| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let n = (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
                n * libm::exp(-s * i as f64 / rate)
            })
            .collect();
        let got = t60_schroeder(&ir, rate, -5.0, -35.0).unwrap();
        assert!((got - t60).abs() / t60 < 0.05, "{got}");
    }
}
