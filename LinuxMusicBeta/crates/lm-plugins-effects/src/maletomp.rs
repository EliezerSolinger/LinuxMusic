//! Maletomp: a handmade tube vari-mu compressor by Lisciel Franco (Brazil), in its 19" rack version, stereo linked.
//! Hand-wired, no circuit boards, a transformer on each input and each output.
//!
//! What is known of the real unit is little (a review, sellers' notes and a photo of the rack version): two
//! channels always linked; twin triodes 6N2P and 6N1P; a feedback vari-mu (the side chain takes the output,
//! rectifies it to a negative DC and feeds it to the grid of the first 6N2P, whose gain falls with that bias: a soft
//! knee, a ratio that grows with the level, no threshold knob); on the panel LEFT and RIGHT (the input gains), one
//! COMP (the side-chain amount on the grid: more is more compression, an inverted threshold), a selector of four
//! compression modes "varying the attack and release behaviour" (OFF, SP, HD, SM, SF), BYP and PWR; a built-in gate
//! (the seller's words: it removes noise at the start and end of a master); a side-chain high-pass at 80 Hz; one
//! big lit VU. Everything else below is a choice of this program, said as a choice (docs/rack-sound.md): the model
//! of the tube, the numbers of the stages, what the four letters mean, the gate and the times.
//!
//! The path:
//! - the input transformer: iron that clips 22 dB over 0 VU with a third harmonic, loaded more at the lows (the
//!   lows are raised 4 times under 80 Hz on the way into the curve and brought back after it);
//! - LEFT / RIGHT (-12 to +24 dB, gliding in 5 ms);
//! - the gate (choice): a gentle fixed downward expander on each side, well under the music. Its follower (peak,
//!   1 ms up, 100 ms down) is compared with -50 dB re 0 VU (-68 dBFS): under it each dB less is a dB more taken
//!   away (1 : 2), through a 6 dB knee, to at most 12 dB. A smooth curve with no switch cannot chatter. It works in
//!   the four modes; OFF has no gate;
//! - the vari-mu stage (the 6N2P), written here: the gain is `g = (1 - c)^1.5`, where `c` is the bias the side chain
//!   feeds the grid as a fraction of the tube's cutoff (0 to 0.97): -1.3 dB at `c = 0.1`, -6.3 dB at 0.3, -45 dB at
//!   the cap. The curve of the tube in front of the gain (the biased tanh of `Colour::Tube`, clipping 20 dB over
//!   0 VU, with a second harmonic) is driven harder as the tube is biased toward cutoff, `1 + 2.5 c` times: the
//!   color grows with the reduction. It works at twice the rate;
//! - the output stage (the 6N1P): `Colour::Tube`, clipping 24 dB over 0 VU (a driver, cleaner than the cell);
//! - the side chain, fed from there (feedback): an 80 Hz high-pass (two poles), full-wave rectified, a follower with
//!   the mode's attack and release, scaled by COMP (`0.12 (COMP / 5)^1.5`: COMP at 0 does nothing). The control
//!   voltage is shared: both sides take the larger of the two. The scale glides in 10 ms;
//! - the four modes (choices; the letters' meaning is not known; time constants of one-pole followers): SP attack
//!   0.5 ms, release 30 ms (fast, fast); HD attack 0.5 ms, release 600 ms (hard: fast up, slow down); SM attack
//!   30 ms, release in two stages as an opto cell's, half the voltage from a follower of 80 ms and half from one
//!   that takes 150 ms to rise and 2 s to fall (smooth, LA-2A-like); SF attack 20 ms, release 40 ms (soft). OFF:
//!   no reduction, the signal still goes through the tubes and the iron;
//! - the output transformer (the same iron), the box's band (18 Hz to 21 kHz), then the floor: a hiss at -84 dBFS
//!   and a 60 Hz hum (the mains of Brazil) at -80 dBFS peak;
//! - BYP: the relays take the dry signal, delayed as the path is, with a 5 ms crossfade; the path keeps running, so
//!   engaging it again does not click. (PWR is the rack's: the effect's own bypass.)
//!
//! Measured (tests/maletomp.rs), 1 kHz, SM, COMP 5: the reduction is 0.02 dB at -40 dB re 0 VU, 0.5 dB at -10, 1.4 dB
//! at 0 VU, 4.8 dB at +12 and 9.8 dB at +20 (a ratio of 1.1 over -20 to -10 and 2.2 over +12 to +20); COMP 10 takes
//! 3.3 dB at 0 VU. Second harmonic 0.93 % and third 0.15 % at 0 VU (COMP 5), 2.1 % and 0.9 % at +6 dB with COMP 10.
//! Times to 63 % of the reduction (COMP 8, +6 dB re 0 VU from -40): attack SP 1 ms, HD 1 ms, SF 16 ms, SM 68 ms;
//! release SP 36 ms, SF 48 ms, HD 665 ms, SM 890 ms. A 40 Hz tone is heard by the side chain like a 1 kHz tone 12 dB
//! lower. The gate takes 10.2 dB at -60 dB re 0 VU and 11.6 dB at -80. Floor -81.7 dBFS (hum -83 dBFS in it).
//! Delay 15.9 samples (reported 16).
//!
//! On a mono channel the unit is one channel: both sides of the processor take LEFT's setting and the output is their
//! mean ([`Effect::MONO_REST`] sets `right` to 1000, which is "mono" here and out of the knob's range).
//!
//! State, version 1: `left`, `right` (-12 to +24 dB, 0), `comp` (0 to 10, 5), `bypass` (switch, off); field `mode`
//! (`off`, `sp`, `hd`, `sm`, `sf`; `sm`). The window's live frame: the gain reduction of the control voltage in dB
//! (0 for none, positive) and the gate's reduction in dB, two little-endian `f32`. A change of mode rebuilds the
//! unit, which takes over the sound of the old one.

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Hum, NOMINAL, Stage, db};
use lm_dsp::math::TanhTable;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "maletomp";
const KEYS: [&str; 4] = ["left", "right", "comp", "bypass"];
const INPUT: [usize; 2] = [0, 1];
const COMP: usize = 2;
const BYPASS: usize = 3;

