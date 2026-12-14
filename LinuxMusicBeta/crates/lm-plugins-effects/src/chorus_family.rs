//! Chorus family: six chorus and flanger algorithms of the LADSPA sets in one rack unit, each a mode of its own. The
//! unit (its rack face: an eighties BBD chorus pedal in a rack case, with a string-ensemble section) has the six
//! algorithms ported from their C and C++ sources, sample by sample against the compiled originals (tests/chorus_family.rs):
//!
//! - CHORUS (CAPS `ChorusI`, Tim Goetze, GPL): a mono chorus. A delay line read at `t + width × LFO` (cubic
//!   interpolation), the LFO a sine recursion (`DSP::Sine`), with a feedforward and a feedback tap at `t`.
//! - FRACTAL (CAPS `ChorusII`): the same, its LFO a Lorenz attractor (non-periodic drift), low-passed at 30 Hz, and the
//!   feedback path through a +6 dB high shelf at 1 kHz.
//! - STEREO (CAPS `StereoChorusI`): the chorus with two sine LFOs a phase apart (`phase`), one per output.
//! - STEREO FRACTAL (CAPS `StereoChorusII`): the stereo version, a Roessler attractor per output.
//! - MULTIVOICE (swh `multivoiceChorus`, Steve Harris, GPL): up to eight voices, each a tap of the delay line moved by
//!   a law made of sin² windows between random peaks, a period of `1 / LFO rate`, the voices kept out of phase.
//! - TAP (TAP Chorus/Flanger, Tom Szilagyi, GPL): a stereo chorus/flanger: the delay swings with a cosine LFO inside
//!   a base delay, the two sides a phase apart, the wet path high-passed at the contour, dry and wet levels.
//!
//! The mono algorithms (CHORUS, FRACTAL, MULTIVOICE) run one copy per side, every copy seeded alike: a stereo channel
//! gets the same modulation on both sides (a dual mono), and a mono channel's mean is that one signal. The
//! two-input algorithms (STEREO, STEREO FRACTAL) have one input: a stereo channel is summed to `(L + R) / 2` and its two
//! outputs are the stereo spread of that signal. TAP takes the stereo channel as it is.
//!
//! Departures from the originals, each proved against the original or stated:
//! - FRACTAL (CAPS `ChorusII`): the original sets its one tap's LFO rate to `rate × (i × 0.02) / taps` with `i = 0`, so
//!   the single tap's fractal never moved (the knob did nothing). The port uses `(i + 1)`, the rate the stereo version
//!   uses. The A/B of this unit is taken against a rebuild of the CAPS source with that one line changed (the
//!   reference of the FRACTAL cases is that rebuild), so the rest of the algorithm is proven as it is.
//! - STEREO (CAPS `StereoChorusI`): its LFO update is guarded by `rate changed && phase changed`: with the phase knob
//!   at the value it had before, a change of rate was never heard. The port guards with `||`. At the defaults both
//!   changed at the first block, so the sound is the original's. The activation keeps the original's quirk: the LFOs
//!   start at the init values (0.15 Hz, a half turn), and the first block moves them to the knobs.
//! - The delay lines of the CAPS choruses are sized to hold the longest read (40 ms plus 10 ms of width): the original
//!   holds 40 ms in a 2048-sample line, so its reads past 42 ms wrap onto the newest samples. The defaults never reach
//!   that and the A/B is unchanged.
//! - MULTIVOICE: the LADSPA default is one voice, which is no effect at all (the law has no voices, so the output is the
//!   input). The port's default is four voices, a chorus that is heard at the defaults. The A/B sets the originals' four
//!   voices explicitly.
//! - TAP's `Delay` knob is what TAP's code does with it: the line's base delay is `100 - delay` ms (25 gives 75 ms).
//!   It is kept as the plugin defines it.
//! - FRACTAL's feedback is limited to 0 to 0.5 (the knob's range). Its feedback path holds the +6 dB shelf, so the loop
//!   gains twice the feedback at high frequencies: the original diverges to inf and then NaN at a feedback of 1, which
//!   no unit may do. Below 0.5 the port is the original's, sample for sample.
//! - MULTIVOICE: the index of a voice's tap is computed signed (the source's unsigned index wraps below zero; with the
//!   reads behind the pointer that is the first samples of the line, which the mask wraps onto the line).
//! - MULTIVOICE, the read direction (a defect of the source, fixed): the source reads its taps at `write position +
//!   delay base − spread × voice`, which is AHEAD of the write position, so a voice reads the sample written
//!   `line size − (delay base − spread × voice)` frames before: about 160 ms at the defaults, and silent until the line
//!   has filled once (about frame 7700). The delay base then sets the delay only modulo the line. The port reads behind
//!   the write pointer at `delay base − spread × voice` (the delay its label says), so the ensemble sounds from the
//!   first 10 ms. The rest of the source's arithmetic is kept, and the A/B references are the source's own code with
//!   that one index changed (`tests/data/chorusfamily/ab/README`), bit for bit. The port follows the reference's compiled
//!   order (arm64, -ffast-math) in the voice level, the tap position, the cubic, the phase and sin², read from its loop. Pathological settings where the delay
//!   would go under 3 samples are clamped there (no reference reaches them).
//! - TAP's reference is the shipped build with `-ffast-math` (rebuilt from the source with its CMake flags, the rebuild
//!   reproduces the reference's output byte for byte). The port mirrors the operations of that build's arm64 loop, read
//!   from its assembly: the constants it folded (1/44100 in the depth, 512/180 in the phase spread, the delay as
//!   `0.1 - 0.001 × delay`), the frequency increment `freq × 1024 / rate`, the biquad's five products summed pairwise
//!   with the x1 term fused last, the interpolation as `a + rem × (b - a)`, and the high-pass's coefficients from the
//!   single-precision sincosf. Its A/B is bit-exact at the defaults and the flanger settings (residue below -240 dB);
//!   the test holds every mode to -90 dB.
//! - The renormal constant of the CAPS wrapper (±5e-14, flipped every block) is below the resolution of any signal
//!   here and is not ported; the flush-to-zero of the x86 build has no effect on the arm64 reference.
//!
//! The processing follows each original's block: the CAPS choruses ramp their delay time and width over each block (the
//! port ramps over each piece of the grid, which the processor keeps at the block's pieces), and the A/B references
//! are rendered in blocks of 32 frames, the grid (see tests/data/chorusfamily/ab/README).
//!
//! Glides (the coordinator's rule: a continuous control glides over the piece it changed in, `knobs.ramp()`): the
//! levels (blend, feedforward, feedback, the ensemble's output attenuation, TAP's dry and wet) and TAP's delay, depth,
//! phase, frequency and contour glide, per frame. The ensemble's delay base, spread and detune glide too: while they move,
//! the taps read between whole samples (the cubic at a fraction); a steady setting is the source's whole sample exactly
//! (the A/B holds), and a glide ends on the whole sample of its target. Not glided: the ensemble's LFO rate and voices
//! (they set the laws' periods and counts, whole numbers in the source), and the LFO rates of the sines and fractals
//! (their phase is continuous, so a rate change is a change of speed and not a step). A level moved 12 dB while the tone plays steps as the tone does (the test
//! `a_change_while_playing_glides_and_does_not_click`). A glide covers the piece, which the bench cuts at each
//! change, so a 90 dB fade in a few frames is a fast fade and not a glide over a long time (open for the coordinator).
//!
//! Latency: none. Nothing is looked ahead.
//!
//! State, version 1: parameters `monoDelay`, `monoWidth`, `monoRate`, `monoBlend`, `monoFeedforward`, `monoFeedback`
//! (2.5 to 40 ms log, 0.5 to 10 ms, 0 to 5 Hz, 0 to 1 ×3; 5, 1, 1.25, 1, 0.25, 0); `fracDelay`, `fracWidth`, `fracRate`
//! (0 to 1), `fracBlend`, `fracFeedforward`, `fracFeedback` (5, 1, 0.25, 1, 0.25, 0); `stereoDelay`, `stereoWidth`,
//! `stereoRate` (0 to 5 Hz), `stereoPhase` (0 to 1), `stereoBlend`, `stereoFeedforward`, `stereoFeedback` (2.5, 1, 1.25,
//! 1, 1, 0.25, 0); `sfDelay`, `sfWidth`, `sfRate` (0 to 1), `sfBlend`, `sfFeedforward`, `sfFeedback` (11.875, 2.875, 0.25,
//! 1, 0.5, 0); `voices` (1 to 8 whole, 4), `voiceDelayBase` (10 to 40 ms, 10), `voiceSpread` (0 to 2 ms, 0.5),
//! `voiceDetune` (0 to 5 %, 1), `voiceLfoRate` (2 to 30 Hz, 9), `voiceAttenuation` (-20 to 0 dB, 0); `tapFrequency`
//! (0 to 5 Hz, 1.25), `tapPhase` (0 to 180°, 90), `tapDepth` (0 to 100 %, 75), `tapDelay` (0 to 100 ms, 25),
//! `tapContour` (20 to 20000 Hz log, 100), `tapDry`, `tapWet` (-90 to 20 dB, 0); a field `mode` (`chorus`, `fractal`,
//! `stereo`, `stereo_fractal`, `multivoice`, `tap`; `stereo`). A change of mode is a different algorithm: the unit is
//! rebuilt and the old sound is not carried over. The window's live frame: the output's peaks of the left and right
//! sides, two little-endian `f32`.
//!
//! Ported from the LADSPA sources (`legado/plugins/LadspaEffect/caps/{Chorus.cc,Chorus.h,basics.h,dsp/*.h}`,
//! `legado/plugins/LadspaEffect/swh/ladspa/{multivoice_chorus_1201.c,ladspa-util.h}`,
//! `legado/plugins/LadspaEffect/tap/tap-plugins/{tap_chorusflanger.c,tap_utils.h}`). The single precision and double
//! precision of each expression are the originals': the CAPS delay and LFO arithmetic runs in `f64` where the C++
//! does, the `sample_t` (float) stores round where it does.

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, cell_frames, cell_offset, no_ports, put_f32s, raise_peaks, starts_cell};

