//! Component preset families (docs/lm-modeling-architecture.md 3.2): strings, pickups, bodies/woods, necks and
//! frets, hammers, bridges. Each kind is declared once with [`preset!`](crate::preset!); the examples below are
//! shared `pub static` layers that models pick and refine (a layer stores only what it changes).
//!
//! Provenance tags in the comments: **[src]** published number (the source is named), **[calc]** computed from
//! published geometry with the stated formula, **[verify]** from memory of a manufacturer or handbook figure that
//! must be checked against the source before the model is called "measurement-based", **[guess]** a placeholder.
//! Nothing here is a measurement made by us; names are "inspired by" (section 3.2).
//!
//! String tension follows `T = mu * (2 L f)^2` (Mersenne), so a tension in this file is always consistent with its
//! linear density, the scale length and the pitch of the string it describes.

use crate::pickup::circuit::WiringSchematic;
use crate::pickup::presets::{JAZZ_WIRING, LES_PAUL_WIRING, NO_WIRING, PRECISION_WIRING, STRAT_WIRING};
use crate::preset::Layer;

/// Interpolation of two resolved blocks of the same kind: the mechanism of the "few user controls"
/// (section 3.4): strings new <-> old, hammers new <-> worn, can move *between component presets*.
///
/// Continuous fields interpolate linearly (or geometrically for strictly positive scale-like fields); enums and
/// flags switch at `t = 0.5`. `t` is clamped to `0..=1`; `lerp(a, b, 0) == a` and `lerp(a, b, 1) == b`.
pub trait Lerp: Copy {
    /// Blend `a` (t = 0) into `b` (t = 1).
    fn lerp(a: &Self, b: &Self, t: f32) -> Self;
}

/// Linear blend of two floats, `t` clamped.
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a + (b - a) * t
    }
}

/// Geometric blend of two strictly positive floats (a factor of ten halfway is the geometric mean), `t` clamped.
pub fn mix_log(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a * libm::powf(b / a, t)
    }
}

macro_rules! lerp_impl {
    ($T:ty { lin: [$($c:ident),* $(,)?], log: [$($l:ident),* $(,)?], step: [$($s:ident),* $(,)?], sub: [$($u:ident),* $(,)?] }) => {
        impl Lerp for $T {
            fn lerp(a: &Self, b: &Self, t: f32) -> Self {
                let mut o = *a;
                $( o.$c = mix(a.$c, b.$c, t); )*
                $( o.$l = mix_log(a.$l, b.$l, t); )*
                $( if t >= 0.5 { o.$s = b.$s; } )*
                $( o.$u = Lerp::lerp(&a.$u, &b.$u, t); )*
                o
            }
        }
    };
}

// ---------------------------------------------------------------------------------------------------------------
// Strings
// ---------------------------------------------------------------------------------------------------------------

/// String core/plain material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringMaterial {
    /// Plain or core steel.
    Steel,
    /// Nickel-plated steel winding over a steel core.
    NickelWound,
    /// Stainless steel (flatwound, ground).
    StainlessFlat,
    /// Phosphor bronze winding.
    PhosphorBronze,
    /// Nylon (classical, trebles) or nylon tape.
    Nylon,
    /// High-carbon piano wire.
    PianoWire,
    /// Gut (animal intestine), as the upright bass's plain and wound gut sets.
    Gut,
}

/// How the string is wound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Winding {
    /// Single wire.
    Plain,
    /// Round wire wound over a core.
    Round,
    /// Flat ribbon wound, ground smooth.
    Flat,
    /// Round winding under a nylon tape.
    Tape,
}

/// How a string set ages from new (0) to old (1): the multipliers it reaches at the old end. The control moves
/// along the curve geometrically (section 3.4). `[guess]` unless a preset says otherwise: they are the knob's
/// character, tuned by ear and by the lab fit of a dead-string recording later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgeCurve {
    /// Factor on the low-frequency T60 at the old end (dirt and oxidation damp the fundamental a little).
    pub t60_low_mult: f32,
    /// Factor on the high-frequency T60 at the old end (the big effect: dead strings lose brightness).
    pub t60_high_mult: f32,
    /// Factor on the inharmonicity coefficient at the old end (fouling stiffens: slightly above 1).
    pub inharm_mult: f32,
    /// Factor on the linear density at the old end (a little dirt mass, slightly above 1).
    pub mass_mult: f32,
}

impl AgeCurve {
    /// No ageing.
    pub const NONE: Self = Self { t60_low_mult: 1.0, t60_high_mult: 1.0, inharm_mult: 1.0, mass_mult: 1.0 };
}

lerp_impl!(AgeCurve { lin: [], log: [t60_low_mult, t60_high_mult, inharm_mult, mass_mult], step: [], sub: [] });

crate::preset! {
    /// A set of strings, described by the lowest string of the set (the one the model's low note excites); the
    /// resonator derives the other strings by gauge steps.
    pub struct StringSet / StringSetO {
        /// Core material.
        material: StringMaterial = StringMaterial::Steel,
        /// Winding.
        winding: Winding = Winding::Plain,
        /// Outer diameter in mm (of the lowest string).
        gauge_mm: f32 = 0.254,
        /// Outer diameter of each string of the set, mm, lowest first; 0 for a string the set does not have. All 0
        /// (the default): only the lowest string's gauge is known and the others follow the equal-tension rule.
        gauges_mm: [f32; 6] = [0.0; 6],
        /// Tension at the reference pitch and scale, newtons.
        tension_n: f32 = 70.0,
        /// Linear density, kg/m.
        linear_density_kg_m: f32 = 0.0004,
        /// Density of the load-bearing core, kg/m^3.
        core_density_kg_m3: f32 = 7850.0,
        /// Young's modulus of the core, Pa.
        stiffness_e_pa: f32 = 2.0e11,
        /// Decay time to -60 dB of the low partials, seconds.
        t60_low_s: f32 = 6.0,
        /// Decay time to -60 dB at the top of the band (about 5 kHz), seconds.
        t60_high_s: f32 = 1.0,
        /// Multiplier on the inharmonicity computed from stiffness (wound strings are less stiff than the core).
        inharm_scale: f32 = 1.0,
        /// Visco-elastic growth of the decay rate above the T60 data, seconds (`resonate::T60Curve::with_hf_b2`: the
        /// `b2` of `sigma = b1 + b2 omega^2`). Every set carries Chaigne and Askenfelt's piano-string value until a
        /// wound or flat bass string is measured **[guess]**.
        hf_b2: f32 = crate::resonate::DEFAULT_HF_B2,
        /// The new-to-old curve.
        age: AgeCurve = AgeCurve::NONE,
        /// Mixed sets: how many of the highest-pitched strings use the `top_*` fields instead (0: one set for all
        /// strings). A guitarron's set is wound on its three lowest strings and nylon on its three highest:
        /// `top_count` 3 **[src: docs/baixo-lm-models.md 5]**.
        top_count: u8 = 0,
        /// Material of the top strings.
        top_material: StringMaterial = StringMaterial::Nylon,
        /// Winding of the top strings.
        top_winding: Winding = Winding::Plain,
        /// Outer diameter of the top strings, mm.
        top_gauge_mm: f32 = 0.7,
        /// Linear density of the top strings, kg/m.
        top_linear_density_kg_m: f32 = 7.0e-4,
        /// Tension of each top string, newtons (equal-tension assumption, as `impedance_at`).
        top_tension_n: f32 = 30.0,
        /// Young's modulus of the top strings' core, Pa.
        top_stiffness_e_pa: f32 = 3.0e9,
        /// Decay to -60 dB of the top strings' low partials, seconds.
        top_t60_low_s: f32 = 4.0,
        /// Decay to -60 dB of the top strings at the top of the band, seconds.
        top_t60_high_s: f32 = 0.3,
        /// Inharmonicity multiplier of the top strings.
        top_inharm_scale: f32 = 1.0,
    }
}

lerp_impl!(StringSet {
    lin: [gauge_mm, top_gauge_mm],
    log: [
        tension_n,
        linear_density_kg_m,
        core_density_kg_m3,
        stiffness_e_pa,
        t60_low_s,
        t60_high_s,
        inharm_scale,
        top_linear_density_kg_m,
        top_tension_n,
        top_stiffness_e_pa,
        top_t60_low_s,
        top_t60_high_s,
        top_inharm_scale
    ],
    step: [material, winding, top_count, top_material, top_winding, gauges_mm],
    sub: [age]
});

impl StringSet {
    /// The set of the top strings of a mixed set, as a set of its own (its own material, winding, mass, tension and
    /// decays; the age curve of the set). For a set with no top strings this is the set itself, unchanged in the
    /// fields that matter to a string.
    pub fn top_set(&self) -> StringSet {
        StringSet {
            material: self.top_material,
            winding: self.top_winding,
            gauge_mm: self.top_gauge_mm,
            linear_density_kg_m: self.top_linear_density_kg_m,
            tension_n: self.top_tension_n,
            stiffness_e_pa: self.top_stiffness_e_pa,
            t60_low_s: self.top_t60_low_s,
            t60_high_s: self.top_t60_high_s,
            inharm_scale: self.top_inharm_scale,
            top_count: 0,
            ..*self
        }
    }