/// What the selector's positions are
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Sp,
    Hd,
    Sm,
    Sf,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Off, Mode::Sp, Mode::Hd, Mode::Sm, Mode::Sf];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Sp => "sp",
            Mode::Hd => "hd",
            Mode::Sm => "sm",
            Mode::Sf => "sf",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == key)
    }

    /// The follower's attack and release, ms, and how much of the voltage the slow stage gives
    fn times(self) -> (f32, f32, f32) {
        match self {
            Mode::Off | Mode::Sp => (0.5, 30.0, 0.0),
            Mode::Hd => (0.5, 600.0, 0.0),
            Mode::Sm => (30.0, 80.0, 0.5),
            Mode::Sf => (20.0, 40.0, 0.0),
        }
    }
}

const MODE_KEYS: [&str; 5] = ["off", "sp", "hd", "sm", "sf"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.maletomp.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let input = |key| ParamSpec::new(key, -12.0, 24.0, 0.0).unit("dB");
    vec![
        NodeSchema::new("plugin:maletomp", 1)
            .param(input("left"))
            .param(input("right"))
            .param(ParamSpec::new("comp", 0.0, 10.0, 5.0))
            .param(ParamSpec::new("bypass", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Sm.key())),
    ]
}

/// The frames the path works on at a time
const CHUNK: usize = 64;
/// The unit's delay in samples, measured (its four oversampled stages and the iron's filters), with the dry side of
/// BYPASS delayed the same
pub const LATENCY: u32 = 16;
/// How fast the INPUT gain and the BYPASS relays follow, ms
const GLIDE_MS: f32 = 5.0;
/// The iron's headroom over 0 VU, dB, and how much more the lows load it, and under which frequency
const IRON_HEADROOM: f32 = 22.0;
const FLUX: f32 = 4.0;
const FLUX_HZ: f32 = 80.0;
/// The vari-mu cell's and the output stage's clipping levels over 0 VU, dB
const CELL_HEADROOM: f32 = 20.0;
const OUTPUT_HEADROOM: f32 = 24.0;
/// The bias at cutoff (as a fraction of it, the cap), the exponent of the gain `(1 - c)^EXPONENT`, how much harder
/// the bias drives the cell's curve
const BIAS_MAX: f32 = 0.97;
const EXPONENT: f32 = 1.5;
const BIAS_DRIVE: f32 = 2.5;
/// The side chain's scale at COMP = 5 (per unit of the rectified output in peaks of 0 VU), the corner of its
/// high-pass, Hz, and how fast the scale follows the knob and the mode, ms
const COMP_AT_5: f32 = 0.12;
const SIDE_HZ: f32 = 80.0;
const SCALE_MS: f32 = 10.0;
/// The slow stage of SM: attack and release ms
const SLOW_STAGE_MS: (f32, f32) = (150.0, 2000.0);
/// The gate: threshold re 0 VU (dB), knee (dB), most it takes away (dB), its follower's attack and release (ms)
const GATE_THRESHOLD: f32 = -50.0;
const GATE_KNEE: f32 = 6.0;
const GATE_RANGE: f32 = 12.0;
const GATE_MS: (f32, f32) = (1.0, 100.0);
const HISS: f32 = -84.0;
const HUM: f32 = -80.0;
const MAINS: f32 = 60.0;
const BAND_LOW: f32 = 18.0;
const BAND_HIGH: f32 = 21_000.0;

