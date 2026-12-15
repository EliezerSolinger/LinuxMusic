//! Fender Precision Bass, the first Baixo LM model: the voice that `bass_precision_v0` proved by listening, as a
//! model of the framework (docs/baixo-lm-precision.md, docs/baixo-lm-plan.md).
//!
//! Per note: the exciter of the technique (fingertip, pick, slap or pop, palm-muted finger, ghost strike) plus the
//! playing noises, into a waveguide string with the measured inharmonicity and per-partial T60 (the string set's age
//! and winding change it), read by the Precision's split-coil pickup through its own volume and tone pots
//! (`components::PRECISION_RIG`, output at the pickup's calibration, 1 V = 0 dBFS). One fretting hand per string
//! holds the string's end (pressure, tension, vibrato) and a noise controller turns the hand's events into the
//! playing noises.
//!
//! * [`PrecisionChain`] is the chain (a [`ChainOps`]) with the hands and noises around the generic [`Chain`];
//! * [`Build`] is what needs the design tables (string set and age: seconds of work, off the audio thread);
//! * [`Style`] is what the player does (position, firmness, vibrato, noises): live, never a table;
//! * [`StringPolicy`] chooses the string of a key (lowest fret by default);
//! * [`Precision`] is the [`Model`].
//!
//! `[guess]` marks a value no source gives; the measured ones cite `docs/baixo-lm-reference-measurements.md`.

use lm_performer::fretted::action::{Damper, Pluck as Stroke, VibratoKind as PerformedVibrato};
use lm_performer::fretted::body::FrettedBody;
use lm_performer::fretted::snapshot::FrettedSnapshot;
use lm_performer::vocab::{Curve, Direction};

use crate::chain::{Chain, ChainOps, ChainOut, ChainParams};
use crate::components::PickupRig;
use crate::components::{
    FLATWOUND_SS, PRECISION_RIG, ROUNDWOUND_NICKEL_6_032_130, ROUNDWOUND_NICKEL_045_105, StringSet, Winding,
};
use crate::control::{
    Articulation, ArticulationMap, ArticulationSet, Fingered, FingeringPolicy, FrettingConfig, FrettingHand,
    NoiseConfig, NoiseController, Vibrato,
};
use crate::couple::stage_feedback::{FeedbackMode, MAX_STRINGS as FB_STRINGS, StageFeedback, StageFeedbackParams};
use crate::element::{GestureHint, Placement, RouteCtx};
use crate::excite::noise::{NoiseExciter, NoiseParams};
use crate::excite::{Pick, PickHit, PickParams, Pluck, PluckGesture, PluckParams, Slap, SlapHit, SlapParams};
use crate::models::hofner_500_1::{self, HOFNER_RIG};
use crate::models::ibanez_sr506::{PREAMP_SR506_EQ3, SR506_RIG};
use crate::models::jazz_bass::JAZZ_RIG_60S;
use crate::models::jazz_bass_v::JAZZ_V_RIG;
use crate::models::stingray::STINGRAY_RIG;
use crate::pickup::AdaptError;
use crate::pickup::presets::{BASS_SCALE_M, PREAMP_STINGRAY_1976_2BAND};
use crate::pickup::{Load, MagneticControls, MagneticPickup, PreampControls, WiringControls, magnetic_params};
use crate::preset::{PresetError, Resolve};
use crate::resonate::{StringParams, T60Curve, TuningGrid, Waveguide};
use crate::stage::{
    ContinuousControl, Exciter, Feedback, MAX_TAPS, NoAcoustic, NoBody, NoParams, Pickup, Resonator, Stage,
    SumCoupling, SumParams,
};
use crate::{Controls, Family, GestureInput, MAX_BLOCK, Model, OutputSpec, SampleRate};

/// The model's permanent key
pub const KEY: &str = "bass.precision";
/// Strings of the Precision (the default count)
pub const STRINGS: usize = 4;
/// Most strings a chain of this voice holds (4, 5 or 6: a low B and a high C); the arrays are this size and the
/// count in use is [`StringLayout::count`]
pub const MAX_STRINGS: usize = 6;
/// Open strings E1 A1 D2 G2 (MIDI), standard tuning of the four
pub const OPEN: [i32; STRINGS] = [28, 33, 38, 43];
/// Frets of the neck (the Precision's and the Jazz Bass V's)
pub const MAX_FRET: u8 = 20;
/// Most frets of any model of this voice (the SR506's 24): the clamp of a fret number
pub const MAX_FRET_ANY: u8 = 24;
/// Measured inharmonicity `B` per string (IDMT-SMT-Bass medians, docs/baixo-lm-reference-measurements.md)
pub const INHARMONICITY: [f32; STRINGS] = [1.2e-4, 1.4e-4, 9.5e-5, 5.4e-5];
/// Measured finger-style T60 by partial order (pooled): order -> seconds
const T60_FS: [(f32, f32); 6] = [(1.0, 15.0), (2.0, 11.0), (3.0, 8.7), (5.0, 5.3), (10.0, 2.69), (20.0, 2.31)];
/// The excitation point of the fingertip, fraction of the string from the bridge (measured effective value)
pub const BETA_FINGER: f32 = 0.09;
/// The palm-muted finger plucks nearer the bridge **[guess]**
const BETA_MUTED: f32 = 0.175;
/// Notes at or under this velocity that are muted are ghost notes: the left hand lies on the string, the right hand
/// strikes it, and only the strike's thud sounds
const GHOST_MAX_VEL: f32 = 0.35;
/// Pick angle `0..=1` (0 flat and bright, 1 angled and mellow): a medium pick held angled **[guess]**
const PICK_ANGLE: f32 = 0.6;
/// Slap thumb speed range, m/s (lowered from the library's so a slap stays near the pickup's calibration)
const THUMB_V: (f32, f32) = (0.2, 0.55);
/// Tension rise of a firmly pressed string at fret 1, cents **[guess]**
const TENSION_CENTS: f32 = 3.0;
/// The hand's frames per step: pressure, contact and pitch are control-rate
const HAND_BLOCK: usize = 64;
const _: () = assert!(HAND_BLOCK <= MAX_BLOCK, "a hand chunk is one engine block");
/// How far the pitch asked of a string may be from its placed fret and still be that fret's (bends), semitones
const BEND_SLACK: f32 = 2.5;
/// A volume or tone move glides over this long, ms (no click)
const POT_GLIDE_MS: f32 = 20.0;
/// What a note-off asks of the finger's release **[guess]**
const RELEASE_V: f32 = 0.3;

/// Why a chain cannot be built (constants that do not resolve: a bug of the data, caught by the model's tests)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// A preset of the string sets does not resolve
    Preset(PresetError),
    /// The pickup rig does not become magnetic parameters
    Pickup(AdaptError),
}

impl From<PresetError> for BuildError {
    fn from(e: PresetError) -> Self {
        BuildError::Preset(e)
    }
}

/// The string set and its age: what the design tables depend on (built off the audio thread)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Build {
    /// Flatwound strings (a variation of the model) instead of the model's own or roundwound; wins over `stock`
    pub flatwound: bool,
    /// The model's own strings (its preset's `strings`: roundwound nickel for the Precision, the Jazzes and the
    /// StingRay, the six-string roundwound set of the SR506, the flatwounds of the Höfner), not the reference roundwound
    /// set. `false` is the reference roundwound set whatever the model.
    pub stock: bool,
    /// New (0) to very old (1)
    pub age: f32,
    /// The gauge of the set
    pub gauge: Gauge,
    /// The tuning
    pub tuning: Tuning,
    /// Strings, 4 to 6 (a model's own count, [`Build::of`]; a synthetic count on the Precision's rig for tests)
    pub strings: u8,
    /// The instrument: its rig and its neck
    pub model: BassModel,
}

impl Default for Build {
    fn default() -> Self {
        Self {
            flatwound: false,
            stock: true,
            age: 0.0,
            gauge: Gauge::Medium,
            tuning: Tuning::Standard,
            strings: STRINGS as u8,
            model: BassModel::Precision,
        }
    }
}

impl Build {
    /// The default build of a model: its strings, its neck
    pub fn of(model: BassModel) -> Self {
        Self { model, strings: model.strings(), ..Self::default() }
    }

    /// Where the strings of this build are
    pub fn layout(&self) -> StringLayout {
        StringLayout::new(usize::from(self.strings), self.gauge, self.tuning)
            .with_frets(self.model.frets())
            .with_scale(self.model.scale_m())
    }
}

/// The instruments of this voice: each has its strings (count and set), its fret count and its own rig (pickups and
/// wiring from the model's preset, and the active preamp when it has one)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BassModel {
    /// Fender Precision: four strings, one split coil, volume and tone
    #[default]
    Precision,
    /// Fender Jazz Bass V: five strings, two single coils, volume, volume and one shared tone
    JazzV,
    /// Ibanez SR506: six strings, two humbuckers, a three-way selector and an active three-band preamp
    Sr506,
    /// Fender Jazz Bass '60s: four strings, two single coils, volume, volume and one shared tone (34 in, 20 frets)
    Jazz,
    /// Music Man StingRay, 1976: four strings, one humbucker, the active two-band preamp on 9 V (34 in, 20 frets)
    StingRay,
    /// Höfner 500/1: four strings, two humbuckers, the rhythm/solo selector and the passive bass cut (30 in, 22 frets)
    Hofner,
}

