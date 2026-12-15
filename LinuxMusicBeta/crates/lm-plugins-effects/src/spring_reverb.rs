//! Spring reverb: a tube-driven tank of three springs, recovered by a tube stage, with the springs' dispersion
//! written out (the all-pass waveguide of the published spring-reverb models: Abel, Berners, Costello and Smith 2006;
//! Välimäki, Parker and Abel 2010).
//!
//! The unit (its rack face: "TARNIX, ST-2 Spring Tank", an outboard tube reverb of the early sixties) is the whole
//! signal path of such a box (docs/rack-sound.md):
//! - the input tube stage (a triode that clips 16 dB over 0 VU, second harmonic): the dry signal comes from here;
//! - DWELL: the drive into the tank, -12 dB (0) to +12 dB (10), 0 dB at the default 5; it glides in 25 ms. The two
//!   sides are summed (a tank has one coil in), then the driver tube (a triode, 12 dB over 0 VU: with DWELL up it
//!   is driven into its curve, second harmonic, then flat tops) and the transducer's coil and iron (an iron-core
//!   curve, 16 dB over 0 VU), both at twice the rate;
//! - the tank takes nothing under 110 Hz (a 2-pole high-pass: the coil does not move the spring there) and nothing
//!   over 5 kHz (six poles); the springs run at about 16 kHz (the audio rate divided by a whole number, 3 at 48
//!   kHz), the bandwidth the springs have, and come back through four poles at 5.5 kHz;
//! - three springs, each a loop of two legs (down and back) and each leg a chain of all-pass sections (the
//!   dispersion: the section's coefficient `a` is -0.58 to -0.62, its group delay is large at low frequencies and
//!   small at high ones) and a pure delay (the transit time). The first output is one transit after the drive, the
//!   next three transits later, and so on: each pass through a leg spreads a click further into a chirp (the highs
//!   first, the lows after: the "drip"), so the echoes smear into each other and the density builds over time. The
//!   loop closes through a one-pole damping at 3.8 kHz (the springs lose their highs faster) and a gain set by the
//!   spring's decay. Spring 1 (left): transit at 2 kHz 31 ms, 300 Hz arrives 12 ms after it, 2.6 s; spring 2
//!   (right): 37 ms, 14 ms, 2.4 s; spring 3 (in both sides, 5 dB down): 43 ms, 10 ms, 2.2 s. The lengths are
//!   different so that the three do not ring together. The sections' count and the delay are worked out from the
//!   springs' rate, so the chirp is the same at any sample rate;
//! - the damper switch (a felt pressed on the springs) shortens every decay to 0.7 of a second, gliding in 80 ms;
//! - the tank's boing: the envelope of the drive (2 ms up, 150 ms down) stiffens the springs, so the more the tank is
//!   hit, the more the all-pass coefficients grow (up to 0.07 to 0.09 more), which lengthens the low frequencies'
//!   transit while the hit lasts and lets it back as the hit dies away: the low part of the tail slides (the
//!   "boing" of a spring kicked hard). Soft playing does not feel it;
//! - the leak: the coil's field reaches the pickup directly, 38 dB down and darkened at 1.2 kHz: the thud before
//!   the first chirp;
//! - the recovery: TONE (a tilt about 1.4 kHz: the highs from -14 dB to +14 dB, the lows left), the recovery tube
//!   (a triode, 18 dB over 0 VU), the floor (a hiss at -82 dBFS, a 60 Hz hum at -86 dBFS peak), and MIX (an
//!   equal-power crossfade, the dry unchanged at 0 and the wet alone at 100) with a box band of 30 Hz to 18 kHz.
//!
//! Measured at 48 kHz (tests/spring_reverb.rs), the wet alone: a click arrives as a chirp, on the left 4 kHz at 28.0
//! ms, 2 kHz at 31.5, 1 kHz at 37.5, 600 Hz at 41.5, 300 Hz at 44.0 and 150 Hz at 45.0: 300 Hz comes 12.5 ms
//! after 2 kHz (11.5 ms on the right, whose 2 kHz is at 39.0). The decay (60 dB from the fall of the backward-
//! integrated energy from -10 to -30 dB) is 2.41 s on the left and 2.24 s on the right, 0.72 s and 0.67 s with the
//! damper; the same at 44.1, 96 and 192 kHz (2.42 s). In the second after the first no spectral line of the tail is
//! more than 10.7 dB over the mean of its third octave (a random tail gives 8.6 dB for this many bins); the
//! echoes' unevenness (the coefficient of variation of the power over 2.5 ms) falls from 1.22 in the 100 ms after
//! 30 ms to 0.39 after 300 ms. The tank's band, against 500 Hz to 2 kHz: 60 Hz -10.9 dB, 100 Hz +0.6, 4 kHz
//! -2.4, 5 kHz -6.4, 6 kHz -15.9, 8 kHz -39; a 10 kHz tone comes back 47 dB down, 12 and 14 kHz 74 dB down (no
//! folding). In-band, the wet at MIX 100 is 2.7 dB over the dry at 0 VU. DWELL: -11.8 dB at 0, +9.5 dB at 10 on
//! noise at 0 VU (12 dB ideal: the driver leans over: a -30 dB signal gains 11.6 dB from 5 to 10, a +12 dB one
//! 0.7 dB). TONE, 3 kHz against 300 Hz: -7.3 dB at 0, -1.2 at 5, +8.5 at 10. The dry (MIX 0) is flat within 0.5
//! dB from 100 Hz to 10 kHz; the input tube gives at 0 VU, 1 kHz, 0.84 % second and 0.16 % third harmonic, at +12
//! dB 3.0 % and 2.4 %. The boing: the centre of the 300 Hz that comes back from a 40 ms 300 Hz pluck is at 67.2
//! ms (left) for a quiet one, 68.1 ms for one 22 dB louder and 70.8 ms for one 34 dB louder (+3.6 ms; the right
//! side +2.5 ms). The thud is 31 dB under the chirp's peak. The floor is -81.5 dBFS. Delay of the dry 5.3 samples
//! (reported 5).
//!
//! State, version 1: parameters `dwell` (0–10, 5), `tone` (0–10, 5), `mix` (0–100 %, 35), `damp` (switch, off). The
//! window's live frame: the drive peak after the driver (linear, 1.0 at 8 times the 0 VU peak), the tank's boing (0 to 1) and
//! the peak of the recovered wet of each side (linear): four little-endian `f32`, the peaks since the last frame.

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Hum, NOMINAL, Stage, db};
use lm_dsp::math::SinTable;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "springreverb";
const KEYS: [&str; 4] = ["dwell", "tone", "mix", "damp"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.springreverb.name",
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
        NodeSchema::new("plugin:springreverb", 1)
            .param(ParamSpec::new("dwell", 0.0, 10.0, 5.0))
            .param(ParamSpec::new("tone", 0.0, 10.0, 5.0))
            .param(ParamSpec::new("mix", 0.0, 100.0, 35.0).unit("%"))
            .param(ParamSpec::new("damp", 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// The frames the path works on at a time
const CHUNK: usize = 32;
/// The springs' rate is the audio rate over a whole number, near this one (Hz)
const SPRING_HZ: f32 = 16_000.0;
/// The unit's delay in samples (the input stage's, which the dry signal goes through), measured
pub const LATENCY: u32 = 5;
/// DWELL at 0, 5 and 10 is this many dB into the tank: `DWELL_DB.0 + DWELL_DB.1 * dwell`
const DWELL_DB: (f32, f32) = (-12.0, 2.4);
/// The tubes' and the coil's clipping levels over 0 VU, dB
const INPUT_HEADROOM: f32 = 16.0;
const DRIVER_HEADROOM: f32 = 12.0;
const COIL_HEADROOM: f32 = 16.0;
const RECOVERY_HEADROOM: f32 = 18.0;
/// The tank's band (Hz): what the coil moves, what the springs carry, where the way back ends
const TANK_LOW: f64 = 110.0;
const TANK_HIGH: f64 = 5000.0;
const RETURN_HIGH: f64 = 5500.0;
/// The tilt's pivot (Hz), and the dB of the highs at TONE 0 and 10
const TILT_HZ: f32 = 1400.0;
const TILT_DB: f32 = 14.0;
/// What the recovery stage does to the tank's output (linear): the level of the wet, measured
const WET_GAIN: f32 = 1.0;
/// How much of the drive leaks past the springs, its darkening corner (Hz)
const LEAK: f32 = 0.012;
const LEAK_HZ: f32 = 1200.0;
/// The loop's damping corner (Hz), how fast the loop gain glides after the damper (ms)
const DAMPING_HZ: f32 = 3800.0;
const GAIN_GLIDE_MS: f32 = 80.0;
/// The decay with the damper on (s)
const DAMPED_RT60: f32 = 0.7;
/// The boing: the drive's follower (attack, release ms) and the drive over which the stiffening is half (linear)
const BOING_MS: (f32, f32) = (2.0, 150.0);
const BOING_HALF: f32 = NOMINAL * 3.0;
/// How fast DWELL, TONE and MIX glide (ms)
const KNOB_GLIDE_MS: f32 = 25.0;
const HISS: f32 = -82.0;
const HUM: f32 = -86.0;
const MAINS: f32 = 60.0;
/// What the live frame's drive peak is divided by
const DRIVE_SCALE: f32 = NOMINAL * 8.0;
/// A speck of noise at the tank's input, far under any sound (-200 dBFS), that keeps the loops off the denormals
const SPECK: f32 = 1e-10;

/// One spring: where it sits in the tank and what it is made of
struct SpringSpec {
    /// The transit time at 2 kHz (ms), how much later 300 Hz arrives (ms), the all-pass coefficient
    transit_ms: f32,
    spread_ms: f32,
    a: f32,
    /// How much the boing adds to the coefficient, the decay (s)
    stiffen: f32,
    rt60: f32,
    /// What goes to the left and to the right side
    pan: [f32; 2],
}

const SPRINGS: [SpringSpec; 3] = [
    SpringSpec { transit_ms: 31.0, spread_ms: 12.0, a: -0.60, stiffen: 0.08, rt60: 2.6, pan: [0.85, 0.0] },
    SpringSpec { transit_ms: 37.0, spread_ms: 14.0, a: -0.62, stiffen: 0.07, rt60: 2.4, pan: [0.0, 0.85] },
    SpringSpec { transit_ms: 43.0, spread_ms: 10.0, a: -0.58, stiffen: 0.09, rt60: 2.2, pan: [0.48, 0.48] },
];

/// The group delay in samples of an all-pass section `(a + z^-1) / (1 + a z^-1)` at the angular frequency `w`
fn section_delay(a: f64, w: f64) -> f64 {
    (1.0 - a * a) / (1.0 + 2.0 * a * w.cos() + a * a)
}

/// A filter section (two poles), in double precision: a 110 Hz corner at a high rate wants it
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn new(high: bool, hz: f64, q: f64, rate: f64) -> Self {
        let w = std::f64::consts::TAU * (hz / rate).clamp(1e-5, 0.45);
        let alpha = w.sin() / (2.0 * q);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        let b = if high {
            [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0]
        } else {
            [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0]
        };
        Self { b, a: [-2.0 * c / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    fn clear(&mut self) {
        self.z = [0.0; 2];
    }
}

/// A Butterworth low-pass of `Q`s given (the sections of its order), at `hz`
#[derive(Clone, Debug)]
struct LowPass {
    sections: Vec<Biquad>,
}

impl LowPass {
    fn new(order: usize, hz: f64, rate: f64) -> Self {
        let sections = (1..=order / 2)
            .map(|k| {
                let q = 1.0 / (2.0 * ((2 * k - 1) as f64 * std::f64::consts::PI / (2.0 * order as f64)).sin());
                Biquad::new(false, hz, q, rate)
            })
            .collect();
        Self { sections }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.sections.iter_mut().fold(x, |v, s| s.run(v))
    }

    fn clear(&mut self) {
        self.sections.iter_mut().for_each(Biquad::clear);
    }
}

/// A chain of all-pass sections of one coefficient: the dispersion of a leg
#[inline]
fn disperse(states: &mut [f32], a: f32, mut x: f32) -> f32 {
    for s in states.iter_mut() {
        let y = a * x + *s;
        *s = x - a * y;
        x = y;
    }
    x
}

/// `K` chains of all-pass sections run side by side, each its own `a`, input and states: the arithmetic of each is
/// that of [`disperse`], but as the chains do not depend on each other the processor works on all of them at once
/// instead of waiting for one section's result before the next (the common length together, then each one's rest)
#[inline]
fn disperse_many<const K: usize>(states: [&mut [f32]; K], a: [f32; K], mut x: [f32; K]) -> [f32; K] {
    let common = states.iter().map(|s| s.len()).min().unwrap_or(0);
    let mut states = states;
    for i in 0..common {
        for k in 0..K {
            let s = &mut states[k][i];
            let y = a[k] * x[k] + *s;
            *s = x[k] - a[k] * y;
            x[k] = y;
        }
    }
    for k in 0..K {
        x[k] = disperse(&mut states[k][common..], a[k], x[k]);
    }
    x
}

/// A delay of a whole number of samples
#[derive(Clone, Debug)]
struct Delay {
    line: Vec<f32>,
    at: usize,
}

impl Delay {
    fn new(samples: usize) -> Self {
        Self { line: vec![0.0; samples.max(1)], at: 0 }
    }

    /// What the next `push` gives back: the sample put in a whole delay ago
    #[inline]
    fn peek(&self) -> f32 {
        self.line[self.at]
    }

    #[inline]
    fn push(&mut self, x: f32) -> f32 {
        let y = self.line[self.at];
        self.line[self.at] = x;
        self.at += 1;
        if self.at == self.line.len() {
            self.at = 0;
        }
        y
    }

    fn clear(&mut self) {
        self.line.fill(0.0);
        self.at = 0;
    }
}

/// One spring: a loop of two legs, each a dispersive chain and a transit delay, closed through the damping
#[derive(Clone, Debug)]
struct Spring {
    a: f32,
    stiffen: f32,
    states: [Vec<f32>; 2],
    delays: [Delay; 2],
    /// The loop gain at the long decay and with the damper, and the gain now
    gains: [f32; 2],
    gain: f32,
    damping: f32,
    memory: f32,
    feedback: f32,
}

impl Spring {
    fn new(spec: &SpringSpec, rate: f32) -> Self {
        let a = f64::from(spec.a);
        let rate64 = f64::from(rate);
        let w = |hz: f64| std::f64::consts::TAU * hz / rate64;
        let per_section = section_delay(a, w(300.0)) - section_delay(a, w(2000.0));
        let sections = (f64::from(spec.spread_ms) * 1e-3 * rate64 / per_section).round().max(1.0) as usize;
        // the delay that brings 2 kHz to its transit time, and the loop's time at 1 kHz for the decay
        let at_2k = sections as f64 * section_delay(a, w(2000.0));
        let delay = (f64::from(spec.transit_ms) * 1e-3 * rate64 - at_2k).round().max(1.0) as usize;
        let at_1k = sections as f64 * section_delay(a, w(1000.0)) + delay as f64;
        let loop_s = 2.0 * at_1k / rate64;
        let gain = |rt60: f32| 10f64.powf(-3.0 * loop_s / f64::from(rt60)) as f32;
        let long = gain(spec.rt60);
        Self {
            a: spec.a,
            stiffen: spec.stiffen,
            states: [vec![0.0; sections], vec![0.0; sections]],
            delays: [Delay::new(delay), Delay::new(delay)],
            gains: [long, gain(DAMPED_RT60 * spec.rt60 / 2.4)],
            gain: long,
            damping: 1.0 - (-std::f32::consts::TAU * DAMPING_HZ / rate).exp(),
            memory: 0.0,
            feedback: 0.0,
        }
    }

    fn clear(&mut self) {
        self.states.iter_mut().for_each(|s| s.fill(0.0));
        self.delays.iter_mut().for_each(Delay::clear);
        self.memory = 0.0;
        self.feedback = 0.0;
    }

    /// The coefficient now, and the loop's gain glided one step
    #[inline]
    fn begin(&mut self, stiff: f32, damped: bool, glide: f32) -> f32 {
        self.gain += (self.gains[usize::from(damped)] - self.gain) * glide;
        self.a - self.stiffen * stiff
    }

    /// After the legs' chains gave `c0` and `c1`: the delays, the damping, the feedback; the pickup's signal out
    #[inline]
    fn end(&mut self, c0: f32, c1: f32) -> f32 {
        let p = self.delays[0].push(c0);
        let q = self.delays[1].push(c1);
        self.memory += (q - self.memory) * self.damping;
        if self.memory.abs() < 1e-30 {
            self.memory = 0.0;
        }
        self.feedback = self.gain * self.memory;
        p
    }
}

/// One step of the three springs: `x` in, each pickup's signal out. `stiff` (0 to 1) is how hard the tank is hit,
/// `damped` which loop gain the damper asks for, `glide` how fast the gain follows. The six legs' chains (the leg
/// that follows takes what the first leg's delay gives, which was put in long ago) run side by side
#[inline]
fn run_springs(springs: &mut [Spring; 3], x: f32, stiff: f32, damped: bool, glide: f32) -> [f32; 3] {
    let a = [0, 1, 2].map(|i| springs[i].begin(stiff, damped, glide));
    let v = [0, 1, 2].map(|i| x + springs[i].feedback);
    let p = [0, 1, 2].map(|i| springs[i].delays[0].peek());
    let [s0, s1, s2] = springs;
    let [s0a, s0b] = &mut s0.states;
    let [s1a, s1b] = &mut s1.states;
    let [s2a, s2b] = &mut s2.states;
    let c = disperse_many(
        [s0a.as_mut_slice(), s0b.as_mut_slice(), s1a.as_mut_slice(), s1b.as_mut_slice(), s2a.as_mut_slice(), s2b.as_mut_slice()],
        [a[0], a[0], a[1], a[1], a[2], a[2]],
        [v[0], p[0], v[1], p[1], v[2], p[2]],
    );
    [springs[0].end(c[0], c[1]), springs[1].end(c[2], c[3]), springs[2].end(c[4], c[5])]
}

/// The tank: the band-limited path down to the springs' rate, the springs, and the way back
#[derive(Clone, Debug)]
struct Tank {
    decimation: usize,
    phase: usize,
    high_pass: Biquad,
    anti_alias: LowPass,
    springs: [Spring; 3],
    way_back: [LowPass; 2],
    /// The coil's follower
    envelope: f32,
    attack: f32,
    release: f32,
    glide: f32,
    leak: f32,
    leak_coeff: f32,
    speck: u32,
}

impl Tank {
    fn new(rate: f32) -> Self {
        let decimation = ((rate / SPRING_HZ).round() as usize).max(1);
        let inner = rate / decimation as f32;
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * inner)).exp();
        Self {
            decimation,
            phase: 0,
            high_pass: Biquad::new(true, TANK_LOW, std::f64::consts::FRAC_1_SQRT_2, f64::from(rate)),
            anti_alias: LowPass::new(6, TANK_HIGH, f64::from(rate)),
            springs: [
                Spring::new(&SPRINGS[0], inner),
                Spring::new(&SPRINGS[1], inner),
                Spring::new(&SPRINGS[2], inner),
            ],
            way_back: [LowPass::new(4, RETURN_HIGH, f64::from(rate)), LowPass::new(4, RETURN_HIGH, f64::from(rate))],
            envelope: 0.0,
            attack: coefficient(BOING_MS.0),
            release: coefficient(BOING_MS.1),
            glide: coefficient(GAIN_GLIDE_MS),
            leak: 0.0,
            leak_coeff: 1.0 - (-std::f32::consts::TAU * LEAK_HZ / inner).exp(),
            speck: 0x2545_f491,
        }
    }

    fn clear(&mut self) {
        self.phase = 0;
        self.high_pass.clear();
        self.anti_alias.clear();
        self.springs.iter_mut().for_each(Spring::clear);
        self.way_back.iter_mut().for_each(LowPass::clear);
        self.envelope = 0.0;
        self.leak = 0.0;
    }

    /// How hard the tank is hit now, 0 to 1
    fn boing(&self) -> f32 {
        let u = self.envelope / BOING_HALF;
        u * u / (1.0 + u * u)
    }

    /// One audio sample of the coil's drive in, one stereo frame of the pickups' signal out
    #[inline]
    fn run(&mut self, x: f32, damped: bool) -> [f32; 2] {
        let band = self.anti_alias.run(self.high_pass.run(f64::from(x))) as f32;
        let mut now = [0.0f32; 2];
        if self.phase == 0 {
            // the springs' step: one in every `decimation` samples, the others are zeros for the way back
            self.speck = self.speck.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let speck = ((self.speck >> 8) as f32 / 8_388_608.0 - 1.0) * SPECK;
            let level = band.abs();
            self.envelope += (level - self.envelope) * if level > self.envelope { self.attack } else { self.release };
            let stiff = self.boing();
            self.leak += (band - self.leak) * self.leak_coeff;
            let drive = band + speck;
            let mut out = [LEAK * self.leak; 2];
            let ys = run_springs(&mut self.springs, drive, stiff, damped, self.glide);
            for (y, pan) in ys.into_iter().zip(SPRINGS.iter().map(|s| s.pan)) {
                out[0] += pan[0] * y;
                out[1] += pan[1] * y;
            }
            let k = self.decimation as f32;
            now = [out[0] * k, out[1] * k];
        }
        self.phase += 1;
        if self.phase >= self.decimation {
            self.phase = 0;
        }
        [self.way_back[0].run(f64::from(now[0])) as f32, self.way_back[1].run(f64::from(now[1])) as f32]
    }
}

struct SpringReverb {
    knobs: Knobs<4>,
    input: Stage,
    driver: Stage,
    coil: Stage,
    recovery: Stage,
    tank: Tank,
    /// DWELL's gain, TONE's highs' gain, MIX (0 to 1): the values now, gliding to the knobs
    dwell: f32,
    tilt: f32,
    mix: f32,
    tilt_memory: [f32; 2],
    tilt_coeff: f32,
    glide: f32,
    band: Band,
    hiss: Hiss,
    hum: Hum,
    /// The peaks since the last live frame: drive, wet left, wet right
    peaks: [f32; 3],
}

impl SpringReverb {
    fn new(knobs: Knobs<4>, rate: f32, seed: u64) -> Self {
        let mut unit = Self {
            knobs,
            input: Stage::new(Colour::Tube, INPUT_HEADROOM, rate),
            driver: Stage::new(Colour::Tube, DRIVER_HEADROOM, rate),
            coil: Stage::new(Colour::Transformer, COIL_HEADROOM, rate),
            recovery: Stage::new(Colour::Tube, RECOVERY_HEADROOM, rate),
            tank: Tank::new(rate),
            dwell: 1.0,
            tilt: 1.0,
            mix: 0.0,
            tilt_memory: [0.0; 2],
            tilt_coeff: 1.0 - (-std::f32::consts::TAU * TILT_HZ / rate).exp(),
            glide: 1.0 - (-1.0 / (KNOB_GLIDE_MS * 0.001 * rate)).exp(),
            band: Band::new(30.0, 18_000.0, rate),
            hiss: Hiss::new(seed),
            hum: Hum::new(MAINS, rate),
            peaks: [0.0; 3],
        };
        // (the knobs start where they are set: no glide at the build)
        let (dwell, tilt, mix) = unit.targets();
        unit.dwell = dwell;
        unit.tilt = tilt;
        unit.mix = mix;
        unit
    }

    /// What the knobs ask for: DWELL's gain, the highs' gain, the wet's share (0 to 1)
    fn targets(&self) -> (f32, f32, f32) {
        let k = &self.knobs;
        let dwell = db(DWELL_DB.0 + DWELL_DB.1 * k.get(0).clamp(0.0, 10.0));
        let tilt = db((k.get(1).clamp(0.0, 10.0) - 5.0) * TILT_DB / 5.0);
        (dwell, tilt, k.get(2).clamp(0.0, 100.0) / 100.0)
    }

    fn chunk(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        for frame in frames.iter_mut() {
            for v in frame.iter_mut() {
                *v = if v.is_finite() { v.clamp(-16.0, 16.0) } else { 0.0 };
            }
        }
        self.input.process(frames, 1.0);
        let (dwell, tilt, mix) = self.targets();
        let damped = self.knobs.on(3);
        let sines = SinTable::get();
        // the drive: the two sides summed, DWELL's gain, the driver tube and the coil
        let mut drive = [[0.0f32; 2]; CHUNK];
        for (d, frame) in drive.iter_mut().zip(frames.iter()) {
            self.dwell += (dwell - self.dwell) * self.glide;
            let m = 0.5 * (frame[0] + frame[1]) * self.dwell;
            *d = [m, m];
        }
        self.driver.process(&mut drive[..n], 1.0);
        for d in &drive[..n] {
            self.peaks[0] = self.peaks[0].max(d[0].abs());
        }
        self.coil.process(&mut drive[..n], 1.0);
        let mut wet = [[0.0f32; 2]; CHUNK];
        for (w, d) in wet[..n].iter_mut().zip(drive[..n].iter()) {
            *w = self.tank.run(d[0], damped);
        }
        // the recovery: the tilt, the tube
        for w in wet[..n].iter_mut() {
            self.tilt += (tilt - self.tilt) * self.glide;
            for ch in 0..2 {
                self.tilt_memory[ch] += (w[ch] - self.tilt_memory[ch]) * self.tilt_coeff;
                w[ch] = (self.tilt_memory[ch] + self.tilt * (w[ch] - self.tilt_memory[ch])) * WET_GAIN;
            }
        }
        self.recovery.process(&mut wet[..n], 1.0);
        for (frame, w) in frames.iter_mut().zip(wet.iter()) {
            self.mix += (mix - self.mix) * self.glide;
            // (cos and sin of a quarter turn times MIX, by the sine table)
            let (dry_gain, wet_gain) = (sines.sin_turns(0.25 + self.mix * 0.25), sines.sin_turns(self.mix * 0.25));
            for ch in 0..2 {
                self.peaks[1 + ch] = self.peaks[1 + ch].max(w[ch].abs());
                frame[ch] = frame[ch] * dry_gain + w[ch] * wet_gain;
            }
        }
        self.band.process(frames);
        self.hum.add(frames, HUM);
        self.hiss.add(frames, HISS);
    }
}

impl Effect for SpringReverb {
    /// The dry signal's delay (the input stage's oversampling), measured; the wet comes tens of milliseconds
    /// later by its nature
    fn latency(&self) -> u32 {
        LATENCY
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for piece in frames.chunks_mut(CHUNK) {
            self.chunk(piece);
        }
    }

    fn reset(&mut self) {
        self.input.reset();
        self.driver.reset();
        self.coil.reset();
        self.recovery.reset();
        self.tank.clear();
        self.tilt_memory = [0.0; 2];
        self.band.reset();
        self.peaks = [0.0; 3];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.driver, &mut old.driver);
        std::mem::swap(&mut self.coil, &mut old.coil);
        std::mem::swap(&mut self.recovery, &mut old.recovery);
        std::mem::swap(&mut self.tank, &mut old.tank);
        std::mem::swap(&mut self.band, &mut old.band);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.hum, &mut old.hum);
        self.dwell = old.dwell;
        self.tilt = old.tilt;
        self.mix = old.mix;
        self.tilt_memory = old.tilt_memory;
        self.peaks = old.peaks;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.peaks[0] / DRIVE_SCALE, self.tank.boing(), self.peaks[1], self.peaks[2]]);
        self.peaks = [0.0; 3];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x5b21_9a37u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(SpringReverb::new(knobs, rate, seed))
    })
}
