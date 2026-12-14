//! Stereo Enhancer (F-EFX: legacy `plugins/StereoEnhancer`): the right side delayed by the width, in frames, and
//! each side mixed with the other by the sine of half the width in degrees.
//!
//! The unit (its rack face: "WIDE, Stereo Enhancer Type SE-1", a small utility box) is built clean on purpose, with
//! op-amps (docs/rack-sound.md); its work is mostly in the defects of the algorithm. Its signal path:
//! - the input coupling: a 5 Hz high-pass on each side (a capacitor in front of each op-amp; 20 Hz is 0.3 dB down);
//! - the algorithm, rewritten: the right side is read from a delay line at `width` frames of 48 kHz (a time, so it
//!   is the same at any sample rate) with a four-point interpolation, the left side held back one sample so the two
//!   stay aligned at width 0 (where the box passes the signal as it came), and each side goes into the other with
//!   the sine of half the width: `L' = L + s R(delayed)`, `R' = R(delayed) - s L`. The width glides to its knob
//!   (15 ms), the delay and the mix together, so a moving knob is a smooth change of the image and no longer a step;
//! - an op-amp output stage clipping 20 dB over 0 VU (the sum of the two sides can reach twice an input, so the
//!   stage is oversampled), and the box's floor: hiss at -93 dBFS on each side.
//! Latency: 1 sample of the held-back side and about 3.5 of the stage's oversampling, reported as 4.
//!
//! Measured at 48 kHz: with the width at 0 the gain is 0.00 dB from 20 Hz to 20 kHz; gain -0.27 dB at 20 Hz (the
//! coupling) and -0.003 dB at 20 kHz; harmonics of a 0 VU tone under 2.5e-6 (the measure is the floor's); the
//! floor -93.0 dBFS; at +20 dB in, the stage's third harmonic only (2.5 %, the second 2.5e-7).
//!
//! The legacy algorithm's defects: it read the delay at `(current - width) as i32`, which rounds toward zero, so a
//! width that was not a whole number gave a delay of one frame more or less depending on where the write position
//! was in its 256-frame ring (a glitch at every wrap, 187 times a second); the delay was in frames at any rate (half
//! the time at 96 kHz); the delay was a whole number of frames, so a moving knob stepped; the mix coefficient
//! jumped with the knob (a click); no coupling, no stage, no floor.
//!
//! State, version 1: parameter `width` (0–180, 0).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Stage};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "stereoenhancer";
const KEYS: [&str; 1] = ["width"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.stereoenhancer.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![NodeSchema::new("plugin:stereoenhancer", 1).param(ParamSpec::new("width", 0.0, 180.0, 0.0))]
}

/// The box's floor, dBFS
const HISS: f32 = -93.0;
/// The width at which the box is at rest, and its end (frames of 48 kHz)
const MAX_WIDTH: f32 = 180.0;
/// The glide of the width to its knob, seconds
const GLIDE: f32 = 0.015;
/// The latency in samples: the held-back side and the stage's oversampling
const LATENCY: u32 = 4;

/// The algorithm: the delayed right side and the mix, with the width gliding
struct Widener {
    /// The right side's past, a ring of `ring.len()` (a power of two)
    ring: Vec<f32>,
    at: usize,
    /// The left side one sample ago
    held: f32,
    /// The width now (it glides to the knob) and the sine of half of it, in the mix
    width: f32,
    mix: f32,
    /// Frames of the rate per frame of 48 kHz, and the glide's coefficient
    scale: f32,
    glide: f32,
}

impl Widener {
    fn new(width: f32, rate: f32) -> Self {
        let scale = rate / 48_000.0;
        // (the longest delay, one more for the held-back side, and the interpolator's reach)
        let need = (MAX_WIDTH * scale).ceil() as usize + 6;
        let mut w = Self {
            ring: vec![0.0; need.next_power_of_two()],
            at: 0,
            held: 0.0,
            width,
            mix: 0.0,
            scale,
            glide: 1.0 - (-1.0 / (GLIDE * rate)).exp(),
        };
        w.mix = Self::mix_of(width);
        w
    }

    fn mix_of(width: f32) -> f32 {
        (width.to_radians() * 0.5).sin()
    }

