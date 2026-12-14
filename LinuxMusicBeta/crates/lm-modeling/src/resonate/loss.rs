//! Frequency-dependent loss for a string loop, fitted to a `T60(f)` target (docs 4.4).
//!
//! The loop filter is a gain `g` and a one-pole lowpass with unity DC gain, `H(z) = g (1 - p) / (1 - p z^-1)`
//! (Smith, *Physical Audio Signal Processing*, loop filter design; Valimaki and Tolonen, JAES 46(9), 1998; the
//! fit is the weighted-least-squares form of Bank and Valimaki, IEEE SPL 10(1), 2003: for a given `p` the best
//! `g` is closed form, `p` is searched). The fit is on the per-round-trip decay of each partial: every partial
//! goes round the loop once per period of the fundamental, so a partial with a `T60_k` loses
//! `exp(-6.9078 / (T60_k f_1))` per pass.
//!
//! Numerics: designed in `f64`, rounded once to `f32` with the DC gain kept below 1 after the rounding (a gain
//! `g` closer to 1 than `2^-20` cannot be resolved in `f32`, so `1 - g` is floored there).

use crate::numeric::flush;
use core::f64::consts::PI;

/// `ln(1000)`: 60 dB as a natural-log amplitude ratio.
pub const LN_1000: f64 = 6.907_755_278_982_137;

/// Smallest `1 - g` the loop gain may have (what `f32` can hold: 2^-20).
pub const MIN_LOSS: f64 = 1.0 / 1_048_576.0;

/// Most points of a [`T60Curve`].
pub const T60_POINTS: usize = 8;

/// `T60(f)` as up to 8 points `(Hz, seconds)`, ascending in Hz; log-log interpolation between them and flat
/// beyond the ends. Plain `Copy` data, `const`-constructible for preset constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct T60Curve {
    hz: [f32; T60_POINTS],
    s: [f32; T60_POINTS],
    n: u8,
}

impl T60Curve {
    /// The same T60 at every frequency.
    pub const fn constant(seconds: f32) -> Self {
        let mut hz = [0.0; T60_POINTS];
        let mut s = [0.0; T60_POINTS];
        hz[0] = 1.0;
        s[0] = seconds;
        Self { hz, s, n: 1 }
    }

    /// Two points.
    pub const fn two_point(hz_a: f32, s_a: f32, hz_b: f32, s_b: f32) -> Self {
        let mut hz = [0.0; T60_POINTS];
        let mut s = [0.0; T60_POINTS];
        hz[0] = hz_a;
        s[0] = s_a;
        hz[1] = hz_b;
        s[1] = s_b;
        Self { hz, s, n: 2 }
    }

    /// From ascending `(Hz, seconds)` points (at most 8 are kept).
    pub const fn from_points(points: &[(f32, f32)]) -> Self {
        let mut hz = [0.0; T60_POINTS];
        let mut s = [0.0; T60_POINTS];
        let mut i = 0;
        while i < points.len() && i < T60_POINTS {
            hz[i] = points[i].0;
            s[i] = points[i].1;
            i += 1;
        }
        Self { hz, s, n: i as u8 }
    }

    /// T60 in seconds at `hz`.
    pub fn at(&self, hz: f64) -> f64 {
        let n = self.n as usize;
        if n == 0 {
            return 1.0;
        }
        if n == 1 || hz <= f64::from(self.hz[0]) {
            return f64::from(self.s[0]);
        }
        if hz >= f64::from(self.hz[n - 1]) {
            return f64::from(self.s[n - 1]);
        }
        let mut i = 1;
        while i < n - 1 && hz > f64::from(self.hz[i]) {
            i += 1;
        }
        let (f0, f1) = (f64::from(self.hz[i - 1]), f64::from(self.hz[i]));
        let (t0, t1) = (f64::from(self.s[i - 1]), f64::from(self.s[i]));
        let u = libm::log(hz / f0) / libm::log(f1 / f0);
        libm::exp(libm::log(t0) + u * (libm::log(t1) - libm::log(t0)))
    }

    /// The points `(Hz, seconds)` of the curve, ascending.
    pub fn points(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.hz.iter().copied().zip(self.s.iter().copied()).take(self.n as usize)
    }

