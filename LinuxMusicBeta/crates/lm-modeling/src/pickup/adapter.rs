//! The adapter from the component presets (`components::PickupSetup`, `PickupDef`) to the stage's constants
//! (`MagneticParams`, `WiringSchematic`). A model that names a setup fully specifies its pickups and their wiring
//! through this one path (docs/pickup-simulation.md 6.2).
//!
//! What it does, per pickup of the setup (unit `k` of the setup's wiring is pickup `k`):
//!
//! * **Electrical values.** The component's figures are the pickup's totals (a humbucker's pair as connected). Each
//!   coil gets half the DCR, and an inductance `L / (2 + 2k)` where `k` is the unit's coupling, so that the series
//!   pair `L1 + L2 + 2 k sqrt(L1 L2)` gives back `L`; each coil's winding capacitance is twice the pair's (the series pair's terminal
//!   capacitance is `c1 c2 / (c1 + c2)`, half of a coil's).
//! * **Wiring.** A humbucker's second coil is wound in reverse and has the reverse magnet (`polarity` and
//!   `magnet_sign` both -1): the string's signal adds, while a uniform hum field, which only sees the winding, cancels.
//!   A split coil (`strings_per_coil` > 0) reads only its own strings; the others get weight 0.
//! * **Positions.** A setup's positions are fractions of the scale length measured from the bridge. The coils
//!   are metres from the bridge: `fraction * scale_length_m`, with the two coils of a humbucker `coil_spacing_mm`
//!   apart, centred on the pickup. This is the only place the unit is converted.
//! * **Poles.** The gaps and the pole radius come from the component; the magnet's strength from its material.
//! * **Output calibration.** `magnet_gain` is volts per metre per second of string velocity at the 3 mm reference
//!   gap, per coil. It is set from a documented reference pluck: a string moving at [`REF_STRING_VELOCITY_M_S`] at
//!   the pickup gives [`REF_PICKUP_OUTPUT_V`] at a passive pickup's output (the middle of the 100 to 300 mV range of
//!   a passive bass pickup on a typical pluck). Both reference numbers are **[guess]**; the digital level is the
//!   volts divided by [`FULL_SCALE_V`] (1 V = 0 dBFS, see [`volts_to_dbfs`]).

use super::circuit::{CoilElectrical, Load, MAX_COILS, WiringSchematic};
use super::magnetic::{MAX_STRINGS, MagneticCoil, MagneticParams};
use crate::components::{CoilWiring, Magnet, PickupDef, PickupKind, PickupRig, PickupSetup};
use crate::preset::Resolve;

/// Peak string velocity at the pickup of a typical pluck, m/s: a 41 Hz (E1) string swinging 0.4 mm. **[guess]**
pub const REF_STRING_VELOCITY_M_S: f32 = 0.1;
/// Peak output voltage of a passive pickup on that pluck, volts (100 to 300 mV is the usual range). **[guess]**
pub const REF_PICKUP_OUTPUT_V: f32 = 0.2;
/// Volts of output per m/s of string velocity for an Alnico V coil at the reference gap.
pub const REF_MAGNET_GAIN: f32 = REF_PICKUP_OUTPUT_V / REF_STRING_VELOCITY_M_S;
/// The horizontal polarisation sensitivity of a pole. **[guess]**
pub const POLE_HORIZONTAL_SENSITIVITY: f32 = 0.5;
/// The digital full scale in volts: 1 V of pickup output is 0 dBFS, so a sample of 1.0 is 0 dBFS and the chain's
/// pickup signal is the output voltage divided by this. **[stated convention]**
pub const FULL_SCALE_V: f32 = 1.0;

/// Output level of a voltage in dBFS (`FULL_SCALE_V` is 0 dBFS).
pub fn volts_to_dbfs(v: f32) -> f32 {
    20.0 * libm::log10f((v / FULL_SCALE_V).abs().max(f32::MIN_POSITIVE))
}

/// Volts per m/s at the reference gap for a magnet. Alnico II is weaker than Alnico V, ceramic stronger. **[guess]**
pub fn magnet_gain(m: Magnet) -> f32 {
    match m {
        Magnet::Alnico2 => 0.8 * REF_MAGNET_GAIN,
        Magnet::Alnico5 => REF_MAGNET_GAIN,
        Magnet::Ceramic => 1.2 * REF_MAGNET_GAIN,
        Magnet::NoMagnet => 0.0,
    }
}

/// Why a setup cannot become magnetic stage params.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdaptError {
    /// Pickup `index` is not a magnetic pickup (a piezo, or no coil).
    NotMagnetic { index: usize },
    /// The wiring's unit `index` does not match the pickup (coil count or first coil).
    UnitMismatch { index: usize },
    /// The setup needs more coils than the stage holds.
    TooManyCoils { coils: usize },
    /// More strings than the stage reads.
    TooManyStrings { strings: usize },
    /// Pickup `index` does not resolve (a malformed component chain).
    Unresolved { index: usize },
}

