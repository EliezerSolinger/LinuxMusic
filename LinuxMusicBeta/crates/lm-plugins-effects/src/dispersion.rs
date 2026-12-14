//! Dispersion: a boutique studio box of today (rack face: "VOSS DISPERSER, all-pass smearing unit"), clean on
//! purpose, whose whole work is a chain of up to 999 second-order all-passes with feedback and an optional DC block.
//!
//! The signal path of the unit (docs/rack-sound.md), after the legacy chain whose algorithm (Lost Robot's) is kept:
//! - an op-amp input buffer clipping 22 dB over 0 VU (clean at 0 VU: harmonics under -110 dB; it bites from about
//!   +19 dB on);
//! - the chain, in double precision, as transposed direct form II sections: `amount` of them, all alike (corner
//!   `frequency`, Q `resonance`; each has unit gain at every frequency, only the phase turns). The count is not a
//!   whole number inside the box: it glides (4 ms) to the knob, and the output is read between two taps of the chain
//!   (linearly, the way a tap moves along a line), so a step of the amount is a short morph and no longer a click;
//! - the feedback: the chain's output, through a 1 Hz coupling (so no DC rides round the loop) and an op-amp
//!   limiter 20 dB over 0 VU, back to the input one sample later with the knob's gain (held at 0.999 at the ends,
//!   a lossless loop would grow without end). The limiter is what stops a resonance: the loop alone brings up to
//!   60 dB of gain at the frequencies where its phase aligns. The feedback comes in with the first filter (no
//!   comb of one sample before there is a chain);
//! - the DC block (7 Hz, one pole) is inside the loop (its output is what feeds back and what leaves), fading in
//!   and out in 10 ms;
//! - an op-amp output buffer clipping 22 dB over 0 VU, and the box's floor, -94 dBFS.
//! The frequency and the resonance glide (10 ms, in the logarithm) to their knobs: with 999 sections in a row a
//! jump of the coefficients rings as a click.
//!
//! The legacy algorithm's defects, and what each became (measured at 48 kHz): single precision memories (at 20 Hz and
//! Q 8, 999 sections left -65 dBFS besides a 0 VU tone; here -87.6, the chain's own start-up transient); coefficients
//! that jumped (a 10 % step of the corner over 300 sections threw a 0.1 tone to 0.128; now 0.101); the amount that put
//! new sections in at zero state (20 to 300 sections jumped 0.0395 on a tone of slope 0.004; now 0.0084); a feedback
//! with no limit but 0.999 (a 20 Hz tone at 0 VU came out at a peak of 33; now 1.29) that carried DC round the loop
//! (100 times at feedback 0.99); the DC block outside the loop, its memory left as a step when switched off (0.088;
//! now 0.0003); a corner above the rate at a lower sample rate (an unstable section, NaN; now held under 0.49 of it).
//! Measured: gain 0.00 dB from 20 Hz to 20 kHz at any amount, floor -94.0 dBFS, at 0 VU the harmonics are under
//! 1e-6, at +20 dB the third is 0.13 %.
//!
//! State, version 1: parameters `amount` (0–999 filters, 0, stepped), `frequency` (20–20 000 Hz, 200), `resonance`
//! (0.01–8, 0.707), `feedback` (−1–1, 0), `dcOffsetRemoval` (a switch, off).

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, NOMINAL, Stage, db};
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "dispersion";
const KEYS: [&str; 5] = ["amount", "frequency", "resonance", "feedback", "dcOffsetRemoval"];

