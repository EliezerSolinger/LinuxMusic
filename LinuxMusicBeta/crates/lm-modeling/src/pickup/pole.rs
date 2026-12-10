//! The static nonlinearity of a magnetic pole (docs/pickup-simulation.md 1.3).
//!
//! A string at height `h` over a pole piece of radius `r` links a flux that follows the on-axis field of a magnetic
//! charge disc (the Horton and Moore picture): `phi(h) = 1 - h / sqrt(h^2 + r^2)`. The string's vertical
//! displacement `x` (towards the pole, positive) changes the height to `h = gap - x`. The map is normalised so that
//! its small-signal slope at the reference gap is 1 (so `magnet_gain` is in volts per m/s at that gap), and it
//! has a closed-form antiderivative, which is what first-order ADAA needs. Raising the pole (smaller gap) raises
//! the level and the even harmonics, as on a real instrument.

use libm::sqrt;

/// The reference gap at which `magnet_gain` is the small-signal gain (3 mm: a typical set-up). **[guess]**
pub const REF_GAP_M: f64 = 0.003;

/// A pole at one gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoleMap {
    gap: f64,
    r2: f64,
    norm: f64,
    phi0: f64,
    h_min: f64,
}

impl PoleMap {
    /// A pole of `radius_m` with the string at rest `gap_m` above it.
    pub fn new(gap_m: f64, radius_m: f64) -> Self {
        let gap = gap_m.max(1e-4);
        let r2 = (radius_m * radius_m).max(1e-10);
        let slope_ref = r2 / libm::pow(REF_GAP_M * REF_GAP_M + r2, 1.5);
        let mut p = Self { gap, r2, norm: 1.0 / slope_ref, phi0: 0.0, h_min: 0.05 * gap };
        p.phi0 = p.phi(gap);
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
    fn height(&self, x: f64) -> f64 {
        (self.gap - x).max(self.h_min)
    }

    /// The flux change for displacement `x` (metres, towards the pole positive), in metres at unit slope.
    #[inline]
    pub fn flux(&self, x: f64) -> f64 {
        self.norm * (self.phi(self.height(x)) - self.phi0)
    }

    /// The antiderivative of [`PoleMap::flux`] in `x`.
    #[inline]
    pub fn antiderivative(&self, x: f64) -> f64 {
        let h = self.height(x);
        let h0 = self.gap;
        let big = |h: f64| sqrt(h * h + self.r2) - h;
        self.norm * ((big(h) - big(h0)) - self.phi0 * (self.gap - h))
    }

    /// The flux change of a horizontal offset `y` (across the pole axis) at vertical displacement `x`: second order
    /// in `y` (the string leaves the axis), zero at `y = 0`.
    #[inline]
    pub fn lateral(&self, x: f64, y: f64) -> f64 {
        let h = self.height(x);
        self.norm * (h / sqrt(h * h + self.r2) - h / sqrt(h * h + self.r2 + y * y))
    }

    /// The pull slope relative to rest: `S(h)/S(gap) - 1` (0 at rest, positive when the string is nearer the pole).
    #[inline]
    pub fn pull_ratio(&self, x: f64) -> f64 {
        let h = self.height(x);
        let s = |h: f64| self.r2 / libm::pow(h * h + self.r2, 1.5);
        s(h) / s(self.gap) - 1.0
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
        let f = pole.antiderivative(x);
        let dx = x - self.x1;
        let y = if dx.abs() > 1e-10 { (f - self.f1) / dx } else { pole.flux(0.5 * (x + self.x1)) };
        self.x1 = x;
        self.f1 = f;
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
}
