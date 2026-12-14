//! LOMM (F-FX-020: legacy `plugins/LOMM`, Lost Robot's OTT-style multiband compressor): three bands (high, mid,
//! low) split by Linkwitz-Riley crossovers, each compressed downward above a threshold and upward below another, with
//! depth, time, knee, range, stereo link, automatic time, lookahead, feedback, mid/side and its own mix.
//!
//! The unit (its rack face: "MB-3 MASTERING BAND COMPRESSOR", a clean mastering box of the early nineties) is made
//! clean on purpose (docs/rack-sound.md): its work is the crossover and the detectors. Signal path:
//! - the crossovers: two Linkwitz-Riley splits of the fourth order (the low band off first, the rest split into mid
//!   and high), the low band through the all-pass of the higher split so that the three sum flat: measured, the sum
//!   of the bands is within 0.01 dB of the input from 20 Hz to 20 kHz (and with the splits moved). A band's skirts
//!   leak 0.05 dB at 700 Hz and 0.2 dB at 1 kHz into the high band, as a 24 dB per octave split does;
//! - each band's input amplifier: the band's input knob, the input volume and the balance, then an op-amp that clips
//!   24 dB over 0 VU (6 dBFS). The detectors hear what it gives;
//! - the detector, the gain computer with its knee, the downward and the upward gain and the stereo link are the
//!   legacy algorithm's, in decibels; the gain at the defaults is its gain (3.175 dB at 1 kHz and 0 VU on both);
//! - the band's output volume, the mix with the band's dry (the crossover's own output, not the amplified one), the
//!   output volume, mid/side back to left and right, and the output amplifier: the same op-amp, and its noise
//!   of -93.0 dBFS (measured the same with the box at rest and with 96 dB of upward range and 24 dB of output
//!   volume: it is added after the bands, so the compression never lifts it). Bounded by the rails: whatever the
//!   knobs, the output stays under 6 dBFS;
//! - distortion: under 0.0005 % (second and third harmonic) at 0 VU and 20 dB hotter at 100 Hz, 1 kHz and 5 kHz; at
//!   26 dB over 0 VU (the rails) the third harmonic leads with 9 to 11 %, the second under 0.00003 %. No oversampling
//!   (the amplifiers add no delay, so the dry stays in step and the latency is the lookahead's alone): the aliasing of
//!   that clipping is not removed.
//!
//! What the legacy algorithm got wrong, fixed here (each has a test the legacy one fails):
//! - the lookahead compared the detector's level now with its level one lookahead later, which loses a burst shorter
//!   than the lookahead: it takes the largest level over the whole stretch (a sliding maximum). A 2 ms burst with a
//!   10 ms lookahead has its first cycle at -43.8 dBFS (-32.6 without it, -33.7 the legacy);
//! - the lookahead's ring was only written while the switch was on (switching it on played silence): it is always
//!   written;
//! - with the lookahead on, the dry of the mix knob was the delayed signal after the input volume and the balance
//!   (12 dB of input volume gave +12 dB at mix 0): the dry is always the crossover's output;
//! - in feedback the detector heard the output after the input volume, and heard the input volume again (a band at
//!   its threshold was compressed by half of the volume's 12 dB): it hears the output once;
//! - the gains, thresholds, ratios, knee, range, depth, mix, band switches and split-on switches stepped (a click: 24 dB
//!   of input volume at the crest of a sine was a step of 15 times its height): they glide in 5 ms; the split
//!   frequencies, whose coefficients stepped (a sine swelled to 4.2 times its height), glide on a log scale in 40 ms
//!   (it swells 1.3 % when a split is carried across it);
//! - the RMS and the crossover's memories reached the denormals in silence: floored and flushed.
//!
//! Left as it was: the detector's design (RMS or peak, in the linear domain, the automatic times from the crest
//! factor), the balance that also sets the signal's sides apart, the output volume that also scales the dry of a
//! partial mix, the meters' meaning (the level after the gain, before the output volumes, in the detector's domain,
//! which the full panel draws against the thresholds), the mid/side switch (a step: the domain of the detectors changes).
//!
//! State, version 1: the legacy knobs in camelCase, same ranges, defaults and units (see [`PARAMS`]); the legacy
//! switches are stepped parameters of 0 to 1. With the lookahead on, the signal is delayed by the lookahead's ring
//! (20 ms): reported as latency, and asked again when the switch changes. The window's live frame: for each band
//! (high, mid, low) and side, the detected level and the level after the gain (dBFS, the legacy meters), twelve
//! little-endian `f32`: the three bands' inputs (left, right), then their outputs.

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "lomm";
const COUNT: usize = 50;