/// Coil count of a magnetic pickup's wiring (`None` for a piezo or a pickup with no coil).
fn coil_count(w: CoilWiring) -> Option<usize> {
    match w {
        CoilWiring::Single => Some(1),
        CoilWiring::SeriesHumbucking | CoilWiring::ParallelHumbucking => Some(2),
        CoilWiring::None => None,
    }
}

/// The electrical values of one coil of a pickup, from the pickup's totals. `unit_k` is the unit's coupling
/// coefficient (0 for a single coil).
pub fn coil_electrical(def: &PickupDef, unit_k: f32) -> CoilElectrical {
    let n = coil_count(def.wiring).unwrap_or(1);
    if n == 1 {
        return CoilElectrical::new(def.dcr_ohm, def.inductance_h, def.capacitance_pf * 1e-12);
    }
    let nf = n as f32;
    let l_each = def.inductance_h / (nf + nf * (nf - 1.0) * unit_k);
    // the series pair's terminal capacitance is c1 c2 / (c1 + c2) = c / 2 for equal coils, so c = 2 C
    CoilElectrical::new(def.dcr_ohm / nf, l_each, 2.0 * def.capacitance_pf * 1e-12)
}

/// The magnetic stage's constants for a rig (its pickups and their wiring).
pub fn magnetic_params(
    rig: &PickupRig,
    scale_length_m: f32,
    n_strings: u8,
    load: Load,
) -> Result<MagneticParams, AdaptError> {
    magnetic_params_with(rig.setup, rig.wiring, scale_length_m, n_strings, load)
}

/// As [`magnetic_params`] with another wiring schematic (the same units; a variant such as a bleed on a pot).
pub fn magnetic_params_with(
    setup: &PickupSetup,
    wiring: &WiringSchematic,
    scale_length_m: f32,
    n_strings: u8,
    load: Load,
) -> Result<MagneticParams, AdaptError> {
    let n_str = n_strings as usize;
    if n_str == 0 || n_str > MAX_STRINGS {
        return Err(AdaptError::TooManyStrings { strings: n_str });
    }
    if wiring.n_units as usize != setup.pickups.len() {
        return Err(AdaptError::UnitMismatch { index: setup.pickups.len().min(wiring.n_units as usize) });
    }
    let mut coils = [MagneticCoil::NONE; MAX_COILS];
    let mut n = 0usize;
    for (k, at) in setup.pickups.iter().enumerate() {
        let def = at.pickup.try_resolve().map_err(|_| AdaptError::Unresolved { index: k })?;
        if def.kind != PickupKind::Magnetic {
            return Err(AdaptError::NotMagnetic { index: k });
        }
        let Some(nc) = coil_count(def.wiring) else {
            return Err(AdaptError::NotMagnetic { index: k });
        };
        let unit = &wiring.units[k];
        if unit.first_coil as usize != n || unit.n_coils as usize != nc {
            return Err(AdaptError::UnitMismatch { index: k });
        }
        if n + nc > MAX_COILS {
            return Err(AdaptError::TooManyCoils { coils: n + nc });
        }
        let spacing = def.coil_spacing_mm * 1e-3;
        let aperture = def.aperture_mm * 1e-3;
        let split = def.strings_per_coil as usize;
        for j in 0..nc {
            // the two coils of a humbucker straddle the pickup's centre; coil 0 is the bridge side
            let pos = at.position * scale_length_m + (j as f32 - (nc as f32 - 1.0) * 0.5) * spacing;
            let reversed = nc == 2 && j == 1;
            let sign = if reversed { -1.0 } else { 1.0 };
            let mut strings = [0.0; MAX_STRINGS];
            for (s, w) in strings.iter_mut().enumerate().take(n_str) {
                let reads = if split == 0 { true } else { s / split == j };
                *w = if reads { 1.0 } else { 0.0 };
            }
            coils[n + j] = MagneticCoil {
                pos_from_bridge_m: pos,
                aperture_m: aperture,
                polarity: sign,
                magnet_sign: sign,
                strings,
                gap_bass_m: def.gap_bass_mm * 1e-3,
                gap_treble_m: def.gap_treble_mm * 1e-3,
                pole_radius_m: def.pole_radius_mm * 1e-3,
                magnet_gain: magnet_gain(def.magnet),
                pull_n: 0.0,
                pol_h: POLE_HORIZONTAL_SENSITIVITY,
                electrical: coil_electrical(&def, unit.mutual_k),
            };
        }
        n += nc;
    }
    Ok(MagneticParams {
        n_strings,
        n_coils: n as u8,
        coils,
        wiring: *wiring,
        load,
        preamp: None,
    })
}
