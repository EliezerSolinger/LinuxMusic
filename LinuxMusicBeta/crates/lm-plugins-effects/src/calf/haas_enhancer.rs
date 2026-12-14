//! Calf Haas Stereo Enhancer: the two sides pushed apart in time, so that a mono source spreads over the stereo field.
//! Ported from Calf's `haas_enhancer_audio_module` (`modules_delay.cpp`, by Vladimir Sadovnikov; the parameters from its
//! port table in `metadata.cpp`, the defaults and ranges of Calf's metadata).
//!
//! Signal path, per sample. The middle is taken from the input by the Middle source choice (`m_source`, read at the
//! build: Left, Right, Mid (L+R) at half the sum, Side (L-R) at half the difference, or Mute), and written into a
//! delay line at Input (`level_in`). The middle that goes to the output is the same sample times Input, inverted when
//! Middle phase (`m_phase`) is on. Two taps read the middle back, Left Delay (`s_delay1`) and Right Delay
//! (`s_delay2`), in whole samples (Calf's truncation of ms times the rate), each times Side Gain (`s_gain`). The left
//! output takes the first tap times Left Balance's left share (times Left Gain and Left Phase) minus the second tap
//! times Right Balance's left share (times Right Gain and Right Phase); the right output is the mirror image. Each
//! output is its middle plus its side, times Output (`level_out`). Calf's parameters are refreshed on a 256-frame grid
//! (its `params_changed` runs once per run of the host), so a delay or a balance changed mid-run moves at the next grid
//! point, as it does in Calf. Calf reports no latency, and neither does this port. Calf's "Bypass" switch is not ported
//! (the rack bypasses).
//!
//! A mono channel: the two sides' balances stay at 0 (both sides get the same share), so the sides cancel in the mean
//! and the channel gives back its middle: the signal itself, at the levels (see [`Effect::MONO_REST`]).
//!
//! Meters (the live frame, in Calf's order of the outputs): the input level of each side, the output level of each side,
//! the clip light of each input and each output (three samples in a row over 0 dBFS, fading), then the side levels
//! (Calf's Side L and Side R, which have no clip light). Ten little-endian `f32`s in that order: Meter-InL, Meter-InR,
//! Meter-OutL, Meter-OutR, 0dB-InL, 0dB-InR, 0dB-OutL, 0dB-OutR, Side L, Side R. The levels fall 20 dB a second.
//!
//! Calf's copyright (the source file, `modules_delay.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::Vumeter;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-haasenhancer";

/// Calf's `params_changed` runs once per run of the host (the renderer of `tools/ladspa-ab` runs 256-frame blocks)
const RUN: u64 = 256;
/// The live frame: the ten meters and clip lights, see the header
const FRAME_BYTES: usize = 10 * 4;
/// Calf's delay line holds at least its largest delay: 10 ms
const MAX_DELAY_SECONDS: f64 = 10.0 * 0.001;

/// The knobs, in the order of the schema's params (Calf's port order, without the bypass, the meters and the choice)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const S_GAIN: usize = 2;
const M_PHASE: usize = 3;
const S_DELAY1: usize = 4;
const S_BALANCE1: usize = 5;
const S_GAIN1: usize = 6;
const S_PHASE1: usize = 7;
const S_DELAY2: usize = 8;
const S_BALANCE2: usize = 9;
const S_GAIN2: usize = 10;
const S_PHASE2: usize = 11;
const KNOBS: usize = 12;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "s_gain",
    "m_phase",
    "s_delay1",
    "s_balance1",
    "s_gain1",
    "s_phase1",
    "s_delay2",
    "s_balance2",
    "s_gain2",
    "s_phase2",
];

