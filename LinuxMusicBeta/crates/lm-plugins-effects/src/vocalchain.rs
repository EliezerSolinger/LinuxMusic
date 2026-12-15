//! Vocal chain (working name "Cantora"): an all-in-one voice processor, a fixed chain of seven stages in the order a
//! voice is mixed, with a few macros on each. STAGE 0: the chain as a container of the program's existing engines
//! (docs/vocalchain.md; the research is docs/arturia-mix-vocals-pesquisa.md). Our own design, names and presets.
//!
//! ONE plugin, ONE processor that owns every block (the answer to the research's open question "composite-plugin
//! container?": there is no container facility in the core, plugins compose `lm-dsp` blocks in one `Effect`, as
//! `polish` does; the chain is the same, with every block built in `build()` and nothing allocated on the audio path).
//! A mono voice comes in (the sides' mean: a mono channel's copy is fed on both sides), a stereo signal goes out.
//!
//! The chain, in order (every module has its ON switch, a 10 ms fade in and out, and is skipped when faded out):
//! - INPUT: a trim (+-24 dB), a high-pass (`lm_dsp::rbj::StereoBiquad`, 12 dB/oct), and DENOISE, a 2:1 downward expander
//!   (`lm_dsp::dynamics::ChannelGate` in its vocal/expander mode) whose range is the amount (0 to 20 dB) under a
//!   threshold. TODO(stage 1): AUTO SET (calibrates the trim from a long level measurement, `lm_dsp::loudness`).
//! - PITCH: NOT in stage 0: the slot is empty and bypassed, with no parameters. TODO(stage 2): detector, scale
//!   quantizer, formant-preserving shifter (docs/arturia-mix-vocals-pesquisa.md, section 4).
//! - DYNAMICS: COMPRESS, one knob, over `lm_dsp::compressor::CompressorPlugin` with three characters (field
//!   `character`: natural, aggressive, hard) and an automatic make-up (half of the gain reduction at -14 dBFS) plus
//!   MAKE UP (+-6 dB); then a de-esser (a Linkwitz-Riley split at the TUNE frequency, the band over it gains down
//!   as its level goes over a threshold set by DE-ESS, at most 18 dB x DE-ESS) with the `voice` field (female, male: the
//!   male voice's sibilance sits a third lower, so the split is at 3/4 of the frequency).
//! - TONE: cookbook bands on `lm_dsp::rbj::StereoBiquad` (the shapes of `lm_dsp::eq`) with FOCUS, BODY and AIR (+-100 % = +-6 dB at the profile's own frequencies and widths)
//!   and the three voicings of the field `profile` (vintage, classic, modern: fixed curve sets in this one engine).
//! - POLISH: the exciter in parallel: the voice over BRIGHT FREQ through a tube curve (`lm_dsp::character::Colour`),
//!   added by BRIGHT. TODO(stage 2): the dynamic-EQ SMOOTH.
//! - FX: DRIVE, a saturator (`lm_dsp::character::Stage`, 2x oversampled, the field `drive_kind`: tube, transformer,
//!   tape, diode; its delay of 4 samples is the unit's latency, the dry side is delayed the same), and DOUBLE, two
//!   detuned, slowly moving copies of the voice, one on each side.
//! - SPACE: a delay (`lm_dsp::modulation_effects::MonoDelay` on each side, the right one a little longer by WIDTH),
//!   whose return has its own high- and low-pass and goes, by DELAY TO REVERB, into the reverb
//!   (`lm_dsp::reverb_sc::ReverbSc`, DECAY on its size, a PREDELAY ahead, a high- and a low-pass on its return, and a
//!   DUCKER: an envelope follower on the dry voice that turns the reverb's return down while the voice sings).
//! - OUTPUT: +-24 dB.
//!
//! Every knob glides (the engine's 20 ms steps, [`Knobs`]), and the modules' fades and gains are ramped across each
//! piece, so nothing zippers. The choices are fields: a changed one builds the unit again and the new one adopts the
//! old one's sound.
//!
//! Latency: 4 samples, the saturator's oversampling (the dry side of the FX module and every parallel path of the
//! unit is in step with it); a test measures it.
//!
//! State, version 1: parameters in the schema; fields `character` (`natural`), `profile` (`classic`), `voice`
//! (`female`), `driveKind` (`tube`).

use lm_base::Result;
use lm_dsp::character::{Colour, Stage, db};
use lm_dsp::compressor::{CompressorPlugin, CompressorPluginSettings};
use lm_dsp::dynamics::{ChannelGate, DBU_TO_DBFS, GateMode, GateSettings};
use lm_dsp::math::TanhTable;
use lm_dsp::modulation_effects::MonoDelay;
use lm_dsp::oversampling::round_trip_latency;
use lm_dsp::rbj::StereoBiquad;
use lm_dsp::reverb_sc::{ReverbSc, ReverbScSettings};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, starts_step};

pub const ID: &str = "vocalchain";

