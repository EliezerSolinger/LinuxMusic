//! Bass Booster (F-EFX: legacy `plugins/BassBooster`): a one-pole low-pass added back to the signal, then a gain.
//!
//! The unit (its rack face: "LOW END, Bass Booster Model 3-B", a broadcast box of the fifties) around that
//! algorithm (docs/rack-sound.md):
//! - an input transformer: the band from 25 Hz to 16 kHz, its iron's third harmonic rising when the lows are pushed
//!   (it comes before the boost, so a hot input saturates it; clipping 18 dB over 0 VU);
//! - the boost, the algorithm as it was;
//! - a triode output stage, clipping 16 dB over 0 VU: mostly second harmonic, about 0.5 % at 0 VU and more as the
//!   boost drives it, so a heavy boost thickens instead of only getting louder;
//! - a tube box's floor: hiss at -82 dBFS and a trace of 60 Hz hum at -84 dBFS, there with or without signal.
//!
//! State, version 1: parameters `frequency` (50–200 Hz, 100), `gain` (0.1–5, 1; ramped over the piece in which it
//! changes, as the legacy value buffer over a period), `ratio` (0.1–10, 2).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Hum, Stage};
use lm_dsp::small_effects::{BassBooster, BassBoosterSettings};
use lm_plugin::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "bassbooster";
const KEYS: [&str; 3] = ["frequency", "gain", "ratio"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bassbooster.name",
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
        NodeSchema::new("plugin:bassbooster", 1)
            .param(ParamSpec::new("frequency", 50.0, 200.0, 100.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("gain", 0.1, 5.0, 1.0))
            .param(ParamSpec::new("ratio", 0.1, 10.0, 2.0)),
    ]
}

/// The hiss and the hum of the box, dBFS
const HISS: f32 = -82.0;
const HUM: f32 = -84.0;

struct Booster {
    knobs: Knobs<3>,
    dsp: BassBooster,
    band: Band,
    iron: Stage,
    tube: Stage,
    hiss: Hiss,
    hum: Hum,
}

impl Booster {
    fn new(knobs: Knobs<3>, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            dsp: BassBooster::new(rate),
            band: Band::new(25.0, 16_000.0, rate),
            iron: Stage::new(Colour::Transformer, 18.0, rate),
            tube: Stage::new(Colour::Tube, 16.0, rate),
            hiss: Hiss::new(seed),
            hum: Hum::new(60.0, rate),
        }
    }
}

impl Effect for Booster {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        5
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let s = BassBoosterSettings { frequency: k.get(0), gain: k.ramp(1), ratio: k.get(2) };
        self.band.process(frames);
        self.iron.process(frames, 1.0);
        self.dsp.process(frames, &s);
        self.tube.process(frames, 1.0);
        self.hum.add(frames, HUM);
        self.hiss.add(frames, HISS);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.dsp.reset();
        self.band.reset();
        self.iron.reset();
        self.tube.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.dsp, &mut old.dsp);
        std::mem::swap(&mut self.band, &mut old.band);
        std::mem::swap(&mut self.iron, &mut old.iron);
        std::mem::swap(&mut self.tube, &mut old.tube);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.hum, &mut old.hum);
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x0b00_57e2u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Booster::new(knobs, rate, seed))
    })
}
