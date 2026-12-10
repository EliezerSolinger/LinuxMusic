//! Dispersion allpass cascade designed for a target inharmonicity `B` (docs 4.3).
//!
//! A stiff string's partials are `f_k = k f_1 sqrt(1 + B k^2) / sqrt(1 + B)` (Fletcher 1964, with `f_1` the
//! sounding fundamental; `B` is the dimensionless inharmonicity coefficient). The loop needs a phase delay that
//! falls with frequency; a cascade of `K` identical first-order allpass sections `(a + z^-1) / (1 + a z^-1)`,
//! `a` in `(-1, 0)` (more delay at low frequencies than at high: `(1 - a)/(1 + a) > 1` at DC), gives it (Van Duyne and Smith, ICMC 1994; Rocchesso and Scalcon, 1996/1999). The design here
//! is the direct one: choose `a` so that the *loop's own* resonances, with the loss filter and the
//! interpolators' phase delays in, land on the target partials in the least-squares cents sense, with the
//! fundamental pinned exactly (the line length takes up the rest, see `waveguide`).
//!
//! All design in `f64`; no allocation.

use super::loss::TWO_PI;
use crate::numeric::flush;
use lm_dsp::fractional_delay::allpass1_phase_delay;

/// Most sections in a cascade.
pub const MAX_SECTIONS: usize = 16;
/// Most partials the design looks at.
pub const MAX_FIT_PARTIALS: usize = 24;
/// Partials 2..=REPORT_PARTIALS are the ones `rms_cents` and `max_cents` report.
pub const REPORT_PARTIALS: usize = 8;

/// Weight of partial `k` in the fit (squared-error weight): 1 up to the 8th, falling as `(8/k)^8` above. The
/// low partials carry the perceived inharmonicity, and a cascade of equal sections cannot match all 20 for the
/// larger `B` (a higher-order design, Abel and Smith, is the way past that; see the module docs of the loop).
fn weight(k: usize) -> f64 {
    if k <= 8 {
        1.0
    } else {
        let r = 8.0 / k as f64;
        let r2 = r * r;
        let r4 = r2 * r2;
        r4 * r4
    }
}

/// Cents per unit of `ln` frequency ratio: `1200 / ln 2`.
pub const CENTS_PER_NEPER: f64 = 1731.234_048_7;

/// Ratio of partial `k` to the fundamental for the inharmonicity `b`: `k sqrt(1 + B k^2) / sqrt(1 + B)`.
pub fn partial_ratio(k: usize, b: f64) -> f64 {
    let k = k as f64;
    k * libm::sqrt((1.0 + b * k * k) / (1.0 + b))
}

/// The inharmonicity `B` that two measured partials imply: `B = (r_k^2 - k^2 r_1^2 ... )`, from the ratio `f_k / f_1`
/// of partial `k >= 2` (`f_k / f_1 = k sqrt((1 + B k^2) / (1 + B))`).
pub fn b_from_ratio(k: usize, ratio: f64) -> f64 {
    let k2 = (k * k) as f64;
    let r2 = ratio * ratio;
    // r^2 (1 + B) = k^2 (1 + B k^2)  ->  B (r^2 - k^4) = k^2 - r^2
    (k2 - r2) / (r2 - k2 * k2)
}

/// Phase delay of the first-order allpass cascade of `k` equal sections at `w`.
pub fn cascade_phase_delay(a: f64, sections: usize, w: f64) -> f64 {
    sections as f64 * allpass1_phase_delay(a, w)
}

/// Result of a dispersion design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispersionFit {
    /// Section coefficient.
    pub a: f64,
    /// Number of sections.
    pub sections: usize,
    /// RMS partial-frequency error in cents over partials 2..=8.
    pub rms_cents: f64,
    /// Worst partial-frequency error in cents over partials 2..=8.
    pub max_cents: f64,
}