impl BassModel {
    /// The strings the model is sold with: its preset's string set.
    pub fn stock_strings(self) -> &'static crate::preset::Layer<crate::components::StringSetO> {
        match self {
            BassModel::Hofner => &hofner_500_1::HOFNER_FLATWOUND_30,
            BassModel::Sr506 => &ROUNDWOUND_NICKEL_6_032_130,
            BassModel::Precision | BassModel::JazzV | BassModel::Jazz | BassModel::StingRay => {
                &ROUNDWOUND_NICKEL_045_105
            }
        }
    }

    /// Strings
    pub fn strings(self) -> u8 {
        match self {
            BassModel::Precision => 4,
            BassModel::JazzV => 5,
            BassModel::Sr506 => 6,
            BassModel::Jazz | BassModel::StingRay | BassModel::Hofner => 4,
        }
    }

    /// Frets of the neck
    pub fn frets(self) -> u8 {
        match self {
            BassModel::Sr506 => 24,
            BassModel::Hofner => hofner_500_1::FRETS,
            _ => MAX_FRET,
        }
    }

    /// Scale length, metres: 34 in on all but the Höfner's 30 in
    pub fn scale_m(self) -> f32 {
        match self {
            BassModel::Hofner => hofner_500_1::SCALE_M,
            _ => BASS_SCALE_M,
        }
    }

    fn rig(self) -> &'static PickupRig {
        match self {
            BassModel::Precision => &PRECISION_RIG,
            BassModel::JazzV => &JAZZ_V_RIG,
            BassModel::Sr506 => &SR506_RIG,
            BassModel::Jazz => &JAZZ_RIG_60S,
            BassModel::StingRay => &STINGRAY_RIG,
            BassModel::Hofner => &HOFNER_RIG,
        }
    }

    /// The controls the real instrument has, in the order of the face: the plugin's parameter keys. Every other knob
    /// is ignored by the model (the Precision has no second volume and no balance; the Jazz has no EQ; the SR506
    /// has no passive tone)
    pub fn knobs(self) -> &'static [&'static str] {
        match self {
            BassModel::Precision => &["volume", "tone"],
            // (`volume` is the neck pickup's, `volume_2` the bridge's)
            BassModel::JazzV => &["volume", "volume_2", "tone"],
            // (`balance` pans the pickups: 5 is both full)
            BassModel::Sr506 => &["volume", "balance", "bass", "mid", "treble"],
            BassModel::Jazz => &["volume", "volume_2", "tone"],
            // (one humbucker: its preamp has no midrange, so `mid` is not a knob)
            BassModel::StingRay => &["volume", "treble", "bass"],
            // (the rhythm/solo and bass switches are choices of the state, not knobs)
            BassModel::Hofner => &["volume", "volume_2"],
        }
    }

    /// Whether the model has an active preamp (bass, mid and treble knobs)
    pub fn active(self) -> bool {
        matches!(self, BassModel::Sr506 | BassModel::StingRay)
    }
}

/// The gauge of the set: light 40-60-80-100, medium 45-65-85-105, heavy 50-70-90-110 (thousandths of an inch, G to
/// E), with a low B (.125 .130 .135) and a high C (.028 .030 .032) on the five and six
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gauge {
    /// 40-60-80-100
    Light,
    /// 45-65-85-105
    #[default]
    Medium,
    /// 50-70-90-110
    Heavy,
}

/// The tuning: standard (B) E A D G (C), drop D (the E string down a tone; the low B stays), one step down (every
/// string a tone down: D G C F on four)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tuning {
    /// E A D G, with the low B and the high C on the five and six
    #[default]
    Standard,
    /// The E string a whole tone down
    DropD,
    /// Every string a whole tone down
    OneStepDown,
}

/// Standard open keys of the six, low B to high C (MIDI)
const STD_OPEN: [i32; MAX_STRINGS] = [23, 28, 33, 38, 43, 48];
/// Outer diameters in thousandths of an inch of the six strings (low B to high C), by gauge
const MILS: [[f32; MAX_STRINGS]; 3] = [
    [125.0, 100.0, 80.0, 60.0, 40.0, 28.0],
    [130.0, 105.0, 85.0, 65.0, 45.0, 30.0],
    [135.0, 110.0, 90.0, 70.0, 50.0, 32.0],
];
/// The measured inharmonicity of the four strings of the medium set at standard tuning, by slot of the six (the B
/// and the C follow the E and the G through the same law as every gauge: `B ~ d^4 / T`)
fn medium_inharmonicity(set: &StringSet, slot: usize) -> f32 {
    let tension = |k: usize| {
        let c = 2.0 * BASS_SCALE_M * key_hz(STD_OPEN[k]);
        set.linear_density_of(k) * c * c
    };
    let from = |near: usize, slot: usize| {
        let d = set.gauge_of(slot) / set.gauge_of(near);
        INHARMONICITY[near - 1] * d * d * d * d * tension(near) / tension(slot)
    };
    match slot {
        0 => from(1, 0),
        5 => from(4, 5),
        k => INHARMONICITY[k - 1],
    }
}

/// Where the strings are: how many, their open keys and their gauge, from the build; and what the physics says of
/// each (Mersenne: `T = mu (2 L f)^2`, with the mass per length `mu` following the gauge squared)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringLayout {
    /// Strings in use, 4 to 6
    pub count: usize,
    /// Frets of the neck
    pub frets: u8,
    /// Scale length, metres (the instrument's: 34 in, or the Höfner's 30 in)
    pub scale_m: f32,
    /// Open key of each (low to high)
    pub open: [i32; MAX_STRINGS],
    /// Outer diameter of each, mm
    pub gauge_mm: [f32; MAX_STRINGS],
    /// The slot of each string in the six (0 the low B): the references of the medium set
    slot: [usize; MAX_STRINGS],
    /// Tension over the tension of the medium set at standard tuning, per string: `(d / d_med)^2 (f / f_std)^2`
    tension_ratio: [f32; MAX_STRINGS],
    /// Frequency over the standard one, per string
    pitch_ratio: [f32; MAX_STRINGS],
    /// Diameter over the medium one, per string
    gauge_ratio: [f32; MAX_STRINGS],
    /// The set the gauges and the mass come from (the six-string nickel set lists every string's gauge)
    set: StringSet,
}

impl StringLayout {
    /// The layout of `count` strings (clamped to 4..=6) in a gauge and a tuning
    pub fn new(count: usize, gauge: Gauge, tuning: Tuning) -> Self {
        let count = count.clamp(4, MAX_STRINGS);
        let first = if count == 4 { 1 } else { 0 };
        let g = match gauge {
            Gauge::Light => 0,
            Gauge::Medium => 1,
            Gauge::Heavy => 2,
        };
        let mut l = Self {
            count,
            frets: MAX_FRET,
            scale_m: BASS_SCALE_M,
            open: [0; MAX_STRINGS],
            gauge_mm: [0.0; MAX_STRINGS],
            slot: [0; MAX_STRINGS],
            tension_ratio: [1.0; MAX_STRINGS],
            pitch_ratio: [1.0; MAX_STRINGS],
            gauge_ratio: [1.0; MAX_STRINGS],
            set: ROUNDWOUND_NICKEL_6_032_130.try_resolve().expect("the six-string set resolves"),
        };
        for s in 0..MAX_STRINGS {
            // (unused strings copy the highest in use: nothing reads them, and no arithmetic needs a guard)
            let i = s.min(count - 1);
            let slot = first + i;
            let mut key = STD_OPEN[slot];
            match tuning {
                Tuning::Standard => {}
                Tuning::DropD => {
                    if STD_OPEN[slot] == 28 {
                        key -= 2;
                    }
                }
                Tuning::OneStepDown => key -= 2,
            }
            l.slot[s] = slot;
            l.open[s] = key;
            l.gauge_ratio[s] = MILS[g][slot] / MILS[1][slot];
            l.gauge_mm[s] = l.set.gauge_of(slot) * l.gauge_ratio[s];
            let (f, f_std) = (key_hz(key), key_hz(STD_OPEN[slot]));
            l.pitch_ratio[s] = f / f_std;
            l.tension_ratio[s] = l.gauge_ratio[s] * l.gauge_ratio[s] * l.pitch_ratio[s] * l.pitch_ratio[s];
        }
        l
    }

    /// The same strings on a neck of `frets` frets
    pub fn with_frets(mut self, frets: u8) -> Self {
        self.frets = frets;
        self
    }

    /// The same strings on a scale of `scale_m` metres. Tension is Mersenne's, `T = mu (2 L f)^2`, so at the same
    /// pitch a shorter scale is less tense: the tension ratio (which the inharmonicity reads) follows `L^2`
    pub fn with_scale(mut self, scale_m: f32) -> Self {
        let k = (scale_m / BASS_SCALE_M) * (scale_m / BASS_SCALE_M);
        for t in self.tension_ratio.iter_mut() {
            *t *= k;
        }
        self.scale_m = scale_m;
        self
    }

    /// The pitch of open string `s`, Hz
    pub fn open_hz(&self, s: usize) -> f32 {
        key_hz(self.open[s.min(self.count - 1)])
    }

    /// The tension of string `s`, newtons: `T = mu (2 L f)^2` (Mersenne) at its own mass per length and pitch
    pub fn tension_n(&self, s: usize) -> f32 {
        let c = 2.0 * self.scale_m * self.open_hz(s);
        self.linear_density(s) * c * c
    }

    /// The tension over the medium set's at standard tuning
    pub fn tension_ratio(&self, s: usize) -> f32 {
        self.tension_ratio[s.min(self.count - 1)]
    }

    /// The mass per length of string `s`, kg/m: the set's fill density by the string's own cross-section (its gauge
    /// squared)
    pub fn linear_density(&self, s: usize) -> f32 {
        let s = s.min(self.count - 1);
        let r = self.gauge_mm[s] / self.set.gauge_mm;
        self.set.linear_density_kg_m * r * r
    }

    /// The impedance `sqrt(T mu) = T / (2 L f)` of string `s`
    pub fn impedance(&self, s: usize) -> f32 {
        self.tension_n(s) / (2.0 * self.scale_m * self.open_hz(s))
    }

    /// The impedance over that of the medium set at standard tuning
    pub fn impedance_ratio(&self, s: usize) -> f32 {
        let s = s.min(self.count - 1);
        self.tension_ratio[s] / self.pitch_ratio[s]
    }

    /// The inharmonicity of string `s`: the medium set's at its slot, by the fourth power of the gauge (the core's
    /// stiffness) and the inverse of the tension
    pub fn inharmonicity(&self, s: usize) -> f32 {
        let s = s.min(self.count - 1);
        let g = self.gauge_ratio[s];
        medium_inharmonicity(&self.set, self.slot[s]) * g * g * g * g / self.tension_ratio[s]
    }

    /// The lowest key the neck plays (the open low string)
    pub fn lowest_key(&self) -> u8 {
        self.open[0] as u8
    }

    /// The highest key the neck plays (the last fret of the high string)
    pub fn highest_key(&self) -> u8 {
        (self.open[self.count - 1] + i32::from(self.frets)) as u8
    }

    /// A key moved into the neck's range by whole octaves, as a bassist would play it: up when it is under the
    /// open low string, down when it is over the last fret. The pitch class is kept
    pub fn fold_key(&self, key: u8) -> u8 {
        let (lo, hi) = (i32::from(self.lowest_key()), i32::from(self.highest_key()));
        let mut k = i32::from(key);
        while k < lo {
            k += 12;
        }
        while k > hi {
            k -= 12;
        }
        k as u8
    }