// The parameters, in the schema's order
const OUTPUT: usize = 0;
const IN_ON: usize = 1;
const IN_GAIN: usize = 2;
const HPF_ON: usize = 3;
const HPF: usize = 4;
const DENOISE: usize = 5;
const DENOISE_THR: usize = 6;
const DYN_ON: usize = 7;
const COMPRESS: usize = 8;
const MAKEUP: usize = 9;
const DEESS: usize = 10;
const DEESS_FREQ: usize = 11;
const TONE_ON: usize = 12;
const FOCUS: usize = 13;
const BODY: usize = 14;
const AIR: usize = 15;
const POLISH_ON: usize = 16;
const BRIGHT: usize = 17;
const BRIGHT_FREQ: usize = 18;
const FX_ON: usize = 19;
const DRIVE: usize = 20;
const DOUBLE: usize = 21;
const SPACE_ON: usize = 22;
const DELAY_MIX: usize = 23;
const DELAY_TIME: usize = 24;
const DELAY_FB: usize = 25;
const DELAY_WIDTH: usize = 26;
const DELAY_TO_REVERB: usize = 27;
const DELAY_HPF: usize = 28;
const DELAY_LPF: usize = 29;
const REVERB_MIX: usize = 30;
const REVERB_DECAY: usize = 31;
const REVERB_PREDELAY: usize = 32;
const REVERB_HPF: usize = 33;
const REVERB_LPF: usize = 34;
const DUCK: usize = 35;
const DUCK_RELEASE: usize = 36;
const N: usize = 37;

const KEYS: [&str; N] = [
    "output",
    "inOn",
    "inGain",
    "hpfOn",
    "hpf",
    "denoise",
    "denoiseThreshold",
    "dynOn",
    "compress",
    "makeUp",
    "deEss",
    "deEssFreq",
    "toneOn",
    "focus",
    "body",
    "air",
    "polishOn",
    "bright",
    "brightFreq",
    "fxOn",
    "drive",
    "double",
    "spaceOn",
    "delayMix",
    "delayTime",
    "delayFeedback",
    "delayWidth",
    "delayToReverb",
    "delayHpf",
    "delayLpf",
    "reverbMix",
    "reverbDecay",
    "reverbPredelay",
    "reverbHpf",
    "reverbLpf",
    "duck",
    "duckRelease",
];

/// The compressor's three characters
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    Natural,
    Aggressive,
    Hard,
}

const CHARACTER_KEYS: [&str; 3] = ["natural", "aggressive", "hard"];

impl Character {
    pub fn from_key(key: &str) -> Option<Character> {
        match key {
            "natural" => Some(Character::Natural),
            "aggressive" => Some(Character::Aggressive),
            "hard" => Some(Character::Hard),
            _ => None,
        }
    }

    /// (the ratio at the full COMPRESS, attack ms, release ms, knee dB, RMS window ms, peak detector)
    fn voicing(self) -> (f32, f32, f32, f32, f32, bool) {
        match self {
            Character::Natural => (3.0, 12.0, 140.0, 10.0, 8.0, false),
            Character::Aggressive => (6.0, 4.0, 70.0, 4.0, 2.0, false),
            Character::Hard => (12.0, 0.8, 40.0, 1.5, 0.0, true),
        }
    }
}

/// The tone's three voicings
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Vintage,
    Classic,
    Modern,
}

const PROFILE_KEYS: [&str; 3] = ["vintage", "classic", "modern"];

impl Profile {
    pub fn from_key(key: &str) -> Option<Profile> {
        match key {
            "vintage" => Some(Profile::Vintage),
            "classic" => Some(Profile::Classic),
            "modern" => Some(Profile::Modern),
            _ => None,
        }
    }

    fn curves(self) -> Curves {
        match self {
            // warm: the body low and wide, the focus lower, the air a broad shelf, a little weight, the very top rolled off
            Profile::Vintage => Curves {
                body: (200.0, 1.8, 5.0),
                focus: (2800.0, 1.5, 5.0),
                air: (8000.0, 0.5, 5.0),
                weight: 1.2,
                mud: 0.0,
                roll_off: true,
            },
            Profile::Classic => Curves {
                body: (250.0, 1.4, 6.0),
                focus: (3500.0, 1.2, 6.0),
                air: (10_000.0, 0.6, 6.0),
                weight: 0.0,
                mud: 0.0,
                roll_off: false,
            },
            // clean: narrower, higher, a little of the low-mid mud already out, an open air
            Profile::Modern => Curves {
                body: (160.0, 1.0, 4.0),
                focus: (4500.0, 1.0, 6.0),
                air: (14_000.0, 0.7, 8.0),
                weight: 0.0,
                mud: -1.5,
                roll_off: false,
            },
        }
    }
}

/// A voicing: (Hz, width in octaves or the shelf's Q, the most dB at 100 %) of the three macros, the static weight
/// (a low shelf at 100 Hz, dB), the static mud cut (a peak at 400 Hz, dB) and the top's roll-off (a 16 kHz low-pass)
#[derive(Clone, Copy)]
struct Curves {
    body: (f32, f32, f32),
    focus: (f32, f32, f32),
    air: (f32, f32, f32),
    weight: f32,
    mud: f32,
    roll_off: bool,
}

/// The voice (the de-esser's range)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Female,
    Male,
}

const VOICE_KEYS: [&str; 2] = ["female", "male"];

impl Voice {
    pub fn from_key(key: &str) -> Option<Voice> {
        match key {
            "female" => Some(Voice::Female),
            "male" => Some(Voice::Male),
            _ => None,
        }
    }
}

const DRIVE_KEYS: [&str; 4] = ["tube", "transformer", "tape", "diode"];

