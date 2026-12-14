//! Multitap Echo (F-FX-021: legacy `plugins/MultitapEcho`): up to 32 echoes, one step apart, each low-passed and at
//! its own level, from one memory the length of the longest.
//!
//! The unit (its rack face: "MT-32 32 tap digital delay", a multitap of the late eighties) is the whole signal path
//! of such a box (docs/rack-sound.md), not the legacy algorithm with a coat of paint:
//! - an op-amp input stage that clips 20 dB over 0 VU;
//! - the converters: 16 bits at a 44.1 kHz clock, so the sound ends near 19 kHz and carries the word's own noise;
//!   what they write is the one memory, and the dry sound is taken from just after them;
//! - the memory has a fixed number of words (262144, as a box of the time did), so the longer the longest echo the
//!   slower the clock it runs at: a train of 32 echoes 500 ms apart (16 s) runs at 16.4 kHz and its sound ends near
//!   7 kHz, where a short train keeps the full band. The memory's reconstruction filter (two poles at 0.45 times
//!   that clock) follows the train's length;
//! - each tap read from the memory between its samples (third-order interpolation), at its own delay (its number
//!   times the step), through its own low-pass of `lowpassStages` poles in cascade at its own corner, and at its
//!   own level. The step glides when its knob moves, and so does every level, so nothing steps or clicks;
//! - the sum clips at full scale, as a digital adder does, and the box's own floor sits under it.
//!
//! Defects of the legacy algorithm, fixed here:
//! - the `lowpassStages` poles did not cascade: each stage filtered the input, and only the last one's output was
//!   heard, so 1 to 4 poles all sounded as one pole. Here each stage filters the previous one;
//! - the echoes were written ahead into a ring a piece at a time at an offset rounded to the piece, so a turn of the
//!   step knob left the old echoes sounding at the old time and started new ones at the new, and a piece shorter than
//!   its period (the first after a seek, the last of a block) skipped part of the ring. Here the memory is written
//!   a sample at a time and the taps are read, so a turn of the knob glides every echo to its new time;
//! - the corner of the one-pole filters was a matched pole, off near the top of the band: the corners are now
//!   exact (-3 dB at the graph's frequency) at any rate, and a corner above the band simply leaves it open;
//! - the sum of up to 32 echoes could grow past full scale with nothing to stop it.
//!
//! State, version 1: parameters `steps` (4–32, 16, stepped), `stepLength` (1–500 ms, 100), `dryGain` (−80–20 dB, 0),
//! `swapInputs` (a switch, off), `lowpassStages` (1–4, 1, stepped); fields `amplitude` (each echo's level, dB, −60–0,
//! 0) and `lowpass` (each echo's low-pass, as log10(f / 20 Hz), 0–3, 3): 32 values each, the first `steps` used.
//! (The legacy graphs had `steps` points and went back to their defaults when the steps changed; here every step
//! keeps its values.)
//!
//! Measured (48 kHz, 0 VU at 1 kHz, the defaults): unity for the dry sound and for each echo (a tap in phase adds
//! its 6 dB steps); a harmonic under 0.001 % at 0 VU and at +17 dB, a residue of -91 dBFS (the word's noise and the
//! hiss); past full scale (+20 dB) the adder clips, third harmonic 8.5 %; a floor of -86 dBFS with 16 taps (each
//! carries the word's noise, and they add; -91 dBFS with 4); the band of a short train -0.02 dB at 10 kHz, -3.4 dB
//! at 19 kHz, -33 dB at 22 kHz, and of the 16 s train -7.5 dB at 10 kHz and -18.5 dB at 15 kHz; four poles against
//! one: -2.2 dB against -0.2 dB at 15 kHz.

use lm_base::Result;
use lm_dsp::character::{Colour, Converter, Hiss, Stage};
use lm_dsp::math::dbfs_to_amp;
pub use lm_dsp::modulation_effects::MAX_STEPS;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, reals, starts_cell};

pub const ID: &str = "multitapecho";
const KEYS: [&str; 5] = ["steps", "stepLength", "dryGain", "swapInputs", "lowpassStages"];
const MAX_STAGES: usize = 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.multitapecho.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn steps_of(value: f64) -> Value {
    Value::list((0..MAX_STEPS).map(|_| Value::real(value).unwrap_or(Value::NULL)))
}

