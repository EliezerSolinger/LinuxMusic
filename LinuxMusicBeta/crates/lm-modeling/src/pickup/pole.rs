//! The static nonlinearity of a magnetic pole (docs/pickup-simulation.md 1.3).
//!
//! A string at height `h` over a pole piece of radius `r` links a flux that follows the on-axis field of a magnetic
//! charge disc (the Horton and Moore picture): `phi(h) = 1 - h / sqrt(h^2 + r^2)`. The string's vertical
//! displacement `x` (towards the pole, positive) changes the height to `h = gap - x`. The map is normalised so that
//! its small-signal slope at the reference gap is 1 (so `magnet_gain` is in volts per m/s at that gap), and it
//! has a closed-form antiderivative, which is what first-order ADAA needs. Raising the pole (smaller gap) raises
//! the level and the even harmonics, as on a real instrument.
//!
//! **Contact.** A string cannot go through its pole. The height is floored by a smooth soft-max instead of a hard
//! clamp: `h(x) = h_min + d softplus((gap - x - h_min) / d)`, with a softness `d`. Its slope `sigma = -dh/dx` is the
//! logistic function of the same argument: 1 for a free string (exponentially close, so the rest point is the plain
//! map), 0 once the string is stuck against the pole. The flux the coil sees is `phi(h) sigma` (less the rest offset),
//! which is C-infinity: no kink where a hard clamp would have one, and that kink is where a clamped map aliased. The
//! antiderivative stays exact and closed-form, because the flux is the x-derivative of `sqrt(h^2 + r^2) - h`:
//! `d/dx (sqrt(h^2+r^2) - h) = -phi(h) dh/dx = phi(h) sigma`. Nothing is integrated numerically.

use crate::numeric::flush64;
use libm::sqrt;

/// The reference gap at which `magnet_gain` is the small-signal gain (3 mm: a typical set-up). **[guess]**
pub const REF_GAP_M: f64 = 0.003;

/// Lowest height the soft contact allows, as a fraction of the rest gap.
const H_MIN_FRAC: f64 = 0.05;
/// Softness of the contact (the width of the transition between free string and stuck string), as a fraction of
/// the rest gap. Smaller is a sharper contact; this one spans about 0.15 mm on a 3 mm gap. **[guess]**
const SOFT_FRAC: f64 = 0.05;

/// `exp(-z)` for `z >= EXP_FAST_FROM`: a degree-7 polynomial of the fractional power of two (relative error under
/// 1e-10; the value it multiplies is below 1e-3 and enters the flux added to terms of order one, so the effect is
/// below 1e-13) and an exponent built from the bits. Beyond `z = 37` the result is below the rounding of every
/// term it is added to and is exactly 0 there.
const EXP_FAST_FROM: f64 = 7.0;
#[inline]
fn exp_neg_fast(z: f64) -> f64 {
    if z > 37.0 {
        return 0.0;
    }
    let t = -z * core::f64::consts::LOG2_E;
    let k = (t + 0.5).floor();
    let f = (t - k) * core::f64::consts::LN_2;
    // Taylor of e^f on |f| <= ln(2)/2
    let p = 1.0 + f * (1.0 + f * (0.5 + f * (1.0 / 6.0 + f * (1.0 / 24.0 + f * (1.0 / 120.0 + f * (1.0 / 720.0 + f * (1.0 / 5040.0)))))));
    p * f64::from_bits(((k as i64 + 1023) as u64) << 52)
}

/// `ln(1 + e)` for `0 <= e < 1e-3`: the series to the cubic term (error below 1e-13 e)
#[inline]
fn log1p_small(e: f64) -> f64 {
    e * (1.0 - e * (0.5 - e * (1.0 / 3.0)))
}

/// The soft contact's `(softplus(z), logistic(z))` with `softplus = ln(1 + e^z)`, sharing one exponential: for a
/// free string (`z` large, the usual case) the exponential `e^-z` is tiny and both come from it by series
#[inline]
fn softplus_logistic(z: f64) -> (f64, f64) {
    if z >= EXP_FAST_FROM {
        let e = exp_neg_fast(z);
        (z + log1p_small(e), 1.0 / (1.0 + e))
    } else if z > 0.0 {
        let e = libm::exp(-z);
        (z + libm::log1p(e), 1.0 / (1.0 + e))
    } else {
        let e = libm::exp(z);
        (libm::log1p(e), e / (1.0 + e))
    }
}

/// A pole at one gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoleMap {
    gap: f64,
    r2: f64,
    norm: f64,
    h_min: f64,
    soft: f64,
    /// Rest height (the soft contact's value at `x = 0`).
    h0: f64,
    /// `sqrt(h0^2 + r^2) - h0`, the potential at rest.
    big0: f64,
    /// The flux offset that makes the flux zero at rest.
    phi0: f64,
    /// The pull's slope at rest, `r^2 / (h0^2 + r^2)^(3/2)`.
    s_rest: f64,
}

