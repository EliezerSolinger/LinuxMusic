//! Stereo Matrix (F-EFX: legacy `plugins/StereoMatrix`): each output side as a mix of both inputs.
//!
//! The unit (its rack face: "Telemark Type SM-4", a broadcast line matrix of a TV station's audio chain) around that
//! sum and difference (docs/rack-sound.md): the sums are made in iron, so each side goes through
//! - an input transformer: the band from 20 Hz (one pole) to 22 kHz (two poles), its core clipping 20 dB over 0 VU
//!   (third harmonic, a soft shoulder);
//! - the matrix: four gains of -1 to 1, which glide (a one-pole of 5 ms on each) where the old code stepped, so a
//!   knob turned during the sound makes no click;
//! - an output transformer of the same band, clipping 18 dB over 0 VU: two in-phase sides summed (both gains at 1
//!   into one output) put 6 dB more into it than one side does, so the sums are where the iron is heard;
//! - the floor of a passive iron box with a line amplifier behind it: hiss at -90 dBFS, each side its own.
//!
//! State, version 1: parameters `leftToLeft` (−1–1, 1), `leftToRight` (−1–1, 0), `rightToLeft` (−1–1, 0),
//! `rightToRight` (−1–1, 1).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Stage};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "stereomatrix";
const KEYS: [&str; 4] = ["leftToLeft", "leftToRight", "rightToLeft", "rightToRight"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.stereomatrix.name",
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
        NodeSchema::new("plugin:stereomatrix", 1)
            .param(ParamSpec::new("leftToLeft", -1.0, 1.0, 1.0))
            .param(ParamSpec::new("leftToRight", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("rightToLeft", -1.0, 1.0, 0.0))
            .param(ParamSpec::new("rightToRight", -1.0, 1.0, 1.0)),
    ]
}

/// The hiss of the box, dBFS
const HISS: f32 = -90.0;
/// How fast a gain follows its knob, in seconds
const GLIDE: f32 = 0.005;

struct StereoMatrix {
    knobs: Knobs<4>,
    /// The four gains as they are now, gliding to the knobs
    gain: [f32; 4],
    glide: f32,
    band_in: Band,
    iron_in: Stage,
    band_out: Band,
    iron_out: Stage,
    hiss: Hiss,
}

impl StereoMatrix {
    fn new(knobs: Knobs<4>, rate: f32, seed: u64) -> Self {
        let gain = [knobs.get(0), knobs.get(1), knobs.get(2), knobs.get(3)];
        Self {
            knobs,
            gain,
            glide: 1.0 - (-1.0 / (GLIDE * rate)).exp(),
            band_in: Band::new(20.0, 22_000.0, rate),
            iron_in: Stage::new(Colour::Transformer, 20.0, rate),
            band_out: Band::new(20.0, 22_000.0, rate),
            iron_out: Stage::new(Colour::Transformer, 18.0, rate),
            hiss: Hiss::new(seed),
        }
    }
}

impl Effect for StereoMatrix {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        9
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.band_in.process(frames);
        self.iron_in.process(frames, 1.0);
        let target = [self.knobs.get(0), self.knobs.get(1), self.knobs.get(2), self.knobs.get(3)];
        for frame in frames.iter_mut() {
            for (g, t) in self.gain.iter_mut().zip(target) {
                *g += (t - *g) * self.glide;
            }
            let (l, r) = (frame[0], frame[1]);
            frame[0] = self.gain[0] * l + self.gain[2] * r;
            frame[1] = self.gain[1] * l + self.gain[3] * r;
        }
        self.iron_out.process(frames, 1.0);
        self.band_out.process(frames);
        self.hiss.add(frames, HISS);
    }

    fn reset(&mut self) {
        self.band_in.reset();
        self.iron_in.reset();
        self.band_out.reset();
        self.iron_out.reset();
        // (the gains stay: they follow the knobs, not the sound)
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.band_in, &mut old.band_in);
        std::mem::swap(&mut self.iron_in, &mut old.iron_in);
        std::mem::swap(&mut self.band_out, &mut old.band_out);
        std::mem::swap(&mut self.iron_out, &mut old.iron_out);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.gain = old.gain;
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x57e4_ea71u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(StereoMatrix::new(knobs, rate, seed))
    })
}
