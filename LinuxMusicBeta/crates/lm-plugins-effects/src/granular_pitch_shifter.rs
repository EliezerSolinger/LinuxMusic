//! Granular Pitch Shifter (F-FX-018: legacy `plugins/GranularPitchShifter`, Lost Robot's): grains read from a ring of
//! the input at another speed, with spray, jitter, twitch, stereo spread, shape and fade, feedback, density and glide.
//!
//! The unit (its rack face: "KORTEX PH-90 Granular Harmonizer, 16 bit digital", a harmonizer of the nineties) is the
//! whole signal path of such a box (docs/rack-sound.md), not the legacy algorithm with a coat of paint:
//! - an op-amp input stage that clips 20 dB over 0 VU, as the box's input does when it is hit too hard;
//! - the prefilter, which the legacy plugin made a two-pole low-pass (12 dB an octave): what the pitch pushes past
//!   Nyquist folded back at only -7.4 dB (a 15 kHz tone up an octave, against a 5 kHz one). It is now a sixth-order
//!   Butterworth (three state-variable sections, which stay stable while the corner follows the pitch) at 0.8 of
//!   the Nyquist frequency the pitch leaves (never above 0.85 of it);
//! - the memory: the input and the regeneration are summed, held under full scale by a soft ceiling (an op-amp
//!   curve, linear up to 0.7 of it) and go through the converters, 16 bits at a 44.1 kHz clock, so the ring holds a
//!   sound that ends near 19 kHz with the word's own noise. The regeneration goes through them again at each turn:
//!   every repeat is a little duller and noisier, and a feedback of 1 holds at full scale instead of growing
//!   (the legacy ceiling stood 24 dB over full scale: a feedback of 1 on a loud input reached a peak of 228, and
//!   811 with 16 grains at once);
//! - the grains read the memory between its samples (Hermite), each with its crossfade window; a fade shorter than
//!   half a millisecond at each edge is held to that (the knob's smallest values made the grain's edge a step: a
//!   click at every grain, which no box leaves in);
//! - an op-amp output stage clipping 20 dB over 0 VU and the box's floor, a hiss at -92 dBFS.
//! There is no hum (the box is digital). The unit is the wet signal only; dry and wet are the host's.
//!
//! State, version 1: parameters `pitch` (semitones, −48–48, 1), `grainSize` (2–1000 Hz, 10), `spray` (0–40 s,
//! 0.005), `jitter` (0–2, 0), `twitch` (0–1, 0), `pitchStereoSpread` (−24–24 semitones, 0), `sprayStereo` (0–1, 0),
//! `shape` (1–2, 2), `fadeLength` (0.001–1, 1), `feedback` (0–1, 0), `minimumAllowedLatency` (0–1 s, 0.01),
//! `prefilter` (a switch, on), `density` (1–16, 1), `glide` (0–1 s, 0.01); field `ringBufferLength` (`5s`,
//! `10s-size`, `40s-size-pitch`, `40s-size-spray-jitter`, `120s-all`; `5s`). The legacy knobs changed their ranges
//! with the ring's length; here the parameters span the widest, and each is held to the range its ring allows (the
//! legacy knob's range in that mode): grain size from 4 Hz in the 5 s ring, pitch to 24 semitones but in the 40 s
//! (pitch) and 120 s rings, spray to 0.5 s and jitter to 1 but in the 40 s (spray) and 120 s rings.
//!
//! A different ring is a new processor that cannot take the old one's sound (the ring's length changes): the old one
//! plays on in a tail node (U32), as the legacy emptied its ring.
//!
//! Measured (48 kHz, a sine at 0 VU, left side): gain +0.98 dB at the defaults (the legacy +0.95: the equal-power
//! crossfade of overlapping grains), 0.00 dB with equal-gain steady grains; at 0 VU the second and third harmonic
//! are under 0.0002 %, pushed 18 dB over 0 VU the third is 2.6 % and at +20 dB 9.3 % (the second nowhere); the floor
//! with silence is -91.2 dBFS; flat within 0.4 dB to 18 kHz, -15 dB at 20 kHz, -72.6 at 22 kHz; a 15 kHz tone up
//! an octave folds at -36 dB under a 5 kHz one (legacy -7.4), a 16 kHz tone up a fifth at -23 dB (legacy -4.2); a
//! feedback of 1 at +20 dB peaks at 1.22 (one grain) and 1.26 (sixteen), the legacy 228 and 811; the second
//! difference's crest at the smallest fade is 2.8 (legacy 14.7).

