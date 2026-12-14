//! Baixo LM models beyond the Precision: Jazz Bass '60s, StingRay 1976, Höfner 500/1, and placeholders for the
//! upright, the guitarrón and the Siodoni 2-string (docs/baixo-lm-models.md holds the sources and the constants).
//!
//! Every electric model is built over the component layers of [`crate::components`] and the wiring schematics of
//! [`crate::pickup::presets`] where those fit. Where a model needs its own layer, the layer lives in its file, marked
//! `[guess]` or `[src]` next to each value. The acoustic and unresearched models hold only what is known: unknown
//! fields inherit the component root defaults and are listed as gaps in the docs, not invented here.

use crate::ControlSpec;
use crate::components::{PickupAt, PickupRig, PickupSetup};
use crate::pickup::circuit::{
    MAX_POSITIONS, MAX_TONES, MAX_UNITS, MAX_VOLUMES, PotSpec, SwitchPosition, Taper, ToneSpec, UnitHookup, UnitSpec,
    WiringSchematic,
};

pub mod guitarron;
pub mod hofner_500_1;
pub mod jazz_bass;
pub mod siodoni_2;
pub mod stingray;
pub mod upright;

/// A unit that is not there (the wiring schematic's fixed-size arrays).
pub(crate) const UNIT_UNUSED: UnitSpec = UnitSpec { first_coil: 0, n_coils: 1, mutual_k: 0.0, volume: 0, tone: None };
/// A selector position with every unit off.
pub(crate) const POSITION_OFF: SwitchPosition = SwitchPosition { units: [UnitHookup::OFF; MAX_UNITS] };
/// An audio-taper volume pot of `ohms`, no bleed.
pub(crate) const fn audio_pot(ohms: f32) -> PotSpec {
    PotSpec { ohms, taper: Taper::Audio, bleed: None }
}
/// An audio-taper tone circuit: pot of `ohms` with a cap of `cap_f`.
pub(crate) const fn audio_tone(ohms: f32, cap_f: f32) -> ToneSpec {
    ToneSpec { pot_ohms: ohms, taper: Taper::Audio, cap_f }
}
/// The unused volume and tone slots of a wiring schematic.
pub(crate) const POT_UNUSED: PotSpec = PotSpec { ohms: 1.0e9, taper: Taper::Linear, bleed: None };
pub(crate) const TONE_UNUSED: ToneSpec = ToneSpec { pot_ohms: 1.0, taper: Taper::Linear, cap_f: 1e-9 };

/// Fill the fixed-size selector and pot arrays of a schematic with the used entries first, the rest unused.
pub(crate) const fn positions_of<const N: usize>(used: [SwitchPosition; N]) -> [SwitchPosition; MAX_POSITIONS] {
    let mut out = [POSITION_OFF; MAX_POSITIONS];
    let mut i = 0;
    while i < N {
        out[i] = used[i];
        i += 1;
    }
    out
}

/// Build a schematic from its used parts. Every fixed-size array is padded here, so the models only state what
/// they use. `units` and `volumes`/`tones` are the used prefixes.
pub(crate) const fn schematic<const U: usize, const P: usize, const V: usize, const T: usize>(
    units: [UnitSpec; U],
    positions: [SwitchPosition; P],
    volumes: [PotSpec; V],
    tones: [ToneSpec; T],
) -> WiringSchematic {
    let mut u = [UNIT_UNUSED; MAX_UNITS];
    let mut i = 0;
    while i < U {
        u[i] = units[i];
        i += 1;
    }
    let mut v = [POT_UNUSED; MAX_VOLUMES];
    i = 0;
    while i < V {
        v[i] = volumes[i];
        i += 1;
    }
    let mut t = [TONE_UNUSED; MAX_TONES];
    i = 0;
    while i < T {
        t[i] = tones[i];
        i += 1;
    }
    WiringSchematic {
        n_units: U as u8,
        units: u,
        n_positions: P as u8,
        positions: positions_of(positions),
        n_volumes: V as u8,
        volumes: v,
        n_tones: T as u8,
        tones: t,
    }
}

/// The controls of an acoustic instrument: no strings or pickup blend in the sense of an electric; mic distance and
/// the mechanical noise exist. [guess] the ranges; the acoustic stage is still a stub (docs/baixo-lm-models.md).
pub const ACOUSTIC_CONTROLS: ControlSpec =
    ControlSpec { strings: false, pickup: false, tone: false, distance: true, noise: true, ..ControlSpec::ELECTRIC };

