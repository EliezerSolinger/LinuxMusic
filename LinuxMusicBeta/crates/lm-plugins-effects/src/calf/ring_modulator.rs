//! Calf Ring Modulator: the input multiplied by a sine (or another wave) at a set frequency, the two sides with their own
//! modulators, and two LFOs that move the frequency, the detune and the amount. Ported from Calf's `RingModulator`
//! (`modules_mod.cpp`, `ringmodulator_audio_module`; the LFO from `calf/audio_fx.h` and `audio_fx.cpp`, class
//! `simple_lfo`; the meters from `calf/vumeter.h`; parameters from `metadata.cpp`, the defaults and ranges as they are).
//!
//! Signal path, per sample: each input side is multiplied by Input Gain. The side's modulator is a wave (Sine,
//! Triangle, Square, Saw up, Saw down: the Modulator choice) at Mod Freq, detuned by Mod Detune (cents; the left side
//! up by half of it, the right down by half), and the right side's wave starts at Mod Phase. The output of a side is
//! the input times the modulator times Mod Amount, plus the input times (1 - Mod Amount): a dry and a ring mix. Listen
//! hears the modulator alone (both sides). Output Gain follows.
//!
//! Two LFOs move the settings. LFO 1 (wave LFO 1, rate LFO 1 Freq) sweeps the frequency between Mod Freq LO and HI
//! when its switch is on, and the detune between Mod Detune LO and HI when its switch is on. LFO 2 (wave LFO 2, rate LFO 2
//! Freq) sweeps the Mod Amount between its LO and HI when its switch is on, and LFO 1's rate between LFO Freq LO and
//! HI when its switch is on. Each sweep maps the LFO's value from -1..1 to its range (the LFO's value + 1, halved).
//! Reset 1 and Reset 2 hold the LFO's phase at 0 while the switch is up. The two activity lights show each LFO's
//! position (0..1, the highest of the last piece).
//!
//! The rest of the original's parameters are kept: Bypass is the rack's and is not ported. The LFOs stand still while
//! the rack does not run the unit; Calf's bypass runs them on.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). The two LFO lights follow.
//!
//! Mono (a last odd channel): the knobs that only set the two sides apart (Mod Phase, Mod Detune, the LFO 1 detune
//! switch) stay at rest. There is no latency: the original reports none.
//!
//! Calf's copyright (the source file, `modules_mod.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, cell_frames, ends_cell, no_ports, put_f32s, starts_cell};

pub const ID: &str = "calf-ringmodulator";

/// The knobs, in the order of the schema's params (Calf's parameter order)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const MOD_FREQ: usize = 2;
const MOD_AMOUNT: usize = 3;
const MOD_PHASE: usize = 4;
const MOD_DETUNE: usize = 5;
const MOD_LISTEN: usize = 6;
const LFO1_FREQ: usize = 7;
const LFO1_RESET: usize = 8;
const LFO1_MOD_FREQ_LO: usize = 9;
const LFO1_MOD_FREQ_HI: usize = 10;
const LFO1_MOD_FREQ_ACTIVE: usize = 11;
const LFO1_MOD_DETUNE_LO: usize = 12;
const LFO1_MOD_DETUNE_HI: usize = 13;
const LFO1_MOD_DETUNE_ACTIVE: usize = 14;
const LFO2_FREQ: usize = 15;
const LFO2_RESET: usize = 16;
const LFO2_LFO1_FREQ_LO: usize = 17;
const LFO2_LFO1_FREQ_HI: usize = 18;
const LFO2_LFO1_FREQ_ACTIVE: usize = 19;
const LFO2_MOD_AMOUNT_LO: usize = 20;
const LFO2_MOD_AMOUNT_HI: usize = 21;
const LFO2_MOD_AMOUNT_ACTIVE: usize = 22;
const KEYS: [&str; 23] = [
    "level_in",
    "level_out",
    "mod_freq",
    "mod_amount",
    "mod_phase",
    "mod_detune",
    "mod_listen",
    "lfo1_freq",
    "lfo1_reset",
    "lfo1_mod_freq_lo",
    "lfo1_mod_freq_hi",
    "lfo1_mod_freq_active",
    "lfo1_mod_detune_lo",
    "lfo1_mod_detune_hi",
    "lfo1_mod_detune_active",
    "lfo2_freq",
    "lfo2_reset",
    "lfo2_lfo1_freq_lo",
    "lfo2_lfo1_freq_hi",
    "lfo2_lfo1_freq_active",
    "lfo2_mod_amount_lo",
    "lfo2_mod_amount_hi",
    "lfo2_mod_amount_active",
];

