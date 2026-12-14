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

use crate::chain::{Chain, ChainOps, ChainOut, ChainParams};
use crate::components::{
    FLATWOUND_SS, PRECISION_RIG, ROUNDWOUND_NICKEL_045_105, Winding,
};
use crate::control::{
    Articulation, ArticulationMap, ArticulationSet, Fingered, FingeringPolicy, FrettingConfig, FrettingHand,
    NoiseConfig, NoiseController, Vibrato,
};
use crate::element::{GestureHint, Placement, RouteCtx};
use crate::excite::noise::{NoiseExciter, NoiseParams};
use crate::excite::{Pick, PickHit, PickParams, Pluck, PluckGesture, PluckParams, Slap, SlapHit, SlapParams};
use crate::pickup::presets::BASS_SCALE_M;
use crate::pickup::{Load, MagneticControls, MagneticPickup, WiringControls, magnetic_params};
use crate::couple::stage_feedback::{FeedbackMode, MAX_STRINGS as FB_STRINGS, StageFeedback, StageFeedbackParams};
use crate::pickup::AdaptError;
use crate::preset::{PresetError, Resolve};
use crate::resonate::{DesignTable, StringParams, T60Curve, TuningGrid, Waveguide};
use std::sync::{Arc, Mutex};
use crate::stage::{
    ContinuousControl, Exciter, Feedback, NoAcoustic, NoBody, NoParams, Pickup, Resonator, Stage, SumCoupling,
    SumParams, MAX_TAPS,
};
use crate::{Controls, Family, GestureInput, MAX_BLOCK, Model, OutputSpec, SampleRate};

/// The model's permanent key
pub const KEY: &str = "bass.precision";
/// Strings of the bass
pub const STRINGS: usize = 4;
/// Open strings E1 A1 D2 G2 (MIDI)
pub const OPEN: [i32; STRINGS] = [28, 33, 38, 43];
/// Frets of the neck
pub const MAX_FRET: u8 = 20;
/// Measured inharmonicity `B` per string (IDMT-SMT-Bass medians, docs/baixo-lm-reference-measurements.md)
pub const INHARMONICITY: [f32; STRINGS] = [1.2e-4, 1.4e-4, 9.5e-5, 5.4e-5];
/// Measured finger-style T60 by partial order (pooled): order -> seconds
const T60_FS: [(f32, f32); 6] = [(1.0, 15.0), (2.0, 11.0), (3.0, 8.7), (5.0, 5.3), (10.0, 2.69), (20.0, 2.31)];
/// The excitation point of the fingertip, fraction of the string from the bridge (measured effective value)
pub const BETA_FINGER: f32 = 0.09;
/// The palm-muted finger plucks nearer the bridge **[guess]**
const BETA_MUTED: f32 = 0.175;
/// Outer diameters of the 045-105 roundwound set, E1 A1 D2 G2 (mm)
const GAUGE_MM: [f32; STRINGS] = [2.667, 2.159, 1.651, 1.143];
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
    /// Flatwound strings (a variation of the model) instead of roundwound
    pub flatwound: bool,
    /// New (0) to very old (1)
    pub age: f32,
}

impl Default for Build {
    fn default() -> Self {
        Self { flatwound: false, age: 0.0 }
    }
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
}

