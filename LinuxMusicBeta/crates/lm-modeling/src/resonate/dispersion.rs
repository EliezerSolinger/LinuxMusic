//! Dispersion allpass cascade designed for a target inharmonicity `B` (docs 4.3).
//!
//! A stiff string's partials are `f_k = k f_1 sqrt((1 + B k^2) / (1 + B))` (Fletcher 1964; `f_1` is the sounding
//! fundamental, `B` the dimensionless inharmonicity). A loop resonates where its total phase delay `tau(w)` gives
//! `w tau(w) = 2 pi k`, so the loop needs a phase delay that falls with frequency. A cascade of `K` identical
//! first-order allpass sections `(a + z^-1) / (1 + a z^-1)`, `a` in `[-0.99, 0]`, provides it: each section delays
//! `(1 - a) / (1 + a)` samples at DC and less above (Van Duyne and Smith, ICMC 1994; Rocchesso and Scalcon, NMISP
//! 1996 and TSAP 1999).
//!
//! The design targets the loop's own resonances, not a linearised estimate of them. For a candidate `(a, K)` every
//! partial `k` is the root `x` of `x tau(x) = 2 pi k`, found by Newton iteration whose derivative is the exact group
//! delay `d(x tau)/dx`; the pure line is pinned so that partial 1 is exact. The loop's other phase delays (loss
//! filter, interpolators) enter through their values at the partials, linear between them.
//!
//! The fit weights partials 2 to 8 most (the perceived inharmonicity; the weight of partial `k > 8` is `(8/k)^8`), and
//! its `rms_cents` and `max_cents` report those partials. [`partial_cents`] and [`worst_cents`] give the error of
//! every partial of a design, the measure for longer partial lists. A cascade of identical sections has one shape
//! parameter, so its accuracy over many partials is limited by the section count (see the tests for the reached
//! values).
//!
//! The pure line keeps the rest of the period: the cascade's own delay at the fundamental may take at most
//! `MAX_DELAY_SHARE` of it, and a design that needs more reports an infinite error. The other filters' delays enter
//! only through their variation across the partials, as the loop's total delay is pinned at the fundamental.
//!
//! Second-order cascade ([`BiquadFit`], [`fit_biquads`], [`BiquadDispersion`]). The identical first-order cascade has
//! one shape parameter and needs 40 to 110 sections for a bass or piano string; a cascade of different second-order
//! allpass sections, whose pole pairs `r e^(+-j theta)` each place a bump of group delay where the stiff string's
//! partial spacing needs it, reaches the same accuracy with 2 to 12 (Abel and Smith, "Robust design of very
//! high-order allpass dispersion filters", DAFx-06: a stable pole-pair parametrisation of the group-delay target;
//! Rauhala and Valimaki, "Tunable dispersion filter design for piano synthesis", IEEE SPL 13(5), 2006, and
//! Lehtonen, Rauhala and Valimaki on the loop's tuning). The target here is not the group delay curve but the loop's
//! own resonance condition at the N partials (the same one [`fit`] solves): the sections are added one at a time and
//! all refined together by Levenberg-Marquardt (analytic Jacobian) on the cents error of partials 2..=N, with the
//! pure line pinned so partial 1 is exact. A delay-share penalty keeps the line positive. The result is rounded to
//! the runtime's `f32` lattice coefficients, re-optimised section by section when plain rounding costs accuracy
//! (poles near `z = 1` at a low fundamental and a high rate), and measured on the rounded values.
//!
//! The runtime section is a one-multiplier allpass lattice (Gray and Markel 1973): two multiplies per section,
//! stable for `|k1|, |k2| < 1`, coefficients well conditioned near `z = 1`. [`BiquadFit::delay0`] is the cascade's
//! phase delay at the fundamental, for the loop's tuning compensation (the line is the period minus it and the
//! other filters'); [`BiquadFit::phase_delay`] gives it at any frequency.
//!
//! Stability: the section's single pole (at `-a`) is inside the unit circle with margin 0.01 for every design, and
//! the runtime is a transposed direct form II cascade in f32. All design is in `f64`, on the stack, with no
//! allocation; it is for build time.

use super::loss::TWO_PI;
use crate::numeric::flush;
use lm_dsp::fractional_delay::{allpass1_group_delay, allpass1_phase_delay};

/// Most sections in a cascade (sizes the runtime state). Each section costs one multiply-add pair per sample.
pub const MAX_SECTIONS: usize = 128;
/// Most partials a design is given.
pub const MAX_FIT_PARTIALS: usize = 40;
/// The partials the fit's `rms_cents` and `max_cents` report: 2 to this one.
pub const REPORT_PARTIALS: usize = 8;
/// Largest `|a|` a section takes: its pole stays 0.01 inside the unit circle.
const A_LIMIT: f64 = 0.99;
/// Largest share of the period the cascade may take at the fundamental: its delay there is what the line gives up.
const MAX_DELAY_SHARE: f64 = 0.95;

/// Cents per unit of `ln` frequency ratio: `1200 / ln 2`.
pub const CENTS_PER_NEPER: f64 = 1731.234_048_7;

/// Ratio of partial `k` to the fundamental for the inharmonicity `b`: `k sqrt((1 + B k^2) / (1 + B))`.
pub fn partial_ratio(k: usize, b: f64) -> f64 {
    let k = k as f64;
    k * libm::sqrt((1.0 + b * k * k) / (1.0 + b))
}

/// The inharmonicity `B` implied by the ratio `f_k / f_1` of partial `k >= 2`, from
/// `r^2 (1 + B) = k^2 (1 + B k^2)`, so `B (r^2 - k^4) = k^2 - r^2`.
pub fn b_from_ratio(k: usize, ratio: f64) -> f64 {
    let k2 = (k * k) as f64;
    let r2 = ratio * ratio;
    (k2 - r2) / (r2 - k2 * k2)
}

/// Phase delay in samples of the cascade of `sections` identical sections `a` at `w`. The loop gives this delay to
/// the cascade rather than the line: the line's delay at the fundamental is the period minus this at `w1`.
pub fn cascade_phase_delay(a: f64, sections: usize, w: f64) -> f64 {
    sections as f64 * allpass1_phase_delay(a, w)
}

/// Result of a dispersion design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispersionFit {
    /// Section coefficient, in `[-0.99, 0]`.
    pub a: f64,
    /// Number of sections.
    pub sections: usize,
    /// RMS partial-frequency error in cents over partials 2 to 8 (`REPORT_PARTIALS`).
    pub rms_cents: f64,
    /// Worst partial-frequency error in cents over partials 2 to 8. Infinite when the cascade's delay at the
    /// fundamental is more than `MAX_DELAY_SHARE` of the period.
    pub max_cents: f64,
}

/// The phase delay and the group delay of the cascade at `x`, in samples.
type Sums = (f64, f64);

/// `k` identical sections `a` at `x`.
fn identical(a: f64, k: usize, x: f64) -> Sums {
    let kf = k as f64;
    (kf * allpass1_phase_delay(a, x), kf * allpass1_group_delay(a, x))
}

/// Weight of partial `k` in the fit: 1 up to `REPORT_PARTIALS`, `(REPORT_PARTIALS / k)^8` above.
fn weight(k: usize) -> f64 {
    if k <= REPORT_PARTIALS {
        1.0
    } else {
        let r = REPORT_PARTIALS as f64 / k as f64;
        let r2 = r * r;
        let r4 = r2 * r2;
        r4 * r4
    }
}

