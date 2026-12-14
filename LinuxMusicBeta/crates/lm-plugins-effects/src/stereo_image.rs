//! Stereo Image Tools (N30 of `docs/ladspa-port-inventory.md`): five stereo-image plugins of the LADSPA sets, ported to
//! Rust as the modes of one unit (a choice field `mode`), each with the plugin's own ranges and defaults where a
//! default is not inert:
//!
//! - `pan` (CAPS `Pan`, C* Pan by Tim Goetze): a mono source panned by a constant-power law (`pan`, -1 to 1), with
//!   a width (`panWidth`, 0 to 1) that adds the source back through a damped delay (`panTime`, 0.1 to 40 ms) on the
//!   other side, and a mono switch (`panMono`) that makes both sides the same mean. The source is the mean of the two
//!   inputs. The delay line is a power-of-two ring, the damper a one-pole low-pass at 400 Hz, as in the C++.
//! - `karaoke` (swh `karaoke_1409`, Steve Harris): the centre (`vocal`, -70 to 0 dB) against the sides. Its twist:
//!   `bassKeep` (a switch) keeps the centre below `bassSplit` (40 to 400 Hz) at full level, so the gain only removes
//!   the centre above that frequency: the bass and the kick stay. The split is a fourth-order Linkwitz-Riley
//!   low-pass on the centre, its complement the high part, so the two add back exactly at unity gain.
//! - `spatialiser` (swh `matrixSpatialiser_1422`): widening by a matrix of sine and cosine gains, no delay, `spatialWidth`
//!   from -512 to 512 (a whole turn is 1024: the neutral point is 0, the phase is that of the C's approximation).
//! - `encode` (swh `matrixStMS_1420`): stereo to mid and side, (L+R)/2 and (L-R)/2.
//! - `decode` (swh `matrixMSSt_1421`): mid and side to stereo, L = M + S*width, R = M - S*width (`decodeWidth`, 0 to 2).
//!
//! The twists of the two matrices (the M and S gains of `midGain` and `sideGain`, in dB, and the `solo` choice): each
//! component goes out with its gain; `solo` hears one component alone as a stereo signal, the mid centred on both
//! sides and the side as its difference (`S`, `-S`), the same in both matrices.
//!
//! The defaults that are not the LADSPA ones: `panWidth` 0.5 (at 0 the Pan is only a mono pan), `vocal` -70 dB (the
//! karaoke removes the centre; at the LADSPA 0 dB the unit does nothing), `spatialWidth` 48 (at 0 the spatialiser is
//! the identity), `decodeWidth` 1 as the plugin's. The defaults are blessed in `tests/data/stereoimage/defaults.json`.
//!
//! Copyright lines of the sources: CAPS (`Pan.cc`), "Copyright 2002-11 Tim Goetze <tim@quitte.de>", GPL; swh (`karaoke`,
//! `matrixStMS`, `matrixMSSt`, `matrixSpatialiser`), "Steve Harris <steve@plugin.org.uk>", GPL. Ported to Rust;
//! distributed under the program's GPL-2.0-or-later.
//!
//! Arithmetic: the swh plugins are compiled with `-O3 -ffast-math`, the CAPS one with `-O2`; the ports keep the order of
//! the C operations in single precision where the C is float, and the double where the C is double (the Pan's angle,
//! its damper). The spatialiser's smoothing is the C's per-sample glide at its block of 256 frames (the factor 7/256),
//! so the port does not depend on how the host cuts its pieces; the A/B references are rendered at that block.
//!
//! Departures, and why: the LADSPA `run_adding` paths are not ported (the rack mixes). None of the five reports a
//! latency (the Pan's delay is internal to its sound, not a delay of the signal's dry side) and the unit reports none.
//! The spatialiser starts its glide from unity on both sides, the gains of its neutral point, as the compiled plugin
//! does (measured on the reference's first samples).
//!
//! Control glides (the coordinator's decision): every continuous control glides over each block of the host, its gains,
//! levels and width linearly, the Pan's delay as a linear mix of the two samples either side of a fractional delay.
//! A constant control is exactly the original's arithmetic. The Pan's delay time is left out of the click test as in
//! `delay_lab`: a moving delay time is a pitch glide by design.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use lm_dsp::small_effects::Ramp;

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "stereoimage";