impl PoleMap {
    /// A pole of `radius_m` with the string at rest `gap_m` above it.
    pub fn new(gap_m: f64, radius_m: f64) -> Self {
        let gap = gap_m.max(1e-4);
        let r2 = (radius_m * radius_m).max(1e-10);
        let slope_ref = r2 / ((REF_GAP_M * REF_GAP_M + r2) * sqrt(REF_GAP_M * REF_GAP_M + r2));
        let mut p = Self {
            gap,
            r2,
            norm: 1.0 / slope_ref,
            h_min: H_MIN_FRAC * gap,
            soft: SOFT_FRAC * gap,
            h0: gap,
            big0: 0.0,
            phi0: 0.0,
            s_rest: 1.0,
        };
        let (h0, sigma0) = p.height(0.0);
        p.h0 = h0;
        p.big0 = p.big(h0);
        p.phi0 = p.phi(h0) * sigma0;
        p.s_rest = p.stiffness(h0);
        p
    }

    /// The rest gap in metres.
    pub fn gap(&self) -> f64 {
        self.gap
    }

    #[inline]
    fn phi(&self, h: f64) -> f64 {
        1.0 - h / sqrt(h * h + self.r2)
    }

    #[inline]
    fn big(&self, h: f64) -> f64 {
        sqrt(h * h + self.r2) - h
    }

    /// The height under the soft contact and its slope `sigma = -dh/dx` (1 free, 0 stuck).
    #[inline]
    fn height(&self, x: f64) -> (f64, f64) {
        let z = (self.gap - x - self.h_min) / self.soft;
        let (sp, sigma) = softplus_logistic(z);
        (self.h_min + self.soft * sp, sigma)
    }

    /// The soft contact's height at displacement `x`: compute it once per sample and pass it to the `_at` methods
    #[inline]
    pub fn contact_height(&self, x: f64) -> f64 {
        self.height(x).0
    }

    /// `r^2 / (h^2 + r^2)^(3/2)`, with one square root.
    #[inline]
    fn stiffness(&self, h: f64) -> f64 {
        let q = h * h + self.r2;
        self.r2 / (q * sqrt(q))
    }

    /// The flux change for displacement `x` (metres, towards the pole positive), in metres at unit slope. Zero at
    /// rest, C-infinity everywhere (see the module note on the contact).
    #[inline]
    pub fn flux(&self, x: f64) -> f64 {
        let (h, sigma) = self.height(x);
        self.norm * (self.phi(h) * sigma - self.phi0)
    }

    /// The antiderivative of [`PoleMap::flux`] in `x`, exact: `norm (big(h(x)) - big(h0)) - norm phi0 x`.
    #[inline]
    pub fn antiderivative(&self, x: f64) -> f64 {
        self.antiderivative_at(x, self.height(x).0)
    }

    /// [`PoleMap::antiderivative`] with the contact height `h` of `x` already computed
    #[inline]
    pub fn antiderivative_at(&self, x: f64, h: f64) -> f64 {
        self.norm * ((self.big(h) - self.big0) - self.phi0 * x)
    }

    /// The flux change of a horizontal offset `y` (across the pole axis) at vertical displacement `x`: second order
    /// in `y` (the string leaves the axis), zero at `y = 0`.
    #[inline]
    pub fn lateral(&self, x: f64, y: f64) -> f64 {
        self.lateral_at(self.height(x).0, y)
    }

    /// [`PoleMap::lateral`] with the contact height `h` already computed
    #[inline]
    pub fn lateral_at(&self, h: f64, y: f64) -> f64 {
        let q = h * h + self.r2;
        self.norm * (h / sqrt(q) - h / sqrt(q + y * y))
    }

    /// The pull slope relative to rest: `S(h)/S(gap) - 1` (0 at rest, positive when the string is nearer the pole).
    #[inline]
    pub fn pull_ratio(&self, x: f64) -> f64 {
        self.pull_ratio_at(self.height(x).0)
    }

    /// [`PoleMap::pull_ratio`] with the contact height `h` already computed
    #[inline]
    pub fn pull_ratio_at(&self, h: f64) -> f64 {
        self.stiffness(h) / self.s_rest - 1.0
    }
}

/// First-order antiderivative anti-aliasing state of one nonlinearity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adaa {
    x1: f64,
    f1: f64,
}

impl Adaa {
    /// Start from `x` (no output jump).
    pub fn start(&mut self, pole: &PoleMap, x: f64) {
        self.x1 = x;
        self.f1 = pole.antiderivative(x);
    }

    /// The anti-aliased flux for the new input `x`.
    #[inline]
    pub fn step(&mut self, pole: &PoleMap, x: f64) -> f64 {
        self.step_at(pole, x, pole.contact_height(x))
    }

