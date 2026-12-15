//! The Boss DD-3 Digital Delay by its equations. The analog parts are equations of the circuit (`spice/dd3.cir`, the engine
//! runs it and ngspice too as the A/B): the input coupling and buffer, the input (anti-alias) low-pass filter and the output
//! (reconstruction) low-pass filter, each two unity-gain Sallen-Key stages (their exact transfer functions); the summing
//! stage of the feedback (its swing); the compander around the converter (an NE570 style 2:1 compressor before it and the
//! inverse expander after it, each with a rectifier's attack and release) and the converter itself: a 12-bit mid-tread
//! quantizer on a clock that the delay time sets (the memory has a fixed length per range, the clock is what the D.TIME
//! knob changes: so a turn of the knob bends the pitch, as in the pedal).
//!
//! What is not the pedal's measured behavior: its full schematic is not published where the brief could reach, so the
//! filters' values are design values of the topology (fourth order near 7 kHz before, near 6.4 kHz after the converter) and
//! the compander's time constants and reference level are the NE570 datasheet's nominal ones. The converter is an ideal
//! 12-bit quantizer (no dither, no differential nonlinearity: none was measured).
//!
//! Signal: dry 100 % always, plus E.LEVEL of the delayed signal; F.BACK feeds the delayed signal back to the input.
//! Levels: a sample of 1 is [`VOLTS_PER_UNIT`] volts at the input and at the output.

use crate::filters::Biquad;
use crate::oversampling::{Downsampler, Upsampler};

/// Volts of a sample of 1, at the input and the output
pub const VOLTS_PER_UNIT: f64 = 1.0;
/// The oversampling of the normal mode (the low-latency mode runs at twice the host's rate)
const OVERSAMPLING: usize = 4;
const OVERSAMPLING_LOW: usize = 2;

// The parts (`spice/dd3.cir`)
const C_IN: f64 = 1e-6;
const R_BIAS: f64 = 100e3;
/// (R, C1 feedback, C2 to ground) of the two input stages and the two output stages
const INPUT_STAGES: [(f64, f64, f64); 2] = [(10e3, 2.4e-9, 2.2e-9), (10e3, 5.6e-9, 0.91e-9)];
const OUTPUT_STAGES: [(f64, f64, f64); 2] = [(12e3, 2.2e-9, 2.0e-9), (12e3, 5.1e-9, 0.82e-9)];

/// What the summing stage swings about ground (V: the pedal's 9 V supply, +-3.5 V of headroom)
const SWING: f64 = 3.5;
/// The converter: bits, and the volts at full scale (peak)
const BITS: u32 = 12;
const FULL_SCALE: f64 = 2.0;
/// The compander: the level (rms volts) the compressor leaves as it is, the rectifier's time constants (s), and the floor
/// of its envelope (it limits the gain on silence to 20 dB)
const REFERENCE: f64 = 0.5;
/// What the compressor's envelope floor is in the expander's terms: the envelope of the compressed signal at the floor
const FLOOR_RMS: f64 = 0.05;
const ATTACK: f64 = 3e-3;
const RELEASE: f64 = 10e-3;
const ENV_FLOOR: f64 = 5e-3;
/// The memory per range (samples) and the delay ranges (ms): 12.5 to 50, 50 to 200 and 200 to 800
const MEMORY: [usize; 3] = [1024, 4096, 16384];
const RING: usize = 16384;
/// The loop gain with F.BACK at its end: the feedback pot's ratio (an assumption: the compander's transients, a burst's
/// overshoot, add about 0.8 dB a pass, so that a higher one grows; at this one the repeats hold, about level)
const FEEDBACK_MAX: f64 = 0.8;
/// How fast the clock follows the knob (s)
const CLOCK_SLEW: f64 = 0.03;

/// The pedal's knobs and the footswitch
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dd3Settings {
    /// E.LEVEL: the delayed signal's level in the mix, 0 to 1 (the dry signal is always whole)
    pub e_level: f64,
    /// F.BACK: how much of the delayed signal returns to the input, 0 to 1
    pub f_back: f64,
    /// D.TIME in milliseconds (12.5 to 800: the three ranges; the plugin offers 50 to 800)
    pub d_time: f64,
    /// The footswitch: the effect in, or the input as it is (crossfaded over a millisecond)
    pub engaged: bool,
}

impl Default for Dd3Settings {
    fn default() -> Self {
        Self { e_level: 0.5, f_back: 0.3, d_time: 300.0, engaged: true }
    }
}

/// The range of a delay time (ms): 0, 1 or 2
fn range_of(ms: f64) -> usize {
    if ms > 200.0 {
        2
    } else if ms > 50.0 {
        1
    } else {
        0
    }
}