    /// The set that string `index` (0 = the lowest pitch) of an `n`-string instrument uses: this set, or its top set
    /// for the `top_count` highest-pitched strings.
    pub fn for_string(&self, index: usize, n: usize) -> StringSet {
        if self.top_count == 0 || index + (self.top_count as usize) < n { *self } else { self.top_set() }
    }

    /// Whether this is a mixed set (its top strings differ from the rest).
    pub fn is_mixed(&self) -> bool {
        self.top_count > 0
    }
}

impl StringSet {
    /// Whether the set carries the gauge of each of its strings.
    pub fn has_gauges(&self) -> bool {
        self.gauges_mm[0] > 0.0
    }

    /// Outer diameter of string `s` (0 the lowest), mm: its own when the set lists them, else the lowest string's.
    pub fn gauge_of(&self, s: usize) -> f32 {
        match self.gauges_mm.get(s) {
            Some(&g) if g > 0.0 => g,
            _ => self.gauge_mm,
        }
    }

    /// Linear density of string `s`, kg/m: the lowest string's scaled by the squared diameter ratio (a wound string's
    /// mass is its cross-section times a fill density that is the same along the set; it reproduces the retailer's
    /// published tensions of the D'Addario sets to about 4 % **[calc]**).
    pub fn linear_density_of(&self, s: usize) -> f32 {
        let r = self.gauge_of(s) / self.gauge_mm.max(1e-6);
        self.linear_density_kg_m * r * r
    }

    /// Tension of string `s` sounding `hz` on `scale_m`, newtons, by Mersenne: `T = mu (2 L f)^2`.
    pub fn tension_of(&self, s: usize, scale_m: f32, hz: f32) -> f32 {
        let c = 2.0 * scale_m * hz;
        self.linear_density_of(s) * c * c
    }

    /// Characteristic impedance of string `s` sounding `hz`: `sqrt(T mu) = mu 2 L f`, from its own gauge.
    pub fn impedance_of(&self, s: usize, scale_m: f32, hz: f32) -> f32 {
        self.linear_density_of(s) * 2.0 * scale_m * hz
    }

    /// Characteristic impedance `Z = sqrt(T mu)` (kg/s) of the string of this set that sounds `hz` on a scale of
    /// `scale_m` metres, with the set's tension: `Z = T / (2 L f)` (Mersenne, `mu = T / (2 L f)^2`). It assumes an
    /// equal-tension set (every string of a bass set is drawn to about the same tension, 40 to 45 lbf
    /// **[assumption, D'Addario tension tables]**), so `tension_n` is the tension of each string; for the lowest
    /// string (`hz` its pitch, `scale_m` the reference scale) it equals `sqrt(T mu)` of the set's own numbers.
    /// Pass the value to the exciter that plays the string (`PluckParams::with_impedance`,
    /// `PickParams::with_impedance`, the slap's thumb, hook and fret impedances).
    pub fn impedance_at(&self, scale_m: f32, hz: f32) -> f32 {
        self.tension_n / (2.0 * scale_m.max(1e-3) * hz.max(1.0))
    }

    /// The set aged by `t` (0 = new, 1 = fully old) along its own [`AgeCurve`]. The age curve itself stays, so the
    /// result is a snapshot, not a new "new" end: apply it once to a freshly resolved set.
    pub fn aged(&self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let a = &self.age;
        let m = |x: f32| libm::powf(x, t);
        Self {
            t60_low_s: self.t60_low_s * m(a.t60_low_mult),
            t60_high_s: self.t60_high_s * m(a.t60_high_mult),
            inharm_scale: self.inharm_scale * m(a.inharm_mult),
            linear_density_kg_m: self.linear_density_kg_m * m(a.mass_mult),
            ..*self
        }
    }
}

impl StringSet {
    /// The T60 ratio of this set to `reference` at the low and at the high anchor `(low, high)`.
    pub fn t60_ratio_to(&self, reference: &StringSet) -> (f32, f32) {
        (self.t60_low_s / reference.t60_low_s, self.t60_high_s / reference.t60_high_s)
    }

    /// The age law of this set: its own [`AgeCurve`] as loss at the anchors, its inharmonicity growth, and the
    /// default drift and false-beat gate (`AgeLaw::USED_BASS`).
    pub fn age_law(&self) -> crate::resonate::AgeLaw {
        crate::resonate::AgeLaw::from_curve(&self.age)
    }

    /// The string parameters of this set at age `age` (0 new .. 1 very old), from the parameters of a *measured
    /// or designed string of `reference`* (for the Precision bass: the roundwound set the v0 T60 was measured on).
    ///
    /// * **Variation** (flatwound against roundwound): the reference's T60 curve is bent by this set's T60 ratio to
    ///   the reference, log-interpolated in frequency between the low (100 Hz) and high (5 kHz) anchors, and the
    ///   inharmonicity scaled by the ratio of `inharm_scale`. For the reference itself it is the identity.
    /// * **Age**: then aged along this set's own curve ([`StringSet::age_law`]); the waveguide applies the drift
    ///   and the false beats from `age`.
    ///
    /// Only fields that the set changes are touched.
    pub fn string_params(
        &self,
        base: &crate::resonate::StringParams,
        reference: &StringSet,
        age: f32,
    ) -> crate::resonate::StringParams {
        let law = self.age_law();
        let mut p = *base;
        p.t60 = p.t60.with_hf_b2(self.hf_b2);
        let (lo, hi) = self.t60_ratio_to(reference);
        if lo != 1.0 || hi != 1.0 {
            let (ln_lo, ln_hi) = (libm::logf(lo.max(1e-3)), libm::logf(hi.max(1e-3)));
            let (f_lo, f_hi) = (law.low_hz, law.high_hz);
            let mid = libm::sqrtf(f_lo * f_hi);
            p.t60 = base.t60.mapped(&[f_lo, mid, f_hi], |hz, t| {
                let u = (libm::logf(hz.max(1.0) / f_lo) / libm::logf(f_hi / f_lo)).clamp(0.0, 1.0);
                t * libm::expf(ln_lo * (1.0 - u) + ln_hi * u)
            });
            p.inharmonicity = base.inharmonicity * self.inharm_scale / reference.inharm_scale;
        }
        p.aged(age, &law)
    }
}

/// Bass, 34 in (0.8636 m) scale, lowest string E1 = 41.203 Hz: `(2 L f)^2 = 5065` (m/s)^2.
const BASS_E1_C2: f32 = 5065.0;

/// Round-wound nickel bass set, 45-65-85-105. Gauges are the D'Addario XL EXL165 set **[src: D'Addario product
/// page]**. Lowest string .105 in = 2.667 mm; linear density 0.0357 kg/m **[verify against D'Addario's published
/// unit weight, lb/in, "XL Nickel Wound Bass"]**, tension by Mersenne **[calc]**: 0.0357 * 5065 = 181 N = 40.7 lbf,
/// in the range of the published 40 lbf class of this set **[verify]**. Decays are **[guess]**.
pub static ROUNDWOUND_NICKEL_045_105: Layer<StringSetO> = Layer::root(
    "roundwound-nickel-045-105",
    StringSetO {
        material: Some(StringMaterial::NickelWound),
        winding: Some(Winding::Round),
        gauge_mm: Some(2.667),
        gauges_mm: Some([2.667, 2.159, 1.651, 1.143, 0.0, 0.0]),
        linear_density_kg_m: Some(0.0357),
        tension_n: Some(0.0357 * BASS_E1_C2),
        core_density_kg_m3: Some(7850.0),
        stiffness_e_pa: Some(2.0e11),
        t60_low_s: Some(9.0),
        t60_high_s: Some(1.4),
        inharm_scale: Some(0.35),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.85, t60_high_mult: 0.22, inharm_mult: 1.1, mass_mult: 1.02 }),
        ..StringSetO::NONE
    },
);

/// Flatwound stainless bass set (Chromes class, 45-100). Over the roundwound: same geometry, ground surface. What
/// separates flats from rounds is documented qualitatively (the ribbon's smooth surface and tighter wrap give a
/// much higher damping of the highs, the "thud"; a stiffer string; no finger squeak) and has no published
/// per-partial numbers that were found, so the values are **[guess]**: high T60 0.45 s against 1.4 s, low T60 7 s
/// against 9 s, linear density +3 % (the ribbon fills the winding gaps: D'Addario Chromes unit weights are a bit
/// above the XL nickel's **[verify]**) with the tension following Mersenne, inharmonicity scale 0.5 against 0.35
/// (stiffer, flat ribbon over a hex or round core **[guess; the direction of B is not documented]**). Ages less
/// because the smooth surface fouls less **[guess]**: its loss at the old end grows less.
pub static FLATWOUND_SS: Layer<StringSetO> = Layer::over(
    "flatwound-ss",
    &ROUNDWOUND_NICKEL_045_105,
    StringSetO {
        material: Some(StringMaterial::StainlessFlat),
        winding: Some(Winding::Flat),
        linear_density_kg_m: Some(0.0368),
        tension_n: Some(0.0368 * BASS_E1_C2),
        t60_low_s: Some(7.0),
        t60_high_s: Some(0.45),
        inharm_scale: Some(0.5),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.9, t60_high_mult: 0.6, inharm_mult: 1.05, mass_mult: 1.01 }),
        ..StringSetO::NONE
    },
);