/// The knobs worked out for a piece
struct Set {
    gain: [f32; 2],
    scale: f32,
    attack: f32,
    release: f32,
    slow: f32,
    slow_attack: f32,
    slow_release: f32,
    gate: bool,
    bypass: f32,
}

/// A two-pole Butterworth high-pass
#[derive(Clone, Copy, Default)]
struct HighPass {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl HighPass {
    fn new(hz: f32, rate: f32) -> Self {
        let w = std::f32::consts::TAU * (hz / rate).clamp(1e-4, 0.45);
        let alpha = w.sin() / std::f32::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A transformer's iron: its curve, with the flux that loads it more at the lows
#[derive(Clone, Debug)]
struct Iron {
    stage: Stage,
    flux_in: [f32; 2],
    flux_out: [f32; 2],
    coeff: f32,
}

impl Iron {
    fn new(rate: f32) -> Self {
        Self {
            stage: Stage::new(Colour::Transformer, IRON_HEADROOM, rate),
            flux_in: [0.0; 2],
            flux_out: [0.0; 2],
            coeff: 1.0 - (-std::f32::consts::TAU * FLUX_HZ / rate).exp(),
        }
    }

    fn reset(&mut self) {
        self.stage.reset();
        self.flux_in = [0.0; 2];
        self.flux_out = [0.0; 2];
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let a = self.coeff;
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                self.flux_in[ch] += (frame[ch] - self.flux_in[ch]) * a;
                frame[ch] += (FLUX - 1.0) * self.flux_in[ch];
            }
        }
        self.stage.process(frames, 1.0);
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                let z = (frame[ch] - (FLUX - 1.0) * (1.0 - a) * self.flux_out[ch]) / (1.0 + (FLUX - 1.0) * a);
                self.flux_out[ch] += (z - self.flux_out[ch]) * a;
                frame[ch] = z;
            }
        }
    }
}

/// The gain of the vari-mu stage for a bias `c` (a fraction of cutoff)
#[inline]
fn mu(c: f32) -> f32 {
    // (EXPONENT is 1.5: x times its square root)
    const { assert!(EXPONENT == 1.5) };
    let b = 1.0 - c;
    b * b.sqrt()
}

