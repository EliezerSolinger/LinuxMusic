//! Flanger (F-FX-016: legacy `plugins/Flanger`, Dave French's): two short delays swept by a quadrature LFO, with
//! feedback and white noise. Wet only: dry and wet are the host's.
//!
//! The unit (its rack face: "SOLARIS Studio Flanger FL-7, analog delay line", a studio box of the seventies) is the
//! signal path of a bucket-brigade flanger (docs/rack-sound.md), not the legacy algorithm with a coat of paint
//! (figures measured at 48 kHz, controls at their defaults unless said):
//! - an op-amp input stage (clipping 18 dB over 0 VU, at the engine's rate: see `op_amp`) and a coupling capacitor
//!   at 20 Hz;
//! - the regeneration is summed in before the line, so every turn of the loop goes through everything below;
//! - the compander: the signal is squeezed 2:1 around 0 VU before the line and expanded after it. The line's noise
//!   (-64 dBFS) comes in between, so it breathes: the residue is -83 dBFS under a tone at -40 dB, -74 under -20 dB
//!   and -61 at 0 VU (where the clipping's distortion is most of it). The expander also doubles the filters' loss
//!   in decibels, which is what makes the top go so fast;
//! - the bucket brigade (2048 stages): its input clips softly (a tape-like shoulder, 9 dB over 0 VU): third
//!   harmonic 0.7 % at 0 VU (second under 0.01 %), 2.7 % at +12 dB, where the output is 1.6 dB under what it would
//!   be. The clock that sets the delay sets the band: the filters in front of the line and behind it (two poles
//!   each) sit at min(12 kHz, 300 / delay in seconds), so a long delay is a dark one. Gain at 8 kHz / 12 kHz:
//!   -1.2 / -12.7 dB at 1 ms; at 50 ms: -3.1 dB at 4 kHz and -27 dB at 8 kHz. At 1 kHz the unit is 0.4 dB under
//!   unity;
//! - the line is read between its samples (Catmull-Rom), and a turn of the delay knob, the sweep's width or the
//!   stereo phase glides over 30 ms. The legacy line read whole samples, so the sweep stepped, and its clicks were
//!   the "zipper" of a cheap flanger. The filters' own delay and the clipping stage's (3.3 samples, measured) are
//!   taken off the line, so the delay is what the knob says (within 0.01 ms from 0.2 ms up); the knob's shortest
//!   0.1 ms comes out as 0.13 ms, as the line cannot be shorter than the filters;
//! - the regeneration's own coupling (a 25 Hz high-pass in the loop, so no DC or rumble builds up) and the
//!   line's clipping and filters bound it: at +-1 (taken as 0.97) it rings but never grows (the legacy line had no
//!   ceiling), and a silent input stays at the floor with no DC;
//! - the invert switch crosses the regeneration (each side's line feeds the other's). The legacy one swapped the
//!   sides' inputs instead, which moved the sweeps even with no feedback;
//! - the buffer's op-amp output stage (18 dB over 0 VU) and its floor, hiss at -90 dBFS (measured -89.9, with
//!   nothing at the input).
//!
//! State, version 1: parameters `delayTime` (0.0001-0.05 s, 0.001), `lfoPeriod` (0.01-60 s, 0.25; the legacy knob
//! "LFO frequency" was a period), `lfoAmount` (0-0.0025 s, 0), `stereoPhase` (0-360 degrees, 90), `feedback`
//! (-1 to 1, 0), `noise` (0-0.05, 0: white noise into the line, uniform, as the legacy knob), `invert` (a switch,
//! off).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Compander, Stage, db};
use lm_dsp::noise::White;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, starts_cell};