/// Slopes of the other phase delays along the partials, for their linear interpolation between them.
fn slopes(w: &[f64], other: &[f64], out: &mut [f64]) {
    let n = w.len();
    for i in 0..n {
        let lo = i.saturating_sub(1);
        let hi = (i + 1).min(n - 1);
        out[i] = if hi > lo { (other[hi] - other[lo]) / (w[hi] - w[lo]) } else { 0.0 };
    }
}

/// Share of the period the cascade takes at the fundamental.
fn share<F: Fn(f64) -> Sums>(sums: &F, w0: f64) -> f64 {
    sums(w0).0 / (TWO_PI / w0)
}

/// Cents error of every partial (index `k-1`) of the loop. The line is pinned so that partial 1 is exact; the loop's
/// total phase delay at `x` is `line + other(x) + sums(x).0`, and partial `k` is the root of `x tau(x) - 2 pi k`.
/// Newton on that root, whose derivative `tau + x tau'` is `line + other + x other' + sums(x).1`, converges in a few
/// steps from `w_k`.
fn partial_errors<F: Fn(f64) -> Sums>(sums: &F, w: &[f64], other: &[f64], slope: &[f64], out: &mut [f64]) {
    let line = TWO_PI / w[0] - other[0] - sums(w[0]).0;
    for i in 0..w.len() {
        let (wi, oi, si) = (w[i], other[i], slope[i]);
        let target = TWO_PI * (i + 1) as f64;
        let mut x = wi;
        for _ in 0..12 {
            let o = oi + si * (x - wi);
            let (p, g) = sums(x);
            let res = x * (line + o + p) - target;
            let dres = line + o + si * x + g;
            let step = res / dres;
            x = (x - step).clamp(0.97 * wi, 1.03 * wi);
            if step.abs() <= 1e-12 * wi {
                break;
            }
        }
        out[i] = CENTS_PER_NEPER * libm::log(x / wi);
    }
}

/// Design `sections` identical sections for the targets: `w[k-1]` the angular frequency of partial `k` (rad/sample,
/// `k = 1..=N`, `N <= MAX_FIT_PARTIALS`, ascending), `tau_other[k-1]` the phase delay in samples at `w[k-1]` of the
/// rest of the loop except the pure line (loss filter, interpolators). Chooses `a` in `[-0.99, 0]` minimising the
/// weighted sum of squared cents errors over partials 2..=N, the partials 2 to 8 weighted most (see the module docs).
pub fn fit(sections: usize, w: &[f64], tau_other: &[f64]) -> DispersionFit {
    design(sections, w, tau_other, false)
}

/// As [`fit`], with every partial weighted equally: the design for long partial lists (20 for bass, 30 for piano).
/// It is the more accurate one over the whole list at large section counts; at small counts its low partials are
/// less exact than [`fit`]'s (the waveguide keeps [`fit`]).
pub fn fit_partials(sections: usize, w: &[f64], tau_other: &[f64]) -> DispersionFit {
    design(sections, w, tau_other, true)
}

fn design(sections: usize, w: &[f64], tau_other: &[f64], flat: bool) -> DispersionFit {
    let n = w.len().min(tau_other.len()).min(MAX_FIT_PARTIALS);
    let k = sections.min(MAX_SECTIONS);
    if k == 0 || n < 2 {
        return DispersionFit { a: 0.0, sections: 0, rms_cents: 0.0, max_cents: 0.0 };
    }
    let (w, other) = (&w[..n], &tau_other[..n]);
    let mut slope = [0.0f64; MAX_FIT_PARTIALS];
    slopes(w, other, &mut slope[..n]);
    let slope = &slope[..n];
    let mut buf = [0.0f64; MAX_FIT_PARTIALS];
    let mut cost = |a: f64| -> f64 {
        let s = |x: f64| identical(a, k, x);
        partial_errors(&s, w, other, slope, &mut buf[..n]);
        let sh = share(&s, w[0]);
        let penalty = if sh > MAX_DELAY_SHARE { 1e6 * (1.0 + sh - MAX_DELAY_SHARE) } else { 0.0 };
        buf[1..n].iter().enumerate().map(|(i, e)| e * e * if flat { 1.0 } else { weight(i + 2) }).sum::<f64>() + penalty
    };
    // a grid over [-0.99, 0], then golden section between the grid neighbours of the best point
    let steps = 48usize;
    let at = |i: usize| -A_LIMIT * i.min(steps) as f64 / steps as f64;
    let (mut bi, mut bc) = (0usize, f64::INFINITY);
    for i in 0..=steps {
        let c = cost(at(i));
        if c < bc {
            bc = c;
            bi = i;
        }
    }
    let (mut hi, mut lo) = (at(bi.saturating_sub(1)), at(bi + 1)); // lo < hi: a is negative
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
    let s = |x: f64| identical(a, k, x);
    partial_errors(&s, w, other, slope, &mut buf[..n]);
    let m = n.min(REPORT_PARTIALS);
    let rms = libm::sqrt(buf[1..m].iter().map(|e| e * e).sum::<f64>() / (m - 1) as f64);
    let max = buf[1..m].iter().fold(0.0f64, |mx, e| mx.max(e.abs()));
    let max_cents = if share(&s, w[0]) > MAX_DELAY_SHARE { f64::INFINITY } else { max };
    DispersionFit { a, sections: k, rms_cents: rms, max_cents }
}

/// The cents error of every partial of a design against its target (`out[k-1]`, `k = 1..=n`), for the same inputs
/// [`fit`] takes. Returns the number of partials written. The fundamental is exact by construction.
pub fn partial_cents(fit: &DispersionFit, w: &[f64], tau_other: &[f64], out: &mut [f64]) -> usize {
    let n = w.len().min(tau_other.len()).min(MAX_FIT_PARTIALS).min(out.len());
    if n == 0 {
        return 0;
    }
    let (w, other) = (&w[..n], &tau_other[..n]);
    let mut slope = [0.0f64; MAX_FIT_PARTIALS];
    slopes(w, other, &mut slope[..n]);
    let (a, k) = (fit.a, fit.sections.min(MAX_SECTIONS));
    partial_errors(&|x| identical(a, k, x), w, other, &slope[..n], &mut out[..n]);
    n
}

/// The worst cents error over partials 2 to N of a design (no share limit applied: the loop itself is the measure).
pub fn worst_cents(fit: &DispersionFit, w: &[f64], tau_other: &[f64]) -> f64 {
    let mut buf = [0.0f64; MAX_FIT_PARTIALS];
    let n = partial_cents(fit, w, tau_other, &mut buf);
    buf[1..n].iter().fold(0.0f64, |mx, e| mx.max(e.abs()))
}