/// Upright bass scale, metres: 105 cm **[brief; see models/upright.rs]**.
pub const UPRIGHT_SCALE_M: f32 = 1.05;
/// The E1 of the upright at 105 cm and 41.203 Hz: `(2 L f)^2` (m/s)^2, the tension reference of the upright sets.
const UPRIGHT_E1_C2: f32 = (2.0 * UPRIGHT_SCALE_M * 41.203) * (2.0 * UPRIGHT_SCALE_M * 41.203);

/// Upright bass, plain gut E1 (the old set, as used in baroque, rockabilly and bluegrass work): gut is about 1300
/// kg/m^3 **[guess]**, a 3.5 mm E1 **[guess]**; `mu = pi/4 d^2 rho = 0.0125 kg/m` and `T = mu (2 L f)^2 = 94 N`
/// **[calc]**. Its modulus, decays and inharmonicity are **[guess]**: gut is less stiff than steel, so its B is
/// lower.
pub static GUT_UPRIGHT_E1: Layer<StringSetO> = Layer::root(
    "gut-upright-e1",
    StringSetO {
        material: Some(StringMaterial::Gut),
        winding: Some(Winding::Plain),
        gauge_mm: Some(3.5),
        linear_density_kg_m: Some(0.0125),
        tension_n: Some(0.0125 * UPRIGHT_E1_C2),
        core_density_kg_m3: Some(1300.0),
        stiffness_e_pa: Some(5.0e9),
        t60_low_s: Some(4.0),
        t60_high_s: Some(0.5),
        inharm_scale: Some(0.5),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.9, t60_high_mult: 0.6, inharm_mult: 1.0, mass_mult: 1.02 }),
        ..StringSetO::NONE
    },
);

/// Upright bass, steel orchestral E1 (the modern set): a 1.5 mm plain steel E1 **[guess]**, `mu = pi/4 d^2 rho =
/// 0.0139 kg/m` at 7850 kg/m^3 and `T = mu (2 L f)^2 = 104 N` (23 lbf, the class of the orchestral steel sets)
/// **[calc; the gauge and the decays are guesses]**. Stiffer than gut: its B is higher **[guess]**.
pub static STEEL_ORCHESTRAL_UPRIGHT_E1: Layer<StringSetO> = Layer::root(
    "steel-orchestral-upright-e1",
    StringSetO {
        material: Some(StringMaterial::Steel),
        winding: Some(Winding::Plain),
        gauge_mm: Some(1.5),
        linear_density_kg_m: Some(0.0139),
        tension_n: Some(0.0139 * UPRIGHT_E1_C2),
        core_density_kg_m3: Some(7850.0),
        stiffness_e_pa: Some(2.0e11),
        t60_low_s: Some(7.0),
        t60_high_s: Some(1.5),
        inharm_scale: Some(1.0),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.8, t60_high_mult: 0.4, inharm_mult: 1.05, mass_mult: 1.02 }),
        ..StringSetO::NONE
    },
);

/// Guitarron reference scale, metres: not published (docs/baixo-lm-models.md 5). The tensions of its set are given
/// at this scale **[guess]**; the model's own scale stays unknown until measured.
pub const GUITARRON_REF_SCALE_M: f32 = 0.90;
/// The guitarron's lowest string, A1 at 55 Hz: `(2 L f)^2` at the reference scale.
const GUITARRON_A1_C2: f32 = (2.0 * GUITARRON_REF_SCALE_M * 55.0) * (2.0 * GUITARRON_REF_SCALE_M * 55.0);
/// The guitarron's A2 (the lowest of its nylon strings sits at A2, 110 Hz) at the reference scale.
const GUITARRON_A2_C2: f32 = (2.0 * GUITARRON_REF_SCALE_M * 110.0) * (2.0 * GUITARRON_REF_SCALE_M * 110.0);

/// Guitarron, mixed set: the three lowest-pitched strings (A1, D2, G2) wound metal, the three highest (A2, C3, E3)
/// nylon **[src: docs/baixo-lm-models.md 5, Wikipedia: nylon on the high three, wound metal on the low three]**. The
/// set describes the wound strings (the base); `top_*` the nylon ones, `top_count` 3. Wound: a 1.8 mm round winding,
/// `mu = 0.0150 kg/m` **[guess]**, tension 147 N at A1 on the reference scale **[calc]**. Nylon: 0.9 mm,
/// `mu = pi/4 d^2 rho = 7.25e-4 kg/m` at 1140 kg/m^3, tension 28 N at A2 on the reference scale **[calc]**. Every
/// material, gauge, decay and B here is a **[guess]** until a builder's spec or a measured instrument.
pub static NYLON_WOUND_GUITARRON: Layer<StringSetO> = Layer::root(
    "nylon-wound-guitarron",
    StringSetO {
        material: Some(StringMaterial::NickelWound),
        winding: Some(Winding::Round),
        gauge_mm: Some(1.8),
        gauges_mm: None,
        linear_density_kg_m: Some(0.0150),
        tension_n: Some(0.0150 * GUITARRON_A1_C2),
        core_density_kg_m3: Some(7850.0),
        stiffness_e_pa: Some(2.0e11),
        t60_low_s: Some(6.0),
        t60_high_s: Some(0.8),
        inharm_scale: Some(0.35),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.85, t60_high_mult: 0.3, inharm_mult: 1.1, mass_mult: 1.02 }),
        top_count: Some(3),
        top_material: Some(StringMaterial::Nylon),
        top_winding: Some(Winding::Plain),
        top_gauge_mm: Some(0.9),
        top_linear_density_kg_m: Some(7.25e-4),
        top_tension_n: Some(7.25e-4 * GUITARRON_A2_C2),
        top_stiffness_e_pa: Some(3.0e9),
        top_t60_low_s: Some(4.0),
        top_t60_high_s: Some(0.3),
        top_inharm_scale: Some(1.0),
    },
);

/// Tapewound bass set (nylon tape over a round winding): the "upright-like" thump of 1960s basses **[guess]**.
pub static TAPEWOUND: Layer<StringSetO> = Layer::over(
    "tapewound",
    &ROUNDWOUND_NICKEL_045_105,
    StringSetO {
        material: Some(StringMaterial::Nylon),
        winding: Some(Winding::Tape),
        t60_low_s: Some(5.0),
        t60_high_s: Some(0.18),
        inharm_scale: Some(0.6),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.95, t60_high_mult: 0.8, inharm_mult: 1.0, mass_mult: 1.0 }),
        ..StringSetO::NONE
    },
);

/// Same roundwounds, dead: the "old" end as its own preset, for models that interpolate between presets instead of
/// along the curve (variation "dead strings", section 3.3). Values are the roundwound's at its old end.
pub static ROUNDWOUND_NICKEL_DEAD: Layer<StringSetO> = Layer::over(
    "roundwound-nickel-dead",
    &ROUNDWOUND_NICKEL_045_105,
    StringSetO {
        t60_low_s: Some(9.0 * 0.85),
        t60_high_s: Some(1.4 * 0.22),
        inharm_scale: Some(0.35 * 1.1),
        hf_b2: None,
        age: Some(AgeCurve::NONE),
        ..StringSetO::NONE
    },
);

/// Classical nylon trebles, normal tension, high E4 (329.63 Hz) on 650 mm: d = 0.71 mm (.028 in), nylon
/// 1140 kg/m^3 **[src: typical nylon-6,6 density, Fletcher & Rossing, The Physics of Musical Instruments]**;
/// `mu = pi/4 d^2 rho = 4.51e-4 kg/m`, `T = mu (2 L f)^2 = 83 N` (8.4 kgf, the usual "normal tension" class)
/// **[calc]**. Nylon core modulus ~3 GPa **[verify]**.
pub static NYLON_CLASSICAL_NORMAL_TENSION: Layer<StringSetO> = Layer::root(
    "nylon-classical-normal-tension",
    StringSetO {
        material: Some(StringMaterial::Nylon),
        winding: Some(Winding::Plain),
        gauge_mm: Some(0.71),
        core_density_kg_m3: Some(1140.0),
        stiffness_e_pa: Some(3.0e9),
        linear_density_kg_m: Some(4.51e-4),
        tension_n: Some(4.51e-4 * 428.5 * 428.5),
        t60_low_s: Some(4.0),
        t60_high_s: Some(0.3),
        inharm_scale: Some(1.0),
        hf_b2: None,
        age: Some(AgeCurve { t60_low_mult: 0.9, t60_high_mult: 0.5, inharm_mult: 1.0, mass_mult: 1.01 }),
        ..StringSetO::NONE
    },
);

/// Steel-string guitar, high E4 plain steel .010 in (0.254 mm) on 25.5 in (0.6477 m): `mu = pi/4 d^2 rho =
/// 3.98e-4 kg/m` (rho 7850), `T = mu (2 L f)^2 = 72.6 N` = 16.3 lbf **[calc]**, the class of the D'Addario
/// PL010 chart value **[verify]**.
pub static PLAIN_STEEL_010: Layer<StringSetO> = Layer::root(
    "plain-steel-010",
    StringSetO {
        material: Some(StringMaterial::Steel),
        winding: Some(Winding::Plain),
        gauge_mm: Some(0.254),
        linear_density_kg_m: Some(3.98e-4),
        tension_n: Some(3.98e-4 * 427.0 * 427.0),
        t60_low_s: Some(5.0),
        t60_high_s: Some(0.8),
        age: Some(AgeCurve { t60_low_mult: 0.8, t60_high_mult: 0.3, inharm_mult: 1.05, mass_mult: 1.02 }),
        ..StringSetO::NONE
    },
);