fn schemas() -> Vec<NodeSchema> {
    let list = |min, max| FieldKind::List(Box::new(FieldKind::Real { min, max }));
    vec![
        NodeSchema::new("plugin:multitapecho", 1)
            .param(ParamSpec::new("steps", 4.0, MAX_STEPS as f64, 16.0).scale(Scale::Stepped))
            .param(ParamSpec::new("stepLength", 1.0, 500.0, 100.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("dryGain", -80.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("swapInputs", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("lowpassStages", 1.0, 4.0, 1.0).scale(Scale::Stepped))
            .field(FieldSpec::new("amplitude", list(-60.0, 0.0)).default(steps_of(0.0)))
            .field(FieldSpec::new("lowpass", list(0.0, 3.0)).default(steps_of(3.0))),
    ]
}

/// A graph of the state as the echoes' values: the list's values in order, the steps it does not have at @p rest
fn graph(values: &[f64], rest: f32) -> [f32; MAX_STEPS] {
    core::array::from_fn(|i| values.get(i).map_or(rest, |v| *v as f32))
}

/// The longest echo: 32 steps of 500 ms, and a little room
const MEMORY_SECONDS: f32 = 16.1;
/// The converters' clock and word, and the box's own floor
const CLOCK_HZ: f32 = 44_100.0;
const BITS: u32 = 16;
const HISS: f32 = -92.0;
/// The memory's size in words: the clock drops when the longest echo needs more than this at the full clock
const WORDS: f32 = 262_144.0;
/// How fast the step, the levels and the side swap follow their knobs
const GLIDE_STEP_MS: f32 = 60.0;
const GLIDE_LEVEL_MS: f32 = 10.0;

fn glide(ms: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (ms * 0.001 * rate)).exp()
}

/// A one-pole low-pass by the bilinear transform (exact corner), its gain for a corner of `hz`
fn pole_gain(hz: f32, rate: f32) -> f32 {
    let g = (std::f32::consts::PI * (hz / rate).clamp(1e-5, 0.49)).tan();
    g / (1.0 + g)
}

struct Taps {
    knobs: Knobs<5>,
    rate: f32,
    amp: [f32; MAX_STEPS],
    lp: [f32; MAX_STEPS],
    memory: Vec<[f32; 2]>,
    write: usize,
    /// The step now, in samples (it glides to the knob's)
    step: f32,
    dry: f32,
    swap: f32,
    /// Each tap's level now (it glides to its target)
    gain: [f32; MAX_STEPS],
    /// Each tap's filter: the state of each stage, each side
    pole: [[[f32; 2]; MAX_STAGES]; MAX_STEPS],
    /// The memory's reconstruction filter (two poles), each side
    mem: [[f32; 2]; 2],
    /// The reconstruction filter's coefficients, worked out at a grid cell's start and kept for the cell's other
    /// pieces (the host's blocks end where they like)
    recon: Option<[f32; 3]>,
    input: Stage,
    converter: Converter,
    hiss: Hiss,
}

impl Taps {
    fn new(knobs: Knobs<5>, amp: [f32; MAX_STEPS], lp: [f32; MAX_STEPS], rate: f32, seed: u64) -> Self {
        let steps = Self::steps_of(&knobs);
        Self {
            knobs,
            rate,
            amp,
            lp,
            memory: vec![[0.0; 2]; (MEMORY_SECONDS * rate) as usize + 8],
            write: 0,
            step: Self::step_of(&knobs, rate),
            dry: dbfs_to_amp(knobs.get(2)),
            swap: if knobs.on(3) { 1.0 } else { 0.0 },
            gain: core::array::from_fn(|i| if i < steps { dbfs_to_amp(amp[i]) } else { 0.0 }),
            pole: [[[0.0; 2]; MAX_STAGES]; MAX_STEPS],
            mem: [[0.0; 2]; 2],
            recon: None,
            input: Stage::new(Colour::OpAmp, 20.0, rate),
            converter: Converter::new(BITS, CLOCK_HZ, rate, seed),
            hiss: Hiss::new(seed ^ 0x9e37_79b9),
        }
    }

    fn steps_of(knobs: &Knobs<5>) -> usize {
        (knobs.get(0).round().max(1.0) as usize).min(MAX_STEPS)
    }

    fn step_of(knobs: &Knobs<5>, rate: f32) -> f32 {
        knobs.get(1).clamp(1.0, 500.0) * 0.001 * rate
    }

    /// What was written `delay` samples ago (1 or more), read between the memory's samples (Catmull-Rom)
    #[inline]
    fn read(&self, delay: f32) -> [f32; 2] {
        let n = self.memory.len();
        let whole = delay.floor();
        let t = delay - whole;
        let back = whole as usize;
        // the four samples around the point: one newer, the two it lies between, one older
        let base = self.write + 3 * n - back;
        let at = |k: usize| self.memory[(base + k) % n];
        // (delay `back - 1`, `back`, `back + 1`, `back + 2`: the point lies between the second and the third)
        let (p0, p1, p2, p3) = (at(1), at(0), at(n - 1), at(n - 2));
        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            let (q0, q1, q2, q3) = (p0[ch], p1[ch], p2[ch], p3[ch]);
            out[ch] =
                q1 + 0.5 * t * (q2 - q0 + t * (2.0 * q0 - 5.0 * q1 + 4.0 * q2 - q3 + t * (3.0 * (q1 - q2) + q3 - q0)));
        }
        out
    }
}

impl Effect for Taps {
    /// The unit's own delay on its dry sound (its stages and converters: the group delay of the low middle of the
    /// band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        4
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let rate = self.rate;
        let steps = Self::steps_of(&self.knobs);
        let stages = (self.knobs.get(4).round().max(1.0) as usize).min(MAX_STAGES);
        let step_target = Self::step_of(&self.knobs, rate);
        let dry_target = dbfs_to_amp(self.knobs.get(2));
        let swap_target = if self.knobs.on(3) { 1.0 } else { 0.0 };
        let (g_step, g_level) = (glide(GLIDE_STEP_MS, rate), glide(GLIDE_LEVEL_MS, rate));
        let longest = (self.memory.len() - 6) as f32;
        // Each tap's target level and filter, once a piece
        let mut target = [0.0f32; MAX_STEPS];
        let mut pole = [0.0f32; MAX_STEPS];
        for i in 0..MAX_STEPS {
            if i < steps {
                target[i] = dbfs_to_amp(self.amp[i]);
                pole[i] = pole_gain(20.0 * 10f32.powf(self.lp[i].clamp(0.0, 3.0)), rate);
            }
            // the stages not in use hold nothing, so that one switched on starts clean
            for stage in self.pole[i].iter_mut().skip(stages) {
                *stage = [0.0; 2];
            }
        }
        // The memory's reconstruction filter: the clock the longest echo leaves in 262144 words
        if starts_cell() || self.recon.is_none() {
            let seconds = (steps as f32 * self.step / rate).max(1e-3);
            let clock = (WORDS / seconds).min(CLOCK_HZ * 4.0);
            let g = (std::f32::consts::PI * (0.45 * clock / rate).clamp(1e-5, 0.49)).tan();
            let k = std::f32::consts::SQRT_2;
            let a1 = 1.0 / (1.0 + g * (g + k));
            self.recon = Some([a1, g * a1, g * g * a1]);
        }
        let [a1, a2, a3] = self.recon.unwrap_or_default();
        let n = self.memory.len();
        for frame in frames.iter_mut() {
            self.step += (step_target - self.step) * g_step;
            self.dry += (dry_target - self.dry) * g_level;
            self.swap += (swap_target - self.swap) * g_level;
            // the input stage and the converters
            let mut x = [*frame];
            self.input.process(&mut x, 1.0);
            self.converter.process(&mut x);
            let x = x[0];
            // into the memory, through its filter
            let mut w = [0.0f32; 2];
            for ch in 0..2 {
                let [ic1, ic2] = &mut self.mem[ch];
                let v3 = x[ch] - *ic2;
                let v1 = a1 * *ic1 + a2 * v3;
                let v2 = *ic2 + a2 * *ic1 + a3 * v3;
                *ic1 = 2.0 * v1 - *ic1;
                *ic2 = 2.0 * v2 - *ic2;
                w[ch] = v2;
            }
            self.write = (self.write + 1) % n;
            self.memory[self.write] = w;
            // the taps
            let mut wet = [0.0f32; 2];
            for i in 0..MAX_STEPS {
                let gain = self.gain[i] + (target[i] - self.gain[i]) * g_level;
                self.gain[i] = gain;
                if target[i] == 0.0 && gain < 1e-6 {
                    self.gain[i] = 0.0;
                    self.pole[i] = [[0.0; 2]; MAX_STAGES];
                    continue;
                }
                let delay = ((i + 1) as f32 * self.step).clamp(2.0, longest);
                let mut y = self.read(delay);
                let state = &mut self.pole[i];
                for stage in state.iter_mut().take(stages) {
                    for ch in 0..2 {
                        let v = (y[ch] - stage[ch]) * pole[i];
                        y[ch] = v + stage[ch];
                        stage[ch] = y[ch] + v;
                    }
                }
                wet[0] += y[0] * gain;
                wet[1] += y[1] * gain;
            }
            // the echoes' sides, swapped or not (the dry sound is not), and the adder's full scale
            let (l, r) = (wet[0] + (wet[1] - wet[0]) * self.swap, wet[1] + (wet[0] - wet[1]) * self.swap);
            *frame = [(x[0] * self.dry + l).clamp(-1.0, 1.0), (x[1] * self.dry + r).clamp(-1.0, 1.0)];
        }
        self.hiss.add(frames, HISS);
    }

    fn reset(&mut self) {
        self.memory.fill([0.0; 2]);
        self.pole = [[[0.0; 2]; MAX_STAGES]; MAX_STEPS];
        self.mem = [[0.0; 2]; 2];
        self.input.reset();
        self.converter.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.memory.len() != self.memory.len() {
            return false;
        }
        std::mem::swap(&mut self.memory, &mut old.memory);
        std::mem::swap(&mut self.pole, &mut old.pole);
        std::mem::swap(&mut self.mem, &mut old.mem);
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.converter, &mut old.converter);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        (self.write, self.step, self.dry, self.swap, self.gain) = (old.write, old.step, old.dry, old.swap, old.gain);
        self.recon = old.recon;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let amp = graph(&reals(state, "amplitude")?, 0.0);
    let lp = graph(&reals(state, "lowpass")?, 3.0);
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x7a77_e500u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Taps::new(knobs, amp, lp, rate, seed))
    })
}
