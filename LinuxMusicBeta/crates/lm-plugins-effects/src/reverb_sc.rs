//! ReverbSC (F-FX-024: legacy `plugins/ReverbSC`): Csound's `reverbsc` (eight delay lines whose lengths wander, in a
//! feedback network), a DC blocker on each side, input and output gains.
//!
//! The unit (its rack face: "DR-80 Digital Reverb, 8 line feedback network", a digital reverb of the eighties) is
//! the whole signal path of such a box (docs/rack-sound.md), with the network written here instead of called from
//! `lm-dsp`:
//! - an op-amp input stage that clips 20 dB over 0 VU, then the A/D converter: 16 bits at a 32 kHz clock (four
//!   poles under 14.4 kHz, triangular dither);
//! - the eight lines of the network (Costello's lengths and wander, a lossless Householder junction, the tone
//!   low-pass in each line's loop), each line's memory a 16-bit word that is truncated toward zero when written, as
//!   a fixed-point machine does: every trip round the loop costs the tail up to one step, so the tail loses its
//!   top first, turns grainy and dies in steps, and a size of 1 does not ring for ever (the word's full scale is
//!   its ceiling too). The memory is read between its samples (four-point Lagrange) at a position that glides;
//! - a DC blocker of 15 Hz on each side (the legacy one stood at 77 Hz and took the low end of every tail), the D/A
//!   converter (the same 16 bits and 32 kHz), the output gain, an op-amp output stage (20 dB headroom) and the
//!   box's own floor.
//!
//! The legacy algorithm stepped when the size knob moved: the feedback changed at once, a step in a ringing tail
//! (7 times the largest sample jump of the tail itself, measured). Here the four knobs glide (30 ms).
//!
//! Measured at 48 kHz, defaults: a 440 Hz tone at 0 VU comes out at -19.8 dBFS (legacy -19.75); the floor is
//! -91.3 dBFS (the words' dither and the hiss); the band ends under 16 kHz (14 kHz is 13 dB under 1 kHz, 18 kHz
//! 52 dB); the tail rings about 3 s at the default size and is 16 dB darker at 6 kHz than at 1 kHz after a second.
//!
//! State, version 1: parameters `inputGain` (−60–15 dB, 0), `size` (0–1, 0.89), `color` (100–15 000 Hz, 10 000),
//! `outputGain` (−60–15 dB, 0).

use lm_base::Result;
use lm_dsp::character::{Colour, Converter, Hiss, Stage};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "reverbsc";
const KEYS: [&str; 4] = ["inputGain", "size", "color", "outputGain"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.reverbsc.name",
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
        NodeSchema::new("plugin:reverbsc", 1)
            .param(ParamSpec::new("inputGain", -60.0, 15.0, 0.0).unit("dB"))
            .param(ParamSpec::new("size", 0.0, 1.0, 0.89))
            .param(ParamSpec::new("color", 100.0, 15_000.0, 10_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("outputGain", -60.0, 15.0, 0.0).unit("dB")),
    ]
}

/// For each line: its time (s: the lengths of Csound's 44.1 kHz network), the random variation of its time (s), the
/// variation's frequency (1/s) and its random seed (0 - 32767)
const LINES: [[f32; 4]; 8] = [
    [2473.0 / 44_100.0, 0.0010, 3.100, 1966.0],
    [2767.0 / 44_100.0, 0.0011, 3.500, 29491.0],
    [3217.0 / 44_100.0, 0.0017, 1.110, 22937.0],
    [3557.0 / 44_100.0, 0.0006, 3.973, 9830.0],
    [3907.0 / 44_100.0, 0.0010, 2.341, 20643.0],
    [4127.0 / 44_100.0, 0.0011, 1.897, 22937.0],
    [2143.0 / 44_100.0, 0.0017, 0.891, 29491.0],
    [1933.0 / 44_100.0, 0.0006, 3.221, 14417.0],
];
/// The network's output scale, as the legacy one (the level at the defaults is its)
const OUTPUT: f32 = 0.35;
/// The junction's scale: 2/8, which makes the matrix orthogonal (lossless)
const JUNCTION: f32 = 0.25;
/// The word of the memories: 16 bits
const WORD: f32 = 32_768.0;
const CLOCK: f32 = 32_000.0;
const GLIDE_MS: f32 = 30.0;
const HISS: f32 = -92.0;
/// The DC blocker's corner
const DC_HZ: f32 = 15.0;