/// A knob's glide with both ends clamped to its range
fn clamped(r: Ramp, lo: f32, hi: f32) -> Ramp {
    Ramp { from: r.from.clamp(lo, hi), to: r.to.clamp(lo, hi) }
}

/// The knobs, in the order of the schema's params
const PAN: usize = 0;
const PAN_WIDTH: usize = 1;
const PAN_TIME: usize = 2;
const PAN_MONO: usize = 3;
const VOCAL: usize = 4;
const BASS_KEEP: usize = 5;
const BASS_SPLIT: usize = 6;
const SPATIAL_WIDTH: usize = 7;
const DECODE_WIDTH: usize = 8;
const MID_GAIN: usize = 9;
const SIDE_GAIN: usize = 10;
const KEYS: [&str; 11] = [
    "pan",
    "panWidth",
    "panTime",
    "panMono",
    "vocal",
    "bassKeep",
    "bassSplit",
    "spatialWidth",
    "decodeWidth",
    "midGain",
    "sideGain",
];

/// The modes, a choice field of the state
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Pan,
    Karaoke,
    Spatialiser,
    Encode,
    Decode,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Pan, Mode::Karaoke, Mode::Spatialiser, Mode::Encode, Mode::Decode];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Pan => "pan",
            Mode::Karaoke => "karaoke",
            Mode::Spatialiser => "spatialiser",
            Mode::Encode => "encode",
            Mode::Decode => "decode",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }
}

const MODE_KEYS: [&str; 5] = ["pan", "karaoke", "spatialiser", "encode", "decode"];
const DEFAULT_MODE: Mode = Mode::Pan;

/// What the matrices hear alone (a choice field of the state)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solo {
    Off,
    Mid,
    Side,
}

impl Solo {
    pub fn key(self) -> &'static str {
        match self {
            Solo::Off => "off",
            Solo::Mid => "mid",
            Solo::Side => "side",
        }
    }

    pub fn from_key(key: &str) -> Option<Solo> {
        [Solo::Off, Solo::Mid, Solo::Side].into_iter().find(|s| s.key() == key)
    }
}

const SOLO_KEYS: [&str; 3] = ["off", "mid", "side"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.stereoimage.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:stereoimage", 1)
            .param(ParamSpec::new(KEYS[PAN], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[PAN_WIDTH], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[PAN_TIME], 0.1, 40.0, 10.0))
            .param(ParamSpec::new(KEYS[PAN_MONO], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[VOCAL], -70.0, 0.0, -70.0))
            .param(ParamSpec::new(KEYS[BASS_KEEP], 0.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[BASS_SPLIT], 40.0, 400.0, 120.0))
            .param(ParamSpec::new(KEYS[SPATIAL_WIDTH], -512.0, 512.0, 48.0))
            .param(ParamSpec::new(KEYS[DECODE_WIDTH], 0.0, 2.0, 1.0))
            .param(ParamSpec::new(KEYS[MID_GAIN], -24.0, 12.0, 0.0))
            .param(ParamSpec::new(KEYS[SIDE_GAIN], -24.0, 12.0, 0.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE.key()))
            .field(FieldSpec::choice("solo", &SOLO_KEYS, Solo::Off.key())),
    ]
}

/// swh `matrixSpatialiser`: the neutral point of its phase, and the factor that brings its gains to unity
const NEUTRAL_PHASE: i32 = 128;
const EQUAL_GAIN_TO_UNITY: f32 = 4.0 / 3.0;
/// The C's smoothing factor: per sample, `7 / block`, at its block of 256 frames
const SMOOTH: f32 = 7.0 / 256.0;