/// The most all-pass filters the chain has
const MAX_FILTERS: usize = 999;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dispersion.name",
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
        NodeSchema::new("plugin:dispersion", 1)
            .param(ParamSpec::new("amount", 0.0, MAX_FILTERS as f64, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("frequency", 20.0, 20_000.0, 200.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("resonance", 0.01, 8.0, 0.707))
            .param(ParamSpec::new("feedback", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("dcOffsetRemoval", 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// The loop's gain at the feedback knob's ends. The all-passes pass every frequency at unity gain, so a feedback of
/// ±1 makes the loop lossless: poles on the unit circle, and an input at one of their frequencies grows without end
/// (the legacy plugin's ends did exactly that). Held a hair inside, the loop rings for seconds; any value within
/// ±0.999 is the legacy one
const MAX_LOOP_GAIN: f32 = 0.999;
/// How far over 0 VU the buffers clip, and the loop's limiter, dB
const BUFFER_HEADROOM: f32 = 22.0;
const LOOP_HEADROOM: f32 = 20.0;
/// The box's floor, dBFS
const HISS: f32 = -94.0;
/// The glides' time constants, seconds: the number of filters, the corner and the Q, the DC block's switch
const COUNT_GLIDE: f32 = 0.004;
const TUNE_GLIDE: f32 = 0.010;
const DC_GLIDE: f32 = 0.010;
/// The DC block's corner and the loop's coupling, Hz
const DC_CORNER: f64 = 7.0;
const COUPLING_CORNER: f64 = 1.0;
/// Added at the chain's input so that its memories never fall into denormals (-400 dBFS)
const TINY: f64 = 1e-20;

/// The sections' coefficients for a corner (Hz) and a Q: the all-pass `(a2 + a1 z^-1 + z^-2) / (1 + a1 z^-1 + a2
/// z^-2)` of the RBJ cookbook
fn coefficients(hz: f64, q: f64, rate: f64) -> (f64, f64) {
    let w0 = std::f64::consts::TAU * hz.min(0.49 * rate) / rate;
    let alpha = w0.sin() / (2.0 * q);
    (-2.0 * w0.cos() / (1.0 + alpha), (1.0 - alpha) / (1.0 + alpha))
}

/// A one-pole glide coefficient for time constant `seconds`
fn glide(seconds: f32, rate: f32) -> f64 {
    1.0 - (-1.0 / f64::from(seconds * rate)).exp()
}

struct Disperse {
    knobs: Knobs<5>,
    rate: f32,
    /// The sections' memories, each side apart (those from `run` on are all zero)
    s1: Vec<[f64; 2]>,
    s2: Vec<[f64; 2]>,
    run: usize,
    /// How many sections the output is read after, now (it glides to the knob's)
    count: f64,
    /// The corner (Hz) and the Q now, and the coefficients they give
    hz: f64,
    q: f64,
    a1: f64,
    a2: f64,
    /// The loop's feedback, the coupling's memory, the DC block's memory and how much of its work is on (0 to 1)
    feedback: [f64; 2],
    coupling: [f64; 2],
    integrator: [f64; 2],
    dc_on: f64,
    input: Stage,
    output: Stage,
    hiss: Hiss,
}

impl Disperse {
    fn new(knobs: Knobs<5>, rate: f32, seed: u64) -> Self {
        let (hz, q) = (f64::from(knobs.get(1)), f64::from(knobs.get(2)));
        let (a1, a2) = coefficients(hz, q, f64::from(rate));
        Self {
            knobs,
            rate,
            s1: vec![[0.0; 2]; MAX_FILTERS],
            s2: vec![[0.0; 2]; MAX_FILTERS],
            run: 0,
            count: f64::from(knobs.get(0).clamp(0.0, MAX_FILTERS as f32)),
            hz,
            q,
            a1,
            a2,
            feedback: [0.0; 2],
            coupling: [0.0; 2],
            integrator: [0.0; 2],
            dc_on: if knobs.on(4) { 1.0 } else { 0.0 },
            input: Stage::new(Colour::OpAmp, BUFFER_HEADROOM, rate),
            output: Stage::new(Colour::OpAmp, BUFFER_HEADROOM, rate),
            hiss: Hiss::new(seed),
        }
    }

    /// One section on both sides: `x` in, the section's output back
    #[inline]
    fn section(&mut self, i: usize, x: [f64; 2]) -> [f64; 2] {
        let (a1, a2) = (self.a1, self.a2);
        let mut y = [0.0; 2];
        for ch in 0..2 {
            y[ch] = a2 * x[ch] + self.s1[i][ch];
            self.s1[i][ch] = a1 * (x[ch] - y[ch]) + self.s2[i][ch];
            self.s2[i][ch] = x[ch] - a2 * y[ch];
        }
        y
    }
}

impl Effect for Disperse {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        8
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let rate = f64::from(self.rate);
        let k = &self.knobs;
        let target = f64::from(k.get(0).clamp(0.0, MAX_FILTERS as f32).round());
        let (hz_to, q_to) = (f64::from(k.get(1).clamp(20.0, 20_000.0)), f64::from(k.get(2).clamp(0.01, 8.0)));
        let dc_to = if k.on(4) { 1.0 } else { 0.0 };
        let gain = k.ramp(3);
        let gain = Ramp {
            from: gain.from.clamp(-MAX_LOOP_GAIN, MAX_LOOP_GAIN),
            to: gain.to.clamp(-MAX_LOOP_GAIN, MAX_LOOP_GAIN),
        };
        let (count_glide, tune_glide, dc_glide) =
            (glide(COUNT_GLIDE, self.rate), glide(TUNE_GLIDE, self.rate), glide(DC_GLIDE, self.rate));
        let dc_c = 1.0 - (-std::f64::consts::TAU * DC_CORNER / rate).exp();
        let coupling_c = 1.0 - (-std::f64::consts::TAU * COUPLING_CORNER / rate).exp();
        let limit = NOMINAL * db(LOOP_HEADROOM);
        let hiss_level = HISS;

        self.input.process(frames, 1.0);
        for (f, frame) in frames.iter_mut().enumerate() {
            // The glides: the count, the corner and the Q (in the logarithm), the DC block's switch
            self.count += (target - self.count) * count_glide;
            if (target - self.count).abs() < 1e-3 {
                self.count = target;
            }
            if (hz_to / self.hz - 1.0).abs() > 1e-7 || (q_to / self.q - 1.0).abs() > 1e-7 {
                self.hz *= (hz_to / self.hz).powf(tune_glide);
                self.q *= (q_to / self.q).powf(tune_glide);
                if (hz_to / self.hz - 1.0).abs() < 1e-6 {
                    self.hz = hz_to;
                }
                if (q_to / self.q - 1.0).abs() < 1e-6 {
                    self.q = q_to;
                }
                (self.a1, self.a2) = coefficients(self.hz, self.q, rate);
            }
            self.dc_on += (dc_to - self.dc_on) * dc_glide;
            if (dc_to - self.dc_on).abs() < 1e-4 {
                self.dc_on = dc_to;
            }

            // The sections in use: those the output is read after, and one more while it is read between two taps
            let whole = (self.count.floor() as usize).min(MAX_FILTERS);
            let between = self.count - whole as f64;
            let used = whole + usize::from(between > 0.0 && whole < MAX_FILTERS);
            if used < self.run {
                for i in used..self.run {
                    self.s1[i] = [0.0; 2];
                    self.s2[i] = [0.0; 2];
                }
            }
            self.run = used;

            let g = f64::from(gain.at(f, n)) * self.count.min(1.0);
            let mut x = [
                f64::from(frame[0]) + self.feedback[0] + TINY,
                f64::from(frame[1]) + self.feedback[1] - TINY,
            ];
            for i in 0..whole {
                x = self.section(i, x);
            }
            if used > whole {
                let before = x;
                let after = self.section(whole, x);
                x = [before[0] + between * (after[0] - before[0]), before[1] + between * (after[1] - before[1])];
            }

            // The DC block, in the loop; the loop's coupling and limiter; the feedback for the next sample
            for ch in 0..2 {
                self.integrator[ch] += dc_c * (x[ch] - self.integrator[ch]);
                x[ch] -= self.dc_on * self.integrator[ch];
                self.coupling[ch] += coupling_c * (x[ch] - self.coupling[ch]);
                let coupled = (x[ch] - self.coupling[ch]) as f32;
                self.feedback[ch] = g * f64::from(Colour::OpAmp.shape(coupled / limit) * limit);
                frame[ch] = x[ch] as f32;
            }
        }
        self.output.process(frames, 1.0);
        self.hiss.add(frames, hiss_level);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.s1.fill([0.0; 2]);
        self.s2.fill([0.0; 2]);
        self.run = 0;
        self.feedback = [0.0; 2];
        self.coupling = [0.0; 2];
        self.integrator = [0.0; 2];
        self.input.reset();
        self.output.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.s1, &mut old.s1);
        std::mem::swap(&mut self.s2, &mut old.s2);
        self.run = old.run;
        self.count = old.count;
        self.hz = old.hz;
        self.q = old.q;
        self.a1 = old.a1;
        self.a2 = old.a2;
        self.feedback = old.feedback;
        self.coupling = old.coupling;
        self.integrator = old.integrator;
        self.dc_on = old.dc_on;
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x0d15_9e50u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Disperse::new(knobs, rate, seed))
    })
}
