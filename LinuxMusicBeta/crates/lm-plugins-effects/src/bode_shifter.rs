//! Bode frequency shifter (swh `bodeShifter` 1431 and the Doepfer-style `bodeShifterCV` 1432, grouped as the two modes
//! of one unit): a single-sideband frequency shifter whose sidebands come out as a down and an up shift, the up one
//! fed back to make a barberpole. Ported from the swh-plugins C sources (Steve Harris, `ladspa/bode_shifter_1431.c` and
//! `ladspa/bode_shifter_cv_1432.c`; the cubic table reader from `ladspa/ladspa-util.h`; the ranges and defaults from the
//! `.xml` descriptions). Copyright: GPL, as the source files state. The port is distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per side (each side of a pair is an algorithm of its own, as the original is mono):
//! - the Hilbert pair: a windowed ideal Hilbert transformer (the swh taps: `-w(n)/n` on the odd offsets n from -M to M,
//!   w the Hamming window of M+1 half-width, so the taps are the same numbers as the swh's 100 at M = 99). M is 99 at
//!   48 kHz and scales with the sample rate, so the band is the same in Hz at every rate (the swh's fixed 200 taps
//!   drop 0.8 dB at 96 kHz on a 440 Hz tone). The delayed input (M samples, the group delay) is its in-phase partner;
//! - the two modulators: a 1024-point sine table read with cubic interpolation at the phase, the cosine a quarter
//!   table on; the phase advances by the shift times 1024 / rate, wrapped at the table's length. Both are float, as the
//!   original (the phase and the table index are the same numbers);
//! - the sidebands: down = (in-phase x cos - quadrature x sin) / 2 and up = (in-phase x cos + quadrature x sin) / 2,
//!   so a steady sine comes out at half its level, one sideband only;
//! - the mix knob blends the two sideband outputs into the one output: -1 is the up shift, +1 the down shift, 0 their
//!   mean (the unshifted, delayed signal at half level). The CV mode's mix is the same knob;
//! - the feedback knob (0 to 1) sends the up sideband back to the input, so every pass shifts it again: the barberpole.
//!   The loop is closed at the input through the previous sample's up sideband (one sample of memory), and a pass
//!   halves the level (the sideband is half the signal), so the loop cannot grow at any setting.
//!
//! Modes (the `mode` field): `shifter` is the swh `bodeShifter`: the shift knob is the frequency shift in Hz (0 to 5000),
//! and the LFO (amount in Hz, rate in Hz) adds a sine to it, clamped to 0..10000 Hz. `cv` is the swh `bodeShifterCV`: the
//! shift knob is the base shift, and the sidechain input is the shift CV, read as the original does: a CV of 0 to 10
//! times 1000 Hz times the CV attenuation (0 to 1) added to the base; the CV is per side, from the key's channel of
//! its side. With no key routed, the CV is zero (an unplugged CV input, as in a hardware jack), so the shift is the
//! base. The LFO is added in both modes.
//!
//! Departures from the originals, each deliberate:
//! - the shift starts at zero and glides to its value over 256 samples (the original glides over its host's block: the
//!   renderer's 256 frames here, so the A/B holds; a fixed length makes the result the same at any block size). In
//!   both modes a changed shift glides over 256 samples; the CV mode starts at its value, as the original does;
//! - every continuous control (mix, feedback, LFO depth and rate, CV attenuation) ramps across the piece in which it
//!   changed (`Knobs::ramp`, the crate's rule), so a swept control makes no step; at constant settings the ramps are
//!   the constants of the original, so the A/B holds;
//! - a non-finite sample on the input, the CV or the feedback is taken as silence, so one bad sample cannot hold the
//!   loop or the oscillators at NaN until the next reset;
//! - the Hilbert scales with the sample rate (above); at 48 kHz it is the swh's design, bit for bit in its taps;
//! - the default shift is 100 Hz (the original's 0 Hz is a delayed copy at half level, not an effect), and the mix
//!   default is -1 (the up shift, which is the bodeShifter's voice); the CV default for the base is also 100 Hz;
//! - the original's two outputs (down and up) are not two outputs here: the framework gives an effect a key or extra
//!   outputs, not both, and this unit keeps its key for the CV mode. The mix knob picks the sideband;
//! - the latency is the Hilbert's group delay in samples (99 at 48 kHz, the original's report), in `latency()`;
//! - the LFO and the feedback are additions of the twist (not in the originals); their tests are measurements.
//!
//! The A/B (`tests/bode_shifter.rs`): the `shifter` mode against the swh `bodeShifter` at -100 dB or better, and the
//! `cv` mode against `bodeShifterCV` to -80 dB, with the level of every 256-frame block within 0.01 dB. The `cv`
//! residue is the phase accumulator's operation order under the originals' `-ffast-math` (the reference, rebuilt from
//! its source with those flags, is byte-identical to the shipped library): it grows slowly over a case with a moving
//! CV and is inaudible.
//!
//! State, version 1: parameters `shift` (0–5000 Hz, 100), `feedback` (0–1, 0), `lfoAmount` (0–1000 Hz, 0), `lfoRate`
//! (0.01–20 Hz, 0.5), `mix` (−1–1, −1), `cvAtten` (0–1, 1); field `mode` (`shifter`, `cv`; `shifter`).

