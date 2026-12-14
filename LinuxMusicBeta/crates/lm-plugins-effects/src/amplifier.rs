//! Amplifier (F-EFX: legacy `plugins/Amplifier`): volume, panning, and a gain for each side.
//!
//! The unit (its rack face: "KESTREL Line Amplifier LA-60", a military line amplifier of the sixties) is the signal
//! path of such a box (docs/rack-sound.md), not four multiplications (figures measured at 48 kHz, controls at their
//! defaults unless said; the numbers are those of `tests/amplifier.rs`):
//! - an input transformer: its iron clips 18 dB over 0 VU with a third harmonic, and its flux (which goes with 1 /
//!   frequency) loads it four times more below 80 Hz, so the lows lead the distortion (third harmonic 1.6 % at 60 Hz and
//!   0 VU against 0.26 % at 1 kHz); its band is 40 Hz to 18 kHz;
//! - what the winding picks up and the first stage adds, there with or without signal: hum at 60 Hz (-80 dBFS peak, -85.1
//!   at the output) and hiss (-82 dBFS; -83.0 dBFS the whole floor, measured). It comes before the gain knobs, as the box's first stage is, so a side shut with its gain
//!   knob is silent and a side turned up is noisier;
//! - the balance and the side gains (the legacy law: panning turns the far side down, the near one stays), glided
//!   over 5 ms. The legacy form moved a knob over the piece (at most 32 frames, 0.7 ms) in which it changed, a gain
//!   step in an audio-rate ramp (1.8 times the tone's own kink, measured; the glide keeps within 1.1);
//! - the triode line stage, clipping 16 dB over 0 VU (at twice the rate, so its harmonics do not fold): second
//!   harmonic leading the third: 0.83 % and 0.26 % at 1 kHz and 0 VU, 2.5 % and 3.7 % at +12 dB, rising as the side
//!   gains drive it;
//! - the output level (the big knob, 0 to +6 dB), after the tube, as the output control of a line amplifier is: it
//!   changes the level and not the color;
//! - the output transformer: iron clipping 20 dB over 0 VU, with its flux, and a band of 45 Hz to 12 kHz. The
//!   whole path is wide but not hi-fi, a communication line: at 1 kHz -0.13 dB, at 100 Hz -1.7, 60 Hz -3.8, 40 Hz
//!   -6.8, 12 kHz -3.2, 16 kHz -11, 20 kHz -31. Its output holds under 1.6 at every control at its top and +20 dB in.
//!
//! State, version 1: parameters `volume` (0–200 %, 100), `panning` (−100–100, 0), `leftGain` and `rightGain`
//! (0–200 %, 100).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Hum, NOMINAL, Stage, db};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "amplifier";
const KEYS: [&str; 4] = ["volume", "panning", "leftGain", "rightGain"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.amplifier.name",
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
        NodeSchema::new("plugin:amplifier", 1)
            .param(ParamSpec::new("volume", 0.0, 200.0, 100.0).unit("%"))
            .param(ParamSpec::new("panning", -100.0, 100.0, 0.0))
            .param(ParamSpec::new("leftGain", 0.0, 200.0, 100.0).unit("%"))
            .param(ParamSpec::new("rightGain", 0.0, 200.0, 100.0).unit("%")),
    ]
}

/// What the winding picks up and the first stage adds, dBFS
const HISS: f32 = -82.0;
const HUM: f32 = -80.0;
/// How far over 0 VU each part clips, dB
const INPUT_IRON: f32 = 18.0;
const OUTPUT_IRON: f32 = 20.0;
const TUBE: f32 = 16.0;
/// How much more the lows load an iron than the mids (the flux goes with 1 / frequency), below `FLUX_HZ`
const FLUX: f32 = 4.0;
const FLUX_HZ: f32 = 80.0;
/// The glide of the gains, seconds
const GLIDE: f32 = 0.005;

/// An iron core: its curve at the rate of the engine (its harmonics are of the lows, which the flux loads, and the
/// band's low-pass is before it), with the lows raised on the way in and brought back after, as the flux does
#[derive(Clone, Debug)]
struct Iron {
    clip: f32,
    coeff: f32,
    flux_in: [f32; 2],
    flux_out: [f32; 2],
}

