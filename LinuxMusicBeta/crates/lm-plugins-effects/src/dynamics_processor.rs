//! Dynamics Processor (F-FX-014): a gain curve drawn over the input's level (its RMS, followed with an attack and a
//! release), linked between the sides or not. Rack face: "CALDER DSP-9", a digital dynamics processor of the nineties.
//!
//! The unit is the whole signal path of such a box (docs/rack-sound.md), clean on purpose, a studio processor of
//! twenty-bit converters, so its work is in the converters and in the detector:
//! - the analog front end: its hiss (-104 dBFS, ahead of the digital gain, so the input knob raises it) and the
//!   converter's DC servo (3 Hz: an offset or a drift is not a level to compress);
//! - the A/D converter: 20 bits with its dither, clipping at full scale (the box has no headroom past 0 dBFS);
//! - the input gain, and the detector: the mean square over a window that follows the attack time (1.5 to 20 ms: a
//!   short window on a low note ripples at twice its frequency and bends the sound, so the window grows with the
//!   attack the player chose), its root, then the attack and the release of the level;
//! - the curve read at that level, as the drawn line, and the gain it asks of the level, applied to the signal; the
//!   output gain; the D/A converter, 20 bits with its dither, clipping hard at full scale, and the output's hiss
//!   (-108 dBFS).
//! No stage oversamples, so the box adds no latency. A level above full scale (the input gain can raise it to five
//! times) is held where the curve ends, as the box does.
//!
//! What the legacy algorithm got wrong, and is fixed here:
//! - its RMS window was a fixed 1.45 ms and its running sum a single-precision one that the additions and the
//!   subtractions drift (a negative sum is a NaN, and a NaN in the sum stayed for good); the window is now in double
//!   precision, summed again at every lap, and a non-finite input sample is a zero;
//! - the 1.45 ms window made the gain ripple on bass: the 50 Hz tone through a square-root curve came out with 0.42 %
//!   third harmonic at the defaults and 2.2 % at 1 ms attack (see the tests for the unit's figures);
//! - the curve was not read under -100 dBFS (a gain of one there, the curve's own slope just above): the slope goes on
//!   under it;
//! - a knob's change was a step in the gain; the gains ramp over the piece in which they change.
//!
//! State, version 1: parameters `inputGain` and `outputGain` (0–5, 1), `attackTime` (1–500 ms, 10), `releaseTime`
//! (1–500 ms, 100); fields `stereoMode` (`maximum`, `average`, `unlinked`; `maximum`) and `curve` (the output level
//! for each input level, 200 points from 0 to 1; a straight line by default; another length is resampled). The
//! window's live frame: the level each side's gain was read at, last, two little-endian `f32` (to draw the point on
//! the curve).
//!
//! Measured (48 kHz, a sine at 0 VU = -18 dBFS, left side, the straight curve): gain -0.002 dB at 1 kHz and up to
//! 18 kHz, -0.045 at 30 Hz, -0.098 at 20 Hz (the servo); second and third harmonic 0.00003 % at 0 VU and also at
//! +15 dB; the rest besides the tone and the floor with silence -102.4 dBFS (-75.9 with both gains at 5); the
//! output peak at full scale 1.000007 (the output hiss comes after the D/A). A 37 Hz tone through a square-root
//! curve: 0.15 % third harmonic at the defaults (legacy 0.58 %), 0.05 % at 50 ms attack (legacy 0.24 %); a 100 Hz
//! sine's level read within 0.2 dB of its rms (a 50 Hz one in the legacy plugin came out 0.9 dB under). The legacy sum after a second of
//! 1 kHz sine and silence: NaN in every run of the probe at 0.1 and 0.5 peak.
use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::character::{Band, Converter, Hiss};
use lm_dsp::dynamics_processor::{CURVE_POINTS, StereoMode, default_curve};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldKind, FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, reals};
use crate::wave_shaper::curve;