/// Acoustic phosphor bronze 12-54, high E4 .012 in plain steel on 645 mm (25.4 in): `mu = 5.73e-4 kg/m`,
/// `T = mu (2 L f)^2 = 104 N` (23.3 lbf) **[calc]**; the bronze wound strings are the model's later job.
pub static PHOSPHOR_BRONZE_012_054: Layer<StringSetO> = Layer::over(
    "phosphor-bronze-012-054",
    &PLAIN_STEEL_010,
    StringSetO {
        material: Some(StringMaterial::PhosphorBronze),
        gauge_mm: Some(0.3048),
        linear_density_kg_m: Some(5.73e-4),
        tension_n: Some(5.73e-4 * 425.2 * 425.2),
        t60_low_s: Some(6.0),
        t60_high_s: Some(1.0),
        ..StringSetO::NONE
    },
);

/// Piano wire, A4 (440 Hz), speaking length 0.40 m, d = 0.9 mm: `mu = 4.99e-3 kg/m`, `T = mu (2 L f)^2 = 618 N`
/// **[calc]** (mid-register tensions of 600-1000 N: Fletcher & Rossing; Railsback stretch is the model's job).
pub static PIANO_WIRE_A4: Layer<StringSetO> = Layer::root(
    "piano-wire-a4",
    StringSetO {
        material: Some(StringMaterial::PianoWire),
        winding: Some(Winding::Plain),
        gauge_mm: Some(0.9),
        linear_density_kg_m: Some(4.99e-3),
        tension_n: Some(4.99e-3 * 352.0 * 352.0),
        stiffness_e_pa: Some(2.0e11),
        t60_low_s: Some(15.0),
        t60_high_s: Some(1.5),
        age: Some(AgeCurve { t60_low_mult: 0.8, t60_high_mult: 0.7, inharm_mult: 1.0, mass_mult: 1.0 }),
        ..StringSetO::NONE
    },
);

// ---------------------------------------------------------------------------------------------------------------
// Pickups
// ---------------------------------------------------------------------------------------------------------------

/// What kind of transducer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupKind {
    /// Magnetic pickup (coil around magnets).
    Magnetic,
    /// Piezo element under the saddle.
    Piezo,
}

/// How the coils are connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoilWiring {
    /// One coil.
    Single,
    /// Two coils in series, opposite polarity (humbucking).
    SeriesHumbucking,
    /// Two coils in parallel, opposite polarity.
    ParallelHumbucking,
    /// Piezo, no coil.
    None,
}

/// Magnet material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Magnet {
    /// Alnico II.
    Alnico2,
    /// Alnico V.
    Alnico5,
    /// Ceramic (barium ferrite).
    Ceramic,
    /// None (piezo).
    NoMagnet,
}

crate::preset! {
    /// A pickup: the electrical and geometric constants the magnetic model needs (section 4.12).
    pub struct PickupDef / PickupDefO {
        /// Transducer kind.
        kind: PickupKind = PickupKind::Magnetic,
        /// Coil connection.
        wiring: CoilWiring = CoilWiring::Single,
        /// Number of coils.
        coils: u8 = 1,
        /// Magnet.
        magnet: Magnet = Magnet::Alnico5,
        /// DC resistance, ohms.
        dcr_ohm: f32 = 6000.0,
        /// Inductance, henries.
        inductance_h: f32 = 2.5,
        /// Winding capacitance, picofarads.
        capacitance_pf: f32 = 120.0,
        /// Magnetic aperture along the string (width of the sensed segment), mm.
        aperture_mm: f32 = 6.0,
        /// Distance between the two coils' centres along the string, mm (0 for one coil; a humbucker's two coils
        /// side by side). For a split coil, the halves' stagger.
        coil_spacing_mm: f32 = 0.0,
        /// Strings each coil reads: 0 = every coil reads every string (humbucker); n = coil `j` reads strings
        /// `j*n .. (j+1)*n` (a split coil: 2 on a 4-string bass).
        strings_per_coil: u8 = 0,
        /// Rest gap string to pole on the bass side (string 0), mm.
        gap_bass_mm: f32 = 3.0,
        /// Rest gap string to pole on the treble side (last string), mm.
        gap_treble_mm: f32 = 3.0,
        /// Effective pole radius, mm.
        pole_radius_mm: f32 = 1.6,
    }
}

lerp_impl!(PickupDef {
    lin: [dcr_ohm, inductance_h, capacitance_pf, aperture_mm, coil_spacing_mm, gap_bass_mm, gap_treble_mm, pole_radius_mm],
    log: [],
    step: [kind, wiring, coils, magnet],
    sub: []
});

/// The one table of the magnetic pickups' electrical values. **Totals**: a multi-coil pickup's DCR, inductance and
/// capacitance are those of the whole pickup as connected in its standard wiring (series humbucking), so a
/// humbucker's two coils are split from them by the adapter (`pickup::adapter`). Every value carries its source:
/// **[src]** a manufacturer or published figure (docs/pickup-simulation.md 1.6), **[verify]** a typical figure to
/// be checked against a spec sheet or a measurement, **[guess]** a placeholder.
pub static MAGNETIC_BASE: Layer<PickupDefO> = Layer::root("magnetic-base", PickupDefO::NONE);

/// Fender Precision split-coil (two halves, series humbucking, Alnico V): the pair's DCR 10.5 kOhm and inductance
/// 5.9 H **[src]** (Fender product page for the Pure Vintage '62 set, figures as reported in pickup-simulation 1.6).
/// Each half reads its own two strings (E-A and D-G) at its own position along the string: the halves are staggered
/// **[guess]** 10 mm; the aperture of a half along the string 12 mm **[guess]**; winding capacitance 150 pF **[guess]**.
pub static PRECISION_SPLIT_COIL: Layer<PickupDefO> = Layer::over(
    "precision-split-coil",
    &MAGNETIC_BASE,
    PickupDefO {
        wiring: Some(CoilWiring::SeriesHumbucking),
        coils: Some(2),
        magnet: Some(Magnet::Alnico5),
        dcr_ohm: Some(10_500.0),
        inductance_h: Some(5.9),
        capacitance_pf: Some(150.0),
        aperture_mm: Some(12.0),
        coil_spacing_mm: Some(10.0),
        strings_per_coil: Some(2),
        gap_bass_mm: Some(3.0),
        gap_treble_mm: Some(3.0),
        ..PickupDefO::NONE
    },
);

/// Jazz Bass bridge single coil, Alnico II: DCR 7.5 kOhm, inductance 3.35 H **[src]** (Fender Jazz Bass '62 style
/// set, pickup-simulation 1.6). Aperture 14 mm, capacitance 110 pF **[guess]**.
pub static JAZZ_BRIDGE_SINGLE: Layer<PickupDefO> = Layer::over(
    "jazz-bridge-single",
    &MAGNETIC_BASE,
    PickupDefO {
        magnet: Some(Magnet::Alnico2),
        dcr_ohm: Some(7_500.0),
        inductance_h: Some(3.35),
        capacitance_pf: Some(110.0),
        aperture_mm: Some(14.0),
        ..PickupDefO::NONE
    },
);

/// Jazz Bass neck single coil, Alnico II: DCR 7.25 kOhm, inductance 3.2 H **[src]** (same set as the bridge).
/// Aperture 14 mm, capacitance 110 pF **[guess]**.
pub static JAZZ_NECK_SINGLE: Layer<PickupDefO> = Layer::over(
    "jazz-neck-single",
    &MAGNETIC_BASE,
    PickupDefO {
        magnet: Some(Magnet::Alnico2),
        dcr_ohm: Some(7_250.0),
        inductance_h: Some(3.2),
        capacitance_pf: Some(110.0),
        aperture_mm: Some(14.0),
        ..PickupDefO::NONE
    },
);

/// Strat single coil, Alnico V staggered: DCR 5.9 kOhm and inductance 2.4 H **[verify]**, the middle of the typical
/// vintage range 5.6-6.2 kOhm and 2.2-2.6 H (pickup-simulation 1.6; no published set in our sources). Aperture 6 mm,
/// capacitance 90 pF, staggered poles 3.2 mm (bass) and 2.2 mm (treble) **[guess]**.
pub static STRAT_SINGLE: Layer<PickupDefO> = Layer::over(
    "strat-single",
    &MAGNETIC_BASE,
    PickupDefO {
        dcr_ohm: Some(5_900.0),
        inductance_h: Some(2.4),
        capacitance_pf: Some(90.0),
        aperture_mm: Some(6.0),
        gap_bass_mm: Some(3.2),
        gap_treble_mm: Some(2.2),
        ..PickupDefO::NONE
    },
);

