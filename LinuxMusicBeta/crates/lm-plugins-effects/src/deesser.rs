//! De-esser: takes the harsh "s" sounds of a voice down, by turning the top of the band down for as long as it is too
//! loud. The controls of the free de-essers everyone knows (three knobs and three switches), in the program's own
//! unit.
//!
//! The unit (its rack face: "SIBILEX, De-esser Model S-3", a studio dynamics box of the eighties) is a dynamic
//! filter, as the analog de-essers are (docs/rack-sound.md):
//! - an op-amp input stage, clipping 20 dB over 0 VU;
//! - the signal split at TUNE into what is under it and what is over it, 24 dB/octave each (a Linkwitz-Riley
//!   crossover: the two bands are in phase and add back flat, so with no "s" the unit changes no level);
//! - the detector on the upper band: a peak follower (0.3 ms up, 50 ms down; 120 ms with SOFT). SENSE is its
//!   threshold, from -12 dBFS (0 %) down to -54 dBFS (100 %);
//! - the gain cell on the upper band only: 1 dB down for each dB over the threshold, to at most DEPTH (0 to 24 dB).
//!   SOFT rounds the threshold with an 8 dB knee and lets go slower;
//! - STEREO: each side has its own detector; off, the louder side's reduction is used on both (a centred voice
//!   stays centred);
//! - LISTEN: only the upper band is heard, as the detector hears it, to find the "s" with TUNE;
//! - the box's floor, a hiss at -92 dBFS.
//!
//! State, version 1: parameters `sense` (0–100 %, 50), `depth` (0–100 %, 50), `tune` (2–12 kHz, 6 kHz), and the
//! switches `listen` (off), `soft` (off), `stereo` (on). The window's live frame: the gain applied last to the
//! upper band of each side (linear, 1 for none), two little-endian `f32`.

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, Stage, db};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "deesser";
const KEYS: [&str; 6] = ["sense", "depth", "tune", "listen", "soft", "stereo"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.deesser.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:deesser", 1)
            .param(ParamSpec::new("sense", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("depth", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("tune", 2000.0, 12_000.0, 6000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("listen", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("soft", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("stereo", 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// The most the upper band is turned down, with DEPTH at 100 % (dB)
pub const MAX_DEPTH: f32 = 24.0;
const HISS: f32 = -92.0;
const KNEE: f32 = 8.0;

/// A two-pole Butterworth section, one side: a low-pass or a high-pass
#[derive(Clone, Copy, Default)]
struct Section {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Section {
    fn tune(&mut self, hz: f32, rate: f32, high: bool) {
        let w = std::f32::consts::TAU * (hz / rate).clamp(1e-4, 0.45);
        let alpha = w.sin() / std::f32::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.b = if high {
            [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0]
        } else {
            [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0]
        };
        self.a = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// One side's crossover: two sections in a row for each band (Linkwitz-Riley, 24 dB/octave)
#[derive(Clone, Copy, Default)]
struct Split {
    low: [Section; 2],
    high: [Section; 2],
}

impl Split {
    fn tune(&mut self, hz: f32, rate: f32) {
        self.low.iter_mut().for_each(|s| s.tune(hz, rate, false));
        self.high.iter_mut().for_each(|s| s.tune(hz, rate, true));
    }

    /// (what is under the split, what is over it)
    #[inline]
    fn run(&mut self, x: f32) -> (f32, f32) {
        let low = self.low[0].run(x);
        let high = self.high[0].run(x);
        (self.low[1].run(low), self.high[1].run(high))
    }

    fn clear(&mut self) {
        self.low.iter_mut().chain(self.high.iter_mut()).for_each(|s| s.z = [0.0; 2]);
    }
}

struct DeEsser {
    knobs: Knobs<6>,
    rate: f32,
    input: Stage,
    split: [Split; 2],
    tuned: f32,
    envelope: [f32; 2],
    gains: [f32; 2],
    hiss: Hiss,
}

impl DeEsser {
    fn new(knobs: Knobs<6>, rate: f32, seed: u64) -> Self {
        Self {
            knobs,
            rate,
            input: Stage::new(Colour::OpAmp, 20.0, rate),
            split: [Split::default(); 2],
            tuned: 0.0,
            envelope: [0.0; 2],
            gains: [1.0; 2],
            hiss: Hiss::new(seed),
        }
    }

    /// The reduction in dB for a detector level in dBFS
    fn reduction(level: f32, threshold: f32, depth: f32, soft: bool) -> f32 {
        let over = level - threshold;
        let down = if soft {
            // a rounded threshold: nothing a half knee under it, the full slope a half knee over it
            if over <= -KNEE / 2.0 {
                0.0
            } else if over >= KNEE / 2.0 {
                over
            } else {
                (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
            }
        } else {
            over.max(0.0)
        };
        down.min(depth)
    }
}

impl Effect for DeEsser {
    /// The unit's own delay at its defaults (its oversampled stages and its filters: the group delay of the low
    /// middle of the band, measured), so the host keeps the dry side of its wet/dry mix and the other channels in step
    fn latency(&self) -> u32 {
        7
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let k = &self.knobs;
        let threshold = -12.0 - k.get(0).clamp(0.0, 100.0) * 0.42;
        let depth = k.get(1).clamp(0.0, 100.0) / 100.0 * MAX_DEPTH;
        let tune = k.get(2);
        let (listen, soft, stereo) = (k.on(3), k.on(4), k.on(5));
        if tune != self.tuned {
            self.tuned = tune;
            self.split.iter_mut().for_each(|f| f.tune(tune, self.rate));
        }
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * self.rate)).exp();
        let (attack, release) = (coefficient(0.3), coefficient(if soft { 120.0 } else { 50.0 }));
        self.input.process(frames, 1.0);
        for frame in frames.iter_mut() {
            let (mut low, mut high) = ([0.0f32; 2], [0.0f32; 2]);
            let mut down = [0.0f32; 2];
            for ch in 0..2 {
                (low[ch], high[ch]) = self.split[ch].run(frame[ch]);
                let level = high[ch].abs();
                let env = &mut self.envelope[ch];
                *env += (level - *env) * if level > *env { attack } else { release };
                down[ch] = Self::reduction(20.0 * env.max(1e-9).log10(), threshold, depth, soft);
            }
            if !stereo {
                down = [down[0].max(down[1]); 2];
            }
            for ch in 0..2 {
                let gain = db(-down[ch]);
                self.gains[ch] = gain;
                frame[ch] = if listen { high[ch] } else { low[ch] + high[ch] * gain };
            }
        }
        self.hiss.add(frames, HISS);
    }

    fn reset(&mut self) {
        self.input.reset();
        self.split.iter_mut().for_each(Split::clear);
        self.envelope = [0.0; 2];
        self.gains = [1.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        // (the filters' memories go with their tuning; a new tuning starts from them all the same)
        for (new, old) in self.split.iter_mut().zip(&old.split) {
            for k in 0..2 {
                new.low[k].z = old.low[k].z;
                new.high[k].z = old.high[k].z;
            }
        }
        self.envelope = old.envelope;
        self.gains = old.gains;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.gains);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x0de3_55e2u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(DeEsser::new(knobs, rate, seed))
    })
}
