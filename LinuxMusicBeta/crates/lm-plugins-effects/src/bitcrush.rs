//! Bitcrush: a sampler of the eighties's converters, with the rate and the depth of its sampling at the player's
//! hands (rack face: "NEXAR SR-12 Sample Degrader, 12 bit, variable rate", in the line of the first 12-bit
//! samplers).
//!
//! The unit is the whole signal path of such a box (docs/rack-sound.md), not the legacy algorithm with a coat of
//! paint; the legacy one held its input at a counter's ticks (the clock only as fine as a fifth of a sample), cut
//! the result with a short smoothing and no true anti-alias, and clipped after the rate came back down:
//! - an AC-coupled input (8 Hz) and the input gain into an op-amp stage that clips 18 dB over 0 VU, with the
//!   box's input hiss at -72 dBFS (half a step of the converter, so a quiet signal is dithered a little);
//! - the whole path runs at 8 times the engine's rate, so what the box does at its own clock is not folded by the
//!   engine's one;
//! - the anti-alias filter of the sampler: two poles at 0.45 of its clock, but never under 3 kHz (its filters do
//!   not follow the clock down: a slow clock lets the top of the signal fold, as the early machines did);
//! - the sample taken at the clock's own instants (read between the oversampled points, a cubic), with the input
//!   noise knob adding noise as large as the signal at 100 %; a 12-bit converter (rounding to 1/2048, clipping at
//!   full scale) and then the depth knob's coarser word, `levels` steps over the range (a fractional number of
//!   steps is honoured; the legacy one cut it down to a whole number);
//! - the held sample, as a real DAC holds it until the next clock, a trace of the clock itself leaking into the
//!   output (-82 dBFS), and the reconstruction filter, two poles at 0.45 of the clock but never under 4.5 kHz, a
//!   little peaked (Q 0.9): what is left of the images of the hold is heard on slow clocks, as grain and ringing;
//! - the output clip (the knob's level, hard, at the 8 times rate, so its harmonics fold nowhere), back to the
//!   engine's rate, an op-amp output stage clipping 20 dB over 0 VU, the output gain, and the box's floor at
//!   -90 dBFS.
//! With the rate switch off the converter runs at the engine's rate with an ideal reconstruction (the depth alone:
//! the 12 bits and the levels), and with the depth switch off only the 12 bits remain: the unit never stops being a
//! 12-bit box.
//!
//! The legacy plugin also reset its rate counters at every change of the rate, the stereo difference or the rate
//! switch (a click, a jump of the sampling phase); here the clock runs on and its speed glides (10 ms) to the knob.
//! The gains ramp over the piece in which they change, where the legacy ones jumped.
//!
//! State, version 1: parameters `inputGain` (-20..20 dB, 0), `inputNoise` (0..100 %, 0), `outputGain` (-20..20 dB,
//! 0), `outputClip` (-20..20 dB, 0), `sampleRate` (20..44 100 Hz, 44 100, stepped), `stereoDifference` (-50..50 %,
//! 0), `levels` (1..256, 256), `rateEnabled` and `depthEnabled` (switches, on).
//!
//! Measured (48 kHz, a sine at 0 VU = -18 dBFS, left side): gain at 1 kHz 0.0 dB at the defaults; the band, with the
//! 44.1 kHz clock, -0.4 dB at 10 kHz, -2.4 at 15 kHz, -5.0 at 18 kHz, -7.3 at 20 kHz; at 0 VU the 12-bit word and its
//! hiss leave -72.2 dBFS besides the tone (second and third harmonic 0.002 %), at the default 256 levels -59.7 dBFS
//! (the levels' own noise; 16 levels -35.9, 4 levels -21.9); pushed to the input stage's clip (+18 dB) the third
//! harmonic is 2.5 % and the second 0.0002 %; the floor with silence is -72.2 dBFS (-70.4 with the rate off) and, at
//! the default depth, the 256 levels swallow it and the box's own -90.0 dBFS is all there is; the clock's leak
//! (6 kHz clock) -86.5 dBFS; a 3 kHz tone at an 8 kHz clock has its hold image at 5 kHz only 7.1 dB under it, and a
//! 10 kHz tone folds to 2 kHz at -18.3 dB; at the default clock a 15 kHz tone leaves an image at 18.9 kHz -111 dB
//! under it (the legacy plugin: -21 dB, and the tone itself at -7.4 dB); a clipped 7 kHz tone has its folded
//! harmonics -63 dB under it (legacy: -30 dB); the legacy 12 dB gain jump clicked 0.138 on a 0.1 tone, now 0.011.
use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Stage, db};
use lm_dsp::math::SinTable;
use lm_dsp::noise::White;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "bitcrush";
const KEYS: [&str; 9] = [
    "inputGain",
    "inputNoise",
    "outputGain",
    "outputClip",
    "sampleRate",
    "stereoDifference",
    "levels",
    "rateEnabled",
    "depthEnabled",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bitcrush.name",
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
        NodeSchema::new("plugin:bitcrush", 1)
            .param(ParamSpec::new("inputGain", -20.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("inputNoise", 0.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new("outputGain", -20.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("outputClip", -20.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("sampleRate", 20.0, 44_100.0, 44_100.0).scale(Scale::Stepped).unit("Hz"))
            .param(ParamSpec::new("stereoDifference", -50.0, 50.0, 0.0).unit("%"))
            .param(ParamSpec::new("levels", 1.0, 256.0, 256.0))
            .param(ParamSpec::new("rateEnabled", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("depthEnabled", 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// The engine's rate is oversampled by this much around the converter
const OS: usize = 8;
/// The converter's word and the box's floors
const BITS_LEVELS: f32 = 2048.0;
const INPUT_HISS: f32 = -72.0;
const OUTPUT_HISS: f32 = -90.0;
/// The clock's leak into the output, dBFS peak
const WHINE: f32 = -82.0;
/// The filters' corners as a fraction of the clock, and the lowest they go
const CORNER: f32 = 0.45;
const AA_FLOOR: f32 = 3000.0;
const RECON_FLOOR: f32 = 4500.0;
/// How fast the clock glides to its knob
const GLIDE_MS: f32 = 10.0;

/// A two-pole low-pass (RBJ) in double precision (its corner is a few thousandths of the rate it runs at), whose
/// corner can move while it runs
#[derive(Clone, Copy, Debug)]
struct Lp {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
    corner: f32,
}

impl Lp {
    fn new(hz: f32, q: f64, rate: f64) -> Self {
        let mut lp = Self { b: [0.0; 3], a: [0.0; 2], z: [0.0; 2], corner: 0.0 };
        lp.tune(hz, q, rate);
        lp
    }

    fn tune(&mut self, hz: f32, q: f64, rate: f64) {
        self.corner = hz;
        let w = std::f64::consts::TAU * (f64::from(hz) / rate).clamp(1e-6, 0.45);
        let alpha = w.sin() / (2.0 * q);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.b = [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0];
        self.a = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y as f32
    }
}

/// Catmull-Rom between `p[1]` and `p[2]`, `t` from 0 to 1
#[inline]
fn between(p: &[f32; 4], t: f32) -> f32 {
    p[1] + 0.5
        * t
        * (p[2] - p[0] + t * (2.0 * p[0] - 5.0 * p[1] + 4.0 * p[2] - p[3] + t * (3.0 * (p[1] - p[2]) + p[3] - p[0])))
}

/// One side of the sampler: its clock's phase, the sample it holds, its filters and its converters
#[derive(Clone, Debug)]
struct Side {
    up: Upsampler<3>,
    down: Downsampler<3>,
    aa: Lp,
    recon: Lp,
    /// The last four values of the filtered input at the oversampled rate
    history: [f32; 4],
    phase: f32,
    held: f32,
}

impl Side {
    fn new(rate: f32) -> Self {
        let os = f64::from(rate) * OS as f64;
        Self {
            up: Upsampler::new(rate),
            down: Downsampler::new(rate),
            aa: Lp::new(rate * CORNER, std::f64::consts::FRAC_1_SQRT_2, os),
            recon: Lp::new(rate * CORNER, 0.9, os),
            history: [0.0; 4],
            phase: 0.0,
            held: 0.0,
        }
    }

    fn reset(&mut self) {
        self.up.reset();
        self.down.reset();
        self.aa.z = [0.0; 2];
        self.recon.z = [0.0; 2];
        self.history = [0.0; 4];
        self.phase = 0.0;
        self.held = 0.0;
    }
}

struct Crush {
    knobs: Knobs<9>,
    rate: f32,
    side: [Side; 2],
    band: Band,
    input: Stage,
    output: Stage,
    /// The clock now, Hz (it glides to the knob's)
    clock: f32,
    noise: White,
    hiss: Hiss,
}

impl Crush {
    fn new(knobs: Knobs<9>, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            rate,
            side: [Side::new(rate), Side::new(rate)],
            band: Band::new(8.0, rate * 0.5, rate),
            input: Stage::new(Colour::OpAmp, 18.0, rate),
            output: Stage::new(Colour::OpAmp, 20.0, rate),
            clock: knobs.get(4).min(rate),
            noise: White::new(seed),
            hiss: Hiss::new(seed ^ 0x9e37_79b9),
        }
    }

    /// The converters: the 12-bit word, then (depth on) the knob's coarser one
    #[inline]
    fn convert(v: f32, levels: f32, depth: bool) -> f32 {
        let word = (v * BITS_LEVELS).round().clamp(-BITS_LEVELS, BITS_LEVELS - 1.0) / BITS_LEVELS;
        if depth { (word * levels).round() / levels } else { word }
    }
}

impl Effect for Crush {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        15
    }

    // the sample rates apart on each side
    const MONO_REST: &'static [(usize, f32)] = &[(5, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let (gain_in, gain_out) = (k.ramp(0), k.ramp(2));
        let (gain_in, gain_out) = (
            Ramp { from: db(gain_in.from), to: db(gain_in.to) },
            Ramp { from: db(gain_out.from), to: db(gain_out.to) },
        );
        let proportional = k.get(1) * 0.01 / 1.732;
        let clip = db(k.get(3));
        let (on, depth) = (k.on(7), k.on(8));
        let target = if on { k.get(4).min(self.rate) } else { self.rate };
        let stereo = k.get(5) * 0.005;
        let levels = k.get(6).max(1.0);
        let n = frames.len();
        let os = f64::from(self.rate) * OS as f64;
        let glide = 1.0 - (-1.0 / (GLIDE_MS * 0.001 * self.rate)).exp();
        let hiss = db(INPUT_HISS);
        let whine = db(WHINE);
        let sines = SinTable::get();

        self.band.process(frames);
        for (f, frame) in frames.iter_mut().enumerate() {
            let g = gain_in.at(f, n);
            frame[0] *= g;
            frame[1] *= g;
        }
        self.input.process(frames, 1.0);

        for frame in frames.iter_mut() {
            self.clock += (target - self.clock) * glide;
            if (target - self.clock).abs() < target * 1e-4 {
                self.clock = target;
            }
            for ch in 0..2 {
                // the two sides' clocks apart by the stereo difference
                let clk = (self.clock * if ch == 0 { 1.0 - stereo } else { 1.0 + stereo }).clamp(1.0, self.rate);
                let side = &mut self.side[ch];
                let aa = (clk * CORNER).clamp(AA_FLOOR, self.rate * CORNER);
                if (aa - side.aa.corner).abs() > side.aa.corner * 2e-3 {
                    side.aa.tune(aa, std::f64::consts::FRAC_1_SQRT_2, os);
                    side.recon.tune((clk * CORNER).clamp(RECON_FLOOR, self.rate * CORNER), 0.9, os);
                }
                let step = clk / (self.rate * OS as f32);
                let mut v = frame[ch] + self.noise.next() * hiss;
                if !on {
                    // the converter at the engine's own rate
                    v += self.noise.next() * v.abs() * proportional;
                    v = Self::convert(v, levels, depth);
                }
                let mut buf = [0.0f32; 8];
                side.up.process(&mut buf, v);
                for x in &mut buf[..OS] {
                    let filtered = side.aa.run(*x);
                    let mut y = filtered;
                    if on {
                        side.history.rotate_left(1);
                        side.history[3] = filtered;
                        side.phase += step;
                        let mut level = side.held;
                        if side.phase >= 1.0 {
                            side.phase -= 1.0;
                            let past = side.phase / step;
                            let mut sample = between(&side.history, 1.0 - past);
                            sample += self.noise.next() * sample.abs() * proportional;
                            let new = Self::convert(sample, levels, depth);
                            // the hold's edge falls between two oversampled points: the point shows the average of
                            // the old and the new value over the interval, so the edge is where the clock put it
                            level = side.held + (new - side.held) * past;
                            side.held = new;
                        }
                        y = level + whine * sines.sin_turns(side.phase);
                    }
                    *x = side.recon.run(y).clamp(-clip, clip);
                }
                frame[ch] = side.down.process(&mut buf);
            }
        }

        self.output.process(frames, 1.0);
        for (f, frame) in frames.iter_mut().enumerate() {
            let g = gain_out.at(f, n);
            frame[0] *= g;
            frame[1] *= g;
        }
        self.hiss.add(frames, OUTPUT_HISS);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.side.iter_mut().for_each(Side::reset);
        self.band.reset();
        self.input.reset();
        self.output.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.side, &mut old.side);
        std::mem::swap(&mut self.band, &mut old.band);
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.noise, &mut old.noise);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.clock = old.clock;
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x5a3b_1200u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Crush::new(knobs, rate, seed))
    })
}