fn drive_colour(key: &str) -> Option<Colour> {
    match key {
        "tube" => Some(Colour::Tube),
        "transformer" => Some(Colour::Transformer),
        "tape" => Some(Colour::Tape),
        "diode" => Some(Colour::Diode),
        _ => None,
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.vocalchain.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let on = |key: &'static str, def: f64| ParamSpec::new(key, 0.0, 1.0, def).scale(Scale::Stepped);
    let pct = |key: &'static str, def: f64| ParamSpec::new(key, 0.0, 100.0, def).unit("%");
    let bi = |key: &'static str| ParamSpec::new(key, -100.0, 100.0, 0.0).unit("%");
    let hz = |key: &'static str, lo: f64, hi: f64, def: f64| ParamSpec::new(key, lo, hi, def).scale(Scale::Log).unit("Hz");
    let params = vec![
        ParamSpec::new("output", -24.0, 24.0, 0.0).unit("dB"),
        on("inOn", 1.0),
        ParamSpec::new("inGain", -24.0, 24.0, 0.0).unit("dB"),
        on("hpfOn", 1.0),
        hz("hpf", 20.0, 400.0, 80.0),
        pct("denoise", 0.0),
        ParamSpec::new("denoiseThreshold", -70.0, -20.0, -50.0).unit("dBFS"),
        on("dynOn", 1.0),
        pct("compress", 35.0),
        ParamSpec::new("makeUp", -6.0, 6.0, 0.0).unit("dB"),
        pct("deEss", 30.0),
        hz("deEssFreq", 2000.0, 8000.0, 4000.0),
        on("toneOn", 1.0),
        bi("focus"),
        bi("body"),
        bi("air"),
        on("polishOn", 1.0),
        pct("bright", 20.0),
        hz("brightFreq", 2000.0, 12_000.0, 5000.0),
        on("fxOn", 0.0),
        pct("drive", 30.0),
        pct("double", 25.0),
        on("spaceOn", 1.0),
        pct("delayMix", 0.0),
        ParamSpec::new("delayTime", 2.0, 2000.0, 250.0).scale(Scale::Log).unit("ms"),
        ParamSpec::new("delayFeedback", 0.0, 95.0, 30.0).unit("%"),
        pct("delayWidth", 30.0),
        pct("delayToReverb", 0.0),
        hz("delayHpf", 20.0, 2000.0, 200.0),
        hz("delayLpf", 1000.0, 20_000.0, 6000.0),
        pct("reverbMix", 15.0),
        pct("reverbDecay", 50.0),
        ParamSpec::new("reverbPredelay", 0.0, 200.0, 20.0).unit("ms"),
        hz("reverbHpf", 20.0, 1000.0, 150.0),
        hz("reverbLpf", 1000.0, 20_000.0, 8000.0),
        pct("duck", 40.0),
        ParamSpec::new("duckRelease", 25.0, 2000.0, 300.0).scale(Scale::Log).unit("ms"),
    ];
    debug_assert_eq!(params.len(), N);
    let mut schema = NodeSchema::new("plugin:vocalchain", 1);
    for p in params {
        schema = schema.param(p);
    }
    vec![
        schema
            .field(FieldSpec::choice("character", &CHARACTER_KEYS, "natural"))
            .field(FieldSpec::choice("profile", &PROFILE_KEYS, "classic"))
            .field(FieldSpec::choice("voice", &VOICE_KEYS, "female"))
            .field(FieldSpec::choice("driveKind", &DRIVE_KEYS, "tube")),
    ]
}

/// The fade of a module (s): its ON switch ramps in this time (shorter than the knobs' 20 ms glide, in whose
/// 4-frame steps the engine cuts the pieces while a switch is turned: the fade is the same for any way the host cut
/// its blocks)
const FADE: f32 = 0.010;
/// The latency, samples: the saturator's oversampled round trip
pub const LATENCY: usize = round_trip_latency(1) as usize;
/// Of the compressor's make-up: the level at which the automatic make-up makes up for the reduction (dBFS)
const MAKEUP_REF: f32 = -14.0;
const MAX_DELAY_S: f32 = 2.4;
const MAX_PREDELAY_S: f32 = 0.2;
const DOUBLE_S: f32 = 0.06;

// ---------------------------------------------------------------------------------------------------------------
// Small parts. Nothing here depends on how the host cut its blocks: what moves, moves per sample (a smoother, a
// fade), and what is worked out from the knobs is worked out from step-constant values.

/// A two-pole Butterworth section on both sides
#[derive(Clone, Copy, Default)]
struct Sec {
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
    hz: f32,
}

impl Sec {
    fn set(&mut self, hz: f32, rate: f32, high: bool) {
        if hz == self.hz {
            return;
        }
        self.hz = hz;
        let (a, b) = rbj(if high { Shape::High } else { Shape::Low }, rate, hz, std::f32::consts::FRAC_1_SQRT_2, 0.0);
        self.a = a;
        self.b = b;
    }

    #[inline]
    fn run(&mut self, x: f32, ch: usize) -> f32 {
        let z = &mut self.z[ch];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        // (a decaying tail must not become a denormal)
        if z[0].abs() < 1e-20 {
            z[0] = 0.0;
        }
        if z[1].abs() < 1e-20 {
            z[1] = 0.0;
        }
        y
    }

    fn clear(&mut self) {
        self.z = [[0.0; 2]; 2];
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    High,
    Low,
    LowShelf,
    HighShelf,
    /// `q` is the bandwidth in octaves
    Peak,
}

/// The cookbook's filters: (a1, a2), (b0, b1, b2), normalised
fn rbj(shape: Shape, rate: f32, hz: f32, q: f32, gain_db: f32) -> ([f32; 2], [f32; 3]) {
    let w0 = std::f32::consts::TAU * (hz / rate).clamp(1e-4, 0.49);
    let (s, c) = (w0.sin(), w0.cos());
    let a = 10f32.powf(gain_db / 40.0);
    let (b0, b1, b2, a0, a1, a2) = match shape {
        Shape::High => {
            let al = s / (2.0 * q);
            ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al)
        }
        Shape::Low => {
            let al = s / (2.0 * q);
            ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al)
        }
        Shape::Peak => {
            let al = s * (std::f32::consts::LN_2 / 2.0 * q * w0 / s).sinh();
            (1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a)
        }
        Shape::LowShelf => {
            let beta = 2.0 * a.sqrt() * (s / (2.0 * q));
            (
                a * ((a + 1.0) - (a - 1.0) * c + beta),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - beta),
                (a + 1.0) + (a - 1.0) * c + beta,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - beta,
            )
        }
        Shape::HighShelf => {
            let beta = 2.0 * a.sqrt() * (s / (2.0 * q));
            (
                a * ((a + 1.0) + (a - 1.0) * c + beta),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - beta),
                (a + 1.0) - (a - 1.0) * c + beta,
                2.0 * ((a - 1.0) - (a + 1.0) * c),
                (a + 1.0) - (a - 1.0) * c - beta,
            )
        }
    };
    ([a1 / a0, a2 / a0], [b0 / a0, b1 / a0, b2 / a0])
}