/// swh's `sin_cos_approx` (Olli Niemitalo's quadrature approximation): (sin, cos) of a phase of 1024 to the turn
fn sin_cos_approx(phase: i32) -> (f32, f32) {
    const BITS_PER_QUARTER: i32 = 8;
    let modphase = (phase & ((1 << BITS_PER_QUARTER) - 1)) as f32 * 1.0 / (1 << BITS_PER_QUARTER) as f32;
    let quarter = phase & (3 << BITS_PER_QUARTER);
    if quarter == 0 {
        let x = modphase - 0.5;
        let temp = 0.75 - x * x;
        (temp + x, temp - x)
    } else if quarter == 1 << BITS_PER_QUARTER {
        let x = 0.5 - modphase;
        let temp = 0.75 - x * x;
        (x + temp, x - temp)
    } else if quarter == 2 << BITS_PER_QUARTER {
        let x = modphase - 0.5;
        let temp = x * x - 0.75;
        (temp - x, temp + x)
    } else {
        let x = modphase - 0.5;
        let temp = 0.75 - x * x;
        (x - temp, x + temp)
    }
}

/// The CAPS delay line and its damper: `DSP::Delay` (a ring of a power of two, read `t` samples back, written at a
/// write index that starts at the delay's length), then `OnePoleLP` at 400 Hz; the denormal guard `normal` flips sign
/// on every sample, as the C's does
#[derive(Debug)]
struct PanLine {
    ring: Vec<f32>,
    mask: usize,
    write: usize,
    y1: f32,
    a0: f32,
    b1: f32,
    normal: f32,
}

impl PanLine {
    fn new(rate: f64) -> PanLine {
        let n = (0.040 * rate) as usize;
        let len = n.next_power_of_two();
        // OnePoleLP::set_f(400 / fs): a0 = exp(-2 pi fc) as float, b1 = 1 - a0 in double then float
        let d = (-2.0 * PI * (400.0 / rate)).exp();
        PanLine {
            ring: vec![0.0; len],
            mask: len - 1,
            write: n,
            y1: 0.0,
            a0: d as f32,
            b1: (1.0 - d) as f32,
            normal: 5e-14,
        }
    }

    /// The input `d` samples back (before this sample is put), damped. A whole `d` is read as the C does; a fraction,
    /// while the delay glides, is the linear mix of the two samples either side of it (with no fraction the mix is
    /// the sample itself, exactly)
    fn tap_at(&mut self, d: f32) -> f32 {
        let whole = d.floor();
        let i = whole as usize;
        let frac = d - whole;
        let a = self.ring[(self.write.wrapping_sub(i)) & self.mask];
        let b = self.ring[(self.write.wrapping_sub(i + 1)) & self.mask];
        let x = a + (b - a) * frac;
        self.y1 = self.a0 * x + self.b1 * self.y1;
        self.y1
    }

    fn put(&mut self, x: f32) {
        self.ring[self.write] = x + self.normal;
        self.normal = -self.normal;
        self.write = (self.write + 1) & self.mask;
    }

    /// The CAPS `activate`: the ring and the damper's memory cleared, the write index and the guard kept
    fn reset(&mut self) {
        self.ring.fill(0.0);
        self.y1 = 0.0;
    }
}

/// A biquad (direct form II transposed), in double
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    /// The RBJ low-pass at `fc` with quality `q`
    fn lowpass(fc: f64, q: f64, rate: f64) -> Biquad {
        let w0 = 2.0 * PI * fc / rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 - cos) / 2.0 / a0;
        Biquad { b0, b1: (1.0 - cos) / a0, b2: b0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0, z1: 0.0, z2: 0.0 }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// The karaoke's split of the centre: two Butterworth second-order low-passes (a fourth-order Linkwitz-Riley)
#[derive(Clone, Copy, Debug, Default)]
struct BassSplit {
    stages: [Biquad; 2],
    fc: f64,
}

impl BassSplit {
    fn new(fc: f64, rate: f64) -> BassSplit {
        let mut s = BassSplit { stages: [Biquad::default(); 2], fc: 0.0 };
        s.tune(fc, rate);
        s
    }