    /// [`Adaa::step`] with the contact height `h` of `x` already computed
    #[inline]
    pub fn step_at(&mut self, pole: &PoleMap, x: f64, h: f64) -> f64 {
        let f = pole.antiderivative_at(x, h);
        let dx = x - self.x1;
        let y = if dx.abs() > 1e-10 { (f - self.f1) / dx } else { pole.flux(0.5 * (x + self.x1)) };
        self.x1 = x;
        // the stored antiderivative is a recursive state: no subnormal values
        self.f1 = flush64(f);
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_signal_slope_is_one_at_the_reference_gap() {
        let p = PoleMap::new(REF_GAP_M, 0.0024);
        let x = 1e-7;
        assert!((p.flux(x) / x - 1.0).abs() < 1e-3);
    }

    #[test]
    fn flux_is_zero_at_rest() {
        for gap in [0.002, 0.003, 0.008] {
            let p = PoleMap::new(gap, 0.0016);
            assert!(p.flux(0.0).abs() < 1e-12, "gap {gap}: {}", p.flux(0.0));
        }
    }

    #[test]
    fn antiderivative_matches_the_integral() {
        let p = PoleMap::new(0.004, 0.0024);
        let (a, b) = (0.0, 0.0015);
        let n = 20_000;
        let mut s = 0.0;
        for i in 0..n {
            let x = a + (b - a) * (i as f64 + 0.5) / n as f64;
            s += p.flux(x) * (b - a) / n as f64;
        }
        assert!((p.antiderivative(b) - p.antiderivative(a) - s).abs() < 1e-9 * 100.0);
    }

    #[test]
    fn antiderivative_is_exact_through_the_contact() {
        // driven well into the soft contact (x beyond gap - h_min): the flux is still the x-derivative of the
        // antiderivative, to the accuracy of a central difference
        let p = PoleMap::new(0.003, 0.0016);
        let eps = 1e-9;
        for i in 0..200 {
            let x = 0.002 + 0.0015 * f64::from(i) / 200.0 * 2.0; // 2.0 mm .. 3.5 mm: crosses the contact at ~2.85 mm
            let d = (p.antiderivative(x + eps) - p.antiderivative(x - eps)) / (2.0 * eps);
            let f = p.flux(x);
            assert!((d - f).abs() < 1e-4 * (1.0 + f.abs()), "x {x}: dF/dx {d} vs flux {f}");
        }
    }

    #[test]
    fn the_contact_stops_the_flux_and_has_no_kink() {
        let p = PoleMap::new(0.003, 0.0016);
        let slope = |x: f64| (p.flux(x + 1e-9) - p.flux(x - 1e-9)) / 2e-9;
        // the flux follows a free string and goes flat once the string is stuck on the pole
        let free = slope(0.001);
        // eight transition widths past the contact point (gap - h_min - 8 d = 4.05 mm), the string is held
        let stuck = slope(0.00405);
        assert!(stuck.abs() < 0.02 * free.abs(), "stuck slope {stuck} vs free {free}");
        // no kink: the slope itself is continuous across the contact (a hard clamp jumps it)
        let n = 50_000;
        let mut prev_slope = slope(0.0);
        let mut worst: f64 = 0.0;
        let step = 0.0045 / n as f64;
        for i in 1..=n {
            let x = step * i as f64;
            let s = slope(x);
            assert!(s.is_finite());
            worst = worst.max((s - prev_slope).abs());
            prev_slope = s;
        }
        // the slope changes by at most a small fraction of its free value per step
        assert!(worst < 0.5 * free.abs(), "largest slope change {worst} per step, free slope {free}");
    }

    #[test]
    fn pull_ratio_matches_the_direct_formula_away_from_the_contact() {
        // the cached rest stiffness and the square-root form equal the plain `r^2 / (h^2 + r^2)^(3/2)` ratio; the soft
        // height differs from the linear one by its exponential tail, which is below 1e-6 up to 0.8 mm from the rest point
        let (gap, r) = (0.003, 0.0016);
        let p = PoleMap::new(gap, r);
        let s = |h: f64| r * r / (h * h + r * r).powf(1.5);
        for x in [-0.001, -0.0004, 0.0004, 0.0008] {
            let direct = s(gap - x) / s(gap) - 1.0;
            assert!((p.pull_ratio(x) - direct).abs() < 1e-6, "x {x}: {} vs {direct}", p.pull_ratio(x));
        }
    }

    #[test]
    fn pull_ratio_is_zero_at_rest_and_grows_towards_the_pole() {
        let p = PoleMap::new(0.003, 0.0016);
        assert!(p.pull_ratio(0.0).abs() < 1e-12);
        assert!(p.pull_ratio(0.001) > 0.0);
        assert!(p.pull_ratio(-0.001) < 0.0);
    }
}
