//! Delay (F-FX-011: legacy `plugins/Delay`): a stereo delay line with feedback, its length swept by a sine LFO, and
//! an output gain.
//!
//! The unit (its rack face: "DDL-500 Digital Delay Line, 16 bit, 5000 ms", a digital delay of the eighties) is the
//! whole signal path of such a box (docs/rack-sound.md), not the legacy algorithm with a coat of paint:
//! - an op-amp input stage that clips 20 dB over 0 VU, as the box's input does when it is hit too hard;
//! - the converters on the way into the memory: 16 bits at a 40 kHz clock, so the delayed sound ends near 18 kHz
//!   and carries the word's own noise. The feedback goes through them again at every repeat: each echo is a little
//!   duller and a little noisier than the one before, and a feedback of 1 holds instead of growing without end
//!   (the converter's full scale is its ceiling);
//! - the memory read between its samples (a third-order interpolation). The legacy line read whole samples only,
//!   which stepped audibly when the LFO or the time knob moved: here the time glides, and a turn of the knob bends
//!   the pitch of what is in the memory, as changing the clock of a real delay does;
//! - the box's own floor, a hiss at -92 dBFS.
//!
//! State, version 1: parameters `delayTime` (0.01–5 s, 0.5), `feedback` (0–1, 0), `lfoTime` (the LFO's period,
//! 0.01–5 s, 2), `lfoAmount` (the sweep, 0–0.5 s, 0), `outGain` (−60–20 dB, 0). The window's live frame: the peak
//! of each side of the output since the last frame, two little-endian `f32` (the output meters).

use lm_base::Result;
use lm_dsp::character::{Colour, Converter, Hiss, Stage};
use lm_dsp::math::dbfs_to_amp;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "delay";
const KEYS: [&str; 5] = ["delayTime", "feedback", "lfoTime", "lfoAmount", "outGain"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.delay.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:delay", 1)
            .param(ParamSpec::new("delayTime", 0.01, 5.0, 0.5).scale(Scale::Log).unit("s"))
            .param(ParamSpec::new("feedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("lfoTime", 0.01, 5.0, 2.0).scale(Scale::Log).unit("s"))
            .param(ParamSpec::new("lfoAmount", 0.0, 0.5, 0.0).unit("s"))
            .param(ParamSpec::new("outGain", -60.0, 20.0, 0.0).unit("dB")),
    ]
}

/// The longest delay: the knob's 5 s and the sweep's 0.5 s, and a little room
const MEMORY_SECONDS: f32 = 5.6;
/// How fast the delay time follows its knob (a clock that glides to its new speed)
const GLIDE_MS: f32 = 60.0;
const HISS: f32 = -92.0;

struct Echo {
    knobs: Knobs<5>,
    rate: f32,
    memory: Vec<[f32; 2]>,
    write: usize,
    /// The delay now, in samples (it glides to the knob's)
    delay: f32,
    lfo_phase: f32,
    input: Stage,
    converter: Converter,
    hiss: Hiss,
    peaks: [f32; 2],
}

impl Echo {
    fn new(knobs: Knobs<5>, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            rate,
            memory: vec![[0.0; 2]; (MEMORY_SECONDS * rate) as usize + 8],
            write: 0,
            delay: knobs.get(0) * rate,
            lfo_phase: 0.0,
            input: Stage::new(Colour::OpAmp, 20.0, rate),
            converter: Converter::new(16, 40_000.0, rate, seed),
            hiss: Hiss::new(seed ^ 0x9e37_79b9),
            peaks: [0.0; 2],
        }
    }

    /// What was written `delay` samples ago, read between the memory's samples (Catmull-Rom)
    #[inline]
    fn read(&self, delay: f32) -> [f32; 2] {
        let n = self.memory.len();
        let whole = delay.floor();
        let t = delay - whole;
        let at = |back: usize| self.memory[(self.write + 2 * n - whole as usize - back) % n];
        // the four samples around the point: one newer, the two it lies between, one older
        let (a, b, c, d) = (at(0), at(1), at(2), at(3));
        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            let (p0, p1, p2, p3) = (a[ch], b[ch], c[ch], d[ch]);
            out[ch] = p1
                + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)));
        }
        out
    }
}

impl Effect for Echo {
    /// The unit's own delay on its dry sound (its stages and converters: the group delay of the low middle of the
    /// band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        6
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let (time, feedback, lfo_time, lfo_amount) = (k.get(0), k.get(1), k.get(2), k.get(3));
        let out_gain = dbfs_to_amp(k.get(4));
        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * self.rate)).exp();
        let lfo_step = std::f32::consts::TAU / (lfo_time.max(0.01) * self.rate);
        let longest = self.memory.len() as f32 - 6.0;
        let n = self.memory.len();
        for frame in frames.iter_mut() {
            self.delay += (time * self.rate - self.delay) * glide;
            self.lfo_phase = (self.lfo_phase + lfo_step) % std::f32::consts::TAU;
            let delay = (self.delay + lfo_amount * self.rate * self.lfo_phase.sin()).clamp(2.0, longest);
            let out = self.read(delay);
            // into the memory: the input and the repeat, through the input stage and the converters
            let mut into = [[frame[0] + out[0] * feedback, frame[1] + out[1] * feedback]];
            self.input.process(&mut into, 1.0);
            self.converter.process(&mut into);
            self.write = (self.write + 1) % n;
            self.memory[self.write] = into[0];
            *frame = [out[0] * out_gain, out[1] * out_gain];
        }
        self.hiss.add(frames, HISS);
        for frame in frames.iter() {
            self.peaks = [self.peaks[0].max(frame[0].abs()), self.peaks[1].max(frame[1].abs())];
        }
    }

    fn reset(&mut self) {
        self.memory.fill([0.0; 2]);
        self.input.reset();
        self.converter.reset();
        self.lfo_phase = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.memory.len() != self.memory.len() {
            return false;
        }
        std::mem::swap(&mut self.memory, &mut old.memory);
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.converter, &mut old.converter);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        (self.write, self.delay, self.lfo_phase) = (old.write, old.delay, old.lfo_phase);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.peaks);
        self.peaks = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0xdd15_0500u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Echo::new(knobs, rate, seed))
    })
}