    /// The curve with `f(hz, t60)` applied at its own points and at the extra frequencies `extra` (the union is
    /// kept ascending; at most [`T60_POINTS`] points, the extras are dropped first when they do not fit). Used
    /// to bend a curve by a smooth law of frequency (age) without losing the law between the original points.
    pub fn mapped(&self, extra: &[f32], f: impl Fn(f32, f32) -> f32) -> Self {
        let mut pts: [(f32, bool); 2 * T60_POINTS] = [(0.0, false); 2 * T60_POINTS];
        let mut m = 0;
        for (hz, _) in self.points() {
            pts[m] = (hz, true);
            m += 1;
        }
        let mut room = T60_POINTS.saturating_sub(m);
        for &e in extra {
            if room == 0 {
                break;
            }
            if !self.points().any(|(h, _)| (h / e - 1.0).abs() < 0.02) && e > 0.0 {
                pts[m] = (e, false);
                m += 1;
                room -= 1;
            }
        }
        pts[..m].sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Self { hz: [0.0; T60_POINTS], s: [0.0; T60_POINTS], n: m as u8 };
        for i in 0..m {
            let hz = pts[i].0;
            out.hz[i] = hz;
            out.s[i] = f(hz, self.at(f64::from(hz)) as f32).max(1e-3);
        }
        out
    }

    /// Scale every T60 (the "strings new .. old" control scales the HF end only through the points).
    pub fn scaled(mut self, k: f32) -> Self {
        for v in &mut self.s {
            *v *= k;
        }
        self
    }
}

/// Gain per loop pass for a partial whose T60 is `t60` seconds, when a pass takes one period of the sounding
/// fundamental `f1` (every partial goes round the same loop once per `1 / f1`).
pub fn period_gain(f1: f64, t60: f64) -> f64 {
    libm::exp(-LN_1000 / (t60 * f1))
}

/// `-ln |H|` of the unity-DC one-pole `(1 - p) / (1 - p z^-1)` at `w` (>= 0).
pub fn onepole_loss_nepers(p: f64, w: f64) -> f64 {
    0.5 * libm::log(1.0 - 2.0 * p * libm::cos(w) + p * p) - libm::log(1.0 - p)
}

/// Phase delay (samples) of the one-pole `1 / (1 - p z^-1)` at `w`.
pub fn onepole_phase_delay(p: f64, w: f64) -> f64 {
    if w < 1e-9 {
        return p / (1.0 - p);
    }
    libm::atan2(p * libm::sin(w), 1.0 - p * libm::cos(w)) / w
}

/// Group delay (samples) of the one-pole at `w`.
pub fn onepole_group_delay(p: f64, w: f64) -> f64 {
    let c = libm::cos(w);
    (p * c - p * p) / (1.0 - 2.0 * p * c + p * p)
}

/// The result of a loss fit: a gain and two cascaded one-poles (`p[1] = 0` is a single pole).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LossFit {
    /// Loop gain at DC, `0 < g < 1`.
    pub g: f64,
    /// The two one-pole coefficients, each `0 <= p < 1`.
    pub p: [f64; 2],
    /// RMS relative error of the T60 over the fitted partials (0.05 = 5%).
    pub rms_rel_err: f64,
}

impl LossFit {
    /// Loss in nepers of the whole filter at `w`.
    pub fn nepers(&self, w: f64) -> f64 {
        -libm::log(self.g) + onepole_loss_nepers(self.p[0], w) + onepole_loss_nepers(self.p[1], w)
    }

    /// Phase delay in samples of the poles at `w`.
    pub fn phase_delay(&self, w: f64) -> f64 {
        onepole_phase_delay(self.p[0], w) + onepole_phase_delay(self.p[1], w)
    }

    /// T60 in seconds the fit gives for a partial at the angular frequency `w` (rad/sample) in a loop whose
    /// round trip is one period of `f1`.
    pub fn t60_at(&self, f1: f64, w: f64) -> f64 {
        LN_1000 / (f1 * self.nepers(w))
    }
}

/// Fit `g` and the two poles to the per-pass gains `targets[k] = (w_k, G_k)` (`w` rad/sample, `G` in `(0, 1)`,
/// at most 64 of them), with the poles limited to `p_max`. Minimises the squared relative error of the per-pass
/// loss in nepers (equal to the relative error of the T60). Needs at least one target.
pub fn fit_loss(targets: &[(f64, f64)], p_max: f64) -> LossFit {
    fit_loss_weighted(targets, &[1.0; 64], p_max)
}