use std::f64::consts::{PI, TAU};
use std::sync::LazyLock;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "bodeshifter";

/// The knobs, in the order of the schema's params
const SHIFT: usize = 0;
const FEEDBACK: usize = 1;
const LFO_AMOUNT: usize = 2;
const LFO_RATE: usize = 3;
const MIX: usize = 4;
const CV_ATTEN: usize = 5;
const KEYS: [&str; 6] = ["shift", "feedback", "lfoAmount", "lfoRate", "mix", "cvAtten"];

const MODE_KEYS: [&str; 2] = ["shifter", "cv"];

/// The swh table: 1024 points of a sine, with four guard points for the cubic reader
const SIN_T_SIZE: usize = 1024;
const SIN_LEN: usize = SIN_T_SIZE + 4;
/// The Hilbert's half-length at the reference rate (samples): the swh's taps are 99 on each side of the centre
const REFERENCE_HALF: f64 = 99.0;
const REFERENCE_RATE: f64 = 48_000.0;
/// The shift's glide from its old value to a new one, samples (the original's host block in the renderer)
const GLIDE: u32 = 256;
/// The ceiling of the shift, Hz (the original's clamp)
const MAX_SHIFT: f32 = 10_000.0;

/// The live frame: the peaks since the last frame of the input, the down sideband, the up sideband, the output and
/// the CV key (linear peaks)
const METERS: usize = 5;

static SINT: LazyLock<[f32; SIN_LEN]> = LazyLock::new(|| {
    let mut t = [0.0f32; SIN_LEN];
    for (i, v) in t.iter_mut().enumerate() {
        *v = ((2.0 * PI * i as f64 / SIN_T_SIZE as f64) as f32).sin();
    }
    t
});

/// The Hilbert's half-length at `rate` (samples): the reference's 99 scaled with the rate, odd so that the taps fall on
/// the even delays
fn hilbert_half(rate: u32) -> usize {
    let m = (REFERENCE_HALF * f64::from(rate) / REFERENCE_RATE).round() as usize;
    if m % 2 == 0 { m + 1 } else { m }
}

/// The Hilbert taps for the half-length `half`: tap `i` is at delay `2 i` and is `-w(n) / n` for the odd offset
/// `n = 2 i - half`, with `w` the Hamming window of `half + 1` half-width (at `half` = 99 these are the swh's taps)
fn hilbert_taps(half: usize) -> Box<[f32]> {
    (0..=half)
        .map(|i| {
            let n = 2.0 * i as f64 - half as f64;
            let w = 0.54 + 0.46 * (PI * n / (half as f64 + 1.0)).cos();
            (-w / n) as f32
        })
        .collect()
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bodeshifter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 4 * METERS }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let p = ParamSpec::new;
    vec![
        NodeSchema::new("plugin:bodeshifter", 1)
            .param(p(KEYS[SHIFT], 0.0, 5000.0, 100.0).unit("Hz"))
            .param(p(KEYS[FEEDBACK], 0.0, 1.0, 0.0))
            .param(p(KEYS[LFO_AMOUNT], 0.0, 1000.0, 0.0).unit("Hz"))
            .param(p(KEYS[LFO_RATE], 0.01, 20.0, 0.5).scale(Scale::Log).unit("Hz"))
            .param(p(KEYS[MIX], -1.0, 1.0, -1.0))
            .param(p(KEYS[CV_ATTEN], 0.0, 1.0, 1.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "shifter")),
    ]
}

/// Calf-style float clamp of the swh `f_clamp` (the same operations, in float)
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut x = x1 + a + b;
    x -= x2;
    x * 0.5
}

/// The swh `cube_interp`, in float, with the same operations in the same order
#[inline]
fn cube_interp(fr: f32, inm1: f32, inn: f32, inp1: f32, inp2: f32) -> f32 {
    inn + 0.5 * fr * (inp1 - inm1 + fr * (4.0 * inp1 + 2.0 * inm1 - 5.0 * inn - inp2 + fr * (3.0 * (inn - inp1) - inm1 + inp2)))
}