    /// The string and fret of a key by the lowest-fret rule (None outside the neck's range)
    pub fn lowest_fret(&self, key: u8) -> Option<(u8, u8)> {
        let mut best: Option<(u8, u8)> = None;
        for s in 0..self.count {
            let fret = i32::from(key) - self.open[s];
            if (0..=i32::from(self.frets)).contains(&fret) && best.is_none_or(|(_, f)| (fret as u8) < f) {
                best = Some((s as u8, fret as u8));
            }
        }
        best
    }
}

impl Default for StringLayout {
    /// The Precision: four strings, medium, standard
    fn default() -> Self {
        Self::new(STRINGS, Gauge::Medium, Tuning::Standard)
    }
}

fn key_hz(key: i32) -> f32 {
    TuningGrid::EQUAL.key_hz(key) as f32
}

/// How the right hand plays
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Technique {
    /// Fingertip
    Finger,
    /// Pick
    Pick,
    /// Slap with the thumb
    Slap,
    /// Pop with the hook finger
    Pop,
    /// Palm-muted finger; at ghost velocity a dead note
    Muted,
}

impl Technique {
    /// The technique an articulation plays (the ones the model has; any other is a fingered note)
    pub fn of(a: Articulation) -> Self {
        match a {
            Articulation::Pick => Technique::Pick,
            Articulation::Slap => Technique::Slap,
            Articulation::Pop => Technique::Pop,
            Articulation::Muted | Articulation::PalmMute => Technique::Muted,
            _ => Technique::Finger,
        }
    }
}

/// What the player does, live (no table): see [`PrecisionChain::set_style`]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Where the string is plucked, fraction of the string from the bridge
    pub pluck_position: f32,
    /// Fretting-hand pressure at a note, `0..=1`
    pub firmness: f32,
    /// The vibrato of the fretting hand
    pub vibrato: Vibrato,
    /// Playing noises (squeaks, clicks, finger landing and lift), `0..=1`; 0 is clean
    pub noise_amount: f32,
    /// The stage's amp-to-string feedback (see [`StageFeedback`]); `Off` is bit-identical to no feedback
    pub feedback: FeedbackMode,
    /// The Höfner's selector position, 0 to 3: rhythm (0), solo (1), and each with the bass cut (2 and 3). The other
    /// models have no selector of this kind and ignore it
    pub selector: usize,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            pluck_position: BETA_FINGER,
            firmness: 1.0,
            vibrato: Vibrato::NONE,
            noise_amount: 0.35,
            feedback: FeedbackMode::Off,
            selector: 0,
        }
    }
}

/// The gesture of a note-on
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrecisionGesture {
    /// The technique
    pub technique: Technique,
    /// Velocity `0..=1`
    pub velocity: f32,
    /// The fret the left hand presses (0 open)
    pub fret: u8,
}

// ---- the exciter that holds the techniques ----

#[derive(Clone, Copy, Debug)]
struct VoiceParams {
    finger: PluckParams,
    pick: PickParams,
    slap: SlapParams,
    noise: NoiseParams,
}

#[derive(Clone, Copy, Debug)]
enum Gesture {
    Finger(PluckGesture),
    /// The pick's stroke and whether it is an up-stroke
    Pick(PickHit, bool),
    Slap(SlapHit),
    /// No note force: only the playing noises (a ghost note's strike) sound
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Finger,
    Pick,
    Slap,
    Silent,
}

#[derive(Debug)]
struct Voice {
    finger: Pluck,
    pick: Pick,
    slap: Slap,
    /// The playing noises of the string: their force adds to the note's, driven by the string's `NoiseController`
    noise: NoiseExciter,
    mode: Mode,
    /// The stage feedback's force for each sample of the block being rendered (zeros when it is off), and the next index
    inject: [f32; HAND_BLOCK],
    at: usize,
}

impl Stage for Voice {
    type Params = VoiceParams;
    fn new(p: &VoiceParams, rate: SampleRate) -> Self {
        Self {
            finger: Pluck::new(&p.finger, rate),
            pick: Pick::new(&p.pick, rate),
            slap: Slap::new(&p.slap, rate),
            noise: NoiseExciter::new(&p.noise, rate),
            mode: Mode::Finger,
            inject: [0.0; HAND_BLOCK],
            at: 0,
        }
    }
    fn retune(&mut self, p: &VoiceParams, rate: SampleRate) {
        self.finger.retune(&p.finger, rate);
        self.pick.retune(&p.pick, rate);
        self.slap.retune(&p.slap, rate);
        self.noise.retune(&p.noise, rate);
    }
    fn reset(&mut self) {
        self.finger.reset();
        self.pick.reset();
        self.slap.reset();
        self.noise.reset();
    }
    fn is_quiet(&self) -> bool {
        self.finger.is_quiet() && self.slap.is_quiet() && self.noise.is_quiet()
    }
}

impl Exciter for Voice {
    type Gesture = Gesture;
    fn trigger(&mut self, g: &Gesture) {
        match g {
            Gesture::Finger(p) => {
                self.mode = Mode::Finger;
                self.finger.trigger(p);
            }
            Gesture::Pick(p, up) => {
                self.mode = Mode::Pick;
                self.pick.set_up(*up);
                self.pick.trigger(p);
            }
            Gesture::Slap(s) => {
                self.mode = Mode::Slap;
                self.slap.trigger(s);
            }
            Gesture::Silent => self.mode = Mode::Silent,
        }
    }
    fn release(&mut self, v: f32) {
        self.finger.release(v);
        self.pick.release(v);
        self.slap.release(v);
    }
    fn control(&mut self, c: &ContinuousControl) {
        self.finger.control(c);
        self.pick.control(c);
    }
    fn force(&mut self, fb: &Feedback) -> f32 {
        // every sub-exciter runs every sample (their dashpots and pulses keep time); only the active one's force
        // reaches the string, plus the finger dashpot of a released previous note
        let f = self.finger.force(fb);
        let p = self.pick.force(fb);
        let s = self.slap.force(fb);
        let note = match self.mode {
            Mode::Finger => f,
            Mode::Pick => p,
            Mode::Slap => s,
            Mode::Silent => 0.0,
        };
        let fb = self.inject[self.at.min(HAND_BLOCK - 1)];
        self.at += 1;
        note + self.noise.next_force() + fb
    }
}

type BassChain = Chain<Voice, Waveguide, SumCoupling, NoBody, MagneticPickup, NoAcoustic>;

/// The pitch of an open string (equal temperament)
pub fn open_hz(string: usize) -> f32 {
    TuningGrid::EQUAL.key_hz(OPEN[string.min(STRINGS - 1)]) as f32
}

