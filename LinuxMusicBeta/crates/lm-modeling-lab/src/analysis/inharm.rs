//! f0 and inharmonicity estimation (6.2): YIN for the initial period, then a sequential partial search with a
//! weighted least-squares fit of `f_n = n f0 sqrt(1 + B n^2)`, i.e. `(f_n / n)^2 = f0^2 + f0^2 B n^2` (linear in `n^2`),
//! refitting after each partial so the prediction for the next one is tight.

use super::partials::PeakFinder;

/// YIN fundamental estimate (de Cheveigne and Kawahara 2002): difference function, cumulative mean normalisation,
/// absolute threshold, parabolic interpolation. Returns the median over frames of `frame` samples (hop `frame / 2`).
pub fn estimate_f0_yin(x: &[f64], rate: f64, fmin: f64, fmax: f64) -> Option<f64> {
    let tau_max = (rate / fmin) as usize + 1;
    let tau_min = ((rate / fmax) as usize).max(2);
    let w = 2 * tau_max;
    if x.len() < w + tau_max + 2 {
        return None;
    }
    let mut est = vec![];
    let mut start = 0;
    while start + w + tau_max <= x.len() {
        let seg = &x[start..start + w + tau_max];
        let mut d = vec![0.0; tau_max + 1];
        for tau in 1..=tau_max {
            let mut s = 0.0;
            for i in 0..w {
                let e = seg[i] - seg[i + tau];
                s += e * e;
            }
            d[tau] = s;
        }
        let mut cm = vec![1.0; tau_max + 1];
        let mut run = 0.0;
        for tau in 1..=tau_max {
            run += d[tau];
            cm[tau] = if run > 0.0 { d[tau] * tau as f64 / run } else { 1.0 };
        }
        let mut pick = None;
        let mut tau = tau_min;
        while tau < tau_max {
            if cm[tau] < 0.15 {
                while tau + 1 < tau_max && cm[tau + 1] < cm[tau] {
                    tau += 1;
                }
                pick = Some(tau);
                break;
            }
            tau += 1;
        }
        if pick.is_none() {
            // fall back on the global minimum
            let (t, v) =
                (tau_min..tau_max).map(|t| (t, cm[t])).fold((0, f64::MAX), |a, b| if b.1 < a.1 { b } else { a });
            if v < 0.4 {
                pick = Some(t);
            }
        }
        if let Some(t) = pick {
            let (a, b, c) = (cm[t - 1], cm[t], cm[t + 1]);
            let den = a - 2.0 * b + c;
            let delta = if den.abs() < 1e-12 { 0.0 } else { 0.5 * (a - c) / den };
            est.push(rate / (t as f64 + delta));
        }
        start += w / 2;
    }
    if est.is_empty() {
        return None;
    }
    est.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(est[est.len() / 2])
}

/// Options of the partial search.
#[derive(Clone, Copy, Debug)]
pub struct InharmOptions {
    pub max_partials: usize,
    /// Search half-width as a fraction of `f0` around the prediction (grows slightly with the order).
    pub search_frac: f64,
    /// Minimum prominence (peak over median magnitude of the search range) to accept a partial.
    pub min_prominence: f64,
    /// Stop after this many consecutive misses.
    pub max_misses: usize,
}

impl Default for InharmOptions {
    fn default() -> Self {
        Self { max_partials: 40, search_frac: 0.3, min_prominence: 8.0, max_misses: 3 }
    }
}

#[derive(Clone, Debug)]
pub struct InharmFit {
    pub f0: f64,
    pub b: f64,
    /// One standard error of `B` from the regression.
    pub b_sigma: f64,
    /// `(order n, frequency Hz, amplitude)` of the accepted partials.
    pub partials: Vec<(usize, f64, f64)>,
    /// RMS deviation of the partials from the fitted law, in cents.
    pub rms_cents: f64,
}

fn fit_law(p: &[(usize, f64, f64)]) -> Option<(f64, f64, f64)> {
    if p.len() < 2 {
        return None;
    }
    // y = alpha + beta n^2, weights n^2
    let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(n, f, _) in p {
        let n = n as f64;
        let (w, x, y) = (n * n, n * n, (f / n) * (f / n));
        sw += w;
        sx += w * x;
        sy += w * y;
        sxx += w * x * x;
        sxy += w * x * y;
    }
    let den = sw * sxx - sx * sx;
    if den.abs() < 1e-300 {
        return None;
    }
    let beta = (sw * sxy - sx * sy) / den;
    let alpha = (sy - beta * sx) / sw;
    if alpha <= 0.0 {
        return None;
    }
    // standard error of beta (weighted regression with residual variance)
    let mut rss = 0.0;
    for &(n, f, _) in p {
        let n = n as f64;
        let r = (f / n) * (f / n) - alpha - beta * n * n;
        rss += n * n * r * r;
    }
    let dof = (p.len() as f64 - 2.0).max(1.0);
    let var_beta = rss / dof * sw / den;
    let b = beta / alpha;
    let b_sigma = libm::sqrt(var_beta.max(0.0)) / alpha;
    Some((libm::sqrt(alpha), b, b_sigma))
}