/// One side's algorithm: its delay line (a power of two in length) and its oscillator's phase (table points, float as
/// the original)
#[derive(Clone)]
struct Side {
    delay: Box<[f32]>,
    dptr: usize,
    phi: f32,
}

impl Side {
    fn new(len: usize) -> Side {
        Side { delay: vec![0.0; len].into_boxed_slice(), dptr: 0, phi: 0.0 }
    }

    /// The delay line and the phase to zero (no allocation)
    fn clear(&mut self) {
        self.delay.fill(0.0);
        self.dptr = 0;
        self.phi = 0.0;
    }

    /// One sample: the input goes in, the down and up sidebands come out; the phase moves by `step` table points
    #[inline]
    fn sample(&mut self, x: f32, step: f32, sint: &[f32; SIN_LEN], taps: &[f32], half: usize) -> (f32, f32) {
        let mask = self.delay.len() - 1;
        self.delay[self.dptr] = x;

        // the Hilbert FIR on the even delays
        let mut hilb = 0.0f32;
        for (i, c) in taps.iter().enumerate() {
            hilb += *c * self.delay[self.dptr.wrapping_sub(i * 2) & mask];
        }

        // the sine modulator: the table point and the fraction
        let int_p = self.phi.floor() as usize;
        let frac_p = self.phi - int_p as f32;
        let rm1 = hilb * 0.63661978_f32 * cube_interp(frac_p, sint[int_p], sint[int_p + 1], sint[int_p + 2], sint[int_p + 3]);

        // the cosine modulator (a quarter table on) and the delayed input
        let cos_p = (int_p + SIN_T_SIZE / 4) & (SIN_T_SIZE - 1);
        let rm2 = self.delay[self.dptr.wrapping_sub(half) & mask]
            * cube_interp(frac_p, sint[cos_p], sint[cos_p + 1], sint[cos_p + 2], sint[cos_p + 3]);

        let down = (rm2 - rm1) * 0.5;
        let up = (rm2 + rm1) * 0.5;

        self.dptr = (self.dptr + 1) & mask;
        self.phi += step;
        while self.phi > SIN_T_SIZE as f32 {
            self.phi -= SIN_T_SIZE as f32;
        }
        (down, up)
    }
}

/// The shift's glide: the value it moves from and to, its step per sample and the samples left of the glide
#[derive(Clone, Copy)]
struct Glide {
    value: f32,
    inc: f32,
    left: u32,
    target: f32,
}

impl Glide {
    /// From `value` to `target` over the glide's length
    fn to(value: f32, target: f32) -> Glide {
        if value == target {
            return Glide { value, inc: 0.0, left: 0, target };
        }
        Glide { value, inc: (target - value) / GLIDE as f32, left: GLIDE, target }
    }

    /// The value of this sample; the glide then moves on (the last sample of a glide lands on the target)
    #[inline]
    fn next(&mut self) -> f32 {
        let v = self.value;
        if self.left > 0 {
            self.value += self.inc;
            self.left -= 1;
            if self.left == 0 {
                self.value = self.target;
                self.inc = 0.0;
            }
        }
        v
    }
}

struct BodeShifter {
    knobs: Knobs<6>,
    cv: bool,
    rate: u32,
    /// The Hilbert's taps and half-length at this rate, and the latency they make (the half-length)
    taps: Box<[f32]>,
    half: usize,
    sides: [Side; 2],
    glide: Glide,
    /// The LFO's phase (turns) and its step per sample
    lfo_phase: f64,
    /// The up sideband of the last sample, per side (the feedback's memory)
    up_prev: [f32; 2],
    /// Peaks since the last live frame: in, down, up, out, key
    peaks: [f32; METERS],
}