/// The smallest number of sections (up to `max_sections`) whose design has `max_cents <= tol_cents` (partials 2 to
/// 8); if none does, the design with the least worst error. With `tol_cents = 0` this is the best design of all.
pub fn choose_sections(max_sections: usize, tol_cents: f64, w: &[f64], tau_other: &[f64]) -> DispersionFit {
    let mut best = fit(1, w, tau_other);
    if best.max_cents <= tol_cents {
        return best;
    }
    for k in 2..=max_sections.min(MAX_SECTIONS) {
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

// Second-order allpass cascade -----------------------------------------------------------------------------------


/// Most second-order sections in a [`BiquadFit`] (sizes the runtime state).
pub const MAX_BIQUADS: usize = 24;
/// Largest pole radius a section takes (the pole stays 0.0005 inside the unit circle).
const RADIUS_LIMIT: f64 = 0.9995;
/// The cascade's delay at the fundamental is penalised above this share of the period.
const BIQUAD_DELAY_SHARE: f64 = 0.9;
/// Parameters of a design: per section `ln(1 - r)` and `theta / ws`.
const NP: usize = 2 * MAX_BIQUADS;
/// Starting points of a new section that are refined in full.
const TRIES: usize = 3;

/// Result of a second-order cascade design. The sections are stored as the runtime holds them: the coefficients
/// of the allpass lattice in `f32`; `max_cents`, `rms_cents` and `delay0` are measured on those rounded values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadFit {
    /// Number of second-order sections.
    pub sections: usize,
    /// Lattice coefficient `k1 = 2 r cos(theta) / (1 + r^2)` of each section (pole radius `r`, angle `theta`).
    pub k1: [f32; MAX_BIQUADS],
    /// Lattice coefficient `k2 = -r^2` of each section.
    pub k2: [f32; MAX_BIQUADS],
    /// RMS partial-frequency error in cents over partials 2 to N.
    pub rms_cents: f64,
    /// Worst partial-frequency error in cents over partials 2 to N. Infinite when the cascade's delay at the
    /// fundamental is more than `MAX_DELAY_SHARE` of the period.
    pub max_cents: f64,
    /// Phase delay of the cascade at the fundamental (`w[0]` of the design), samples: what the pure line gives up.
    pub delay0: f64,
}

impl BiquadFit {
    /// No sections: the identity.
    pub const NONE: BiquadFit =
        BiquadFit { sections: 0, k1: [0.0; MAX_BIQUADS], k2: [0.0; MAX_BIQUADS], rms_cents: 0.0, max_cents: 0.0, delay0: 0.0 };

    /// Direct-form coefficients `(a1, a2)` of section `j`, `1 + a1 z^-1 + a2 z^-2` the denominator.
    fn direct(&self, j: usize) -> (f64, f64) {
        let (k1, k2) = (f64::from(self.k1[j]), f64::from(self.k2[j]));
        (-k1 * (1.0 - k2), -k2)
    }

    /// Phase delay and group delay of the cascade at `x` (rad/sample), samples: from the rounded coefficients.
    pub fn delays(&self, x: f64) -> (f64, f64) {
        let (p, g) = self.cascade(x);
        (p / x, g)
    }

    /// Phase delay of the cascade at `x` rad/sample, in samples (the loop's tuning compensation).
    pub fn phase_delay(&self, x: f64) -> f64 {
        self.delays(x).0
    }

    /// Unwrapped phase and group delay of the cascade at `x`.
    fn cascade(&self, x: f64) -> (f64, f64) {
        let (mut p, mut g) = (0.0, 0.0);
        for j in 0..self.sections.min(MAX_BIQUADS) {
            let (a1, a2) = self.direct(j);
            let (u, v) = section_coeffs(a1, a2, x);
            p += u;
            g += v;
        }
        (p, g)
    }

    /// Largest pole radius over the sections (below 1 for a stable cascade; `1 - ` this is the stability margin).
    pub fn max_pole_radius(&self) -> f64 {
        let mut m = 0.0f64;
        for j in 0..self.sections.min(MAX_BIQUADS) {
            let (a1, a2) = self.direct(j);
            let disc = 0.25 * a1 * a1 - a2;
            let r = if disc < 0.0 { libm::sqrt(a2) } else { 0.5 * a1.abs() + libm::sqrt(disc) };
            m = m.max(r);
        }
        m
    }

    /// Multiplies per sample of the runtime cascade: two per section (one-multiplier lattice).
    pub fn multiplies(&self) -> usize {
        2 * self.sections
    }

    /// The design parameters `(ln(1 - r), theta)` of section `j` from its rounded coefficients (poles `r e^(+-j theta)`;
    /// a section whose poles came out real from the rounding is taken as a double pole at the angle 0).
    fn params(&self, j: usize) -> (f64, f64) {
        let (a1, a2) = self.direct(j);
        let r = libm::sqrt(a2.max(1e-12)).min(RADIUS_LIMIT);
        let c = (-a1 / (2.0 * r)).clamp(-1.0, 1.0);
        (libm::log(1.0 - r), libm::acos(c))
    }
}

/// Unwrapped phase delay `Phi` (so that the section's delay is `Phi / x`) and group delay at `x` of the second-order
/// allpass with denominator `1 + a1 z^-1 + a2 z^-2`. Each pole `q` adds `x + 2 atan2(Im(-q e^-jx), 1 - Re(q e^-jx))`.
fn section_coeffs(a1: f64, a2: f64, x: f64) -> (f64, f64) {
    let disc = 0.25 * a1 * a1 - a2;
    let (sx, cx) = (libm::sin(x), libm::cos(x));
    if disc < 0.0 {
        let r = libm::sqrt(a2);
        let th = libm::atan2(libm::sqrt(-disc), -0.5 * a1);
        let (st, ct) = (libm::sin(th), libm::cos(th));
        let (mut p, mut g) = (2.0 * x, 0.0);
        for sgn in [-1.0, 1.0] {
            let (s, c) = (sx * ct - sgn * cx * st, cx * ct + sgn * sx * st);
            p += 2.0 * libm::atan2(r * s, 1.0 - r * c);
            g += (1.0 - r * r) / (1.0 + r * r - 2.0 * r * c);
        }
        (p, g)
    } else {
        let (mut p, mut g) = (0.0, 0.0);
        let root = libm::sqrt(disc);
        for q in [-0.5 * a1 + root, -0.5 * a1 - root] {
            p += x + 2.0 * libm::atan2(q * sx, 1.0 - q * cx);
            g += (1.0 - q * q) / (1.0 + q * q - 2.0 * q * cx);
        }
        (p, g)
    }
}

/// The lattice coefficients `(k1, k2)` of a section with poles `r e^(+-j theta)`, rounded to `f32`.
fn lattice(r: f64, th: f64) -> (f32, f32) {
    ((2.0 * r * libm::cos(th) / (1.0 + r * r)) as f32, (-r * r) as f32)
}

/// What the design works on: the targets and everything about them that does not change with the sections.
struct Target {
    n: usize,
    w: [f64; MAX_FIT_PARTIALS],
    other: [f64; MAX_FIT_PARTIALS],
    slope: [f64; MAX_FIT_PARTIALS],
    sw: [f64; MAX_FIT_PARTIALS],
    cw: [f64; MAX_FIT_PARTIALS],
    /// Frequency scale of the angle parameters (the top partial).
    ws: f64,
}

impl Target {
    fn new(w: &[f64], tau_other: &[f64]) -> Option<Target> {
        let n = w.len().min(tau_other.len()).min(MAX_FIT_PARTIALS);
        if n < 2 {
            return None;
        }
        let mut t = Target {
            n,
            w: [0.0; MAX_FIT_PARTIALS],
            other: [0.0; MAX_FIT_PARTIALS],
            slope: [0.0; MAX_FIT_PARTIALS],
            sw: [0.0; MAX_FIT_PARTIALS],
            cw: [0.0; MAX_FIT_PARTIALS],
            ws: w[n - 1],
        };
        t.w[..n].copy_from_slice(&w[..n]);
        t.other[..n].copy_from_slice(&tau_other[..n]);
        let (tw, to) = (t.w, t.other);
        slopes(&tw[..n], &to[..n], &mut t.slope[..n]);
        for i in 0..n {
            t.sw[i] = libm::sin(t.w[i]);
            t.cw[i] = libm::cos(t.w[i]);
        }
        Some(t)
    }
}

type Jac = [[f64; NP]; MAX_FIT_PARTIALS];

fn radius_theta(p: &[f64], j: usize, ws: f64) -> (f64, f64) {
    let r = (1.0 - libm::exp(p[2 * j])).clamp(0.0, RADIUS_LIMIT);
    (r, (p[2 * j + 1] * ws).clamp(0.0, core::f64::consts::PI))
}

/// Residuals (cents, to first order) of partials `1..n` for the sections `p[..2k]`, `res[0]` the delay-share
/// penalty. With `jac`, the Gauss-Newton Jacobian `d res / d p` (the derivative of the weight `1 / (w L')` is
/// neglected: it multiplies the residual, which the fit drives to zero).
fn evaluate(t: &Target, p: &[f64], k: usize, res: &mut [f64], jac: Option<&mut Jac>) {
    let n = t.n;
    let mut phi = [0.0f64; MAX_FIT_PARTIALS];
    let mut gd = [0.0f64; MAX_FIT_PARTIALS];
    for i in 0..n {
        phi[i] = 2.0 * t.w[i] * k as f64;
    }
    let Some(jac) = jac else {
        // residuals only (the trial points of the line search): no derivative storage to clear
        for j in 0..k {
            let (r, th) = radius_theta(p, j, t.ws);
            let (st, ct) = (libm::sin(th), libm::cos(th));
            let r2 = r * r;
            for i in 0..n {
                let (sw, cw) = (t.sw[i], t.cw[i]);
                for sgn in [-1.0, 1.0] {
                    let (s, c) = (sw * ct - sgn * cw * st, cw * ct + sgn * sw * st);
                    let d = 1.0 + r2 - 2.0 * r * c;
                    phi[i] += 2.0 * libm::atan2(r * s, 1.0 - r * c);
                    gd[i] += (1.0 - r2) / d;
                }
            }
        }
        residuals(t, &phi, &gd, res);
        return;
    };
    let mut dphi = [[0.0f64; NP]; MAX_FIT_PARTIALS];
    for j in 0..k {
        let (r, th) = radius_theta(p, j, t.ws);
        let (st, ct) = (libm::sin(th), libm::cos(th));
        let (r2, dr, dth) = (r * r, -(1.0 - r), t.ws);
        for i in 0..n {
            let (sw, cw) = (t.sw[i], t.cw[i]);
            let (mut dp_r, mut dp_th) = (0.0, 0.0);
            for sgn in [-1.0, 1.0] {
                let (s, c) = (sw * ct - sgn * cw * st, cw * ct + sgn * sw * st);
                let d = 1.0 + r2 - 2.0 * r * c;
                phi[i] += 2.0 * libm::atan2(r * s, 1.0 - r * c);
                gd[i] += (1.0 - r2) / d;
                dp_r += 2.0 * s / d;
                dp_th -= sgn * 2.0 * r * (c - r) / d;
            }
            dphi[i][2 * j] = dp_r * dr;
            dphi[i][2 * j + 1] = dp_th * dth;
        }
    }
    residuals(t, &phi, &gd, res);
    jacobian(t, &phi, &gd, &dphi, k, jac);
}

/// The residuals from the summed phases `phi` and group delays `gd`
fn residuals(t: &Target, phi: &[f64; MAX_FIT_PARTIALS], gd: &[f64; MAX_FIT_PARTIALS], res: &mut [f64]) {
    let n = t.n;
    let w1 = t.w[0];
    let line = (TWO_PI - w1 * t.other[0] - phi[0]) / w1;
    for i in 0..n {
        let w = t.w[i];
        let rho = w * (line + t.other[i]) + phi[i] - TWO_PI * (i + 1) as f64;
        let lp = line + t.other[i] + w * t.slope[i] + gd[i];
        let scale = CENTS_PER_NEPER / (w * lp);
        res[i] = scale * rho;
    }
    // the share penalty replaces partial 1's residual (exact by construction)
    let share = phi[0] / TWO_PI;
    let over = share - BIQUAD_DELAY_SHARE;
    res[0] = if over > 0.0 { 1.0e4 * over } else { 0.0 };
}

/// The Jacobian `d res / d p` from the per-section phase derivatives `dphi`
fn jacobian(
    t: &Target,
    phi: &[f64; MAX_FIT_PARTIALS],
    gd: &[f64; MAX_FIT_PARTIALS],
    dphi: &[[f64; NP]; MAX_FIT_PARTIALS],
    k: usize,
    j: &mut Jac,
) {
    let n = t.n;
    let w1 = t.w[0];
    let line = (TWO_PI - w1 * t.other[0] - phi[0]) / w1;
    for i in 0..n {
        let w = t.w[i];
        let lp = line + t.other[i] + w * t.slope[i] + gd[i];
        let scale = CENTS_PER_NEPER / (w * lp);
        for q in 0..2 * k {
            j[i][q] = scale * (dphi[i][q] - (w / w1) * dphi[0][q]);
        }
    }
    let over = phi[0] / TWO_PI - BIQUAD_DELAY_SHARE;
    for q in 0..2 * k {
        j[0][q] = if over > 0.0 { 1.0e4 * dphi[0][q] / TWO_PI } else { 0.0 };
    }
}

fn sum_squares(r: &[f64]) -> f64 {
    r.iter().map(|e| e * e).sum()
}

/// Solve `a x = b` (`m x m`, Gaussian elimination with partial pivoting) in place; `b` becomes `x`.
fn solve(a: &mut [[f64; NP]; NP], b: &mut [f64; NP], m: usize) {
    for i in 0..m {
        let mut piv = i;
        for r in i + 1..m {
            if a[r][i].abs() > a[piv][i].abs() {
                piv = r;
            }
        }
        a.swap(i, piv);
        b.swap(i, piv);
        let d = a[i][i];
        if d.abs() < 1e-300 {
            continue;
        }
        for r in i + 1..m {
            let f = a[r][i] / d;
            if f != 0.0 {
                for c in i..m {
                    let v = a[i][c];
                    a[r][c] -= f * v;
                }
                let bi = b[i];
                b[r] -= f * bi;
            }
        }
    }
    for i in (0..m).rev() {
        let mut s = b[i];
        for c in i + 1..m {
            s -= a[i][c] * b[c];
        }
        b[i] = if a[i][i].abs() < 1e-300 { 0.0 } else { s / a[i][i] };
    }
}

/// Levenberg-Marquardt over the parameters of sections `first..k` (the earlier ones stay fixed); returns the cost.
fn levenberg(t: &Target, p: &mut [f64; NP], k: usize, first: usize, iters: usize) -> f64 {
    let (n, m, f0) = (t.n, 2 * k, 2 * first);
    let mut res = [0.0f64; MAX_FIT_PARTIALS];
    let mut res2 = [0.0f64; MAX_FIT_PARTIALS];
    let mut jac: Jac = [[0.0; NP]; MAX_FIT_PARTIALS];
    let mut a = [[0.0f64; NP]; NP];
    let mut gv = [0.0f64; NP];
    evaluate(t, p, k, &mut res[..n], None);
    let mut cost = sum_squares(&res[..n]);
    let mut lam = 1e-3;
    let lo = libm::log(1.0 - RADIUS_LIMIT);
    for _ in 0..iters {
        evaluate(t, p, k, &mut res[..n], Some(&mut jac));
        let mut hess = [[0.0f64; NP]; NP];
        for u in f0..m {
            gv[u] = 0.0;
            for v in f0..m {
                hess[u][v] = 0.0;
            }
        }
        for i in 0..n {
            for u in f0..m {
                gv[u] += jac[i][u] * res[i];
                for v in u..m {
                    hess[u][v] += jac[i][u] * jac[i][v];
                }
            }
        }
        let mut improved = false;
        for _ in 0..14 {
            for u in 0..m {
                for v in 0..m {
                    a[u][v] = 0.0;
                }
            }
            let mut rhs = [0.0f64; NP];
            for u in f0..m {
                for v in u..m {
                    a[u - f0][v - f0] = hess[u][v];
                    a[v - f0][u - f0] = hess[u][v];
                }
                a[u - f0][u - f0] += lam * (hess[u][u] + 1e-9);
                rhs[u - f0] = -gv[u];
            }
            solve(&mut a, &mut rhs, m - f0);
            let mut pn = *p;
            for u in f0..m {
                pn[u] += rhs[u - f0];
            }
            for j in first..k {
                pn[2 * j] = pn[2 * j].clamp(lo, 0.0);
                pn[2 * j + 1] = pn[2 * j + 1].clamp(0.0, core::f64::consts::PI / t.ws);
            }
            evaluate(t, &pn, k, &mut res2[..n], None);
            let cn = sum_squares(&res2[..n]);
            if cn < cost {
                let gain = cost - cn;
                *p = pn;
                cost = cn;
                lam = (lam * 0.3).max(1e-12);
                improved = true;
                if gain < 1e-13 * cost.max(1e-30) {
                    return cost;
                }
                break;
            }
            lam *= 4.0;
        }
        if !improved {
            break;
        }
    }
    cost
}

/// Round the sections `p[..2k]` to the runtime's `f32` lattice and measure the result against the targets.
fn finish(t: &Target, p: &[f64], k: usize) -> BiquadFit {
    let mut f = BiquadFit::NONE;
    f.sections = k;
    for j in 0..k {
        let (r, th) = radius_theta(p, j, t.ws);
        let (k1, k2) = lattice(r, th);
        f.k1[j] = k1;
        f.k2[j] = k2;
    }
    measure(t, &mut f);
    f
}

/// As [`finish`], rounding the sections one at a time: after each, the sections still to come are re-optimised in
/// `f64` to absorb its rounding error. A cascade of many sections with poles near `z = 1` (a low fundamental at a
/// high rate) loses accuracy to plain rounding, whose errors add; this keeps them from adding up.
fn finish_sequential(t: &Target, p: &[f64], k: usize) -> BiquadFit {
    let mut q = [0.0f64; NP];
    q[..2 * k].copy_from_slice(&p[..2 * k]);
    let mut f = BiquadFit::NONE;
    f.sections = k;
    for j in 0..k {
        let (r, th) = radius_theta(&q, j, t.ws);
        let (k1, k2) = lattice(r, th);
        f.k1[j] = k1;
        f.k2[j] = k2;
        let (lr, th) = f.params(j);
        q[2 * j] = lr;
        q[2 * j + 1] = th / t.ws;
        if j + 1 < k {
            levenberg(t, &mut q, k, j + 1, 30);
        }
    }
    measure(t, &mut f);
    f
}

fn measure(t: &Target, f: &mut BiquadFit) {
    let n = t.n;
    let mut e = [0.0f64; MAX_FIT_PARTIALS];
    let sums = |x: f64| f.delays(x);
    partial_errors(&sums, &t.w[..n], &t.other[..n], &t.slope[..n], &mut e[..n]);
    let rms = libm::sqrt(e[1..n].iter().map(|v| v * v).sum::<f64>() / (n - 1) as f64);
    let max = e[1..n].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    f.delay0 = f.phase_delay(t.w[0]);
    f.rms_cents = rms;
    f.max_cents = if f.delay0 / (TWO_PI / t.w[0]) > MAX_DELAY_SHARE { f64::INFINITY } else { max };
}

/// Design a cascade of at most `max_sections` second-order allpass sections (`MAX_BIQUADS`) for the targets of
/// [`fit`]: the smallest section count whose worst error over partials 2..=N is at most `tol_cents`, or, if none
/// reaches it, the design with the least worst error. Sections are added one at a time, each started from the best
/// of a grid of poles and then all refined together by Levenberg-Marquardt on the loop's resonance condition.
/// This is build-time work (tens of milliseconds); it allocates nothing.
pub fn fit_biquads(max_sections: usize, tol_cents: f64, w: &[f64], tau_other: &[f64]) -> BiquadFit {
    let Some(t) = Target::new(w, tau_other) else { return BiquadFit::NONE };
    let kmax = max_sections.min(MAX_BIQUADS);
    let mut p = [0.0f64; NP];
    let mut best = BiquadFit::NONE;
    measure(&t, &mut best);
    if best.max_cents <= tol_cents {
        return best;
    }
    let ws = t.ws;
    for k in 1..=kmax {
        // start the new section from the best few of a grid, each refined alone for a few steps and then all
        // sections together; keep the best
        let mut cands = [(f64::INFINITY, 0.0f64, 0.0f64); 20];
        let mut nc = 0;
        for &om in &[0.08, 0.2, 0.5, 1.5] {
            for &th in &[0.05, 0.3, 0.6, 1.0, 1.5] {
                let mut pt = p;
                pt[2 * (k - 1)] = libm::log((om * ws).clamp(1.0 - RADIUS_LIMIT, 1.0));
                pt[2 * (k - 1) + 1] = th;
                let c = levenberg(&t, &mut pt, k, k - 1, 25);
                cands[nc] = (c, pt[2 * (k - 1)], pt[2 * (k - 1) + 1]);
                nc += 1;
            }
        }
        let mut best_p = p;
        let mut c_all = f64::INFINITY;
        for _ in 0..TRIES {
            let mut bi = 0;
            for i in 1..nc {
                if cands[i].0 < cands[bi].0 {
                    bi = i;
                }
            }
            if !cands[bi].0.is_finite() {
                break;
            }
            let mut pt = p;
            pt[2 * (k - 1)] = cands[bi].1;
            pt[2 * (k - 1) + 1] = cands[bi].2;
            cands[bi].0 = f64::INFINITY;
            let c = levenberg(&t, &mut pt, k, 0, 100);
            if c < c_all {
                c_all = c;
                best_p = pt;
            }
        }
        p = best_p;
        let mut f = finish(&t, &p, k);
        if f.max_cents > tol_cents && c_all <= 0.25 * tol_cents * tol_cents * (t.n - 1) as f64 {
            let g = finish_sequential(&t, &p, k);
            if g.max_cents < f.max_cents {
                f = g;
            }
        }
        if f.max_cents < best.max_cents || best.sections == 0 {
            best = f;
        }
        if f.max_cents <= tol_cents {
            return f;
        }
    }
    best
}

/// Re-design for slightly different targets (a pitch bend, a retune) from a previous design: Levenberg-Marquardt
/// from its sections, a few milliseconds. Falls back to nothing: the caller keeps the old design if the result is
/// worse.
pub fn refit_biquads(prev: &BiquadFit, w: &[f64], tau_other: &[f64]) -> BiquadFit {
    let Some(t) = Target::new(w, tau_other) else { return BiquadFit::NONE };
    let k = prev.sections.min(MAX_BIQUADS);
    let mut p = [0.0f64; NP];
    for j in 0..k {
        let (lr, th) = prev.params(j);
        p[2 * j] = lr;
        p[2 * j + 1] = th / t.ws;
    }
    levenberg(&t, &mut p, k, 0, 60);
    finish(&t, &p, k)
}

/// The cents error of every partial of a second-order design (`out[k-1]`), from its rounded coefficients; the
/// same inputs as [`fit_biquads`]. Returns the number of partials written.
pub fn biquad_partial_cents(f: &BiquadFit, w: &[f64], tau_other: &[f64], out: &mut [f64]) -> usize {
    let n = w.len().min(tau_other.len()).min(MAX_FIT_PARTIALS).min(out.len());
    if n == 0 {
        return 0;
    }
    let mut slope = [0.0f64; MAX_FIT_PARTIALS];
    slopes(&w[..n], &tau_other[..n], &mut slope[..n]);
    partial_errors(&|x| f.delays(x), &w[..n], &tau_other[..n], &slope[..n], &mut out[..n]);
    n
}

/// The runtime second-order cascade: one-multiplier allpass lattice sections (Gray and Markel 1973), `f32`, two
/// multiplies per section. Each stage `i` is `m = k_i (u_i - f_i); f' = f_i + m; g_i = u_i + m` with `u_i` the
/// delayed output of the stage below; the section's transfer function is `(a2 + a1 z^-1 + z^-2) / (1 + a1 z^-1 +
/// a2 z^-2)` with `a2 = -k2`, `a1 = -k1 (1 - k2)`. Stable for `|k1|, |k2| < 1`.
#[derive(Clone, Copy, Debug)]
pub struct BiquadDispersion {
    k1: [f32; MAX_BIQUADS],
    k2: [f32; MAX_BIQUADS],
    u1: [f32; MAX_BIQUADS],
    u2: [f32; MAX_BIQUADS],
    sections: usize,
}

impl BiquadDispersion {
    /// From a fit.
    pub fn new(fit: &BiquadFit) -> Self {
        let mut d = Self {
            k1: [0.0; MAX_BIQUADS],
            k2: [0.0; MAX_BIQUADS],
            u1: [0.0; MAX_BIQUADS],
            u2: [0.0; MAX_BIQUADS],
            sections: 0,
        };
        d.set(fit);
        d
    }

    /// New coefficients, keeping the state.
    pub fn set(&mut self, fit: &BiquadFit) {
        self.sections = fit.sections.min(MAX_BIQUADS);
        self.k1 = fit.k1;
        self.k2 = fit.k2;
    }

    /// Silence the state.
    pub fn reset(&mut self) {
        self.u1 = [0.0; MAX_BIQUADS];
        self.u2 = [0.0; MAX_BIQUADS];
    }

    /// One sample through every section.
    #[inline]
    pub fn tick(&mut self, mut x: f32) -> f32 {
        for i in 0..self.sections {
            let m2 = self.k2[i] * (self.u2[i] - x);
            let f1 = x + m2;
            let g2 = self.u2[i] + m2;
            let m1 = self.k1[i] * (self.u1[i] - f1);
            let f0 = f1 + m1;
            let g1 = self.u1[i] + m1;
            self.u1[i] = flush(f0);
            self.u2[i] = flush(g1);
            x = g2;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(fs: f64, f1: f64, b: f64, n: usize) -> Vec<f64> {
        (1..=n).map(|k| TWO_PI * f1 * partial_ratio(k, b) / fs).collect()
    }

    /// Independent check of a design: the loop's resonances from its own phase by bisection (not the design's
    /// Newton), for a lossless loop of a pure line plus `k` sections `a`, the line pinned so partial 1 is at `f1`.
    /// Returns the cents error of partials 1..=n.
    fn loop_partial_cents(fs: f64, f1: f64, b: f64, n: usize, a: f64, k: usize) -> Vec<f64> {
        let w = targets(fs, f1, b, n);
        let ap = |x: f64| cascade_phase_delay(a, k, x);
        let line = fs / f1 - ap(w[0]);
        (1..=n)
            .map(|j| {
                let g = |x: f64| x * (line + ap(x)) - TWO_PI * j as f64;
                let (mut lo, mut hi) = (0.96 * w[j - 1], 1.04 * w[j - 1]);
                assert!(g(lo) < 0.0 && g(hi) > 0.0, "partial {j} not bracketed");
                for _ in 0..90 {
                    let m = 0.5 * (lo + hi);
                    if g(m) < 0.0 {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                1200.0 * libm::log2(0.5 * (lo + hi) / w[j - 1])
            })
            .collect()
    }

    /// The [`fit_partials`] design over every section count with the least worst error over all partials.
    /// Returns the design, the independent worst error over partials 2..=n, and the design's worst error.
    fn best_design(fs: f64, f1: f64, b: f64, n: usize) -> (DispersionFit, f64, f64) {
        let w = targets(fs, f1, b, n);
        let other = vec![0.0; n];
        let mut best: Option<(DispersionFit, f64)> = None;
        for k in 1..=MAX_SECTIONS {
            let f = fit_partials(k, &w, &other);
            if !f.max_cents.is_finite() {
                continue;
            }
            let e = worst_cents(&f, &w, &other);
            if best.map_or(true, |(_, be)| e < be) {
                best = Some((f, e));
            }
        }
        let (f, design) = best.expect("a finite design");
        let c = loop_partial_cents(fs, f1, b, n, f.a, f.sections);
        (f, c[1..].iter().fold(0.0f64, |m, e| m.max(e.abs())), design)
    }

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

    #[test]
    fn bass_partials_match_the_formula() {
        // bass strings: B 1e-4 .. 5e-4 at E1..G2, 20 partials, at three rates: all within 1 cent
        for &fs in &[44100.0, 48000.0, 96000.0] {
            for &(f1, b) in &[(41.2, 1e-4), (41.2, 5e-4), (98.0, 1e-4), (98.0, 5e-4)] {
                let (f, err, design) = best_design(fs, f1, b, 20);
                eprintln!("bass fs {fs} f1 {f1} B {b:.0e}: K {} a {:+.4} worst {err:.3} c", f.sections, f.a);
                assert!(err <= 1.0, "fs {fs} f1 {f1} B {b}: {f:?} loop {err}");
                assert!((err - design).abs() < 0.1, "design {design} vs loop {err}");
            }
        }
    }

    #[test]
    fn piano_partials_match_the_formula() {
        // piano, 30 partials, equal weights. Within 1 cent: 55 Hz and 110 Hz at every rate, and 440 Hz at 96 kHz. The
        // lowest note (about 3.4 cents) and 440 Hz at 44.1/48 kHz (about 2.6 and 2.0) are the reached limit of an
        // identical first-order cascade at 30 partials; they are checked at those values.
        for &fs in &[44100.0, 48000.0, 96000.0] {
            for &(f1, b, bound) in &[(27.5, 1e-3, 4.0), (55.0, 4e-4, 1.0), (110.0, 2e-4, 1.0), (440.0, 1e-4, 3.0)] {
                let bound = if f1 == 440.0 && fs > 90000.0 { 1.0 } else { bound };
                let (f, err, design) = best_design(fs, f1, b, 30);
                eprintln!("piano fs {fs} f1 {f1} B {b:.0e}: K {} a {:+.4} worst {err:.3} c", f.sections, f.a);
                assert!(err <= bound, "fs {fs} f1 {f1} B {b}: {f:?} loop {err}");
                assert!((err - design).abs() < 0.1, "design {design} vs loop {err}");
            }
        }
    }

    #[test]
    fn every_design_is_stable_and_f32_safe() {
        // the whole range, the extremes included: |a| <= 0.99 and the f32 runtime's impulse energy stays 1
        for &fs in &[44100.0, 96000.0] {
            for &f1 in &[27.5, 82.4, 440.0] {
                for &b in &[0.0, 1e-5, 1e-3, 3e-3] {
                    for k in [1usize, 8, 48, MAX_SECTIONS] {
                        let n = 30;
                        let w = targets(fs, f1, b, n);
                        for f in [fit(k, &w, &vec![0.0; n]), fit_partials(k, &w, &vec![0.0; n])] {
                            assert!(f.a.abs() <= A_LIMIT + 1e-12 && f.a <= 0.0, "{f:?}");
                            if f.max_cents.is_finite() {
                                let mut d = Dispersion::new(&f);
                                let mut e = 0.0f64;
                                for i in 0..50_000 {
                                    let y = d.tick(if i == 0 { 1.0 } else { 0.0 });
                                    assert!(y.is_finite());
                                    e += f64::from(y) * f64::from(y);
                                }
                                assert!((e - 1.0).abs() < 1e-3, "fs {fs} f1 {f1} B {b} K {k}: energy {e}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn zero_b_needs_no_dispersion() {
        let (fs, f1, n) = (48000.0, 220.0, 20);
        let z = choose_sections(MAX_SECTIONS, 0.5, &targets(fs, f1, 0.0, n), &vec![0.0; n]);
        assert_eq!(z.sections, 1);
        assert!(z.max_cents < 0.5 && z.a.abs() < 0.2, "{z:?}");
        assert_eq!(fit(0, &targets(fs, f1, 1e-4, n), &vec![0.0; n]).sections, 0);
    }

    #[test]
    fn choose_sections_takes_the_smallest_that_meets_the_tolerance() {
        let (fs, f1, b, n) = (48000.0, 330.0, 6e-4, 20);
        let w = targets(fs, f1, b, n);
        let other = vec![0.0; n];
        assert_eq!(choose_sections(MAX_SECTIONS, 1e9, &w, &other).sections, 1);
        let f = choose_sections(MAX_SECTIONS, 1.0, &w, &other);
        assert!(f.max_cents <= 1.0, "{f:?}");
        assert!(f.sections > 1 && fit(f.sections - 1, &w, &other).max_cents > 1.0, "{f:?}");
    }

    // ---- second-order cascade --------------------------------------------------------------------------------

    /// Independent measure of a second-order design: the cascade's unwrapped phase from the *rounded* lattice
    /// coefficients converted to direct form and evaluated as complex polynomials on a dense grid (the phase of
    /// every section unwrapped by continuity), not from the design's pole formulas.
    struct SweepPhase {
        step: f64,
        table: Vec<f64>,
        sections: Vec<(f64, f64)>,
    }

    impl SweepPhase {
        fn new(f: &BiquadFit, wmax: f64) -> Self {
            let sections: Vec<(f64, f64)> = (0..f.sections).map(|j| f.direct(j)).collect();
            let step = 4e-5;
            let n = (wmax / step) as usize + 3;
            let mut table = Vec::with_capacity(n);
            let mut prev = vec![0.0f64; sections.len()];
            let mut total = 0.0;
            for i in 0..n {
                let w = step * i as f64;
                let mut t = 0.0;
                for (s, &(a1, a2)) in sections.iter().enumerate() {
                    let raw = Self::section_phase(a1, a2, w);
                    // unwrap against the previous grid point
                    let mut d = raw - prev[s];
                    d -= TWO_PI * libm::round(d / TWO_PI);
                    prev[s] += d;
                    t += prev[s];
                }
                total = t;
                table.push(total);
            }
            let _ = total;
            Self { step, table, sections }
        }

        /// Phase `-arg H` of one section at `w`, in `(-pi, pi]`.
        fn section_phase(a1: f64, a2: f64, w: f64) -> f64 {
            let (c1, s1) = (libm::cos(w), -libm::sin(w));
            let (c2, s2) = (libm::cos(2.0 * w), -libm::sin(2.0 * w));
            let (nr, ni) = (a2 + a1 * c1 + c2, a1 * s1 + s2);
            let (dr, di) = (1.0 + a1 * c1 + a2 * c2, a1 * s1 + a2 * s2);
            let (hr, hi) = (nr * dr + ni * di, ni * dr - nr * di);
            -libm::atan2(hi, hr)
        }

        /// Unwrapped phase delay `Phi(x)`: the table's value at the grid point below, plus the exact step from it.
        fn phi(&self, x: f64) -> f64 {
            let i = (x / self.step) as usize;
            let w0 = self.step * i as f64;
            let mut t = 0.0;
            for &(a1, a2) in &self.sections {
                let p0 = Self::section_phase(a1, a2, w0);
                let p1 = Self::section_phase(a1, a2, x);
                let mut d = p1 - p0;
                d -= TWO_PI * libm::round(d / TWO_PI);
                t += d;
            }
            self.table[i] + t
        }
    }

    /// Cents error of partials 1..=n of a lossless loop of a pure line plus the design, the line pinned so partial 1
    /// is exact; roots by bisection on the independently measured phase.
    fn biquad_loop_cents(f: &BiquadFit, fs: f64, f1: f64, b: f64, n: usize) -> Vec<f64> {
        let w = targets(fs, f1, b, n);
        let sweep = SweepPhase::new(f, 1.05 * w[n - 1]);
        let line = (TWO_PI - sweep.phi(w[0])) / w[0];
        (1..=n)
            .map(|j| {
                let g = |x: f64| x * line + sweep.phi(x) - TWO_PI * j as f64;
                let (mut lo, mut hi) = (0.96 * w[j - 1], 1.04 * w[j - 1]);
                assert!(g(lo) < 0.0 && g(hi) > 0.0, "partial {j} not bracketed");
                for _ in 0..60 {
                    let m = 0.5 * (lo + hi);
                    if g(m) < 0.0 {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                1200.0 * libm::log2(0.5 * (lo + hi) / w[j - 1])
            })
            .collect()
    }

    fn worst(c: &[f64]) -> f64 {
        c[1..].iter().fold(0.0f64, |m, e| m.max(e.abs()))
    }

    #[test]
    fn lattice_section_is_the_direct_form_allpass() {
        // the runtime lattice against the difference equation of (a2 + a1 z^-1 + z^-2) / (1 + a1 z^-1 + a2 z^-2)
        let mut fit = BiquadFit::NONE;
        fit.sections = 3;
        for (j, &(r, th)) in [(0.9f64, 0.4f64), (0.99, 0.02), (0.5, 2.0)].iter().enumerate() {
            let (k1, k2) = lattice(r, th);
            fit.k1[j] = k1;
            fit.k2[j] = k2;
        }
        let mut d = BiquadDispersion::new(&fit);
        // direct form, f64, the three sections in cascade
        let coef: Vec<(f64, f64)> = (0..3).map(|j| fit.direct(j)).collect();
        let mut hist = vec![[0.0f64; 4]; 3]; // x1, x2, y1, y2
        for n in 0..4000 {
            let x = if n == 0 { 1.0 } else { 0.0 };
            let mut v = x;
            for (s, &(a1, a2)) in coef.iter().enumerate() {
                let h = &mut hist[s];
                let y = a2 * v + a1 * h[0] + h[1] - a1 * h[2] - a2 * h[3];
                h[1] = h[0];
                h[0] = v;
                h[3] = h[2];
                h[2] = y;
                v = y;
            }
            let y = f64::from(d.tick(x as f32));
            assert!((y - v).abs() < 2e-5, "n {n}: lattice {y} direct {v}");
        }
        // the design's own poles agree with the coefficients: r^2 = -k2 and the phase delay formulas
        let (p, _) = fit.delays(0.1);
        let sweep = SweepPhase::new(&fit, 0.2);
        assert!((p * 0.1 - sweep.phi(0.1)).abs() < 1e-9, "{} vs {}", p * 0.1, sweep.phi(0.1));
    }

    #[test]
    fn biquad_targets_bass_and_piano() {
        // (fs, f1, B, N, max sections, bound in cents): the loop-phase measure from the rounded coefficients
        let mut worst_all: f64 = 0.0;
        for &fs in &[44100.0, 48000.0, 96000.0] {
            for &(f1, b, n, cap, bound) in &[
                (41.2, 1e-4, 20usize, 8usize, 0.5),
                (41.2, 5e-4, 20, 8, 0.5),
                (98.0, 1e-4, 20, 8, 0.5),
                (98.0, 5e-4, 20, 8, 0.5),
                (27.5, 1e-3, 30, 16, 1.0),
                (55.0, 4e-4, 30, 16, 1.0),
                (110.0, 2e-4, 30, 16, 1.0),
                (220.0, 1.5e-4, 30, 16, 1.0),
                (440.0, 1e-4, 30, 16, 1.0),
            ] {
                let w = targets(fs, f1, b, n);
                let other = vec![0.0; n];
                let f = fit_biquads(cap, 0.5 * bound, &w, &other);
                let c = biquad_loop_cents(&f, fs, f1, b, n);
                let err = worst(&c);
                eprintln!(
                    "biquad fs {fs} f1 {f1} B {b:.0e} N {n}: K {} ({} mults) worst {err:.3} c (design {:.3}) delay0 {:.1} of {:.1} samples, max pole {:.5}",
                    f.sections,
                    f.multiplies(),
                    f.max_cents,
                    f.delay0,
                    fs / f1,
                    f.max_pole_radius()
                );
                assert!(f.sections <= cap, "fs {fs} f1 {f1} B {b}: {} sections", f.sections);
                assert!(err <= bound, "fs {fs} f1 {f1} B {b}: loop {err} c, {f:?}");
                assert!((err - f.max_cents).abs() < 0.05, "design {} vs loop {err}", f.max_cents);
                worst_all = worst_all.max(err);
            }
        }
        assert!(worst_all <= 1.0);
    }

    #[test]
    fn biquad_designs_are_stable_and_f32_safe() {
        // every design over the range: all poles inside the unit circle (margin), the f32 lattice's impulse
        // response has energy 1 (allpass) and decays, and delay0 is the measured phase delay at the fundamental
        for &fs in &[44100.0, 96000.0] {
            for &(f1, b) in &[(27.5, 1e-3), (41.2, 5e-4), (110.0, 2e-4), (440.0, 1e-4)] {
                let n = 24;
                let w = targets(fs, f1, b, n);
                let f = fit_biquads(MAX_BIQUADS, 0.3, &w, &vec![0.0; n]);
                assert!(f.max_cents.is_finite() && f.max_cents <= 1.0, "{f:?}");
                let margin = 1.0 - f.max_pole_radius();
                assert!(margin >= 4e-4, "fs {fs} f1 {f1}: margin {margin}");
                for j in 0..f.sections {
                    assert!(f.k1[j].abs() < 1.0 && f.k2[j].abs() < 1.0, "section {j}: {} {}", f.k1[j], f.k2[j]);
                }
                let mut d = BiquadDispersion::new(&f);
                let (mut e, mut tail) = (0.0f64, 0.0f64);
                for i in 0..400_000 {
                    let y = d.tick(if i == 0 { 1.0 } else { 0.0 });
                    assert!(y.is_finite());
                    e += f64::from(y) * f64::from(y);
                    if i >= 390_000 {
                        tail = tail.max(f64::from(y).abs());
                    }
                }
                assert!((e - 1.0).abs() < 2e-3, "fs {fs} f1 {f1}: energy {e}");
                assert!(tail < 1e-4, "fs {fs} f1 {f1}: still ringing {tail}");
                let sweep = SweepPhase::new(&f, 1.2 * w[0]);
                let measured = sweep.phi(w[0]) / w[0];
                assert!((measured - f.delay0).abs() < 1e-6 * f.delay0.max(1.0), "delay0 {} vs {measured}", f.delay0);
            }
        }
    }

    #[test]
    fn biquad_design_follows_the_other_filters_and_refits() {
        // a loss-filter-like delay across the partials (3 samples at the fundamental falling to 1.5)
        let (fs, f1, b, n) = (48000.0, 82.4, 3e-4, 24);
        let w = targets(fs, f1, b, n);
        let other: Vec<f64> = w.iter().map(|&x| 1.5 + 1.5 / (1.0 + 20.0 * x)).collect();
        let f = fit_biquads(8, 0.3, &w, &other);
        assert!(f.max_cents <= 0.3 && f.sections <= 8, "{f:?}");
        let mut c = vec![0.0; n];
        assert_eq!(biquad_partial_cents(&f, &w, &other, &mut c), n);
        assert!(c[0].abs() < 1e-9 && worst(&c) <= 0.3 + 1e-9);
        // a 2% pitch change from the old design: a refit reaches the tolerance in few steps
        let w2 = targets(fs, f1 * 1.02, b, n);
        let other2: Vec<f64> = w2.iter().map(|&x| 1.5 + 1.5 / (1.0 + 20.0 * x)).collect();
        let g = refit_biquads(&f, &w2, &other2);
        assert!(g.max_cents <= 0.5 && g.sections == f.sections, "{g:?}");
        // no stiffness, no sections; one partial or none, nothing
        let z = fit_biquads(8, 0.5, &targets(fs, 220.0, 0.0, 20), &vec![0.0; 20]);
        assert_eq!(z.sections, 0);
        assert_eq!(fit_biquads(8, 0.5, &w[..1], &other[..1]).sections, 0);
        assert_eq!(fit_biquads(0, 0.0, &w, &other).sections, 0);
    }

    #[test]
    fn biquad_cascade_is_cheaper_than_first_order() {
        // the measure that matters for many voices: multiplies per sample for the same accuracy
        let (fs, f1, b, n) = (44100.0, 110.0, 2e-4, 30);
        let w = targets(fs, f1, b, n);
        let (_, err1, _) = best_design(fs, f1, b, n);
        let (first, ..) = best_design(fs, f1, b, n);
        let f = fit_biquads(16, 0.5, &w, &vec![0.0; n]);
        eprintln!("piano 110 Hz: first order K {} ({} mults, {err1:.3} c); second order K {} ({} mults, {:.3} c)",
            first.sections, 2 * first.sections, f.sections, f.multiplies(), f.max_cents);
        assert!(f.multiplies() * 4 <= 2 * first.sections, "{} vs {}", f.multiplies(), 2 * first.sections);
    }
}