/// One EQ band: a cookbook filter on `lm_dsp::rbj::StereoBiquad`, switched on and off by its settings
#[derive(Clone, Copy)]
struct Band {
    bq: StereoBiquad,
    shape: Shape,
    on: bool,
    key: [f32; 3],
}

impl Band {
    fn new(shape: Shape) -> Self {
        Self { bq: StereoBiquad::default(), shape, on: false, key: [f32::NAN; 3] }
    }

    /// `None` is off
    fn set(&mut self, rate: f32, to: Option<(f32, f32, f32)>) {
        match to {
            None => self.on = false,
            Some((hz, q, gain)) => {
                if !self.on {
                    self.bq.clear();
                    self.on = true;
                }
                if self.key != [hz, q, gain] {
                    self.key = [hz, q, gain];
                    let (a, b) = rbj(self.shape, rate, hz, q, gain);
                    self.bq.set_coefficients(a[0], a[1], b[0], b[1], b[2]);
                }
            }
        }
    }

    #[inline]
    fn run(&mut self, frame: &mut [f32; 2]) {
        if self.on {
            frame[0] = self.bq.process(frame[0], 0);
            frame[1] = self.bq.process(frame[1], 1);
        }
    }

    fn clear(&mut self) {
        self.bq.clear();
    }
}

/// A delay line read at a fractional delay (linear interpolation), one side
#[derive(Clone)]
struct Tap {
    buf: Vec<f32>,
    pos: usize,
}

impl Tap {
    fn new(seconds: f32, rate: f32) -> Self {
        Self { buf: vec![0.0; (seconds * rate) as usize + 4], pos: 0 }
    }

    /// Writes `x`, reads `delay` samples back
    #[inline]
    fn run(&mut self, x: f32, delay: f32) -> f32 {
        let len = self.buf.len();
        self.buf[self.pos] = x;
        let d = delay.clamp(0.0, (len - 2) as f32);
        let whole = d as usize;
        let frac = d - whole as f32;
        let a = self.buf[(self.pos + len - whole) % len];
        let b = self.buf[(self.pos + len - whole - 1) % len];
        self.pos = (self.pos + 1) % len;
        a + (b - a) * frac
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }
}

/// One module's fade: 1 when it is on, 0 when off, ramped sample by sample
#[derive(Clone, Copy)]
struct Fade {
    g: f32,
}

impl Fade {
    #[inline]
    fn tick(&mut self, on: bool, step: f32) -> f32 {
        self.g = if on { (self.g + step).min(1.0) } else { (self.g - step).max(0.0) };
        self.g
    }
}

/// A one-pole smoother of a gain (per sample)
#[derive(Clone, Copy)]
struct Smooth {
    v: f32,
}

