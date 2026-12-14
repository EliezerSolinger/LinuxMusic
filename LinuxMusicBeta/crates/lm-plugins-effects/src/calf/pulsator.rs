//! Calf Pulsator: the signal is swept in level by a wave (Sine, Triangle, Square, Saw up, Saw down), one wave for each
//! side, so the sides can pulse out of step. Ported from Calf's `Pulsator` (`modules_mod.cpp`,
//! `pulsator_audio_module`; the LFO from `calf/audio_fx.h` and `audio_fx.cpp`, class `simple_lfo`; parameters from
//! `metadata.cpp`, the defaults and ranges as they are).
//!
//! Signal path, per sample: each input side is multiplied by Input Gain; Mono-in replaces both sides by their mean. The
//! side's wave (the LFO of that side, at its rate: Timing gives the rate from BPM, ms, Hz, or the host's tempo for Sync)
//! is offset by Offset L (left) or Offset R (right), and its pulse width (Pulse Width: the wave's period is divided by
//! 8, 4, 2, 1 or 0.5) scales its depth. The side's output is the input times (wave * Modulation / 2 + Modulation / 2),
//! plus the input times (1 - Modulation): at 100 % the level swings from 0 to the input, at 0 % the input passes as it
//! is. Output Gain follows. Reset holds both waves' phases at 0 when it goes up.
//!
//! Calf's Bypass is not ported (the rack bypasses). Calf's "Host BPM" is not a setting here: Sync takes the transport's
//! tempo, as the rack's own clock does.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain and Mono-in) and out (after Output Gain),
//! falling 20 dB a second, and the clip lights (three samples over 0 dBFS, fading), in Calf's order.
//!
//! Calf's copyright (the source file, `modules_mod.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{PeriodicUnit, SimpleLfo, Vumeter, periodic_to_hz};
use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};

pub const ID: &str = "calf-pulsator";

/// The knobs, in the order of the schema's params (Calf's parameter order, without the bypass, the meters and the lights)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const AMOUNT: usize = 2;
const OFFSET_L: usize = 3;
const OFFSET_R: usize = 4;
const RESET: usize = 5;
const BPM: usize = 6;
const MS: usize = 7;
const HZ: usize = 8;
const KEYS: [&str; 9] = ["level_in", "level_out", "amount", "offset_l", "offset_r", "reset", "bpm", "ms", "hz"];

