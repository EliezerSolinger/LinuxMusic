//! The data of a microphone model (microphone-simulation.md 5.2). All `'static`, `Copy`-free plain data so a mic
//! is one `const` per model (`models/u87.rs` etc. come later).

use crate::pattern::{BandPattern, FirstOrder};
use crate::{BAND_CENTERS_HZ, N_BANDS};

/// The transducer family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicKind {
    /// Condenser.
    Condenser,
    /// Moving-coil dynamic.
    Dynamic,
    /// Ribbon (a pure gradient).
    Ribbon,
}

/// How a mic is powered. Semantics for the desk integration: the desk channel has a `rack.tube.phantom` bool and
/// the mic engine (not the channel DSP) reads the phantom state of the channel it feeds. A `Phantom48` mic without
/// phantom gives no signal; a `Ribbon` mic with phantom should raise a warning (no damage simulation needed);
/// `None` (a dynamic, passive) ignores phantom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Powering {
    /// Needs 48 V phantom power (most condensers).
    Phantom48,
    /// Passive: no power needed (dynamics).
    None,
    /// Passive ribbon: needs no power and phantom on it deserves a warning.
    Ribbon,
}

impl Powering {
    /// True only for `Phantom48`: without phantom the mic is silent.
    pub fn needs_phantom(self) -> bool {
        matches!(self, Powering::Phantom48)
    }
}

/// How much to trust a model: shown in the UI, honest provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataQuality {
    /// Fitted from the maker's datasheet curves.
    Datasheet,
    /// Nominal values of the class (pattern name, typical response).
    Nominal,
    /// Parameters of a similar mic, scaled.
    FittedFromClass,
}

/// The kind of nonlinearity of the electronics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nonlinearity {
    /// Linear.
    None,
    /// Tube stage.
    Tube,
    /// FET stage.
    Fet,
    /// Output transformer.
    Transformer,
}

/// One point of a magnitude table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResponsePoint {
    /// Frequency in Hz.
    pub hz: f32,
    /// Magnitude in dB.
    pub db: f32,
}

/// The electronics block (sensitivity, level limits, nonlinearity). The processing comes in a later step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Electronics {
    /// Sensitivity in mV/Pa (a gain trim).
    pub sensitivity_mv_per_pa: f32,
    /// Maximum SPL at 0.5 % THD, dB.
    pub max_spl_db: f32,
    /// Self noise, dB-A (optional in the engine, default off).
    pub self_noise_dba: f32,
    /// Kind of nonlinearity.
    pub nonlinearity: Nonlinearity,
    /// Drive of the nonlinearity, `0..=1`.
    pub drive: f32,
    /// Share of even harmonics, `0..=1`.
    pub even_odd_mix: f32,
    /// LF roll-off corner in Hz (0 for none).
    pub lf_rolloff_hz: f32,
    /// LF roll-off order.
    pub lf_rolloff_order: u8,
}

/// A measured polar table: signed gains per band at a 10 degree grid, 0..=180 (axisymmetric).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolarTable {
    /// Signed linear gain relative to on-axis at that band, `[band][angle / 10 deg]`. The sign carries the
    /// polarity of the rear lobe.
    pub gain: [[f32; 19]; N_BANDS],
}

impl PolarTable {
    /// Angle step in degrees.
    pub const STEP_DEG: f32 = 10.0;

    /// A table sampled from a band pattern (the analytic reference).
    pub fn from_pattern(p: &BandPattern) -> Self {
        let mut gain = [[0.0; 19]; N_BANDS];
        for (b, row) in gain.iter_mut().enumerate() {
            for (i, g) in row.iter_mut().enumerate() {
                *g = FirstOrder { a: p.a[b] }.gain((i as f32 * Self::STEP_DEG).to_radians());
            }
        }
        Self { gain }
    }

    /// Signed gain of `band` at `theta` radians (linear interpolation between nodes, `theta` clamped to 0..=pi).
    pub fn gain_at(&self, band: usize, theta: f32) -> f32 {
        let x = (theta.to_degrees().clamp(0.0, 180.0)) / Self::STEP_DEG;
        let i = (x as usize).min(17);
        let t = x - i as f32;
        self.gain[band][i] * (1.0 - t) + self.gain[band][i + 1] * t
    }
}

/// One setting of a mic (a pattern switch position, a bass-cut position).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicSetting {
    /// Name, e.g. "cardioid".
    pub name: &'static str,
    /// Nominal first-order `a`.
    pub a_ref: f32,
    /// `a` per band, derived from the polar table or the nominal pattern.
    pub pattern: BandPattern,
    /// Measured polar table when one exists (preferred over `pattern`).
    pub polar: Option<&'static PolarTable>,
    /// On-axis free-field response (Hz, dB), ascending frequency; empty for flat.
    pub on_axis: &'static [ResponsePoint],
    /// Multiplier of the near-field term: 1 for a pure gradient, about 0.1-0.3 for variable-D. **[guess]**
    pub prox_k: f32,
    /// Maximum proximity boost in dB.
    pub prox_lf_limit_db: f32,
    /// Capsule radius in mm (the prior for the HF narrowing).
    pub capsule_radius_mm: f32,
}

