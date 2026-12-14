//! A model as a preset of component presets (docs/lm-modeling-architecture.md 3.2-3.4).
//!
//! A [`ModelPreset`] names a component per slot ([`Pick`]: inherit from the `base` model, or use a layer) and may
//! carry ad-hoc [`ModelOverrides`] on any component field. Resolution walks the `base` chain and the component
//! chains at build time and yields a flat, `Copy` [`ModelParams`]. The user's few controls then move that block
//! continuously ([`ModelParams::tuned`]) at `retune` time without allocating.
//!
//! Rules of resolution:
//!
//! * Each slot takes the first `Use` found walking from the model toward its roots; none found = the component's
//!   root defaults (`Resolved::ROOT`).
//! * Model overrides accumulate base-first along the chain and are applied over the resolved component, so a
//!   variation that swaps the strings still keeps the base model's other tweaks (and can override them).
//! * `controls` is inherited the same way (`None` inherits).
//! * The model chain is at most [`MAX_DEPTH`](crate::preset::MAX_DEPTH) long; deeper is an error.

use crate::components::{
    BodyDef, BodyDefO, BridgeDef, BridgeDefO, HammerDef, HammerDefO, Lerp, MAX_PICKUPS, NO_RIG, NeckDef, NeckDefO,
    PickupDef, PickupDefO, PickupRig, StringSet, StringSetO, mix,
};
use crate::pickup::circuit::WiringSchematic;
use crate::pickup::preamp::{ActivePreamp, ActivePreampO};
use crate::pickup::presets::NO_WIRING;
use crate::preset::{Layer, MAX_DEPTH, Overrides, PresetError, Resolve, Resolved};
use crate::{Controls, Family};

/// Inherit the slot from the base model, or use a component layer.
#[derive(Debug)]
pub enum Pick<T: 'static> {
    /// Take it from the `base` model (or the component's defaults at the root).
    Inherit,
    /// Use this component.
    Use(&'static T),
}

impl<T: 'static> Clone for Pick<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: 'static> Copy for Pick<T> {}

impl<T: 'static> Pick<T> {
    fn get(&self) -> Option<&'static T> {
        match self {
            Pick::Inherit => None,
            Pick::Use(t) => Some(t),
        }
    }
}

/// How honest the numbers of a model are (shown on the card, section 3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataQuality {
    /// Derived from analysis of published geometry and physics.
    Analysis,
    /// Fitted against measurements.
    MeasurementBased,
    /// Nominal, not checked.
    Nominal,
}

/// Which general controls a model has and how they map (section 3.4). A control the model does not declare is
/// forced to its `defaults` value, so it can never leak into the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlSpec {
    /// `strings` (new <-> old) exists.
    pub strings: bool,
    /// `pickup` (blend bridge <-> neck) exists.
    pub pickup: bool,
    /// `tone` exists.
    pub tone: bool,
    /// `distance` exists (acoustic models).
    pub distance: bool,
    /// `noise` exists.
    pub noise: bool,
    /// Values used when a control is absent, and the model's own defaults.
    pub defaults: Controls,
    /// Tone cutoff with the tone fully closed (control 0), Hz.
    pub tone_closed_hz: f32,
    /// Tone cutoff with the tone fully open (control 1), Hz.
    pub tone_open_hz: f32,
    /// Mic distance at control 0, metres.
    pub distance_near_m: f32,
    /// Mic distance at control 1, metres.
    pub distance_far_m: f32,
    /// Mechanical-noise level at control 1 (linear amplitude).
    pub noise_max: f32,
}

impl ControlSpec {
    /// An electric instrument with strings, pickup blend and tone, no mics.
    pub const ELECTRIC: Self = Self {
        strings: true,
        pickup: true,
        tone: true,
        distance: false,
        noise: true,
        defaults: Controls { strings: 0.25, pickup: 0.5, tone: 1.0, distance: 0.3, noise: 0.5 },
        tone_closed_hz: 400.0, // [guess]
        tone_open_hz: 20_000.0,
        distance_near_m: 0.1,
        distance_far_m: 1.5,
        noise_max: 0.02, // [guess]
    };
}