/// PAF-style humbucker, Alnico II, two coils in series: pair DCR about 7.7 kOhm and inductance about 4.5 H
/// **[verify: Seymour Duncan SH-1 '59 / Gibson '57 Classic spec sheets]**; coils 19 mm apart (pickup-simulation 1.7
/// **[verify]**), aperture 14 mm **[guess]**.
pub static PAF: Layer<PickupDefO> = Layer::over(
    "paf",
    &MAGNETIC_BASE,
    PickupDefO {
        wiring: Some(CoilWiring::SeriesHumbucking),
        coils: Some(2),
        magnet: Some(Magnet::Alnico2),
        dcr_ohm: Some(7_700.0),
        inductance_h: Some(4.5),
        capacitance_pf: Some(130.0),
        aperture_mm: Some(14.0),
        coil_spacing_mm: Some(19.0),
        gap_bass_mm: Some(3.0),
        gap_treble_mm: Some(2.5),
        ..PickupDefO::NONE
    },
);

/// Piezo under the saddle: a capacitive source of about 1.5 nF **[guess]**; no coil, no magnet.
pub static PIEZO_UNDERSADDLE: Layer<PickupDefO> = Layer::over(
    "piezo-undersaddle",
    &MAGNETIC_BASE,
    PickupDefO {
        kind: Some(PickupKind::Piezo),
        wiring: Some(CoilWiring::None),
        coils: Some(0),
        magnet: Some(Magnet::NoMagnet),
        dcr_ohm: Some(0.0),
        inductance_h: Some(0.0),
        capacitance_pf: Some(1500.0),
        aperture_mm: Some(2.0),
        ..PickupDefO::NONE
    },
);

/// Most pickups one model can place.
pub const MAX_PICKUPS: usize = 4;

/// A pickup placed on the string: position as a fraction of the scale length measured from the bridge.
#[derive(Clone, Copy, Debug)]
pub struct PickupAt {
    /// The pickup layer.
    pub pickup: &'static Layer<PickupDefO>,
    /// Distance from the bridge, fraction of the scale length (0 = bridge, 1 = nut).
    pub position: f32,
}

/// A set of placed pickups, ordered from the bridge to the neck.
#[derive(Debug)]
pub struct PickupSetup {
    /// Name for the UI.
    pub name: &'static str,
    /// Up to [`MAX_PICKUPS`] pickups, bridge-most first.
    pub pickups: &'static [PickupAt],
}

/// A setup with the wiring its pickups are connected by: the unit `k` of `wiring` is the pickup `k` of `setup`.
/// This is what `pickup::adapter::magnetic_params` turns into the magnetic stage's constants, so a rig fully
/// specifies an instrument's pickups.
#[derive(Debug)]
pub struct PickupRig {
    /// The placed pickups.
    pub setup: &'static PickupSetup,
    /// Their selector, pots and tones (`pickup::presets`).
    pub wiring: &'static WiringSchematic,
}

/// No pickups (acoustic models).
pub static NO_PICKUPS: PickupSetup = PickupSetup { name: "none", pickups: &[] };
pub static NO_RIG: PickupRig = PickupRig { setup: &NO_PICKUPS, wiring: &NO_WIRING };

/// Precision: one split coil about 0.165 of the scale length from the bridge, 137 to 152 mm from the bridge over
/// the 864 mm scale **[forum-based, docs/baixo-lm-precision.md 4: 0.165 +/- 0.01]**.
pub static PRECISION_SETUP: PickupSetup =
    PickupSetup { name: "precision", pickups: &[PickupAt { pickup: &PRECISION_SPLIT_COIL, position: 0.165 }] };
/// The Precision's pickup and its wiring.
pub static PRECISION_RIG: PickupRig = PickupRig { setup: &PRECISION_SETUP, wiring: &PRECISION_WIRING };

/// Jazz '60s: bridge and neck single coils 91 mm (3.6 in) apart centre to centre **[src: Wikipedia, 1960 to 1970]**.
/// The bridge pickup at 0.09 of the scale **[guess]**; the neck one at 0.09 + 91 mm / 863.6 mm = 0.1954 **[calc]**.
pub static JAZZ_SETUP: PickupSetup = PickupSetup {
    name: "jazz",
    pickups: &[
        PickupAt { pickup: &JAZZ_BRIDGE_SINGLE, position: 0.09 },
        PickupAt { pickup: &JAZZ_NECK_SINGLE, position: 0.1954 },
    ],
};
/// The Jazz Bass's pickups and their wiring.
pub static JAZZ_RIG: PickupRig = PickupRig { setup: &JAZZ_SETUP, wiring: &JAZZ_WIRING };

/// Strat: bridge, middle, neck single coils at 55, 110 and 160 mm from the saddle on a 648 mm scale
/// (0.085, 0.17, 0.247 of the scale) **[verify: pickup-simulation 5.1, from the standard Strat layout]**.
pub static STRAT_SETUP: PickupSetup = PickupSetup {
    name: "strat",
    pickups: &[
        PickupAt { pickup: &STRAT_SINGLE, position: 0.085 },
        PickupAt { pickup: &STRAT_SINGLE, position: 0.17 },
        PickupAt { pickup: &STRAT_SINGLE, position: 0.247 },
    ],
};
/// The Stratocaster's pickups and their wiring.
pub static STRAT_RIG: PickupRig = PickupRig { setup: &STRAT_SETUP, wiring: &STRAT_WIRING };

/// Les Paul: bridge and neck humbuckers, centres at 0.0859 and 0.2453 of the 24.75 inch scale (54 and 154 mm from
/// the saddle) **[verify: standard Les Paul layout]**.
pub static LES_PAUL_SETUP: PickupSetup = PickupSetup {
    name: "les-paul",
    pickups: &[
        PickupAt { pickup: &PAF, position: 0.0859 },
        PickupAt { pickup: &PAF, position: 0.2453 },
    ],
};
/// The Les Paul's pickups and their wiring.
pub static LES_PAUL_RIG: PickupRig = PickupRig { setup: &LES_PAUL_SETUP, wiring: &LES_PAUL_WIRING };

// ---------------------------------------------------------------------------------------------------------------
// Bodies and woods
// ---------------------------------------------------------------------------------------------------------------

/// Wood species.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wood {
    /// Alder.
    Alder,
    /// Swamp ash.
    Ash,
    /// Hard maple.
    Maple,
    /// Mahogany.
    Mahogany,
    /// Sitka spruce (tops).
    Spruce,
    /// Rosewood.
    Rosewood,
    /// Ebony: the fingerboard of the upright bass and of the classical fretless basses **[src: general practice]**.
    /// Its density and modulus are not in the table of the bodies: a board wood only (the neck's mass is its own).
    Ebony,
}

crate::preset! {
    /// A body (or a wood, as the base of bodies): density, stiffness along the grain and internal damping, which
    /// feed the body's modal set (section 4.11).
    pub struct BodyDef / BodyDefO {
        /// Species.
        wood: Wood = Wood::Alder,
        /// Density at 12 % moisture, kg/m^3.
        density_kg_m3: f32 = 410.0,
        /// Young's modulus along the grain, Pa.
        e_long_pa: f32 = 9.5e9,
        /// Loss factor (tan delta) along the grain, dimensionless.
        loss_tan: f32 = 0.008,
        /// Mass of the finished body, kg.
        mass_kg: f32 = 2.0,
    }
}

lerp_impl!(BodyDef { lin: [loss_tan], log: [density_kg_m3, e_long_pa, mass_kg], step: [wood], sub: [] });

// Wood figures: density and modulus from the USDA Forest Products Laboratory "Wood Handbook" (FPL-GTR-190),
// chapter 5, tables of green/12 % properties, rounded **[verify against the table rows]**; loss factor along the
// grain from Wegst, "Wood for sound", Am. J. Botany 93 (2006) **[verify]**: 0.006-0.010 for tonewoods, spruce lowest.

/// Alder (red alder): about 410 kg/m^3, 9.5 GPa **[verify: Wood Handbook]**, loss 0.009 **[guess]**.
pub static WOOD_ALDER: Layer<BodyDefO> = Layer::root(
    "wood-alder",
    BodyDefO {
        wood: Some(Wood::Alder),
        density_kg_m3: Some(410.0),
        e_long_pa: Some(9.5e9),
        loss_tan: Some(0.009),
        mass_kg: None,
    },
);
/// Swamp ash: about 480 kg/m^3, 10 GPa **[guess: lighter than white ash's 600 kg/m^3 / 12 GPa]**.
pub static WOOD_ASH: Layer<BodyDefO> = Layer::root(
    "wood-ash",
    BodyDefO {
        wood: Some(Wood::Ash),
        density_kg_m3: Some(480.0),
        e_long_pa: Some(10.0e9),
        loss_tan: Some(0.008),
        mass_kg: None,
    },
);
/// Hard maple: about 630 kg/m^3, 12.6 GPa **[verify: Wood Handbook]**, loss 0.007 **[guess]**.
pub static WOOD_MAPLE: Layer<BodyDefO> = Layer::root(
    "wood-maple",
    BodyDefO {
        wood: Some(Wood::Maple),
        density_kg_m3: Some(630.0),
        e_long_pa: Some(12.6e9),
        loss_tan: Some(0.007),
        mass_kg: None,
    },
);
/// Mahogany: about 500 kg/m^3, 10.3 GPa **[verify: Wood Handbook]**, loss 0.008 **[guess]**.
pub static WOOD_MAHOGANY: Layer<BodyDefO> = Layer::root(
    "wood-mahogany",
    BodyDefO {
        wood: Some(Wood::Mahogany),
        density_kg_m3: Some(500.0),
        e_long_pa: Some(10.3e9),
        loss_tan: Some(0.008),
        mass_kg: None,
    },
);
/// Sitka spruce top: about 400 kg/m^3, 10 GPa along the grain, loss 0.006 **[verify: Wood Handbook; Wegst 2006]**.
pub static WOOD_SPRUCE_TOP: Layer<BodyDefO> = Layer::root(
    "wood-spruce-top",
    BodyDefO {
        wood: Some(Wood::Spruce),
        density_kg_m3: Some(400.0),
        e_long_pa: Some(10.0e9),
        loss_tan: Some(0.006),
        mass_kg: None,
    },
);