impl Default for Style {
    fn default() -> Self {
        Self {
            pluck_position: BETA_FINGER,
            firmness: 1.0,
            vibrato: Vibrato::NONE,
            noise_amount: 0.35,
            feedback: FeedbackMode::Off,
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
    Pick(PickHit),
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
            Gesture::Pick(p) => {
                self.mode = Mode::Pick;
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
        // The contacts (fingertip, pick, thumb, hook) are solved as if the string answered at the point as the
        // continuous string does (coupling 1): the string's own coupling is the interpolation of a force between two
        // samples, which depends on where the point falls in the sample grid and so on the sample rate, and a
        // stick-slip contact built on it plucks louder or softer at another rate (two decibels). The force is
        // injected as before, so the impulse the string gets is the same
        let fb = &Feedback { coupling: fb.coupling.map(|_| 1.0), ..*fb };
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
fn string_params(s: usize, build: &Build, excite_pos: f32) -> Result<StringParams, BuildError> {
    let f1 = open_hz(s);
    let pts: Vec<(f32, f32)> = T60_FS.iter().map(|&(n, t)| (n * f1, t)).collect();
    let base = StringParams {
        pitch_hz: f1,
        inharmonicity: INHARMONICITY[s],
        sections: 4,
        t60: T60Curve::from_points(&pts),
        damped_t60_s: 0.08,
        excite_pos,
        min_pitch_hz: 30.0,
        length_m: BASS_SCALE_M,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    if !build.flatwound && build.age <= 0.0 {
        return Ok(base);
    }
    // the string set's own change of loss, inharmonicity, pitch drift and false beats (`StringSet::string_params`)
    let reference = ROUNDWOUND_NICKEL_045_105.try_resolve()?;
    let set = if build.flatwound { FLATWOUND_SS.try_resolve()? } else { reference };
    Ok(set.string_params(&base, &reference, build.age.clamp(0.0, 1.0)))
}

/// The exciters of a string: the impedance `Z = sqrt(T mu)` comes from the string set and goes to every exciter
/// that plays the string
fn voice_params(s: usize) -> Result<VoiceParams, BuildError> {
    let z = ROUNDWOUND_NICKEL_045_105.try_resolve()?.impedance_at(BASS_SCALE_M, open_hz(s));
    let finger = PluckParams::fingertip().with_scale_length(BASS_SCALE_M).with_impedance(z);
    let pick = PickParams::bass_pick().with_impedance(z);
    let mut slap = SlapParams::for_string(z);
    slap.thumb.v_min = THUMB_V.0;
    slap.thumb.v_max = THUMB_V.1;
    let noise = NoiseParams { string_impedance: z, ..NoiseParams::default() };
    Ok(VoiceParams { finger, pick, slap, noise })
}

fn noise_config(s: usize, build: &Build, amount: f32) -> NoiseConfig {
    let winding = if build.flatwound { Winding::Flat } else { Winding::Round };
    NoiseConfig { amount, ..NoiseConfig::for_string(winding, GAUGE_MM[s], BASS_SCALE_M) }
}

/// The design tables of the strings of the last string sets built, kept alive: a table takes seconds to design (all
/// the keys a string can play, on every core) and a rebuild for the same string set and rate (a change of technique,
/// of style, of volume: any field of the instrument) finds it again instead of designing it. At most [`KEEP_SETS`]
/// sets, the oldest dropped first (a table is tens of kilobytes)
static KEPT: Mutex<Vec<KeptSet>> = Mutex::new(Vec::new());

/// How many string sets' tables are kept (round and flat, a few ages, a few rates)
pub const KEEP_SETS: usize = 16;

struct KeptSet {
    flatwound: bool,
    age: f32,
    rate: f32,
    tables: Vec<Arc<DesignTable>>,
}

fn keep_tables(chain: &mut BassChain, build: &Build, rate: SampleRate) {
    let tables: Vec<Arc<DesignTable>> =
        (0..STRINGS).filter_map(|s| chain.bank_mut().get_mut(s).map(|e| Arc::clone(e.resonator.table()))).collect();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = kept.iter().position(|k| k.flatwound == build.flatwound && k.age == build.age && k.rate == rate.hz()) {
        // most recent last
        let k = kept.remove(i);
        kept.push(k);
        return;
    }
    kept.push(KeptSet { flatwound: build.flatwound, age: build.age, rate: rate.hz(), tables });
    while kept.len() > KEEP_SETS {
        kept.remove(0);
    }
}

/// Candidates of the excitation point's search, each side of the nominal one
const POINT_STEPS: i32 = 12;
/// The search's step, in samples of the string's one-way length
const POINT_STEP_SAMPLES: f32 = 0.1;

/// The excitation point of a string, moved by at most about a sample and a quarter (a fraction of a percent of the
/// string) to where the contact's coupling peaks. The exciters touch the string through a contact solved against its
/// read-back, and the read-back at a point between two samples is an interpolation: the contact's coupling (how much
/// of a force returns as velocity at the point) swings between about 0.55 and 0.78 with the point's position inside
/// the sample grid, and the sound of a plucked note (its level, to two decibels) swings with it. The grid changes
/// with the sample rate, so the same instrument would play louder or softer at another rate; at the point where the
/// coupling peaks the level is the same at every rate. Allocation-free once the string is built
fn tuned_excite_pos(w: &mut Waveguide, p: &StringParams, rate: SampleRate) -> f32 {
    let one_way = rate.hz() / (2.0 * p.pitch_hz.max(1.0));
    let step = POINT_STEP_SAMPLES / one_way;
    let mut best = (f32::NEG_INFINITY, p.excite_pos);
    for i in -POINT_STEPS..=POINT_STEPS {
        let pos = p.excite_pos + i as f32 * step;
        if !(0.02..=0.5).contains(&pos) {
            continue;
        }
        w.retune(&StringParams { excite_pos: pos, ..*p }, rate);
        let c = w.exact_contact().map_or(1.0, |c| c.coupling);
        // (strictly better only: the candidate nearest the nominal point wins a tie, the scan runs outward in order
        // of distance below)
        if c > best.0 + 1.0e-4 || ((c - best.0).abs() <= 1.0e-4 && (pos - p.excite_pos).abs() < (best.1 - p.excite_pos).abs()) {
            best = (c, pos);
        }
    }
    w.retune(&StringParams { excite_pos: best.1, ..*p }, rate);
    best.1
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
fn feedback_params(mode: FeedbackMode, rate: SampleRate) -> StageFeedbackParams {
    let lag_m = HAND_BLOCK as f32 / rate.hz() * crate::couple::stage_feedback::SPEED_OF_SOUND;
    let mut coupling = [0.0; FB_STRINGS];
    coupling[..STRINGS].fill(1.0);
    StageFeedbackParams {
        mode,
        distance_m: (STAGE_DISTANCE_M - lag_m).max(crate::couple::stage_feedback::MIN_DISTANCE_M),
        coupling,
        ..StageFeedbackParams::default()
    }
}

/// The Precision's chain: four strings, their fretting hands and noises, the split-coil pickup and its pots
#[derive(Debug)]
pub struct PrecisionChain {
    chain: BassChain,
    hands: [FrettingHand; STRINGS],
    noise: [NoiseController; STRINGS],
    /// The string params in force (their `excite_pos` is the style's pluck position)
    params: [StringParams; STRINGS],
    build: Build,
    style: Style,
    rate: SampleRate,
    /// The pickup's tap positions at the open string, metres from the bridge
    taps: [f32; MAX_TAPS],
    tap_count: usize,
    /// Per string: the fret of the note it sounds, the technique, whether the note is held, the MPE pressure
    fret: [u8; STRINGS],
    technique: [Technique; STRINGS],
    held: [bool; STRINGS],
    mpe_pressure: [f32; STRINGS],
    /// The pots, rotation `0..=1`
    volume: f32,
    tone: f32,
    feedback: StageFeedback,
    /// The feedback force of the block just rendered, by sample and string: it drives the same samples of the next
    /// block (so the loop's delay is the stage distance plus the block, which the distance gives back)
    fb_next: [[f32; STRINGS]; HAND_BLOCK],
    /// Whether the voices hold feedback forces (to clear them when it goes off)
    fb_live: bool,
}

impl PrecisionChain {
    /// Builds the chain (allocates and designs the strings' tables: seconds, off the audio thread)
    pub fn try_build(rate: SampleRate, build: &Build, style: &Style) -> Result<Self, BuildError> {
        let magnetic = magnetic_params(&PRECISION_RIG, BASS_SCALE_M, STRINGS as u8, Load::STANDARD)
            .map_err(BuildError::Pickup)?;
        let mut params = [StringParams::default(); STRINGS];
        let mut per = Vec::with_capacity(STRINGS);
        for s in 0..STRINGS {
            params[s] = string_params(s, build, style.pluck_position)?;
            per.push((voice_params(s)?, params[s]));
        }
        let cp = ChainParams {
            elements: STRINGS,
            exciter: per[0].0,
            resonator: params[0],
            coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
            body: NoParams,
            pickup: magnetic,
            acoustic: NoParams,
        };
        let mut chain = BassChain::with_elements(&cp, &per, rate);
        keep_tables(&mut chain, build, rate);
        for s in 0..STRINGS {
            if let Some(el) = chain.bank_mut().get_mut(s) {
                params[s].excite_pos = tuned_excite_pos(&mut el.resonator, &params[s], rate);
            }
        }
        let tap_src = chain.pickup().tap_positions();
        let tap_count = tap_src.len().min(MAX_TAPS);
        let mut taps = [0.0; MAX_TAPS];
        taps[..tap_count].copy_from_slice(&tap_src[..tap_count]);
        let hand = |s: usize| {
            FrettingHand::new(
                FrettingConfig {
                    open_hz: open_hz(s),
                    vibrato: style.vibrato,
                    tension_cents: TENSION_CENTS,
                    firmness: style.firmness,
                    ..FrettingConfig::default()
                },
                rate.hz(),
            )
        };
        let mut me = Self {
            chain: {
                chain.pickup_mut().set_controls(&MagneticControls::default());
                chain
            },
            hands: [hand(0), hand(1), hand(2), hand(3)],
            noise: core::array::from_fn(|s| NoiseController::new(noise_config(s, build, style.noise_amount))),
            params,
            build: *build,
            style: *style,
            rate,
            taps,
            tap_count,
            fret: [0; STRINGS],
            technique: [Technique::Finger; STRINGS],
            held: [false; STRINGS],
            mpe_pressure: [0.0; STRINGS],
            volume: 1.0,
            tone: 1.0,
            feedback: StageFeedback::new(&feedback_params(style.feedback, rate), rate),
            fb_next: [[0.0; STRINGS]; HAND_BLOCK],
            fb_live: false,
        };
        me.apply_pots(0.0);
        Ok(me)
    }

    /// The string set and age the tables were built for
    pub fn build_spec(&self) -> Build {
        self.build
    }

    /// The style in force
    pub fn style(&self) -> &Style {
        &self.style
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
        let c = MagneticControls {
            wiring: WiringControls { volume: [self.volume; 4], tone: [self.tone; 4], ..WiringControls::default() },
            ..MagneticControls::default()
        };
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

    /// The pots' rotations now (volume, tone)
    pub fn pots(&self) -> (f32, f32) {
        (self.volume, self.tone)
    }

    /// The player's style changed: the pluck position moves the strings' excitation point (no table), the noise
    /// amount reaches the controllers, firmness and vibrato apply from the next note. Allocation-free
    pub fn set_style(&mut self, style: &Style) {
        let moved = style.pluck_position != self.style.pluck_position;
        self.style = *style;
        self.feedback.set_mode(style.feedback);
        for s in 0..STRINGS {
            self.noise[s].set_amount(style.noise_amount);
        }
        if moved {
            for s in 0..STRINGS {
                self.params[s].excite_pos = style.pluck_position;
                if let Some(el) = self.chain.bank_mut().get_mut(s) {
                    self.params[s].excite_pos = tuned_excite_pos(&mut el.resonator, &self.params[s], self.rate);
                }
            }
        }
    }

    /// The left hand moves along string `s` while its note rings, to the (fractional) fret `fret`, `dt_s` seconds
    /// after the last call: the string's pitch follows through the hand, and the noises answer (the squeak at speed
    /// over the winding pitch, a click at every fret crossed). Called once per block while the hand moves; a last
    /// call at the same fret (speed 0) ends the squeak
    pub fn slide_to(&mut self, s: usize, fret: f32, dt_s: f32) {
        if s >= STRINGS || !fret.is_finite() {
            return;
        }
        let hz = open_hz(s) * libm::exp2f(fret / 12.0);
        let whole = fret.round().clamp(0.0, f32::from(MAX_FRET)) as u8;
        self.fret[s] = whole;
        self.hands[s].set_pitch(hz, whole);
        let pr = self.hands[s].pressure();
        let mut nc = self.noise[s];
        nc.slide(self.noise_of(s), fret, dt_s, pr);
        self.noise[s] = nc;
    }

    fn noise_of(&mut self, s: usize) -> &mut NoiseExciter {
        &mut self.chain.bank_mut().get_mut(s).expect("element").exciter.noise
    }

    fn set_taps_for_fret(&mut self, s: usize, fret: u8) {
        // the pickup stays where it is while the fretted string is shorter: its fraction of the string grows
        let k = libm::exp2f(f32::from(fret) / 12.0);
        let mut scaled = [0.0f32; MAX_TAPS];
        for (d, t) in scaled.iter_mut().zip(&self.taps[..self.tap_count]) {
            *d = t * k;
        }
        if let Some(el) = self.chain.bank_mut().get_mut(s) {
            el.resonator.set_taps(&scaled[..self.tap_count]);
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
        STRINGS
    }

    fn note_on(&mut self, element: usize, hz: f32, g: &PrecisionGesture) {
        let s = element;
        if s >= STRINGS {
            return;
        }
        // the old note on the string is let go (the hand lifts), the new one lands
        self.release_hand(s);
        let ghost = g.technique == Technique::Muted && g.velocity <= GHOST_MAX_VEL;
        self.fret[s] = g.fret;
        self.technique[s] = g.technique;
        let mut cfg = *self.hands[s].config();
        cfg.fret = g.fret;
        cfg.dead = ghost;
        cfg.firmness = self.pressure_for(s);
        cfg.vibrato = self.style.vibrato;
        self.hands[s].set_config(cfg);
        self.set_taps_for_fret(s, g.fret);
        let (gesture, palm) = match g.technique {
            Technique::Muted if ghost => (Gesture::Silent, 1.0),
            Technique::Muted => {
                (Gesture::Finger(PluckGesture { velocity: g.velocity, position: BETA_MUTED, hz }), 1.0)
            }
            Technique::Finger => {
                (Gesture::Finger(PluckGesture { velocity: g.velocity, position: self.style.pluck_position, hz }), 0.0)
            }
            Technique::Pick => (Gesture::Pick(PickHit { velocity: g.velocity, angle: PICK_ANGLE }), 0.0),
            Technique::Slap => (Gesture::Slap(SlapHit { velocity: g.velocity, pop: false }), 0.0),
            Technique::Pop => (Gesture::Slap(SlapHit { velocity: g.velocity, pop: true }), 0.0),
        };
        // the exciter's pressure control is the palm-mute amount; the note's MPE pressure goes to the hand instead
        self.chain.control(s, &ContinuousControl { pressure: palm, ..ContinuousControl::default() });
        self.hands[s].note_on(hz);
        self.held[s] = true;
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
        if element >= STRINGS {
            return;
        }
        self.release_hand(element);
        self.chain.note_off(element, velocity.max(RELEASE_V));
    }

    fn set_pitch(&mut self, element: usize, hz: f32) {
        if element < STRINGS {
            let fret = self.fret[element];
            self.hands[element].set_pitch(hz, fret);
        }
        self.chain.set_pitch(element, hz);
    }

    fn damp(&mut self, element: usize, amount: f32) {
        if element >= STRINGS {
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
        if element >= STRINGS {
            return;
        }
        // the MPE pressure is the fretting hand's pressure while the note is held; 0 is "no pressure given": the
        // style's firmness. The exciter's own control is set at note-on only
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
        for s in 0..STRINGS {
            // (a string whose parameters did not change is left as it is: a retune of a sounding string would only
            // recompute what it has)
            if old[s] != self.params[s]
                && let Some(el) = self.chain.bank_mut().get_mut(s)
            {
                el.resonator.retune(&self.params[s], self.rate);
            }
            self.noise[s].set_config(noise_config(s, &self.build, self.style.noise_amount));
        }
    }

    fn reset(&mut self) {
        self.chain.reset();
        for s in 0..STRINGS {
            self.held[s] = false;
            let cfg = *self.hands[s].config();
            self.hands[s] = FrettingHand::new(cfg, self.rate.hz());
            self.noise[s] = NoiseController::new(noise_config(s, &self.build, self.style.noise_amount));
            self.mpe_pressure[s] = 0.0;
        }
    }

    fn render(&mut self, out: &mut ChainOut<'_>) {
        let total = out.pickup.len();
        let mut at = 0;
        while at < total {
            let n = (total - at).min(HAND_BLOCK.min(MAX_BLOCK));
            for s in 0..STRINGS {
                if let Some(el) = self.chain.bank_mut().get_mut(s) {
                    self.hands[s].drive(&mut el.resonator, n);
                }
            }
            let on = self.feedback.mode() != FeedbackMode::Off;
            if on || self.fb_live {
                self.fb_live = on;
                // the force of the stage for this block, from the output of the one before
                for s in 0..STRINGS {
                    if let Some(el) = self.chain.bank_mut().get_mut(s) {
                        let v = &mut el.exciter;
                        v.at = 0;
                        for j in 0..HAND_BLOCK {
                            v.inject[j] = if on { self.fb_next[j][s] } else { 0.0 };
                        }
                    }
                }
            }
            self.chain.render(&mut ChainOut { pickup: &mut out.pickup[at..at + n], mics: &mut [] });
            if on {
                for j in 0..HAND_BLOCK {
                    self.fb_next[j] = [0.0; STRINGS];
                }
                for j in 0..n {
                    let f = self.feedback.tick(out.pickup[at + j]);
                    for s in 0..STRINGS {
                        self.fb_next[j][s] = f[s] * FORCE_PER_VOLT;
                    }
                }
            }
            at += n;
        }
    }
}

/// Which string a key sounds on
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StringChoice {
    /// The lowest fret over the four strings (an open string when the key is one); ties go to the lower string
    #[default]
    LowestFret,
}

/// The fingering of the Precision: key to (string, fret)
#[derive(Clone, Copy, Debug, Default)]
pub struct StringPolicy {
    /// The rule
    pub choice: StringChoice,
}

/// The string and fret of a key by the lowest-fret rule
pub fn lowest_fret(key: u8) -> Option<(u8, u8)> {
    let mut best: Option<(u8, u8)> = None;
    for (s, &open) in OPEN.iter().enumerate() {
        let fret = i32::from(key) - open;
        if (0..=i32::from(MAX_FRET)).contains(&fret) && best.is_none_or(|(_, f)| (fret as u8) < f) {
            best = Some((s as u8, fret as u8));
        }
    }
    best
}

impl FingeringPolicy for StringPolicy {
    fn place(&mut self, key: u8, _vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        let (element, fret) = match self.choice {
            StringChoice::LowestFret => lowest_fret(key)?,
        };
        let hint = if ctx.articulation == Articulation::Muted.index() { GestureHint::Muted } else { GestureHint::Strike };
        Some(Placement { element, fret: f32::from(fret), gesture_hint: hint })
    }
}

/// The articulations of the Precision: fingertip, pick, slap, pop and the muted finger (keyswitch offsets 0 to 4 and
/// the CC lane's quarters). The legato ones (hammer-on, pull-off) are not offered yet: a legato note would need the
/// fingering to keep the string of the held note (TODO with the position policy)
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
        let build = Build { flatwound: false, age: controls.strings.clamp(0.0, 1.0) };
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
            fret: input.placement.fret.round().clamp(0.0, f32::from(MAX_FRET)) as u8,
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