/// The Fender Precision Bass (1960 class): split-coil pickup, alder body, maple neck, roundwound nickel strings.
/// The first Baixo LM model; its variations inherit from it.
pub static PRECISION_BASS: ModelPreset = ModelPreset {
    maker: "Fender",
    year: 1960,
    blurb: "Split-coil single-pickup bass, 34 in scale.",
    strings: Pick::Use(&crate::components::ROUNDWOUND_NICKEL_045_105),
    pickups: Pick::Use(&crate::components::PRECISION_RIG),
    body: Pick::Use(&crate::components::BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&crate::components::NECK_MAPLE_BASS_34_20),
    bridge: Pick::Use(&crate::components::BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.precision", "Precision Bass", Family::Bass)
};

/// The Precision with flatwound strings: a variation of the model by the preset inheritance (only the strings
/// change; the age control moves along the flatwound set's own, gentler, age curve).
pub static PRECISION_BASS_FLATWOUND: ModelPreset = ModelPreset {
    strings: Pick::Use(&crate::components::FLATWOUND_SS),
    ..ModelPreset::over("bass.precision-flatwound", "Precision Bass, flatwounds", &PRECISION_BASS)
};

/// Ad-hoc tweaks on any component field at the model level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelOverrides {
    /// Over the strings.
    pub strings: StringSetO,
    /// Over every pickup of the setup.
    pub pickup: PickupDefO,
    /// Over the body.
    pub body: BodyDefO,
    /// Over the neck.
    pub neck: NeckDefO,
    /// Over the hammer.
    pub hammer: HammerDefO,
    /// Over the bridge.
    pub bridge: BridgeDefO,
    /// Over the active preamp (if the model has one, after the preamp slot resolves).
    pub preamp: ActivePreampO,
}

impl ModelOverrides {
    /// Nothing tweaked.
    pub const NONE: Self = Self {
        strings: StringSetO::NONE,
        pickup: PickupDefO::NONE,
        body: BodyDefO::NONE,
        neck: NeckDefO::NONE,
        hammer: HammerDefO::NONE,
        bridge: BridgeDefO::NONE,
        preamp: ActivePreampO::NONE,
    };
}

/// A model: a preset of component presets, with a `base` it varies (a variation IS a model preset, section 3.3).
#[derive(Debug)]
pub struct ModelPreset {
    /// Stable key stored in state, e.g. "bass.fender-precision-1960".
    pub key: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Maker the model is inspired by.
    pub maker: &'static str,
    /// Year of the instrument.
    pub year: u16,
    /// One-line description.
    pub blurb: &'static str,
    /// Instrument family.
    pub family: Family,
    /// Bumped on every deliberate change of the sound; the golden render of the model is tied to it (section 3.5).
    pub revision: u16,
    /// Honesty of the numbers.
    pub data_quality: DataQuality,
    /// The model this one varies.
    pub base: Option<&'static ModelPreset>,
    /// Strings (the "new" end; the age curve lives in the set).
    pub strings: Pick<Layer<StringSetO>>,
    /// Optional "old" strings as their own preset: when present the strings control interpolates between the two
    /// presets instead of along the set's age curve.
    pub strings_old: Pick<Layer<StringSetO>>,
    /// Pickups placed on the string, with the wiring that connects them (selector, pots, tone caps).
    pub pickups: Pick<PickupRig>,
    /// Body.
    pub body: Pick<Layer<BodyDefO>>,
    /// Neck and frets.
    pub neck: Pick<Layer<NeckDefO>>,
    /// Hammer (pianos).
    pub hammer: Pick<Layer<HammerDefO>>,
    /// Bridge.
    pub bridge: Pick<Layer<BridgeDefO>>,
    /// Active preamp (the slot is empty when no model of the chain picks one: a passive instrument).
    pub preamp: Pick<Layer<ActivePreampO>>,
    /// Controls; `None` inherits.
    pub controls: Option<ControlSpec>,
    /// Ad-hoc tweaks at this level.
    pub overrides: ModelOverrides,
}

impl ModelPreset {
    /// A model that varies `base` and changes nothing yet: use struct update syntax to change what differs.
    pub const fn over(key: &'static str, name: &'static str, base: &'static ModelPreset) -> Self {
        Self {
            key,
            name,
            maker: base.maker,
            year: base.year,
            blurb: base.blurb,
            family: base.family,
            revision: 1,
            // a variation changes the numbers it changes: it is nominal until it says otherwise
            data_quality: DataQuality::Nominal,
            base: Some(base),
            strings: Pick::Inherit,
            strings_old: Pick::Inherit,
            pickups: Pick::Inherit,
            body: Pick::Inherit,
            neck: Pick::Inherit,
            hammer: Pick::Inherit,
            bridge: Pick::Inherit,
            preamp: Pick::Inherit,
            controls: None,
            overrides: ModelOverrides::NONE,
        }
    }

    /// A root model: everything inherits the component defaults until slots are set.
    pub const fn root(key: &'static str, name: &'static str, family: Family) -> Self {
        Self {
            key,
            name,
            maker: "",
            year: 0,
            blurb: "",
            family,
            revision: 1,
            data_quality: DataQuality::Nominal,
            base: None,
            strings: Pick::Inherit,
            strings_old: Pick::Inherit,
            pickups: Pick::Inherit,
            body: Pick::Inherit,
            neck: Pick::Inherit,
            hammer: Pick::Inherit,
            bridge: Pick::Inherit,
            preamp: Pick::Inherit,
            controls: None,
            overrides: ModelOverrides::NONE,
        }
    }