/// The unity-gain Sallen-Key low-pass stage 1 / (1 + s C2 (R1 + R2) + s^2 R1 R2 C1 C2) as a biquad, the bilinear
/// transform warped to match at the stage's own corner
fn sallen_key(r: f64, c1: f64, c2: f64, rate: f64) -> Biquad {
    let d = [1.0, c2 * 2.0 * r, r * r * c1 * c2];
    let w0 = 1.0 / (r * (c1 * c2).sqrt());
    let k = w0 / crate::math::tan(w0 / (2.0 * rate));
    let a0 = d[0] + d[1] * k + d[2] * k * k;
    let a1 = 2.0 * d[0] - 2.0 * d[2] * k * k;
    let a2 = d[0] - d[1] * k + d[2] * k * k;
    Biquad { b0: 1.0 / a0, b1: 2.0 / a0, b2: 1.0 / a0, a1: a1 / a0, a2: a2 / a0 }
}

/// The input coupling's high-pass, s RC / (1 + s RC), as a biquad
fn coupling(rate: f64) -> Biquad {
    let t = C_IN * R_BIAS;
    let k = 2.0 * rate;
    let a0 = 1.0 + t * k;
    Biquad { b0: t * k / a0, b1: -t * k / a0, b2: 0.0, a1: (1.0 - t * k) / a0, a2: 0.0 }
}

#[derive(Clone, Copy, Debug, Default)]
struct State([f64; 2]);

impl State {
    #[inline]
    fn run(&mut self, b: &Biquad, x: f64) -> f64 {
        let y = b.b0 * x + self.0[0];
        self.0[0] = b.b1 * x - b.a1 * y + self.0[1];
        self.0[1] = b.b2 * x - b.a2 * y;
        y
    }
}

/// The pedal's linear analog parts alone: the input's coupling and anti-alias filter, and the output's reconstruction
/// filter, as the circuit of `spice/dd3.cir` (the A/B's subject)
#[derive(Debug)]
pub struct AnalogPath {
    hp: (Biquad, State),
    input: [(Biquad, State); 2],
    output: [(Biquad, State); 2],
}

impl AnalogPath {
    /// For a sample rate of @p rate (the path runs at the oversampled rate in the pedal)
    pub fn new(rate: f64) -> Self {
        let st = |p: (f64, f64, f64)| (sallen_key(p.0, p.1, p.2, rate), State::default());
        Self { hp: (coupling(rate), State::default()), input: INPUT_STAGES.map(st), output: OUTPUT_STAGES.map(st) }
    }

    /// The input side: the coupling, the buffer and the anti-alias filter (the circuit's `ain`)
    #[inline]
    pub fn input(&mut self, x: f64) -> f64 {
        let mut y = self.hp.1.run(&self.hp.0, x);
        for (b, s) in &mut self.input {
            y = s.run(b, y);
        }
        y
    }

    /// The output side: the reconstruction filter (the circuit's `dout`, after `ain` and the stages in between)
    #[inline]
    pub fn output(&mut self, x: f64) -> f64 {
        let mut y = x;
        for (b, s) in &mut self.output {
            y = s.run(b, y);
        }
        y
    }

    pub fn reset(&mut self) {
        self.hp.1 = State::default();
        for (_, s) in self.input.iter_mut().chain(self.output.iter_mut()) {
            *s = State::default();
        }
    }
}

/// A soft clip: x / (1 + |x / v|^n)^(1/n)
/// [`clip`] for n = 6 with one power instead of a power, a logarithm and an exponential (the low-latency mode's)
#[inline]
fn clip6(x: f64, v: f64) -> f64 {
    let u2 = (x / v) * (x / v);
    x * crate::math::pow(1.0 + u2 * u2 * u2, -1.0 / 6.0)
}

#[inline]
fn clip(x: f64, v: f64, n: f64) -> f64 {
    x * crate::math::exp(-crate::math::log(1.0 + crate::math::pow((x / v).abs(), n)) / n)
}

/// A rectifier's envelope (rms-calibrated for a sine), with attack and release
#[derive(Clone, Copy, Debug)]
struct Envelope {
    value: f64,
    attack: f64,
    release: f64,
}

impl Envelope {
    fn new(rate: f64) -> Self {
        Self { value: 0.0, attack: 1.0 - crate::math::exp(-1.0 / (ATTACK * rate)), release: 1.0 - crate::math::exp(-1.0 / (RELEASE * rate)) }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let target = x.abs() * 1.1107;
        let k = if target > self.value { self.attack } else { self.release };
        self.value += (target - self.value) * k;
        self.value
    }
}

/// A DD-3, one channel
#[derive(Debug)]
pub struct Dd3 {
    rate: f64,
    analog: AnalogPath,
    compress: Envelope,
    expand: Envelope,
    ring: Vec<i16>,
    write: usize,
    range: usize,
    /// The converter's clock (Hz), its target, and its phase
    clock: f64,
    target: f64,
    phase: f64,
    slew: f64,
    held: f64,
    feedback: f64,
    up: Upsampler<2>,
    down: Downsampler<2>,
    /// The low-latency mode's pair, one stage (2x)
    up_low: Upsampler<1>,
    down_low: Downsampler<1>,
    low_latency: bool,
    engaged: f32,
    step: f32,
    settings: Dd3Settings,
}