/// A solid alder electric-bass body, 2.0 kg finished **[guess]**.
pub static BODY_SOLID_ALDER_BASS: Layer<BodyDefO> =
    Layer::over("body-solid-alder-bass", &WOOD_ALDER, BodyDefO { mass_kg: Some(2.0), ..BodyDefO::NONE });
/// The same in swamp ash, a bit heavier **[guess]**.
pub static BODY_SOLID_ASH_BASS: Layer<BodyDefO> =
    Layer::over("body-solid-ash-bass", &WOOD_ASH, BodyDefO { mass_kg: Some(2.3), ..BodyDefO::NONE });
/// A solid mahogany guitar body (Les Paul-class), 3.0 kg **[guess]**.
pub static BODY_SOLID_MAHOGANY_GUITAR: Layer<BodyDefO> =
    Layer::over("body-solid-mahogany-guitar", &WOOD_MAHOGANY, BodyDefO { mass_kg: Some(3.0), ..BodyDefO::NONE });

// ---------------------------------------------------------------------------------------------------------------
// Necks and frets
// ---------------------------------------------------------------------------------------------------------------

crate::preset! {
    /// A neck with its frets: the scale and the fret geometry the fretting logic uses (section 4.17).
    pub struct NeckDef / NeckDefO {
        /// Scale length (nut to saddle), metres.
        scale_length_m: f32 = 0.6477,
        /// Number of frets.
        frets: u8 = 21,
        /// Fret wire crown width, mm.
        fret_width_mm: f32 = 2.0,
        /// Fret wire crown height above the board, mm.
        fret_height_mm: f32 = 1.1,
        /// Neck wood.
        neck_wood: Wood = Wood::Maple,
        /// Fingerboard wood.
        board_wood: Wood = Wood::Rosewood,
        /// Mass of the neck, kg.
        mass_kg: f32 = 0.45,
        /// Nut width (the spacing of the nut's slots across the fingerboard, from the outside strings' centres to
        /// the edges, as the maker quotes it), mm. Modern Fender 1.625 in = 41.3 mm **[src: docs/baixo-lm-precision.md]**.
        nut_width_mm: f32 = 41.3,
        /// Fingerboard radius, mm. Modern Fender 9.5 in = 241 mm **[src: docs/baixo-lm-precision.md, retailer quoting Fender]**.
        fingerboard_radius_mm: f32 = 241.0,
    }
}

lerp_impl!(NeckDef {
    lin: [fret_width_mm, fret_height_mm, nut_width_mm, fingerboard_radius_mm],
    log: [scale_length_m, mass_kg],
    step: [frets, neck_wood, board_wood],
    sub: []
});

// Scale lengths: Fender 34 in = 0.8636 m (Precision/Jazz), 25.5 in = 0.6477 m (Strat/Tele), Gibson 24.75 in =
// 0.62865 m **[src: manufacturers' published specifications]**. Fret wire 0.080 x 0.043 in = 2.03 x 1.09 mm
// (the "vintage" class of the Dunlop fret wire catalogue) **[verify]**. Neck masses **[guess]**.

/// Maple neck, 34 in, 20 frets, rosewood board, vintage wire (Precision 1960 class). Nut 41.3 mm and radius 241 mm:
/// the modern Fender figures of the Precision **[src: docs/baixo-lm-precision.md; the '57 nut is unverified]**.
pub static NECK_MAPLE_BASS_34_20: Layer<NeckDefO> = Layer::root(
    "neck-maple-bass-34-20",
    NeckDefO {
        scale_length_m: Some(0.8636),
        frets: Some(20),
        fret_width_mm: Some(2.03),
        fret_height_mm: Some(1.09),
        neck_wood: Some(Wood::Maple),
        board_wood: Some(Wood::Rosewood),
        mass_kg: Some(0.8),
        nut_width_mm: Some(41.3),
        fingerboard_radius_mm: Some(241.0),
    },
);
/// The same neck with a maple board (the 1970s variant of section 3.3).
pub static NECK_MAPLE_BASS_34_20_MAPLE_BOARD: Layer<NeckDefO> = Layer::over(
    "neck-maple-bass-34-20-maple-board",
    &NECK_MAPLE_BASS_34_20,
    NeckDefO { board_wood: Some(Wood::Maple), ..NeckDefO::NONE },
);
/// Maple neck, 25.5 in, 21 frets, rosewood board (Strat class).
pub static NECK_MAPLE_STRAT_25_5_21: Layer<NeckDefO> = Layer::root(
    "neck-maple-strat-25-5-21",
    NeckDefO {
        scale_length_m: Some(0.6477),
        frets: Some(21),
        fret_width_mm: Some(2.03),
        fret_height_mm: Some(1.09),
        neck_wood: Some(Wood::Maple),
        board_wood: Some(Wood::Rosewood),
        mass_kg: Some(0.45),
        ..NeckDefO::NONE
    },
);
/// Mahogany neck, 24.75 in, 22 frets (Les Paul class).
pub static NECK_MAHOGANY_LP_24_75_22: Layer<NeckDefO> = Layer::over(
    "neck-mahogany-lp-24-75-22",
    &NECK_MAPLE_STRAT_25_5_21,
    NeckDefO {
        scale_length_m: Some(0.62865),
        frets: Some(22),
        neck_wood: Some(Wood::Mahogany),
        mass_kg: Some(0.55),
        ..NeckDefO::NONE
    },
);

// ---------------------------------------------------------------------------------------------------------------
// Hammers
// ---------------------------------------------------------------------------------------------------------------

crate::preset! {
    /// A piano hammer: mass and the nonlinear felt law `F = K * compression^p` (section 4.8).
    pub struct HammerDef / HammerDefO {
        /// Hammer head mass, kg.
        mass_kg: f32 = 0.003,
        /// Felt stiffness K, N / m^p.
        stiffness_k: f32 = 4.5e9,
        /// Felt exponent p.
        exponent: f32 = 2.5,
        /// Hysteresis time constant (Stulov mu), dimensionless ratio of felt recovery lag **[guess]**.
        hysteresis: f32 = 0.3,
    }
}

lerp_impl!(HammerDef { lin: [hysteresis, exponent], log: [mass_kg, stiffness_k], step: [], sub: [] });

/// Steel concert-grand hammer at middle C, new felt: m = 2.97 g, K = 4.5e9, p = 2.5 after Chaigne and Askenfelt,
/// "Numerical simulations of piano strings II", JASA 95 (1994), Table I **[verify the table row]**.
pub static STEINWAY_D_FELT_NEW: Layer<HammerDefO> = Layer::root(
    "steinway-d-felt-new",
    HammerDefO { mass_kg: Some(0.00297), stiffness_k: Some(4.5e9), exponent: Some(2.5), hysteresis: Some(0.3) },
);
/// The same felt worn flat: harder contact, brighter attack: K x2, p +0.3 **[guess, to be fitted from lab data]**.
pub static STEINWAY_D_FELT_WORN: Layer<HammerDefO> = Layer::over(
    "steinway-d-felt-worn",
    &STEINWAY_D_FELT_NEW,
    HammerDefO { stiffness_k: Some(9.0e9), exponent: Some(2.8), ..HammerDefO::NONE },
);
/// A softer, rounder upright-class hammer: K x0.6 **[guess]**.
pub static YAMAHA_UPRIGHT_FELT_NEW: Layer<HammerDefO> = Layer::over(
    "yamaha-upright-felt-new",
    &STEINWAY_D_FELT_NEW,
    HammerDefO { mass_kg: Some(0.0027), stiffness_k: Some(2.7e9), ..HammerDefO::NONE },
);

// ---------------------------------------------------------------------------------------------------------------
// Bridges
// ---------------------------------------------------------------------------------------------------------------

/// Bridge or saddle material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeMaterial {
    /// Steel saddles on a metal plate.
    Steel,
    /// Brass saddles.
    Brass,
    /// Bone saddle in a wooden bridge.
    Bone,
    /// Wooden bridge (piano, soundboard).
    Wood,
}

crate::preset! {
    /// A bridge: the string's termination to the body (section 2.4).
    pub struct BridgeDef / BridgeDefO {
        /// Material.
        material: BridgeMaterial = BridgeMaterial::Steel,
        /// Moving mass of the bridge or saddle assembly, kg.
        mass_kg: f32 = 0.2,
        /// Break angle of the string over the saddle, degrees.
        break_angle_deg: f32 = 8.0,
        /// How much string energy the termination absorbs into the body, 0 (rigid) to 1.
        coupling_loss: f32 = 0.05,
    }
}