    /// Chain length, this model included. `None` if longer than [`MAX_DEPTH`].
    pub fn depth(&'static self) -> Option<usize> {
        let mut n = 1;
        let mut cur = self;
        while let Some(b) = cur.base {
            n += 1;
            if n > MAX_DEPTH {
                return None;
            }
            cur = b;
        }
        Some(n)
    }

    /// The models of the chain, self first.
    fn chain(&'static self) -> Result<([Option<&'static ModelPreset>; MAX_DEPTH], usize), PresetError> {
        let depth = self.depth().ok_or(PresetError::TooDeep)?;
        let mut out = [None; MAX_DEPTH];
        let mut cur = self;
        for slot in out.iter_mut().take(depth) {
            *slot = Some(cur);
            if let Some(b) = cur.base {
                cur = b;
            }
        }
        Ok((out, depth))
    }
}

impl Resolve for ModelPreset {
    type Out = ModelParams;

    /// Resolve to a flat block. Fails on a chain that is too deep, or on more pickups than a setup can hold.
    fn try_resolve(&'static self) -> Result<ModelParams, PresetError> {
        let (chain, depth) = self.chain()?;
        let models = || chain[..depth].iter().flatten().copied();
        fn first<T: 'static>(
            mut models: impl Iterator<Item = &'static ModelPreset>,
            f: impl Fn(&'static ModelPreset) -> Pick<T>,
        ) -> Option<&'static T> {
            models.find_map(|m| f(m).get())
        }
        // the slot's layer resolved, or the component's root defaults when no model of the chain picks one
        fn slot<O: Overrides>(layer: Option<&'static Layer<O>>) -> Result<O::Out, PresetError> {
            match layer {
                Some(l) => l.try_resolve(),
                None => Ok(<O::Out as Resolved>::ROOT),
            }
        }

        // Overrides accumulate base-first: later (more derived) layers win.
        let mut ov = ModelOverrides::NONE;
        for m in chain[..depth].iter().rev().flatten() {
            merge(&mut ov, &m.overrides);
        }

        let mut strings = slot(first(models(), |m| m.strings))?;
        ov.strings.apply(&mut strings);
        let strings_old = match first(models(), |m| m.strings_old) {
            Some(l) => {
                let mut s = l.try_resolve()?;
                ov.strings.apply(&mut s);
                Some(s)
            }
            None => None,
        };

        let rig = first(models(), |m| m.pickups).unwrap_or(&NO_RIG);
        let setup = rig.setup;
        if setup.pickups.len() > MAX_PICKUPS {
            return Err(PresetError::TooManyPickups);
        }
        let mut pickups = ResolvedPickups::EMPTY;
        pickups.wiring = *rig.wiring;
        for (i, p) in setup.pickups.iter().enumerate() {
            let mut def = p.pickup.try_resolve()?;
            ov.pickup.apply(&mut def);
            pickups.items[i] = PlacedPickup { def, position: p.position };
            pickups.count = i + 1;
        }

        let mut body = slot(first(models(), |m| m.body))?;
        ov.body.apply(&mut body);
        let mut neck = slot(first(models(), |m| m.neck))?;
        ov.neck.apply(&mut neck);
        let mut hammer = slot(first(models(), |m| m.hammer))?;
        ov.hammer.apply(&mut hammer);
        let mut bridge = slot(first(models(), |m| m.bridge))?;
        ov.bridge.apply(&mut bridge);
        let preamp = match first(models(), |m| m.preamp) {
            Some(l) => {
                let mut pre = l.try_resolve()?;
                ov.preamp.apply(&mut pre);
                Some(pre)
            }
            None => None,
        };
        let controls = models().find_map(|m| m.controls).unwrap_or(ControlSpec::ELECTRIC);

        Ok(ModelParams {
            revision: self.revision,
            strings,
            strings_old,
            pickups,
            body,
            neck,
            hammer,
            bridge,
            preamp,
            controls,
        })
    }
}

