//! The data of a microphone model (microphone-simulation.md 5.2). All `'static`, `Copy`-free plain data so a mic
//! is one `const` per model (`models/u87.rs` etc. come later).

use crate::pattern::{BandPattern, FirstOrder, fit_first_order_a};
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
    /// Own power supply (a tube mic with its supply unit, a battery mic): ignores the channel's phantom.
    External,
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
    /// Measured by someone else (an open measurement set), checked against its own data.
    Measured,
    /// Fitted from the maker's datasheet curves, checked against the datasheet.
    Datasheet,
    /// Nominal values of the class (pattern name, typical response).
    Nominal,
    /// Parameters of a similar mic, scaled.
    FittedFromClass,
}

/// The kind of the internal preamp's nonlinearity (the impedance converter of a condenser; `None` for a passive
/// dynamic or ribbon, which have no active stage).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nonlinearity {
    /// Linear.
    None,
    /// Tube stage: asymmetric, even-dominant, soft.
    Tube,
    /// FET impedance converter: soft knee, mixed harmonics.
    Fet,
    /// Transformerless discrete/IC stage: clean until a late, sharper knee.
    Transformerless,
}

/// One point of a magnitude table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResponsePoint {
    /// Frequency in Hz.
    pub hz: f32,
    /// Magnitude in dB.
    pub db: f32,
}

/// The electronics block (sensitivity, level limits, nonlinearity), processed by
/// [`crate::electronics::ElectronicsChain`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Electronics {
    /// Sensitivity in mV/Pa (informational; the engine's output level is the acoustic pressure).
    pub sensitivity_mv_per_pa: f32,
    /// Maximum SPL at 0.5 % THD, dB (1 kHz). The preamp curve is fitted to hit exactly this point; `0` or
    /// `Nonlinearity::None` without the other stages makes the chain linear.
    pub max_spl_db: f32,
    /// Self noise, dB-A (white, optional in the engine, default off).
    pub self_noise_dba: f32,
    /// Kind of the preamp nonlinearity.
    pub nonlinearity: Nonlinearity,
    /// Knee softness of the preamp curve, `0..=1` (1 = softest, earliest, gentlest).
    pub drive: f32,
    /// Asymmetry of the operating point (share of even harmonics), `0..=1`.
    pub even_odd_mix: f32,
    /// LF roll-off corner in Hz (0 for none). Informational: the roll-off is part of the fitted on-axis response.
    pub lf_rolloff_hz: f32,
    /// LF roll-off order.
    pub lf_rolloff_order: u8,
    /// SPL (dB) of the LF content at which the capsule's excursion reaches its soft limit (0 = no limit).
    pub excursion_spl_db: f32,
    /// Corner of the LF band that the excursion limit acts on, Hz.
    pub excursion_hz: f32,
    /// SPL (dB) at which the output transformer's core reaches its knee at `transformer_sat_hz` (0 = no
    /// transformer).
    pub transformer_sat_spl_db: f32,
    /// Frequency at which `transformer_sat_spl_db` is stated, Hz.
    pub transformer_sat_hz: f32,
    /// Transfer curve from an ngspice reference, replacing the class curve: `y(u)` sampled uniformly on
    /// `[-LUT_RANGE, LUT_RANGE]` in units where `u = 1` is `max_spl_db` (see `electronics.rs`).
    pub transfer_lut: Option<&'static [f32]>,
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

/// A measured near-distance on-axis curve relative to the far field (5 m), dB, 1 kHz referenced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxCurve {
    /// Source distance in metres.
    pub r_m: f32,
    /// The curve.
    pub points: &'static [ResponsePoint],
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
    /// Diffuse-field response (Hz, dB, same 1 kHz reference as `on_axis`); empty = derived from `on_axis` and
    /// the polar table's sphere average.
    pub diffuse: &'static [ResponsePoint],
    /// Measured proximity behaviour: on-axis response at near distances relative to 5 m (validation data).
    pub prox_data: &'static [ProxCurve],
    /// Multiplier of the near-field term: 1 for a pure gradient, about 0.1-0.3 for variable-D. **[guess]**
    pub prox_k: f32,
    /// The capsule's low-frequency roll-off of the gradient share: corner in Hz (second-order high-pass).
    pub rolloff_hz: f32,
    /// Quality of that roll-off (0.707 is Butterworth).
    pub rolloff_q: f32,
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
            diffuse: &[],
            prox_data: &[],
            prox_k: 1.0,
            rolloff_hz: 20.0,
            rolloff_q: 0.707,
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

    /// The pressure share `a` per band that the near-field term sees (microphone-simulation.md 1.3): the first-order
    /// least-squares fit of this setting's own polar table when it has one (the same table the direction uses), else
    /// the band pattern. Clamped to `0..=1`.
    pub fn near_field_a(&self) -> [f32; N_BANDS] {
        let angles: [f32; 19] = core::array::from_fn(|i| (i as f32 * PolarTable::STEP_DEG).to_radians());
        core::array::from_fn(|b| {
            let a = match self.polar {
                Some(t) => fit_first_order_a(&angles, &t.gain[b]).unwrap_or(self.pattern.a[b]),
                None => self.pattern.a[b],
            };
            a.clamp(0.0, 1.0)
        })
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
    /// Provenance of the acoustic data (polar, on-axis, proximity).
    pub data_quality: DataQuality,
    /// Provenance of the electronics figures (max SPL, sensitivity, self noise): `Nominal` until checked.
    pub electronics_quality: DataQuality,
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
    excursion_spl_db: 0.0,
    excursion_hz: 0.0,
    transformer_sat_spl_db: 0.0,
    transformer_sat_hz: 0.0,
    transfer_lut: None,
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
    electronics_quality: DataQuality::Nominal,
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
        assert!(!Powering::External.needs_phantom());
        assert!(!IDEAL_CARDIOID.powering.needs_phantom());
    }

    #[test]
    fn model_setting_clamps_and_ka_prior() {
        assert_eq!(IDEAL_CARDIOID.setting(9).name, "cardioid");
        // R = 12.5 mm: 4.37 kHz
        assert!((IDEAL_CARDIOID.setting(0).ka_one_hz() - 4367.0).abs() < 10.0);
        assert!((band_centers()[0] - 144.9).abs() < 1e-3);
    }

    #[test]
    fn near_field_a_is_the_fit_of_the_polar_table() {
        // a table of a first-order family gives back its `a`, band by band
        static A: [f32; N_BANDS] = [0.3, 0.45, 0.5, 0.6, 0.2, 0.0];
        let t = PolarTable::from_pattern(&BandPattern { a: A });
        let mut s = MicSetting::nominal("x", 0.9);
        s.polar = Some(Box::leak(Box::new(t)));
        for (b, want) in A.iter().enumerate() {
            assert!((s.near_field_a()[b] - want).abs() < 1e-4, "band {b}");
        }
        // without a table: the band pattern itself
        s.polar = None;
        s.pattern = BandPattern { a: [0.7; N_BANDS] };
        assert_eq!(s.near_field_a(), [0.7; N_BANDS]);
    }
}
