//! TAP Dynamics (Copyright (C) 2004 Tom Szilagyi, TAP Plugins, GPL-2.0-or-later), ported to Rust from the C of
//! `legado/plugins/LadspaEffect/tap/tap-plugins/tap_dynamics_st.c` and `tap_dynamics_m.c`; distributed under the
//! program's GPL-2.0-or-later.
//!
//! One unit for the mono and the stereo plugin: the channel's count decides. A mono channel runs the stereo algorithm
//! on its one signal on both sides (the processor's mono rule), and the two sides of such a run are the same, so the
//! stereo link has nothing to link there. The unit is a compressor, limiter, expander or gate that takes its gain
//! from a transfer curve read at the level of the signal:
//!
//! - the detector: each side's squares are summed over four samples, and the mean of those sums over 64 windows
//!   (about 5.3 ms at 48 kHz) is the level's root, the RMS. Its attack and release (the time constants 4-500 ms and
//!   4-1000 ms) follow the level as a one-pole curve with a 256-step table, the original's `as[]`;
//! - the envelope's level in dB, `20 log10(2 env / 2^31)` (0 dB at half the scale), is read on the transfer curve
//!   chosen by the function, at the level plus the offset gain: the curve gives a gain change in dB, the gain it asks
//!   for is `db2lin` of that;
//! - the stereo link, for a stereo channel: independent (each side on its own), average (the mean of the two curves'
//!   answers), or maximum (the larger of the two answers, so the louder side rules both);
//! - the gain of each side ramps to its curve's answer, with a one-pole smoothing that follows the attack-release
//!   table; the output is input times that gain times the makeup gain.
//!
//! Parameters `attack` (4-500 ms, 128), `release` (4-1000 ms, 502), `offsetGain` (-20 to 20 dB, 0) and `makeupGain`
//! (-20 to 20 dB, 0). Fields: `function` (the fifteen transfer curves of the original, `compress2to1At6` the first,
//! as in the original's Function list; the default is the first) and `stereoMode` (`independent`, `average`,
//! `maximum`; `independent`). The window's live frame: the envelope volume of each side and the gain adjustment of
//! each side (dB, after the stereo link), four little-endian `f32`, as the original's output ports.
//!
//! Departure: the four controls glide over each piece of the block (the coordinator's rule for every LADSPA port), where
//! the original takes each control once per block; a control that does not move is the original's constant, to the bit.
//!
//! Fixed-point, as the original's default build: the sample squares are integers of 2^31 scale (the detector's
//! windows are 64-bit integers that stay far from their limit below full scale), so the arithmetic (the truncations,
//! the float-to-integer conversions) is kept as the original does it, to be A/B-able sample by sample.
//!
//! No latency (the original reports none). The transfer curves are the TAP presets' own points.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "curvedynamics";
const KEYS: [&str; 4] = ["attack", "release", "offsetGain", "makeupGain"];

/// The transfer curves' names, in the original's order (the Function port's values 0 to 14)
pub const FUNCTION_KEYS: [&str; 15] = [
    "compress2to1At6",
    "compress2to1At9",
    "compress2to1At12",
    "compress2to1At18",
    "compress2p5to1At12",
    "compress3to1At12",
    "compress3to1At15",
    "compressGate",
    "expander",
    "limit6",
    "limit12",
    "gateHard35",
    "softLimit",
    "softKneeGate24",
    "softGate36",
];

/// The stereo link's names, in the original's order (the Stereo Mode port's values 0 to 2)
pub const LINK_KEYS: [&str; 3] = ["independent", "average", "maximum"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.curvedynamics.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:curvedynamics", 1)
            .param(ParamSpec::new("attack", 4.0, 500.0, 128.0).unit("ms"))
            .param(ParamSpec::new("release", 4.0, 1000.0, 502.0).unit("ms"))
            .param(ParamSpec::new("offsetGain", -20.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("makeupGain", -20.0, 20.0, 0.0).unit("dB"))
            .field(FieldSpec::choice("function", &FUNCTION_KEYS, FUNCTION_KEYS[0]))
            .field(FieldSpec::choice("stereoMode", &LINK_KEYS, LINK_KEYS[0])),
    ]
}

/// The original's fixed-point scale: a sample of 1.0 is 2^31 - 1, rounded to 2147483 (its `F2S`)
const F2S: i32 = 2_147_483;
/// The envelope's step table (`TABSIZE`) and the RMS window (`RMSSIZE`)
const TABSIZE: usize = 256;
const RMSSIZE: usize = 64;