/// Estimates `f0` and `B` of a (decaying) string note by searching the partials of `x`. `f0_guess` within about 3 %
/// (use [`estimate_f0_yin`]). Returns `None` if fewer than 4 partials are found.
pub fn estimate_inharmonicity(x: &[f64], rate: f64, f0_guess: f64, opt: InharmOptions) -> Option<InharmFit> {
    let finder = PeakFinder::new(x, rate);
    let mut found: Vec<(usize, f64, f64)> = vec![];
    let (mut f0, mut b) = (f0_guess, 0.0f64);
    let mut misses = 0;
    for n in 1..=opt.max_partials {
        let pred = n as f64 * f0 * libm::sqrt(1.0 + b.max(0.0) * (n * n) as f64);
        if pred > 0.45 * rate {
            break;
        }
        let hw = (opt.search_frac * f0).min(0.45 * f0).max(0.5);
        // early orders have a looser prediction (f0 uncertain); later ones are pinned by the fit
        let hw = if found.len() < 3 { hw.max(0.03 * pred) } else { hw };
        match finder.find(pred, hw) {
            Some(p) if p.prominence >= opt.min_prominence => {
                found.push((n, p.freq, p.amp));
                misses = 0;
                if let Some((nf0, nb, _)) = fit_law(&found) {
                    f0 = nf0;
                    b = nb;
                }
            }
            _ => {
                misses += 1;
                if misses >= opt.max_misses {
                    break;
                }
            }
        }
    }
    if found.len() < 4 {
        return None;
    }
    // drop outliers (> 5 sigma of the robust spread), refit
    for _ in 0..2 {
        let (f0c, bc, _) = fit_law(&found)?;
        let res: Vec<f64> = found
            .iter()
            .map(|&(n, f, _)| 1200.0 * libm::log2(f / (n as f64 * f0c * libm::sqrt(1.0 + bc * (n * n) as f64))))
            .collect();
        let mut abs: Vec<f64> = res.iter().map(|r| r.abs()).collect();
        abs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mad = abs[abs.len() / 2].max(0.05);
        let keep: Vec<(usize, f64, f64)> =
            found.iter().zip(&res).filter(|(_, r)| r.abs() < 8.0 * mad + 2.0).map(|(p, _)| *p).collect();
        if keep.len() == found.len() || keep.len() < 4 {
            break;
        }
        found = keep;
    }
    let (f0, b, b_sigma) = fit_law(&found)?;
    let rms = libm::sqrt(
        found
            .iter()
            .map(|&(n, f, _)| (1200.0 * libm::log2(f / (n as f64 * f0 * libm::sqrt(1.0 + b * (n * n) as f64)))).powi(2))
            .sum::<f64>()
            / found.len() as f64,
    );
    Some(InharmFit { f0, b, b_sigma, partials: found, rms_cents: rms })
}

/// Fits `ln B = c0 + c1 * midi` over `(midi note, B)` pairs (the usual form of the `B(note)` curve of strings):
/// returns `(c0, c1)`; pairs with `B <= 0` are ignored.
pub fn fit_b_curve(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    let p: Vec<(f64, f64)> = points.iter().filter(|q| q.1 > 0.0).map(|q| (q.0, libm::log(q.1))).collect();
    if p.len() < 2 {
        return None;
    }
    let n = p.len() as f64;
    let (sx, sy): (f64, f64) = p.iter().fold((0.0, 0.0), |a, q| (a.0 + q.0, a.1 + q.1));
    let sxx: f64 = p.iter().map(|q| q.0 * q.0).sum();
    let sxy: f64 = p.iter().map(|q| q.0 * q.1).sum();
    let den = n * sxx - sx * sx;
    if den.abs() < 1e-12 {
        return None;
    }
    let c1 = (n * sxy - sx * sy) / den;
    Some(((sy - c1 * sx) / n, c1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn synth(rate: f64, f0: f64, b: f64, nparts: usize, secs: f64) -> Vec<f64> {
        (0..(rate * secs) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                (1..=nparts)
                    .map(|n| {
                        let nf = n as f64;
                        let f = nf * f0 * libm::sqrt(1.0 + b * nf * nf);
                        libm::exp(-(0.8 + 0.15 * nf) * t) * libm::sin(2.0 * PI * f * t + nf) / nf
                    })
                    .sum()
            })
            .collect()
    }

    #[test]
    fn recovers_f0_and_b_from_a_synthetic_note() {
        for (f0, b) in [(41.2, 6e-5), (98.0, 3e-4), (220.0, 1.2e-3)] {
            let x = synth(44_100.0, f0, b, 25, 3.0);
            let g = estimate_f0_yin(&x, 44_100.0, 30.0, 500.0).unwrap();
            assert!((g - f0).abs() / f0 < 0.01, "yin {g} vs {f0}");
            let fit = estimate_inharmonicity(&x, 44_100.0, g, InharmOptions::default()).unwrap();
            assert!((fit.f0 - f0).abs() / f0 < 2e-4, "f0 {} vs {f0}", fit.f0);
            assert!((fit.b - b).abs() / b < 0.03, "B {} vs {b} (sigma {})", fit.b, fit.b_sigma);
            assert!(
                fit.rms_cents < 0.5 && fit.partials.len() >= 15,
                "{} cents, {} partials",
                fit.rms_cents,
                fit.partials.len()
            );
        }
    }

    #[test]
    fn ideal_string_gives_b_near_zero() {
        let x = synth(44_100.0, 110.0, 0.0, 20, 2.0);
        let fit = estimate_inharmonicity(&x, 44_100.0, 110.5, InharmOptions::default()).unwrap();
        assert!(fit.b.abs() < 5e-6, "{}", fit.b);
    }

    #[test]
    fn b_curve_fit() {
        let pts: Vec<(f64, f64)> =
            (28..60).step_by(4).map(|m| (m as f64, 1e-5 * libm::exp(0.1 * (m as f64 - 28.0)))).collect();
        let (c0, c1) = fit_b_curve(&pts).unwrap();
        assert!((c1 - 0.1).abs() < 1e-9 && (c0 - (libm::log(1e-5) - 2.8)).abs() < 1e-9);
    }
}