impl MicSetting {
    /// A nominal setting of one constant `a`, flat on-axis, full proximity, clamp +20 dB.
    pub const fn nominal(name: &'static str, a: f32) -> Self {
        Self {
            name,
            a_ref: a,
            pattern: BandPattern::constant(a),
            polar: None,
            on_axis: &[],
            prox_k: 1.0,
            prox_lf_limit_db: 20.0,
            capsule_radius_mm: 12.5,
        }
    }

    /// The signed gain per band for a source `cos_theta` off the axis (the polar table when present).
    pub fn band_gains(&self, theta: f32) -> [f32; N_BANDS] {
        let mut out = [0.0; N_BANDS];
        for (b, o) in out.iter_mut().enumerate() {
            *o = match self.polar {
                Some(t) => t.gain_at(b, theta),
                None => self.pattern.gain(b, theta),
            };
        }
        out
    }

    /// Frequency (Hz) above which a capsule of this radius is no longer small against the wavelength, `ka = 1`
    /// (microphone-simulation.md 1.2): 25 mm diameter gives 4.4 kHz.
    pub fn ka_one_hz(&self) -> f32 {
        crate::SPEED_OF_SOUND_M_S / (2.0 * core::f32::consts::PI * self.capsule_radius_mm * 1e-3)
    }
}

/// A microphone model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicModel {
    /// Stable id, e.g. "neumann-u87".
    pub id: &'static str,
    /// Display name.
    pub display_name: &'static str,
    /// Maker.
    pub maker: &'static str,
    /// First year of production.
    pub year: u16,
    /// Transducer family.
    pub kind: MicKind,
    /// The settings (patterns / switches).
    pub settings: &'static [MicSetting],
    /// How the mic is powered.
    pub powering: Powering,
    /// The electronics.
    pub electronics: Electronics,
    /// Provenance shown in the UI.
    pub data_quality: DataQuality,
    /// Where the numbers come from.
    pub sources: &'static [&'static str],
}

impl MicModel {
    /// The setting at `index`, clamped to the last one.
    pub fn setting(&self, index: u8) -> &MicSetting {
        let i = (index as usize).min(self.settings.len().saturating_sub(1));
        &self.settings[i]
    }
}

/// A flat linear electronics block for tests and placeholder models.
pub const ELECTRONICS_CLEAN: Electronics = Electronics {
    sensitivity_mv_per_pa: 10.0,
    max_spl_db: 130.0,
    self_noise_dba: 0.0,
    nonlinearity: Nonlinearity::None,
    drive: 0.0,
    even_odd_mix: 0.0,
    lf_rolloff_hz: 0.0,
    lf_rolloff_order: 0,
};

/// An ideal cardioid, a reference model for tests and for instruments before a real mic is chosen.
pub static IDEAL_CARDIOID: MicModel = MicModel {
    id: "ideal-cardioid",
    display_name: "Ideal cardioid",
    maker: "LinuxMusic",
    year: 0,
    kind: MicKind::Condenser,
    settings: &[MicSetting::nominal("cardioid", 0.5)],
    powering: Powering::None,
    electronics: ELECTRONICS_CLEAN,
    data_quality: DataQuality::Nominal,
    sources: &["analytic first-order pattern"],
};

/// The band centres, re-exported next to the data that uses them.
pub const fn band_centers() -> [f32; N_BANDS] {
    BAND_CENTERS_HZ
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::PI;

    #[test]
    fn polar_table_interpolates_and_keeps_the_sign() {
        let t = PolarTable::from_pattern(&BandPattern::constant(0.25));
        assert!((t.gain_at(0, 0.0) - 1.0).abs() < 1e-6);
        assert!(t.gain_at(0, PI) < 0.0);
        // linear interpolation of a cosine at 10 degrees: error <= (1-a) h^2 / 8 = 0.003
        let want = FirstOrder::HYPERCARDIOID.gain(1.0);
        assert!((t.gain_at(3, 1.0) - want).abs() < 3e-3);
        assert!((t.gain_at(0, 10.0) - t.gain_at(0, PI)).abs() < 1e-6, "clamped");
    }

    #[test]
    fn setting_prefers_the_table_over_the_pattern() {
        static T: PolarTable = PolarTable { gain: [[0.5; 19]; N_BANDS] };
        let mut s = MicSetting::nominal("x", 1.0);
        assert_eq!(s.band_gains(1.0), [FirstOrder::OMNI.gain(1.0); N_BANDS]);
        s.polar = Some(&T);
        assert_eq!(s.band_gains(1.0), [0.5; N_BANDS]);
    }

    #[test]
    fn powering_needs_phantom() {
        assert!(Powering::Phantom48.needs_phantom());
        assert!(!Powering::None.needs_phantom());
        assert!(!Powering::Ribbon.needs_phantom());
        assert!(!IDEAL_CARDIOID.powering.needs_phantom());
    }

    #[test]
    fn model_setting_clamps_and_ka_prior() {
        assert_eq!(IDEAL_CARDIOID.setting(9).name, "cardioid");
        // R = 12.5 mm: 4.37 kHz
        assert!((IDEAL_CARDIOID.setting(0).ka_one_hz() - 4367.0).abs() < 10.0);
        assert_eq!(band_centers()[0], 125.0);
    }
}