/// The transfer curves of the TAP presets: (level in dB, gain change in dB) points, the first at -80 dB
pub const CURVES: [&[[f32; 2]]; 15] = [
    &[[-80.0, -80.0], [-6.0, -6.0], [0.0, -3.8], [20.0, 3.5]],
    &[[-80.0, -80.0], [-9.0, -9.0], [0.0, -5.3], [20.0, 2.9]],
    &[[-80.0, -80.0], [-12.0, -12.0], [0.0, -6.8], [20.0, 1.9]],
    &[[-80.0, -80.0], [-18.0, -18.0], [0.0, -9.8], [20.0, -0.7]],
    &[[-80.0, -80.0], [-12.0, -12.0], [0.0, -7.5], [20.0, 0.0]],
    &[[-80.0, -80.0], [-12.0, -12.0], [0.0, -9.0], [20.0, -4.0]],
    &[[-80.0, -80.0], [-15.0, -15.0], [0.0, -10.8], [20.0, -5.2]],
    &[[-80.0, -105.0], [-62.0, -80.0], [-15.4, -15.4], [0.0, -12.0], [20.0, -7.6]],
    &[
        [-80.0, -169.0],
        [-54.0, -80.0],
        [-49.5, -64.6],
        [-41.1, -41.1],
        [-25.8, -15.0],
        [-10.8, -4.5],
        [0.0, 0.0],
        [20.0, 8.3],
    ],
    &[[-80.0, -80.0], [-6.0, -6.0], [20.0, -6.0]],
    &[[-80.0, -80.0], [-12.0, -12.0], [20.0, -12.0]],
    &[[-80.0, -115.0], [-35.1, -80.0], [-35.0, -35.0], [20.0, 20.0]],
    &[[-80.0, -80.0], [-12.4, -12.4], [-6.0, -8.0], [0.0, -6.8], [20.0, -2.8]],
    &[
        [-80.0, -113.7],
        [-46.3, -80.0],
        [-42.0, -56.8],
        [-33.6, -36.3],
        [-24.0, -24.0],
        [-11.1, -15.4],
        [0.0, -12.0],
        [20.0, -5.8],
    ],
    &[[-80.0, -104.0], [-56.0, -80.0], [-51.8, -67.2], [-44.7, -49.3], [-34.0, -34.0], [0.0, 0.0], [20.0, 20.0]],
];

/// The stereo link of a stereo channel
#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    Independent,
    Average,
    Maximum,
}

impl Link {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "independent" => Some(Self::Independent),
            "average" => Some(Self::Average),
            "maximum" => Some(Self::Maximum),
            _ => None,
        }
    }
}

/// The original's `db2lin`: a gain for a level in dB; silence under -90 dB
fn db2lin(x: f32) -> f32 {
    if x > -90.0 { 10f32.powf(x * 0.05) } else { 0.0 }
}

/// The original's `get_table_gain`: the change in dB that the curve asks at a level in dB (the curve's segment
/// through the level, and what it adds to the level)
pub fn table_gain(points: &[[f32; 2]], level: f32) -> f32 {
    if level <= -80.0 {
        return table_gain(points, -79.9);
    }
    let (mut x1, mut y1) = (-80.0f32, -80.0f32);
    let mut i = 0;
    while i < points.len() && points[i][0] < level {
        x1 = points[i][0];
        y1 = points[i][1];
        i += 1;
    }
    if i >= points.len() {
        return 0.0;
    }
    let (x2, y2) = (points[i][0], points[i][1]);
    y1 + ((level - x1) * (y2 - y1) / (x2 - x1)) - level
}

/// The one-pole steps of the attack and the release: `expf(-1 / (rate * i / TABSIZE))` at each index (in seconds
/// per sample, as the original computes them in single precision)
fn steps(rate: f32) -> [f32; TABSIZE] {
    let mut t = [0.0f32; TABSIZE];
    t[0] = 1.0;
    for (i, step) in t.iter_mut().enumerate().skip(1) {
        *step = (-1.0f32 / (rate * i as f32 / TABSIZE as f32)).exp();
    }
    t
}

/// A float to a 32-bit integer as the original's conversion does it (truncation, saturating; NaN is zero)
fn to_i32(x: f64) -> i32 {
    x as i32
}

/// The RMS window of one side: the sum of the last 64 windows' squares, and the root of their mean
#[derive(Clone, Copy)]
struct Rms {
    buffer: [i64; RMSSIZE],
    pos: usize,
    sum: i64,
}

impl Rms {
    fn new() -> Self {
        Self { buffer: [0; RMSSIZE], pos: 0, sum: 0 }
    }

    /// The window takes `x` (the square of a four-sample mean) and gives the RMS, as the original's `rms_env_process`
    fn push(&mut self, x: i64) -> i32 {
        self.sum = self.sum.wrapping_sub(self.buffer[self.pos]).wrapping_add(x);
        self.buffer[self.pos] = x;
        self.pos = (self.pos + 1) % RMSSIZE;
        to_i32(((self.sum / RMSSIZE as i64) as f64).sqrt())
    }
}

/// One side's state: its detector, its envelope and its gain
#[derive(Clone, Copy)]
struct Lane {
    rms: Rms,
    /// The sum of the squares since the last window (the original's `sum_L`)
    acc: i64,
    /// The last window's RMS (the original's `amp_L`) and the envelope that follows it (`env_L`)
    amp: i32,
    env: i32,
    /// The gain applied now, and the one the curve asks for (`gain_L`, `gain_out_L`)
    gain: f32,
    gain_out: f32,
    /// The last measure in dB: the envelope volume, and the gain adjustment after the stereo link (the live frame)
    level: f32,
    adjust: f32,
}