/// The string params of string `s` of a set (age and winding applied)
fn string_params(l: &StringLayout, s: usize, build: &Build, excite_pos: f32) -> Result<StringParams, BuildError> {
    let f1 = l.open_hz(s);
    let pts: Vec<(f32, f32)> = T60_FS.iter().map(|&(n, t)| (n * f1, t)).collect();
    let base = StringParams {
        pitch_hz: f1,
        inharmonicity: l.inharmonicity(s),
        sections: 4,
        t60: T60Curve::from_points(&pts),
        damped_t60_s: 0.08,
        excite_pos,
        min_pitch_hz: 30.0f32.min(0.9 * f1),
        length_m: l.scale_m,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    // the string set's own change of loss, inharmonicity, pitch drift and false beats (`StringSet::string_params`)
    let reference = ROUNDWOUND_NICKEL_045_105.try_resolve()?;
    let set = build_set(build)?;
    Ok(set.string_params(&base, &reference, build.age.clamp(0.0, 1.0)))
}

/// The string params of every string of a build: what its design tables are made for (the tool that makes the shipped
/// tables, and the build's own prefetch, ask the same function).
pub fn design_params(build: &Build, pluck_position: f32) -> Result<Vec<StringParams>, BuildError> {
    let layout = build.layout();
    (0..layout.count).map(|s| string_params(&layout, s, build, pluck_position)).collect()
}

/// The string set a build plays: flat when asked, else the model's own, else the reference roundwound.
fn build_set(build: &Build) -> Result<StringSet, BuildError> {
    Ok(if build.flatwound {
        FLATWOUND_SS.try_resolve()?
    } else if build.stock {
        build.model.stock_strings().try_resolve()?
    } else {
        ROUNDWOUND_NICKEL_045_105.try_resolve()?
    })
}

/// The exciters of a string: the impedance `Z = sqrt(T mu)` comes from the string set and goes to every exciter
/// that plays the string
fn voice_params(l: &StringLayout, s: usize) -> Result<VoiceParams, BuildError> {
    // (the string set resolves, as ever: a bug of the data is caught here)
    ROUNDWOUND_NICKEL_045_105.try_resolve()?;
    // the impedance of the string from its own tension and pitch (Mersenne), not the set's equal-tension number
    let z = l.impedance(s);
    let finger = PluckParams::fingertip().with_scale_length(l.scale_m).with_impedance(z);
    let pick = PickParams::bass_pick().with_impedance(z);
    let mut slap = SlapParams::for_string(z);
    slap.thumb.v_min = THUMB_V.0;
    slap.thumb.v_max = THUMB_V.1;
    let noise = NoiseParams { string_impedance: z, ..NoiseParams::default() };
    Ok(VoiceParams { finger, pick, slap, noise })
}

fn noise_config(l: &StringLayout, s: usize, build: &Build, amount: f32) -> NoiseConfig {
    let winding = build_set(build).map_or(Winding::Round, |set| set.winding);
    NoiseConfig { amount, ..NoiseConfig::for_string(winding, l.gauge_mm[s], l.scale_m) }
}

/// Wave-unit force on a string per volt of the feedback path's output. The path's gains (0.3, 0.9) are those of the
/// loop as a whole; this converts the pickup's volts to the strings' force units, set so that the gentle mode gives
/// about 1.5 dB of extra sustain on a sustained note and the strong one blooms (about 14 dB) without the output
/// leaving the pickup's range (measured on an open string: below 3e-3 nothing is heard, above 1.5e-2 the strong mode
/// runs to many times the pickup's voltage) **[calibrated]**
const FORCE_PER_VOLT: f32 = 6.0e-3;

/// The stage's distance, metres: the amplifier a step or two from the player
const STAGE_DISTANCE_M: f32 = 1.5;

/// The feedback's parameters: the delay is the distance less the block the force lags (`HAND_BLOCK` samples), so the
/// loop's total is the distance. The four strings share the force
fn feedback_params(mode: FeedbackMode, rate: SampleRate, strings: usize) -> StageFeedbackParams {
    let lag_m = HAND_BLOCK as f32 / rate.hz() * crate::couple::stage_feedback::SPEED_OF_SOUND;
    let mut coupling = [0.0; FB_STRINGS];
    coupling[..strings].fill(1.0);
    StageFeedbackParams {
        mode,
        distance_m: (STAGE_DISTANCE_M - lag_m).max(crate::couple::stage_feedback::MIN_DISTANCE_M),
        coupling,
        ..StageFeedbackParams::default()
    }
}

/// The fretting hand of string `s`: the vibrato's depth, the tension rise of a pressed string and the buzz clearance
/// follow the string's tension and impedance (a slacker string bends and buzzes more: the medium set at standard
/// tuning is the reference, with the numbers it was tuned with) **[guess: the proportions]**
fn hand_config(l: &StringLayout, s: usize, vibrato: Vibrato, firmness: f32) -> FrettingConfig {
    let slack = 1.0 / l.tension_ratio(s);
    let mut v = vibrato;
    v.depth *= slack;
    let d = FrettingConfig::default();
    FrettingConfig {
        open_hz: l.open_hz(s),
        vibrato: v,
        tension_cents: TENSION_CENTS * slack,
        clearance: d.clearance * l.impedance_ratio(s),
        firmness,
        ..d
    }
}

/// The Precision's chain: four to six strings, their fretting hands and noises, the split-coil pickup and its pots
#[derive(Debug)]
pub struct PrecisionChain {
    chain: BassChain,
    layout: StringLayout,
    hands: [FrettingHand; MAX_STRINGS],
    noise: [NoiseController; MAX_STRINGS],
    /// The string params in force (their `excite_pos` is the style's pluck position)
    params: [StringParams; MAX_STRINGS],
    build: Build,
    style: Style,
    rate: SampleRate,
    /// The pickup's tap positions at the open string, metres from the bridge
    taps: [f32; MAX_TAPS],
    tap_count: usize,
    /// Per string: the fret of the note it sounds, the technique, whether the note is held, the MPE pressure
    fret: [u8; MAX_STRINGS],
    technique: [Technique; MAX_STRINGS],
    held: [bool; MAX_STRINGS],
    mpe_pressure: [f32; MAX_STRINGS],
    /// Per string: the bend the note's own control carries, semitones, and the octaves the sounding note was moved by
    /// to fit the neck (a key out of range, a string pinned by a controller)
    bend: [f32; MAX_STRINGS],
    octave: [i8; MAX_STRINGS],
    /// The pots, rotation `0..=1`
    volume: f32,
    /// The second volume (the Jazz's bridge pickup) and the SR506's balance, `0..=1` (0.5 centre)
    volume_2: f32,
    balance: f32,
    tone: f32,
    /// The active preamp's bass, mid and treble, `0..=1` (0.5 flat)
    eq: [f32; 3],
    feedback: StageFeedback,
    /// The feedback force of the block just rendered, by sample and string: it drives the same samples of the next
    /// block (so the loop's delay is the stage distance plus the block, which the distance gives back)
    fb_next: [[f32; MAX_STRINGS]; HAND_BLOCK],
    /// Whether the voices hold feedback forces (to clear them when it goes off)
    fb_live: bool,
    /// The position in the 64-sample chunk (absolute, kept across calls)
    phase: usize,
    /// Per string: chunks since its hand last mattered (held or just released), to skip the idle hands
    hand_idle: [u32; MAX_STRINGS],
    /// The performer's gestures in progress, per string (see [`FrettedBody`] below)
    motion: Motion,
}

impl PrecisionChain {
    /// Builds the chain (allocates and designs the strings' tables: seconds, off the audio thread)
    pub fn try_build(rate: SampleRate, build: &Build, style: &Style) -> Result<Self, BuildError> {
        let layout = build.layout();
        let n = layout.count;
        let mut magnetic =
            magnetic_params(build.model.rig(), layout.scale_m, n as u8, Load::STANDARD).map_err(BuildError::Pickup)?;
        match build.model {
            BassModel::Sr506 => magnetic.preamp = Some(PREAMP_SR506_EQ3.try_resolve()?),
            BassModel::StingRay => magnetic.preamp = Some(PREAMP_STINGRAY_1976_2BAND.try_resolve()?),
            _ => {}
        }
        if n > STRINGS && build.model == BassModel::Precision {
            // the split coil's two halves read half of the strings each (the rig gives two strings to a half)
            let half = n.div_ceil(2);
            for j in 0..usize::from(magnetic.n_coils).min(2) {
                for st in 0..MAX_STRINGS {
                    magnetic.coils[j].strings[st] = if st < n && st / half == j { 1.0 } else { 0.0 };
                }
            }
        }
        // a heavier string is more steel in the pickup's field: its coupling follows the gauge (the cube of the
        // diameter ratio **[guess]**; it makes a heavier set louder, as a real one is, against the lower velocity
        // its higher impedance gives)
        for j in 0..usize::from(magnetic.n_coils) {
            for st in 0..n {
                let r = layout.gauge_ratio[st];
                magnetic.coils[j].strings[st] *= r * r * r;
            }
        }
        let mut params = [StringParams::default(); MAX_STRINGS];
        let mut per = Vec::with_capacity(n);
        for s in 0..n {
            params[s] = string_params(&layout, s, build, style.pluck_position)?;
            per.push((voice_params(&layout, s)?, params[s]));
        }
        // the design tables of every string, made together (the strings' own `Waveguide::new` then finds them)
        crate::resonate::waveguide::DesignTable::prefetch(rate.hz_f64(), &params[..n]);
        for s in n..MAX_STRINGS {
            params[s] = params[n - 1];
        }
        let cp = ChainParams {
            elements: n,
            exciter: per[0].0,
            resonator: params[0],
            coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
            body: NoParams,
            pickup: magnetic,
            acoustic: NoParams,
        };
        let mut chain = BassChain::with_elements(&cp, &per, rate);
        let tap_src = chain.pickup().tap_positions();
        let tap_count = tap_src.len().min(MAX_TAPS);
        let mut taps = [0.0; MAX_TAPS];
        taps[..tap_count].copy_from_slice(&tap_src[..tap_count]);
        let hand = |s: usize| FrettingHand::new(hand_config(&layout, s, style.vibrato, style.firmness), rate.hz());
        let mut me = Self {
            chain: {
                chain.pickup_mut().set_controls(&MagneticControls::default());
                chain
            },
            layout,
            hands: core::array::from_fn(hand),
            noise: core::array::from_fn(|s| NoiseController::new(noise_config(&layout, s, build, style.noise_amount))),
            params,
            build: *build,
            style: *style,
            rate,
            taps,
            tap_count,
            fret: [0; MAX_STRINGS],
            technique: [Technique::Finger; MAX_STRINGS],
            held: [false; MAX_STRINGS],
            mpe_pressure: [0.0; MAX_STRINGS],
            bend: [0.0; MAX_STRINGS],
            octave: [0; MAX_STRINGS],
            volume: 1.0,
            volume_2: 1.0,
            balance: 0.5,
            tone: 1.0,
            eq: [0.5; 3],
            feedback: StageFeedback::new(&feedback_params(style.feedback, rate, n), rate),
            fb_next: [[0.0; MAX_STRINGS]; HAND_BLOCK],
            fb_live: false,
            phase: 0,
            hand_idle: [u32::MAX; MAX_STRINGS],
            motion: Motion::new(),
        };
        me.apply_pots(0.0);
        Ok(me)
    }

    /// Where the strings are (count, open keys, gauge, tensions)
    pub fn layout(&self) -> &StringLayout {
        &self.layout
    }

    /// The string set and age the tables were built for
    pub fn build_spec(&self) -> Build {
        self.build
    }

    /// The style in force
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// The fret the hand of string `s` presses now (tests, readouts)
    pub fn fret(&self, s: usize) -> u8 {
        self.fret.get(s).copied().unwrap_or(0)
    }

    /// The pickup stage (readouts)
    pub fn pickup(&self) -> &MagneticPickup {
        self.chain.pickup()
    }

    /// The string of an element (tests)
    pub fn string_mut(&mut self, s: usize) -> Option<&mut Waveguide> {
        self.chain.bank_mut().get_mut(s).map(|e| &mut e.resonator)
    }

    fn apply_pots(&mut self, glide_ms: f32) {
        // each model has its own knobs: the Precision's volume and tone; the Jazz's neck volume (`volume`), bridge
        // volume (`volume_2`) and one tone; the SR506's master volume, balance and active EQ (no passive tone). A knob
        // the model does not have changes nothing
        let mut wiring = WiringControls::default();
        match self.build.model {
            BassModel::Precision => {
                wiring.volume = [self.volume; 4];
                wiring.tone = [self.tone; 4];
            }
            BassModel::JazzV | BassModel::Jazz => {
                wiring.volume = [self.volume_2, self.volume, 1.0, 1.0];
                wiring.tone = [self.tone; 4];
            }
            BassModel::StingRay => {
                // one humbucker, one volume; the preamp's tone is active (the midrange is not on its 2-band form)
                wiring.volume = [self.volume; 4];
            }
            BassModel::Hofner => {
                // the rhythm (neck, unit 1) and solo (bridge, unit 0) pickups with their own volumes; the selector and
                // the bass cut are the position of the switch; no tone circuit
                wiring.switch = self.style.selector as u8;
                wiring.volume = [self.volume_2, self.volume, 1.0, 1.0];
            }
            BassModel::Sr506 => {
                // the balance pot is a dual gang in series with each humbucker (`circuit::blend_resistance`): the
                // centre leaves both full, to either side the far one is cut and the near one stays whole; the
                // master volume is the one pot after them
                wiring.switch = 1;
                wiring.volume = [self.volume; 4];
                wiring.blend = [(2.0 * (1.0 - self.balance)).min(1.0), (2.0 * self.balance).min(1.0), 1.0, 1.0];
            }
        }
        // (the StingRay's preamp has no midrange: its `mid` is held at the centre, so that knob changes nothing)
        let mid = if self.build.model == BassModel::StingRay { 0.5 } else { self.eq[1] };
        let c = MagneticControls { wiring, preamp: PreampControls { bass: self.eq[0], mid, treble: self.eq[2] } };
        if glide_ms > 0.0 {
            self.chain.pickup_mut().glide_controls(&c, glide_ms);
        } else {
            self.chain.pickup_mut().set_controls(&c);
        }
    }

    /// The volume pot's rotation `0..=1` (1 full)
    pub fn set_volume(&mut self, rotation: f32) {
        let v = rotation.clamp(0.0, 1.0);
        if v != self.volume {
            self.volume = v;
            self.apply_pots(POT_GLIDE_MS);
        }
    }

    /// The tone pot's rotation `0..=1` (1 open)
    pub fn set_tone(&mut self, rotation: f32) {
        let t = rotation.clamp(0.0, 1.0);
        if t != self.tone {
            self.tone = t;
            self.apply_pots(POT_GLIDE_MS);
        }
    }

    /// The second volume pot's rotation `0..=1` (the Jazz's bridge volume, the Höfner's solo volume; no other model
    /// has it)
    pub fn set_volume_2(&mut self, rotation: f32) {
        let v = rotation.clamp(0.0, 1.0);
        if v != self.volume_2 {
            self.volume_2 = v;
            if matches!(self.build.model, BassModel::JazzV | BassModel::Jazz | BassModel::Hofner) {
                self.apply_pots(POT_GLIDE_MS);
            }
        }
    }

    /// The balance `0..=1`, 0.5 centre (the SR506's pickup pan; no other model has it)
    pub fn set_balance(&mut self, rotation: f32) {
        let v = rotation.clamp(0.0, 1.0);
        if v != self.balance {
            self.balance = v;
            if self.build.model == BassModel::Sr506 {
                self.apply_pots(POT_GLIDE_MS);
            }
        }
    }

    /// The active preamp's knobs `0..=1` (0.5 flat); no effect on a passive model
    pub fn set_eq(&mut self, bass: f32, mid: f32, treble: f32) {
        let e = [bass.clamp(0.0, 1.0), mid.clamp(0.0, 1.0), treble.clamp(0.0, 1.0)];
        if e != self.eq {
            self.eq = e;
            if self.build.model.active() {
                self.apply_pots(POT_GLIDE_MS);
            }
        }
    }

    /// The pots' rotations now (volume, tone)
    pub fn pots(&self) -> (f32, f32) {
        (self.volume, self.tone)
    }

    /// The player's style changed: the pluck position moves the strings' excitation point (no table), the noise
    /// amount reaches the controllers, firmness and vibrato apply from the next note. Allocation-free
    pub fn set_style(&mut self, style: &Style) {
        let moved = style.pluck_position != self.style.pluck_position;
        let switched = style.selector != self.style.selector;
        self.style = *style;
        self.feedback.set_mode(style.feedback);
        if switched {
            // a selector is a switch: the new position is in circuit at once
            self.apply_pots(0.0);
        }
        for s in 0..self.layout.count {
            self.noise[s].set_amount(style.noise_amount);
        }
        if moved {
            for s in 0..self.layout.count {
                self.params[s].excite_pos = style.pluck_position;
                if let Some(el) = self.chain.bank_mut().get_mut(s) {
                    el.resonator.retune(&self.params[s], self.rate);
                }
            }
        }
    }

    /// The left hand moves along string `s` while its note rings, to the (fractional) fret `fret`, `dt_s` seconds
    /// after the last call: the string's pitch follows through the hand, and the noises answer (the squeak at speed
    /// over the winding pitch, a click at every fret crossed). Called once per block while the hand moves; a last
    /// call at the same fret (speed 0) ends the squeak
    pub fn slide_to(&mut self, s: usize, fret: f32, dt_s: f32) {
        if s >= self.layout.count || !fret.is_finite() {
            return;
        }
        let hz = self.layout.open_hz(s) * libm::exp2f(fret / 12.0);
        let whole = fret.round().clamp(0.0, f32::from(self.layout.frets)) as u8;
        self.fret[s] = whole;
        self.hands[s].set_pitch(hz, whole);
        let pr = self.hands[s].pressure();
        let mut nc = self.noise[s];
        nc.slide(self.noise_of(s), fret, dt_s, pr);
        self.noise[s] = nc;
    }

    /// What a note asked of string `s` becomes on that string: `(hz, fret, octaves)`. The router's fret is trusted
    /// when the pitch is the one it placed (a bend of the note or its channel moves it by a few semitones). When the
    /// pitch is that of the placed fret an octave or more away, the key was out of the neck's range and the router
    /// moved it: the sounding note follows (a bassist plays it in the octave that exists). Any other pitch means a
    /// string controller pinned the note to another string than the router chose: the fret is the one for this
    /// string, the key folded by octaves into its range
    fn resolve(&self, s: usize, hz: f32, placed_fret: u8) -> (f32, u8, i8) {
        let open = self.layout.open_hz(s);
        if !(hz.is_finite() && hz > 0.0) {
            return (hz, placed_fret, 0);
        }
        // semitones above this string's open note, without the note's own bend
        let x = 12.0 * libm::log2f(hz / open) - self.bend[s];
        let d = x - f32::from(placed_fret);
        let n = libm::roundf(d / 12.0);
        if (d - 12.0 * n).abs() <= BEND_SLACK {
            let oct = (-n) as i8;
            return (hz * libm::exp2f(f32::from(oct)), placed_fret, oct);
        }
        let mut oct = 0i8;
        let mut y = x;
        while y < -0.5 {
            y += 12.0;
            oct += 1;
        }
        while y > f32::from(self.layout.frets) + 0.5 {
            y -= 12.0;
            oct -= 1;
        }
        let fret = libm::roundf(y).clamp(0.0, f32::from(self.layout.frets)) as u8;
        (hz * libm::exp2f(f32::from(oct)), fret, oct)
    }

    fn noise_of(&mut self, s: usize) -> &mut NoiseExciter {
        &mut self.chain.bank_mut().get_mut(s).expect("element").exciter.noise
    }

    fn set_taps_for_fret(&mut self, s: usize) {
        // the pickup stays where it is while the fretted string is shorter: the taps are metres from the bridge and
        // the waveguide keeps them at that place (a shorter vibrating length is all on the nut side). They were once
        // multiplied by the fret's length ratio, which moved the pickup toward the nut and, from the 15th fret up,
        // past the end of the vibrating string, where the waveguide parked it four samples from the fret: a distance
        // that is a different place on the string at every sample rate
        if let Some(el) = self.chain.bank_mut().get_mut(s) {
            el.resonator.set_taps(&self.taps[..self.tap_count]);
        }
    }

    /// The pressure the hand of string `s` presses with: the note's MPE pressure when one came, else the style's
    fn pressure_for(&self, s: usize) -> f32 {
        let p = self.mpe_pressure[s];
        if p > 0.0 { p } else { self.style.firmness }
    }

    /// Ends a held note's hand and noise (a new note takes the string, or the note ends)
    fn release_hand(&mut self, s: usize) {
        if self.held[s] {
            let pr = self.hands[s].pressure();
            let nc = &mut self.noise[s];
            let ex = &mut self.chain.bank_mut().get_mut(s).expect("element").exciter.noise;
            nc.note_off(ex, pr);
            self.hands[s].note_off();
            self.held[s] = false;
        }
    }
}

impl ChainOps for PrecisionChain {
    type Gesture = PrecisionGesture;

    fn elements(&self) -> usize {
        self.layout.count
    }

    fn note_on(&mut self, element: usize, hz: f32, g: &PrecisionGesture) {
        let s = element;
        if s >= self.layout.count {
            return;
        }
        // the key as the neck can play it: the fret on this very string and the octaves it moved by
        let (hz, fret, octave) = self.resolve(s, hz, g.fret);
        self.octave[s] = octave;
        let g = &PrecisionGesture { fret, ..*g };
        // the old note on the string is let go (the hand lifts), the new one lands
        self.release_hand(s);
        let ghost = g.technique == Technique::Muted && g.velocity <= GHOST_MAX_VEL;
        self.fret[s] = g.fret;
        self.technique[s] = g.technique;
        let mut cfg = *self.hands[s].config();
        cfg.fret = g.fret;
        cfg.dead = ghost;
        cfg.firmness = self.pressure_for(s);
        cfg.vibrato = hand_config(&self.layout, s, self.style.vibrato, 0.0).vibrato;
        self.hands[s].set_config(cfg);
        self.set_taps_for_fret(s);
        let (gesture, palm) = match g.technique {
            Technique::Muted if ghost => (Gesture::Silent, 1.0),
            Technique::Muted => (Gesture::Finger(PluckGesture { velocity: g.velocity, position: BETA_MUTED, hz }), 1.0),
            Technique::Finger => {
                (Gesture::Finger(PluckGesture { velocity: g.velocity, position: self.style.pluck_position, hz }), 0.0)
            }
            Technique::Pick => (Gesture::Pick(PickHit { velocity: g.velocity, angle: PICK_ANGLE }, false), 0.0),
            Technique::Slap => (Gesture::Slap(SlapHit { velocity: g.velocity, pop: false }), 0.0),
            Technique::Pop => (Gesture::Slap(SlapHit { velocity: g.velocity, pop: true }), 0.0),
        };
        // the exciter's pressure control is the palm-mute amount; the note's MPE pressure goes to the hand instead
        self.chain.control(s, &ContinuousControl { pressure: palm, ..ContinuousControl::default() });
        self.hands[s].note_on(hz);
        self.held[s] = true;
        self.hand_idle[s] = 0;
        if ghost {
            // reset the controller's fret (no landing, no lift), then the strike into the dead string
            let mut nc = self.noise[s];
            nc.note_on(self.noise_of(s), 0.0, 0.0, 0);
            nc.ghost(self.noise_of(s), g.velocity);
            self.noise[s] = nc;
        } else {
            let pr = self.hands[s].pressure();
            let mut nc = self.noise[s];
            nc.note_on(self.noise_of(s), g.velocity, pr, g.fret);
            self.noise[s] = nc;
        }
        self.chain.note_on(s, hz, &gesture);
    }

    fn note_off(&mut self, element: usize, velocity: f32) {
        if element >= self.layout.count {
            return;
        }
        self.release_hand(element);
        self.chain.note_off(element, velocity.max(RELEASE_V));
    }

    fn set_pitch(&mut self, element: usize, hz: f32) {
        let hz = if element < self.layout.count { hz * libm::exp2f(f32::from(self.octave[element])) } else { hz };
        if element < self.layout.count {
            let fret = self.fret[element];
            self.hands[element].set_pitch(hz, fret);
        }
        self.chain.set_pitch(element, hz);
    }

    fn damp(&mut self, element: usize, amount: f32) {
        if element >= self.layout.count {
            return;
        }
        // a released fingered or muted note is let go by the fretting hand (its rest pressure) and the finger's own
        // release; the pick and the slap have no release of their own: the hand rests on the string
        let rests = matches!(self.technique[element], Technique::Pick | Technique::Slap | Technique::Pop);
        if amount <= 0.0 || rests {
            self.chain.damp(element, amount);
        }
    }

    fn control(&mut self, element: usize, c: &ContinuousControl) {
        if element >= self.layout.count {
            return;
        }
        // the MPE pressure is the fretting hand's pressure while the note is held; 0 is "no pressure given": the
        // style's firmness. The exciter's own control is set at note-on only
        self.bend[element] = if c.bend_semitones.is_finite() { c.bend_semitones } else { 0.0 };
        self.mpe_pressure[element] = if c.pressure.is_finite() { c.pressure.clamp(0.0, 1.0) } else { 0.0 };
        if self.held[element] && !self.hands[element].config().dead {
            let p = self.pressure_for(element);
            self.hands[element].set_pressure(p);
        }
    }

    fn adopt_designs(&mut self, fresh: &mut Self) {
        self.chain.adopt_designs(&mut fresh.chain);
        // the new string set (the tables just taken) and the strings' parameters that go with it
        self.build = fresh.build;
        self.feedback.set_mode(fresh.style.feedback);
        self.style.feedback = fresh.style.feedback;
        // (the fresh strings' excitation points are the tuned ones of the new style)
        self.style.pluck_position = fresh.style.pluck_position;
        let old = self.params;
        self.params = fresh.params;
        for s in 0..self.layout.count {
            // (a string whose parameters did not change is left as it is: a retune of a sounding string would only
            // recompute what it has)
            if old[s] != self.params[s]
                && let Some(el) = self.chain.bank_mut().get_mut(s)
            {
                el.resonator.retune(&self.params[s], self.rate);
            }
            self.noise[s].set_config(noise_config(&self.layout, s, &self.build, self.style.noise_amount));
        }
    }

    fn reset(&mut self) {
        self.chain.reset();
        for s in 0..self.layout.count {
            self.held[s] = false;
            let cfg = *self.hands[s].config();
            self.hands[s] = FrettingHand::new(cfg, self.rate.hz());
            self.noise[s] = NoiseController::new(noise_config(&self.layout, s, &self.build, self.style.noise_amount));
            self.mpe_pressure[s] = 0.0;
            self.bend[s] = 0.0;
            self.octave[s] = 0;
            self.hand_idle[s] = u32::MAX;
        }
        self.motion.clear();
    }

    fn render(&mut self, out: &mut ChainOut<'_>) {
        let total = out.pickup.len();
        let on = self.feedback.mode() != FeedbackMode::Off;
        if !on && self.fb_live {
            // the feedback went off: the forces it left are cleared once
            self.fb_live = false;
            self.fb_next = [[0.0; MAX_STRINGS]; HAND_BLOCK];
            for s in 0..self.layout.count {
                if let Some(el) = self.chain.bank_mut().get_mut(s) {
                    el.exciter.inject = [0.0; HAND_BLOCK];
                }
            }
        }
        let mut at = 0;
        while at < total {
            // the chunks sit on an absolute 64-sample phase kept across calls, so the hands and the feedback behave
            // the same at every host block size
            // the strokes of a tremolo-picked note that are due now
            for st in 0..self.layout.count {
                if self.motion.tremolo[st].is_some_and(|t| t.countdown == 0) {
                    self.tremolo_stroke(st);
                }
            }
            let mut n = (total - at).min(HAND_BLOCK - self.phase);
            // a piece ends where a stroke is due, so the strokes sit on their own samples at any block size
            for t in self.motion.tremolo[..self.layout.count].iter().flatten() {
                n = n.min(t.countdown as usize);
            }
            if self.phase == 0 {
                self.advance_motion();
                let idle_after = (self.rate.hz() / HAND_BLOCK as f32) as u32 + 1;
                for s in 0..self.layout.count {
                    if self.held[s] {
                        self.hand_idle[s] = 0;
                    } else if self.hand_idle[s] < idle_after {
                        self.hand_idle[s] += 1;
                    }
                    if self.hand_idle[s] >= idle_after {
                        // a hand that let go a second ago (or never played) has nothing left to move
                        continue;
                    }
                    if let Some(el) = self.chain.bank_mut().get_mut(s) {
                        self.hands[s].drive(&mut el.resonator, HAND_BLOCK);
                    }
                }
                if on {
                    // the force of the stage for this chunk, from the output of the one before
                    for s in 0..self.layout.count {
                        if let Some(el) = self.chain.bank_mut().get_mut(s) {
                            for j in 0..HAND_BLOCK {
                                el.exciter.inject[j] = self.fb_next[j][s];
                            }
                        }
                    }
                }
            }
            if on {
                for s in 0..self.layout.count {
                    if let Some(el) = self.chain.bank_mut().get_mut(s) {
                        el.exciter.at = self.phase;
                    }
                }
            }
            self.chain.render(&mut ChainOut { pickup: &mut out.pickup[at..at + n], mics: &mut [] });
            if on {
                self.fb_live = true;
                // each sample's force goes to the same slot of the next chunk (its slot was read at the chunk's start)
                for j in 0..n {
                    let f = self.feedback.tick(out.pickup[at + j]);
                    for s in 0..self.layout.count {
                        self.fb_next[self.phase + j][s] = f[s] * FORCE_PER_VOLT;
                    }
                }
            }
            self.phase = (self.phase + n) % HAND_BLOCK;
            for st in 0..self.layout.count {
                self.motion.since_pluck[st] = self.motion.since_pluck[st].saturating_add(n as u32);
                if let Some(t) = &mut self.motion.tremolo[st] {
                    t.countdown -= (n as u32).min(t.countdown);
                }
            }
            at += n;
        }
    }
}

// ---- the performer's body: what the gestures of `lm-performer` do to the strings ----

/// The velocity of a pull-off's flick at flick 1: the finger plucks the string sideways, much softer than a note
/// **[guess]**
const PULL_VELOCITY: f32 = 0.5;
/// The deepest vibrato the performer asks for (depth 1), cents: the lateral push of a bassist, and the rocking one
/// **[guess]**
const VIBRATO_CENTS: (f32, f32) = (55.0, 25.0);
/// The seconds a performed vibrato takes to grow to its full depth
const VIBRATO_RAMP_S: f32 = 0.4;
/// An up-stroke of the pick is softer than a down-stroke (about -2 dB) **[guess]**
const UP_STROKE: f32 = 0.8;
/// The level of a damper's touch on the string as a noise (the clatter of a thumb or a finger), relative **[guess]**
const TOUCH_LEVEL: (f32, f32) = (0.5, 0.25);
/// The rail energy that reads 0 dB in the snapshot: 100 times the energy of a fingerstyle note of velocity 0.8 on the
/// low string a moment after the pluck, so such a note reads -20 dB and a string is silent (-60) when its energy is a
/// ten-thousandth of that (measured by `the_snapshot_reads_the_energy_of_a_ringing_string`) **[guess]**
const ENERGY_REF: f64 = 300.0;
/// The snapshot's floor, dB
const ENERGY_FLOOR_DB: f32 = -120.0;

/// A slide of a hand along a string in progress
#[derive(Clone, Copy, Debug)]
struct Slide {
    from: f32,
    to: f32,
    /// Samples the whole move lasts, and how many have passed (counted in whole chunks of the hand's phase)
    total: u32,
    done: u32,
    curve: Curve,
    /// The move arrived: the next chunk reports it (the squeak ends at speed 0) and the slide is over
    ending: bool,
}

/// A tremolo-picked note: the string is struck again at its period until the finger lifts or another note comes
#[derive(Clone, Copy, Debug)]
struct Tremolo {
    /// Samples between two strokes, and the fraction of a sample carried to the next
    period: f64,
    carry: f64,
    /// Samples to the next stroke
    countdown: u32,
    velocity: f32,
    /// The next stroke goes up
    up: bool,
}

/// A damper arriving: the string's damping moves to `to` over `steps` chunks
#[derive(Clone, Copy, Debug)]
struct MuteRamp {
    from: f32,
    to: f32,
    steps: u32,
    step: u32,
}

/// The performer's gestures in progress and what the snapshot reports of them. Fixed size: nothing allocates.
#[derive(Clone, Copy, Debug)]
struct Motion {
    slide: [Option<Slide>; MAX_STRINGS],
    tremolo: [Option<Tremolo>; MAX_STRINGS],
    mute: [Option<MuteRamp>; MAX_STRINGS],
    /// The damping each string has now (0 free, 1 fully damped)
    damp: [f32; MAX_STRINGS],
    /// The palm rests on the string for the next pluck
    palm: [bool; MAX_STRINGS],
    /// Samples since each string was last plucked
    since_pluck: [u32; MAX_STRINGS],
    /// The length of a beat now, samples (0: not told yet)
    beat: f32,
}

impl Motion {
    fn new() -> Self {
        Self {
            slide: [None; MAX_STRINGS],
            tremolo: [None; MAX_STRINGS],
            mute: [None; MAX_STRINGS],
            damp: [0.0; MAX_STRINGS],
            palm: [false; MAX_STRINGS],
            since_pluck: [u32::MAX; MAX_STRINGS],
            beat: 0.0,
        }
    }

    /// Everything stops (a reset); the beat stays
    fn clear(&mut self) {
        *self = Self { beat: self.beat, ..Self::new() };
    }
}

/// The shape of a move, `0..=1` to `0..=1`
fn curve_value(c: Curve, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match c {
        Curve::Linear => t,
        Curve::EaseIn => t * t,
        Curve::EaseOut => t * (2.0 - t),
        Curve::EaseInOut => t * t * (3.0 - 2.0 * t),
    }
}

impl PrecisionChain {
    /// The pitch of string `s` at `fret`, Hz
    fn fret_hz(&self, s: usize, fret: u8) -> f32 {
        key_hz(self.layout.open[s] + i32::from(fret))
    }

    /// The firmness of a press of `pressure` on string `s`: the note's MPE pressure when one came, else the style's
    /// firmness scaled by the press
    fn press_firmness(&self, s: usize, pressure: f32) -> f32 {
        let p = self.mpe_pressure[s];
        if p > 0.0 {
            p
        } else {
            self.style.firmness * if pressure.is_finite() { pressure.clamp(0.0, 1.0) } else { 1.0 }
        }
    }

    /// The hand of string `s` takes the string at `fret` (a press, an open string's rest, a dead touch): the same
    /// configuration, in the same order, as a note-on of the router's path
    fn set_hand(&mut self, s: usize, fret: u8, pressure: f32, dead: bool) {
        self.release_hand(s);
        self.motion.slide[s] = None;
        self.motion.tremolo[s] = None;
        let hz = self.fret_hz(s, fret);
        self.octave[s] = 0;
        self.fret[s] = fret;
        let mut cfg = *self.hands[s].config();
        cfg.fret = fret;
        cfg.dead = dead;
        cfg.firmness = self.press_firmness(s, pressure);
        cfg.vibrato = hand_config(&self.layout, s, self.style.vibrato, 0.0).vibrato;
        self.hands[s].set_config(cfg);
        self.set_taps_for_fret(s);
        self.hands[s].note_on(hz);
        self.held[s] = true;
        self.hand_idle[s] = 0;
    }

    /// The damping of string `s` now (it ends any ramp on the string)
    fn set_damp(&mut self, s: usize, amount: f32) {
        self.motion.mute[s] = None;
        self.motion.damp[s] = amount;
        self.chain.damp(s, amount);
    }

    /// One chunk (the hand's phase 0) of the slides and the dampers' ramps
    fn advance_motion(&mut self) {
        let dt = HAND_BLOCK as f32 / self.rate.hz();
        for s in 0..self.layout.count {
            if let Some(mut m) = self.motion.mute[s] {
                m.step += 1;
                let t = m.step as f32 / m.steps.max(1) as f32;
                let v = m.from + (m.to - m.from) * t.min(1.0);
                self.motion.damp[s] = v;
                self.chain.damp(s, v);
                self.motion.mute[s] = if m.step >= m.steps { None } else { Some(m) };
            }
            if let Some(mut sl) = self.motion.slide[s] {
                if sl.ending {
                    self.slide_to(s, sl.to, dt);
                    self.motion.slide[s] = None;
                    continue;
                }
                sl.done = (sl.done + HAND_BLOCK as u32).min(sl.total);
                let t = sl.done as f32 / sl.total.max(1) as f32;
                let fret = sl.from + (sl.to - sl.from) * curve_value(sl.curve, t);
                self.slide_to(s, fret, dt);
                sl.ending = sl.done >= sl.total;
                self.motion.slide[s] = Some(sl);
            }
        }
    }

    /// A stroke of the tremolo picking of string `s`
    fn tremolo_stroke(&mut self, s: usize) {
        let Some(mut t) = self.motion.tremolo[s] else { return };
        let fret = self.fret[s];
        let hz = self.fret_hz(s, fret);
        let up = t.up;
        let v = if up { t.velocity * UP_STROKE } else { t.velocity };
        let g = Gesture::Pick(PickHit { velocity: v, angle: PICK_ANGLE }, up);
        self.chain.note_on(s, hz, &g);
        self.motion.since_pluck[s] = 0;
        t.up = !up;
        t.carry += t.period;
        let whole = libm::floor(t.carry);
        t.carry -= whole;
        t.countdown = whole.max(1.0) as u32;
        self.motion.tremolo[s] = Some(t);
    }
}

impl FrettedBody for PrecisionChain {
    fn set_beat(&mut self, beat_samples: f32) {
        if beat_samples.is_finite() && beat_samples > 0.0 {
            self.motion.beat = beat_samples;
        }
    }

    fn press(&mut self, string: usize, fret: u8, pressure: f32, _finger: u8) {
        if string >= self.layout.count {
            return;
        }
        // (the landing noise waits for the pluck's velocity: the pluck follows at the same instant)
        self.set_hand(string, fret.min(self.layout.frets), pressure, false);
    }

    fn lift(&mut self, string: usize, rest_pressure: f32, release_ms: f32) {
        let s = string;
        if s >= self.layout.count {
            return;
        }
        let mut cfg = *self.hands[s].config();
        cfg.rest_pressure = if rest_pressure.is_finite() { rest_pressure.clamp(0.0, 1.0) } else { cfg.rest_pressure };
        cfg.release_s = if release_ms > 0.0 { release_ms * 1.0e-3 } else { FrettingConfig::default().release_s };
        self.hands[s].set_config(cfg);
        self.motion.slide[s] = None;
        self.motion.tremolo[s] = None;
        self.release_hand(s);
        self.chain.note_off(s, RELEASE_V);
        // the pick and the slap have no release of their own: the hand rests on the string
        if matches!(self.technique[s], Technique::Pick | Technique::Slap | Technique::Pop) {
            self.set_damp(s, 1.0);
        }
    }

    fn pluck(&mut self, string: usize, how: &Stroke, velocity: f32, position: f32) {
        let s = string;
        if s >= self.layout.count {
            return;
        }
        let v = if velocity.is_finite() { velocity.clamp(0.0, 1.0) } else { 0.0 };
        let dead = matches!(how, Stroke::Dead);
        if !self.held[s] || (dead && !self.hands[s].config().dead) {
            // no finger landed: an open string (its hand at rest) or a touch that does not press
            let fret = if self.held[s] { self.fret[s] } else { 0 };
            self.set_hand(s, fret, 1.0, dead);
        }
        let fret = self.fret[s];
        let hz = self.fret_hz(s, fret);
        let palm = std::mem::take(&mut self.motion.palm[s]);
        let (gesture, technique, tremolo) = match *how {
            Stroke::Finger { .. } | Stroke::Strum { .. } => (
                Gesture::Finger(PluckGesture { velocity: v, position, hz }),
                if palm { Technique::Muted } else { Technique::Finger },
                None,
            ),
            Stroke::Pick { dir, angle } => {
                let up = dir == Direction::Up;
                (
                    Gesture::Pick(PickHit { velocity: if up { v * UP_STROKE } else { v }, angle }, up),
                    Technique::Pick,
                    None,
                )
            }
            Stroke::Slap => (Gesture::Slap(SlapHit { velocity: v, pop: false }), Technique::Slap, None),
            Stroke::Pop => (Gesture::Slap(SlapHit { velocity: v, pop: true }), Technique::Pop, None),
            Stroke::Dead => (Gesture::Silent, Technique::Muted, None),
            Stroke::Tremolo { rate_per_beat } => {
                let beat = if self.motion.beat > 0.0 { self.motion.beat } else { 0.5 * self.rate.hz() };
                let period = f64::from(beat) / f64::from(rate_per_beat.max(0.1));
                (
                    Gesture::Pick(PickHit { velocity: v, angle: PICK_ANGLE }, false),
                    Technique::Pick,
                    Some(Tremolo { period, carry: 0.0, countdown: 0, velocity: v, up: true }),
                )
            }
        };
        self.technique[s] = technique;
        if !dead {
            // a plucked string is free: the damper of the last note lets go
            self.set_damp(s, 0.0);
        }
        // the exciter's pressure control is the palm-mute amount
        let rest = if dead || palm { 1.0 } else { 0.0 };
        self.chain.control(s, &ContinuousControl { pressure: rest, ..ContinuousControl::default() });
        let pr = self.hands[s].pressure();
        let mut nc = self.noise[s];
        if dead {
            nc.note_on(self.noise_of(s), 0.0, 0.0, 0);
            nc.ghost(self.noise_of(s), v);
        } else {
            nc.note_on(self.noise_of(s), v, pr, fret);
        }
        self.noise[s] = nc;
        self.motion.since_pluck[s] = 0;
        self.motion.tremolo[s] = tremolo.map(|mut t| {
            // the first stroke is this one: the next comes a period later
            t.carry = t.period;
            let whole = libm::floor(t.carry);
            t.carry -= whole;
            t.countdown = whole.max(1.0) as u32;
            t
        });
        self.chain.note_on(s, hz, &gesture);
    }

    fn hammer(&mut self, string: usize, to_fret: u8, force: f32) {
        let s = string;
        if s >= self.layout.count {
            return;
        }
        let fret = to_fret.min(self.layout.frets);
        if !self.held[s] {
            self.set_hand(s, fret, 1.0, false);
        } else {
            self.motion.slide[s] = None;
            self.motion.tremolo[s] = None;
            let mut cfg = *self.hands[s].config();
            cfg.dead = false;
            self.hands[s].set_config(cfg);
        }
        let hz = self.fret_hz(s, fret);
        self.fret[s] = fret;
        self.hands[s].set_pitch(hz, fret);
        self.set_taps_for_fret(s);
        // the finger lands on the ringing string: the string is re-terminated, not struck
        self.chain.set_pitch(s, hz);
        let pr = self.hands[s].pressure();
        let mut nc = self.noise[s];
        nc.note_on(self.noise_of(s), force.clamp(0.0, 1.0), pr, fret);
        self.noise[s] = nc;
    }

    fn pull(&mut self, string: usize, to_fret: u8, flick: f32) {
        let s = string;
        if s >= self.layout.count {
            return;
        }
        let fret = to_fret.min(self.layout.frets);
        if !self.held[s] {
            self.set_hand(s, fret, 1.0, false);
        }
        self.motion.slide[s] = None;
        self.motion.tremolo[s] = None;
        let hz = self.fret_hz(s, fret);
        // the finger that leaves the string clicks as it goes, then the string is held at the lower fret (or open)
        let pr = self.hands[s].pressure();
        let mut nc = self.noise[s];
        nc.note_off(self.noise_of(s), pr);
        nc.note_on(self.noise_of(s), 0.0, 0.0, fret);
        self.noise[s] = nc;
        self.fret[s] = fret;
        let mut cfg = *self.hands[s].config();
        cfg.dead = false;
        self.hands[s].set_config(cfg);
        self.hands[s].set_pitch(hz, fret);
        self.set_taps_for_fret(s);
        // the pull plucks the string sideways: a small finger pulse at the new pitch, on the ringing string
        let g = Gesture::Finger(PluckGesture {
            velocity: PULL_VELOCITY * flick.clamp(0.0, 1.0),
            position: self.style.pluck_position,
            hz,
        });
        self.chain.note_on(s, hz, &g);
    }

    fn slide(&mut self, string: usize, from: f32, to: f32, ms: f32, curve: Curve, pressure: f32) {
        let s = string;
        if s >= self.layout.count || !from.is_finite() || !to.is_finite() {
            return;
        }
        if !self.held[s] {
            self.set_hand(s, from.round().clamp(0.0, f32::from(self.layout.frets)) as u8, pressure, false);
        }
        let p = self.press_firmness(s, pressure);
        self.hands[s].set_pressure(p);
        self.motion.tremolo[s] = None;
        let total = (ms.max(0.0) * 1.0e-3 * self.rate.hz()).round() as u32;
        self.motion.slide[s] = Some(Slide { from, to, total: total.max(1), done: 0, curve, ending: false });
    }

    fn mute(&mut self, string: usize, by: Damper, amount: f32, ramp_ms: f32) {
        let s = string;
        if s >= self.layout.count {
            return;
        }
        let amount = if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 0.0 };
        if by == Damper::RightPalm {
            // the palm rests on the string at the bridge for the next pluck (the exciter's dashpot)
            self.motion.palm[s] = amount > 0.0;
            return;
        }
        let mut nc = self.noise[s];
        let level = if by == Damper::LeftFinger { TOUCH_LEVEL.1 } else { TOUCH_LEVEL.0 };
        nc.palm(self.noise_of(s), level * amount);
        self.noise[s] = nc;
        let chunks = (ramp_ms.max(0.0) * 1.0e-3 * self.rate.hz() / HAND_BLOCK as f32).ceil() as u32;
        if chunks == 0 {
            self.set_damp(s, amount);
        } else {
            self.motion.mute[s] = Some(MuteRamp { from: self.motion.damp[s], to: amount, steps: chunks, step: 0 });
        }
    }

    fn vibrato(&mut self, string: usize, kind: PerformedVibrato, depth: f32, rate_per_beat: f32, _onset_ms: f32) {
        // (the performer schedules the vibrato at its onset itself: it begins now and grows over its own ramp)
        let s = string;
        if s >= self.layout.count || !self.held[s] || !depth.is_finite() || !rate_per_beat.is_finite() {
            return;
        }
        let beat_s = if self.motion.beat > 0.0 { self.motion.beat / self.rate.hz() } else { 0.5 };
        let (kind, cents) = match kind {
            PerformedVibrato::Finger => (crate::control::VibratoKind::Axial, VIBRATO_CENTS.1),
            PerformedVibrato::Bend => (crate::control::VibratoKind::Lateral, VIBRATO_CENTS.0),
        };
        let slack = 1.0 / self.layout.tension_ratio(s);
        let v = Vibrato {
            kind,
            depth: cents * depth.clamp(0.0, 1.0) * slack,
            rate_hz: (rate_per_beat / beat_s).clamp(0.5, 12.0),
            onset_s: 0.0,
            ramp_s: VIBRATO_RAMP_S,
            jitter: 0.2,
        };
        self.hands[s].start_vibrato(v);
    }

    fn snapshot(&self, out: &mut FrettedSnapshot) {
        *out = FrettedSnapshot { reported: true, ..FrettedSnapshot::default() };
        let mut anchor: Option<u8> = None;
        for s in 0..self.layout.count.min(lm_performer::fretted::MAX_STRINGS) {
            let e = if self.chain.is_asleep(s) {
                0.0
            } else {
                self.chain.bank().get(s).map_or(0.0, |el| el.resonator.rail_energy())
            };
            out.energy_db[s] = if e > 0.0 {
                (10.0 * libm::log10(e / ENERGY_REF) as f32).max(ENERGY_FLOOR_DB)
            } else {
                ENERGY_FLOOR_DB
            };
            out.ring_age[s] = self.motion.since_pluck[s];
            if self.held[s] {
                out.fret[s] = f32::from(self.fret[s]);
                if self.fret[s] > 0 && !self.hands[s].config().dead {
                    out.held |= 1 << s;
                    anchor = Some(anchor.map_or(self.fret[s], |a| a.min(self.fret[s])));
                }
            }
            if let Some(sl) = &self.motion.slide[s] {
                let t = sl.done as f32 / sl.total.max(1) as f32;
                out.fret[s] = sl.from + (sl.to - sl.from) * curve_value(sl.curve, t);
                let frets = (sl.to - sl.from).abs();
                out.speed = out.speed.max(frets / (sl.total.max(1) as f32 / self.rate.hz()));
            }
        }
        out.hand_anchor = f32::from(anchor.unwrap_or(0));
    }
}