/// `dst <- src` where `src` wins on every `Some`.
fn merge(dst: &mut ModelOverrides, src: &ModelOverrides) {
    macro_rules! m {
        ($f:ident: $($x:ident),*) => { $( if src.$f.$x.is_some() { dst.$f.$x = src.$f.$x; } )* };
    }
    m!(strings: material, winding, gauge_mm, tension_n, linear_density_kg_m, core_density_kg_m3, stiffness_e_pa,
       t60_low_s, t60_high_s, inharm_scale, age, top_count, top_material, top_winding, top_gauge_mm,
       top_linear_density_kg_m, top_tension_n, top_stiffness_e_pa, top_t60_low_s, top_t60_high_s, top_inharm_scale);
    m!(pickup: kind, wiring, coils, magnet, dcr_ohm, inductance_h, capacitance_pf, aperture_mm);
    m!(body: wood, density_kg_m3, e_long_pa, loss_tan, mass_kg);
    m!(neck: scale_length_m, frets, fret_width_mm, fret_height_mm, neck_wood, board_wood, mass_kg, nut_width_mm,
       fingerboard_radius_mm);
    m!(preamp: gain, bass_hz, bass_range_db, mid_hz, mid_q, mid_range_db, treble_hz, treble_range_db, headroom_v);
    m!(hammer: mass_kg, stiffness_k, exponent, hysteresis);
    m!(bridge: material, mass_kg, break_angle_deg, coupling_loss);
}

/// A resolved pickup and where it sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedPickup {
    /// The pickup constants.
    pub def: PickupDef,
    /// Distance from the bridge, fraction of the scale length.
    pub position: f32,
}

/// Up to [`MAX_PICKUPS`] resolved pickups, bridge first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedPickups {
    /// How many are used.
    pub count: usize,
    /// The slots (unused ones hold defaults).
    pub items: [PlacedPickup; MAX_PICKUPS],
    /// The wiring the used pickups are connected by (unit `k` is pickup `k`).
    pub wiring: WiringSchematic,
}

impl ResolvedPickups {
    const EMPTY: Self =
        Self {
            count: 0,
            items: [PlacedPickup { def: <PickupDef as Resolved>::ROOT, position: 0.0 }; MAX_PICKUPS],
            wiring: NO_WIRING,
        };

    /// The used pickups.
    pub fn used(&self) -> &[PlacedPickup] {
        &self.items[..self.count]
    }
}

/// The flat, `Copy` result of resolving a [`ModelPreset`]: what `Model::build` hands to the stages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelParams {
    /// Revision of the model preset this came from.
    pub revision: u16,
    /// Strings, the new end.
    pub strings: StringSet,
    /// Strings, the old end, if the model interpolates between presets.
    pub strings_old: Option<StringSet>,
    /// Pickups.
    pub pickups: ResolvedPickups,
    /// Body.
    pub body: BodyDef,
    /// Neck.
    pub neck: NeckDef,
    /// Hammer.
    pub hammer: HammerDef,
    /// Bridge.
    pub bridge: BridgeDef,
    /// The active preamp, if the model has one (the magnetic stage takes it as `MagneticParams::preamp`).
    pub preamp: Option<ActivePreamp>,
    /// Controls this model has.
    pub controls: ControlSpec,
}

/// The parameter block after the user's controls: what the stages are retuned with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuned {
    /// The resolved block with the strings moved along new <-> old.
    pub params: ModelParams,
    /// Gain of each used pickup (same order as `params.pickups`), summing to 1 for magnetic setups.
    pub pickup_gain: [f32; MAX_PICKUPS],
    /// Tone-control cutoff, Hz.
    pub tone_hz: f32,
    /// Mic distance, metres.
    pub mic_distance_m: f32,
    /// Mechanical-noise level (linear).
    pub noise_level: f32,
}

fn unit(x: f32, default: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, 1.0) } else { default }
}