impl Lane {
    fn new() -> Self {
        Self { rms: Rms::new(), acc: 0, amp: 0, env: 0, gain: 0.0, gain_out: 0.0, level: -60.0, adjust: 0.0 }
    }
}

struct CurveDynamics {
    knobs: Knobs<4>,
    curve: &'static [[f32; 2]],
    link: Link,
    steps: Box<[f32; TABSIZE]>,
    lanes: [Lane; 2],
    /// The sample counter that makes a window every fourth sample (`count` in the original)
    count: u32,
}

impl CurveDynamics {
    fn new(knobs: Knobs<4>, curve: usize, link: Link, rate: u32) -> Self {
        Self {
            knobs,
            curve: CURVES[curve],
            link,
            steps: Box::new(steps(rate as f32)),
            lanes: [Lane::new(); 2],
            count: 0,
        }
    }
}

impl Effect for CurveDynamics {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        // the four controls glide over the piece (a frame takes the value the glide has there); a control that does
        // not move is the original's constant, to the bit
        let k = &self.knobs;
        let (attack, release, offset, makeup) = (k.ramp(0), k.ramp(1), k.ramp(2), k.ramp(3));
        let makeup_moves = makeup.from != makeup.to;
        let mugain_fixed = db2lin(makeup.to.clamp(-20.0, 20.0));
        let f2s = F2S as f32;
        let curve = self.curve;
        let link = self.link;

        for (f, frame) in frames.iter_mut().enumerate() {
            let attack = attack.at(f, n).clamp(4.0, 500.0);
            let release = release.at(f, n).clamp(4.0, 1000.0);
            let ga = self.steps[(attack * 0.001 * (TABSIZE - 1) as f32) as usize];
            let gr = self.steps[(release * 0.001 * (TABSIZE - 1) as f32) as usize];
            let ef_a = ga * 0.25;
            let ef_ai = 1.0 - ef_a;
            let x = *frame;
            for (lane, &input) in self.lanes.iter_mut().zip(&x) {
                let s = (input * f2s) as i64;
                lane.acc = lane.acc.wrapping_add(s.wrapping_mul(s));
                // the envelope follows the window's RMS, faster up than down
                lane.env = if lane.amp != 0 {
                    if lane.amp > lane.env {
                        (f64::from(lane.env) * f64::from(ga) + f64::from(lane.amp) * f64::from(1.0 - ga)) as i32
                    } else {
                        (f64::from(lane.env) * f64::from(gr) + f64::from(lane.amp) * f64::from(1.0 - gr)) as i32
                    }
                } else {
                    0
                };
            }

            let window = self.count % 4 == 3;
            self.count = self.count.wrapping_add(1);
            if window {
                for lane in &mut self.lanes {
                    lane.amp = if lane.acc != 0 { lane.rms.push((lane.acc as f32 * 0.25) as i64) } else { 0 };
                }
                for lane in &mut self.lanes {
                    lane.acc = 0;
                }
                let offset = offset.at(f, n).clamp(-20.0, 20.0);
                let mut adjust = [0.0f32; 2];
                for (ch, lane) in self.lanes.iter_mut().enumerate() {
                    lane.level = 20.0 * ((2.0 * f64::from(lane.env) / f64::from(F2S)) as f32).log10();
                    adjust[ch] = table_gain(curve, lane.level + offset);
                }
                match link {
                    Link::Independent => {}
                    Link::Average => {
                        let a = (adjust[0] + adjust[1]) / 2.0;
                        adjust = [a, a];
                    }
                    Link::Maximum => {
                        let m = if adjust[0] > adjust[1] { adjust[0] } else { adjust[1] };
                        adjust = [m, m];
                    }
                }
                for (ch, lane) in self.lanes.iter_mut().enumerate() {
                    lane.adjust = adjust[ch];
                    lane.gain_out = db2lin(adjust[ch]);
                }
            }

            let mugain = if makeup_moves { db2lin(makeup.at(f, n).clamp(-20.0, 20.0)) } else { mugain_fixed };
            for (ch, lane) in self.lanes.iter_mut().enumerate() {
                lane.gain = lane.gain * ef_a + lane.gain_out * ef_ai;
                frame[ch] = x[ch] * lane.gain * mugain;
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.lanes = [Lane::new(); 2];
        self.count = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.lanes = old.lanes;
        self.count = old.count;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let [a, b] = &self.lanes;
        put_f32s(
            frame,
            &[
                a.level.clamp(-60.0, 20.0),
                b.level.clamp(-60.0, 20.0),
                a.adjust.clamp(-60.0, 20.0),
                b.adjust.clamp(-60.0, 20.0),
            ],
        );
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let curve = view.choice("function", |k| FUNCTION_KEYS.iter().position(|x| *x == k))?;
    let link = view.choice("stereoMode", Link::from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(CurveDynamics::new(knobs, curve, link, rate)))
}