impl BodeShifter {
    fn new(knobs: Knobs<6>, cv: bool, rate: u32) -> BodeShifter {
        let half = hilbert_half(rate);
        let len = (2 * half + 2).next_power_of_two();
        let target = knobs.get(SHIFT);
        BodeShifter {
            glide: if cv { Glide { value: target, inc: 0.0, left: 0, target } } else { Glide::to(0.0, target) },
            knobs,
            cv,
            rate,
            taps: hilbert_taps(half),
            half,
            sides: [Side::new(len), Side::new(len)],
            lfo_phase: 0.0,
            up_prev: [0.0; 2],
            peaks: [0.0; METERS],
        }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let fs = self.rate as f32;
        let k = &self.knobs;
        // the continuous controls ramp across the piece (the crate's rule: a swept control makes no step)
        let (fb, mix, lfo_amount, lfo_rate, atten) =
            (k.ramp(FEEDBACK), k.ramp(MIX), k.ramp(LFO_AMOUNT), k.ramp(LFO_RATE), k.ramp(CV_ATTEN));
        let n = frames.len();
        let inv_fs = 1.0 / fs;
        let freq_fix = SIN_T_SIZE as f32 / fs;
        let sint: &[f32; SIN_LEN] = &SINT;
        let taps: &[f32] = &self.taps;
        let half = self.half;

        for (i, frame) in frames.iter_mut().enumerate() {
            let fb = fb.at(i, n);
            let mixc = mix.at(i, n) * 0.5 + 0.5;
            let lfo_amount = lfo_amount.at(i, n);
            // the constants of the CV mode, as the original computes them (per sample, here, so they glide)
            let atten = f_clamp(atten.at(i, n), 0.0, 10.0);
            let freq_fix_cv = SIN_T_SIZE as f32 * 1000.0 * atten * inv_fs;
            // the base shift of this sample (it glides in both modes), and the LFO on it
            let base = self.glide.next();
            let shift = if lfo_amount != 0.0 {
                let lfo = (TAU * self.lfo_phase).sin() as f32;
                self.lfo_phase = (self.lfo_phase + f64::from(lfo_rate.at(i, n)) / f64::from(self.rate)).fract();
                f_clamp(base + lfo * lfo_amount, 0.0, MAX_SHIFT)
            } else {
                base
            };
            let base_ofs = SIN_T_SIZE as f32 * f_clamp(shift, 0.0, MAX_SHIFT) * inv_fs;

            for side in 0..2 {
                // a non-finite sample is silence: it must not stay in the loop or hold the oscillator's phase
                let x_in = if frame[side].is_finite() { frame[side] } else { 0.0 };
                let mut x = x_in;
                if fb != 0.0 {
                    x += fb * self.up_prev[side];
                }
                let cv = key.map_or(0.0, |kf| kf[i][side]);
                let cv = if cv.is_finite() { cv } else { 0.0 };
                let step = if self.cv { cv.clamp(0.0, 10.0) * freq_fix_cv + base_ofs } else { shift * freq_fix };
                let (down, up) = self.sides[side].sample(x, step, sint, taps, half);
                self.up_prev[side] = up;
                let out = (down - up) * mixc + up;
                frame[side] = out;
                self.peaks[0] = self.peaks[0].max(x_in.abs());
                self.peaks[1] = self.peaks[1].max(down.abs());
                self.peaks[2] = self.peaks[2].max(up.abs());
                self.peaks[3] = self.peaks[3].max(out.abs());
                self.peaks[4] = self.peaks[4].max(cv.abs());
            }
        }
        self.knobs.settle();
    }
}

impl Effect for BodeShifter {
    const SIDECHAIN: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        if index == SHIFT {
            // the glide starts where the shift is now, toward the new value (in both modes)
            let from = self.glide.value;
            self.glide = Glide::to(from, self.knobs.target(SHIFT));
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.run(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        self.run(frames, key);
    }

    /// Forgets the sound: the delay lines and the phases go to zero, the shift glides up again from zero, as a new one
    fn reset(&mut self) {
        for s in &mut self.sides {
            s.clear();
        }
        self.up_prev = [0.0; 2];
        self.lfo_phase = 0.0;
        self.glide = if self.cv {
            Glide { value: self.knobs.get(SHIFT), inc: 0.0, left: 0, target: self.knobs.get(SHIFT) }
        } else {
            Glide::to(0.0, self.knobs.get(SHIFT))
        };
        self.peaks = [0.0; METERS];
    }

    /// The oscillators, the delay lines and the glide go on where they were, with the new settings
    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        // (a swap, not a copy: adopt runs while the piece plays, and must not allocate)
        self.knobs.adopt(&old.knobs);
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.up_prev = old.up_prev;
        self.lfo_phase = old.lfo_phase;
        self.peaks = old.peaks;
        let target = self.knobs.get(SHIFT);
        self.glide = if old.cv == self.cv {
            Glide { target, ..old.glide }
        } else {
            Glide { value: target, inc: 0.0, left: 0, target }
        };
        true
    }

    fn latency(&self) -> u32 {
        self.half as u32
    }

    /// The peaks since the last frame, then they start again
    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.peaks);
        self.peaks = [0.0; METERS];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let cv = StateView::new(state).choice("mode", |key| match key {
        "shifter" => Some(false),
        "cv" => Some(true),
        _ => None,
    })?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(BodeShifter::new(knobs, cv, rate)))
}