const TIMING_KEYS: [&str; 4] = ["bpm", "ms", "hz", "sync"];
const MODE_KEYS: [&str; 5] = ["sine", "triangle", "square", "saw_up", "saw_down"];
const PULSEWIDTH_KEYS: [&str; 5] = ["periods_8", "periods_4", "periods_2", "period_1", "half_period"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-pulsator.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Each side is the input times a factor of at most 1 (the wave's swing and the mix add up to the input), so only
    // the two gains set the level
    tests: TestHints { max_level: 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-pulsator", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 1.0, 1.0).unit("%"))
            .param(ParamSpec::new(KEYS[OFFSET_L], 0.0, 1.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[OFFSET_R], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[RESET], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[BPM], 30.0, 300.0, 120.0).unit("BPM"))
            .param(ParamSpec::new(KEYS[MS], 10.0, 2000.0, 500.0).scale(Scale::Stepped).unit("ms"))
            .param(ParamSpec::new(KEYS[HZ], 0.01, 100.0, 2.0).scale(Scale::Log).unit("Hz"))
            .field(FieldSpec::choice("timing", &TIMING_KEYS, "hz"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "sine"))
            .field(FieldSpec::choice("pulsewidth", &PULSEWIDTH_KEYS, "period_1"))
            .field(FieldSpec::bool("mono", false)),
    ]
}

/// Calf's Pulse Width: the wave's period divided by this (8 periods is 1/8, half a period is 2)
fn pulsewidth_from_key(key: &str) -> Option<f32> {
    Some(match key {
        "periods_8" => 0.125,
        "periods_4" => 0.25,
        "periods_2" => 0.5,
        "period_1" => 1.0,
        "half_period" => 2.0,
        _ => return None,
    })
}

/// Calf's Modulation (the wave): its index in Calf's list
fn mode_from_key(key: &str) -> Option<u8> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

struct Pulsator {
    knobs: Knobs<9>,
    rate: u32,
    timing: PeriodicUnit,
    mode: u8,
    pulsewidth: f32,
    mono: bool,
    /// The host's tempo (the transport's bpm), for Sync
    host_bpm: f64,
    lfo_l: SimpleLfo,
    lfo_r: SimpleLfo,
    /// Calf's `reset_old`: the reset is taken on its rising edge
    reset_old: bool,
    /// Input L, Input R, Output L, Output R
    meters: [Vumeter; 4],
}

impl Pulsator {
    fn new(knobs: Knobs<9>, timing: PeriodicUnit, mode: u8, pulsewidth: f32, mono: bool, rate: u32) -> Pulsator {
        Pulsator {
            knobs,
            rate,
            timing,
            mode,
            pulsewidth,
            mono,
            host_bpm: 120.0,
            lfo_l: SimpleLfo::new(rate),
            lfo_r: SimpleLfo::new(rate),
            reset_old: false,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
        }
    }

    /// Calf's `params_changed`: the reset edge, and the two waves' rate, offsets, amount and width
    fn update(&mut self) {
        let k = &self.knobs;
        let reset = k.get(RESET);
        if reset >= 0.5 && !self.reset_old {
            self.lfo_l.set_phase(0.0);
            self.lfo_r.set_phase(0.0);
            self.reset_old = true;
        }
        if reset < 0.5 {
            self.reset_old = false;
        }
        let value = match self.timing {
            PeriodicUnit::Bpm => f64::from(k.get(BPM)),
            PeriodicUnit::Ms => f64::from(k.get(MS)),
            PeriodicUnit::Hz => f64::from(k.get(HZ)),
            PeriodicUnit::Sync => self.host_bpm,
        };
        let freq = periodic_to_hz(value, self.timing) as f32;
        let amount = k.get(AMOUNT);
        self.lfo_l.set_params(freq, self.mode, k.get(OFFSET_L), self.rate, amount, self.pulsewidth);
        self.lfo_r.set_params(freq, self.mode, k.get(OFFSET_R), self.rate, amount, self.pulsewidth);
    }

    /// One sample of Calf's `process` loop: the gains, Mono-in, the two waves, the meters
    fn sample(&mut self, in_l: f32, in_r: f32, level_in: f32, level_out: f32, amount: f32) -> [f32; 2] {
        let mut inl = in_l * level_in;
        let mut inr = in_r * level_in;
        if self.mono {
            inl = (inl + inr) * 0.5;
            inr = inl;
        }
        // (the original multiplies by a double here: the product is taken in double, then stored as a float)
        let proc_l = (f64::from(inl) * (f64::from(self.lfo_l.value()) * 0.5 + f64::from(amount / 2.0))) as f32;
        let proc_r = (f64::from(inr) * (f64::from(self.lfo_r.value()) * 0.5 + f64::from(amount / 2.0))) as f32;
        let out_l = (proc_l + inl * (1.0 - amount)) * level_out;
        let out_r = (proc_r + inr * (1.0 - amount)) * level_out;
        self.lfo_l.advance(1);
        self.lfo_r.advance(1);
        for (m, v) in self.meters.iter_mut().zip([inl, inr, out_l, out_r]) {
            m.process(v);
        }
        [out_l, out_r]
    }
}

impl Effect for Pulsator {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// Sync: the host's tempo
    fn transport(&mut self, t: &Transport) {
        self.host_bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let (level_in, level_out, amount) =
            (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT), self.knobs.get(AMOUNT));
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1], level_in, level_out, amount);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    /// The panic command: the waves go back to their start, the meters fall to nothing
    fn reset(&mut self) {
        self.lfo_l.set_phase(0.0);
        self.lfo_r.set_phase(0.0);
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.lfo_l.phase = old.lfo_l.phase;
        self.lfo_r.phase = old.lfo_r.phase;
        self.reset_old = old.reset_old;
        self.meters = old.meters;
        true
    }

    /// The live frame: the peaks in (L, R) and out (L, R), then the clip lights in the same order
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0f32; 8];
        for (i, m) in self.meters.iter().enumerate() {
            v[i] = m.level;
            v[4 + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let timing = view.choice("timing", PeriodicUnit::from_key)?;
    let mode = view.choice("mode", mode_from_key)?;
    let pulsewidth = view.choice("pulsewidth", pulsewidth_from_key)?;
    let mono = view.boolean("mono")?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Pulsator::new(knobs, timing, mode, pulsewidth, mono, rate)))
}
