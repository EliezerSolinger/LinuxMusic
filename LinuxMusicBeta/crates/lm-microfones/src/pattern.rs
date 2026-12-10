//! The first-order pattern family `p(theta) = a + (1 - a) cos(theta)` (microphone-simulation.md 1.1).
//!
//! `a = 1` is an omni, `a = 0.5` a cardioid, `a = 0` a figure-8. The sign is kept: for `a < 0.5` the rear lobe has
//! inverted polarity.

use crate::N_BANDS;

/// One first-order pattern, `a` in `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstOrder {
    /// The pressure share; the gradient share is `1 - a`.
    pub a: f32,
}

impl FirstOrder {
    /// Omnidirectional.
    pub const OMNI: Self = Self { a: 1.0 };
    /// Subcardioid / wide cardioid.
    pub const SUBCARDIOID: Self = Self { a: 0.7 };
    /// Cardioid.
    pub const CARDIOID: Self = Self { a: 0.5 };
    /// Supercardioid, `a = (sqrt(3) - 1) / 2` (maximum front-to-back).
    pub const SUPERCARDIOID: Self = Self { a: 0.366_025_4 };
    /// Hypercardioid (maximum front-to-random).
    pub const HYPERCARDIOID: Self = Self { a: 0.25 };
    /// Figure-8.
    pub const FIGURE_8: Self = Self { a: 0.0 };

    /// A pattern; `a` is clamped into `0..=1`.
    pub fn new(a: f32) -> Self {
        Self { a: a.clamp(0.0, 1.0) }
    }

    /// The signed gain for a plane wave from angle `theta` (radians) off the axis.
    pub fn gain(self, theta: f32) -> f32 {
        self.gain_cos(libm::cosf(theta))
    }

    /// The signed gain given `cos(theta)` directly (what a dot product of unit vectors gives).
    pub fn gain_cos(self, cos_theta: f32) -> f32 {
        self.a + (1.0 - self.a) * cos_theta
    }

    /// The gain at 180 degrees (negative for `a < 0.5`).
    pub fn rear(self) -> f32 {
        self.gain_cos(-1.0)
    }

    /// The angle of the null in radians, if the pattern has one (`a <= 0.5`).
    pub fn null_angle(self) -> Option<f32> {
        if self.a > 0.5 || self.a >= 1.0 {
            return None;
        }
        Some(libm::acosf(-self.a / (1.0 - self.a)))
    }

    /// Diffuse-field energy relative to an omni: `a^2 + (1 - a)^2 / 3`.
    pub fn random_energy(self) -> f32 {
        let g = 1.0 - self.a;
        self.a * self.a + g * g / 3.0
    }

    /// Directivity index in dB, `-10 log10(random_energy)`.
    pub fn directivity_index_db(self) -> f32 {
        -10.0 * libm::log10f(self.random_energy())
    }

    /// The diffuse-field amplitude weight `W = sqrt(a^2 + (1 - a)^2 / 3)` (microphone-simulation.md 5.3).
    pub fn diffuse_weight(self) -> f32 {
        libm::sqrtf(self.random_energy())
    }
}

/// A pattern coefficient per band: the pattern may change with frequency (microphone-simulation.md 1.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandPattern {
    /// `a` per band, `BAND_CENTERS_HZ` order.
    pub a: [f32; N_BANDS],
}

impl BandPattern {
    /// The same `a` in every band.
    pub const fn constant(a: f32) -> Self {
        Self { a: [a; N_BANDS] }
    }

    /// Signed gain per band for `cos(theta)`.
    pub fn gains_cos(&self, cos_theta: f32) -> [f32; N_BANDS] {
        let mut out = [0.0; N_BANDS];
        for (o, &a) in out.iter_mut().zip(self.a.iter()) {
            *o = FirstOrder { a }.gain_cos(cos_theta);
        }
        out
    }

    /// Signed gain of one band for an angle in radians.
    pub fn gain(&self, band: usize, theta: f32) -> f32 {
        FirstOrder { a: self.a[band] }.gain(theta)
    }
}