/// One line of the network: a memory, a read point that wanders, the tone low-pass of its loop
#[derive(Clone, Debug)]
struct Line {
    buf: Vec<f32>,
    write: usize,
    /// The delay now (samples) and its step a sample along the present wander segment
    delay: f64,
    slope: f64,
    left: u32,
    seed: u32,
    state: f32,
}

impl Line {
    fn new(n: usize, rate: f32) -> Self {
        let longest = (LINES[n][0] + LINES[n][1]) * rate;
        let mut line = Self {
            buf: vec![0.0; longest as usize + 8],
            write: 0,
            delay: 0.0,
            slope: 0.0,
            left: 0,
            seed: 0,
            state: 0.0,
        };
        line.reset(n, rate);
        line
    }

    fn reset(&mut self, n: usize, rate: f32) {
        self.buf.fill(0.0);
        self.write = 0;
        self.state = 0.0;
        self.seed = LINES[n][3] as u32;
        self.delay = f64::from((LINES[n][0] + Self::random(self.seed) * LINES[n][1]) * rate);
        self.left = 0;
        self.segment(n, rate);
    }

    /// The seed as -1 to 1
    fn random(seed: u32) -> f32 {
        f32::from(seed as u16 as i16) / 32_768.0
    }

    /// The next wander segment: a new random time, reached by a straight glide
    fn segment(&mut self, n: usize, rate: f32) {
        self.seed = (self.seed.wrapping_mul(15_625).wrapping_add(1)) & 0xFFFF;
        self.left = ((rate / LINES[n][2]) + 0.5) as u32;
        let target = f64::from((LINES[n][0] + Self::random(self.seed) * LINES[n][1]) * rate);
        self.slope = (target - self.delay) / f64::from(self.left);
    }

    /// The memory `delay` samples back, read between its samples (Catmull-Rom)
    #[inline]
    fn read(&self) -> f32 {
        let n = self.buf.len();
        let whole = self.delay.floor();
        let t = (self.delay - whole) as f32;
        let at = |back: usize| self.buf[(self.write + 2 * n - whole as usize - back) % n];
        let (p0, p1, p2, p3) = (at(0), at(1), at(2), at(3));
        // 4-point Lagrange between p1 and p2
        let (a, b, c, d) = (
            -t * (t - 1.0) * (t - 2.0) / 6.0,
            (t + 1.0) * (t - 1.0) * (t - 2.0) / 2.0,
            -(t + 1.0) * t * (t - 2.0) / 2.0,
            (t + 1.0) * t * (t - 1.0) / 6.0,
        );
        a * p0 + b * p1 + c * p2 + d * p3
    }
}

/// The word a memory holds: truncated toward zero to 16 bits, and held at full scale
#[inline]
fn word(x: f32) -> f32 {
    ((x * WORD).trunc() / WORD).clamp(-1.0, 1.0)
}

/// The tone low-pass's coefficient for a corner of `hz` (the one-pole whose gain is 1 at DC)
fn damping(hz: f32, rate: f32) -> f32 {
    let d = 2.0 - (std::f64::consts::TAU * f64::from(hz) / f64::from(rate)).cos();
    (d - (d * d - 1.0).max(0.0).sqrt()) as f32
}

fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

struct Reverb {
    knobs: Knobs<4>,
    rate: f32,
    lines: Vec<Line>,
    /// Smoothed: the two gains, the feedback and the tone coefficient
    in_gain: f32,
    out_gain: f32,
    feedback: f32,
    damp: f32,
    dc: [[f32; 2]; 2],
    dc_pole: f32,
    input: Stage,
    output: Stage,
    adc: Converter,
    dac: Converter,
    hiss: Hiss,
}