impl Smooth {
    #[inline]
    fn to(&mut self, target: f32, k: f32) -> f32 {
        self.v += (target - self.v) * k;
        self.v
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The modules

/// The de-esser: the band over TUNE gains down as it passes a threshold
#[derive(Clone)]
struct DeEss {
    low: [Sec; 2],
    high: [Sec; 2],
    env: f32,
    /// The reduction last applied, dB
    gr: f32,
}

impl DeEss {
    fn new() -> Self {
        Self { low: [Sec::default(); 2], high: [Sec::default(); 2], env: 0.0, gr: 0.0 }
    }

    fn process(&mut self, frames: &mut [[f32; 2]], amount: f32, hz: f32, rate: f32) {
        for s in &mut self.low {
            s.set(hz, rate, false);
        }
        for s in &mut self.high {
            s.set(hz, rate, true);
        }
        let threshold = -18.0 - 24.0 * amount;
        let depth = 18.0 * amount;
        let attack = 1.0 - (-1.0 / (0.0003 * rate)).exp();
        let release = 1.0 - (-1.0 / (0.06 * rate)).exp();
        for frame in frames.iter_mut() {
            let mut lo = [0.0f32; 2];
            let mut hi = [0.0f32; 2];
            for ch in 0..2 {
                let l0 = self.low[0].run(frame[ch], ch);
                lo[ch] = self.low[1].run(l0, ch);
                let h0 = self.high[0].run(frame[ch], ch);
                hi[ch] = self.high[1].run(h0, ch);
            }
            let level = hi[0].abs().max(hi[1].abs());
            self.env += (level - self.env) * if level > self.env { attack } else { release };
            let down = (20.0 * self.env.max(1e-9).log10() - threshold).clamp(0.0, depth);
            self.gr = down;
            let gain = db(-down);
            for ch in 0..2 {
                frame[ch] = lo[ch] + hi[ch] * gain;
            }
        }
    }

    fn clear(&mut self) {
        self.low.iter_mut().chain(self.high.iter_mut()).for_each(Sec::clear);
        self.env = 0.0;
    }
}

/// The exciter: the voice over a frequency through a tube curve, added
#[derive(Clone)]
struct Exciter {
    hp: [Sec; 2],
    dc_x: [f32; 2],
    dc_y: [f32; 2],
}

impl Exciter {
    fn new() -> Self {
        Self { hp: [Sec::default(); 2], dc_x: [0.0; 2], dc_y: [0.0; 2] }
    }

    /// `amount` is the share added, a value for each frame
    fn process(&mut self, frames: &mut [[f32; 2]], amount: &[f32], hz: f32, rate: f32) {
        // (the tube curve's table is built at the build, never here)
        let tab = TanhTable::get();
        for s in &mut self.hp {
            s.set(hz, rate, true);
        }
        const K: f32 = 6.0;
        for (frame, &a) in frames.iter_mut().zip(amount) {
            for ch in 0..2 {
                let h0 = self.hp[0].run(frame[ch], ch);
                let h = self.hp[1].run(h0, ch);
                let y = Colour::Tube.shape_fast(tab, h * K) / K;
                // (the curve's lopsidedness leaves an offset: a one-pole blocker takes it)
                let blocked = y - self.dc_x[ch] + 0.995 * self.dc_y[ch];
                self.dc_x[ch] = y;
                self.dc_y[ch] = if blocked.abs() < 1e-20 { 0.0 } else { blocked };
                frame[ch] += a * blocked;
            }
        }
    }

    fn clear(&mut self) {
        self.hp.iter_mut().for_each(Sec::clear);
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
    }
}

/// FX: the saturator and the doubler
struct Fx {
    stage: Stage,
    /// The dry side, delayed as the saturator is
    ring: [[f32; 2]; LATENCY],
    ring_pos: usize,
    tap: [Tap; 2],
    phase: [f32; 2],
}

impl Fx {
    fn new(colour: Colour, rate: f32) -> Self {
        Self {
            stage: Stage::new(colour, 14.0, rate),
            ring: [[0.0; 2]; LATENCY],
            ring_pos: 0,
            tap: [Tap::new(DOUBLE_S, rate), Tap::new(DOUBLE_S, rate)],
            phase: [0.0, 0.37],
        }
    }

    /// `g` is the module's fade, a value for each frame; `run`: whether the saturator is run (it must be while the
    /// module is, or fading)
    fn process(&mut self, frames: &mut [[f32; 2]], drive: f32, double: f32, g: &[f32], run: bool, rate: f32) {
        let n = frames.len();
        let mut wet = [[0.0f32; 2]; GRID];
        wet[..n].copy_from_slice(frames);
        if run {
            self.stage.process(&mut wet[..n], db(6.0 + 12.0 * drive));
        }
        let (r1, r2) = (0.31 / rate, 0.47 / rate);
        for i in 0..n {
            // the dry side, LATENCY samples late
            let dry = self.ring[self.ring_pos];
            self.ring[self.ring_pos] = frames[i];
            self.ring_pos = (self.ring_pos + 1) % LATENCY;
            let a = g[i];
            let mix = (drive * 2.0).min(1.0) * a;
            let x = [dry[0] + mix * (wet[i][0] - dry[0]), dry[1] + mix * (wet[i][1] - dry[1])];
            // the doubler: two copies of the mono voice, each on a side, slowly moving
            let m = 0.5 * (x[0] + x[1]);
            self.phase[0] = (self.phase[0] + r1).fract();
            self.phase[1] = (self.phase[1] + r2).fract();
            let d_l = (0.018 + 0.0015 * (std::f32::consts::TAU * self.phase[0]).sin()) * rate;
            let d_r = (0.026 + 0.0018 * (std::f32::consts::TAU * self.phase[1]).sin()) * rate;
            let v = [self.tap[0].run(m, d_l), self.tap[1].run(m, d_r)];
            let amount = 0.7 * double * a;
            frames[i] = [x[0] + amount * v[0], x[1] + amount * v[1]];
        }
    }

    fn clear(&mut self) {
        self.stage.reset();
        self.ring = [[0.0; 2]; LATENCY];
        self.clear_voices();
    }

    /// The doubler's copies are forgotten when the module has faded out (the saturator and the latency ring stay)
    fn clear_voices(&mut self) {
        self.tap.iter_mut().for_each(Tap::clear);
    }
}

/// SPACE: the delay, the reverb and the ducker
struct Space {
    delay: [MonoDelay; 2],
    d_hp: Sec,
    d_lp: Sec,
    pre: [Tap; 2],
    reverb: ReverbSc,
    r_hp: Sec,
    r_lp: Sec,
    duck_env: f32,
    duck_gain: f32,
    /// The ducker's reduction last applied, dB
    duck_gr: f32,
}

impl Space {
    fn new(rate: f32) -> Self {
        Self {
            delay: [MonoDelay::new(MAX_DELAY_S, rate), MonoDelay::new(MAX_DELAY_S, rate)],
            d_hp: Sec::default(),
            d_lp: Sec::default(),
            pre: [Tap::new(MAX_PREDELAY_S, rate), Tap::new(MAX_PREDELAY_S, rate)],
            reverb: ReverbSc::new(rate),
            r_hp: Sec::default(),
            r_lp: Sec::default(),
            duck_env: 0.0,
            duck_gain: 1.0,
            duck_gr: 0.0,
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]], k: &Knobs<N>, g: &[f32], rate: f32) {
        let n = frames.len();
        let (d_mix, r_mix) = (k.get(DELAY_MIX) / 100.0, k.get(REVERB_MIX) / 100.0);
        let to_reverb = k.get(DELAY_TO_REVERB) / 100.0;
        let time = k.get(DELAY_TIME) * 0.001 * rate;
        let width = k.get(DELAY_WIDTH) / 100.0;
        let feedback = (k.get(DELAY_FB) / 100.0).min(0.95);
        let longest = MAX_DELAY_S * rate - 1.0;
        for line in &mut self.delay {
            line.set_feedback(feedback);
        }
        self.delay[0].set_length(time.min(longest));
        self.delay[1].set_length((time * (1.0 + 0.12 * width)).min(longest));
        self.d_hp.set(k.get(DELAY_HPF), rate, true);
        self.d_lp.set(k.get(DELAY_LPF), rate, false);
        self.r_hp.set(k.get(REVERB_HPF), rate, true);
        self.r_lp.set(k.get(REVERB_LPF), rate, false);
        let pre = k.get(REVERB_PREDELAY) * 0.001 * rate;
        // DECAY 0..100 % on the reverb's feedback: 0.70 (a short room) to 0.985 (a long hall)
        let size = 0.70 + 0.285 * k.get(REVERB_DECAY) / 100.0;
        let duck = k.get(DUCK) / 100.0;
        let attack = 1.0 - (-1.0 / (0.005 * rate)).exp();
        let release = 1.0 - (-1.0 / (k.get(DUCK_RELEASE) * 0.001 * rate)).exp();
        let follow = 1.0 - (-1.0 / (0.01 * rate)).exp();

        let mut dret = [[0.0f32; 2]; GRID];
        let mut rin = [[0.0f32; 2]; GRID];
        let mut envelope = [0.0f32; GRID];
        for i in 0..n {
            let x = frames[i];
            // the ducker's follower: the dry voice's level
            let level = 0.5 * (x[0].abs() + x[1].abs());
            self.duck_env += (level - self.duck_env) * if level > self.duck_env { attack } else { release };
            envelope[i] = self.duck_env;
            for ch in 0..2 {
                let mut d = x[ch];
                self.delay[ch].tick(&mut d);
                let d0 = self.d_hp.run(d, ch);
                let d = self.d_lp.run(d0, ch);
                dret[i][ch] = d;
                rin[i][ch] = self.pre[ch].run(x[ch] + to_reverb * d, pre);
            }
        }
        self.reverb.process(&mut rin[..n], &ReverbScSettings { input_gain: -3.0, size, color: 12_000.0, output_gain: 0.0 });
        for i in 0..n {
            // the ducker: the reverb's return is turned down while the voice is loud
            let env_db = 20.0 * envelope[i].max(1e-9).log10();
            let down = duck * ((env_db + 50.0) * 0.5).clamp(0.0, 18.0);
            self.duck_gr = down;
            self.duck_gain += (db(-down) - self.duck_gain) * follow;
            for ch in 0..2 {
                let r0 = self.r_hp.run(rin[i][ch], ch);
                let r = self.r_lp.run(r0, ch);
                frames[i][ch] += g[i] * (d_mix * dret[i][ch] + r_mix * self.duck_gain * r * 2.0);
            }
        }
    }

    fn clear(&mut self) {
        self.delay.iter_mut().for_each(MonoDelay::clear);
        self.pre.iter_mut().for_each(Tap::clear);
        self.reverb.reset();
        self.d_hp.clear();
        self.d_lp.clear();
        self.r_hp.clear();
        self.r_lp.clear();
        self.duck_env = 0.0;
        self.duck_gain = 1.0;
    }
}

/// TONE: a low shelf (the profile's weight), three peaks (body, focus, the mud cut), a high shelf (air), a low-pass
/// (the vintage roll-off)
struct Tone {
    weight: Band,
    peaks: [Band; 3],
    air: Band,
    roll_off: Band,
}

impl Tone {
    fn new() -> Self {
        Self {
            weight: Band::new(Shape::LowShelf),
            peaks: [Band::new(Shape::Peak), Band::new(Shape::Peak), Band::new(Shape::Peak)],
            air: Band::new(Shape::HighShelf),
            roll_off: Band::new(Shape::Low),
        }
    }

