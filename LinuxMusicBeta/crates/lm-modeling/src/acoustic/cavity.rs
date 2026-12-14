//! The air cavity of a box instrument as a Helmholtz resonator coupled to the top plate (docs 4.14; Christensen &
//! Vistisen 1980, JASA 68(3), the "two-mass" guitar model: the air mass in the sound hole and the top's first mode).
//!
//! The cavity's volume change is `Delta = sum_i sigma_i q_i - A x` (`sigma_i`: volume per unit of plate mode `i`,
//! `A`: hole area, `x`: the air plug's displacement, `q_i`: the plate modes); its stored energy is
//! `K_a Delta^2 / 2` with `K_a = rho c^2 / V`. The plug has mass `rho A L_e` (`L_e`: the effective neck length,
//! end corrections included), so with the plates clamped the plug is a Helmholtz resonator at
//! `f_H = c/(2 pi) sqrt(A / (V L_e))`. Coupled to the plate, the two modes repel: the lower one falls below `f_H`,
//! the upper one rises above the plate mode. Both are passive: the coupling is one symmetric rank-one term in `K`.

use lm_microfones::SPEED_OF_SOUND_M_S;

/// Density of air, kg/m^3 (20 C, sea level) [known].
pub const RHO_AIR: f64 = 1.2;

/// A box's air cavity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cavity {
    /// Internal air volume, m^3.
    pub volume_m3: f32,
    /// Open area of the sound hole(s), m^2 (an f-hole pair: both holes).
    pub hole_area_m2: f32,
    /// Effective neck length of the hole, m (plate thickness plus end corrections, tuned to the box).
    pub end_length_m: f32,
    /// Quality factor of the plug's resonance (radiation and wall losses).
    pub q: f32,
}

impl Cavity {
    /// Helmholtz frequency with the plates clamped, Hz.
    pub fn helmholtz_hz(&self) -> f32 {
        let (v, a, l) = (f64::from(self.volume_m3), f64::from(self.hole_area_m2), f64::from(self.end_length_m));
        (SPEED_OF_SOUND_M_S as f64 / core::f64::consts::TAU * libm::sqrt(a / (v * l))) as f32
    }

    /// Stiffness of the cavity per unit squared volume change, `K_a = rho c^2 / V` (Pa/m^3).
    pub fn stiffness(&self) -> f64 {
        let c = f64::from(SPEED_OF_SOUND_M_S);
        RHO_AIR * c * c / f64::from(self.volume_m3)
    }

    /// Mass of the air plug, kg.
    pub fn plug_mass(&self) -> f64 {
        RHO_AIR * f64::from(self.hole_area_m2) * f64::from(self.end_length_m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helmholtz_matches_the_mass_spring_form() {
        // the plug's uncoupled frequency from its mass and stiffness equals the closed form
        let c = Cavity { volume_m3: 0.0125, hole_area_m2: 0.00709, end_length_m: 0.128, q: 10.0 };
        let w2 = c.stiffness() * f64::from(c.hole_area_m2).powi(2) / c.plug_mass();
        let f = libm::sqrt(w2) / core::f64::consts::TAU;
        assert!((f - f64::from(c.helmholtz_hz())).abs() < 1e-3 * f, "{f} vs {}", c.helmholtz_hz());
    }
}