impl ModelParams {
    /// Apply the user's controls. Pure and allocation-free: call it at `retune` time.
    ///
    /// * `strings` moves the string set new (0) to old (1): between the two presets when `strings_old` exists,
    ///   otherwise along the set's own age curve.
    /// * `pickup` is the blend position: 0 = bridge-most pickup, 1 = neck-most; the gain is a tent over the
    ///   pickups in order (linear, summing to 1; a single pickup is always 1).
    /// * `tone` maps 0..1 to a cutoff, geometric between the closed and open frequencies.
    /// * `distance` maps linearly to metres, `noise` to a linear level.
    ///
    /// A control the model does not declare uses the model's default. Non-finite values use the default too.
    pub fn tuned(&self, c: &Controls) -> Tuned {
        let spec = &self.controls;
        let d = spec.defaults;
        let pick = |has: bool, v: f32, def: f32| if has { unit(v, def) } else { def };
        let strings = pick(spec.strings, c.strings, d.strings);
        let blend = pick(spec.pickup, c.pickup, d.pickup);
        let tone = pick(spec.tone, c.tone, d.tone);
        let distance = pick(spec.distance, c.distance, d.distance);
        let noise = pick(spec.noise, c.noise, d.noise);

        let mut params = *self;
        params.strings = match &self.strings_old {
            Some(old) => StringSet::lerp(&self.strings, old, strings),
            None => self.strings.aged(strings),
        };
        // the control owns the age now; keep the "old end" out of the tuned snapshot
        params.strings_old = None;

        let mut pickup_gain = [0.0; MAX_PICKUPS];
        let n = self.pickups.count;
        match n {
            0 => {}
            1 => pickup_gain[0] = 1.0,
            _ => {
                let x = blend * (n - 1) as f32;
                for (i, g) in pickup_gain.iter_mut().take(n).enumerate() {
                    *g = (1.0 - (x - i as f32).abs()).max(0.0);
                }
            }
        }
        let tone_hz = crate::components::mix_log(spec.tone_closed_hz, spec.tone_open_hz, tone);
        Tuned {
            params,
            pickup_gain,
            tone_hz,
            mic_distance_m: mix(spec.distance_near_m, spec.distance_far_m, distance),
            noise_level: noise * spec.noise_max,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::*;

    static BASS: ModelPreset = ModelPreset {
        maker: "test",
        year: 1960,
        strings: Pick::Use(&ROUNDWOUND_NICKEL_045_105),
        pickups: Pick::Use(&PRECISION_RIG),
        body: Pick::Use(&BODY_SOLID_ALDER_BASS),
        neck: Pick::Use(&NECK_MAPLE_BASS_34_20),
        bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
        overrides: ModelOverrides {
            body: BodyDefO { mass_kg: Some(2.2), ..BodyDefO::NONE },
            strings: StringSetO { t60_low_s: Some(8.0), ..StringSetO::NONE },
            ..ModelOverrides::NONE
        },
        ..ModelPreset::root("bass.test", "Test bass", Family::Bass)
    };
    static FLAT: ModelPreset = ModelPreset {
        strings: Pick::Use(&FLATWOUND_SS),
        ..ModelPreset::over("bass.test-flat", "Test bass, flatwounds", &BASS)
    };
    static OLD_FLAT: ModelPreset = ModelPreset {
        revision: 3,
        overrides: ModelOverrides {
            body: BodyDefO { mass_kg: Some(2.5), ..BodyDefO::NONE },
            neck: NeckDefO { frets: Some(21), ..NeckDefO::NONE },
            ..ModelOverrides::NONE
        },
        ..ModelPreset::over("bass.test-flat-old", "Test bass, flat, tweaked", &FLAT)
    };
    static JAZZ: ModelPreset = ModelPreset {
        pickups: Pick::Use(&JAZZ_RIG),
        strings_old: Pick::Use(&ROUNDWOUND_NICKEL_DEAD),
        controls: Some(ControlSpec { tone: false, ..ControlSpec::ELECTRIC }),
        ..ModelPreset::over("bass.test-jazz", "Test jazz", &BASS)
    };

    #[test]
    fn a_root_with_nothing_set_gives_the_component_defaults() {
        static EMPTY: ModelPreset = ModelPreset::root("x", "x", Family::Piano);
        let p = EMPTY.resolve();
        assert_eq!(p.strings, <StringSet as Resolved>::ROOT);
        assert_eq!(p.body, <BodyDef as Resolved>::ROOT);
        assert_eq!(p.hammer, <HammerDef as Resolved>::ROOT);
        assert_eq!(p.pickups.count, 0);
        assert!(p.strings_old.is_none());
        assert_eq!(p.controls, ControlSpec::ELECTRIC);
    }

    #[test]
    fn model_picks_components_and_applies_its_overrides() {
        let p = BASS.resolve();
        assert_eq!(p.strings.winding, Winding::Round);
        assert_eq!(p.strings.t60_low_s, 8.0, "model override over the component's 9.0");
        assert_eq!(p.strings.t60_high_s, ROUNDWOUND_NICKEL_045_105.resolve().t60_high_s, "other fields untouched");
        assert_eq!(p.body.mass_kg, 2.2);
        assert_eq!(p.body.wood, Wood::Alder);
        assert_eq!(p.neck.frets, 20);
        assert_eq!(p.pickups.count, 1);
        assert_eq!(p.pickups.used()[0].def.coils, 2);
        assert_eq!(p.revision, 1);
    }

    #[test]
    fn variation_inherits_every_slot_it_does_not_pick() {
        let p = FLAT.resolve();
        let b = BASS.resolve();
        assert_eq!(p.strings.winding, Winding::Flat, "picked");
        assert_eq!(p.strings.t60_low_s, 8.0, "base model's override still applies over the new strings");
        assert_eq!((p.body, p.neck, p.bridge, p.pickups), (b.body, b.neck, b.bridge, b.pickups));
        assert_eq!(FLAT.depth(), Some(2));
    }

    #[test]
    fn three_level_chain_accumulates_overrides_and_picks_the_nearest() {
        let p = OLD_FLAT.resolve();
        assert_eq!(OLD_FLAT.depth(), Some(3));
        assert_eq!(p.strings.winding, Winding::Flat, "from the middle level");
        assert_eq!(p.body.mass_kg, 2.5, "nearest override wins");
        assert_eq!(p.neck.frets, 21, "new override at the top level");
        assert_eq!(p.strings.t60_low_s, 8.0, "root override survives two levels");
        assert_eq!(p.revision, 3);
        // the component chain is independent: FLATWOUND_SS has depth 2, the model chain depth 3
        assert_eq!(FLATWOUND_SS.depth(), Some(2));
    }

    #[test]
    fn fixing_a_component_improves_every_model_built_on_it() {
        // both models read the same static layer: they cannot disagree
        assert_eq!(BASS.resolve().pickups, FLAT.resolve().pickups);
        assert_eq!(BASS.resolve().body, JAZZ.resolve().body);
        assert_eq!(BASS.resolve().neck, JAZZ.resolve().neck);
    }

    #[test]
    fn model_depth_limit_is_enforced() {
        static M1: ModelPreset = ModelPreset::root("m1", "m1", Family::Bass);
        static M2: ModelPreset = ModelPreset::over("m2", "m2", &M1);
        static M3: ModelPreset = ModelPreset::over("m3", "m3", &M2);
        static M4: ModelPreset = ModelPreset::over("m4", "m4", &M3);
        static M5: ModelPreset = ModelPreset::over("m5", "m5", &M4);
        static M6: ModelPreset = ModelPreset::over("m6", "m6", &M5);
        static M7: ModelPreset = ModelPreset::over("m7", "m7", &M6);
        static M8: ModelPreset = ModelPreset::over("m8", "m8", &M7);
        static M9: ModelPreset = ModelPreset::over("m9", "m9", &M8);
        assert_eq!(M8.depth(), Some(MAX_DEPTH));
        assert!(M8.try_resolve().is_ok());
        assert_eq!(M9.try_resolve(), Err(PresetError::TooDeep));
    }

    #[test]
    fn controls_default_inherit_and_undeclared_controls_are_forced_to_their_default() {
        // JAZZ declares controls without tone; FLAT inherits the electric spec from nothing (ELECTRIC)
        let p = JAZZ.resolve();
        assert!(!p.controls.tone);
        let t = p.tuned(&Controls { tone: 0.0, ..Controls::default() });
        assert_eq!(t.tone_hz, p.controls.tone_open_hz, "tone absent: default 1.0, fully open, 0.0 ignored");
        let q = FLAT.resolve();
        assert!(q.controls.tone);
        assert_eq!(q.tuned(&Controls { tone: 0.0, ..Controls::default() }).tone_hz, q.controls.tone_closed_hz);
    }

    #[test]
    fn strings_control_moves_along_the_age_curve() {
        let p = BASS.resolve();
        let at = |s: f32| p.tuned(&Controls { strings: s, ..Controls::default() }).params.strings.t60_high_s;
        let (n, mid, o) = (at(0.0), at(0.5), at(1.0));
        assert_eq!(n, p.strings.t60_high_s);
        assert!((o - n * 0.22).abs() < 1e-5);
        assert!(n > mid && mid > o, "monotonic: {n} {mid} {o}");
        // an increasing sweep is monotonic everywhere
        let mut prev = f32::MAX;
        for i in 0..=20 {
            let v = at(i as f32 / 20.0);
            assert!(v <= prev + 1e-6);
            prev = v;
        }
        // out of range and NaN
        assert_eq!(at(5.0), o);
        assert_eq!(at(-5.0), n);
        assert_eq!(at(f32::NAN), at(0.25), "NaN falls back to the model default 0.25");
    }

    #[test]
    fn strings_control_interpolates_between_component_presets_when_an_old_preset_exists() {
        let p = JAZZ.resolve();
        assert!(p.strings_old.is_some());
        let new = p.strings;
        let old = p.strings_old.unwrap();
        let at = |s: f32| p.tuned(&Controls { strings: s, ..Controls::default() }).params.strings;
        assert_eq!(at(0.0), new);
        assert_eq!(at(1.0), old);
        let m = at(0.5);
        assert!(m.t60_high_s < new.t60_high_s && m.t60_high_s > old.t60_high_s);
        assert!(p.tuned(&Controls::default()).params.strings_old.is_none());
    }

    #[test]
    fn pickup_blend_is_a_tent_over_the_pickups_and_sums_to_one() {
        let p = JAZZ.resolve();
        let g = |b: f32| p.tuned(&Controls { pickup: b, ..Controls::default() }).pickup_gain;
        assert_eq!(g(0.0)[..2], [1.0, 0.0]);
        assert_eq!(g(1.0)[..2], [0.0, 1.0]);
        let m = g(0.5);
        assert!((m[0] - 0.5).abs() < 1e-6 && (m[1] - 0.5).abs() < 1e-6);
        for i in 0..=10 {
            let v = g(i as f32 / 10.0);
            assert!((v.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert_eq!(v[2], 0.0);
        }
        // a single pickup is always unity, regardless of the control
        let s = BASS.resolve();
        assert_eq!(s.tuned(&Controls { pickup: 0.0, ..Controls::default() }).pickup_gain[0], 1.0);
        // three pickups (Strat): the middle one peaks at 0.5
        static STRAT: ModelPreset =
            ModelPreset { pickups: Pick::Use(&STRAT_RIG), ..ModelPreset::over("bass.strat", "strat", &BASS) };
        let t = STRAT.resolve().tuned(&Controls { pickup: 0.5, ..Controls::default() });
        assert_eq!(t.pickup_gain[..3], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn tone_distance_and_noise_map_to_their_ranges() {
        let p = BASS.resolve();
        let s = p.controls;
        let t0 = p.tuned(&Controls { tone: 0.0, distance: 0.0, noise: 0.0, ..Controls::default() });
        let t1 = p.tuned(&Controls { tone: 1.0, distance: 1.0, noise: 1.0, ..Controls::default() });
        assert_eq!(t0.tone_hz, s.tone_closed_hz);
        assert_eq!(t1.tone_hz, s.tone_open_hz);
        assert_eq!(t0.noise_level, 0.0);
        assert_eq!(t1.noise_level, s.noise_max);
        let mid = p.tuned(&Controls { tone: 0.5, ..Controls::default() }).tone_hz;
        assert!((mid - libm::sqrtf(s.tone_closed_hz * s.tone_open_hz)).abs() / mid < 1e-4, "geometric midpoint");
        // BASS (ELECTRIC) has no distance control: forced to the default 0.3 whatever the input
        let d0 = p.tuned(&Controls { distance: 0.0, ..Controls::default() }).mic_distance_m;
        let d1 = p.tuned(&Controls { distance: 1.0, ..Controls::default() }).mic_distance_m;
        assert_eq!(d0, d1);
        assert!((d0 - mix(s.distance_near_m, s.distance_far_m, 0.3)).abs() < 1e-6);
    }

    #[test]
    fn a_variation_is_nominal_unless_it_says_otherwise() {
        static MEASURED: ModelPreset = ModelPreset {
            data_quality: DataQuality::MeasurementBased,
            ..ModelPreset::root("bass.measured", "measured", Family::Bass)
        };
        // swapping the strings changes the numbers: the base's provenance claim does not come along
        static SWAPPED: ModelPreset = ModelPreset {
            strings: Pick::Use(&FLATWOUND_SS),
            ..ModelPreset::over("bass.swapped", "swapped", &MEASURED)
        };
        static KEPT: ModelPreset =
            ModelPreset { data_quality: DataQuality::Analysis, ..ModelPreset::over("bass.kept", "kept", &MEASURED) };
        assert_eq!(MEASURED.data_quality, DataQuality::MeasurementBased);
        assert_eq!(SWAPPED.data_quality, DataQuality::Nominal);
        assert_eq!(KEPT.data_quality, DataQuality::Analysis, "a variation that sets it keeps what it sets");
    }

    #[test]
    fn more_pickups_than_a_setup_holds_is_an_error_not_a_truncation() {
        static FULL_SET: [PickupAt; MAX_PICKUPS] =
            [PickupAt { pickup: &PRECISION_SPLIT_COIL, position: 0.2 }; MAX_PICKUPS];
        static TOO_MANY: [PickupAt; MAX_PICKUPS + 1] =
            [PickupAt { pickup: &PRECISION_SPLIT_COIL, position: 0.2 }; MAX_PICKUPS + 1];
        static FOUR_SET: PickupSetup = PickupSetup { name: "four", pickups: &FULL_SET };
        static FIVE_SET: PickupSetup = PickupSetup { name: "five", pickups: &TOO_MANY };
        static FOUR: PickupRig = PickupRig { setup: &FOUR_SET, wiring: &NO_WIRING };
        static FIVE: PickupRig = PickupRig { setup: &FIVE_SET, wiring: &NO_WIRING };
        static OK: ModelPreset =
            ModelPreset { pickups: Pick::Use(&FOUR), ..ModelPreset::over("bass.four", "four", &BASS) };
        static BAD: ModelPreset =
            ModelPreset { pickups: Pick::Use(&FIVE), ..ModelPreset::over("bass.five", "five", &BASS) };
        assert_eq!(OK.try_resolve().unwrap().pickups.count, MAX_PICKUPS);
        assert_eq!(BAD.try_resolve(), Err(PresetError::TooManyPickups));
    }

    #[test]
    fn a_bad_preset_is_an_error_from_the_build_path_not_a_panic() {
        static M1: ModelPreset = ModelPreset::root("m1", "m1", Family::Bass);
        static M2: ModelPreset = ModelPreset::over("m2", "m2", &M1);
        static M3: ModelPreset = ModelPreset::over("m3", "m3", &M2);
        static M4: ModelPreset = ModelPreset::over("m4", "m4", &M3);
        static M5: ModelPreset = ModelPreset::over("m5", "m5", &M4);
        static M6: ModelPreset = ModelPreset::over("m6", "m6", &M5);
        static M7: ModelPreset = ModelPreset::over("m7", "m7", &M6);
        static M8: ModelPreset = ModelPreset::over("m8", "m8", &M7);
        static M9: ModelPreset = ModelPreset::over("m9", "m9", &M8);
        let built = M9.try_resolve().map(|p| p.revision);
        assert_eq!(built, Err(PresetError::TooDeep), "the load fails with an error");
    }

    #[test]
    fn resolved_blocks_are_plain_copy_data() {
        fn is_copy<T: Copy + Send + 'static>() {}
        is_copy::<ModelParams>();
        is_copy::<Tuned>();
        let a = BASS.resolve();
        let b = a;
        assert_eq!(a, b);
    }

    #[test]
    fn the_preamp_slot_is_inherited_and_its_overrides_apply() {
        use crate::pickup::preamp::ActivePreampO;
        static ACTIVE: ModelPreset = ModelPreset {
            preamp: Pick::Use(&crate::pickup::presets::PREAMP_STINGRAY_1976_2BAND),
            ..ModelPreset::root("bass.test-active", "active", Family::Bass)
        };
        // a variation with no preamp of its own inherits the base's; its override changes only the headroom
        static VAR: ModelPreset = ModelPreset {
            overrides: ModelOverrides {
                preamp: ActivePreampO { headroom_v: Some(8.0), ..ActivePreampO::NONE },
                ..ModelOverrides::NONE
            },
            ..ModelPreset::over("bass.test-active-var", "var", &ACTIVE)
        };
        // a model's own neck override reaches the resolved neck (the merge list covers the new fields)
        static NUT: ModelPreset = ModelPreset {
            overrides: ModelOverrides {
                neck: NeckDefO { nut_width_mm: Some(44.0), ..NeckDefO::NONE },
                ..ModelOverrides::NONE
            },
            ..ModelPreset::over("bass.test-nut", "nut", &BASS)
        };
        assert!(BASS.resolve().preamp.is_none(), "a passive model has no preamp");
        let a = ACTIVE.resolve().preamp.expect("the slot resolves");
        let v = VAR.resolve().preamp.expect("inherited");
        assert_eq!(a, crate::pickup::presets::PREAMP_STINGRAY_1976_2BAND.resolve());
        assert_eq!((v.headroom_v, v.gain, v.bass_hz), (8.0, a.gain, a.bass_hz));
        assert_eq!(NUT.resolve().neck.nut_width_mm, 44.0);
        assert_eq!(BASS.resolve().neck.nut_width_mm, 41.3);
    }

    #[test]
    fn the_precision_flatwound_is_a_variation_that_changes_only_the_strings() {
        let r = PRECISION_BASS.resolve();
        let f = PRECISION_BASS_FLATWOUND.resolve();
        assert_eq!(PRECISION_BASS_FLATWOUND.depth(), Some(2));
        assert_eq!(f.strings.winding, Winding::Flat);
        assert_eq!(r.strings.winding, Winding::Round);
        assert!(f.strings.t60_high_s < 0.5 * r.strings.t60_high_s, "flats damp the highs more");
        assert!(f.strings.t60_low_s < r.strings.t60_low_s);
        assert_eq!(f.pickups, r.pickups);
        assert_eq!(f.body, r.body);
        assert_eq!(f.neck, r.neck);
        assert_eq!(f.bridge, r.bridge);
        // the age control moves along each set's own curve: the flats' highs have less left to lose
        let age = |p: &'static ModelPreset| {
            let p = p.resolve();
            let c = Controls { strings: 1.0, ..Controls::default() };
            p.tuned(&c).params.strings.t60_high_s / p.strings.t60_high_s
        };
        assert!(age(&PRECISION_BASS_FLATWOUND) > age(&PRECISION_BASS), "flats age less");
    }
}