/// All the sound of the unit: what a rebuilt effect takes over from the old one
struct Path {
    glide: f32,
    scale_glide: f32,
    clip: f32,
    gain: [f32; 2],
    scale: f32,
    bypass: f32,
    iron_in: Iron,
    iron_out: Iron,
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
    output: Stage,
    side: [HighPass; 2],
    /// The followers of the side chain, per side: the first, and the slow stage that follows it
    env: [f32; 2],
    slow: [f32; 2],
    /// The gate's followers and the gain it gave last, per side
    gate_env: [f32; 2],
    gate_gain: [f32; 2],
    gate_coeff: (f32, f32),
    /// The bias on the grid now and the gain it gives
    bias: f32,
    mu: f32,
    band: Band,
    hiss: Hiss,
    hum: Hum,
    ring: Vec<[f32; 2]>,
    write: usize,
}

impl Path {
    fn new(rate: f32, seed: u64) -> Self {
        let follow = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        Self {
            glide: follow(GLIDE_MS),
            scale_glide: follow(SCALE_MS),
            clip: NOMINAL * db(CELL_HEADROOM),
            gain: [1.0; 2],
            scale: 0.0,
            bypass: 0.0,
            iron_in: Iron::new(rate),
            iron_out: Iron::new(rate),
            up: [Upsampler::new(rate), Upsampler::new(rate)],
            down: [Downsampler::new(rate), Downsampler::new(rate)],
            output: Stage::new(Colour::Tube, OUTPUT_HEADROOM, rate),
            side: [HighPass::new(SIDE_HZ, rate); 2],
            env: [0.0; 2],
            slow: [0.0; 2],
            gate_env: [0.0; 2],
            gate_gain: [1.0; 2],
            gate_coeff: (follow(GATE_MS.0), follow(GATE_MS.1)),
            bias: 0.0,
            mu: 1.0,
            band: Band::new(BAND_LOW, BAND_HIGH, rate),
            hiss: Hiss::new(seed),
            hum: Hum::new(MAINS, rate),
            ring: vec![[0.0; 2]; LATENCY as usize],
            write: 0,
        }
    }

    fn reset(&mut self) {
        self.iron_in.reset();
        self.iron_out.reset();
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.output.reset();
        self.side.iter_mut().for_each(|s| s.z = [0.0; 2]);
        self.env = [0.0; 2];
        self.slow = [0.0; 2];
        self.gate_env = [0.0; 2];
        self.gate_gain = [1.0; 2];
        self.bias = 0.0;
        self.mu = 1.0;
        self.band.reset();
        self.ring.iter_mut().for_each(|f| *f = [0.0; 2]);
    }

    /// The reduction of the control voltage now, and the gate's (the larger of the two sides), dB
    fn reduction(&self) -> [f32; 2] {
        let gate = self.gate_gain[0].min(self.gate_gain[1]);
        [-20.0 * self.mu.max(1e-6).log10(), -20.0 * gate.max(1e-6).log10()]
    }

    /// The gate's gain for a follower level (linear, re the peak of 0 VU): a downward expander 1 : 2 with a knee
    #[inline]
    fn gate(level: f32) -> f32 {
        if level > db(GATE_THRESHOLD + GATE_KNEE / 2.0) {
            return 1.0;
        }
        let under = GATE_THRESHOLD - 20.0 * level.max(1e-9).log10();
        let down = if under <= -GATE_KNEE / 2.0 {
            0.0
        } else if under >= GATE_KNEE / 2.0 {
            under
        } else {
            (under + GATE_KNEE / 2.0).powi(2) / (2.0 * GATE_KNEE)
        };
        db(-down.min(GATE_RANGE))
    }