    /// Retunes the two stages; their memories stay, so a moved split glides on the sound it has
    fn tune(&mut self, fc: f64, rate: f64) {
        if fc != self.fc {
            self.fc = fc;
            for stage in &mut self.stages {
                let (z1, z2) = (stage.z1, stage.z2);
                *stage = Biquad::lowpass(fc, FRAC_1_SQRT_2, rate);
                stage.z1 = z1;
                stage.z2 = z2;
            }
        }
    }

    fn low(&mut self, x: f64) -> f64 {
        let y = self.stages[0].process(x);
        self.stages[1].process(y)
    }
}

/// The swh spatialiser's gains: the mid and side gains the glide runs towards, and the glide's own
#[derive(Clone, Copy, Debug)]
struct Spatial {
    m: f32,
    s: f32,
}

impl Spatial {
    /// The gains the glide starts from: unity on both sides, as the compiled plugin's first sample shows (measured
    /// from the reference renders; the C's `activate` is at the neutral point, which is unity once normalised)
    fn activated() -> Spatial {
        Spatial { m: 1.0, s: 1.0 }
    }

    /// The targets of a width (the C's per block computation)
    fn target(width: f32) -> (f32, f32) {
        let phase = width.clamp(-512.0, 512.0).round() as i32 + NEUTRAL_PHASE;
        let (s, c) = sin_cos_approx(phase);
        (c * EQUAL_GAIN_TO_UNITY, s * EQUAL_GAIN_TO_UNITY)
    }
}

/// The unit's algorithm, one copy per pair of channels
#[derive(Debug)]
pub struct StereoImage {
    knobs: Knobs<11>,
    mode: Mode,
    solo: Solo,
    rate: f64,
    line: PanLine,
    bass: BassSplit,
    spatial: Spatial,
}

impl StereoImage {
    fn new(knobs: Knobs<11>, mode: Mode, solo: Solo, rate: f64) -> StereoImage {
        StereoImage {
            knobs,
            mode,
            solo,
            rate,
            line: PanLine::new(rate),
            bass: BassSplit::new(120.0, rate),
            spatial: Spatial::activated(),
        }
    }

    /// The pan's gains of a position, left and right (the C's `set_pan`)
    fn pan_gains(pan: f32) -> (f32, f32) {
        let phi = (f64::from(pan) + 1.0) * PI * 0.25;
        (phi.cos() as f32, phi.sin() as f32)
    }

    /// The Pan over a piece: the gains, the width and the delay glide from where they were to where they are, over
    /// the piece (a moved control is a glide, not a step; with no move each value is the C's, exactly)
    fn pan_piece(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let pan = clamped(self.knobs.ramp(PAN), -1.0, 1.0);
        let (l0, r0) = Self::pan_gains(pan.from);
        let (l1, r1) = Self::pan_gains(pan.to);
        let (gain_l, gain_r) = (Ramp { from: l0, to: l1 }, Ramp { from: r0, to: r1 });
        let g = clamped(self.knobs.ramp(PAN_WIDTH), 0.0, 1.0);
        // the delay in whole samples, as the C truncates it, at both ends of the glide
        let samples = |ms: f32| (f64::from(ms) * self.rate * 0.001) as usize as f32;
        let t = clamped(self.knobs.ramp(PAN_TIME), 0.1, 40.0);
        let delay = Ramp { from: samples(t.from), to: samples(t.to) };
        let mono = self.knobs.on(PAN_MONO);
        for (i, frame) in frames.iter_mut().enumerate() {
            let (gl, gr, g, d) = (gain_l.at(i, n), gain_r.at(i, n), g.at(i, n), delay.at(i, n));
            let (width_l, width_r) = (g * gr, g * gl);
            let x = (frame[0] + frame[1]) * 0.5;
            let xt = self.line.tap_at(d);
            self.line.put(x);
            if mono {
                let y = (gl * x + gr * x + width_l * xt + width_r * xt) * 0.5;
                *frame = [y, y];
            } else {
                *frame = [gl * x + width_l * xt, gr * x + width_r * xt];
            }
        }
    }