use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::character::{Colour, Converter, Hiss, Stage};
use lm_dsp::math::{exp2, expf, f32c, hermite, tanf};
use lm_dsp::oscillator::NoiseRng;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "granularpitchshifter";
const KEYS: [&str; 14] = [
    "pitch",
    "grainSize",
    "spray",
    "jitter",
    "twitch",
    "pitchStereoSpread",
    "sprayStereo",
    "shape",
    "fadeLength",
    "feedback",
    "minimumAllowedLatency",
    "prefilter",
    "density",
    "glide",
];
pub const RANGE_KEYS: [&str; 5] = ["5s", "10s-size", "40s-size-pitch", "40s-size-spray-jitter", "120s-all"];
static RANGES: LazyLock<Box<[&'static str]>> = LazyLock::new(|| RANGE_KEYS.into());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.granularpitchshifter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints { no_adopt: &["ringBufferLength"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:granularpitchshifter", 1)
            .param(ParamSpec::new("pitch", -48.0, 48.0, 1.0).unit("st"))
            .param(ParamSpec::new("grainSize", 2.0, 1000.0, 10.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("spray", 0.0, 40.0, 0.005).unit("s"))
            .param(ParamSpec::new("jitter", 0.0, 2.0, 0.0))
            .param(ParamSpec::new("twitch", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("pitchStereoSpread", -24.0, 24.0, 0.0).unit("st"))
            .param(ParamSpec::new("sprayStereo", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("shape", 1.0, 2.0, 2.0))
            .param(ParamSpec::new("fadeLength", 0.001, 1.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new("feedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("minimumAllowedLatency", 0.0, 1.0, 0.01).unit("s"))
            .param(ParamSpec::new("prefilter", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("density", 1.0, 16.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new("glide", 0.0, 1.0, 0.01).unit("s"))
            .field(FieldSpec::choice("ringBufferLength", &RANGES, RANGE_KEYS[0])),
    ]
}

/// The legacy knobs' ranges in ring @p range: (lowest grain size, highest pitch, highest spray, highest jitter)
fn limits(range: usize) -> (f32, f32, f32, f32) {
    match range {
        0 => (4.0, 24.0, 0.5, 1.0),
        1 => (2.0, 24.0, 0.5, 1.0),
        2 => (2.0, 48.0, 0.5, 1.0),
        3 => (2.0, 24.0, 20.0, 2.0),
        _ => (2.0, 48.0, 40.0, 2.0),
    }
}

/// The ring's length for each range, s
const RANGE_SECONDS: [f32; 5] = [5.0, 10.0, 40.0, 40.0, 120.0];
/// Octaves: a gliding pitch this near its target is set to it
const GLIDE_SNAG_RADIUS: f64 = 0.001;
/// Frames a grain keeps behind the writing
const SAFETY_LATENCY: i32 = 3;
const DC_REMOVAL_HZ: f32 = 7.0;
/// The most grains alive at once, and the room kept for them: a new grain past it is not started, so the list never
/// allocates on the audio thread and the work per sample has a ceiling, whatever the knobs. Inside their ranges at
/// most 2 x density (16) = 32 are alive, 64 at the shortest random waits (twitch 1 halves a wait): never reached
const GRAIN_ROOM: usize = 128;

/// The prefilter's corner, of the Nyquist frequency the pitch leaves, and its highest, of the Nyquist frequency
const PREFILTER_CORNER: f32 = 0.8;
const PREFILTER_TOP: f32 = 0.85;
/// The 1/Q of the three sections of a sixth-order Butterworth
const PREFILTER_K: [f32; 3] = [1.931_851_6, std::f32::consts::SQRT_2, 0.517_638_1];
/// The converters' word and clock
const BITS: u32 = 16;
const CLOCK: f32 = 44_100.0;
/// Where the memory's soft ceiling stands (full scale), and the amplifiers' headroom over 0 VU, dB
const CEILING: f32 = 1.0;
const HEADROOM: f32 = 20.0;
/// The box's floor, dBFS
const HISS: f32 = -92.0;
/// The shortest crossfade of a grain at each edge, s
const MIN_FADE: f32 = 0.0005;

/// One two-pole low-pass section (state variable, trapezoidal), whose corner may move while it runs
#[derive(Clone, Copy, Debug, Default)]
struct Section {
    v0z: f32,
    v1: f32,
    v2: f32,
    g1: f32,
    g2: f32,
    g3: f32,
    g4: f32,
}

impl Section {
    fn clear(&mut self) {
        self.v0z = 0.0;
        self.v1 = 0.0;
        self.v2 = 0.0;
    }

    fn set(&mut self, sample_rate: f32, cutoff: f32, k: f32) {
        let g = tanf(f32c::PI * cutoff / sample_rate);
        let ginv = g / (1.0 + g * (g + k));
        self.g1 = ginv;
        self.g2 = 2.0 * (g + k) * ginv;
        self.g3 = g * ginv;
        self.g4 = 2.0 * ginv;
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let v1z = self.v1;
        let v3 = input + self.v0z - 2.0 * self.v2;
        self.v1 += self.g1 * v3 - self.g2 * v1z;
        self.v2 += self.g3 * v3 + self.g4 * v1z;
        self.v0z = input;
        self.v2
    }
}

/// The prefilter of one side: the three sections of a sixth-order Butterworth
#[derive(Clone, Copy, Debug, Default)]
struct Prefilter([Section; 3]);

impl Prefilter {
    fn clear(&mut self) {
        self.0.iter_mut().for_each(Section::clear);
    }

    fn set(&mut self, sample_rate: f32, cutoff: f32) {
        for (section, k) in self.0.iter_mut().zip(PREFILTER_K) {
            section.set(sample_rate, cutoff, k);
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        self.0.iter_mut().fold(input, |x, section| section.process(x))
    }
}

#[derive(Clone, Copy, Debug)]
struct Grain {
    read: [f64; 2],
    phase_speed: [f64; 2],
    speed: [f64; 2],
    phase: f64,
}

/// The knobs of the grain engine, as the plugin holds them
struct Settings {
    pitch: Ramp,
    pitch_spread: Ramp,
    size: f32,
    spray: f32,
    jitter: f32,
    twitch: f32,
    spray_spread: f32,
    shape: f32,
    fade_length: f32,
    feedback: f32,
    min_latency: f32,
    prefilter: bool,
    density: f32,
    glide: f32,
}

/// The grain engine and the memory's converters: everything between the input stage and the output stage
struct Engine {
    sample_rate: f32,
    nyquist: f32,
    ring: Vec<[f32; 2]>,
    write: i32,
    grains: Vec<Grain>,
    prefilter: [Prefilter; 2],
    converter: Converter,
    speed: [f64; 2],
    true_pitch: [f64; 2],
    dc: [f32; 2],
    dc_coeff: f32,
    next_wait: f32,
    since_last: i32,
    old_glide: f64,
    glide_coef: f64,
    update_pitches: bool,
    rng: NoiseRng,
}

impl Engine {
    fn new(sample_rate: f32, range: usize, pitch: f32, pitch_spread: f32, seed: u64) -> Self {
        let length = (sample_rate * RANGE_SECONDS[range.min(RANGE_SECONDS.len() - 1)]) as usize;
        let pitch = f64::from(pitch) * (1.0 / 12.0);
        let spread = f64::from(pitch_spread) * (1.0 / 24.0);
        let true_pitch = [pitch - spread, pitch + spread];
        Self {
            sample_rate,
            nyquist: sample_rate / 2.0,
            ring: vec![[0.0; 2]; length],
            write: 0,
            grains: Vec::with_capacity(GRAIN_ROOM),
            prefilter: [Prefilter::default(); 2],
            converter: Converter::new(BITS, CLOCK, sample_rate, seed ^ 0x5eed_c0de),
            speed: true_pitch.map(exp2),
            true_pitch,
            dc: [0.0; 2],
            dc_coeff: expf(-2.0 * f32c::PI * DC_REMOVAL_HZ / sample_rate),
            next_wait: 1.0,
            since_last: 999_999_999,
            old_glide: -1.0,
            glide_coef: 0.0,
            update_pitches: true,
            rng: NoiseRng::new(seed),
        }
    }

    fn reset(&mut self) {
        self.ring.fill([0.0; 2]);
        self.write = 0;
        self.grains.clear();
        self.since_last = 999_999_999;
        self.next_wait = 1.0;
        self.prefilter.iter_mut().for_each(Prefilter::clear);
        self.converter.reset();
        self.dc = [0.0; 2];
        self.update_pitches = true;
    }

    fn ring_sample(&self, index: f64, ch: usize) -> f32 {
        let floor = index as usize;
        let fraction = index - floor as f64;
        let len = self.ring.len();
        let v0 = if floor == 0 { self.ring[len - 1][ch] } else { self.ring[floor - 1][ch] };
        let v1 = self.ring[floor][ch];
        let (v2, v3) = if floor >= len - 2 {
            (self.ring[(floor + 1) % len][ch], self.ring[(floor + 2) % len][ch])
        } else {
            (self.ring[floor + 1][ch], self.ring[floor + 2][ch])
        };
        hermite(v0, v1, v2, v3, fraction as f32)
    }

    /// `frames` in (the input stage's output), the grains out
    fn process(&mut self, frames: &mut [[f32; 2]], s: &Settings) {
        let sr = self.sample_rate;
        let ring_len = self.ring.len() as i32;
        let min_latency = (s.min_latency * sr) as i32;
        let density_inv_root = (1.0 / s.density).sqrt();
        if f64::from(s.glide) != self.old_glide {
            self.old_glide = f64::from(s.glide);
            self.glide_coef = if s.glide > 0.0 { f64::from(expf(-1.0 / (s.glide * sr))) } else { 0.0 };
        }
        // Between equal gain (1) and equal power (2)
        let shape_k = -6.002_660_8 + s.shape * (6.877_351_2 - 1.583_810_4 * s.shape);
        let size_samples = ((sr / s.size) as i32).max(1);
        // A fade of at least MIN_FADE at each edge (of a grain of this size)
        let fade_length = 1.0 / s.fade_length.max((MIN_FADE * sr * 2.0 / size_samples as f32).min(1.0));
        let wait_mult = size_samples as f32 / (s.density * 2.0);
        let n = frames.len();

        for (f, frame) in frames.iter_mut().enumerate() {
            let pitch = f64::from(s.pitch.at(f, n)) * (1.0 / 12.0);
            let spread = f64::from(s.pitch_spread.at(f, n)) * (1.0 / 24.0);
            for i in 0..2 {
                let target = pitch + spread * if i == 1 { 1.0 } else { -1.0 };
                if target == self.true_pitch[i] {
                    continue;
                }
                self.update_pitches = true;
                self.true_pitch[i] = self.glide_coef * self.true_pitch[i] + (1.0 - self.glide_coef) * target;
                if (target - self.true_pitch[i]).abs() < GLIDE_SNAG_RADIUS {
                    self.true_pitch[i] = target;
                }
            }
            if self.update_pitches {
                self.update_pitches = false;
                let speed = self.true_pitch.map(exp2);
                let ratio = [speed[0] / self.speed[0], speed[1] / self.speed[1]];
                for grain in &mut self.grains {
                    for j in 0..2 {
                        grain.speed[j] *= ratio[j];
                        // Faster than the writing: the grain must end before it reaches it
                        if grain.speed[j] > 1.0 {
                            let mut distance = f64::from(self.write) - grain.read[j] - f64::from(SAFETY_LATENCY);
                            if distance <= 0.0 {
                                distance += f64::from(ring_len);
                            }
                            let required = ((grain.speed[j] - 1.0) / distance) * (1.0 - grain.phase);
                            grain.phase_speed[j] = grain.phase_speed[j].max(required);
                        }
                    }
                }
                self.speed = speed;
                // What the pitch would push above Nyquist, low-passed away
                for ch in 0..2 {
                    let cutoff = self.nyquist * (PREFILTER_CORNER / speed[ch] as f32).min(PREFILTER_TOP);
                    self.prefilter[ch].set(sr, cutoff);
                }
            }

            let mut out = [0.0f32; 2];
            let mut filtered = *frame;

            // A new grain, when it is time
            self.since_last += 1;
            if self.since_last as f32 >= self.next_wait * wait_mult {
                self.since_last = 0;
                let rand = self.rng.unit() * 2.0 - 1.0;
                self.next_wait = exp2(rand * f64::from(s.twitch)) as f32;
                let grain_speed = 1.0 / exp2(rand * f64::from(s.jitter));
                let mut spray = [0.0f64; 2];
                if s.spray > 0.0 {
                    let range = f64::from(s.spray * sr);
                    spray[0] = self.rng.unit() * range;
                    let other = self.rng.unit() * range;
                    spray[1] = spray[0] + (other - spray[0]) * f64::from(s.spray_spread);
                }
                let farthest =
                    (f64::from(size_samples) * (self.speed[0].max(self.speed[1]) * grain_speed - 1.0)).max(0.0);
                let latency = ((farthest + f64::from(SAFETY_LATENCY)) as i32).max(min_latency);
                let read: [f64; 2] = core::array::from_fn(|i| {
                    // Never further back than the ring holds
                    let point =
                        (f64::from(self.write - latency) - spray[i]).max(f64::from(self.write - (ring_len - 1)));
                    let mut at = point as i32;
                    if at < 0 {
                        at += ring_len;
                    }
                    f64::from(at)
                });
                let phase_inc = 1.0 / f64::from(size_samples);
                if self.grains.len() < GRAIN_ROOM {
                    self.grains.push(Grain {
                        read,
                        phase_speed: [phase_inc; 2],
                        speed: [grain_speed * self.speed[0], grain_speed * self.speed[1]],
                        phase: 0.0,
                    });
                }
            }

            let mut i = 0;
            while i < self.grains.len() {
                let grain = &mut self.grains[i];
                grain.phase += grain.phase_speed[0].max(grain.phase_speed[1]);
                if grain.phase >= 1.0 {
                    // Done: the last one takes its place (and is run now)
                    self.grains.swap_remove(i);
                    continue;
                }
                for ch in 0..2 {
                    grain.read[ch] += grain.speed[ch];
                    if grain.read[ch] >= f64::from(ring_len) {
                        grain.read[ch] -= f64::from(ring_len);
                    }
                }
                let fade = ((-(-2.0 * grain.phase as f32 + 1.0).abs() + 0.5) * fade_length + 0.5).clamp(0.0, 1.0);
                // Signalsmith's cheap energy crossfade
                let a = fade * (1.0 - fade);
                let b = a * (1.0 + shape_k * a);
                let c = b + fade;
                let window = c * c;
                let read = grain.read;
                out[0] += self.ring_sample(read[0], 0) * window;
                out[1] += self.ring_sample(read[1], 1) * window;
                i += 1;
            }

            // Uncorrelated grains add in power
            for ch in 0..2 {
                out[ch] *= density_inv_root;
                // A one-pole high-pass, so that the feedback carries no DC
                self.dc[ch] = (1.0 - self.dc_coeff) * out[ch] + self.dc_coeff * self.dc[ch];
                out[ch] -= self.dc[ch];
            }

            self.write += 1;
            if self.write >= ring_len {
                self.write = 0;
            }
            if s.prefilter {
                for ch in 0..2 {
                    filtered[ch] = self.prefilter[ch].process(filtered[ch]);
                }
            }
            // Into the memory: the input and the regeneration, under the ceiling, through the converters
            let mut into = [[0.0f32; 2]; 1];
            for ch in 0..2 {
                into[0][ch] = ceiling(filtered[ch] + out[ch] * s.feedback);
            }
            self.converter.process(&mut into);
            self.ring[self.write as usize] = into[0];
            *frame = out;
        }
    }
}

/// The memory's soft ceiling: untouched up to 0.7 of full scale, an op-amp's knee above it, never past it
#[inline]
fn ceiling(x: f32) -> f32 {
    Colour::OpAmp.shape(x / CEILING) * CEILING
}

struct Granular {
    knobs: Knobs<14>,
    range: usize,
    input: Stage,
    engine: Engine,
    output: Stage,
    hiss: Hiss,
}

impl Effect for Granular {
    // the pitch and the spray apart on each side
    const MONO_REST: &'static [(usize, f32)] = &[(5, 0.0), (6, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let (min_size, max_pitch, max_spray, max_jitter) = limits(self.range);
        let mut pitch = k.ramp(0);
        pitch.from = pitch.from.min(max_pitch);
        pitch.to = pitch.to.min(max_pitch);
        let s = Settings {
            pitch,
            pitch_spread: k.ramp(5),
            size: k.get(1).max(min_size),
            spray: k.get(2).min(max_spray),
            jitter: k.get(3).min(max_jitter),
            twitch: k.get(4),
            spray_spread: k.get(6),
            shape: k.get(7),
            fade_length: k.get(8),
            feedback: k.get(9),
            min_latency: k.get(10),
            prefilter: k.on(11),
            density: k.get(12),
            glide: k.get(13),
        };
        self.input.process(frames, 1.0);
        self.engine.process(frames, &s);
        self.output.process(frames, 1.0);
        self.hiss.add(frames, HISS);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.input.reset();
        self.output.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.range != self.range {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let range = StateView::new(state).choice("ringBufferLength", |key| RANGE_KEYS.iter().position(|k| *k == key))?;
    let rate = cx.spec.sample_rate as f32;
    let (_, max_pitch, ..) = limits(range);
    let (pitch, spread) = (knobs.get(0).min(max_pitch), knobs.get(5));
    let mut seed = 0u64;
    EffectProcessor::build(cx, || {
        let engine = Engine::new(rate, range, pitch, spread, seed);
        let hiss = Hiss::new(seed ^ 0x9e37_79b9);
        seed += 1;
        Ok(Granular {
            knobs,
            range,
            input: Stage::new(Colour::OpAmp, HEADROOM, rate),
            engine,
            output: Stage::new(Colour::OpAmp, HEADROOM, rate),
            hiss,
        })
    })
}