/// [`fit_loss`] with a weight per target (`weights[k] >= 0`, the share of the squared relative error that target
/// carries; all ones is `fit_loss` bit for bit). A weight that fades to zero takes a partial out of the fit
/// continuously, where dropping it outright moves the fit (and the T60 of every other partial) in a step.
pub fn fit_loss_weighted(targets: &[(f64, f64)], weights: &[f64], p_max: f64) -> LossFit {
    let mut lk = [0.0f64; 64];
    let n = targets.len().min(64);
    for k in 0..n {
        lk[k] = (-libm::log(targets[k].1.clamp(1e-12, 1.0 - 1e-12))).max(1e-9);
    }
    // the loss of one pole at every target (`onepole_loss_nepers`, with the cosines and the `ln(1 - p)` shared:
    // identical values, the same operations in the same order)
    let mut cw = [0.0f64; 64];
    for k in 0..n {
        cw[k] = libm::cos(targets[k].0);
    }
    let pole_loss = |p: f64, out: &mut [f64; 64]| {
        let l1p = libm::log(1.0 - p);
        for k in 0..n {
            out[k] = 0.5 * libm::log(1.0 - 2.0 * p * cw[k] + p * p) - l1p;
        }
    };
    let weight = {
        let mut om = [0.0f64; 64];
        for k in 0..n {
            om[k] = weights[k].max(0.0) / (lk[k] * lk[k]);
        }
        om
    };
    // the cost of a pair of poles given their per-target losses
    let eval = |m1: &[f64; 64], m2: &[f64; 64]| -> (f64, f64) {
        let (mut num, mut den) = (0.0, 0.0);
        let mut mu = [0.0f64; 64];
        for k in 0..n {
            mu[k] = m1[k] + m2[k];
            num += weight[k] * (lk[k] - mu[k]);
            den += weight[k];
        }
        let lambda = (num / den).max(MIN_LOSS * 1.5);
        let mut cost = 0.0;
        for k in 0..n {
            let m = lambda + mu[k];
            let e = (m - lk[k]) / lk[k];
            cost += weights[k].max(0.0) * e * e;
        }
        (cost, lambda)
    };
    let p_max = p_max.clamp(0.0, 0.9995);
    const STEPS: usize = 24;
    let at = |i: usize| {
        let u = i.min(STEPS) as f64 / STEPS as f64;
        p_max * u * u
    };
    // scan pairs p1 <= p2 on a grid denser near 0
    let mut grid = [[0.0f64; 64]; STEPS + 1];
    for (i, row) in grid.iter_mut().enumerate() {
        pole_loss(at(i), row);
    }
    let (mut bi, mut bj, mut bc) = (0usize, 0usize, f64::INFINITY);
    for i in 0..=STEPS {
        for j in i..=STEPS {
            let (c, _) = eval(&grid[i], &grid[j]);
            if c < bc {
                bc = c;
                bi = i;
                bj = j;
            }
        }
    }
    let (mut p1, mut p2) = (at(bi), at(bj));
    let (mut m1, mut m2) = (grid[bi], grid[bj]);
    let gr = 0.618_033_988_749_894_9;
    for _round in 0..3 {
        for which in 0..2 {
            let cur = if which == 0 { p1 } else { p2 };
            let idx = |p: f64| (libm::sqrt(p / p_max.max(1e-12)) * STEPS as f64) as usize;
            let k = idx(cur);
            let (mut lo, mut hi) = (at(k.saturating_sub(1)), at(k + 1));
            let mut ma = [0.0f64; 64];
            let mut mb = [0.0f64; 64];
            for _ in 0..30 {
                let x1 = hi - gr * (hi - lo);
                let x2 = lo + gr * (hi - lo);
                pole_loss(x1, &mut ma);
                pole_loss(x2, &mut mb);
                let (c1, c2) = if which == 0 { (eval(&ma, &m2).0, eval(&mb, &m2).0) } else { (eval(&m1, &ma).0, eval(&m1, &mb).0) };
                if c1 < c2 {
                    hi = x2;
                } else {
                    lo = x1;
                }
            }
            let x = 0.5 * (lo + hi);
            let mut mx = [0.0f64; 64];
            pole_loss(x, &mut mx);
            let better = if which == 0 { eval(&mx, &m2).0 <= eval(&m1, &m2).0 } else { eval(&m1, &mx).0 <= eval(&m1, &m2).0 };
            if better {
                if which == 0 {
                    p1 = x;
                    m1 = mx;
                } else {
                    p2 = x;
                    m2 = mx;
                }
            }
        }
    }
    let (cost, lambda) = eval(&m1, &m2);
    LossFit { g: libm::exp(-lambda).min(1.0 - MIN_LOSS), p: [p1, p2], rms_rel_err: libm::sqrt(cost / weights[..n].iter().map(|w| w.max(0.0)).sum::<f64>().max(1e-12)) }
}