    fn clear(&mut self) {
        self.weight.clear();
        self.peaks.iter_mut().for_each(Band::clear);
        self.air.clear();
        self.roll_off.clear();
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The chain

const M_IN: usize = 0;
const M_DYN: usize = 1;
const M_TONE: usize = 2;
const M_POLISH: usize = 3;
const M_FX: usize = 4;
const M_SPACE: usize = 5;
const MODULES: [usize; 6] = [IN_ON, DYN_ON, TONE_ON, POLISH_ON, FX_ON, SPACE_ON];

struct Chain {
    knobs: Knobs<N>,
    rate: f32,
    character: Character,
    profile: Profile,
    voice: Voice,
    fade: [Fade; 6],
    /// The fades as the last step of the glide saw them (what the serial modules work from)
    g_ctl: [f32; 6],
    in_gain: Smooth,
    out_gain: Smooth,
    hp: Band,
    gate: ChannelGate,
    gate_set: (f32, f32),
    comp: CompressorPlugin,
    ds: DeEss,
    tone: Tone,
    exciter: Exciter,
    fx: Fx,
    space: Space,
}

impl Chain {
    fn new(knobs: Knobs<N>, character: Character, profile: Profile, voice: Voice, colour: Colour, rate: f32) -> Self {
        TanhTable::get();
        let fades: [f32; 6] = core::array::from_fn(|m| if knobs.target(MODULES[m]) >= 0.5 { 1.0 } else { 0.0 });
        Self {
            in_gain: Smooth { v: db(knobs.target(IN_GAIN)) },
            out_gain: Smooth { v: db(knobs.target(OUTPUT)) },
            knobs,
            rate,
            character,
            profile,
            voice,
            fade: fades.map(|g| Fade { g }),
            g_ctl: fades,
            hp: Band::new(Shape::High),
            gate: ChannelGate::new(rate),
            gate_set: (f32::NAN, f32::NAN),
            comp: CompressorPlugin::new(rate),
            ds: DeEss::new(),
            tone: Tone::new(),
            exciter: Exciter::new(),
            fx: Fx::new(colour, rate),
            space: Space::new(rate),
        }
    }

    fn input(&mut self, frames: &mut [[f32; 2]], g: f32) {
        let k = &self.knobs;
        let smooth = 1.0 - (-1.0 / (0.003 * self.rate)).exp();
        // the trim
        let target = db(k.get(IN_GAIN) * g);
        for f in frames.iter_mut() {
            let a = self.in_gain.to(target, smooth);
            f[0] *= a;
            f[1] *= a;
        }
        // (a faded module sweeps its high-pass down to 20 Hz, where it does nothing, before it is dropped)
        let f = 20.0 + (k.get(HPF) - 20.0) * g;
        self.hp.set(self.rate, if k.on(HPF_ON) && g > 0.0 { Some((f, std::f32::consts::FRAC_1_SQRT_2, 0.0)) } else { None });
        for f in frames.iter_mut() {
            self.hp.run(f);
        }
        let denoise = k.get(DENOISE) / 100.0 * g;
        if denoise > 0.0005 {
            let range = 20.0 * denoise;
            let thr = k.get(DENOISE_THR) - DBU_TO_DBFS;
            if (range, thr) != self.gate_set {
                self.gate_set = (range, thr);
                self.gate.begin(GateSettings::from_mode(thr, range, GateMode::Expander));
            }
            for f in frames.iter_mut() {
                let a = self.gate.gain(f[0], f[1]);
                f[0] *= a;
                f[1] *= a;
            }
        }
    }

    fn dynamics(&mut self, frames: &mut [[f32; 2]], g: f32) {
        let k = &self.knobs;
        let c = (k.get(COMPRESS) / 100.0 * g).clamp(0.0, 1.0);
        let (rmax, attack, release, knee, rms, peak) = self.character.voicing();
        let threshold = -8.0 - 30.0 * c;
        let ratio = 1.0 + (rmax - 1.0) * c;
        // the automatic make-up: most of what the compressor takes off a voice at MAKEUP_REF
        let reduction = (MAKEUP_REF - threshold).max(0.0) * (1.0 - 1.0 / ratio);
        let s = CompressorPluginSettings {
            threshold,
            ratio,
            attack,
            release,
            knee,
            rms,
            peak_mode: peak,
            out_gain: 0.8 * reduction + k.get(MAKEUP) * g,
            ..CompressorPluginSettings::default()
        };
        self.comp.process(frames, &s);
        let amount = k.get(DEESS) / 100.0 * g;
        if amount > 0.001 {
            let scale = if self.voice == Voice::Male { 0.75 } else { 1.0 };
            self.ds.process(frames, amount, k.get(DEESS_FREQ) * scale, self.rate);
        }
    }

    fn tone(&mut self, frames: &mut [[f32; 2]], g: f32) {
        let k = &self.knobs;
        let rate = self.rate;
        let c = self.profile.curves();
        let (body, focus, air) = (k.get(BODY) / 100.0 * g, k.get(FOCUS) / 100.0 * g, k.get(AIR) / 100.0 * g);
        let band = |(freq, q, max): (f32, f32, f32), amount: f32| (amount.abs() > 0.004).then_some((freq, q, amount * max));
        let t = &mut self.tone;
        t.peaks[0].set(rate, band(c.body, body));
        t.peaks[1].set(rate, band(c.focus, focus));
        t.peaks[2].set(rate, (c.mud != 0.0).then_some((400.0, 1.2, c.mud * g)));
        t.air.set(rate, band(c.air, air));
        t.weight.set(rate, (c.weight != 0.0).then_some((100.0, 0.6, c.weight * g)));
        // (faded: the roll-off goes up out of the band, then is dropped with the rest)
        t.roll_off.set(rate, (c.roll_off && g > 0.0).then_some((16_000.0 + 4000.0 * (1.0 - g), std::f32::consts::FRAC_1_SQRT_2, 0.0)));
        for f in frames.iter_mut() {
            t.weight.run(f);
            for p in &mut t.peaks {
                p.run(f);
            }
            t.air.run(f);
            t.roll_off.run(f);
        }
    }
}

impl Effect for Chain {
    fn latency(&self) -> u32 {
        LATENCY as u32
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        if n == 0 {
            return;
        }
        let rate = self.rate;
        // the fades, a value for each frame and module
        let step = 1.0 / (FADE * rate);
        let mut ga = [[0.0f32; GRID]; 6];
        let mut prev = [0.0f32; 6];
        for m in 0..6 {
            prev[m] = self.fade[m].g;
            let on = self.knobs.on(MODULES[m]);
            for i in 0..n {
                ga[m][i] = self.fade[m].tick(on, step);
            }
            if starts_step() {
                self.g_ctl[m] = prev[m];
            }
        }
        // the mono voice: the sides' mean, on both sides
        for f in frames.iter_mut() {
            let m = 0.5 * (f[0] + f[1]);
            *f = [m, m];
        }
        let active = |c: &Chain, m: usize| c.g_ctl[m] > 0.0 || ga[m][n - 1] > 0.0;
        if active(self, M_IN) {
            self.input(frames, self.g_ctl[M_IN]);
        }
        if active(self, M_DYN) {
            self.dynamics(frames, self.g_ctl[M_DYN]);
        }
        // PITCH: stage 2; the slot is bypassed and has no parameters
        if active(self, M_TONE) {
            self.tone(frames, self.g_ctl[M_TONE]);
        }
        if active(self, M_POLISH) {
            let bright = self.knobs.get(BRIGHT) / 100.0;
            let mut amount = [0.0f32; GRID];
            for i in 0..n {
                amount[i] = bright * ga[M_POLISH][i];
            }
            let hz = self.knobs.get(BRIGHT_FREQ);
            self.exciter.process(frames, &amount[..n], hz, rate);
        }
        // FX is always run: its dry side carries the latency
        let (drive, double) = (self.knobs.get(DRIVE) / 100.0, self.knobs.get(DOUBLE) / 100.0);
        let fx_run = active(self, M_FX);
        self.fx.process(frames, drive, double, &ga[M_FX][..n], fx_run, rate);
        if fx_run && ga[M_FX][n - 1] == 0.0 {
            self.fx.clear_voices();
        }
        if active(self, M_SPACE) {
            self.space.process(frames, &self.knobs, &ga[M_SPACE][..n], rate);
            if ga[M_SPACE][n - 1] == 0.0 {
                self.space.clear();
            }
        }
        // the output
        let target = db(self.knobs.get(OUTPUT));
        let smooth = 1.0 - (-1.0 / (0.003 * rate)).exp();
        for f in frames.iter_mut() {
            let a = self.out_gain.to(target, smooth);
            f[0] *= a;
            f[1] *= a;
        }
    }

    fn reset(&mut self) {
        self.hp.clear();
        self.gate.reset();
        self.comp.reset();
        self.ds.clear();
        self.tone.clear();
        self.exciter.clear();
        self.fx.clear();
        self.space.clear();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.hp, &mut old.hp);
        std::mem::swap(&mut self.gate, &mut old.gate);
        self.gate_set = (f32::NAN, f32::NAN);
        std::mem::swap(&mut self.comp, &mut old.comp);
        std::mem::swap(&mut self.ds, &mut old.ds);
        std::mem::swap(&mut self.tone, &mut old.tone);
        std::mem::swap(&mut self.exciter, &mut old.exciter);
        // (the saturator's colour is the new one's own; the rest of FX goes on)
        std::mem::swap(&mut self.fx.ring, &mut old.fx.ring);
        std::mem::swap(&mut self.fx.ring_pos, &mut old.fx.ring_pos);
        std::mem::swap(&mut self.fx.tap, &mut old.fx.tap);
        std::mem::swap(&mut self.fx.phase, &mut old.fx.phase);
        std::mem::swap(&mut self.space, &mut old.space);
        self.fade = old.fade;
        self.g_ctl = old.g_ctl;
        self.in_gain = old.in_gain;
        self.out_gain = old.out_gain;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let character = view.choice("character", Character::from_key)?;
    let profile = view.choice("profile", Profile::from_key)?;
    let voice = view.choice("voice", Voice::from_key)?;
    let colour = view.choice("driveKind", drive_colour)?;
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(Chain::new(knobs, character, profile, voice, colour, rate)))
}