/// Calf's wave choices (`ringmod_mode_names`), by their index: the modulator and each LFO
const WAVE_KEYS: [&str; 5] = ["sine", "triangle", "square", "saw_up", "saw_down"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-ringmodulator.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 40 }),
    build,
    // The input gain (64) and the output gain (64) on a signal that the ring mix keeps at most at its own level
    tests: TestHints { max_level: 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-ringmodulator", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[MOD_FREQ], 1.0, 20_000.0, 1000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[MOD_AMOUNT], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[MOD_PHASE], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[MOD_DETUNE], -200.0, 200.0, 0.0).unit("cents"))
            .param(ParamSpec::new(KEYS[MOD_LISTEN], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LFO1_FREQ], 0.01, 10.0, 0.1).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LFO1_RESET], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LFO1_MOD_FREQ_LO], 1.0, 20_000.0, 100.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LFO1_MOD_FREQ_HI], 1.0, 20_000.0, 10_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LFO1_MOD_FREQ_ACTIVE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LFO1_MOD_DETUNE_LO], -200.0, 200.0, -100.0).unit("cents"))
            .param(ParamSpec::new(KEYS[LFO1_MOD_DETUNE_HI], -200.0, 200.0, 100.0).unit("cents"))
            .param(ParamSpec::new(KEYS[LFO1_MOD_DETUNE_ACTIVE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LFO2_FREQ], 0.01, 10.0, 0.2).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LFO2_RESET], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LFO2_LFO1_FREQ_LO], 0.01, 10.0, 0.05).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LFO2_LFO1_FREQ_HI], 0.01, 10.0, 0.5).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[LFO2_LFO1_FREQ_ACTIVE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LFO2_MOD_AMOUNT_LO], 0.0, 1.0, 0.3).unit("%"))
            .param(ParamSpec::new(KEYS[LFO2_MOD_AMOUNT_HI], 0.0, 1.0, 0.6).unit("%"))
            .param(ParamSpec::new(KEYS[LFO2_MOD_AMOUNT_ACTIVE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mod_mode", &WAVE_KEYS, "sine"))
            .field(FieldSpec::choice("lfo1_mode", &WAVE_KEYS, "sine"))
            .field(FieldSpec::choice("lfo2_mode", &WAVE_KEYS, "sine")),
    ]
}

fn wave_from_key(key: &str) -> Option<u8> {
    WAVE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

/// `std::max(a, b)` and `std::min(a, b)` as the C++ writes them (the first argument wins a tie or a NaN)
#[inline]
fn cmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

#[inline]
fn cmin(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `dsp::sanitize` for floats: a value under 2^-24 is zero, and so is a denormal
fn sanitize(v: f32) -> f32 {
    if v.abs() < 1.0 / 16_777_216.0 {
        return 0.0;
    }
    let bits = v.to_bits();
    if bits & 0x7F80_0000 == 0 && bits & 0x007F_FFFF != 0 {
        return 0.0;
    }
    v
}

/// Calf's detune factor: `pow(pow(2, 1/1200), cents)`, in double
fn cents_factor(cents: f32) -> f64 {
    2f64.powf(1.0 / 1200.0).powf(f64::from(cents))
}

/// Calf's sweep of a range by an LFO (`(hi - lo) * ((lfo + 1) / 2) + lo`): float range, double arithmetic, float result
fn sweep(lo: f32, hi: f32, lfo: f32) -> f32 {
    (f64::from(hi - lo) * (f64::from(lfo + 1.0) / 2.0) + f64::from(lo)) as f32
}

/// Calf's `simple_lfo`: a wave at a frequency, with an offset and a width (both at their rest here), read at its phase
#[derive(Clone, Copy, Debug)]
struct Lfo {
    phase: f32,
    freq: f32,
    offset: f32,
    amount: f32,
    pwidth: f32,
    mode: u8,
    srate: u32,
}

impl Lfo {
    fn new(rate: u32) -> Lfo {
        Lfo { phase: 0.0, freq: 0.0, offset: 0.0, amount: 1.0, pwidth: 1.0, mode: 0, srate: rate }
    }

    /// `set_params(f, m, o, sr, a, p)`
    fn set_params(&mut self, freq: f32, mode: u8, offset: f32, srate: u32, amount: f32, pwidth: f32) {
        self.freq = freq;
        self.mode = mode;
        self.offset = offset;
        self.srate = srate;
        self.amount = amount;
        self.pwidth = pwidth;
    }

    fn set_freq(&mut self, freq: f32) {
        self.freq = freq;
    }

    /// `set_phase`: the phase is taken as its absolute value, and walked back into 0..1
    fn set_phase(&mut self, ph: f32) {
        self.phase = ph.abs();
        if self.phase >= 1.0 {
            self.phase %= 1.0;
        }
    }

    fn get_value(&self) -> f32 {
        self.value_at(self.phase)
    }

    /// `get_value_from_phase`: sine, triangle, square, saw up, saw down (the default is the sine)
    fn value_at(&self, ph: f32) -> f32 {
        let pw = cmin(1.99, cmax(0.01, self.pwidth));
        let mut phs = cmin(100.0, ph / pw + self.offset);
        if phs > 1.0 {
            phs %= 1.0;
        }
        let val: f32 = match self.mode {
            1 => {
                let p = f64::from(phs);
                (if p > 0.75 {
                    (p - 0.75) * 4.0 - 1.0
                } else if p > 0.5 {
                    (p - 0.5) * 4.0 * -1.0
                } else if p > 0.25 {
                    1.0 - (p - 0.25) * 4.0
                } else {
                    f64::from(phs * 4.0)
                }) as f32
            }
            2 => {
                if phs < 0.5 {
                    -1.0
                } else {
                    1.0
                }
            }
            3 => phs * 2.0 - 1.0,
            4 => 1.0 - phs * 2.0,
            _ => ((f64::from(phs * 360.0) * std::f64::consts::PI / 180.0).sin()) as f32,
        };
        val * self.amount
    }

    /// `advance(count)`: the phase walks on by count x freq / sample rate (in double, as the C++ does it)
    fn advance(&mut self, count: u32) {
        let ph = (f64::from(self.phase) + f64::from(count as f32 * self.freq) * (1.0 / f64::from(self.srate))) as f32;
        self.set_phase(ph);
    }
}

/// Calf's `vumeter`: a peak with a falling level, and a clip light
#[derive(Clone, Copy, Debug)]
struct Vumeter {
    level: f32,
    falloff: f32,
    clip: f32,
    count_over: i32,
}

impl Vumeter {
    /// `set_falloff(1 s, sample rate)`: the level falls 20 dB in a second
    fn new(rate: u32) -> Vumeter {
        Vumeter { level: 0.0, falloff: 0.1f64.powf(1.0 / (f64::from(rate) * 1.0)) as f32, clip: 0.0, count_over: 0 }
    }

    fn process(&mut self, value: f32) {
        self.level = cmax(self.level, value.abs());
        if self.level > 1.0 {
            self.count_over += 1;
        } else {
            self.count_over = 0;
        }
        if self.count_over >= 3 {
            self.clip = 1.0;
        }
    }

    /// Ages the level and the clip light by `len` samples
    fn fall(&mut self, len: usize) {
        let k = f64::from(self.falloff).powf(len as f64);
        self.level = sanitize((f64::from(self.level) * k) as f32);
        self.clip = sanitize((f64::from(self.clip) * k) as f32);
    }
}

struct RingModulator {
    knobs: Knobs<23>,
    rate: u32,
    /// The waves: the modulator, LFO 1, LFO 2 (indices into `WAVE_KEYS`)
    waves: [u8; 3],
    /// The modulators of the left and the right side
    mod_l: Lfo,
    mod_r: Lfo,
    lfo1: Lfo,
    lfo2: Lfo,
    /// In L, In R, Out L, Out R
    meters: [Vumeter; 4],
    /// The LFO lights: the highest of each LFO's value (0..1) over the last piece
    activity: [f32; 2],
}

impl RingModulator {
    fn new(knobs: Knobs<23>, waves: [u8; 3], rate: u32) -> RingModulator {
        RingModulator {
            knobs,
            rate,
            waves,
            mod_l: Lfo::new(rate),
            mod_r: Lfo::new(rate),
            lfo1: Lfo::new(rate),
            lfo2: Lfo::new(rate),
            meters: [Vumeter::new(rate); 4],
            activity: [0.0; 2],
        }
    }

    /// Calf's `params_changed`: the frequencies of the sides from the settings, the LFOs' waves and rates, the resets
    fn update(&mut self) {
        let k = &self.knobs;
        let mod_freq = k.get(MOD_FREQ);
        let detune = k.get(MOD_DETUNE);
        let freq_l = (f64::from(mod_freq) * cents_factor(detune / 2.0)) as f32;
        let freq_r = (f64::from(mod_freq) * cents_factor(detune / -2.0)) as f32;
        self.mod_l.set_params(freq_l, self.waves[0], 0.0, self.rate, 1.0, 1.0);
        self.mod_r.set_params(freq_r, self.waves[0], k.get(MOD_PHASE), self.rate, 1.0, 1.0);
        self.lfo1.set_params(k.get(LFO1_FREQ), self.waves[1], 0.0, self.rate, 1.0, 1.0);
        self.lfo2.set_params(k.get(LFO2_FREQ), self.waves[2], 0.0, self.rate, 1.0, 1.0);
        if k.get(LFO1_RESET) >= 0.5 {
            self.lfo1.set_phase(0.0);
        }
        if k.get(LFO2_RESET) >= 0.5 {
            self.lfo2.set_phase(0.0);
        }
    }

    /// One sample of Calf's `process` loop: the sweeps, the ring mix, the output gain, the lights, the meters
    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let k = &self.knobs;
        // mod frequency, from LFO 1
        let mut freq = 0.0f32;
        if k.get(LFO1_MOD_FREQ_ACTIVE) > 0.5 {
            freq = sweep(k.get(LFO1_MOD_FREQ_LO), k.get(LFO1_MOD_FREQ_HI), self.lfo1.get_value());
            self.mod_l.set_freq(freq);
            self.mod_r.set_freq(freq);
        }
        // mod detune, from LFO 1 (around the frequency in force)
        if k.get(LFO1_MOD_DETUNE_ACTIVE) > 0.5 {
            let detune = sweep(k.get(LFO1_MOD_DETUNE_LO), k.get(LFO1_MOD_DETUNE_HI), self.lfo1.get_value());
            let base = if freq != 0.0 { freq } else { k.get(MOD_FREQ) };
            self.mod_l.set_freq((f64::from(base) * cents_factor(detune / 2.0)) as f32);
            self.mod_r.set_freq((f64::from(base) * cents_factor(detune / -2.0)) as f32);
        }
        // LFO 1's rate, from LFO 2
        if k.get(LFO2_LFO1_FREQ_ACTIVE) > 0.5 {
            self.lfo1.set_freq(sweep(k.get(LFO2_LFO1_FREQ_LO), k.get(LFO2_LFO1_FREQ_HI), self.lfo2.get_value()));
        }
        // mod amount, from LFO 2
        let mut mod_amount = k.get(MOD_AMOUNT);
        if k.get(LFO2_MOD_AMOUNT_ACTIVE) > 0.5 {
            mod_amount = sweep(k.get(LFO2_MOD_AMOUNT_LO), k.get(LFO2_MOD_AMOUNT_HI), self.lfo2.get_value());
        }

        let (level_in, level_out) = (k.get(LEVEL_IN), k.get(LEVEL_OUT));
        let listen = k.get(MOD_LISTEN) > 0.5;
        let in_l = in_l * level_in;
        let in_r = in_r * level_in;

        let mod_l = self.mod_l.get_value() * mod_amount;
        let mod_r = self.mod_r.get_value() * mod_amount;
        let proc_l = in_l * mod_l;
        let proc_r = in_r * mod_r;
        let mut out_l = if listen { mod_l } else { proc_l + in_l * (1.0 - mod_amount) };
        let mut out_r = if listen { mod_r } else { proc_r + in_r * (1.0 - mod_amount) };
        out_l *= level_out;
        out_r *= level_out;

        self.activity[0] = cmax(self.activity[0], self.lfo1.get_value() / 2.0 + 0.5);
        self.activity[1] = cmax(self.activity[1], self.lfo2.get_value() / 2.0 + 0.5);

        self.lfo1.advance(1);
        self.lfo2.advance(1);
        self.mod_l.advance(1);
        self.mod_r.advance(1);

        for (m, value) in self.meters.iter_mut().zip([in_l, in_r, out_l, out_r]) {
            m.process(value);
        }
        [out_l, out_r]
    }
}

impl Effect for RingModulator {
    /// The knobs that only set the two sides apart, at the value at which they do nothing: the right modulator's
    /// phase, the detune of the two sides (and its LFO switch)
    const MONO_REST: &'static [(usize, f32)] = &[(MOD_PHASE, 0.0), (MOD_DETUNE, 0.0), (LFO1_MOD_DETUNE_ACTIVE, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // (Calf's per-block `params_changed` and the lights' window: once for a grid cell, at its start, whichever way
        // the host cut its blocks: the sweeps move the modulators' frequencies, and a reset to the knobs' would step in
        // wherever a block began)
        if starts_cell() {
            self.update();
            self.activity = [0.0; 2];
        }
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1]);
        }
        if ends_cell() {
            for m in &mut self.meters {
                m.fall(cell_frames(frames.len()));
            }
        }
    }

    /// Calf's `activate`: the LFOs start at phase 0, and the meters start again
    fn reset(&mut self) {
        self.mod_l.set_phase(0.0);
        self.mod_r.set_phase(0.0);
        self.lfo1.set_phase(0.0);
        self.lfo2.set_phase(0.0);
        self.activity = [0.0; 2];
        let rate = self.rate;
        for m in &mut self.meters {
            *m = Vumeter::new(rate);
        }
    }

    /// The LFOs' phases and the meters go on where they were
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.mod_l.set_phase(old.mod_l.phase);
        self.mod_r.set_phase(old.mod_r.phase);
        self.lfo1.set_phase(old.lfo1.phase);
        self.lfo2.set_phase(old.lfo2.phase);
        self.meters = old.meters;
        self.activity = old.activity;
        true
    }

    /// The live frame: the peaks in (L, R) and out (L, R), then the clip lights in the same order, then the two LFO
    /// lights (1, 2)
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0f32; 10];
        for (i, m) in self.meters.iter().enumerate() {
            v[i] = m.level;
            v[4 + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        v[8] = self.activity[0];
        v[9] = self.activity[1];
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let waves = [
        view.choice("mod_mode", wave_from_key)?,
        view.choice("lfo1_mode", wave_from_key)?,
        view.choice("lfo2_mode", wave_from_key)?,
    ];
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(RingModulator::new(knobs, waves, rate)))
}