/// The largest pole for which one pole's phase delay at `w1` stays within `max_delay` samples.
pub fn max_pole_for_delay(w1: f64, max_delay: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 0.9995);
    if onepole_phase_delay(hi, w1) <= max_delay {
        return hi;
    }
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if onepole_phase_delay(mid, w1) <= max_delay {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// The runtime loop filter: gain (slewed, for damping) times two unity-DC one-poles.
#[derive(Clone, Copy, Debug)]
pub struct LossFilter {
    g_now: f32,
    g_target: f32,
    slew: f32,
    p: [f32; 2],
    b: [f32; 2],
    y1: [f32; 2],
}

impl LossFilter {
    /// From a fit; `rate_hz` the sample rate (the gain glides with a 2 ms time constant).
    pub fn new(fit: &LossFit, rate_hz: f64) -> Self {
        let mut f = Self { g_now: 0.0, g_target: 0.0, slew: 0.0, p: [0.0; 2], b: [1.0; 2], y1: [0.0; 2] };
        f.set(fit, rate_hz);
        f.g_now = f.g_target;
        f
    }

    /// New coefficients, keeping the state; the gain glides to its new value.
    pub fn set(&mut self, fit: &LossFit, rate_hz: f64) {
        for i in 0..2 {
            self.p[i] = fit.p[i] as f32;
            self.b[i] = 1.0 - self.p[i];
        }
        self.g_target = (fit.g as f32).min((1.0 - MIN_LOSS) as f32);
        self.slew = (1.0 - libm::exp(-1.0 / (0.002 * rate_hz))) as f32;
    }

    /// The gain the loop settles to (damping multiplies it).
    pub fn set_gain_target(&mut self, g: f32) {
        self.g_target = g.min((1.0 - MIN_LOSS) as f32);
    }

    /// The DC gain after rounding to `f32`, in `f64` (must stay below 1).
    pub fn dc_gain(&self) -> f64 {
        let mut g = f64::from(self.g_target);
        for i in 0..2 {
            g *= f64::from(self.b[i]) / (1.0 - f64::from(self.p[i]));
        }
        g
    }

    /// Silence the state (the gain is kept).
    pub fn reset(&mut self) {
        self.y1 = [0.0; 2];
        self.g_now = self.g_target;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        self.g_now += (self.g_target - self.g_now) * self.slew;
        let y0 = flush(self.b[0] * (self.g_now * x) + self.p[0] * self.y1[0]);
        self.y1[0] = y0;
        let y1 = flush(self.b[1] * y0 + self.p[1] * self.y1[1]);
        self.y1[1] = y1;
        y1
    }
}

/// Two pi.
pub const TWO_PI: f64 = 2.0 * PI;

#[cfg(test)]
mod tests {
    use super::*;

    fn targets_from(curve: &T60Curve, f1: f64, fs: f64, n: usize) -> Vec<(f64, f64)> {
        (1..=n)
            .map(|k| {
                let f = f1 * k as f64;
                (TWO_PI * f / fs, period_gain(f1, curve.at(f)))
            })
            .collect()
    }

    #[test]
    fn t60_curve_interpolates_log_log_and_clamps() {
        let c = T60Curve::two_point(100.0, 8.0, 3200.0, 0.5);
        assert!((c.at(100.0) - 8.0).abs() < 1e-9);
        assert!((c.at(3200.0) - 0.5).abs() < 1e-9);
        assert!((c.at(10.0) - 8.0).abs() < 1e-9 && (c.at(20000.0) - 0.5).abs() < 1e-9);
        // geometric midpoint in frequency gives the geometric mean of the T60s
        assert!((c.at(565.685_424_949) - 2.0).abs() < 1e-6);
        assert_eq!(T60Curve::constant(3.0).at(1234.0), 3.0);
    }

    #[test]
    fn fit_recovers_a_model_curve_exactly() {
        // targets generated by the filter family itself
        let fit0 = LossFit { g: 0.9985, p: [0.35, 0.0], rms_rel_err: 0.0 };
        let fs = 48000.0;
        let f1 = 110.0;
        let t: Vec<(f64, f64)> = (1..=20)
            .map(|k| {
                let w = TWO_PI * f1 * k as f64 / fs;
                let nep = fit0.nepers(w);
                (w, libm::exp(-nep))
            })
            .collect();
        let fit = fit_loss(&t, 0.95);
        assert!(fit.rms_rel_err < 1e-2, "{fit:?}");
        for k in [1usize, 5, 10, 20] {
            let w = TWO_PI * f1 * k as f64 / fs;
            assert!((fit.t60_at(f1, w) / fit0.t60_at(f1, w) - 1.0).abs() < 1e-2);
        }
    }

    #[test]
    fn fit_t60_per_partial_within_target_for_physical_curves() {
        // T60 = 1 / (1/t0 + (f/fc)^2 / t1): constant-rate plus frequency-squared loss; two poles follow it
        let fs = 48000.0;
        for &(f1, t0) in &[(41.2, 12.0), (110.0, 6.0), (440.0, 3.0), (1000.0, 1.5)] {
            let nmax = ((0.45 * fs / f1) as usize).min(20);
            let t60 = |f: f64| 1.0 / (1.0 / t0 + (f / 900.0) * (f / 900.0) / 3.0);
            let t: Vec<(f64, f64)> =
                (1..=nmax).map(|k| (TWO_PI * f1 * k as f64 / fs, period_gain(f1, t60(f1 * k as f64)))).collect();
            let fit = fit_loss(&t, max_pole_for_delay(TWO_PI * f1 / fs, 0.125 * fs / f1));
            for k in 1..=nmax {
                let f = f1 * k as f64;
                if t60(f) < 0.02 {
                    continue; // inaudible in a tenth of a blink
                }
                let got = fit.t60_at(f1, TWO_PI * f / fs);
                let tol = if k <= 10 { 0.10 } else { 0.25 };
                // the highest fundamentals only see 20 partials up to 0.45 fs: allow their ends more
                let tol = if f1 >= 1000.0 { tol + 0.3 } else { tol };
                assert!((got / t60(f) - 1.0).abs() < tol, "f1 {f1} k {k}: {got} vs {}", t60(f));
            }
            assert!(fit.g < 1.0 - MIN_LOSS * 0.99);
        }
    }

    #[test]
    fn dc_gain_stays_below_one_after_f32_rounding() {
        for &(g, p) in &[(0.999999f64, 0.0), (0.99999, 0.3), (1.0 - 1e-6, 0.999), (0.5, 0.001), (0.9999, 0.9)] {
            let f = LossFilter::new(&LossFit { g, p: [p, 0.0], rms_rel_err: 0.0 }, 48000.0);
            assert!(f.dc_gain() < 1.0, "{g} {p}: {}", f.dc_gain());
        }
    }

    #[test]
    fn filter_decays_and_is_denormal_safe() {
        let mut f = LossFilter::new(&LossFit { g: 0.99, p: [0.4, 0.0], rms_rel_err: 0.0 }, 48000.0);
        let mut y = f.tick(1.0);
        let mut last = y.abs();
        for _ in 0..20000 {
            y = f.tick(0.0);
            assert!(y.abs() <= last + 1e-12 || y.abs() < 1e-3);
            last = y.abs().max(0.0);
        }
        assert_eq!(y, 0.0, "flushed to exact zero, not denormal");
        // DC through the filter settles to the DC gain
        let mut f = LossFilter::new(&LossFit { g: 0.9, p: [0.5, 0.0], rms_rel_err: 0.0 }, 48000.0);
        let mut y = 0.0;
        for _ in 0..5000 {
            y = f.tick(1.0);
        }
        assert!((f64::from(y) - 0.9).abs() < 1e-5);
    }

    #[test]
    fn pole_limit_bounds_the_phase_delay() {
        let w1 = TWO_PI * 2000.0 / 48000.0;
        let p = max_pole_for_delay(w1, 2.0);
        assert!((onepole_phase_delay(p, w1) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn group_delay_is_the_phase_derivative() {
        let (p, w, h) = (0.4, 0.5, 1e-6);
        let ph = |w: f64| onepole_phase_delay(p, w) * w;
        assert!(((ph(w + h) - ph(w - h)) / (2.0 * h) - onepole_group_delay(p, w)).abs() < 1e-6);
    }
}