/// Which string a key sounds on
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StringChoice {
    /// The lowest fret over the strings (an open string when the key is one); ties go to the lower string
    #[default]
    LowestFret,
}

/// The fingering of the bass: key to (string, fret), over the layout's strings and tuning
#[derive(Clone, Copy, Debug, Default)]
pub struct StringPolicy {
    /// The rule
    pub choice: StringChoice,
    /// The strings it fingers
    pub layout: StringLayout,
}

impl StringPolicy {
    /// The policy of a layout
    pub fn for_layout(layout: StringLayout) -> Self {
        Self { choice: StringChoice::LowestFret, layout }
    }
}

/// The lowest key the four-string neck plays at standard tuning (the open low string)
pub const LOWEST_KEY: u8 = OPEN[0] as u8;
/// The highest key the four-string neck plays at standard tuning (the last fret of the high string)
pub const HIGHEST_KEY: u8 = (OPEN[STRINGS - 1] + MAX_FRET as i32) as u8;

/// A key moved into the four-string neck's range by whole octaves ([`StringLayout::fold_key`] for any layout)
pub fn fold_key(key: u8) -> u8 {
    StringLayout::default().fold_key(key)
}

/// The string and fret of a key on the four strings at standard tuning by the lowest-fret rule (None outside the
/// neck's range, [`LOWEST_KEY`] to [`HIGHEST_KEY`]; [`StringLayout::lowest_fret`] for any layout)
pub fn lowest_fret(key: u8) -> Option<(u8, u8)> {
    StringLayout::default().lowest_fret(key)
}