impl Iron {
    fn new(headroom_db: f32, rate: f32) -> Self {
        Self {
            clip: NOMINAL * db(headroom_db),
            coeff: 1.0 - (-std::f32::consts::TAU * FLUX_HZ / rate).exp(),
            flux_in: [0.0; 2],
            flux_out: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.flux_in = [0.0; 2];
        self.flux_out = [0.0; 2];
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let a = self.coeff;
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                self.flux_in[ch] += (frame[ch] - self.flux_in[ch]) * a;
                let raised = frame[ch] + (FLUX - 1.0) * self.flux_in[ch];
                let y = Colour::Transformer.shape(raised / self.clip) * self.clip;
                // the inverse of the raising (a one-pole split, so it is exact for a linear signal)
                let z = (y - (FLUX - 1.0) * (1.0 - a) * self.flux_out[ch]) / (1.0 + (FLUX - 1.0) * a);
                self.flux_out[ch] += (z - self.flux_out[ch]) * a;
                frame[ch] = z;
            }
        }
    }
}

/// A gain that glides to its target
#[derive(Clone, Copy, Debug)]
struct Glide {
    now: f32,
    coeff: f32,
}

impl Glide {
    fn new(target: f32, rate: f32) -> Self {
        Self { now: target, coeff: 1.0 - (-1.0 / (GLIDE * rate)).exp() }
    }

    #[inline]
    fn step(&mut self, target: f32) -> f32 {
        self.now += (target - self.now) * self.coeff;
        if (target - self.now).abs() < 1e-7 {
            self.now = target;
        }
        self.now
    }
}

struct Amplifier {
    knobs: Knobs<4>,
    band_in: Band,
    iron_in: Iron,
    hiss: Hiss,
    hum: Hum,
    sides: [Glide; 2],
    tube: Stage,
    level: Glide,
    iron_out: Iron,
    band_out: Band,
}

impl Amplifier {
    fn new(knobs: Knobs<4>, rate: f32, seed: u64) -> Self {
        let mut amp = Self {
            knobs,
            band_in: Band::new(40.0, 18_000.0, rate),
            iron_in: Iron::new(INPUT_IRON, rate),
            hiss: Hiss::new(seed),
            hum: Hum::new(60.0, rate),
            sides: [Glide::new(0.0, rate); 2],
            tube: Stage::new(Colour::Tube, TUBE, rate),
            level: Glide::new(0.0, rate),
            iron_out: Iron::new(OUTPUT_IRON, rate),
            band_out: Band::new(45.0, 12_000.0, rate),
        };
        amp.snap();
        amp
    }

    /// The gain of each side (the balance law of the legacy plugin: the far side goes down, the near one stays) and
    /// the output level, linear
    fn targets(&self) -> ([f32; 2], f32) {
        let k = &self.knobs;
        let pan = k.get(1) * 0.01;
        let left = k.get(2) * 0.01 * (1.0 - pan).min(1.0);
        let right = k.get(3) * 0.01 * (1.0 + pan).min(1.0);
        ([left, right], k.get(0) * 0.01)
    }

    /// The gains are where the knobs say, with no glide
    fn snap(&mut self) {
        let (sides, level) = self.targets();
        self.sides[0].now = sides[0];
        self.sides[1].now = sides[1];
        self.level.now = level;
    }
}

impl Effect for Amplifier {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        8
    }

    // the pan and the gain of each side
    const MONO_REST: &'static [(usize, f32)] = &[(1, 0.0), (2, 100.0), (3, 100.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let (sides, level) = self.targets();
        self.band_in.process(frames);
        self.iron_in.process(frames);
        self.hum.add(frames, HUM);
        self.hiss.add(frames, HISS);
        for frame in frames.iter_mut() {
            frame[0] *= self.sides[0].step(sides[0]);
            frame[1] *= self.sides[1].step(sides[1]);
        }
        self.tube.process(frames, 1.0);
        for frame in frames.iter_mut() {
            let g = self.level.step(level);
            frame[0] *= g;
            frame[1] *= g;
        }
        self.iron_out.process(frames);
        self.band_out.process(frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.band_in.reset();
        self.iron_in.reset();
        self.tube.reset();
        self.iron_out.reset();
        self.band_out.reset();
        // (a knob is not a sound: the gains stay where the knobs are)
        self.snap();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.band_in, &mut old.band_in);
        std::mem::swap(&mut self.iron_in, &mut old.iron_in);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.hum, &mut old.hum);
        std::mem::swap(&mut self.sides, &mut old.sides);
        std::mem::swap(&mut self.tube, &mut old.tube);
        std::mem::swap(&mut self.level, &mut old.level);
        std::mem::swap(&mut self.iron_out, &mut old.iron_out);
        std::mem::swap(&mut self.band_out, &mut old.band_out);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x0a39_11f1u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Amplifier::new(knobs, rate, seed))
    })
}