/// Cents error (design model) of partial `k` (index `k-1`) for the coefficient `a`. `w[k-1]` are the target
/// partial frequencies (rad/sample), `rel_other[k-1]` the phase delay of everything in the loop but the
/// dispersion and the pure delay, taken relative to its value at the fundamental; the pure delay is pinned so
/// the fundamental is exact.
fn partial_errors(a: f64, sections: usize, w: &[f64], rel_other: &[f64], sh: &[f64], ch: &[f64], out: &mut [f64]) {
    let n = w.len();
    let kf = sections as f64;
    let ap = |i: usize| 2.0 / w[i] * libm::atan2((1.0 - a) * sh[i], (1.0 + a) * ch[i]);
    let ap1 = ap(0);
    let period1 = TWO_PI / w[0];
    for i in 0..n {
        let tau = period1 + rel_other[i] + kf * (ap(i) - ap1);
        let e = w[i] * tau - TWO_PI * (i + 1) as f64;
        out[i] = -CENTS_PER_NEPER * e / (TWO_PI * (i + 1) as f64);
    }
}

/// Design the cascade coefficient for `sections` sections: `w[k-1]` the target angular frequency of partial `k`
/// (rad/sample, `k = 1..=N`, `N <= MAX_FIT_PARTIALS`), `tau_other[k-1]` the phase delay in samples at `w[k-1]` of
/// the rest of the loop except the pure delay (loss filter, interpolator deviation from its nominal delay).
pub fn fit(sections: usize, w: &[f64], tau_other: &[f64]) -> DispersionFit {
    let n = w.len().min(MAX_FIT_PARTIALS);
    if sections == 0 || n < 2 {
        return DispersionFit { a: 0.0, sections: 0, rms_cents: 0.0, max_cents: 0.0 };
    }
    let mut rel = [0.0f64; MAX_FIT_PARTIALS];
    let mut sh = [0.0f64; MAX_FIT_PARTIALS];
    let mut ch = [0.0f64; MAX_FIT_PARTIALS];
    for i in 0..n {
        rel[i] = tau_other[i] - tau_other[0];
        sh[i] = libm::sin(0.5 * w[i]);
        ch[i] = libm::cos(0.5 * w[i]);
    }
    let (w, rel, sh, ch) = (&w[..n], &rel[..n], &sh[..n], &ch[..n]);
    let mut buf = [0.0f64; MAX_FIT_PARTIALS];
    let mut cost = |a: f64| -> f64 {
        partial_errors(a, sections, w, rel, sh, ch, &mut buf[..n]);
        buf[1..n].iter().enumerate().map(|(i, e)| e * e * weight(i + 2)).sum::<f64>()
    };
    let steps = 48usize;
    let amax = 0.99;
    let (mut bi, mut bc) = (0usize, f64::INFINITY);
    for i in 0..=steps {
        let c = cost(-amax * i as f64 / steps as f64);
        if c < bc {
            bc = c;
            bi = i;
        }
    }
    let at = |i: usize| -amax * i.min(steps) as f64 / steps as f64;
    let (mut hi, mut lo) = (at(bi.saturating_sub(1)), at(bi + 1)); // lo < hi (a is negative)
    let gr = 0.618_033_988_749_894_9;
    for _ in 0..40 {
        let x1 = hi - gr * (hi - lo);
        let x2 = lo + gr * (hi - lo);
        if cost(x1) < cost(x2) {
            hi = x2;
        } else {
            lo = x1;
        }
    }
    let a = 0.5 * (lo + hi);
    let a = if cost(a) <= bc { a } else { at(bi) };
    partial_errors(a, sections, w, rel, sh, ch, &mut buf[..n]);
    let m = n.min(REPORT_PARTIALS);
    let rms = libm::sqrt(buf[1..m].iter().map(|e| e * e).sum::<f64>() / (m - 1) as f64);
    let max = buf[1..m].iter().fold(0.0f64, |mx, e| mx.max(e.abs()));
    DispersionFit { a, sections, rms_cents: rms, max_cents: max }
}

/// Smallest number of sections (up to `max_sections`) whose fit has `max_cents <= tol_cents`, else the best
/// found.
pub fn choose_sections(max_sections: usize, tol_cents: f64, w: &[f64], tau_other: &[f64]) -> DispersionFit {
    let mut best = fit(1, w, tau_other);
    for k in 1..=max_sections.min(MAX_SECTIONS) {
        let f = fit(k, w, tau_other);
        if f.max_cents < best.max_cents {
            best = f;
        }
        if f.max_cents <= tol_cents {
            return f;
        }
    }
    best
}