impl FingeringPolicy for StringPolicy {
    fn place(&mut self, key: u8, _vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        let key = self.layout.fold_key(key);
        let (element, fret) = match self.choice {
            StringChoice::LowestFret => self.layout.lowest_fret(key)?,
        };
        let hint =
            if ctx.articulation == Articulation::Muted.index() { GestureHint::Muted } else { GestureHint::Strike };
        Some(Placement { element, fret: f32::from(fret), gesture_hint: hint })
    }
}

/// The articulations of the Precision: fingertip, pick, slap, pop and the muted finger (keyswitch offsets 0 to 4 and
/// the CC lane's quarters). The legato ones (hammer-on, pull-off) are not offered yet: a legato note would need the
/// fingering to keep the string of the held note (not done: a later step of the position policy)
pub static ARTICULATIONS: ArticulationMap = ArticulationMap {
    available: ArticulationSet::of(&[
        Articulation::Fingerstyle,
        Articulation::Pick,
        Articulation::Slap,
        Articulation::Pop,
        Articulation::Muted,
    ]),
    default: Articulation::Fingerstyle,
    keyswitches: &[
        (0, Articulation::Fingerstyle),
        (1, Articulation::Pick),
        (2, Articulation::Slap),
        (3, Articulation::Muted),
        (4, Articulation::Pop),
    ],
    ranges: &[
        (0, 25, Articulation::Fingerstyle),
        (26, 51, Articulation::Pick),
        (52, 77, Articulation::Slap),
        (78, 102, Articulation::Muted),
        (103, 127, Articulation::Pop),
    ],
    alternate_fingers: false,
};