    /// Forgets the sound; the width is at its knob
    fn reset(&mut self, target: f32) {
        self.ring.fill(0.0);
        self.at = 0;
        self.held = 0.0;
        self.width = target.clamp(0.0, MAX_WIDTH);
        self.mix = Self::mix_of(self.width);
    }

    fn process(&mut self, frames: &mut [[f32; 2]], target: f32) {
        let target = target.clamp(0.0, MAX_WIDTH);
        let mask = self.ring.len() - 1;
        for frame in frames.iter_mut() {
            if (target - self.width).abs() > 1e-3 {
                self.width += (target - self.width) * self.glide;
                self.mix = Self::mix_of(self.width);
            } else if self.width != target {
                self.width = target;
                self.mix = Self::mix_of(target);
            }
            self.at = (self.at + 1) & mask;
            self.ring[self.at] = frame[1];
            // the delay in samples, one over the width for the held-back left side, read between four taps
            let delay = 1.0 + self.width * self.scale;
            let k = delay as usize;
            let u = 1.0 + (delay - k as f32);
            let tap = |j: usize| self.ring[self.at.wrapping_sub(k - 1 + j) & mask];
            let c0 = -(u - 1.0) * (u - 2.0) * (u - 3.0) / 6.0;
            let c1 = u * (u - 2.0) * (u - 3.0) / 2.0;
            let c2 = -u * (u - 1.0) * (u - 3.0) / 2.0;
            let c3 = u * (u - 1.0) * (u - 2.0) / 6.0;
            let r = c0 * tap(0) + c1 * tap(1) + c2 * tap(2) + c3 * tap(3);
            let l = self.held;
            self.held = frame[0];
            *frame = [l + r * self.mix, r - l * self.mix];
        }
    }
}

struct Enhancer {
    knobs: Knobs<1>,
    band: Band,
    dsp: Widener,
    out: Stage,
    hiss: Hiss,
}

impl Enhancer {
    fn new(knobs: Knobs<1>, rate: f32, seed: u64) -> Self {
        let width = knobs.get(0).clamp(0.0, MAX_WIDTH);
        Self {
            knobs,
            band: Band::new(5.0, 40_000.0, rate),
            dsp: Widener::new(width, rate),
            out: Stage::new(Colour::OpAmp, 20.0, rate),
            hiss: Hiss::new(seed),
        }
    }
}

impl Effect for Enhancer {
    // no width: the signal as it came
    const MONO_REST: &'static [(usize, f32)] = &[(0, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.band.process(frames);
        self.dsp.process(frames, self.knobs.get(0));
        self.out.process(frames, 1.0);
        self.hiss.add(frames, HISS);
    }

    fn reset(&mut self) {
        self.band.reset();
        self.dsp.reset(self.knobs.get(0));
        self.out.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.band, &mut old.band);
        std::mem::swap(&mut self.dsp, &mut old.dsp);
        std::mem::swap(&mut self.out, &mut old.out);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        true
    }

    fn latency(&self) -> u32 {
        LATENCY
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x5e01_e4a3u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Enhancer::new(knobs, rate, seed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where an impulse on the right comes out, for a width, at a rate
    fn arrival(rate: f32, width: f32) -> usize {
        let mut w = Widener::new(width, rate);
        let mut frames = vec![[0.0f32; 2]; 1024];
        frames[10][1] = 1.0;
        w.process(&mut frames, width);
        let (at, _) = frames.iter().enumerate().max_by(|a, b| a.1[1].abs().total_cmp(&b.1[1].abs())).unwrap();
        at - 10
    }

    /// The delay is a time: 90 frames of 48 kHz are 91 samples (with the held-back one) at 48 kHz, 181 at 96 kHz,
    /// 84 at 44.1 kHz (83.7, the nearest sample)
    #[test]
    fn the_width_is_a_time_at_any_rate() {
        assert_eq!(arrival(48_000.0, 90.0), 91);
        assert_eq!(arrival(96_000.0, 90.0), 181);
        assert_eq!(arrival(44_100.0, 90.0), 84);
        assert_eq!(arrival(192_000.0, 180.0), 721);
    }
}
