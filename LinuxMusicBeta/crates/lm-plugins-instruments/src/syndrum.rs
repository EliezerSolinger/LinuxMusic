//! Syn Drum: a drum voice of a damped spring whose pitch falls from above the note to the note as it rings. The
//! sound is the cmt `syndrum` LADSPA plugin, ported sample by sample (`tests/syndrum.rs` proves it against the
//! compiled plugin); the pitch is the note's, the velocity is the strike's force (the level and the sweep both grow
//! with it), and the note rings out on its own, with no release.
//!
//! Ported from `legado/plugins/LadspaEffect/cmt/cmt/src/syndrum.cpp`, Copyright (c) 1999, 2000 David A. Bartold, in
//! the Computer Music Toolkit (Copyright (C) 2000 Richard W. E. Furse), GPL-2.0-or-later; ported to Rust and
//! distributed under the program's GPL-2.0-or-later. The arithmetic is the original's, in its single precision
//! (`LADSPA_Data`), in the same order: the reference is built with `-O2`, and the operations are not fused.
//!
//! Departures: the original's trigger is a control input read at the start of a block; a note here starts at its
//! sample. The original's pitch is a control; here it is the note's frequency (with its bend and glide, per piece, as
//! the original reads its control per block). A strike starts from rest: the original's retrigger keeps the spring's
//! position, a voice here is a new note. The knobs are the port's Resonance and Frequency Ratio with the original's
//! ranges; the LADSPA defaults are inert (no sweep, a decay of 1 ms), so the musical defaults below are used. The
//! sweep is held at [`MAX_SWEEP_OMEGA`]: the original goes NaN where a sweep starts above it (a high note with a
//! sweep, e.g. 8372 Hz at the default ratio), and a NaN voice is never freed; wherever the original is finite and
//! below the cap, the output is the original's.
//!
//! State, version 1: `decay` (the port's Resonance, 0.001–1 s, 0.35: the time the spring takes to fall to 5 % of its
//! strike, in seconds; the key is `decay` because the instrument functions already own `resonance`), `ratio` (the
//! port's Frequency Ratio, 0–10, 1: the pitch starts at the note times (1 + ratio) and falls to it), and the
//! instrument functions. The note's velocity is the strike: 1 is the port's full force.

use lm_base::Result;
use lm_plugin::instrument::{Instrument, NoteStart, Synth, add_instrument_functions};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::{Processor, Rng};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::stereo_out;

pub const ID: &str = "syndrum";
/// Notes sounding at once (each rings for up to about 9 decay times)
pub const VOICES: usize = 32;
const KEYS: [&str; 2] = ["decay", "ratio"];
/// The original's `PI` (its constant, not `std::f64::consts::PI`)
const PI: f64 = 3.14159265358979;
/// The amplitude below which a spring has rung out (about −120 dB of its strike)
const SILENCE: f32 = 1.0e-6;
/// The ring of a strike to [`SILENCE`], in decay times: 2 ln(1e-6) / ln(0.05), the spring's amplitude falling by
/// 0.05 per two decay times (measured on the original: 2.766 s at 0.3 s)
const RING_RESONANCES: f32 = 9.3;
/// The highest the sweep may take the spring's frequency, in radians a sample: the explicit step is stable only below
/// 2, and the original's gain is no longer the spring's above about 1.9 (above 2 its output is NaN). A sweep beyond it
/// is held there; a base pitch is never held (the original's output is unchanged wherever it is finite and below it)
const MAX_SWEEP_OMEGA: f32 = 1.9;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.syndrum.name",
    kind: PluginKind::Instrument,
    schemas,
    ports: stereo_out,
    velocity: Velocity::Timbre,
    display: None,
    build,
    tests: TestHints { voices: VOICES, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let p = ParamSpec::new;
    let s = NodeSchema::new("plugin:syndrum", 1)
        .param(p(KEYS[0], 0.001, 1.0, 0.35).scale(Scale::Log).unit("s"))
        .param(p(KEYS[1], 0.0, 10.0, 1.0));
    vec![add_instrument_functions(s)]
}

/// The per-sample factor of the original's `res`: `pow(0.05, 1 / (sample_rate * decay))`, the product in single
/// precision as the original's `LADSPA_Data` operands are (the port's Resonance is `decay_time` here)
fn decay(rate: f32, decay_time: f32) -> f32 {
    let rate_times_time: f32 = rate * decay_time;
    0.05f64.powf(1.0 / f64::from(rate_times_time)) as f32
}

/// The spring of one note
#[derive(Clone, Debug, Default)]
pub struct Voice {
    spring_vel: f32,
    spring_pos: f32,
    env: f32,
}

#[derive(Clone, Debug)]
pub struct SynDrum {
    rate: f32,
    decay_time: f32,
    ratio: f32,
    /// The original's `res`: the per-sample factor of the spring and the sweep
    res: f32,
}

impl SynDrum {
    pub fn new(rate: f32, decay_time: f32, ratio: f32) -> Self {
        SynDrum { rate, decay_time, ratio, res: decay(rate, decay_time) }
    }
}

impl Synth for SynDrum {
    type Voice = Voice;
    const PARAMS: usize = 2;
    const VELOCITY_IS_LEVEL: bool = false;
    /// The drum's own decay: the voice has no envelope of the instrument's
    const OWN_ENVELOPES: bool = true;
    /// The note is not let go: the drum rings out after its note-off as it would without one. The instrument's release
    /// is the ring time, so the voice is not cut before it has rung out
    const RELEASE_FADE: bool = false;

    fn voice(&self) -> Voice {
        Voice::default()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            0 => {
                self.decay_time = value;
                self.res = decay(self.rate, value);
            }
            1 => self.ratio = value,
            _ => {}
        }
    }

    fn start(&self, voice: &mut Voice, note: &NoteStart, _rng: &mut Rng) {
        // The strike: the velocity is the spring's speed and the sweep's start (the original's trigger edge)
        voice.spring_vel = note.velocity;
        voice.spring_pos = 0.0;
        voice.env = note.velocity;
    }

    fn render(&self, voice: &mut Voice, freq: f32, left: &mut [f32], right: &mut [f32]) {
        // The original's per-block terms: the shift of the sweep and the factor from Hz to radians per sample
        let factor = (2.0 * PI / f64::from(self.rate)) as f32;
        let freq_shift = freq * self.ratio;
        let res = self.res;
        // The sweep is held at its cap (the base pitch itself is not: it is the note's, as the original's is)
        let cap = (freq * factor).max(MAX_SWEEP_OMEGA);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut cur_freq = freq + voice.env * freq_shift;
            cur_freq *= factor;
            cur_freq = cur_freq.min(cap);
            voice.spring_vel -= voice.spring_pos * cur_freq;
            voice.spring_pos += voice.spring_vel * cur_freq;
            voice.spring_vel *= res;
            voice.env *= res;
            *l = voice.spring_pos;
            *r = voice.spring_pos;
        }
    }

    fn finished(&self, voice: &Voice) -> bool {
        voice.spring_pos.abs() < SILENCE && voice.spring_vel.abs() < SILENCE
    }

    fn release_ms(&self) -> f32 {
        RING_RESONANCES * self.decay_time * 1000.0
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let s = StateView::new(state);
    let decay_time = s.param_f32(KEYS[0])?;
    let ratio = s.param_f32(KEYS[1])?;
    let synth = SynDrum::new(cx.spec.sample_rate as f32, decay_time, ratio);
    let params = &DESCRIPTOR.schema().params;
    Ok(Box::new(Instrument::new(synth, &s, params, &cx.spec, cx.resources, VOICES)?))
}