impl Reverb {
    fn new(knobs: Knobs<4>, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            rate,
            lines: (0..8).map(|n| Line::new(n, rate)).collect(),
            in_gain: gain(knobs.get(0)),
            out_gain: gain(knobs.get(3)),
            feedback: knobs.get(1),
            damp: damping(knobs.get(2), rate),
            dc: [[0.0; 2]; 2],
            dc_pole: (-std::f32::consts::TAU * DC_HZ / rate).exp(),
            input: Stage::new(Colour::OpAmp, 20.0, rate),
            output: Stage::new(Colour::OpAmp, 20.0, rate),
            adc: Converter::new(16, CLOCK, rate, seed),
            dac: Converter::new(16, CLOCK, rate, seed ^ 0x5bd1_e995),
            hiss: Hiss::new(seed ^ 0x9e37_79b9),
        }
    }

    /// One frame through the network
    #[inline]
    fn tank(&mut self, input: [f32; 2], feedback: f32, damp: f32) -> [f32; 2] {
        let mut junction = 0.0f32;
        for line in &self.lines {
            junction += line.state;
        }
        junction *= JUNCTION;
        let mut out = [0.0f32; 2];
        for (n, line) in self.lines.iter_mut().enumerate() {
            let side = n & 1;
            line.buf[line.write] = word(input[side] + junction - line.state);
            line.write += 1;
            if line.write >= line.buf.len() {
                line.write = 0;
            }
            // the write point moved one on, the read point follows its wander
            let mut v = line.read() * feedback;
            v = (line.state - v) * damp + v;
            if v.abs() < 1e-18 {
                v = 0.0;
            }
            line.state = v;
            out[side] += v;
            line.delay += line.slope;
            line.left -= 1;
            if line.left == 0 {
                line.segment(n, self.rate);
            }
        }
        [out[0] * OUTPUT, out[1] * OUTPUT]
    }
}

impl Effect for Reverb {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * self.rate)).exp();
        let (in_target, out_target) = (gain(k.get(0)), gain(k.get(3)));
        let (fb_target, damp_target) = (k.get(1).clamp(0.0, 1.0), damping(k.get(2), self.rate));
        for frame in frames.iter_mut() {
            self.in_gain += (in_target - self.in_gain) * glide;
            frame[0] *= self.in_gain;
            frame[1] *= self.in_gain;
        }
        self.input.process(frames, 1.0);
        self.adc.process(frames);
        for frame in frames.iter_mut() {
            self.feedback += (fb_target - self.feedback) * glide;
            self.damp += (damp_target - self.damp) * glide;
            let wet = self.tank(*frame, self.feedback, self.damp);
            for ch in 0..2 {
                let y = wet[ch] - self.dc[ch][0] + self.dc_pole * self.dc[ch][1];
                self.dc[ch] = [wet[ch], y];
                frame[ch] = y;
            }
        }
        self.dac.process(frames);
        for frame in frames.iter_mut() {
            self.out_gain += (out_target - self.out_gain) * glide;
            frame[0] *= self.out_gain;
            frame[1] *= self.out_gain;
        }
        self.output.process(frames, 1.0);
        self.hiss.add(frames, HISS);
    }

    fn reset(&mut self) {
        for (n, line) in self.lines.iter_mut().enumerate() {
            line.reset(n, self.rate);
        }
        self.dc = [[0.0; 2]; 2];
        self.input.reset();
        self.output.reset();
        self.adc.reset();
        self.dac.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.lines.iter().zip(&self.lines).any(|(a, b)| a.buf.len() != b.buf.len()) {
            return false;
        }
        std::mem::swap(&mut self.lines, &mut old.lines);
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.adc, &mut old.adc);
        std::mem::swap(&mut self.dac, &mut old.dac);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.dc = old.dc;
        (self.in_gain, self.out_gain, self.feedback, self.damp) = (old.in_gain, old.out_gain, old.feedback, old.damp);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x5eb0_0080u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Reverb::new(knobs, rate, seed))
    })
}