pub const ID: &str = "chorusfamily";

// The parameters, in the schema's order
const MONO_DELAY: usize = 0;
const MONO_WIDTH: usize = 1;
const MONO_RATE: usize = 2;
const MONO_BLEND: usize = 3;
const MONO_FEEDFORWARD: usize = 4;
const MONO_FEEDBACK: usize = 5;
const FRAC_DELAY: usize = 6;
const FRAC_WIDTH: usize = 7;
const FRAC_RATE: usize = 8;
const FRAC_BLEND: usize = 9;
const FRAC_FEEDFORWARD: usize = 10;
const FRAC_FEEDBACK: usize = 11;
const STEREO_DELAY: usize = 12;
const STEREO_WIDTH: usize = 13;
const STEREO_RATE: usize = 14;
const STEREO_PHASE: usize = 15;
const STEREO_BLEND: usize = 16;
const STEREO_FEEDFORWARD: usize = 17;
const STEREO_FEEDBACK: usize = 18;
const SF_DELAY: usize = 19;
const SF_WIDTH: usize = 20;
const SF_RATE: usize = 21;
const SF_BLEND: usize = 22;
const SF_FEEDFORWARD: usize = 23;
const SF_FEEDBACK: usize = 24;
const VOICES: usize = 25;
const VOICE_DELAY_BASE: usize = 26;
const VOICE_SPREAD: usize = 27;
const VOICE_DETUNE: usize = 28;
const VOICE_LFO_RATE: usize = 29;
const VOICE_ATTENUATION: usize = 30;
const TAP_FREQUENCY: usize = 31;
const TAP_PHASE: usize = 32;
const TAP_DEPTH: usize = 33;
const TAP_DELAY: usize = 34;
const TAP_CONTOUR: usize = 35;
const TAP_DRY: usize = 36;
const TAP_WET: usize = 37;

const KEYS: [&str; 38] = [
    "monoDelay",
    "monoWidth",
    "monoRate",
    "monoBlend",
    "monoFeedforward",
    "monoFeedback",
    "fracDelay",
    "fracWidth",
    "fracRate",
    "fracBlend",
    "fracFeedforward",
    "fracFeedback",
    "stereoDelay",
    "stereoWidth",
    "stereoRate",
    "stereoPhase",
    "stereoBlend",
    "stereoFeedforward",
    "stereoFeedback",
    "sfDelay",
    "sfWidth",
    "sfRate",
    "sfBlend",
    "sfFeedforward",
    "sfFeedback",
    "voices",
    "voiceDelayBase",
    "voiceSpread",
    "voiceDetune",
    "voiceLfoRate",
    "voiceAttenuation",
    "tapFrequency",
    "tapPhase",
    "tapDepth",
    "tapDelay",
    "tapContour",
    "tapDry",
    "tapWet",
];

/// The six algorithms
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Chorus,
    Fractal,
    Stereo,
    StereoFractal,
    Multivoice,
    Tap,
}

impl Mode {
    pub const ALL: [Mode; 6] = [Mode::Chorus, Mode::Fractal, Mode::Stereo, Mode::StereoFractal, Mode::Multivoice, Mode::Tap];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Chorus => "chorus",
            Mode::Fractal => "fractal",
            Mode::Stereo => "stereo",
            Mode::StereoFractal => "stereo_fractal",
            Mode::Multivoice => "multivoice",
            Mode::Tap => "tap",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 6] = ["chorus", "fractal", "stereo", "stereo_fractal", "multivoice", "tap"];

