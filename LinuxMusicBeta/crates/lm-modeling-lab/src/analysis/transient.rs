//! Transient extraction (6.2, 4.15): attack onset detection, a sustain model (a sum of exponentially decaying
//! sinusoids fitted jointly by linear least squares on the sustain part of the note and extrapolated backward), and the
//! transient = the recorded attack minus the modelled sustain.

use core::f64::consts::PI;

/// Onset: the 20 ms sliding RMS envelope (hop 1 ms; long enough to be a true envelope for bass notes) first exceeds
/// `rel` (e.g. 0.02) of its maximum; the onset is then refined to the first sample inside that window whose magnitude
/// exceeds 10 % of the window's peak. Returns `(onset sample, sample of the envelope maximum)`.
pub fn detect_onset(x: &[f64], rate: f64, rel: f64) -> Option<(usize, usize)> {
    let win = ((rate * 0.020) as usize).max(8);
    let hop = ((rate * 0.001) as usize).max(1);
    if x.len() < 4 * win {
        return None;
    }
    let n = (x.len() - win) / hop;
    // running sum of squares
    let mut cs = vec![0.0; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        cs[i + 1] = cs[i] + v * v;
    }
    let env: Vec<f64> = (0..n).map(|i| libm::sqrt(((cs[i * hop + win] - cs[i * hop]) / win as f64).max(0.0))).collect();
    let (imax, &vmax) = env.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
    if vmax <= 0.0 {
        return None;
    }
    let ion = env.iter().position(|&v| v >= rel * vmax)?;
    let (s0, s1) = (ion * hop, ion * hop + win);
    let local = x[s0..s1].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let onset = (s0..s1).find(|&i| x[i].abs() >= 0.1 * local).unwrap_or(s0);
    Some((onset, imax * hop + win / 2))
}

/// One decaying sinusoid `exp(-sigma t) (a cos(2 pi f t) + b sin(2 pi f t))` with `t` in seconds from sample 0.
#[derive(Clone, Copy, Debug)]
pub struct SustainPartial {
    pub freq: f64,
    pub sigma: f64,
    pub a: f64,
    pub b: f64,
}

#[derive(Clone, Debug)]
pub struct SustainModel {
    pub rate: f64,
    pub partials: Vec<SustainPartial>,
}

impl SustainModel {
    /// The model at sample `i` (time `i / rate` from the start of the recording).
    pub fn at(&self, i: usize) -> f64 {
        let t = i as f64 / self.rate;
        self.partials
            .iter()
            .map(|p| {
                let w = 2.0 * PI * p.freq * t;
                libm::exp(-p.sigma * t) * (p.a * libm::cos(w) + p.b * libm::sin(w))
            })
            .sum()
    }

    /// Renders samples `from..to`.
    pub fn render(&self, from: usize, to: usize) -> Vec<f64> {
        (from..to).map(|i| self.at(i)).collect()
    }
}

/// Solves `G c = r` for a symmetric positive-definite `G` (Cholesky with a small ridge); `None` if not SPD.
fn solve_spd(g: &mut [Vec<f64>], r: &[f64]) -> Option<Vec<f64>> {
    let n = r.len();
    for i in 0..n {
        for j in 0..=i {
            let mut s = g[i][j];
            for k in 0..j {
                s -= g[i][k] * g[j][k];
            }
            if i == j {
                if s <= 0.0 {
                    return None;
                }
                g[i][i] = libm::sqrt(s);
            } else {
                g[i][j] = s / g[j][j];
            }
        }
    }
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut s = r[i];
        for k in 0..i {
            s -= g[i][k] * y[k];
        }
        y[i] = s / g[i][i];
    }
    let mut c = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= g[k][i] * c[k];
        }
        c[i] = s / g[i][i];
    }
    Some(c)
}

/// Fits the amplitudes and phases of partials at `freqs` with decay rates `sigmas` (1/s, amplitude) jointly on samples
/// `[from, to)` of `x`. The frequencies and decays are given (from the partial analysis), the linear amplitudes are
/// solved by least squares, so close partials are separated properly.
pub fn fit_sustain(
    x: &[f64],
    rate: f64,
    freqs: &[f64],
    sigmas: &[f64],
    from: usize,
    to: usize,
) -> Option<SustainModel> {
    assert_eq!(freqs.len(), sigmas.len());
    let p = freqs.len();
    let to = to.min(x.len());
    if from + 16 >= to || p == 0 {
        return None;
    }
    let m = 2 * p;
    let mut g = vec![vec![0.0; m]; m];
    let mut r = vec![0.0; m];
    let mut phi = vec![0.0; m];
    for i in from..to {
        let t = i as f64 / rate;
        for (k, (&f, &s)) in freqs.iter().zip(sigmas).enumerate() {
            let e = libm::exp(-s * (t - from as f64 / rate)); // reference decay at `from` for conditioning
            let w = 2.0 * PI * f * t;
            phi[2 * k] = e * libm::cos(w);
            phi[2 * k + 1] = e * libm::sin(w);
        }
        for a in 0..m {
            r[a] += phi[a] * x[i];
            for b in 0..=a {
                g[a][b] += phi[a] * phi[b];
            }
        }
    }
    let scale = (0..m).map(|a| g[a][a]).fold(0.0, f64::max).max(1e-300);
    for a in 0..m {
        g[a][a] += 1e-12 * scale;
        for b in 0..a {
            let v = g[a][b];
            g[b][a] = v;
        }
    }
    let c = solve_spd(&mut g, &r)?;
    // undo the reference-decay scaling: model amplitudes are relative to t = 0
    let partials = (0..p)
        .map(|k| {
            let boost = libm::exp(sigmas[k] * from as f64 / rate);
            SustainPartial { freq: freqs[k], sigma: sigmas[k], a: c[2 * k] * boost, b: c[2 * k + 1] * boost }
        })
        .collect();
    Some(SustainModel { rate, partials })
}