    fn run(&mut self, chunk: &mut [[f32; 2]], s: &Set) {
        let n = chunk.len();
        let mut dry = [[0.0f32; 2]; CHUNK];
        for (d, frame) in dry.iter_mut().zip(chunk.iter()) {
            *d = self.ring[self.write];
            self.ring[self.write] = *frame;
            self.write = (self.write + 1) % self.ring.len();
        }
        self.iron_in.process(chunk);
        let mut buf = [0.0f32; 8];
        let tab = TanhTable::get();
        for frame in chunk.iter_mut() {
            self.scale += (s.scale - self.scale) * self.scale_glide;
            for ch in 0..2 {
                self.gain[ch] += (s.gain[ch] - self.gain[ch]) * self.glide;
                let mut x = frame[ch] * self.gain[ch];
                // the gate, on what the tubes are about to get
                let level = x.abs() * (1.0 / NOMINAL);
                let env = &mut self.gate_env[ch];
                *env += (level - *env) * if level > *env { self.gate_coeff.0 } else { self.gate_coeff.1 };
                if *env < 1e-9 {
                    *env = 0.0;
                }
                let target = if s.gate { Self::gate(*env) } else { 1.0 };
                self.gate_gain[ch] += (target - self.gate_gain[ch]) * self.glide;
                x *= self.gate_gain[ch];
                // the cell: the curve of the tube, driven harder as it is biased toward cutoff, then the gain
                let k = (1.0 + BIAS_DRIVE * self.bias) / self.clip;
                let (back, g) = (1.0 / k, self.mu);
                self.up[ch].process(&mut buf, x);
                for v in &mut buf[..2] {
                    *v = Colour::Tube.shape_fast(tab, *v * k) * back * g;
                }
                frame[ch] = self.down[ch].process(&mut buf);
            }
            self.output.process(std::slice::from_mut(frame), 1.0);
            // the side chain hears the output (feedback); the control voltage is the larger of the two sides
            let mut cv = 0.0f32;
            for ch in 0..2 {
                let r = self.side[ch].run(frame[ch]).abs() * (1.0 / NOMINAL);
                let env = &mut self.env[ch];
                *env += (r - *env) * if r > *env { s.attack } else { s.release };
                if *env < 1e-9 {
                    *env = 0.0;
                }
                let slow = &mut self.slow[ch];
                *slow += (*env - *slow) * if *env > *slow { s.slow_attack } else { s.slow_release };
                if *slow < 1e-9 {
                    *slow = 0.0;
                }
                cv = cv.max(self.scale * ((1.0 - s.slow) * *env + s.slow * *slow));
            }
            self.bias = cv.min(BIAS_MAX);
            self.mu = mu(self.bias);
        }
        self.iron_out.process(chunk);
        self.band.process(chunk);
        self.hiss.add(chunk, HISS);
        self.hum.add(chunk, HUM);
        for (frame, d) in chunk.iter_mut().zip(dry.iter()).take(n) {
            self.bypass += (s.bypass - self.bypass) * self.glide;
            for ch in 0..2 {
                frame[ch] += (d[ch] - frame[ch]) * self.bypass;
            }
        }
    }
}

struct Maletomp {
    knobs: Knobs<4>,
    mode: Mode,
    rate: f32,
    path: Path,
}

impl Maletomp {
    fn set(&self) -> Set {
        let k = &self.knobs;
        // (on a mono channel the sides are one: LEFT's setting)
        let mono = k.get(INPUT[1]) > 100.0;
        let gain = |ch: usize| db(k.get(INPUT[if mono { 0 } else { ch }]).clamp(-12.0, 24.0));
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * self.rate)).exp();
        let (attack, release, slow) = self.mode.times();
        let off = self.mode == Mode::Off;
        Set {
            gain: [gain(0), gain(1)],
            scale: if off { 0.0 } else { COMP_AT_5 * (k.get(COMP).clamp(0.0, 10.0) / 5.0).powf(1.5) },
            attack: coefficient(attack),
            release: coefficient(release),
            slow,
            slow_attack: coefficient(SLOW_STAGE_MS.0),
            slow_release: coefficient(SLOW_STAGE_MS.1),
            gate: !off,
            bypass: if k.on(BYPASS) { 1.0 } else { 0.0 },
        }
    }
}

impl Effect for Maletomp {
    /// RIGHT at 1000 is "this is a mono channel"
    const MONO_REST: &'static [(usize, f32)] = &[(1, 1000.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.set();
        for chunk in frames.chunks_mut(CHUNK) {
            self.path.run(chunk, &s);
        }
    }

    fn reset(&mut self) {
        self.path.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.path, &mut old.path);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.path.reduction());
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", Mode::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x0a1e_70b9u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Maletomp { knobs, mode, rate, path: Path::new(rate, seed) })
    })
}