lerp_impl!(BridgeDef { lin: [break_angle_deg, coupling_loss], log: [mass_kg], step: [material], sub: [] });

/// Fender-style four-saddle steel bridge plate: assembly about 0.3 kg **[guess]**.
pub static BRIDGE_FENDER_BASS_STEEL: Layer<BridgeDefO> = Layer::root(
    "bridge-fender-bass-steel",
    BridgeDefO {
        material: Some(BridgeMaterial::Steel),
        mass_kg: Some(0.3),
        break_angle_deg: Some(12.0),
        coupling_loss: Some(0.04),
    },
);
/// Strat-style tremolo block: steel saddles over a heavy block, about 0.45 kg **[guess]**.
pub static BRIDGE_STRAT_TREMOLO: Layer<BridgeDefO> = Layer::over(
    "bridge-strat-tremolo",
    &BRIDGE_FENDER_BASS_STEEL,
    BridgeDefO { mass_kg: Some(0.45), break_angle_deg: Some(8.0), coupling_loss: Some(0.07), ..BridgeDefO::NONE },
);
/// Acoustic guitar bone saddle in a rosewood bridge: light, strongly coupled to the top **[guess]**.
pub static BRIDGE_ACOUSTIC_BONE: Layer<BridgeDefO> = Layer::root(
    "bridge-acoustic-bone",
    BridgeDefO {
        material: Some(BridgeMaterial::Bone),
        mass_kg: Some(0.03),
        break_angle_deg: Some(15.0),
        coupling_loss: Some(0.2),
    },
);