/// The Middle source's choices (Calf's `haas_enhancer_source`), in its order: the index is what the C code tests
const SOURCE_KEYS: [&str; 5] = ["left", "right", "mid_l_r", "side_l_r", "mute"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-haasenhancer.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Input and Output and the Side Gain at 64 each, and a side gain of 64 on each side, with its balance at 64 too: the
    // sides reach about 5e5 and the output about 3.4e7 at full scale (the bound of the sum of the largest terms, with
    // the margin of a transient)
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0 * 64.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-haasenhancer", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[S_GAIN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[M_PHASE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[S_DELAY1], 0.0, 10.0, 2.05).unit("ms"))
            .param(ParamSpec::new(KEYS[S_BALANCE1], -1.0, 1.0, -1.0))
            .param(ParamSpec::new(KEYS[S_GAIN1], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[S_PHASE1], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[S_DELAY2], 0.0, 10.0, 2.12).unit("ms"))
            .param(ParamSpec::new(KEYS[S_BALANCE2], -1.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[S_GAIN2], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
            .param(ParamSpec::new(KEYS[S_PHASE2], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("m_source", &SOURCE_KEYS, "mid_l_r")),
    ]
}

fn source_from_key(key: &str) -> Option<u8> {
    SOURCE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

/// The meters, in Calf's order of the meter list: the input and output of each side, then the two sides. The first
/// four have a clip light (Calf's `clip_inL`..`clip_outR`); the side meters do not.
const METERS: usize = 6;

/// One unit: the delay line of the middle (one per unit, as Calf's `buffer`), the taps and the balances that
/// `params_changed` derives from the knobs, the meters, and the counters of the run grid.
struct Haas {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// Middle source (0 Left, 1 Right, 2 Mid (L+R), 3 Side (L-R), 4 Mute): a choice field, read at the build
    source: u8,
    /// The delay line of the middle: a power of two, as Calf's (`buf_size`)
    buffer: Vec<f32>,
    /// The write position in the delay line
    w_ptr: usize,
    /// The taps, in samples: Left Delay and Right Delay
    s_delay: [usize; 2],
    /// The left and right shares of each side's balance (Calf's `s_bal_l` and `s_bal_r`): [0] Left, [1] Right
    s_bal_l: [f32; 2],
    s_bal_r: [f32; 2],
    meters: [Vumeter; METERS],
    /// The frames since the build: the settings are refreshed where it is a multiple of [`RUN`]
    pos: u64,
}

impl Haas {
    fn new(knobs: Knobs<KNOBS>, source: u8, rate: u32) -> Haas {
        // Calf's buffer: the smallest power of two that holds the largest delay
        let min_size = (f64::from(rate) * MAX_DELAY_SECONDS) as usize;
        let size = min_size.max(1).next_power_of_two();
        Haas {
            knobs,
            rate,
            source,
            buffer: vec![0.0; size],
            w_ptr: 0,
            s_delay: [0; 2],
            s_bal_l: [0.0; 2],
            s_bal_r: [0.0; 2],
            meters: std::array::from_fn(|_| Vumeter::new(1.0, f64::from(rate))),
            pos: 0,
        }
    }

    /// Calf's `params_changed`: the taps from the delays, the balances from the balances, the gains and the phases
    fn params_changed(&mut self) {
        let rate = f64::from(self.rate);
        self.s_delay[0] = (f64::from(self.knobs.get(S_DELAY1)) * 0.001 * rate) as usize;
        self.s_delay[1] = (f64::from(self.knobs.get(S_DELAY2)) * 0.001 * rate) as usize;
        let phase0 = if self.knobs.get(S_PHASE1) > 0.5 { 1.0_f32 } else { -1.0 };
        let phase1 = if self.knobs.get(S_PHASE2) > 0.5 { 1.0_f32 } else { -1.0 };
        let (b0, g0) = (self.knobs.get(S_BALANCE1), self.knobs.get(S_GAIN1));
        let (b1, g1) = (self.knobs.get(S_BALANCE2), self.knobs.get(S_GAIN2));
        self.s_bal_l[0] = (b0 + 1.0) / 2.0 * g0 * phase0;
        self.s_bal_r[0] = (1.0 - (b0 + 1.0) / 2.0) * g0 * phase0;
        self.s_bal_l[1] = (b1 + 1.0) / 2.0 * g1 * phase1;
        self.s_bal_r[1] = (1.0 - (b1 + 1.0) / 2.0) * g1 * phase1;
    }

    /// One frame, Calf's per-sample loop of the stereo case. `level_in`, `level_out`, `side_gain` and `m_phase` are the
    /// knobs as the piece holds them (an event cuts the piece, so they do not move inside it).
    #[inline]
    fn sample(&mut self, input: [f32; 2], level_in: f32, level_out: f32, side_gain: f32, m_phase: bool) -> [f32; 2] {
        let mid_in = match self.source {
            0 => input[0],
            1 => input[1],
            2 => (input[0] + input[1]) * 0.5,
            3 => (input[0] - input[1]) * 0.5,
            _ => 0.0,
        };
        let w = self.w_ptr;
        let size = self.buffer.len();
        let mask = size - 1;
        // The middle goes into the line before the taps read it (a zero delay reads it back at once)
        self.buffer[w] = mid_in * level_in;
        let mut mid = mid_in * level_in;
        if m_phase {
            mid = -mid;
        }
        // Unsigned math, as Calf's: the position minus the delay, past the start, wraps
        let s0 = (w + size - self.s_delay[0]) & mask;
        let s1 = (w + size - self.s_delay[1]) & mask;
        let side0 = self.buffer[s0] * side_gain;
        let side1 = self.buffer[s1] * side_gain;
        let side_l = side0 * self.s_bal_l[0] - side1 * self.s_bal_l[1];
        let side_r = side1 * self.s_bal_r[1] - side0 * self.s_bal_r[0];
        let out = [(mid + side_l) * level_out, (mid + side_r) * level_out];
        let values = [input[0], input[1], out[0], out[1], side_l, side_r];
        for (meter, value) in self.meters.iter_mut().zip(values) {
            meter.process(value);
        }
        self.w_ptr = (w + 1) & mask;
        out
    }
}

impl Effect for Haas {
    /// The knobs that only set the sides apart rest on a mono channel: the balances at 0 (both sides alike)
    const MONO_REST: &'static [(usize, f32)] = &[(S_BALANCE1, 0.0), (S_BALANCE2, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        let side_gain = self.knobs.get(S_GAIN);
        let m_phase = self.knobs.get(M_PHASE) > 0.5;
        // (while a knob glides the taps and balances follow it every 4 frames, not only on Calf's grid)
        let moving = self.knobs.any_moving();
        for frame in frames.iter_mut() {
            if self.pos % RUN == 0 || (moving && self.pos % 4 == 0) {
                self.params_changed();
            }
            self.pos += 1;
            *frame = self.sample(*frame, level_in, level_out, side_gain, m_phase);
        }
        for meter in &mut self.meters {
            meter.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.w_ptr = 0;
        for meter in &mut self.meters {
            *meter = Vumeter::new(1.0, f64::from(self.rate));
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.buffer.len() != self.buffer.len() {
            return false;
        }
        self.buffer.copy_from_slice(&old.buffer);
        self.w_ptr = old.w_ptr;
        self.pos = old.pos;
        for (new, old) in self.meters.iter_mut().zip(old.meters.iter_mut()) {
            *new = std::mem::replace(old, Vumeter::new(1.0, f64::from(self.rate)));
        }
        // The taps and the balances are derived from the knobs: derived now, not at the next grid point (the grid
        // counter is the old unit's, and may be off the grid where the adoption falls)
        self.params_changed();
        true
    }

    /// The live frame (see the header): the levels of the input and the output of each side, the clip lights of the
    /// inputs and the outputs, then the side levels
    fn display(&mut self, frame: &mut [u8]) {
        let m = &self.meters;
        let clip = |i: usize| if m[i].clip > 0.0 { 1.0 } else { 0.0 };
        let values = [
            m[0].level,
            m[1].level,
            m[2].level,
            m[3].level,
            clip(0),
            clip(1),
            clip(2),
            clip(3),
            m[4].level,
            m[5].level,
        ];
        put_f32s(frame, &values[..FRAME_BYTES / 4]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let source = view.choice("m_source", source_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Haas::new(knobs, source, rate)))
}