    fn karaoke_piece(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let vocal = clamped(self.knobs.ramp(VOCAL), -70.0, 0.0);
        let coef_of = |vocal: f32| 10f32.powf(vocal * 0.05) * 0.5;
        let coef = Ramp { from: coef_of(vocal.from), to: coef_of(vocal.to) };
        let keep = self.knobs.on(BASS_KEEP);
        self.bass.tune(f64::from(self.knobs.get(BASS_SPLIT).clamp(40.0, 400.0)), self.rate);
        for (i, frame) in frames.iter_mut().enumerate() {
            let coef = coef.at(i, n);
            let gain = coef * 2.0;
            let (l, r) = (frame[0], frame[1]);
            let m = l + r;
            let s = l - r;
            // the centre's low part, always followed so that the split keeps its memory
            let mid = m * 0.5;
            let low = self.bass.low(f64::from(mid)) as f32;
            let high = mid - low;
            *frame = if keep {
                let centre = low + high * gain;
                [centre + s * 0.5, centre - s * 0.5]
            } else {
                [m * coef + s * 0.5, m * coef - s * 0.5]
            };
        }
    }

    fn spatialiser_piece(&mut self, frames: &mut [[f32; 2]]) {
        let (m_target, s_target) = Spatial::target(self.knobs.get(SPATIAL_WIDTH));
        let lp = SMOOTH;
        let lp_i = 1.0 - lp;
        let mut sp = self.spatial;
        for frame in frames.iter_mut() {
            sp.m = sp.m * lp_i + m_target * lp;
            sp.s = sp.s * lp_i + s_target * lp;
            let (l, r) = (frame[0], frame[1]);
            let mid = (l + r) * 0.5 * sp.m;
            let side = (l - r) * 0.5 * sp.s;
            *frame = [mid + side, mid - side];
        }
        self.spatial = sp;
    }

    fn matrix_piece(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let gain_of = |db: f32| 10f32.powf(db / 20.0);
        let (mid, side) = (self.knobs.ramp(MID_GAIN), self.knobs.ramp(SIDE_GAIN));
        let mg = Ramp { from: gain_of(mid.from), to: gain_of(mid.to) };
        let sg = Ramp { from: gain_of(side.from), to: gain_of(side.to) };
        let w = clamped(self.knobs.ramp(DECODE_WIDTH), 0.0, 2.0);
        let solo = self.solo;
        for (i, frame) in frames.iter_mut().enumerate() {
            let (mg, sg, w) = (mg.at(i, n), sg.at(i, n), w.at(i, n));
            let (l, r) = (frame[0], frame[1]);
            *frame = match self.mode {
                Mode::Encode => {
                    let m = (l + r) * 0.5 * mg;
                    let s = (l - r) * 0.5 * sg;
                    match solo {
                        Solo::Off => [m, s],
                        Solo::Mid => [m, m],
                        Solo::Side => [s, -s],
                    }
                }
                _ => {
                    let m = l * mg;
                    let s = r * sg;
                    match solo {
                        Solo::Off => [m + s * w, m - s * w],
                        Solo::Mid => [m, m],
                        Solo::Side => [s * w, -s * w],
                    }
                }
            };
        }
    }
}

impl Effect for StereoImage {
    /// Only the pan sets the two sides apart and rests on a mono channel. The pan's width (its crossfeed of the delayed
    /// copy) and the spatialiser's width (its mid gain) act on a mono signal as they do on a stereo one with the same
    /// signal on both sides, so they are kept
    const MONO_REST: &'static [(usize, f32)] = &[(PAN, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        match self.mode {
            Mode::Pan => self.pan_piece(frames),
            Mode::Karaoke => self.karaoke_piece(frames),
            Mode::Spatialiser => self.spatialiser_piece(frames),
            Mode::Encode | Mode::Decode => self.matrix_piece(frames),
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.line.reset();
        self.bass = BassSplit::new(self.bass.fc, self.rate);
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.line, &mut old.line);
        std::mem::swap(&mut self.bass, &mut old.bass);
        self.spatial = old.spatial;
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let solo = StateView::new(state).choice("solo", Solo::from_key)?;
    let rate = f64::from(cx.spec.sample_rate);
    EffectProcessor::build(cx, || Ok(StereoImage::new(knobs, mode, solo, rate)))
}