/// A rig of one setup and its wiring (a convenience for the model files).
pub(crate) const fn rig(setup: &'static PickupSetup, wiring: &'static WiringSchematic) -> PickupRig {
    PickupRig { setup, wiring }
}

/// A placed pickup, bridge-most first when used in a setup.
pub(crate) const fn at(
    pickup: &'static crate::preset::Layer<crate::components::PickupDefO>,
    position: f32,
) -> PickupAt {
    PickupAt { pickup, position }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_preset::{ModelParams, ModelPreset};
    use crate::preset::{Resolve, Resolved};

    /// Every model of this module, with its scale when known.
    fn all() -> [(&'static ModelPreset, Option<f32>); 6] {
        [
            (&jazz_bass::JAZZ_BASS_60S, Some(jazz_bass::SCALE_M)),
            (&stingray::STINGRAY_1976, Some(stingray::SCALE_M)),
            (&hofner_500_1::HOFNER_500_1, Some(hofner_500_1::SCALE_M)),
            (&upright::UPRIGHT, upright::SCALE_M),
            (&guitarron::GUITARRON, guitarron::SCALE_M),
            (&siodoni_2::SIODONI_2, siodoni_2::SCALE_M),
        ]
    }

    #[test]
    fn every_model_resolves_within_the_depth_limit() {
        for (m, _) in all() {
            let p: ModelParams = m.try_resolve().unwrap_or_else(|e| panic!("{}: {e:?}", m.key));
            assert!(m.depth().is_some(), "{} is too deep", m.key);
            assert_eq!(p.revision, m.revision, "{}", m.key);
        }
    }

    #[test]
    fn electric_models_set_every_slot_they_describe() {
        // a slot left at the root default would be a silent placeholder: the electric models must not have one
        for m in [&jazz_bass::JAZZ_BASS_60S, &stingray::STINGRAY_1976, &hofner_500_1::HOFNER_500_1] {
            let p = m.resolve();
            assert_ne!(p.strings, <crate::components::StringSet as Resolved>::ROOT, "{} strings", m.key);
            assert_ne!(p.neck, <crate::components::NeckDef as Resolved>::ROOT, "{} neck", m.key);
            assert_ne!(p.body, <crate::components::BodyDef as Resolved>::ROOT, "{} body", m.key);
            assert_ne!(p.bridge, <crate::components::BridgeDef as Resolved>::ROOT, "{} bridge", m.key);
            assert!(p.pickups.count >= 1, "{} has no pickups", m.key);
            for pk in p.pickups.used() {
                assert_ne!(pk.def, <crate::components::PickupDef as Resolved>::ROOT, "{} pickup", m.key);
            }
        }
    }

    #[test]
    fn pickups_sit_on_the_string_bridge_first_and_within_the_scale() {
        for (m, scale) in all() {
            let p = m.resolve();
            let used = p.pickups.used();
            for pk in used {
                assert!(
                    pk.position > 0.0 && pk.position < 1.0,
                    "{}: position {} outside the scale",
                    m.key,
                    pk.position
                );
            }
            for w in used.windows(2) {
                assert!(w[0].position < w[1].position, "{}: pickups must be bridge-first", m.key);
            }
            if let Some(s) = scale {
                assert!(s > 0.5 && s < 1.2, "{}: implausible scale {s}", m.key);
                assert!(
                    (p.neck.scale_length_m - s).abs() < 1e-4,
                    "{}: neck scale {} vs {s}",
                    m.key,
                    p.neck.scale_length_m
                );
            }
        }
    }

    #[test]
    fn every_rig_wires_as_many_units_as_it_places_pickups() {
        for rig in [&jazz_bass::JAZZ_RIG_60S, &stingray::STINGRAY_RIG, &hofner_500_1::HOFNER_RIG] {
            assert_eq!(rig.wiring.n_units as usize, rig.setup.pickups.len());
        }
    }

    #[test]
    fn unused_placeholder_models_hold_only_what_is_known() {
        assert_eq!(upright::UPRIGHT.controls.as_ref().map(|c| c.distance), Some(true));
        assert_eq!(guitarron::TUNING, ["A1", "D2", "G2", "C3", "E3", "A2"]);
        assert_eq!(siodoni_2::STRINGS, 2);
    }

    #[test]
    fn the_scales_match_the_sources() {
        assert!((jazz_bass::SCALE_M - 0.8636).abs() < 1e-4);
        assert!((stingray::SCALE_M - 0.8636).abs() < 1e-4);
        assert!((hofner_500_1::SCALE_M - 0.760).abs() < 1e-4);
        assert_eq!(upright::SCALE_M, Some(1.05));
    }
}