/// The LADSPA defaults (see the header for the two that differ)
pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.chorusfamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    // (a change of mode is a different algorithm: the unit is rebuilt and the old sound is not carried over)
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:chorusfamily", 1)
            .param(ParamSpec::new("monoDelay", 2.5, 40.0, 5.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("monoWidth", 0.5, 10.0, 1.0).unit("ms"))
            .param(ParamSpec::new("monoRate", 0.0, 5.0, 1.25).unit("Hz"))
            .param(ParamSpec::new("monoBlend", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("monoFeedforward", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("monoFeedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("fracDelay", 2.5, 40.0, 5.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("fracWidth", 0.5, 10.0, 1.0).unit("ms"))
            .param(ParamSpec::new("fracRate", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("fracBlend", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("fracFeedforward", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("fracFeedback", 0.0, 0.5, 0.0))
            .param(ParamSpec::new("stereoDelay", 2.5, 40.0, 2.5).unit("ms"))
            .param(ParamSpec::new("stereoWidth", 0.5, 10.0, 1.0).unit("ms"))
            .param(ParamSpec::new("stereoRate", 0.0, 5.0, 1.25).unit("Hz"))
            .param(ParamSpec::new("stereoPhase", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("stereoBlend", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("stereoFeedforward", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("stereoFeedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("sfDelay", 2.5, 40.0, 11.875).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("sfWidth", 0.5, 10.0, 2.875).unit("ms"))
            .param(ParamSpec::new("sfRate", 0.0, 1.0, 0.25))
            .param(ParamSpec::new("sfBlend", 0.0, 1.0, 1.0))
            .param(ParamSpec::new("sfFeedforward", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("sfFeedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("voices", 1.0, 8.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new("voiceDelayBase", 10.0, 40.0, 10.0).unit("ms"))
            .param(ParamSpec::new("voiceSpread", 0.0, 2.0, 0.5).unit("ms"))
            .param(ParamSpec::new("voiceDetune", 0.0, 5.0, 1.0).unit("%"))
            .param(ParamSpec::new("voiceLfoRate", 2.0, 30.0, 9.0).unit("Hz"))
            .param(ParamSpec::new("voiceAttenuation", -20.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new("tapFrequency", 0.0, 5.0, 1.25).unit("Hz"))
            .param(ParamSpec::new("tapPhase", 0.0, 180.0, 90.0).unit("deg"))
            .param(ParamSpec::new("tapDepth", 0.0, 100.0, 75.0).unit("%"))
            .param(ParamSpec::new("tapDelay", 0.0, 100.0, 25.0).unit("ms"))
            .param(ParamSpec::new("tapContour", 20.0, 20000.0, 100.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("tapDry", -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("tapWet", -90.0, 20.0, 0.0).unit("dB"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Stereo.key())),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// The arithmetic of the sources: LIMIT, f_clamp, the cube interpolation, the random numbers, the filters.

const PI: f64 = std::f64::consts::PI;

/// LIMIT(v, l, u) of the sources (and getport's clamp)
fn lim(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// `f_clamp` of swh's ladspa-util.h (the same arithmetic)
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut y = x1 + a + b;
    y -= x2;
    y * 0.5
}

/// `DB_CO` of swh and `db2lin` of TAP: a level in dB as a gain, zero at -90 and under
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10f32.powf(g * 0.05) } else { 0.0 }
}

/// One voice's cubic tap added to the output, in the reference's compiled order (arm64, -ffast-math, read from its loop):
/// the output and the tap's centre sample first, then the polynomial with its fused steps, and the last product fused
fn cube_tap(out: f32, fr: f32, inm1: f32, input: f32, inp1: f32, inp2: f32) -> f32 {
    let half = fr * 0.5;
    let s7 = inp1 - inm1;
    let s16 = inm1 + inm1;
    let s17 = input - inp1;
    let p3 = s17.mul_add(3.0, inp2 - inm1);
    let p2 = inp1.mul_add(4.0, input.mul_add(-5.0, s16)) - inp2;
    let p2c = fr.mul_add(p3, p2);
    let inner = p2c.mul_add(fr, s7);
    half.mul_add(inner, input + out)
}

/// `f_sin_sq` of swh's ladspa-util.h, in the reference's compiled order (arm64, -ffast-math): the Horner steps fused,
/// the last step's constant folded into `angle + angle × (q × angle²)` (one fused product)
fn f_sin_sq(angle: f32) -> f32 {
    let a = angle * angle;
    let mut q = -2.39e-08f32;
    q = q.mul_add(a, 2.7526e-06);
    q = q.mul_add(a, -1.98409e-04);
    q = q.mul_add(a, 8.3333315e-03);
    q = q.mul_add(a, -1.666666664e-01);
    let result = angle.mul_add(q * a, angle);
    result * result
}

/// The platform's `rand()` (Park–Miller, seed 1, checked on the reference platform) and CAPS's `frandom()` over it
#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn new() -> Self {
        Rng(1)
    }

    fn rand(&mut self) -> u32 {
        self.0 = ((u64::from(self.0) * 16807) % 2_147_483_647) as u32;
        self.0
    }

    /// `(float)rand() / (float)RAND_MAX`
    fn frandom(&mut self) -> f32 {
        self.rand() as f32 / 2_147_483_648.0
    }
}

/// CAPS's `DSP::Sine`: a direct form I recursive sine
#[derive(Clone, Copy, Default)]
struct Sine {
    z: usize,
    y: [f64; 2],
    b: f64,
}

impl Sine {
    fn set_f(&mut self, f: f64, fs: f64, phase: f64) {
        self.set_w(f * PI / fs, phase);
    }

    fn set_w(&mut self, w: f64, phase: f64) {
        self.b = 2.0 * w.cos();
        self.y[0] = (phase - w).sin();
        self.y[1] = (phase - w * 2.0).sin();
        self.z = 0;
    }

    fn get(&mut self) -> f64 {
        let mut s = self.b * self.y[self.z];
        self.z ^= 1;
        s -= self.y[self.z];
        self.y[self.z] = s;
        s
    }

    fn phase(&self) -> f64 {
        let x0 = self.y[self.z];
        let x1 = self.b * self.y[self.z] - self.y[self.z ^ 1];
        let phi = x0.asin();
        if x1 < x0 { PI - phi } else { phi }
    }
}

/// CAPS's `DSP::Delay`: a power-of-two ring of samples, read `i` samples back, with the cubic fractional lookup
#[derive(Clone)]
struct Line {
    buf: Vec<f32>,
    mask: usize,
    write: usize,
}

impl Line {
    /// A line holding at least `len` samples
    fn new(len: usize) -> Self {
        let size = len.next_power_of_two();
        Self { buf: vec![0.0; size], mask: size - 1, write: 0 }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
    }

    fn put(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    /// `operator[]`: the sample `i` back
    fn at(&self, i: isize) -> f32 {
        self.buf[((self.write as isize - i) as usize) & self.mask]
    }

    /// `get_cubic`: the sample at the lag `f` (truncated to an integer, the rest interpolated)
    fn cubic(&self, f: f32) -> f32 {
        let n = f as isize;
        let fr = f - n as f32;
        let x_1 = self.at(n - 1);
        let x0 = self.at(n);
        let x1 = self.at(n + 1);
        let x2 = self.at(n + 2);
        let a = (3.0 * (x0 - x1) - x_1 + x2) * 0.5;
        let b = 2.0 * x1 + x_1 - (5.0 * x0 + x2) * 0.5;
        let c = (x1 - x_1) * 0.5;
        x0 + (((a * fr) + b) * fr + c) * fr
    }
}

/// CAPS's `DSP::OnePoleLP`
#[derive(Clone, Copy)]
struct Lp1 {
    a0: f32,
    b1: f32,
    y1: f32,
}

impl Lp1 {
    fn new(fc: f64) -> Self {
        let d = (-2.0 * PI * fc).exp();
        Self { a0: d as f32, b1: (1.0 - d) as f32, y1: 0.0 }
    }

    fn process(&mut self, x: f32) -> f32 {
        self.y1 = self.a0 * x + self.b1 * self.y1;
        self.y1
    }
}

/// CAPS's `DSP::BiQuad` (the coefficients as the RBJ shelf stores them: `a` feedforward, `b` feedback)
#[derive(Clone, Copy)]
struct Bq {
    a: [f32; 3],
    b: [f32; 3],
    h: usize,
    x: [f32; 2],
    y: [f32; 2],
}

impl Bq {
    fn process(&mut self, s: f32) -> f32 {
        let mut z = self.h;
        let mut r = s * self.a[0];
        r += self.a[1] * self.x[z];
        r += self.b[1] * self.y[z];
        z ^= 1;
        r += self.a[2] * self.x[z];
        r += self.b[2] * self.y[z];
        self.y[z] = r;
        self.x[z] = s;
        self.h = z;
        r
    }

    fn reset(&mut self) {
        self.h = 0;
        self.x = [0.0; 2];
        self.y = [0.0; 2];
    }
}

/// CAPS's `DSP::RBJ::HiShelve` (a shelf of `db` dB at `f` cycles per sample, bandwidth `q`), as its `make_direct_I`
fn hi_shelve(f: f64, q: f64, db: f64) -> ([f32; 3], [f32; 3]) {
    let w = 2.0 * PI * f;
    let (sin, cos) = (w.sin(), w.cos());
    let a_amp = 10f64.powf(db * 0.025);
    let beta = ((a_amp * a_amp + 1.0) / q - (a_amp - 1.0) * (a_amp - 1.0)).sqrt();
    let (ap1, am1) = (a_amp + 1.0, a_amp - 1.0);
    let beta_sin = beta * sin;
    let b0 = a_amp * (ap1 + am1 * cos + beta_sin);
    let b1 = -2.0 * a_amp * (am1 + ap1 * cos);
    let b2 = a_amp * (ap1 + am1 * cos - beta_sin);
    let a0 = ap1 - am1 * cos + beta_sin;
    let a1 = 2.0 * (am1 - ap1 * cos);
    let a2 = ap1 - am1 * cos - beta_sin;
    let a0i = 1.0 / a0;
    ([(b0 * a0i) as f32, (b1 * a0i) as f32, (b2 * a0i) as f32], [0.0, (-a1 * a0i) as f32, (-a2 * a0i) as f32])
}

/// The length of a CAPS line: the longest read (40 ms of delay, 10 ms of width) and the cubic's taps
fn line_for(fs: f64) -> usize {
    ((0.040 + 0.010) * fs) as usize + 8
}

// ---------------------------------------------------------------------------------------------------------------------
// The CAPS fractals: the Lorenz and Roessler attractors (CAPS's dsp/Lorenz.h and dsp/Roessler.h).

#[derive(Clone)]
struct Lorenz {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    i: usize,
}

impl Lorenz {
    fn init(h: f64, seed: f32, rng: &mut Rng) -> Self {
        let mut s = Self { x: [0.0; 2], y: [0.0; 2], z: [0.0; 2], h: 0.001, i: 0 };
        s.x[0] = 0.1 + f64::from(seed) - f64::from(rng.frandom()) * 0.1;
        // (progress quickly to a stable system)
        let n = 10000 + ((10000.0f32 * seed) as i32).min(10000);
        for _ in 0..n {
            s.step();
        }
        s.h = h;
        s
    }

    fn set_rate(&mut self, r: f64) {
        let v = r * 0.015;
        self.h = if 0.0000001 > v { 0.0000001 } else { v };
    }

    fn step(&mut self) {
        let (i, j) = (self.i, self.i ^ 1);
        self.x[j] = self.x[i] + self.h * 10.0 * (self.y[i] - self.x[i]);
        self.y[j] = self.y[i] + self.h * (self.x[i] * (28.0 - self.z[i]) - self.y[i]);
        self.z[j] = self.z[i] + self.h * (self.x[i] * self.y[i] - (8.0 / 3.0) * self.z[i]);
        self.i = j;
    }

    fn get(&mut self) -> f32 {
        self.step();
        (0.5 * self.get_y() + self.get_z()) as f32
    }

    fn get_y(&self) -> f64 {
        0.018 * (self.y[self.i] - 0.172)
    }

    fn get_z(&self) -> f64 {
        0.019 * (self.z[self.i] - 25.43)
    }
}

#[derive(Clone)]
struct Roessler {
    x: [f64; 2],
    y: [f64; 2],
    z: [f64; 2],
    h: f64,
    i: usize,
}

impl Roessler {
    fn init(h: f64, seed: f32) -> Self {
        let mut s = Self { x: [0.0; 2], y: [0.0; 2], z: [0.0; 2], h, i: 0 };
        s.x[0] = 0.0001 + 0.0001 * f64::from(seed);
        s.y[0] = 0.0001;
        s.z[0] = 0.0001;
        for _ in 0..5000 {
            s.get();
        }
        s
    }

    fn set_rate(&mut self, r: f64) {
        let v = r * 0.096;
        self.h = if 0.000001 > v { 0.000001 } else { v };
    }

    fn get(&mut self) -> f32 {
        let (i, j) = (self.i, self.i ^ 1);
        self.x[j] = self.x[i] + self.h * (-self.y[i] - self.z[i]);
        self.y[j] = self.y[i] + self.h * (self.x[i] + 0.2 * self.y[i]);
        self.z[j] = self.z[i] + self.h * (0.2 + self.z[i] * (self.x[i] - 5.7));
        self.i = j;
        (self.x[j] * 0.01725 + self.z[j] * 0.015) as f32
    }
}

/// CAPS's `FracTap`: the fractal LFO (a Lorenz and a Roessler, mixed and low-passed at 30 Hz) of one tap
#[derive(Clone)]
struct FracTap {
    f1: Lorenz,
    f2: Roessler,
    lp: Lp1,
}

impl FracTap {
    fn new(fs: f64, rng: &mut Rng) -> Self {
        let lp = Lp1::new(30.0 / fs);
        let s1 = rng.frandom();
        let f1 = Lorenz::init(0.001, s1, rng);
        let s2 = rng.frandom();
        let f2 = Roessler::init(0.001, s2);
        Self { f1, f2, lp }
    }

    fn set_rate(&mut self, r: f32) {
        self.f1.set_rate(f64::from(r) * 0.02);
        self.f2.set_rate(3.3 * f64::from(r) * 0.02);
    }

    fn get(&mut self, d: &Line, t: f64, w: f64) -> f32 {
        let sum = f64::from(self.f1.get()) + 0.3 * f64::from(self.f2.get());
        let m = f64::from(self.lp.process(sum as f32));
        d.cubic((t + w * m) as f32)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The settings of the chorus algorithms, as the knobs give them (raw: each algorithm clamps as its getport did). The
// levels are ramps over the piece: they glide from the value of the last piece to this one.

#[derive(Clone, Copy)]
struct Cp {
    delay: f32,
    width: f32,
    rate: f32,
    phase: f32,
    blend: Ramp,
    ff: Ramp,
    fb: Ramp,
}

/// A level's ramp, clamped to its range as the reference's getport does
fn level(r: Ramp, lo: f32, hi: f32) -> Ramp {
    Ramp { from: lim(r.from, lo, hi), to: lim(r.to, lo, hi) }
}

// ---------------------------------------------------------------------------------------------------------------------
// CAPS ChorusI: the mono chorus (one copy per side).

#[derive(Clone)]
struct ChorusI {
    fs: f64,
    lfo: Sine,
    delay: Line,
    time: f32,
    width: f32,
    rate: f32,
    /// The delay and the width where the cell started
    from: [f64; 2],
}

impl ChorusI {
    /// init, then activate: the LFO at the knob's rate, from phase 0
    fn new(fs: f64, rate: f32) -> Self {
        let mut lfo = Sine::default();
        lfo.set_f(f64::from(rate), fs, 0.0);
        Self { fs, lfo, delay: Line::new(line_for(fs)), time: 0.0, width: 0.0, from: [0.0; 2], rate }
    }

    fn reset(&mut self) {
        self.delay.reset();
    }

    fn run(&mut self, frames: &mut [[f32; 2]], side: usize, p: &Cp) {
        let fs = self.fs;
        let ms = 0.001 * fs;
        // The delay and the width glide over the grid cell, from where the last cell left them (the host's blocks
        // end where they like, so the glide's length and place are the cell's, not the piece's)
        let [t0, w0] = if starts_cell() { [f64::from(self.time), f64::from(self.width)] } else { self.from };
        if starts_cell() {
            self.from = [t0, w0];
            self.time = (f64::from(lim(p.delay, 2.5, 40.0)) * ms) as f32;
            self.width = (f64::from(lim(p.width, 0.5, 10.0)) * ms) as f32;
            // clamp, or we need future samples from the delay line
            if f64::from(self.width) >= t0 - 3.0 {
                self.width = (t0 - 3.0) as f32;
            }
        }
        let inv = 1.0 / cell_frames(frames.len()) as f64;
        let dt = (f64::from(self.time) - t0) * inv;
        let dw = (f64::from(self.width) - w0) * inv;
        if self.rate != p.rate {
            self.rate = lim(p.rate, 0.0, 5.0);
            let f = if f64::from(self.rate) > 1e-6 { self.rate } else { 1e-6 };
            let phi = self.lfo.phase();
            self.lfo.set_f(f64::from(f), fs, phi);
        }
        let (blend, ff, fb) = (level(p.blend, 0.0, 1.0), level(p.ff, 0.0, 1.0), level(p.fb, 0.0, 1.0));
        let n = frames.len();
        let off = cell_offset();
        for (i, frame) in frames.iter_mut().enumerate() {
            let pos = (off + i) as f64;
            let (t, w) = (t0 + dt * pos, w0 + dw * pos);
            let (blend, ff, fb) = (f64::from(blend.at(i, n)), f64::from(ff.at(i, n)), f64::from(fb.at(i, n)));
            let mut x = frame[side];
            let ti = (t as f32) as isize;
            x = (f64::from(x) - fb * f64::from(self.delay.at(ti))) as f32;
            self.delay.put(x);
            let c = self.delay.cubic((t + w * self.lfo.get()) as f32);
            x = (blend * f64::from(x) + ff * f64::from(c)) as f32;
            frame[side] = x;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// CAPS ChorusII: the mono chorus with the fractal LFO and the shelf in the feedback path (one copy per side).

#[derive(Clone)]
struct ChorusII {
    fs: f64,
    tap: FracTap,
    filter: Bq,
    delay: Line,
    time: f32,
    width: f32,
    rate: f32,
    /// The delay and the width where the cell started
    from: [f64; 2],
}

impl ChorusII {
    /// init (the fractal seeded from the copy's own sequence), then activate: the rate from the knob
    fn new(fs: f64, rate: f32) -> Self {
        let mut rng = Rng::new();
        let tap = FracTap::new(fs, &mut rng);
        let (a, b) = hi_shelve(1000.0 / fs, 1.0, 6.0);
        let filter = Bq { a, b, h: 0, x: [0.0; 2], y: [0.0; 2] };
        let mut c = Self { fs, tap, filter, delay: Line::new(line_for(fs)), time: 0.0, width: 0.0, from: [0.0; 2], rate };
        c.set_rate(rate);
        c
    }

    fn reset(&mut self) {
        self.delay.reset();
        self.filter.reset();
    }

    fn set_rate(&mut self, r: f32) {
        self.rate = r;
        // (the source's `i * FRACTAL_RATE` with i = 0 froze the only tap: see the header)
        self.tap.set_rate((f64::from(self.rate) * 0.02) as f32);
    }

    fn run(&mut self, frames: &mut [[f32; 2]], side: usize, p: &Cp) {
        let fs = self.fs;
        let ms = 0.001 * fs;
        // The delay and the width glide over the grid cell, from where the last cell left them (the host's blocks
        // end where they like, so the glide's length and place are the cell's, not the piece's)
        let [t0, w0] = if starts_cell() { [f64::from(self.time), f64::from(self.width)] } else { self.from };
        if starts_cell() {
            self.from = [t0, w0];
            self.time = (f64::from(lim(p.delay, 2.5, 40.0)) * ms) as f32;
            self.width = (f64::from(lim(p.width, 0.5, 10.0)) * ms) as f32;
            if f64::from(self.width) >= t0 - 3.0 {
                self.width = (t0 - 3.0) as f32;
            }
        }
        let inv = 1.0 / cell_frames(frames.len()) as f64;
        let dt = (f64::from(self.time) - t0) * inv;
        let dw = (f64::from(self.width) - w0) * inv;
        if self.rate != p.rate {
            self.set_rate(p.rate);
        }
        let (blend, ff) = (level(p.blend, 0.0, 1.0), level(p.ff, 0.0, 1.0));
        // (the shelf in this loop doubles the loop's gain at high frequencies: above 0.5 the source diverges, so the
        // feedback stops there, see the header)
        let fb = level(p.fb, 0.0, 0.5);
        let n = frames.len();
        let off = cell_offset();
        for (i, frame) in frames.iter_mut().enumerate() {
            let pos = (off + i) as f64;
            let (t, w) = (t0 + dt * pos, w0 + dw * pos);
            let (blend, ff, fb) = (f64::from(blend.at(i, n)), f64::from(ff.at(i, n)), f64::from(fb.at(i, n)));
            let mut x = frame[side];
            x = (f64::from(x) - fb * f64::from(self.delay.cubic(t as f32))) as f32;
            let shaped = self.filter.process(x);
            self.delay.put(shaped);
            let a = f64::from(self.tap.get(&self.delay, t, w));
            x = (blend * f64::from(x) + ff * a) as f32;
            frame[side] = x;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// CAPS StereoChorusI: one input (the channel's mean), two sine LFOs a phase apart.

#[derive(Clone)]
struct StereoChorusI {
    fs: f64,
    rate: f32,
    phase: f32,
    time: f32,
    width: f32,
    delay: Line,
    lfo_l: Sine,
    lfo_r: Sine,
    /// The delay and the width where the cell started
    from: [f64; 2],
}

impl StereoChorusI {
    /// init (rate 0.15 Hz, phase a half turn), then activate, which starts the LFOs from those members
    fn new(fs: f64) -> Self {
        let (rate, phase) = (0.15f32, 0.5f32);
        let mut lfo_l = Sine::default();
        let mut lfo_r = Sine::default();
        lfo_l.set_f(f64::from(rate), fs, 0.0);
        lfo_r.set_f(f64::from(rate), fs, f64::from(phase) * PI);
        Self { fs, rate, phase, time: 0.0, width: 0.0, from: [0.0; 2], delay: Line::new(line_for(fs)), lfo_l, lfo_r }
    }

    fn reset(&mut self) {
        self.delay.reset();
    }

    fn run(&mut self, frames: &mut [[f32; 2]], p: &Cp) {
        let fs = self.fs;
        let ms = 0.001 * fs;
        // The delay and the width glide over the grid cell, from where the last cell left them (the host's blocks
        // end where they like, so the glide's length and place are the cell's, not the piece's)
        let [t0, w0] = if starts_cell() { [f64::from(self.time), f64::from(self.width)] } else { self.from };
        if starts_cell() {
            self.from = [t0, w0];
            self.time = (f64::from(lim(p.delay, 2.5, 40.0)) * ms) as f32;
            self.width = (f64::from(lim(p.width, 0.5, 10.0)) * ms) as f32;
            if f64::from(self.width) >= t0 - 1.0 {
                self.width = (t0 - 1.0) as f32;
            }
        }
        let inv = 1.0 / cell_frames(frames.len()) as f64;
        let dt = (f64::from(self.time) - t0) * inv;
        let dw = (f64::from(self.width) - w0) * inv;
        if self.rate != p.rate || self.phase != p.phase {
            self.rate = lim(p.rate, 0.0, 5.0);
            self.phase = lim(p.phase, 0.0, 1.0);
            let phi = self.lfo_l.phase();
            let f = if f64::from(self.rate) > 1e-6 { self.rate } else { 1e-6 };
            self.lfo_l.set_f(f64::from(f), fs, phi);
            self.lfo_r.set_f(f64::from(f), fs, phi + f64::from(self.phase) * PI);
        }
        let (blend, ff, fb) = (level(p.blend, 0.0, 1.0), level(p.ff, 0.0, 1.0), level(p.fb, 0.0, 1.0));
        let n = frames.len();
        let off = cell_offset();
        for (i, frame) in frames.iter_mut().enumerate() {
            let pos = (off + i) as f64;
            let (t, w) = (t0 + dt * pos, w0 + dw * pos);
            let (blend, ff, fb) = (f64::from(blend.at(i, n)), f64::from(ff.at(i, n)), f64::from(fb.at(i, n)));
            let mut x = 0.5 * (frame[0] + frame[1]);
            let ti = (t as f32) as isize;
            x = (f64::from(x) - fb * f64::from(self.delay.at(ti))) as f32;
            self.delay.put(x);
            let l =(blend * f64::from(x) + ff * f64::from(self.delay.cubic((t + w * self.lfo_l.get()) as f32))) as f32;
            let r = (blend * f64::from(x) + ff * f64::from(self.delay.cubic((t + w * self.lfo_r.get()) as f32))) as f32;
            frame[0] = l;
            frame[1] = r;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// CAPS StereoChorusII: one input, two Roessler fractals (one per output).

#[derive(Clone)]
struct StereoChorusII {
    fs: f64,
    rate: f32,
    time: f32,
    width: f32,
    delay: Line,
    left: (Roessler, Lp1),
    right: (Roessler, Lp1),
    /// The delay and the width where the cell started
    from: [f64; 2],
}

impl StereoChorusII {
    /// init (each fractal seeded from the sequence, left then right), then activate: the rate from the knob
    fn new(fs: f64, rate: f32) -> Self {
        let mut rng = Rng::new();
        let sl = rng.frandom();
        let sr = rng.frandom();
        let left = (Roessler::init(0.001, sl), Lp1::new(3.0 / fs));
        let right = (Roessler::init(0.001, sr), Lp1::new(3.0 / fs));
        let mut c = Self { fs, rate, time: 0.0, width: 0.0, from: [0.0; 2], delay: Line::new(line_for(fs)), left, right };
        c.set_rate(rate);
        c
    }

    fn reset(&mut self) {
        self.delay.reset();
    }

    fn set_rate(&mut self, r: f32) {
        self.rate = r;
        let fs = self.fs;
        self.left.0.set_rate(f64::from(self.rate) * 0.02);
        self.right.0.set_rate(f64::from(self.rate) * 0.02);
        self.left.1 = Lp1::new(3.0 / fs);
        self.right.1 = Lp1::new(3.0 / fs);
    }

    fn run(&mut self, frames: &mut [[f32; 2]], p: &Cp) {
        let fs = self.fs;
        let ms = 0.001 * fs;
        // The delay and the width glide over the grid cell, from where the last cell left them (the host's blocks
        // end where they like, so the glide's length and place are the cell's, not the piece's)
        let [t0, w0] = if starts_cell() { [f64::from(self.time), f64::from(self.width)] } else { self.from };
        if starts_cell() {
            self.from = [t0, w0];
            self.time = (f64::from(lim(p.delay, 2.5, 40.0)) * ms) as f32;
            self.width = (f64::from(lim(p.width, 0.5, 10.0)) * ms) as f32;
            if f64::from(self.width) >= t0 - 1.0 {
                self.width = (t0 - 1.0) as f32;
            }
        }
        let inv = 1.0 / cell_frames(frames.len()) as f64;
        let dt = (f64::from(self.time) - t0) * inv;
        let dw = (f64::from(self.width) - w0) * inv;
        self.set_rate(p.rate);
        let (blend, ff, fb) = (level(p.blend, 0.0, 1.0), level(p.ff, 0.0, 1.0), level(p.fb, 0.0, 1.0));
        let n = frames.len();
        let off = cell_offset();
        for (i, frame) in frames.iter_mut().enumerate() {
            let pos = (off + i) as f64;
            let (t, w) = (t0 + dt * pos, w0 + dw * pos);
            let (blend, ff, fb) = (f64::from(blend.at(i, n)), f64::from(ff.at(i, n)), f64::from(fb.at(i, n)));
            let mut x = 0.5 * (frame[0] + frame[1]);
            let ti = (t as f32) as isize;
            x = (f64::from(x) - fb * f64::from(self.delay.at(ti))) as f32;
            self.delay.put(x);
            let ml = f64::from(self.left.1.process(self.left.0.get()));
            let l = (blend * f64::from(x) + ff * f64::from(self.delay.cubic((t + w * ml) as f32))) as f32;
            let mr = f64::from(self.right.1.process(self.right.0.get()));
            let r = (blend * f64::from(x) + ff * f64::from(self.delay.cubic((t + w * mr) as f32))) as f32;
            frame[0] = l;
            frame[1] = r;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// swh multivoiceChorus: the voices of one side (one copy per side), with its own Park–Miller sequence.

/// The most laws (voices minus one) the source allows
const MAX_LAWS: usize = 7;

/// The multivoice settings of a piece, as the knobs are named there
#[derive(Clone, Copy)]
struct MvSet {
    voices: f32,
    delay_base: Ramp,
    spread: Ramp,
    detune: Ramp,
    lfo: f32,
    attendb: Ramp,
}

#[derive(Clone)]
struct Multivoice {
    sr: u64,
    rng: Rng,
    tbl: Vec<f32>,
    mask: u32,
    pos: u32,
    size: u32,
    count: i64,
    law_roll: usize,
    max_law_p: i64,
    dp_curr: [f32; MAX_LAWS],
    dp_targ: [f32; MAX_LAWS],
    prev_amp: [f32; MAX_LAWS],
    next_amp: [f32; MAX_LAWS],
    prev_pos: [u32; MAX_LAWS],
    next_pos: [u32; MAX_LAWS],
}

impl Multivoice {
    fn new(sr: u64) -> Self {
        // the delay line: the first power of two from 1024 that holds a tenth of a second
        let min_size = sr / 10;
        let mut size = 1024u32;
        while u64::from(size) < min_size {
            size *= 2;
        }
        Self {
            sr,
            rng: Rng::new(),
            tbl: vec![0.0; size as usize],
            mask: size - 1,
            pos: 0,
            size,
            count: 0,
            law_roll: 0,
            max_law_p: (sr / 2) as i64,
            dp_curr: [0.0; MAX_LAWS],
            dp_targ: [0.0; MAX_LAWS],
            prev_amp: [0.0; MAX_LAWS],
            next_amp: [0.0; MAX_LAWS],
            prev_pos: [0; MAX_LAWS],
            next_pos: [0; MAX_LAWS],
        }
    }

    fn reset(&mut self) {
        self.tbl.fill(0.0);
        self.dp_curr = [0.0; MAX_LAWS];
        self.dp_targ = [0.0; MAX_LAWS];
        self.prev_amp = [0.0; MAX_LAWS];
        self.next_amp = [0.0; MAX_LAWS];
        self.prev_pos = [0; MAX_LAWS];
        self.next_pos = [0; MAX_LAWS];
    }

    fn run(&mut self, frames: &mut [[f32; 2]], side: usize, set: &MvSet) {
        let (voices, lfo, attendb) = (set.voices, set.lfo, set.attendb);
        let sr_f = self.sr as f32;
        // the law parameters of the piece
        let laws = ((voices.round_ties_even() as i32) - 1).clamp(0, MAX_LAWS as i32) as usize;
        let law_p = (sr_f / f_clamp(lfo, 0.0001, 1000.0)).round_ties_even() as i64;
        let law_p = law_p.clamp(1, self.max_law_p);
        let law_sep = if laws > 0 { (law_p / laws as i64).max(1) } else { 0 };
        // The offsets of the taps, in whole samples as the source has them: a steady setting is exactly those samples.
        // A setting that moves glides between its two whole-sample offsets, and its taps read between samples meanwhile
        // (the cubic reads at a fraction). Each glide ends on the whole sample of its target.
        let whole = |ms: f32| (ms * sr_f / 1000.0) as i64 as f32;
        let spread = Ramp { from: whole(f_clamp(set.spread.from, 0.0, 2.0)), to: whole(f_clamp(set.spread.to, 0.0, 2.0)) };
        let delay_base = Ramp {
            from: whole(f_clamp(set.delay_base.from, 5.0, 40.0)),
            to: whole(f_clamp(set.delay_base.to, 5.0, 40.0)),
        };
        // the output level glides over the piece (a steady level is computed once)
        let n = frames.len();
        let atten_steady = db_co(f_clamp(attendb.to, -100.0, 24.0));

        for (i, frame) in frames.iter_mut().enumerate() {
            let d_base = delay_base.at(i, n);
            let base_offset = spread.at(i, n);
            let depth_hi = self.size as f32 - d_base - 1.0 - base_offset * laws as f32;
            let pre = ((law_p as f32 * f_clamp(set.detune.at(i, n), 0.0, 10.0)) as f64 / (100.0f32 as f64 * PI)) as f32;
            let delay_depth = f_clamp(pre, 0.0, depth_hi);
            let atten = if attendb.from == attendb.to { atten_steady } else { db_co(f_clamp(attendb.at(i, n), -100.0, 24.0)) };
            // N times per law 'frequency' a new window goes into one of the N law buffers
            if laws > 0 && self.count % law_sep == 0 {
                self.next_amp[self.law_roll] = self.rng.frandom();
                self.next_pos[self.law_roll] = (self.count + law_p) as u32;
            }
            if laws > 0 && self.count % law_sep == law_sep / 2 {
                self.prev_amp[self.law_roll] = self.rng.frandom();
                self.prev_pos[self.law_roll] = (self.count + law_p) as u32;
                self.law_roll = (self.law_roll + 1) % laws;
            }

            let input = frame[side];
            let mut out = input;
            if (self.count % 16) < laws as i64 {
                let t = (self.count % 16) as usize;
                // the sine phases
                // (the reference multiplies by the reciprocal of the law's period, and wraps the phase as `n - 0.5`)
                let n_ph = ((law_p - (i64::from(self.next_pos[t]) - self.count).abs()) as f32) * (1.0 / law_p as f32);
                let p_ph = if n_ph + 0.5 > 1.0 { n_ph - 0.5 } else { n_ph + 0.5 };
                self.dp_targ[t] = f_sin_sq(3.1415926 * p_ph) * self.prev_amp[t] + f_sin_sq(3.1415926 * n_ph) * self.next_amp[t];
            }
            for t in 0..laws {
                // (the reference's order, from its arm64 loop: 0.9 × level, then the target's 0.1 fused into the sum)
                self.dp_curr[t] = self.dp_targ[t].mul_add(0.1, 0.9 * self.dp_curr[t]);
                // (the taps read behind the write pointer: the delay base less the spread of each voice, the departure
                // from the source's read ahead of it, see the header. Signed, and never under 3 samples back: the cubic
                // reads one sample ahead of its tap, and the line's samples ahead of the pointer are the oldest)
                let tap = (d_base - t as f32 * base_offset).max(3.0);
                let base = self.pos as f32 - tap;
                // (one rounding for the product: the reference fuses the depth into the position)
                let dp = (-delay_depth).mul_add(self.dp_curr[t], base);
                // (the reference build's `f_round(dp - 0.5f)` rounds dp itself under -ffast-math: its magic-number
                // rounding loses the half, to nearest, ties to even)
                let dp_idx = dp.round_ties_even() as i32;
                let dp_frac = dp - dp_idx as f32;
                let idx = (dp_idx & self.mask as i32) as u32;
                let at = |k: u32| self.tbl[(k & self.mask) as usize];
                out = cube_tap(out, dp_frac, at(idx.wrapping_sub(1)), at(idx), at(idx + 1), at(idx + 2));
            }
            // store the new delay value
            self.tbl[self.pos as usize] = input;
            self.pos = (self.pos + 1) & self.mask;
            frame[side] = out * atten;
            self.count += 1;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// TAP Chorus/Flanger: the stereo chorus and flanger (both sides in one instance).

/// TAP's `tap_utils.h` biquad: the coefficients as the high-pass stores them
#[derive(Clone, Copy, Default)]
struct TBq {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl TBq {
    /// `hp_set_params` (bandwidth in octaves, the sample rate), with its single-precision stores
    fn set_highpass(&mut self, fc: f32, bw: f32, fs: f32) {
        // (the reference calls the single-precision sincosf on the single-precision omega)
        let omega = (2.0 * PI * f64::from(fc) / f64::from(fs)) as f32;
        let sn = omega.sin();
        let cs = omega.cos();
        let alpha = (f64::from(sn) * (std::f64::consts::LN_2 / 2.0 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh()) as f32;
        let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
        self.b0 = (f64::from(a0r) * (1.0 + f64::from(cs)) * 0.5) as f32;
        self.b1 = (f64::from(a0r) * -(1.0 + f64::from(cs))) as f32;
        self.b2 = (f64::from(a0r) * (1.0 + f64::from(cs)) * 0.5) as f32;
        self.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
        self.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
    }

    fn run(&mut self, x: f32) -> f32 {
        // (the order of the reference's -ffast-math build, arm64: the five products summed pairwise, the x1 term fused
        // last)
        let mut u = self.b1.mul_add(self.x1, (self.b0 * x + self.b2 * self.x2) + (self.a1 * self.y1 + self.a2 * self.y2));
        if u.to_bits() & 0x7f80_0000 == 0 {
            u = 0.0;
        }
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = u;
        u
    }

    fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

/// `read_buffer` of TAP's helpers: `n` samples behind the write position (the oldest at 0)
fn read_ring(ring: &[f32], buflen: usize, pos: usize, n: usize) -> f32 {
    // (the source wraps its unsigned index around the ring; the same index, without the wrap's overflow)
    let mut i = n + pos;
    while i >= buflen {
        i -= buflen;
    }
    ring[i]
}

/// `buffer_offset`: a fractional position, as an index (below 0 reads the oldest)
fn buffer_offset(n: f32) -> usize {
    if n > 0.0 { n as usize } else { 0 }
}

/// TAP's settings of a piece: the knobs as they are named there
#[derive(Clone, Copy)]
struct TapSet {
    freq: Ramp,
    phase: Ramp,
    depth: Ramp,
    delay: Ramp,
    contour: Ramp,
    dry: Ramp,
    wet: Ramp,
}

/// The constants the reference's compiler folded (read from the arm64 assembly of its run loop): 1/44100 in the depth,
/// 512/180 in the phase spread, and the delay's `(100 - delay) / 1000` as `0.1 - 0.001 × delay`
const TAP_DEPTH_SCALE: f32 = f32::from_bits(0x37BE_37C6);
const TAP_PHASE_SCALE: f32 = f32::from_bits(0x4036_0B61);

#[derive(Clone)]
struct TapChorus {
    sr: u64,
    cos: Vec<f32>,
    cm_phase: f32,
    buflen: usize,
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    pos_l: usize,
    pos_r: usize,
    hp_l: TBq,
    hp_r: TBq,
}

impl TapChorus {
    fn new(sr: u64) -> Self {
        let cos = (0..1024)
            .map(|i| {
                let angle = ((i as f32 * 2.0f32) as f64 * PI / 1024.0) as f32;
                angle.cos()
            })
            .collect();
        let buflen = ((450u64 + 19200) * sr / 192_000) as usize;
        Self {
            sr,
            cos,
            cm_phase: 0.0,
            buflen,
            ring_l: vec![0.0; buflen],
            ring_r: vec![0.0; buflen],
            pos_l: 0,
            pos_r: 0,
            hp_l: TBq::default(),
            hp_r: TBq::default(),
        }
    }

    fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.pos_l = 0;
        self.pos_r = 0;
        self.hp_l.reset();
        self.hp_r.reset();
    }

    fn run(&mut self, frames: &mut [[f32; 2]], set: &TapSet) {
        // (the operations as the reference's compiled loop runs them: the clamped frequency times 1024 over the rate,
        // the depth and the phase spread as one folded constant each, the delay as a fused `0.1 - 0.001 × delay`. Each
        // setting glides over the piece; a steady one is computed once)
        let sr_f = self.sr as f32;
        let n = frames.len();
        let steady_contour = set.contour.from == set.contour.to;
        let steady_levels = set.dry.from == set.dry.to && set.wet.from == set.wet.to;
        let (dry_s, wet_s) = (db_co(lim(set.dry.to, -90.0, 20.0)), db_co(lim(set.wet.to, -90.0, 20.0)));
        if steady_contour {
            let contour = lim(set.contour.to, 20.0, 20000.0);
            self.hp_l.set_highpass(contour, 1.0, sr_f);
            self.hp_r.set_highpass(contour, 1.0, sr_f);
        }
        for (i, frame) in frames.iter_mut().enumerate() {
            let freq = lim(set.freq.at(i, n), 0.0, 5.0);
            let phase = set.phase.at(i, n);
            let phase_spread = if phase > 180.0 { 512.0 } else { lim(phase, 0.0, 180.0) * TAP_PHASE_SCALE };
            let depth = sr_f * (TAP_DEPTH_SCALE * lim(set.depth.at(i, n), 0.0, 100.0));
            let delay = lim(set.delay.at(i, n), 0.0, 100.0).max(1.0);
            let d_pos = delay.mul_add(-0.001, 0.1) * sr_f;
            let inc = freq * 1024.0 / sr_f;
            let (dry, wet) = if steady_levels {
                (dry_s, wet_s)
            } else {
                (db_co(lim(set.dry.at(i, n), -90.0, 20.0)), db_co(lim(set.wet.at(i, n), -90.0, 20.0)))
            };
            if !steady_contour {
                let contour = lim(set.contour.at(i, n), 20.0, 20000.0);
                self.hp_l.set_highpass(contour, 1.0, sr_f);
                self.hp_r.set_highpass(contour, 1.0, sr_f);
            }
            let (in_l, in_r) = (frame[0], frame[1]);
            self.ring_l[self.pos_l] = in_l;
            self.pos_l += 1;
            if self.pos_l >= self.buflen {
                self.pos_l = 0;
            }
            self.ring_r[self.pos_r] = in_r;
            self.pos_r += 1;
            if self.pos_r >= self.buflen {
                self.pos_r = 0;
            }
            self.cm_phase += inc;
            while self.cm_phase >= 1024.0 {
                self.cm_phase -= 1024.0;
            }
            let phase_l = self.cm_phase;
            let mut phase_r = self.cm_phase + phase_spread;
            while phase_r >= 1024.0 {
                phase_r -= 1024.0;
            }
            // (fused multiply-adds, as the reference's compiler contracts these expressions)
            let fpos_l = depth.mul_add(0.5f32.mul_add(self.cos[phase_l as usize], 0.5), d_pos);
            let fpos_r = depth.mul_add(0.5f32.mul_add(self.cos[phase_r as usize], 0.5), d_pos);
            let n_l = fpos_l.floor();
            let rem_l = fpos_l - n_l;
            let n_r = fpos_r.floor();
            let rem_r = fpos_r - n_r;
            let s_a_l = read_ring(&self.ring_l, self.buflen, self.pos_l, buffer_offset(n_l));
            let s_b_l = read_ring(&self.ring_l, self.buflen, self.pos_l, buffer_offset(n_l) + 1);
            let s_a_r = read_ring(&self.ring_r, self.buflen, self.pos_r, buffer_offset(n_r));
            let s_b_r = read_ring(&self.ring_r, self.buflen, self.pos_r, buffer_offset(n_r) + 1);
            // (the reference's interpolation is `a + rem × (b - a)`)
            let d_l = (s_b_l - s_a_l).mul_add(rem_l, s_a_l);
            let d_r = (s_b_r - s_a_r).mul_add(rem_r, s_a_r);
            let f_l = self.hp_l.run(d_l);
            let f_r = self.hp_r.run(d_r);
            frame[0] = wet.mul_add(f_l, dry * in_l);
            frame[1] = wet.mul_add(f_r, dry * in_r);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The unit

enum Engine {
    Chorus([ChorusI; 2]),
    Fractal([ChorusII; 2]),
    Stereo(StereoChorusI),
    StereoFractal(StereoChorusII),
    Multivoice([Multivoice; 2]),
    Tap(TapChorus),
}

impl Engine {
    fn new(knobs: &Knobs<38>, mode: Mode, sample_rate: u32) -> Self {
        let fs = f64::from(sample_rate);
        let k = |i: usize| knobs.get(i);
        match mode {
            Mode::Chorus => {
                let c = ChorusI::new(fs, k(MONO_RATE));
                Engine::Chorus([c.clone(), c])
            }
            Mode::Fractal => {
                let c = ChorusII::new(fs, k(FRAC_RATE));
                Engine::Fractal([c.clone(), c])
            }
            Mode::Stereo => Engine::Stereo(StereoChorusI::new(fs)),
            Mode::StereoFractal => Engine::StereoFractal(StereoChorusII::new(fs, k(SF_RATE))),
            Mode::Multivoice => {
                let m = Multivoice::new(u64::from(sample_rate));
                Engine::Multivoice([m.clone(), m])
            }
            Mode::Tap => Engine::Tap(TapChorus::new(u64::from(sample_rate))),
        }
    }

    fn reset(&mut self) {
        match self {
            Engine::Chorus(c) => c.iter_mut().for_each(ChorusI::reset),
            Engine::Fractal(c) => c.iter_mut().for_each(ChorusII::reset),
            Engine::Stereo(c) => c.reset(),
            Engine::StereoFractal(c) => c.reset(),
            Engine::Multivoice(m) => m.iter_mut().for_each(Multivoice::reset),
            Engine::Tap(t) => t.reset(),
        }
    }
}

/// The chorus family's algorithm of one pair of channels
pub struct ChorusFamily {
    knobs: Knobs<38>,
    mode: Mode,
    engine: Engine,
    peaks: [f32; 2],
}

impl std::fmt::Debug for ChorusFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChorusFamily").field("mode", &self.mode).finish_non_exhaustive()
    }
}

impl ChorusFamily {
    fn new(knobs: Knobs<38>, mode: Mode, sample_rate: u32) -> Self {
        let engine = Engine::new(&knobs, mode, sample_rate);
        Self { knobs, mode, engine, peaks: [0.0; 2] }
    }
}

/// The raw settings of a chorus algorithm, from the knobs (`phase` only where the algorithm has one)
fn chorus_set(k: &Knobs<38>, [delay, width, rate, blend, ff, fb]: [usize; 6], phase: Option<usize>) -> Cp {
    Cp {
        delay: k.get(delay),
        width: k.get(width),
        rate: k.get(rate),
        phase: phase.map_or(0.0, |i| k.get(i)),
        blend: k.ramp(blend),
        ff: k.ramp(ff),
        fb: k.ramp(fb),
    }
}

impl Effect for ChorusFamily {
    /// The sides that only set the two sides apart stay at rest on a mono channel: the stereo's phase, and TAP's
    /// L/R phase shift
    const MONO_REST: &'static [(usize, f32)] = &[(STEREO_PHASE, 0.0), (TAP_PHASE, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = self.knobs;
        match &mut self.engine {
            Engine::Chorus(sides) => {
                let p = chorus_set(&k, [MONO_DELAY, MONO_WIDTH, MONO_RATE, MONO_BLEND, MONO_FEEDFORWARD, MONO_FEEDBACK], None);
                for (side, c) in sides.iter_mut().enumerate() {
                    c.run(frames, side, &p);
                }
            }
            Engine::Fractal(sides) => {
                let p = chorus_set(&k, [FRAC_DELAY, FRAC_WIDTH, FRAC_RATE, FRAC_BLEND, FRAC_FEEDFORWARD, FRAC_FEEDBACK], None);
                for (side, c) in sides.iter_mut().enumerate() {
                    c.run(frames, side, &p);
                }
            }
            Engine::Stereo(c) => {
                let p = chorus_set(&k, [STEREO_DELAY, STEREO_WIDTH, STEREO_RATE, STEREO_BLEND, STEREO_FEEDFORWARD, STEREO_FEEDBACK], Some(STEREO_PHASE));
                c.run(frames, &p);
            }
            Engine::StereoFractal(c) => {
                let p = chorus_set(&k, [SF_DELAY, SF_WIDTH, SF_RATE, SF_BLEND, SF_FEEDFORWARD, SF_FEEDBACK], None);
                c.run(frames, &p);
            }
            Engine::Multivoice(sides) => {
                let set = MvSet {
                    voices: k.get(VOICES),
                    delay_base: k.ramp(VOICE_DELAY_BASE),
                    spread: k.ramp(VOICE_SPREAD),
                    detune: k.ramp(VOICE_DETUNE),
                    lfo: k.get(VOICE_LFO_RATE),
                    attendb: k.ramp(VOICE_ATTENUATION),
                };
                for (side, m) in sides.iter_mut().enumerate() {
                    m.run(frames, side, &set);
                }
            }
            Engine::Tap(t) => {
                let set = TapSet {
                    freq: k.ramp(TAP_FREQUENCY),
                    phase: k.ramp(TAP_PHASE),
                    depth: k.ramp(TAP_DEPTH),
                    delay: k.ramp(TAP_DELAY),
                    contour: k.ramp(TAP_CONTOUR),
                    dry: k.ramp(TAP_DRY),
                    wet: k.ramp(TAP_WET),
                };
                t.run(frames, &set);
            }
        }
        raise_peaks(&mut self.peaks, frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.peaks = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.mode != old.mode {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.peaks[0], self.peaks[1]]);
        self.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(ChorusFamily::new(knobs, mode, rate)))
}