/// The parameters: key, min, max, default, scale, unit
pub const PARAMS: [(&str, f64, f64, f64, Scale, &str); COUNT] = [
    ("depth", 0.0, 1.0, 0.4, Scale::Linear, ""),
    ("time", 0.0, 10.0, 1.0, Scale::Linear, ""),
    ("inputVolume", -48.0, 48.0, 0.0, Scale::Linear, "dB"),
    ("outputVolume", -48.0, 48.0, 8.0, Scale::Linear, "dB"),
    ("upwardDepth", 0.0, 2.0, 1.0, Scale::Linear, ""),
    ("downwardDepth", 0.0, 2.0, 1.0, Scale::Linear, ""),
    ("highMidSplit", 20.0, 20000.0, 2500.0, Scale::Log, "Hz"),
    ("midLowSplit", 20.0, 20000.0, 88.3, Scale::Log, "Hz"),
    ("highMidSplitEnabled", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("midLowSplitEnabled", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("highBandEnabled", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("midBandEnabled", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("lowBandEnabled", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("highInputVolume", -48.0, 48.0, 0.0, Scale::Linear, "dB"),
    ("midInputVolume", -48.0, 48.0, 0.0, Scale::Linear, "dB"),
    ("lowInputVolume", -48.0, 48.0, 0.0, Scale::Linear, "dB"),
    ("highOutputVolume", -48.0, 48.0, 4.6, Scale::Linear, "dB"),
    ("midOutputVolume", -48.0, 48.0, 0.0, Scale::Linear, "dB"),
    ("lowOutputVolume", -48.0, 48.0, 4.6, Scale::Linear, "dB"),
    ("aboveThresholdHigh", -72.0, 0.0, -30.3, Scale::Linear, "dBFS"),
    ("aboveThresholdMid", -72.0, 0.0, -25.0, Scale::Linear, "dBFS"),
    ("aboveThresholdLow", -72.0, 0.0, -28.6, Scale::Linear, "dBFS"),
    ("aboveRatioHigh", 1.0, 99.99, 99.99, Scale::Linear, ""),
    ("aboveRatioMid", 1.0, 99.99, 66.7, Scale::Linear, ""),
    ("aboveRatioLow", 1.0, 99.99, 66.7, Scale::Linear, ""),
    ("belowThresholdHigh", -72.0, 0.0, -35.6, Scale::Linear, "dBFS"),
    ("belowThresholdMid", -72.0, 0.0, -36.6, Scale::Linear, "dBFS"),
    ("belowThresholdLow", -72.0, 0.0, -35.6, Scale::Linear, "dBFS"),
    ("belowRatioHigh", 1.0, 99.99, 4.17, Scale::Linear, ""),
    ("belowRatioMid", 1.0, 99.99, 4.17, Scale::Linear, ""),
    ("belowRatioLow", 1.0, 99.99, 4.17, Scale::Linear, ""),
    ("attackHigh", 0.0, 1000.0, 13.5, Scale::Linear, "ms"),
    ("attackMid", 0.0, 1000.0, 22.4, Scale::Linear, "ms"),
    ("attackLow", 0.0, 1000.0, 47.8, Scale::Linear, "ms"),
    ("releaseHigh", 0.0, 1000.0, 132.0, Scale::Linear, "ms"),
    ("releaseMid", 0.0, 1000.0, 282.0, Scale::Linear, "ms"),
    ("releaseLow", 0.0, 1000.0, 282.0, Scale::Linear, "ms"),
    ("rmsTime", 0.0, 500.0, 10.0, Scale::Linear, "ms"),
    ("knee", 0.0, 36.0, 6.0, Scale::Linear, "dB"),
    ("range", 0.0, 96.0, 36.0, Scale::Linear, "dB"),
    ("balance", -18.0, 18.0, 0.0, Scale::Linear, "dB"),
    ("depthScaling", 0.0, 1.0, 1.0, Scale::Stepped, ""),
    ("stereoLink", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("autoTime", 0.0, 1.0, 0.0, Scale::Linear, ""),
    ("mix", 0.0, 1.0, 1.0, Scale::Linear, ""),
    ("feedback", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("midSide", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("lookahead", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("lookaheadLength", 0.0, 20.0, 0.0, Scale::Linear, "ms"),
    ("lowSideUpwardSuppress", 0.0, 1.0, 0.0, Scale::Stepped, ""),
];
const KEYS: [&str; COUNT] = {
    let mut keys = [""; COUNT];
    let mut i = 0;
    while i < COUNT {
        keys[i] = PARAMS[i].0;
        i += 1;
    }
    keys
};

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.lomm.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 48 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:lomm", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

// ---------------------------------------------------------------------------------------------------------------
// The unit

/// -78 dBFS: the detectors' floor
const MIN_FLOOR: f32 = 0.000_125_89;
/// How long the lookahead's ring is, ms (the knob's top)
const LOOK_MS: f32 = 20.0;
/// The crest factor at which the Auto Time knob leaves the times as they are
const AUTO_TIME_ADJUST: f32 = 5.0;
/// How fast the knobs that set a gain, a threshold, a ratio or a switch follow them, ms
const GLIDE_MS: f32 = 5.0;
/// Every amplifier of the box clips this far over 0 VU, dB (an op-amp on a wide supply): the peak where it clips,
/// 6 dBFS
const CLIP: f32 = 1.995_262_3;
/// The output amplifier's own noise, dBFS
const HISS_OUTPUT: f32 = -93.0;
/// How fast a split frequency follows its knob, ms (slower than the gains: a filter whose corner moves is a time-varying
/// system, and the slower it moves the less it rings)
const SPLIT_GLIDE_MS: f32 = 40.0;
/// How often the crossovers' coefficients are worked out while a split frequency glides, frames
const XO_STEP: usize = 8;

/// An amplifier of the box: unity gain, an op-amp's knee near its rails
#[inline]
fn amplifier(x: f32) -> f32 {
    Colour::OpAmp.shape(x * (1.0 / CLIP)) * CLIP
}

#[inline]
fn amp(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

#[inline]
fn dbfs(amplitude: f32) -> f32 {
    20.0 * amplitude.log10()
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn approach(value: &mut f32, target: f32, c: f32) {
    *value += (target - *value) * c;
}

/// A biquad's coefficients (the RBJ forms, in double precision), normalised
#[derive(Clone, Copy, Debug, Default)]
struct Coef {
    b: [f64; 3],
    a: [f64; 2],
}

#[derive(Clone, Copy)]
enum Kind {
    Low,
    High,
    All,
}

impl Coef {
    /// A second-order Butterworth low-pass or high-pass (two of them in a row are a Linkwitz-Riley of the fourth
    /// order), or the all-pass of the same Q (what a pair of them sums to)
    fn new(kind: Kind, hz: f32, rate: f32) -> Self {
        let w = std::f64::consts::TAU * f64::from((hz / rate).clamp(1e-4, 0.49));
        let alpha = w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        let a = [-2.0 * c / a0, (1.0 - alpha) / a0];
        let b = match kind {
            Kind::Low => [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            Kind::High => [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            Kind::All => [(1.0 - alpha) / a0, -2.0 * c / a0, (1.0 + alpha) / a0],
        };
        Self { b, a }
    }

    #[inline]
    fn run(&self, z: &mut [f64; 2], x: f64) -> f64 {
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        // (a decaying tail must not reach the denormals)
        if z[0].abs() < 1e-30 {
            z[0] = 0.0;
        }
        if z[1].abs() < 1e-30 {
            z[1] = 0.0;
        }
        y
    }
}

/// The two crossovers (Linkwitz-Riley, fourth order): the low band is split off at the lower frequency, what is left
/// at the higher into the mid and the high band. The low band goes through the all-pass of the higher split, so the
/// three bands sum to the input's magnitude (an all-pass of the two splits' phase), flat. A frequency that moves
/// glides (on a log scale), a coefficient at a time
#[derive(Clone, Debug)]
struct Crossover {
    rate: f32,
    /// The splits now, ln Hz: the high/mid and the mid/low
    ln_hz: [f32; 2],
    low: [Coef; 2],
    high: [Coef; 2],
    all: Coef,
    /// [split][side][section]
    z_low: [[[[f64; 2]; 2]; 2]; 2],
    z_high: [[[[f64; 2]; 2]; 2]; 2],
    z_all: [[f64; 2]; 2],
}

impl Crossover {
    fn new(rate: f32) -> Self {
        let mut x = Self {
            rate,
            ln_hz: [0.0; 2],
            low: [Coef::default(); 2],
            high: [Coef::default(); 2],
            all: Coef::default(),
            z_low: [[[[0.0; 2]; 2]; 2]; 2],
            z_high: [[[[0.0; 2]; 2]; 2]; 2],
            z_all: [[0.0; 2]; 2],
        };
        x.snap([2500.0, 88.3]);
        x
    }

    fn reset(&mut self) {
        self.z_low = [[[[0.0; 2]; 2]; 2]; 2];
        self.z_high = [[[[0.0; 2]; 2]; 2]; 2];
        self.z_all = [[0.0; 2]; 2];
    }

    fn target(&self, hz: f32) -> f32 {
        hz.clamp(10.0, self.rate * 0.49).ln()
    }

    fn coefficients(&mut self) {
        let hz = self.ln_hz.map(f32::exp);
        for k in 0..2 {
            self.low[k] = Coef::new(Kind::Low, hz[k], self.rate);
            self.high[k] = Coef::new(Kind::High, hz[k], self.rate);
        }
        self.all = Coef::new(Kind::All, hz[0], self.rate);
    }

    /// The splits go to `hz` at once
    fn snap(&mut self, hz: [f32; 2]) {
        self.ln_hz = hz.map(|h| self.target(h));
        self.coefficients();
    }

    /// One step towards `hz`: `c` of the way on the log scale
    fn follow(&mut self, hz: [f32; 2], c: f32) {
        let mut moved = false;
        for k in 0..2 {
            let t = self.target(hz[k]);
            if self.ln_hz[k] != t {
                let d = t - self.ln_hz[k];
                self.ln_hz[k] = if d.abs() < 1e-4 { t } else { self.ln_hz[k] + d * c };
                moved = true;
            }
        }
        if moved {
            self.coefficients();
        }
    }

    /// One side's sample into the high, the mid and the low band
    #[inline]
    fn split(&mut self, x: f32, ch: usize) -> [f32; 3] {
        let x = f64::from(x);
        let low = {
            let y = self.low[1].run(&mut self.z_low[1][ch][0], x);
            self.low[1].run(&mut self.z_low[1][ch][1], y)
        };
        let rest = {
            let y = self.high[1].run(&mut self.z_high[1][ch][0], x);
            self.high[1].run(&mut self.z_high[1][ch][1], y)
        };
        let high = {
            let y = self.high[0].run(&mut self.z_high[0][ch][0], rest);
            self.high[0].run(&mut self.z_high[0][ch][1], y)
        };
        let mid = {
            let y = self.low[0].run(&mut self.z_low[0][ch][0], rest);
            self.low[0].run(&mut self.z_low[0][ch][1], y)
        };
        let low = self.all.run(&mut self.z_all[ch], low);
        [high as f32, mid as f32, low as f32]
    }
}

/// A sliding maximum over the last values pushed (a monotonic queue: constant time per value)
#[derive(Clone, Debug)]
struct Window {
    value: Vec<f32>,
    at: Vec<i64>,
    head: usize,
    len: usize,
}

impl Window {
    fn new(capacity: usize) -> Self {
        Self { value: vec![0.0; capacity], at: vec![0; capacity], head: 0, len: 0 }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn push(&mut self, time: i64, x: f32) {
        let cap = self.value.len();
        while self.len > 0 && self.value[(self.head + self.len - 1) % cap] <= x {
            self.len -= 1;
        }
        let place = (self.head + self.len) % cap;
        self.value[place] = x;
        self.at[place] = time;
        self.len += 1;
    }

    /// Drops what is older than `oldest`, and gives the largest of what is left
    fn max_from(&mut self, oldest: i64) -> f32 {
        let cap = self.value.len();
        while self.len > 1 && self.at[self.head] < oldest {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.value[self.head]
    }
}

/// One band's knobs that glide
#[derive(Clone, Copy, Debug)]
struct BandKnobs {
    /// Linear gains
    input: f32,
    output: f32,
    above_threshold: f32,
    /// 1 / ratio
    above_inverse: f32,
    below_threshold: f32,
    below_inverse: f32,
    /// 1 on, 0 off
    on: f32,
}

/// The knobs that glide: a gain, a threshold, a ratio, a switch that mutes or merges bands. A step in any of them
/// would be a step in the gain (a click), so each goes to its new value over [`GLIDE_MS`]
#[derive(Clone, Copy, Debug)]
struct Glided {
    bands: [BandKnobs; 3],
    /// 1 when the split is on, 0 when its two bands are one
    split_on: [f32; 2],
    input: f32,
    output: f32,
    depth: f32,
    upward: f32,
    downward: f32,
    /// Half the knee, dB
    knee: f32,
    /// dB
    range: f32,
    /// dB
    balance: f32,
    mix: f32,
    /// 1 when the output volume goes with the depth
    scaling: f32,
}

impl Glided {
    fn toward(&mut self, to: &Glided, c: f32) {
        for (b, t) in self.bands.iter_mut().zip(&to.bands) {
            approach(&mut b.input, t.input, c);
            approach(&mut b.output, t.output, c);
            approach(&mut b.above_threshold, t.above_threshold, c);
            approach(&mut b.above_inverse, t.above_inverse, c);
            approach(&mut b.below_threshold, t.below_threshold, c);
            approach(&mut b.below_inverse, t.below_inverse, c);
            approach(&mut b.on, t.on, c);
        }
        for (s, t) in self.split_on.iter_mut().zip(&to.split_on) {
            approach(s, *t, c);
        }
        approach(&mut self.input, to.input, c);
        approach(&mut self.output, to.output, c);
        approach(&mut self.depth, to.depth, c);
        approach(&mut self.upward, to.upward, c);
        approach(&mut self.downward, to.downward, c);
        approach(&mut self.knee, to.knee, c);
        approach(&mut self.range, to.range, c);
        approach(&mut self.balance, to.balance, c);
        approach(&mut self.mix, to.mix, c);
        approach(&mut self.scaling, to.scaling, c);
    }
}

/// What the knobs mean, worked out again for each piece
#[derive(Clone, Copy, Debug)]
struct Set {
    glided: Glided,
    splits: [f32; 2],
    attack: [f32; 3],
    release: [f32; 3],
    attack_coeff: [f32; 3],
    release_coeff: [f32; 3],
    rms: bool,
    rms_coeff: f32,
    /// The Auto Time knob squared
    auto_time: f32,
    lookahead_frames: usize,
    lookahead: bool,
    feedback: bool,
    stereo_link: bool,
    suppress: bool,
    mid_side: bool,
}

/// All the sound of the unit: what a rebuilt effect takes over from the old one
struct Path {
    rate: f32,
    fresh: bool,
    /// Frames processed, counted for the crossover's steps (from the stream, not from the piece)
    counted: usize,
    glide: f32,
    /// The knobs that glide, where they are now
    glided: Glided,
    coeff_scale: f32,
    crossover: Crossover,
    crest_coeff: f32,
    // [band][side]
    level: [[f32; 2]; 3],
    rms: [[f32; 2]; 3],
    /// What the gain gave last, before the band's output volume (what a feedback detector hears)
    prev_out: [[f32; 2]; 3],
    crest_peak: [f32; 2],
    crest_rms: [f32; 2],
    // the lookahead: what the bands were and what the detectors saw, as they were; the sliding maxima of the levels
    ring_wet: Vec<[[f32; 2]; 3]>,
    ring_dry: Vec<[[f32; 2]; 3]>,
    ring_level: Vec<[[f32; 2]; 3]>,
    write: usize,
    clock: i64,
    window: [[Window; 2]; 3],
    window_length: usize,
    hiss: Hiss,
    /// The meters: each band's detected level and its level after the gain, dBFS
    display_in: [[f32; 2]; 3],
    display_out: [[f32; 2]; 3],
}

impl Path {
    fn new(rate: f32, seed: u64) -> Self {
        let delay = (LOOK_MS * 0.001 * rate).ceil() as usize + 2;
        let ring = delay + 1;
        Self {
            rate,
            fresh: true,
            counted: 0,
            glide: 1.0 - (-1.0 / (GLIDE_MS * 0.001 * rate)).exp(),
            glided: Glided {
                bands: [BandKnobs {
                    input: 1.0,
                    output: 1.0,
                    above_threshold: 0.0,
                    above_inverse: 1.0,
                    below_threshold: 0.0,
                    below_inverse: 1.0,
                    on: 1.0,
                }; 3],
                split_on: [1.0; 2],
                input: 1.0,
                output: 1.0,
                depth: 0.0,
                upward: 1.0,
                downward: 1.0,
                knee: 0.0,
                range: 0.0,
                balance: 0.0,
                mix: 1.0,
                scaling: 1.0,
            },
            coeff_scale: -2.2 / (rate * 0.001),
            crossover: Crossover::new(rate),
            crest_coeff: (-1.0 / (0.2 * rate)).exp(),
            level: [[MIN_FLOOR; 2]; 3],
            rms: [[0.0; 2]; 3],
            prev_out: [[0.0; 2]; 3],
            crest_peak: [MIN_FLOOR; 2],
            crest_rms: [MIN_FLOOR; 2],
            ring_wet: vec![[[0.0; 2]; 3]; ring],
            ring_dry: vec![[[0.0; 2]; 3]; ring],
            ring_level: vec![[[MIN_FLOOR; 2]; 3]; ring],
            write: 0,
            clock: 0,
            window: core::array::from_fn(|_| core::array::from_fn(|_| Window::new(ring + 2))),
            window_length: usize::MAX,
            hiss: Hiss::new(seed),
            display_in: [[MIN_FLOOR; 2]; 3].map(|b| b.map(dbfs)),
            display_out: [[MIN_FLOOR; 2]; 3].map(|b| b.map(dbfs)),
        }
    }

    /// The frames the lookahead delays the signal by
    fn delay(&self) -> usize {
        self.ring_wet.len() - 1
    }

    fn reset(&mut self) {
        self.fresh = true;
        self.counted = 0;
        self.crossover.reset();
        self.level = [[MIN_FLOOR; 2]; 3];
        self.rms = [[0.0; 2]; 3];
        self.prev_out = [[0.0; 2]; 3];
        self.crest_peak = [MIN_FLOOR; 2];
        self.crest_rms = [MIN_FLOOR; 2];
        self.ring_wet.fill([[0.0; 2]; 3]);
        self.ring_dry.fill([[0.0; 2]; 3]);
        self.ring_level.fill([[MIN_FLOOR; 2]; 3]);
        self.write = 0;
        self.window.iter_mut().flatten().for_each(Window::clear);
        self.window_length = usize::MAX;
        self.display_in = [[MIN_FLOOR; 2]; 3].map(|b| b.map(dbfs));
        self.display_out = self.display_in;
    }

    fn coeff(&self, ms: f32) -> f32 {
        if ms == 0.0 { 0.0 } else { (self.coeff_scale / ms).exp() }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], s: &Set) {
        if self.fresh {
            self.glided = s.glided;
            self.crossover.snap(s.splits);
            self.fresh = false;
        }
        if s.lookahead_frames != self.window_length {
            self.window_length = s.lookahead_frames;
            self.window.iter_mut().flatten().for_each(Window::clear);
        }
        let ring = self.ring_wet.len();
        let delay = ring - 1;
        let look = s.lookahead_frames.min(delay);
        let glide = self.glide;
        let crossover_glide = 1.0 - (-(XO_STEP as f32) / (SPLIT_GLIDE_MS * 0.001 * self.rate)).exp();
        for frame in frames.iter_mut() {
            self.glided.toward(&s.glided, glide);
            self.counted = self.counted.wrapping_add(1);
            if self.counted % XO_STEP == 1 {
                self.crossover.follow(s.splits, crossover_glide);
            }
            let g = self.glided;
            let balance = amp(g.balance);
            let side_gain = [1.0 / balance, balance];
            let knee = if g.knee < 1e-3 { 0.0 } else { g.knee };
            let range = g.range;
            let mut x = *frame;
            // Mid and side, the side 6 dB louder to bring it near the mid
            if s.mid_side {
                let l = x[0];
                x[0] = (x[0] + x[1]) * 0.5;
                x[1] = l - x[1];
            }
            let w = self.write;
            let mut dry = [[0.0f32; 2]; 3];
            let mut wet = [[0.0f32; 2]; 3];
            let mut gain = [[0.0f32; 2]; 3];
            for i in 0..2 {
                // The crest factor, for the Auto Time knob: the higher, the faster
                let sq = x[i] * x[i];
                self.crest_peak[i] =
                    MIN_FLOOR.max(sq).max(self.crest_coeff * self.crest_peak[i] + (1.0 - self.crest_coeff) * sq);
                self.crest_rms[i] = MIN_FLOOR.max(self.crest_coeff * self.crest_rms[i] + (1.0 - self.crest_coeff) * sq);
                let crest = self.crest_peak[i] / self.crest_rms[i];
                let crest_adjusted = ((crest - AUTO_TIME_ADJUST) * s.auto_time) + AUTO_TIME_ADJUST;

                // The crossovers (a split that is off leaves its two bands as one)
                let mut b = self.crossover.split(x[i], i);
                b[1] += (1.0 - g.split_on[0]) * b[0];
                b[0] *= g.split_on[0];
                b[1] += (1.0 - g.split_on[1]) * b[2];
                b[2] *= g.split_on[1];

                for j in 0..3 {
                    let band = &g.bands[j];
                    dry[j][i] = b[j] * band.on;
                    // The band's input amplifier: its own knob, the input volume and the balance, then the op-amp
                    wet[j][i] = amplifier(dry[j][i] * band.input * g.input * side_gain[i]);
                    // The detector hears the input amplifier's output, or (feedback) what the gain gave last
                    let heard = if s.feedback { self.prev_out[j][i] } else { wet[j][i] };
                    let detect = if s.rms {
                        self.rms[j][i] =
                            (s.rms_coeff * self.rms[j][i] + (1.0 - s.rms_coeff) * heard * heard).max(1e-24);
                        MIN_FLOOR.max(self.rms[j][i].sqrt())
                    } else {
                        MIN_FLOOR.max(heard.abs())
                    };
                    let rising = detect > self.level[j][i];
                    let coeff = if s.auto_time != 0.0 {
                        let ms = if rising { s.attack[j] } else { s.release[j] };
                        self.coeff(AUTO_TIME_ADJUST * ms / crest_adjusted)
                    } else if rising {
                        s.attack_coeff[j]
                    } else {
                        s.release_coeff[j]
                    };
                    self.level[j][i] = MIN_FLOOR.max(self.level[j][i] * coeff + (1.0 - coeff) * detect);

                    // The lookahead: the largest level from the signal's moment to the lookahead after it
                    self.ring_level[w][j][i] = self.level[j][i];
                    let seen = if s.lookahead {
                        let back = delay - look;
                        let level = self.ring_level[(w + ring - back) % ring][j][i];
                        self.window[j][i].push(self.clock - back as i64, level);
                        self.window[j][i].max_from(self.clock - delay as i64)
                    } else {
                        self.level[j][i]
                    };
                    let y_db = dbfs(seen);

                    // Downward
                    let (a_thr, a_inv) = (band.above_threshold, band.above_inverse);
                    let mut above = if y_db - a_thr < -knee {
                        y_db
                    } else if y_db - a_thr < knee {
                        let t = y_db - a_thr + knee;
                        y_db + (a_inv - 1.0) * t * t / (4.0 * knee)
                    } else {
                        a_thr + (y_db - a_thr) * a_inv
                    };
                    if above < y_db {
                        let amount = g.downward * g.depth;
                        above =
                            if amount <= 1.0 { lerp(y_db, above, amount) } else { lerp(above, a_thr, amount - 1.0) };
                    }
                    // Upward
                    let (b_thr, b_inv) = (band.below_threshold, band.below_inverse);
                    let mut below = if y_db - b_thr > knee {
                        y_db
                    } else if b_thr - y_db < knee {
                        let t = b_thr - y_db + knee;
                        y_db + (1.0 - b_inv) * t * t / (4.0 * knee)
                    } else {
                        b_thr + (y_db - b_thr) * b_inv
                    };
                    if below > y_db {
                        let amount = g.upward * g.depth;
                        below =
                            if amount <= 1.0 { lerp(y_db, below, amount) } else { lerp(below, b_thr, amount - 1.0) };
                    }

                    self.display_in[j][i] = y_db;
                    let mut gain_db = (above - y_db) + (below - y_db);
                    if s.suppress && gain_db > 0.0 && j == 2 && i == 1 {
                        gain_db = 0.0;
                    }
                    gain[j][i] = gain_db.min(range);
                    self.display_out[j][i] = dbfs(MIN_FLOOR).max(y_db + gain[j][i]);
                }
            }
            // Linked: both sides by the more reduced
            if s.stereo_link {
                for j in 0..3 {
                    let (d_in, d_out) = (self.display_in[j], self.display_out[j]);
                    if gain[j][1] < gain[j][0] {
                        gain[j][0] = gain[j][1];
                        self.display_out[j][0] = d_in[0] - (d_in[1] - d_out[1]);
                    } else {
                        gain[j][1] = gain[j][0];
                        self.display_out[j][1] = d_in[1] - (d_in[0] - d_out[0]);
                    }
                }
            }

            // The signal comes out late by the ring when the lookahead is on (the dry too, in step)
            self.ring_wet[w] = wet;
            self.ring_dry[w] = dry;
            let oldest = (w + 1) % ring;
            let (wet, dry) = if s.lookahead { (self.ring_wet[oldest], self.ring_dry[oldest]) } else { (wet, dry) };
            self.write = oldest;
            self.clock += 1;

            let out_volume = lerp(1.0, g.output, g.mix * lerp(1.0, g.depth, g.scaling));
            for i in 0..2 {
                let mut sum = 0.0;
                for j in 0..3 {
                    let processed = wet[j][i] * amp(gain[j][i]);
                    self.prev_out[j][i] = processed;
                    sum += lerp(dry[j][i], processed * g.bands[j].output, g.mix);
                }
                x[i] = sum * out_volume;
            }
            if s.mid_side {
                let m = x[0];
                x[0] += x[1] * 0.5;
                x[1] = m - (x[1] * 0.5);
            }
            *frame = x;
        }
        // The output amplifier, and its noise
        for frame in frames.iter_mut() {
            *frame = [amplifier(frame[0]), amplifier(frame[1])];
        }
        self.hiss.add(frames, HISS_OUTPUT);
    }
}

struct Multiband {
    knobs: Knobs<COUNT>,
    path: Path,
}

impl Multiband {
    fn set(&self) -> Set {
        let k = &self.knobs;
        let path = &self.path;
        // Band j (0 high, 1 mid, 2 low): its knobs are j places after the high band's
        let band = |j: usize| BandKnobs {
            input: amp(k.get(13 + j)),
            output: amp(k.get(16 + j)),
            above_threshold: k.get(19 + j),
            above_inverse: 1.0 / k.get(22 + j),
            below_threshold: k.get(25 + j),
            below_inverse: 1.0 / k.get(28 + j),
            on: if k.on(10 + j) { 1.0 } else { 0.0 },
        };
        let time = k.get(1);
        let attack = [0, 1, 2].map(|j| k.get(31 + j) * time);
        let release = [0, 1, 2].map(|j| k.get(34 + j) * time);
        let rms_time = k.get(37);
        let lookahead = k.on(47);
        let auto = k.get(43);
        Set {
            glided: Glided {
                bands: [band(0), band(1), band(2)],
                split_on: [if k.on(8) { 1.0 } else { 0.0 }, if k.on(9) { 1.0 } else { 0.0 }],
                input: amp(k.get(2)),
                output: amp(k.get(3)),
                depth: k.get(0),
                upward: k.get(4),
                downward: k.get(5),
                knee: k.get(38) * 0.5,
                range: k.get(39),
                balance: k.get(40),
                mix: k.get(44),
                scaling: if k.on(41) { 1.0 } else { 0.0 },
            },
            splits: [k.get(6), k.get(7)],
            attack,
            release,
            attack_coeff: attack.map(|ms| path.coeff(ms)),
            release_coeff: release.map(|ms| path.coeff(ms)),
            rms: rms_time > 0.0,
            rms_coeff: if rms_time > 0.0 { (-1.0 / (rms_time * 0.001 * path.rate)).exp() } else { 0.0 },
            auto_time: auto * auto,
            lookahead_frames: (k.get(48) * 0.001 * path.rate).ceil() as usize,
            lookahead,
            // (the legacy: no feedback with the lookahead)
            feedback: k.on(45) && !lookahead,
            stereo_link: k.on(42),
            suppress: k.on(49) && k.on(46),
            mid_side: k.on(46),
        }
    }
}

impl Effect for Multiband {
    // the balance and mid/side
    const MONO_REST: &'static [(usize, f32)] = &[(40, 0.0), (46, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.set();
        self.path.run(frames, &s);
    }

    fn reset(&mut self) {
        self.path.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.path, &mut old.path);
        true
    }

    fn latency(&self) -> u32 {
        if self.knobs.on(47) { self.path.delay() as u32 } else { 0 }
    }

    fn display(&mut self, frame: &mut [u8]) {
        let (i, o) = (self.path.display_in, self.path.display_out);
        put_f32s(
            frame,
            &[
                i[0][0], i[0][1], i[1][0], i[1][1], i[2][0], i[2][1], o[0][0], o[0][1], o[1][0], o[1][1], o[2][0],
                o[2][1],
            ],
        );
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x10aa_b3d5u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Multiband { knobs, path: Path::new(rate, seed) })
    })
}
/// The legacy knobs' names, for importing legacy projects: (legacy name, key)
pub const LEGACY_NAMES: [(&str, &str); COUNT] = [
    ("Depth", "depth"),
    ("Time", "time"),
    ("Input Volume", "inputVolume"),
    ("Output Volume", "outputVolume"),
    ("Upward Depth", "upwardDepth"),
    ("Downward Depth", "downwardDepth"),
    ("High/Mid Split", "highMidSplit"),
    ("Mid/Low Split", "midLowSplit"),
    ("Enable High/Mid Split", "highMidSplitEnabled"),
    ("Enable Mid/Low Split", "midLowSplitEnabled"),
    ("Enable High Band", "highBandEnabled"),
    ("Enable Mid Band", "midBandEnabled"),
    ("Enable Low Band", "lowBandEnabled"),
    ("High Input Volume", "highInputVolume"),
    ("Mid Input Volume", "midInputVolume"),
    ("Low Input Volume", "lowInputVolume"),
    ("High Output Volume", "highOutputVolume"),
    ("Mid Output Volume", "midOutputVolume"),
    ("Low Output Volume", "lowOutputVolume"),
    ("Above Threshold High", "aboveThresholdHigh"),
    ("Above Threshold Mid", "aboveThresholdMid"),
    ("Above Threshold Low", "aboveThresholdLow"),
    ("Above Ratio High", "aboveRatioHigh"),
    ("Above Ratio Mid", "aboveRatioMid"),
    ("Above Ratio Low", "aboveRatioLow"),
    ("Below Threshold High", "belowThresholdHigh"),
    ("Below Threshold Mid", "belowThresholdMid"),
    ("Below Threshold Low", "belowThresholdLow"),
    ("Below Ratio High", "belowRatioHigh"),
    ("Below Ratio Mid", "belowRatioMid"),
    ("Below Ratio Low", "belowRatioLow"),
    ("Attack High", "attackHigh"),
    ("Attack Mid", "attackMid"),
    ("Attack Low", "attackLow"),
    ("Release High", "releaseHigh"),
    ("Release Mid", "releaseMid"),
    ("Release Low", "releaseLow"),
    ("RMS Time", "rmsTime"),
    ("Knee", "knee"),
    ("Range", "range"),
    ("Balance", "balance"),
    ("Scale output volume with Depth", "depthScaling"),
    ("Stereo Link", "stereoLink"),
    ("Auto Time", "autoTime"),
    ("Mix", "mix"),
    ("Feedback", "feedback"),
    ("Mid/Side", "midSide"),
    ("Lookahead", "lookahead"),
    ("Lookahead Length", "lookaheadLength"),
    ("Suppress upward compression for side band", "lowSideUpwardSuppress"),
];