impl Dd3 {
    /// Prepared for @p sample_rate (it allocates: never on the audio thread)
    pub fn new(sample_rate: f64) -> Self {
        Self::with_low_latency(sample_rate, false)
    }

    /// The low-latency mode runs the unit at 2x instead of 4x: one half-band stage instead of two (a shorter delay), half
    /// the filters, the compander and the converter's solves, and a cheaper soft clip; the aliasing of the summing
    /// stage's clip and of the compander's gain is higher
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        let rate = sample_rate * if low_latency { OVERSAMPLING_LOW } else { OVERSAMPLING } as f64;
        let mut d = Self {
            rate,
            analog: AnalogPath::new(rate),
            compress: Envelope::new(rate),
            expand: Envelope::new(rate),
            ring: vec![0; RING],
            write: 0,
            range: 2,
            clock: 1.0,
            target: 1.0,
            phase: 0.0,
            slew: 1.0 - crate::math::exp(-1.0 / (CLOCK_SLEW * rate)),
            held: 0.0,
            feedback: 0.0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            up_low: Upsampler::new(sample_rate as f32),
            down_low: Downsampler::new(sample_rate as f32),
            low_latency,
            engaged: 1.0,
            step: (1.0 / (0.001 * sample_rate)) as f32,
            settings: Dd3Settings { e_level: -1.0, f_back: -1.0, d_time: -1.0, engaged: true },
        };
        d.set(&Dd3Settings::default());
        d.clock = d.target;
        d
    }

    /// The knobs (call at block rate)
    pub fn set(&mut self, s: &Dd3Settings) {
        if s.d_time != self.settings.d_time {
            let ms = s.d_time.clamp(12.5, 800.0);
            let range = range_of(ms);
            self.target = (MEMORY[range] as f64 / (ms * 1e-3)).min(0.95 * self.rate);
            if range != self.range {
                // (the range switch: another memory, the old one's content is gone)
                self.range = range;
                self.ring.iter_mut().for_each(|v| *v = 0);
                self.clock = self.target;
            }
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.analog.reset();
        self.compress.value = 0.0;
        self.expand.value = 0.0;
        self.ring.iter_mut().for_each(|v| *v = 0);
        self.write = 0;
        self.phase = 0.0;
        self.held = 0.0;
        self.feedback = 0.0;
        self.clock = self.target;
        self.up.reset();
        self.down.reset();
        self.up_low.reset();
        self.down_low.reset();
    }

    /// The converter: the volts to a 12-bit code and back
    #[inline]
    fn quantize(v: f64) -> i16 {
        let lsb = FULL_SCALE / f64::from(1u32 << (BITS - 1));
        let top = f64::from(1u32 << (BITS - 1));
        (v / lsb).round().clamp(-top, top - 1.0) as i16
    }

    /// One sample of the pedal at the oversampled rate: the input in volts, the delayed signal out in volts
    #[inline]
    fn wet(&mut self, x: f64) -> f64 {
        let drive = x + self.settings.f_back.clamp(0.0, 1.0) * FEEDBACK_MAX * self.feedback;
        let sum = if self.low_latency { clip6(drive, SWING) } else { clip(drive, SWING, 6.0) };
        let a = self.analog.input(sum);
        // the compressor: the gain from the envelope, half of it in dB
        let env = self.compress.run(a).max(ENV_FLOOR);
        let c = a * (REFERENCE / env).sqrt();
        // the converter's clock; the memory's length is what the range fixes
        self.clock += (self.target - self.clock) * self.slew;
        self.phase += self.clock / self.rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            let len = MEMORY[self.range];
            let w = self.write;
            // the oldest word is the one written `len` ticks ago: the read at the write's place in a ring of `len`
            let r = w % len;
            self.held = f64::from(self.ring[r]) * FULL_SCALE / f64::from(1u32 << (BITS - 1));
            self.ring[r] = Self::quantize(c);
            self.write = (w + 1) % len;
        }
        let d = self.analog.output(self.held);
        let env_e = self.expand.run(d);
        let y = d * env_e.max(FLOOR_RMS) / REFERENCE;
        self.feedback = y;
        y
    }

    /// One sample of the pedal, in place (a sample of 1 is [`VOLTS_PER_UNIT`] volts)
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let dry = *x;
        let target = if self.settings.engaged { 1.0 } else { 0.0 };
        self.engaged += (target - self.engaged).clamp(-self.step, self.step);
        let mut buffer = [0.0f32; 8];
        let os = if self.low_latency { OVERSAMPLING_LOW } else { OVERSAMPLING };
        if self.low_latency {
            self.up_low.process(&mut buffer, *x);
        } else {
            self.up.process(&mut buffer, *x);
        }
        for sample in buffer.iter_mut().take(os) {
            *sample = (self.wet(f64::from(*sample) * VOLTS_PER_UNIT) / VOLTS_PER_UNIT) as f32;
        }
        let wet = if self.low_latency { self.down_low.process(&mut buffer) } else { self.down.process(&mut buffer) };
        *x = dry + wet * self.settings.e_level.clamp(0.0, 1.0) as f32 * self.engaged;
    }
}