/// Least-squares `a` of `a + (1 - a) cos(theta)` through measured signed gains (microphone-simulation.md 5.2).
///
/// The model is linear in `a`: `g = cos + a (1 - cos)`, so `a = sum((g - cos)(1 - cos)) / sum((1 - cos)^2)`.
/// `angles_rad` and `gains` must have the same length; returns `None` if empty or all angles are zero.
pub fn fit_first_order_a(angles_rad: &[f32], gains: &[f32]) -> Option<f32> {
    if angles_rad.len() != gains.len() || angles_rad.is_empty() {
        return None;
    }
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for (&t, &g) in angles_rad.iter().zip(gains.iter()) {
        let c = f64::from(libm::cosf(t));
        let w = 1.0 - c;
        num += (f64::from(g) - c) * w;
        den += w * w;
    }
    if den <= 0.0 {
        return None;
    }
    Some((num / den) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::PI;

    fn close(a: f32, b: f32, tol: f32) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn gains_at_0_90_180() {
        for (p, g90, g180) in [
            (FirstOrder::OMNI, 1.0, 1.0),
            (FirstOrder::CARDIOID, 0.5, 0.0),
            (FirstOrder::FIGURE_8, 0.0, -1.0),
            (FirstOrder::HYPERCARDIOID, 0.25, -0.5),
            (FirstOrder::SUBCARDIOID, 0.7, 0.4),
        ] {
            close(p.gain(0.0), 1.0, 1e-6);
            close(p.gain(PI / 2.0), g90, 1e-6);
            close(p.gain(PI), g180, 1e-6);
            close(p.rear(), g180, 1e-6);
        }
        close(FirstOrder::SUPERCARDIOID.rear(), -0.267_949, 1e-5);
    }

    #[test]
    fn rear_lobe_polarity_is_inverted_below_cardioid() {
        assert!(FirstOrder::SUPERCARDIOID.rear() < 0.0);
        assert!(FirstOrder::HYPERCARDIOID.rear() < 0.0);
        assert!(FirstOrder::CARDIOID.rear().abs() < 1e-6);
        assert!(FirstOrder::SUBCARDIOID.rear() > 0.0);
    }

    #[test]
    fn nulls() {
        close(FirstOrder::CARDIOID.null_angle().unwrap(), PI, 1e-3);
        close(FirstOrder::FIGURE_8.null_angle().unwrap(), PI / 2.0, 1e-6);
        // supercardioid null at ~125.3 degrees, hypercardioid at ~109.5
        close(FirstOrder::SUPERCARDIOID.null_angle().unwrap().to_degrees(), 125.26, 0.05);
        close(FirstOrder::HYPERCARDIOID.null_angle().unwrap().to_degrees(), 109.47, 0.05);
        assert!(FirstOrder::OMNI.null_angle().is_none());
        assert!(FirstOrder::SUBCARDIOID.null_angle().is_none());
        close(FirstOrder::new(0.6).gain(0.0), 1.0, 1e-6);
    }

    #[test]
    fn directivity_index_matches_the_formulas() {
        // closed forms: omni 0, cardioid 10 log10(3) = 4.771, figure-8 4.771, hyper 6.021, super 5.719
        close(FirstOrder::OMNI.directivity_index_db(), 0.0, 1e-5);
        close(FirstOrder::CARDIOID.directivity_index_db(), 4.771, 1e-3);
        close(FirstOrder::FIGURE_8.directivity_index_db(), 4.771, 1e-3);
        close(FirstOrder::HYPERCARDIOID.directivity_index_db(), 6.021, 1e-3);
        close(FirstOrder::SUPERCARDIOID.directivity_index_db(), 5.719, 2e-3);
        close(FirstOrder::SUBCARDIOID.directivity_index_db(), 2.84, 0.01);
        // the efficiency column of the doc: 1/3 for cardioid and fig-8, 0.25 hypercardioid, 0.52 subcardioid
        close(FirstOrder::CARDIOID.random_energy(), 1.0 / 3.0, 1e-6);
        close(FirstOrder::HYPERCARDIOID.random_energy(), 0.25, 1e-6);
        close(FirstOrder::SUBCARDIOID.random_energy(), 0.52, 1e-6);
    }

    #[test]
    fn diffuse_energy_equals_the_numeric_sphere_integral() {
        for p in [FirstOrder::CARDIOID, FirstOrder::SUPERCARDIOID, FirstOrder::new(0.3)] {
            // E = 1/2 integral_0^pi g(theta)^2 sin(theta) dtheta (axisymmetric, normalised by 4 pi)
            let n = 20_000;
            let mut sum = 0.0f64;
            for i in 0..n {
                let t = (i as f32 + 0.5) * PI / n as f32;
                sum += f64::from(p.gain(t)).powi(2) * f64::from(libm::sinf(t)) * f64::from(PI) / f64::from(n as f32);
            }
            close((0.5 * sum) as f32, p.random_energy(), 1e-4);
        }
    }

    #[test]
    fn band_pattern_is_per_band() {
        let bp = BandPattern { a: [1.0, 0.7, 0.5, 0.5, 0.4, 0.3] };
        let g = bp.gains_cos(-1.0);
        close(g[0], 1.0, 1e-6);
        close(g[2], 0.0, 1e-6);
        assert!(g[5] < 0.0);
        close(bp.gain(1, PI / 2.0), 0.7, 1e-6);
        close(BandPattern::constant(0.5).gain(3, 0.0), 1.0, 1e-6);
    }

    #[test]
    fn fit_recovers_a_from_gains() {
        let angles: Vec<f32> = (0..19).map(|i| (i as f32 * 10.0).to_radians()).collect();
        for a in [0.0, 0.25, 0.5, 0.7, 0.9] {
            let gains: Vec<f32> = angles.iter().map(|&t| FirstOrder { a }.gain(t)).collect();
            close(fit_first_order_a(&angles, &gains).unwrap(), a, 1e-5);
        }
        assert!(fit_first_order_a(&[], &[]).is_none());
        assert!(fit_first_order_a(&[0.0], &[1.0]).is_none());
        assert!(fit_first_order_a(&[1.0], &[]).is_none());
    }
}