/// The runtime cascade (transposed direct form II sections, `f32`).
#[derive(Clone, Copy, Debug)]
pub struct Dispersion {
    a: f32,
    sections: usize,
    s: [f32; MAX_SECTIONS],
}

impl Dispersion {
    /// From a fit.
    pub fn new(fit: &DispersionFit) -> Self {
        Self { a: fit.a as f32, sections: fit.sections.min(MAX_SECTIONS), s: [0.0; MAX_SECTIONS] }
    }

    /// New coefficient, keeping the state.
    pub fn set(&mut self, fit: &DispersionFit) {
        self.a = fit.a as f32;
        self.sections = fit.sections.min(MAX_SECTIONS);
    }

    /// Silence the state.
    pub fn reset(&mut self) {
        self.s = [0.0; MAX_SECTIONS];
    }

    /// One sample through every section.
    #[inline]
    pub fn tick(&mut self, mut x: f32) -> f32 {
        for i in 0..self.sections {
            let y = self.a * x + self.s[i];
            self.s[i] = flush(x - self.a * y);
            x = y;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_ratio_and_b_roundtrip() {
        for &b in &[1e-5, 1e-4, 1e-3, 4e-3] {
            assert!((partial_ratio(1, b) - 1.0).abs() < 1e-12);
            for k in [2usize, 5, 10] {
                let r = partial_ratio(k, b);
                assert!((b_from_ratio(k, r) - b).abs() / b < 1e-9);
            }
        }
        // Fletcher's classic: B=1e-4, partial 10 is 0.5% sharp
        assert!((partial_ratio(10, 1e-4) / 10.0 - 1.0 - 0.005).abs() < 1e-4);
    }

    #[test]
    fn cascade_is_allpass_and_stable() {
        let fit = DispersionFit { a: 0.7, sections: 8, rms_cents: 0.0, max_cents: 0.0 };
        let mut d = Dispersion::new(&fit);
        let mut e = 0.0f64;
        for n in 0..20000 {
            let y = d.tick(if n == 0 { 1.0 } else { 0.0 });
            e += f64::from(y) * f64::from(y);
        }
        assert!((e - 1.0).abs() < 1e-4, "{e}");
        assert_eq!(d.tick(0.0), 0.0);
    }

    fn design(fs: f64, f1: f64, b: f64, k: usize) -> DispersionFit {
        let n = ((0.45 * fs / f1) as usize).clamp(2, 20);
        let w: Vec<f64> = (1..=n).map(|j| TWO_PI * f1 * partial_ratio(j, b) / fs).collect();
        // an ideal loop with only the dispersion in it: no other delay
        let other = vec![0.0; n];
        fit(k, &w, &other)
    }

    #[test]
    fn design_hits_target_partials_across_the_B_range() {
        // bass guitar B ~1e-5 ... piano treble ~1e-3 (and a stiff bass string 4e-4)
        for &fs in &[44100.0, 48000.0, 96000.0] {
            for &(f1, b, k) in &[(41.2, 2e-5, 1usize), (110.0, 1e-4, 2), (261.6, 4e-4, 4), (523.0, 1e-3, 8)] {
                let f = design(fs, f1, b, k);
                assert!(f.max_cents < 3.0, "fs {fs} f1 {f1} B {b}: {f:?}");
                assert!(f.a < 0.0 && f.a > -1.0);
            }
        }
    }

    #[test]
    fn more_sections_never_fit_worse_by_much_and_zero_b_needs_none() {
        let f1 = 220.0;
        let a = design(48000.0, f1, 5e-4, 1);
        let b = design(48000.0, f1, 5e-4, 4);
        assert!(b.max_cents <= a.max_cents + 1e-6);
        let z = fit(0, &[0.1, 0.2], &[0.0, 0.0]);
        assert_eq!(z.sections, 0);
    }

    #[test]
    fn choose_sections_meets_the_tolerance() {
        let (fs, f1, b) = (48000.0, 330.0, 6e-4);
        let n = 20;
        let w: Vec<f64> = (1..=n).map(|j| TWO_PI * f1 * partial_ratio(j, b) / fs).collect();
        let f = choose_sections(16, 1.0, &w, &vec![0.0; n]);
        assert!(f.max_cents <= 1.0, "{f:?}");
    }
}
