//! Crossover EQ (F-FX-010: legacy `plugins/CrossoverEQ`): four bands split by Linkwitz-Riley crossovers, each with
//! its gain, each one on or off.
//!
//! The unit (its rack face: "HALDEN XO-4 Electronic Crossover, 4-way stereo, 24 dB/oct L-R", an active PA crossover
//! of the eighties) is a clean one on purpose (docs/rack-sound.md): op-amps with a lot of headroom, almost no
//! colour; its work is in the defects of the old algorithm. The signal path:
//! - an input coupling at 10 Hz and a line receiver (op-amp, clipping 22 dB over 0 VU), then the box's input hiss
//!   (-96 dBFS), added there so that the band gains lift it with the signal, as in a real box;
//! - the 4-way split as a tree of Linkwitz-Riley filters (two Butterworth sections each, in double precision): the
//!   middle crossover first, then the low half at the first crossover and the high half at the third. Each half goes
//!   through the all-pass of the other half's crossover first (the all-pass that a Linkwitz-Riley pair sums to), so
//!   the four bands add back as the product of the three all-passes: flat in level, which the plain tree is not;
//! - each band's gain stage: its gain and its on switch are one smoothed factor (5 ms), so a knob or a switch never
//!   steps; the crossover points glide too (8 ms, in the logarithm, the coefficients renewed every 8 frames);
//! - the summing amp: an op-amp clipping 22 dB over 0 VU (a band at +30 dB overloads it, not the filters), and the
//!   box's output floor (-94 dBFS).
//! The two stages delay the signal by 8 samples each (their oversampling, measured on an impulse): 16, announced as
//! the latency.
//!
//! Defects of the old algorithm (the lm-dsp `CrossoverEq`), fixed here, each with a test the old one fails:
//! - the sum of the bands was not flat: the low half carried the all-pass of the first crossover and the high half
//!   that of the third, which differ around the second (1.09 dB off at the defaults; now 0.05 dB from 100 Hz up);
//! - a band that was off was not run through its filters (stale memory on its return) and the switch cut it at once
//!   (a click as big as the band: 0.075 against a steady 0.038 step); both glide now;
//! - a crossover moved at once under the signal (a sweep gave 9 times the input's peak at 60 Hz), and the band gains
//!   had no ceiling (+30 dB on a +10 dB signal gave a peak of 12.8; now 1.85, the clip 1.58 plus the half-band
//!   filter's overshoot);
//! - the box had no floor (-165 dBFS with a clean tone, now -91.9).
//! Kept in order on top (not measured as a defect): each crossover is held at or above the one under it and under
//! 0.45 of the rate, and the band gains are smoothed per sample instead of once per block.
//!
//! Measured (48 kHz, 0 VU sine, left side): unity at the defaults (-0.006 dB at 1 kHz); second and third harmonic
//! under 0.0003 % at 0 VU, the third 3.3 % at the clip (+22 dB) and under 0.0001 % 10 dB below it; the floor -91.9
//! dBFS (-67.3 with a band at +30 dB alone); the band: -3.0 dB at 10 Hz, -1.0 at 20, -0.5 at 30, flat (0.01) at 20
//! kHz; each band -6 dB at its crossover and about -24 dB an octave beyond.
//!
//! State, version 1: parameters `crossover12` (50–10 000 Hz, 125), `crossover23` (50–20 000 Hz, 1250),
//! `crossover34` (50–20 000 Hz, 5000), `gain1` to `gain4` (−60–30 dB, 0), `band1Active` to `band4Active` (switches,
//! on: the legacy "Mute Band" LEDs, lit when the band plays).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Stage, db};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "crossovereq";
const KEYS: [&str; 11] = [
    "crossover12",
    "crossover23",
    "crossover34",
    "gain1",
    "gain2",
    "gain3",
    "gain4",
    "band1Active",
    "band2Active",
    "band3Active",
    "band4Active",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.crossovereq.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:crossovereq", 1)
        .param(ParamSpec::new("crossover12", 50.0, 10_000.0, 125.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new("crossover23", 50.0, 20_000.0, 1250.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new("crossover34", 50.0, 20_000.0, 5000.0).scale(Scale::Log).unit("Hz"));
    for key in &KEYS[3..7] {
        s = s.param(ParamSpec::new(key, -60.0, 30.0, 0.0).unit("dB"));
    }
    for key in &KEYS[7..] {
        s = s.param(ParamSpec::new(key, 0.0, 1.0, 1.0).scale(Scale::Stepped));
    }
    vec![s]
}

/// The box's floors, dBFS: the input's (lifted by the band gains) and the output's
const INPUT_HISS: f32 = -96.0;
const OUTPUT_HISS: f32 = -94.0;
/// The line receiver's and the summing amp's clip, dB over 0 VU
const HEADROOM: f32 = 22.0;
/// The input coupling's corner, Hz
const COUPLING: f32 = 10.0;
/// How fast a crossover point and a band's factor glide to their knobs, seconds
const POINT_GLIDE: f32 = 0.008;
const BAND_GLIDE: f32 = 0.005;
/// The coefficients of a gliding crossover are renewed every this many frames
const RENEW: usize = 8;
/// The highest a crossover goes, as a fraction of the rate
const CEILING: f32 = 0.45;

/// A biquad in double precision, transposed direct form II, stereo
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

/// Which response the section takes
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Low,
    High,
    All,
}

impl Biquad {
    fn new() -> Self {
        Self { b: [1.0, 0.0, 0.0], a: [0.0; 2], z: [[0.0; 2]; 2] }
    }

    /// A Butterworth section (Q of 1/sqrt 2) at `hz`, prewarped (RBJ)
    fn tune(&mut self, kind: Kind, hz: f64, rate: f64) {
        let w = std::f64::consts::TAU * hz / rate;
        let (s, c) = w.sin_cos();
        let alpha = s * std::f64::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        self.a = [-2.0 * c / a0, (1.0 - alpha) / a0];
        self.b = match kind {
            Kind::Low => [(1.0 - c) * 0.5 / a0, (1.0 - c) / a0, (1.0 - c) * 0.5 / a0],
            Kind::High => [(1.0 + c) * 0.5 / a0, -(1.0 + c) / a0, (1.0 + c) * 0.5 / a0],
            Kind::All => [(1.0 - alpha) / a0, -2.0 * c / a0, 1.0],
        };
    }

    #[inline]
    fn run(&mut self, x: f64, ch: usize) -> f64 {
        let z = &mut self.z[ch];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    fn clear(&mut self) {
        self.z = [[0.0; 2]; 2];
    }
}

/// A Linkwitz-Riley filter: two identical Butterworth sections
#[derive(Clone, Copy, Debug)]
struct Lr([Biquad; 2]);

impl Lr {
    fn new() -> Self {
        Self([Biquad::new(); 2])
    }

    fn tune(&mut self, kind: Kind, hz: f64, rate: f64) {
        for s in &mut self.0 {
            s.tune(kind, hz, rate);
        }
    }

    #[inline]
    fn run(&mut self, x: f64, ch: usize) -> f64 {
        let y = self.0[0].run(x, ch);
        self.0[1].run(y, ch)
    }

    fn clear(&mut self) {
        self.0.iter_mut().for_each(Biquad::clear);
    }
}

/// The filters of the tree
#[derive(Clone, Copy, Debug)]
struct Tree {
    /// The middle split
    low2: Lr,
    high2: Lr,
    /// The first crossover: the two halves of the low half, and the all-pass the high half carries
    low1: Lr,
    high1: Lr,
    all1: Biquad,
    /// The third crossover: the two halves of the high half, and the all-pass the low half carries
    low3: Lr,
    high3: Lr,
    all3: Biquad,
}

impl Tree {
    fn new() -> Self {
        Self {
            low2: Lr::new(),
            high2: Lr::new(),
            low1: Lr::new(),
            high1: Lr::new(),
            all1: Biquad::new(),
            low3: Lr::new(),
            high3: Lr::new(),
            all3: Biquad::new(),
        }
    }

    /// Renews the coefficients of crossover `i` (0 to 2) at `hz`
    fn tune(&mut self, i: usize, hz: f64, rate: f64) {
        match i {
            0 => {
                self.low1.tune(Kind::Low, hz, rate);
                self.high1.tune(Kind::High, hz, rate);
                self.all1.tune(Kind::All, hz, rate);
            }
            1 => {
                self.low2.tune(Kind::Low, hz, rate);
                self.high2.tune(Kind::High, hz, rate);
            }
            _ => {
                self.low3.tune(Kind::Low, hz, rate);
                self.high3.tune(Kind::High, hz, rate);
                self.all3.tune(Kind::All, hz, rate);
            }
        }
    }

    /// The four bands of one sample
    #[inline]
    fn split(&mut self, x: f64, ch: usize) -> [f64; 4] {
        let low = self.all3.run(self.low2.run(x, ch), ch);
        let high = self.all1.run(self.high2.run(x, ch), ch);
        [self.low1.run(low, ch), self.high1.run(low, ch), self.low3.run(high, ch), self.high3.run(high, ch)]
    }

    fn clear(&mut self) {
        for lr in [&mut self.low2, &mut self.high2, &mut self.low1, &mut self.high1, &mut self.low3, &mut self.high3] {
            lr.clear();
        }
        self.all1.clear();
        self.all3.clear();
    }
}

/// The crossover points in order (each at or above the one under it, under the ceiling), in Hz
fn ordered(k: &Knobs<11>, rate: f32) -> [f32; 3] {
    let top = rate * CEILING;
    let a = k.get(0).clamp(20.0, top);
    let b = k.get(1).clamp(a, top);
    let c = k.get(2).clamp(b, top);
    [a, b, c]
}

struct Crossover {
    knobs: Knobs<11>,
    rate: f32,
    tree: Tree,
    /// The points now, as natural logarithms of Hz (they glide to the knobs'), and whether each still moves
    points: [f32; 3],
    moving: [bool; 3],
    /// Each band's factor now (gain times switch)
    factors: [f32; 4],
    since: usize,
    coupling: Band,
    input: Stage,
    output: Stage,
    hiss_in: Hiss,
    hiss_out: Hiss,
}

impl Crossover {
    fn new(knobs: Knobs<11>, rate: f32, seed: u64) -> Self {
        let mut tree = Tree::new();
        let hz = ordered(&knobs, rate);
        for (i, f) in hz.iter().enumerate() {
            tree.tune(i, f64::from(*f), f64::from(rate));
        }
        let mut s = Self {
            knobs,
            rate,
            tree,
            points: hz.map(f32::ln),
            moving: [false; 3],
            factors: [0.0; 4],
            since: 0,
            coupling: Band::new(COUPLING, rate * 0.5, rate),
            input: Stage::new(Colour::OpAmp, HEADROOM, rate),
            output: Stage::new(Colour::OpAmp, HEADROOM, rate),
            hiss_in: Hiss::new(seed),
            hiss_out: Hiss::new(seed ^ 0x9e37_79b9),
        };
        s.factors = s.targets();
        s
    }

    /// The factor each band is going to: its gain, or nothing when it is off
    fn targets(&self) -> [f32; 4] {
        let k = &self.knobs;
        [0, 1, 2, 3].map(|i| if k.on(7 + i) { db(k.get(3 + i)) } else { 0.0 })
    }
}

impl Effect for Crossover {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn latency(&self) -> u32 {
        16
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let rate = f64::from(self.rate);
        let goal = ordered(&self.knobs, self.rate).map(f32::ln);
        let targets = self.targets();
        let point_step = 1.0 - (-1.0 / (POINT_GLIDE * self.rate)).exp();
        let band_step = 1.0 - (-1.0 / (BAND_GLIDE * self.rate)).exp();

        self.coupling.process(frames);
        self.input.process(frames, 1.0);
        self.hiss_in.add(frames, INPUT_HISS);

        for frame in frames.iter_mut() {
            for i in 0..3 {
                let gap = goal[i] - self.points[i];
                if gap != 0.0 {
                    self.moving[i] = true;
                    self.points[i] = if gap.abs() < 1e-5 { goal[i] } else { self.points[i] + gap * point_step };
                }
            }
            if self.since == 0 {
                for i in 0..3 {
                    if self.moving[i] {
                        self.tree.tune(i, f64::from(self.points[i].exp()), rate);
                        self.moving[i] = self.points[i] != goal[i];
                    }
                }
            }
            self.since = (self.since + 1) % RENEW;
            for (f, t) in self.factors.iter_mut().zip(targets) {
                *f = if (t - *f).abs() < 1e-7 { t } else { *f + (t - *f) * band_step };
            }
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                let bands = self.tree.split(f64::from(frame[ch]), ch);
                let sum: f64 = bands.iter().zip(&self.factors).map(|(b, f)| b * f64::from(*f)).sum();
                out[ch] = sum as f32;
            }
            *frame = out;
        }

        self.output.process(frames, 1.0);
        self.hiss_out.add(frames, OUTPUT_HISS);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.tree.clear();
        self.coupling.reset();
        self.input.reset();
        self.output.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.tree, &mut old.tree);
        std::mem::swap(&mut self.points, &mut old.points);
        std::mem::swap(&mut self.moving, &mut old.moving);
        std::mem::swap(&mut self.factors, &mut old.factors);
        std::mem::swap(&mut self.since, &mut old.since);
        std::mem::swap(&mut self.coupling, &mut old.coupling);
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.hiss_in, &mut old.hiss_in);
        std::mem::swap(&mut self.hiss_out, &mut old.hiss_out);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0xc055_0e41u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Crossover::new(knobs, rate, seed))
    })
}