/// The transient: samples `onset..onset + len` of `x` minus the sustain model extrapolated back.
pub fn extract_transient(x: &[f64], model: &SustainModel, onset: usize, len: usize) -> Vec<f64> {
    let end = (onset + len).min(x.len());
    (onset..end).map(|i| x[i] - model.at(i)).collect()
}

/// A convenience pipeline for a plucked / struck string note: finds the onset, measures `f0` and `B` (YIN then the
/// partial search), a T60 per partial, fits the sustain model from `sustain_from_s` after the onset to the end, and
/// returns `(model, onset sample, transient of `transient_s` seconds)`.
pub fn separate_note(
    x: &[f64],
    rate: f64,
    f0_min: f64,
    f0_max: f64,
    sustain_from_s: f64,
    transient_s: f64,
) -> Option<(SustainModel, usize, Vec<f64>)> {
    use super::inharm::{InharmOptions, estimate_f0_yin, estimate_inharmonicity};
    use super::t60::partial_t60;
    let (onset, peak) = detect_onset(x, rate, 0.02)?;
    let from = onset + (sustain_from_s * rate) as usize;
    let tail = &x[peak.max(onset)..];
    let f0g = estimate_f0_yin(tail, rate, f0_min, f0_max)?;
    let fit = estimate_inharmonicity(tail, rate, f0g, InharmOptions::default())?;
    let mut freqs = vec![];
    let mut sigmas = vec![];
    for &(n, f, _) in &fit.partials {
        let res = (0.4 * fit.f0).clamp(3.0, 20.0);
        let sigma = match partial_t60(&x[from.min(x.len() - 1)..], rate, f, res) {
            Some(r) => 3.0 * core::f64::consts::LN_10 / r.t60,
            None => {
                let _ = n;
                continue;
            }
        };
        freqs.push(f);
        sigmas.push(sigma);
    }
    let model = fit_sustain(x, rate, &freqs, &sigmas, from, x.len())?;
    let tr = extract_transient(x, &model, onset, (transient_s * rate) as usize);
    Some((model, onset, tr))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 22_050.0;

    fn note_with_transient() -> (Vec<f64>, Vec<f64>, usize) {
        let onset = 2205; // 100 ms of silence first
        let n = (RATE * 2.5) as usize;
        let mut seed = 21u64;
        let mut x = vec![0.0; n];
        let mut burst = vec![0.0; n];
        for i in onset..n {
            let t = (i - onset) as f64 / RATE;
            let mut s = 0.0;
            for k in 1..=8 {
                let kf = k as f64;
                let f = kf * 147.0 * libm::sqrt(1.0 + 2e-4 * kf * kf);
                s += libm::exp(-(1.0 + 0.7 * kf) * t) * libm::sin(2.0 * PI * f * t + 0.4 * kf) / kf;
            }
            x[i] = s;
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let nz = (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            let b = 0.6 * nz * libm::exp(-t / 0.006);
            burst[i] = b;
            x[i] += b;
        }
        (x, burst, onset)
    }

    #[test]
    fn onset_detection() {
        let (x, _, onset) = note_with_transient();
        let (o, p) = detect_onset(&x, RATE, 0.02).unwrap();
        assert!((o as i64 - onset as i64).abs() < 100, "{o} vs {onset}");
        assert!(p >= o);
    }

    #[test]
    fn sustain_fit_is_exact_on_a_clean_decaying_sum() {
        let n = (RATE * 1.0) as usize;
        let x: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 / RATE;
                libm::exp(-2.0 * t)
                    * (0.7 * libm::cos(2.0 * PI * 300.0 * t + 0.2) + 0.2 * libm::cos(2.0 * PI * 305.0 * t + 1.0))
            })
            .collect();
        let m = fit_sustain(&x, RATE, &[300.0, 305.0], &[2.0, 2.0], 1000, n).unwrap();
        // close partials are separated and the extrapolation back to sample 0 is exact
        for i in [0usize, 100, 500, 900] {
            assert!((m.at(i) - x[i]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn transient_is_what_the_sustain_model_does_not_explain() {
        let (x, burst, onset) = note_with_transient();
        let (model, o, tr) = separate_note(&x, RATE, 60.0, 400.0, 0.08, 0.04).unwrap();
        assert!((o as i64 - onset as i64).abs() < 100);
        // the extracted transient matches the injected burst (compare over the same samples)
        // (the detector fires a few samples before the true onset; before it the recording is silent, not "sustain")
        let skip = onset - o;
        let b: Vec<f64> = burst[onset..o + tr.len()].to_vec();
        let err: f64 = tr[skip..].iter().zip(&b).map(|(a, c)| (a - c).powi(2)).sum();
        let en: f64 = b.iter().map(|v| v * v).sum();
        assert!(err / en < 0.02, "burst error {}", err / en);
        // and after the burst the residual is tiny
        let tail_start = o + (0.05 * RATE) as usize;
        let resid: f64 =
            (tail_start..x.len()).map(|i| (x[i] - model.at(i)).powi(2)).sum::<f64>() / (x.len() - tail_start) as f64;
        assert!(libm::sqrt(resid) < 1e-3, "{}", libm::sqrt(resid));
    }
}