pub const ID: &str = "flanger";
const KEYS: [&str; 7] = ["delayTime", "lfoPeriod", "lfoAmount", "stereoPhase", "feedback", "noise", "invert"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.flanger.name",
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
        NodeSchema::new("plugin:flanger", 1)
            .param(ParamSpec::new("delayTime", 0.0001, 0.05, 0.001).scale(Scale::Log).unit("s"))
            .param(ParamSpec::new("lfoPeriod", 0.01, 60.0, 0.25).scale(Scale::Log).unit("s"))
            .param(ParamSpec::new("lfoAmount", 0.0, 0.0025, 0.0).unit("s"))
            .param(ParamSpec::new("stereoPhase", 0.0, 360.0, 90.0).unit("°"))
            .param(ParamSpec::new("feedback", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("noise", 0.0, 0.05, 0.0))
            .param(ParamSpec::new("invert", 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// The longest delay: the knob's 50 ms and the sweep's 5 ms, and a little room
const MEMORY_SECONDS: f32 = 0.06;
/// How fast the delay, the sweep and the stereo phase follow their knobs
const GLIDE_MS: f32 = 30.0;
/// How far the clipping stage is over 0 VU, the line's own noise (before the expander) and the buffer's hiss, dBFS
const LINE_HEADROOM: f32 = 9.0;
const LINE_NOISE: f32 = -64.0;
const HISS: f32 = -90.0;
/// The line's stages and the clock: the band is min(`BAND_TOP`, `CLOCK_BAND` / delay in seconds), Hz
const BAND_TOP: f32 = 12_000.0;
const CLOCK_BAND: f32 = 300.0;
/// The most the regeneration brings back (the line's clipping holds it from there)
const REGEN_MAX: f32 = 0.97;
/// What the oversampled clipping stage delays the signal by, samples (measured)
const STAGE_DELAY: f32 = 3.3;

/// An op-amp stage, clipping 18 dB over 0 VU (full scale): clean to 70 % of it, a hard knee above. It runs at the
/// engine's rate, not oversampled: the oversampling filters would delay the signal by some 3.6 samples a stage, and
/// the shortest delay of the knob is 4.8 samples. Its harmonics fold only for a signal above 70 % of full scale
fn op_amp(frames: &mut [[f32; 2]]) {
    let clip = lm_dsp::character::NOMINAL * db(18.0);
    for frame in frames.iter_mut() {
        for v in frame.iter_mut() {
            *v = Colour::OpAmp.shape(*v / clip) * clip;
        }
    }
}

/// A two-pole low-pass (Butterworth) per side, its cutoff set from block to block
#[derive(Clone, Copy, Debug, Default)]
struct Filter {
    b: [[f32; 3]; 2],
    a: [[f32; 2]; 2],
    z: [[f32; 2]; 2],
}

impl Filter {
    fn set(&mut self, ch: usize, hz: f32, rate: f32) {
        let w = std::f32::consts::TAU * (hz / rate).clamp(1e-4, 0.45);
        let (s, c) = w.sin_cos();
        let alpha = s * std::f32::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        self.b[ch] = [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0];
        self.a[ch] = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    #[inline]
    fn run(&mut self, x: f32, ch: usize) -> f32 {
        let (b, a, z) = (&self.b[ch], &self.a[ch], &mut self.z[ch]);
        let y = b[0] * x + z[0];
        z[0] = b[1] * x - a[0] * y + z[1];
        z[1] = b[2] * x - a[1] * y;
        y
    }

    fn clear(&mut self) {
        self.z = [[0.0; 2]; 2];
    }
}

struct Flange {
    knobs: Knobs<7>,
    rate: f32,
    memory: Vec<[f32; 2]>,
    write: usize,
    /// The delay, the sweep (samples) and the stereo phase (radians) now: they glide to the knobs'
    delay: f32,
    amount: f32,
    offset: f32,
    phase: f64,
    coupling: Band,
    clip: Stage,
    compander: Compander,
    before: Filter,
    after: Filter,
    /// What the line gave the last sample (the regeneration's source, after its coupling) and its coupling's memory
    regen: [f32; 2],
    regen_low: [f32; 2],
    line_noise: White,
    hiss: White,
    injected: White,
    /// What the filters and the stage take off the delay: worked out at a grid cell's start, kept for the cell's other
    /// pieces (the host's blocks end where they like)
    take: [f32; 2],
}

impl Flange {
    fn new(knobs: Knobs<7>, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            rate,
            memory: vec![[0.0; 2]; (MEMORY_SECONDS * rate) as usize + 16],
            write: 0,
            delay: knobs.get(0).clamp(0.0001, 0.05) * rate,
            amount: knobs.get(2).clamp(0.0, 0.0025) * rate,
            offset: knobs.get(3).to_radians(),
            phase: 0.0,
            coupling: Band::new(20.0, rate, rate),
            clip: Stage::new(Colour::Tape, LINE_HEADROOM, rate),
            compander: Compander::new(rate),
            before: Filter::default(),
            after: Filter::default(),
            regen: [0.0; 2],
            regen_low: [0.0; 2],
            line_noise: White::new(seed),
            hiss: White::new(seed ^ 0x9e37_79b9),
            injected: White::new(seed ^ 0x51ed_270b),
            take: [0.0; 2],
        }
    }

    /// What was written `delay` samples ago (1 or more), read between the memory's samples (Catmull-Rom)
    #[inline]
    fn read(&self, delay: f32, ch: usize) -> f32 {
        let n = self.memory.len();
        let whole = delay.floor();
        let t = delay - whole;
        let age = whole as usize;
        // the four samples around the point: the two it lies between, one newer, one older
        let at = |back: usize| self.memory[(self.write + 2 * n - age - back + 1) % n][ch];
        let (p0, p1, p2, p3) = (at(0), at(1), at(2), at(3));
        p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
    }
}

impl Effect for Flange {
    // the phase between the sides' LFOs
    const MONO_REST: &'static [(usize, f32)] = &[(3, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let delay_to = k.get(0).clamp(0.0001, 0.05) * self.rate;
        let period = k.get(1).clamp(0.01, 60.0);
        let amount_to = k.get(2).clamp(0.0, 0.0025) * self.rate;
        let offset_to = k.get(3).clamp(0.0, 360.0).to_radians();
        let regen = k.get(4).clamp(-1.0, 1.0) * REGEN_MAX;
        let inject = k.get(5).clamp(0.0, 0.05) / 1.732;
        let cross = k.on(6);

        op_amp(frames);
        self.coupling.process(frames);

        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * self.rate)).exp();
        let step = std::f64::consts::TAU / (f64::from(period) * f64::from(self.rate));
        let longest = self.memory.len() as f32 - 8.0;
        let loop_low = 1.0 - (-std::f32::consts::TAU * 25.0 / self.rate).exp();
        let (line_noise, hiss) = (db(LINE_NOISE), db(HISS));

        // The band follows the delay (the clock), and the filters' and the stage's own delay comes off the line
        let mut take = self.take;
        for (ch, take) in take.iter_mut().enumerate().filter(|_| starts_cell()) {
            let sweep = (self.phase + f64::from(self.offset) * ch as f64).sin() as f32;
            let samples = self.delay + self.amount * (1.0 + sweep);
            let band = (CLOCK_BAND * self.rate / samples.max(1.0)).min(BAND_TOP).min(self.rate * 0.45);
            self.before.set(ch, band, self.rate);
            self.after.set(ch, band, self.rate);
            // (the group delay of a two-pole Butterworth at low frequencies: sqrt 2 / w)
            *take = 2.0 * std::f32::consts::SQRT_2 * self.rate / (std::f32::consts::TAU * band) + STAGE_DELAY;
        }
        self.take = take;

        for frame in frames.iter_mut() {
            self.delay += (delay_to - self.delay) * glide;
            self.amount += (amount_to - self.amount) * glide;
            self.offset += (offset_to - self.offset) * glide;
            let sweep = [
                self.phase.sin() as f32,
                (self.phase + f64::from(self.offset)).sin() as f32,
            ];
            self.phase = (self.phase + step) % std::f64::consts::TAU;

            // the regeneration (crossed when inverted) and the noise knob's, summed in before the line
            let from = if cross { [self.regen[1], self.regen[0]] } else { self.regen };
            let mut one = [[0.0f32; 2]; 1];
            for (ch, v) in one[0].iter_mut().enumerate() {
                *v = frame[ch] + from[ch] * regen + self.injected.next() * inject;
            }
            self.compander.compress(&mut one);
            self.clip.process(&mut one, 1.0);
            let mut y = [0.0f32; 2];
            self.write = (self.write + 1) % self.memory.len();
            for ch in 0..2 {
                let x = self.before.run(one[0][ch], ch);
                self.memory[self.write][ch] = x;
                let d = (self.delay + self.amount * (1.0 + sweep[ch]) - take[ch]).clamp(1.0, longest);
                let read = self.read(d, ch);
                y[ch] = self.after.run(read, ch) + self.line_noise.next() * line_noise;
            }
            let mut one = [y];
            self.compander.expand(&mut one);
            let y = one[0];
            for ch in 0..2 {
                // the regeneration's coupling: no DC or rumble goes round
                self.regen_low[ch] += (y[ch] - self.regen_low[ch]) * loop_low;
                self.regen[ch] = y[ch] - self.regen_low[ch];
                frame[ch] = y[ch];
            }
        }
        op_amp(frames);
        for frame in frames.iter_mut() {
            frame[0] += self.hiss.next() * hiss;
            frame[1] += self.hiss.next() * hiss;
        }
    }

    fn reset(&mut self) {
        self.memory.fill([0.0; 2]);
        self.coupling.reset();
        self.clip.reset();
        self.compander.reset();
        self.before.clear();
        self.after.clear();
        self.regen = [0.0; 2];
        self.regen_low = [0.0; 2];
        self.phase = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.memory.len() != self.memory.len() {
            return false;
        }
        std::mem::swap(&mut self.memory, &mut old.memory);
        std::mem::swap(&mut self.coupling, &mut old.coupling);
        std::mem::swap(&mut self.clip, &mut old.clip);
        std::mem::swap(&mut self.compander, &mut old.compander);
        std::mem::swap(&mut self.before, &mut old.before);
        std::mem::swap(&mut self.after, &mut old.after);
        std::mem::swap(&mut self.line_noise, &mut old.line_noise);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.injected, &mut old.injected);
        (self.write, self.delay, self.amount, self.offset, self.phase) =
            (old.write, old.delay, old.amount, old.offset, old.phase);
        (self.regen, self.regen_low) = (old.regen, old.regen_low);
        self.take = old.take;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0xf1a9_e701u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Flange::new(knobs, rate, seed))
    })
}