/// Resolve every layer of this module: used by the tests and by anything that wants to list all examples.
pub fn all_string_sets() -> [&'static Layer<StringSetO>; 11] {
    [
        &ROUNDWOUND_NICKEL_045_105,
        &FLATWOUND_SS,
        &TAPEWOUND,
        &ROUNDWOUND_NICKEL_DEAD,
        &NYLON_CLASSICAL_NORMAL_TENSION,
        &PLAIN_STEEL_010,
        &PHOSPHOR_BRONZE_012_054,
        &PIANO_WIRE_A4,
        &GUT_UPRIGHT_E1,
        &STEEL_ORCHESTRAL_UPRIGHT_E1,
        &NYLON_WOUND_GUITARRON,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::Resolve;

    #[test]
    fn impedance_of_the_lowest_string_is_sqrt_t_mu() {
        let s = ROUNDWOUND_NICKEL_045_105.resolve();
        let z = s.impedance_at(0.8636, 41.2034);
        let want = (f64::from(s.tension_n) * f64::from(s.linear_density_kg_m)).sqrt();
        assert!((f64::from(z) - want).abs() / want < 0.01, "{z} vs {want}");
        assert!(s.impedance_at(0.8636, 98.0) < z);
    }

    #[test]
    fn every_string_set_resolves_and_obeys_mersenne_scale() {
        for l in all_string_sets() {
            let s = l.resolve();
            assert!(s.tension_n > 10.0 && s.tension_n < 2000.0, "{}: {}", l.name, s.tension_n);
            assert!(s.linear_density_kg_m > 0.0 && s.t60_high_s > 0.0 && s.t60_low_s >= s.t60_high_s, "{}", l.name);
            assert!(s.age.t60_high_mult <= 1.0 && s.age.t60_high_mult > 0.0, "{}", l.name);
        }
        // bass E1: mu * (2 L f)^2 with the published geometry
        let s = ROUNDWOUND_NICKEL_045_105.resolve();
        let hz = 41.203f64;
        let want = f64::from(s.linear_density_kg_m) * (2.0 * 0.8636 * hz).powi(2);
        assert!((f64::from(s.tension_n) - want).abs() / want < 0.005, "{} vs {want}", s.tension_n);
        // guitar high E: 16.3 lbf = 72.5 N
        let g = PLAIN_STEEL_010.resolve();
        assert!((g.tension_n - 72.6).abs() < 1.0, "{}", g.tension_n);
        let mu = core::f32::consts::FRAC_PI_4 * (g.gauge_mm * 1e-3).powi(2) * g.core_density_kg_m3;
        assert!((mu - g.linear_density_kg_m).abs() / mu < 0.02, "mu {mu}");
        // nylon: 8.4 kgf class
        let n = NYLON_CLASSICAL_NORMAL_TENSION.resolve();
        assert!((n.tension_n / 9.80665 - 8.4).abs() < 0.3);
    }

    #[test]
    fn variations_inherit_the_roundwound_geometry_and_change_only_their_own_fields() {
        let r = ROUNDWOUND_NICKEL_045_105.resolve();
        let f = FLATWOUND_SS.resolve();
        let t = TAPEWOUND.resolve();
        assert_eq!(f.gauge_mm, r.gauge_mm);
        assert_eq!(t.gauge_mm, r.gauge_mm);
        assert!(f.t60_high_s < r.t60_high_s && t.t60_high_s < f.t60_high_s, "roundwound > flat > tape in brightness");
        assert_eq!(t.winding, Winding::Tape);
    }

    #[test]
    fn age_curve_is_identity_at_zero_and_endpoint_at_one() {
        let s = ROUNDWOUND_NICKEL_045_105.resolve();
        assert_eq!(s.aged(0.0), s);
        let o = s.aged(1.0);
        assert!((o.t60_high_s - s.t60_high_s * 0.22).abs() < 1e-5);
        assert!((o.t60_low_s - s.t60_low_s * 0.85).abs() < 1e-5);
        let mid = s.aged(0.5);
        let geo = s.t60_high_s * libm::sqrtf(0.22);
        assert!((mid.t60_high_s - geo).abs() < 1e-4);
        // out of range clamps
        assert_eq!(s.aged(-1.0), s);
        assert_eq!(s.aged(7.0), s.aged(1.0));
    }

    #[test]
    fn lerp_between_component_presets_hits_both_ends_and_switches_enums_at_half() {
        let a = ROUNDWOUND_NICKEL_045_105.resolve();
        let b = FLATWOUND_SS.resolve();
        assert_eq!(StringSet::lerp(&a, &b, 0.0), a);
        assert_eq!(StringSet::lerp(&a, &b, 1.0), b);
        let m = StringSet::lerp(&a, &b, 0.25);
        assert_eq!(m.winding, Winding::Round);
        assert!(m.t60_high_s < a.t60_high_s && m.t60_high_s > b.t60_high_s);
        assert_eq!(StringSet::lerp(&a, &b, 0.5).winding, Winding::Flat);
        // monotonic in t
        let mut prev = f32::MAX;
        for i in 0..=10 {
            let v = StringSet::lerp(&a, &b, i as f32 / 10.0).t60_high_s;
            assert!(v <= prev + 1e-6);
            prev = v;
        }
    }

    #[test]
    fn pickups_resolve_with_published_class_values() {
        let p = PRECISION_SPLIT_COIL.resolve();
        assert_eq!((p.coils, p.wiring), (2, CoilWiring::SeriesHumbucking));
        assert!((p.dcr_ohm - 10_500.0).abs() < 1.0 && (p.inductance_h - 5.9).abs() < 1e-6);
        let s = STRAT_SINGLE.resolve();
        assert!(s.dcr_ohm > 5_000.0 && s.dcr_ohm < 6_500.0 && s.inductance_h > 1.5 && s.inductance_h < 3.0);
        let paf = PAF.resolve();
        assert!(paf.dcr_ohm > s.dcr_ohm && paf.inductance_h > s.inductance_h, "a humbucker is bigger than a single");
        let z = PIEZO_UNDERSADDLE.resolve();
        assert_eq!((z.kind, z.inductance_h, z.coils), (PickupKind::Piezo, 0.0, 0));
        // the magnetic base is root-complete: no unset field
        assert_eq!(MAGNETIC_BASE.resolve(), <PickupDef as crate::preset::Resolved>::ROOT);
    }

    #[test]
    fn pickup_setups_are_ordered_bridge_first_and_in_range() {
        for s in [&PRECISION_SETUP, &JAZZ_SETUP, &STRAT_SETUP] {
            assert!(!s.pickups.is_empty() && s.pickups.len() <= MAX_PICKUPS, "{}", s.name);
            for w in s.pickups.windows(2) {
                assert!(w[0].position < w[1].position, "{}", s.name);
            }
            for p in s.pickups {
                assert!(p.position > 0.0 && p.position < 0.5);
                p.pickup.resolve();
            }
        }
        assert!(NO_PICKUPS.pickups.is_empty());
    }

    #[test]
    fn woods_bodies_necks_hammers_bridges_resolve_inherit_and_are_sane() {
        for w in [&WOOD_ALDER, &WOOD_ASH, &WOOD_MAPLE, &WOOD_MAHOGANY, &WOOD_SPRUCE_TOP] {
            let b = w.resolve();
            assert!(
                b.density_kg_m3 > 300.0 && b.density_kg_m3 < 800.0 && b.e_long_pa > 5e9 && b.e_long_pa < 2e10,
                "{}",
                w.name
            );
            assert!(b.loss_tan > 0.002 && b.loss_tan < 0.03);
        }
        assert!(WOOD_MAPLE.resolve().density_kg_m3 > WOOD_ALDER.resolve().density_kg_m3);
        let body = BODY_SOLID_ALDER_BASS.resolve();
        assert_eq!(body.wood, Wood::Alder);
        assert_eq!(body.e_long_pa, WOOD_ALDER.resolve().e_long_pa);
        assert_eq!(body.mass_kg, 2.0);
        assert!(BODY_SOLID_ASH_BASS.resolve().mass_kg > body.mass_kg);
        assert_eq!(BODY_SOLID_MAHOGANY_GUITAR.resolve().wood, Wood::Mahogany);

        let n = NECK_MAPLE_BASS_34_20.resolve();
        assert_eq!((n.frets, n.scale_length_m), (20, 0.8636));
        let n2 = NECK_MAPLE_BASS_34_20_MAPLE_BOARD.resolve();
        assert_eq!((n2.board_wood, n2.frets, n2.scale_length_m), (Wood::Maple, 20, 0.8636));
        assert_eq!(NECK_MAHOGANY_LP_24_75_22.resolve().scale_length_m, 0.62865);
        assert_eq!(NECK_MAPLE_STRAT_25_5_21.resolve().scale_length_m, 0.6477);

        let new = STEINWAY_D_FELT_NEW.resolve();
        let worn = STEINWAY_D_FELT_WORN.resolve();
        assert_eq!(worn.mass_kg, new.mass_kg);
        assert!(worn.stiffness_k > new.stiffness_k);
        assert!(YAMAHA_UPRIGHT_FELT_NEW.resolve().stiffness_k < new.stiffness_k);
        let mid = HammerDef::lerp(&new, &worn, 0.5);
        assert!(mid.stiffness_k > new.stiffness_k && mid.stiffness_k < worn.stiffness_k);
        assert!((mid.stiffness_k - 4.5e9 * libm::sqrtf(2.0)).abs() / mid.stiffness_k < 1e-4);

        assert!(BRIDGE_STRAT_TREMOLO.resolve().mass_kg > BRIDGE_FENDER_BASS_STEEL.resolve().mass_kg);
        assert_eq!(BRIDGE_STRAT_TREMOLO.resolve().material, BridgeMaterial::Steel);
        assert_eq!(BRIDGE_ACOUSTIC_BONE.resolve().material, BridgeMaterial::Bone);
    }

    #[test]
    fn the_precision_pickup_sits_at_0_165_of_the_scale() {
        // docs/baixo-lm-precision.md 4: 137 to 152 mm from the bridge over 864 mm
        assert_eq!(PRECISION_SETUP.pickups[0].position, 0.165);
        let mm = PRECISION_SETUP.pickups[0].position * 863.6;
        assert!(mm > 137.0 - 2.0 && mm < 152.0 + 2.0, "{mm} mm");
    }

    #[test]
    fn the_jazz_pickups_are_91_mm_apart() {
        let gap = (JAZZ_SETUP.pickups[1].position - JAZZ_SETUP.pickups[0].position) * 863.6;
        assert!((gap - 91.0).abs() < 0.5, "{gap} mm");
    }

    #[test]
    fn nut_width_and_fingerboard_radius_carry_their_sourced_values() {
        // Precision: 1.625 in nut and 9.5 in radius, the modern Fender figures (docs/baixo-lm-precision.md)
        let p = NECK_MAPLE_BASS_34_20.resolve();
        assert!((p.nut_width_mm - 41.3).abs() < 1e-4 && (p.fingerboard_radius_mm - 241.0).abs() < 1e-4);
        // a field a layer does not set takes the root default (the same figures)
        assert_eq!(NECK_MAPLE_STRAT_25_5_21.resolve().nut_width_mm, 41.3);
        // a neck layer over the base changes only its own
        let j = NeckDefO { nut_width_mm: Some(38.1), ..NeckDefO::NONE };
        assert_eq!(j.nut_width_mm, Some(38.1));
    }

    #[test]
    fn ebony_is_a_wood_for_boards() {
        assert_eq!(NECK_MAPLE_BASS_34_20.resolve().board_wood, Wood::Rosewood);
        let n = NeckDefO { board_wood: Some(Wood::Ebony), ..NeckDefO::NONE };
        assert_eq!(n.board_wood, Some(Wood::Ebony));
    }

    #[test]
    fn upright_and_guitarron_sets_resolve_with_their_materials_and_consistent_tensions() {
        let gut = GUT_UPRIGHT_E1.resolve();
        let steel = STEEL_ORCHESTRAL_UPRIGHT_E1.resolve();
        assert_eq!((gut.material, steel.material), (StringMaterial::Gut, StringMaterial::Steel));
        assert!(gut.inharm_scale < steel.inharm_scale && gut.stiffness_e_pa < steel.stiffness_e_pa);
        assert!(steel.tension_n > gut.tension_n, "a heavier steel E1 at the same pitch and scale");
        for (s, name) in [(gut, "gut"), (steel, "steel")] {
            let want = f64::from(s.linear_density_kg_m) * (2.0 * 1.05 * 41.203f64).powi(2);
            assert!((f64::from(s.tension_n) - want).abs() / want < 0.01, "{name}");
        }
        let g = NYLON_WOUND_GUITARRON.resolve();
        assert!(g.is_mixed() && g.top_count == 3);
        assert_eq!(g.top_material, StringMaterial::Nylon);
        let top = g.top_set();
        assert_eq!((top.material, top.winding, top.top_count), (StringMaterial::Nylon, Winding::Plain, 0));
        assert!(top.linear_density_kg_m < g.linear_density_kg_m);
        // the strings: the bottom three use the set, the top three the nylon
        assert_eq!(g.for_string(0, 6).material, g.material);
        assert_eq!(g.for_string(5, 6).material, StringMaterial::Nylon);
        // a set with no top strings is the same set for every string
        let r = ROUNDWOUND_NICKEL_045_105.resolve();
        assert!(!r.is_mixed() && r.for_string(5, 6) == r);
    }

    #[test]
    fn a_mixed_set_lerps_between_its_own_top_and_base() {
        let a = NYLON_WOUND_GUITARRON.resolve();
        let b = ROUNDWOUND_NICKEL_045_105.resolve();
        assert_eq!(StringSet::lerp(&a, &b, 0.0), a);
        assert_eq!(StringSet::lerp(&a, &b, 1.0), b);
        let m = StringSet::lerp(&a, &b, 0.5);
        assert!(m.top_tension_n > a.top_tension_n.min(b.top_tension_n) - 1e-3);
    }

    #[test]
    fn mix_helpers_clamp_and_hit_ends() {
        assert_eq!(mix(2.0, 4.0, -1.0), 2.0);
        assert_eq!(mix(2.0, 4.0, 2.0), 4.0);
        assert_eq!(mix(2.0, 4.0, 0.5), 3.0);
        assert!((mix_log(1.0, 100.0, 0.5) - 10.0).abs() < 1e-4);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Five- and six-string sets (low B0). Appended for the Jazz Bass V and the Ibanez SR506 (docs/baixo-lm-models.md 7, 8).
// ---------------------------------------------------------------------------------------------------------------

/// Round-wound nickel 5-string set, 45-65-85-105-130 (G2 D2 A1 E1 B0), 34 in scale. The set describes its lowest
/// string, the B0 at .130 in = 3.302 mm: linear density scaled from the 4-string .105 in layer by the diameter
/// ratio, (3.302/2.667)^2 times 0.0357 = 0.05472 kg/m **[calc]** (the same scaling reproduces the retailer's
/// published tensions of the D'Addario EXL170 set to about 4 %, see the docs). Tension of that string by Mersenne at
/// 30.868 Hz on 0.8636 m: T = mu (2 L f)^2 = 0.05472 x 2842.5 = 155.5 N = 35.0 lbf **[calc]**. The other strings and
/// their per-string tensions and inharmonicity are in docs/baixo-lm-models.md 7.4; the decays and ageing are the
/// 4-string layer's **[guess]**.
pub static ROUNDWOUND_NICKEL_5_045_130: Layer<StringSetO> = Layer::over(
    "roundwound-nickel-5-045-130",
    &ROUNDWOUND_NICKEL_045_105,
    StringSetO {
        gauge_mm: Some(3.302),
        gauges_mm: Some([3.302, 2.667, 2.159, 1.651, 1.143, 0.0]),
        linear_density_kg_m: Some(0.05472),
        tension_n: Some(155.5),
        ..StringSetO::NONE
    },
);

/// Round-wound nickel 6-string set, 32-45-65-85-105-130 (C3 G2 D2 A1 E1 B0), 34 in scale. The lowest string is the
/// same B0 .130 as the 5-string set, so the set's own numbers are the same; the top C3 at .032 in (0.813 mm) is
/// listed in docs/baixo-lm-models.md 8.4 (its tension 38.1 lbf by Mersenne **[calc]**). The set lists every
/// string's gauge (`gauges_mm`): mass, tension (Mersenne at the real pitch) and impedance come from each string's own.
/// [guess] that the .032 is wound in practice (most 32 sets are plain steel).
pub static ROUNDWOUND_NICKEL_6_032_130: Layer<StringSetO> = Layer::over(
    "roundwound-nickel-6-032-130",
    &ROUNDWOUND_NICKEL_5_045_130,
    StringSetO { gauges_mm: Some([3.302, 2.667, 2.159, 1.651, 1.143, 0.813]), ..StringSetO::NONE },
);