/// The Fender Precision as a [`Model`]
#[derive(Debug)]
pub struct Precision;

impl Model for Precision {
    type Chain = PrecisionChain;
    const KEY: &'static str = KEY;
    const FAMILY: Family = Family::Bass;
    const ELEMENTS: usize = STRINGS;
    const OUTPUTS: &'static [OutputSpec] = &[OutputSpec { name: "Bass", channels: 2 }];
    type Router = Fingered<StringPolicy>;
    const ARTICULATIONS: &'static ArticulationMap = &ARTICULATIONS;

    /// The general controls map to the model's: `strings` is the age (new to old), `noise` the playing noises
    fn build(rate: SampleRate, controls: &Controls) -> PrecisionChain {
        let build = Build { age: controls.strings.clamp(0.0, 1.0), ..Build::default() };
        let style = Style { noise_amount: controls.noise.clamp(0.0, 1.0), ..Style::default() };
        let mut c = PrecisionChain::try_build(rate, &build, &style).expect("the Precision's constants resolve");
        c.set_tone(controls.tone);
        c
    }

    fn router(_controls: &Controls) -> Self::Router {
        Fingered { policy: StringPolicy::default() }
    }

    fn gesture(input: &GestureInput) -> PrecisionGesture {
        PrecisionGesture {
            technique: Technique::of(input.articulation),
            velocity: input.velocity,
            fret: input.placement.fret.round().clamp(0.0, f32::from(MAX_FRET_ANY)) as u8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lowest_fret_wins_and_open_strings_are_open() {
        assert_eq!(lowest_fret(28), Some((0, 0)), "E1 is the open E string");
        assert_eq!(lowest_fret(33), Some((1, 0)), "A1 is the open A, not the fifth fret of E");
        assert_eq!(lowest_fret(40), Some((2, 2)), "E2: D string, fret 2 (lowest)");
        assert_eq!(lowest_fret(27), None, "below the E string");
        assert_eq!(lowest_fret(43 + 20), Some((3, 20)));
        assert_eq!(lowest_fret(43 + 21), None, "above the last fret");
    }

    #[test]
    fn the_articulation_ranges_cover_the_cc_and_the_keyswitches_are_the_five_techniques() {
        let mut covered = [false; 128];
        for (lo, hi, _) in ARTICULATIONS.ranges {
            for v in *lo..=*hi {
                covered[usize::from(v)] = true;
            }
        }
        assert!(covered.iter().all(|c| *c), "every CC value picks a technique");
        assert_eq!(ARTICULATIONS.keyswitches.len(), 5);
    }

    #[test]
    fn a_technique_comes_from_its_articulation() {
        assert_eq!(Technique::of(Articulation::Slap), Technique::Slap);
        assert_eq!(Technique::of(Articulation::Fingerstyle), Technique::Finger);
        assert_eq!(Technique::of(Articulation::Muted), Technique::Muted);
        assert_eq!(Technique::of(Articulation::Bow), Technique::Finger);
    }
}