pub const ID: &str = "dynamicsprocessor";
const KEYS: [&str; 4] = ["inputGain", "outputGain", "attackTime", "releaseTime"];

static MODE_KEYS: LazyLock<Box<[&'static str]>> = LazyLock::new(|| StereoMode::ALL.iter().map(|m| m.key()).collect());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dynamicsprocessor.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let line = Value::list(default_curve().iter().map(|v| Value::real(f64::from(*v)).unwrap_or(Value::NULL)));
    vec![
        NodeSchema::new("plugin:dynamicsprocessor", 1)
            .param(ParamSpec::new("inputGain", 0.0, 5.0, 1.0))
            .param(ParamSpec::new("outputGain", 0.0, 5.0, 1.0))
            .param(ParamSpec::new("attackTime", 1.0, 500.0, 10.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("releaseTime", 1.0, 500.0, 100.0).scale(Scale::Log).unit("ms"))
            .field(FieldSpec::choice("stereoMode", &MODE_KEYS, StereoMode::Maximum.key()))
            .field(
                FieldSpec::new("curve", FieldKind::List(Box::new(FieldKind::Real { min: 0.0, max: 1.0 })))
                    .default(line),
            ),
    ]
}

/// The converters' word, and the box's two hisses (dBFS RMS)
const BITS: u32 = 20;
const INPUT_HISS: f32 = -104.0;
const OUTPUT_HISS: f32 = -108.0;
/// The converter's DC servo, Hz
const SERVO_HZ: f32 = 3.0;
/// The level under which the follower rests (-100 dBFS), and the RMS window's limits, ms
const FLOOR: f64 = 0.00001;
const WINDOW_MIN_MS: f32 = 1.5;
const WINDOW_MAX_MS: f32 = 20.0;

/// A mean square over a window of `w` samples that can change while it runs, in double precision: the sum is made
/// again from the window at every lap of the ring, so nothing drifts and it never goes under zero
#[derive(Clone, Debug)]
struct Window {
    squares: Vec<f64>,
    head: usize,
    w: usize,
    sum: f64,
}

impl Window {
    fn new(max: usize) -> Self {
        Self { squares: vec![0.0; max.max(2) + 1], head: 0, w: 1, sum: 0.0 }
    }

    fn reset(&mut self) {
        self.squares.fill(0.0);
        self.head = 0;
        self.sum = 0.0;
    }

    fn resum(&mut self) {
        let n = self.squares.len();
        self.sum = (0..self.w).map(|k| self.squares[(self.head + n - k) % n]).sum();
    }

    /// The window's length in samples (what the ring holds, at most)
    fn set(&mut self, w: usize) {
        let w = w.clamp(1, self.squares.len() - 1);
        if w != self.w {
            self.w = w;
            self.resum();
        }
    }

    /// The root of the mean square over the last `w` samples, `x` the newest
    #[inline]
    fn rms(&mut self, x: f32) -> f64 {
        let n = self.squares.len();
        let x = f64::from(x);
        self.head = (self.head + 1) % n;
        self.squares[self.head] = x * x;
        if self.head == 0 {
            self.resum();
        } else {
            self.sum += x * x - self.squares[(self.head + n - self.w) % n];
        }
        (self.sum.max(0.0) / self.w as f64).sqrt()
    }
}

/// The curve's output level for an input level 0 to 1, as the drawn line (a straight line to the first point from
/// zero, and held at the last past full scale)
#[inline]
fn drawn(curve: &[f32; CURVE_POINTS], level: f64) -> f64 {
    let at = level * CURVE_POINTS as f64;
    let i = at as usize;
    if i < 1 {
        at * f64::from(curve[0])
    } else if i < CURVE_POINTS {
        let frac = at - i as f64;
        f64::from(curve[i - 1]) + (f64::from(curve[i]) - f64::from(curve[i - 1])) * frac
    } else {
        f64::from(curve[CURVE_POINTS - 1])
    }
}

struct Dynamics {
    knobs: Knobs<4>,
    mode: StereoMode,
    curve: [f32; CURVE_POINTS],
    rate: f32,
    window: [Window; 2],
    /// The followed level of each side
    level: [f64; 2],
    servo: Band,
    adc: Converter,
    dac: Converter,
    front: Hiss,
    back: Hiss,
}

impl Dynamics {
    fn new(knobs: Knobs<4>, mode: StereoMode, curve: [f32; CURVE_POINTS], rate: f32, seed: u64) -> Self {
        let ring = (rate * WINDOW_MAX_MS * 0.001).ceil() as usize + 1;
        Self {
            knobs,
            mode,
            curve,
            rate,
            window: [Window::new(ring), Window::new(ring)],
            level: [FLOOR; 2],
            servo: Band::new(SERVO_HZ, rate, rate),
            adc: Converter::new(BITS, rate, rate, seed),
            dac: Converter::new(BITS, rate, rate, seed ^ 0x5bd1_e995),
            front: Hiss::new(seed ^ 0x9e37_79b9),
            back: Hiss::new(seed ^ 0x85eb_ca6b),
        }
    }

    /// The one-pole coefficient of a time in ms
    fn coefficient(&self, ms: f32) -> f64 {
        (-1.0 / (f64::from(ms) * 0.001 * f64::from(self.rate))).exp()
    }
}

impl Effect for Dynamics {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let (gain_in, gain_out) = (k.ramp(0), k.ramp(1));
        let (attack, release) = (k.get(2).clamp(1.0, 500.0), k.get(3).clamp(1.0, 500.0));
        let (a, r) = (self.coefficient(attack), self.coefficient(release));
        let w = (attack.clamp(WINDOW_MIN_MS, WINDOW_MAX_MS) * 0.001 * self.rate).round() as usize;
        self.window.iter_mut().for_each(|x| x.set(w));
        let n = frames.len();

        // the front end and the A/D converter (a sample that is not a number is a zero)
        for frame in frames.iter_mut() {
            for v in frame.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        self.front.add(frames, INPUT_HISS);
        self.servo.process(frames);
        self.adc.process(frames);

        for (f, frame) in frames.iter_mut().enumerate() {
            let g = gain_in.at(f, n);
            let mut x = [frame[0] * g, frame[1] * g];
            for i in 0..2 {
                let t = self.window[i].rms(x[i]);
                let level = self.level[i];
                let c = if t > level { a } else { r };
                self.level[i] = (level * c + (1.0 - c) * t).max(FLOOR);
            }
            let read = match self.mode {
                StereoMode::Maximum => [self.level[0].max(self.level[1]); 2],
                StereoMode::Average => [(self.level[0] + self.level[1]) * 0.5; 2],
                StereoMode::Unlinked => self.level,
            };
            let go = gain_out.at(f, n);
            for i in 0..2 {
                let gain = drawn(&self.curve, read[i]) / read[i];
                x[i] = (f64::from(x[i]) * gain) as f32 * go;
            }
            *frame = x;
        }

        // the D/A converter and the output's hiss
        self.dac.process(frames);
        self.back.add(frames, OUTPUT_HISS);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.window.iter_mut().for_each(Window::reset);
        self.level = [FLOOR; 2];
        self.servo.reset();
        self.adc.reset();
        self.dac.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.window, &mut old.window);
        std::mem::swap(&mut self.level, &mut old.level);
        std::mem::swap(&mut self.servo, &mut old.servo);
        std::mem::swap(&mut self.adc, &mut old.adc);
        std::mem::swap(&mut self.dac, &mut old.dac);
        std::mem::swap(&mut self.front, &mut old.front);
        std::mem::swap(&mut self.back, &mut old.back);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.level[0] as f32, self.level[1] as f32]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("stereoMode", StereoMode::from_key)?;
    let points: [f32; CURVE_POINTS] = curve(&reals(state, "curve")?);
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x6d79_6e61u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Dynamics::new(knobs, mode, points, rate, seed))
    })
}
