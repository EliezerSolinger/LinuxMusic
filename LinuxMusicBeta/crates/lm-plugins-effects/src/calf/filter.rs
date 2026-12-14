//! Calf Filter: a 12, 24 or 36 dB/oct low-pass or high-pass, a 6, 12 or 18 dB/oct band-pass or band-reject, or an
//! all-pass, of one of 13 RBJ biquad types as the original builds them (up to three sections in series). Its cutoff
//! and resonance glide to the new settings over INERTIA milliseconds, so that a moved knob sweeps the filter instead
//! of clicking.
//!
//! Ported from the Calf Studio Gear C++ (`legado/plugins/LadspaEffect/calf/veal/src/modules_filter.cpp` and the class
//! `filter_audio_module` in `calf/modules_filter.h` (the template `filter_module_with_inertia`); the filter module from
//! `calf/audio_fx.h` and `audio_fx.cpp` (`biquad_filter_module`), the biquads from `calf/biquad.h`, the ramps and the
//! countdown from `calf/inertia.h`; the meters from `calf/vumeter.h`). Copyright (C) 2001-2010 Krzysztof Foltman, Markus
//! Schmidt, Thor Harald Johansen and others.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The signal path, as the original has it:
//! - the cutoff and the resonance are each an exponential ramp (`inertia<exponential_ramp>`) towards their settings,
//!   of INERTIA steps, a step each millisecond: the ramps are counted in the sample rate's thousandth (48 samples at
//!   48 kHz), and the filter is recalculated at each step (from the values the ramps are at); when no ramp is under
//!   way the piece is processed at once;
//! - the input gain (metered in), the filter per side (in double, the sections chained, the float result times the
//!   output gain, metered out and clip-flagged), the states cleaned at the end of each run of samples as the original
//!   does;
//! - the output is the filter's output alone (the mix is the original's: it has none).
//!
//! NOT PORTED: the bypass switch (the rack's). The frequency-response graph is the window's, not the processor's.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `freq` (Hz, 10 to 20000), `res` (linear Q, 0.707 to 32),
//! `inertia` (ms, 5 to 100), `level_in`, `level_out` (linear gains, 1/64 to 64); the choice field `mode` (the 13 types,
//! in Calf's order, keys as the face derives them from Calf's names). The live frame: eight little-endian `f32`: the
//! peaks since the last frame of the four meters (in L, in R, out L, out R: linear), then their clip flags (0 or 1, in
//! the same order), Calf's order of its outputs.
//!
//! Latency: none (the original reports none).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{BiquadFilter, ExpInertia, OncePerN, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-filter";
const KEYS: [&str; 5] = ["freq", "res", "inertia", "level_in", "level_out"];
const FREQ: usize = 0;
const RES: usize = 1;
const INERTIA: usize = 2;
const LEVEL_IN: usize = 3;
const LEVEL_OUT: usize = 4;

/// Calf's filter types, in its order (`biquad_filter_module`'s modes and metadata.cpp's `filter_choices`). The keys are
/// the choices' texts as the face derives them (lower case, each run of other characters one `_`)
const MODE_KEYS: [&str; 13] = [
    "12db_oct_lowpass",
    "24db_oct_lowpass",
    "36db_oct_lowpass",
    "12db_oct_highpass",
    "24db_oct_highpass",
    "36db_oct_highpass",
    "6db_oct_bandpass",
    "12db_oct_bandpass",
    "18db_oct_bandpass",
    "6db_oct_bandreject",
    "12db_oct_bandreject",
    "18db_oct_bandreject",
    "allpass",
];
/// Calf's default: the 12 dB/oct low-pass (metadata.cpp's default 0)
const DEFAULT_MODE: &str = "12db_oct_lowpass";

/// The live frame: eight `f32`s (the four peaks, then the four clip flags)
pub const FRAME_BYTES: usize = 8 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-filter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // the input gain and the output gain (36 dB each) and the resonance's peak (up to about 32 for the sections of a
    // 36 dB/oct filter at Q 32): a level of 64 x 64 x 32 is what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 32.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-filter", 1)
            .param(ParamSpec::new("freq", 10.0, 20_000.0, 2000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("res", 0.707, 32.0, 0.707))
            .param(ParamSpec::new("inertia", 5.0, 100.0, 20.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("level_in", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("level_out", 0.015_625, 64.0, 1.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE)),
    ]
}

/// `dsp::fastf2i_drm`: the nearest integer, ties to the even one
#[inline]
fn round_drm(v: f32) -> i32 {
    v.round_ties_even() as i32
}

struct Filter {
    knobs: Knobs<5>,
    rate: u32,
    mode: usize,
    /// `inertia_cutoff`, `inertia_resonance`: the glides of the two settings (their value is what the filter is set to)
    cutoff: ExpInertia,
    resonance: ExpInertia,
    filter: BiquadFilter,
    /// The countdown to the next recalculation: a thousandth of the sample rate
    timer: OncePerN,
    meters: [Vumeter; 4],
    peaks: [f32; 4],
    clips: [bool; 4],
}

impl Filter {
    fn new(knobs: Knobs<5>, rate: u32, mode: usize) -> Self {
        let mut f = Filter {
            knobs,
            rate,
            mode,
            // the constructor's ramps: 128 steps, starting at 20 (the cutoff and the resonance) and 1 (the gain, which the
            // original never moves)
            cutoff: ExpInertia::new(128, 20.0),
            resonance: ExpInertia::new(128, 20.0),
            filter: BiquadFilter::default(),
            timer: OncePerN::new(rate / 1000),
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            peaks: [0.0; 4],
            clips: [false; 4],
        };
        // `activate`: the settings, the states cleared, the countdown started
        f.params_changed();
        f.filter.reset();
        f.timer = OncePerN::new(rate / 1000);
        f.timer.start();
        f
    }

    /// `filter_audio_module::params_changed`: the two glides take the new targets, and the filter is recalculated
    fn params_changed(&mut self) {
        self.cutoff.set_inertia(self.knobs.target(FREQ));
        self.resonance.set_inertia(self.knobs.target(RES));
        self.calculate_filter();
    }

    /// `filter_module_with_inertia::calculate_filter`: the filter from the glides' current values, the ramps' length set
    /// to the inertia (in steps of a millisecond)
    fn calculate_filter(&mut self) {
        let inertia = round_drm(self.knobs.target(INERTIA));
        if inertia != self.cutoff.length() {
            self.cutoff.set_length(inertia);
            self.resonance.set_length(inertia);
        }
        // the gain is the original's constant 1
        self.filter.calculate_filter(self.cutoff.value, self.resonance.value, self.mode, self.rate, 1.0);
    }

    /// `on_timer`: one step of each glide, then the filter from them
    fn on_timer(&mut self) {
        self.cutoff.step();
        self.resonance.step();
        self.calculate_filter();
    }
}

impl Effect for Filter {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        self.params_changed();
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let total = frames.len();
        let mut offset = 0;
        while offset < total {
            let mut numnow = total - offset;
            // while a glide is under way, the piece ends where the countdown does
            if self.cutoff.active() || self.resonance.active() {
                numnow = self.timer.get(numnow as u32) as usize;
            }
            let lvl_in = self.knobs.get(LEVEL_IN);
            let lvl_out = self.knobs.get(LEVEL_OUT);
            for frame in &mut frames[offset..offset + numnow] {
                let in_l = frame[0] * lvl_in;
                let in_r = frame[1] * lvl_in;
                let out_l = self.filter.process(0, frame[0], lvl_in, lvl_out);
                let out_r = self.filter.process(1, frame[1], lvl_in, lvl_out);
                frame[0] = out_l;
                frame[1] = out_r;
                let measured = [in_l, in_r, out_l, out_r];
                for (i, v) in measured.iter().enumerate() {
                    self.meters[i].process(*v);
                    if self.meters[i].level > self.peaks[i] {
                        self.peaks[i] = self.meters[i].level;
                    }
                    if self.meters[i].clip > 0.0 {
                        self.clips[i] = true;
                    }
                }
            }
            self.filter.sanitize();
            if self.timer.elapsed() {
                self.on_timer();
            }
            offset += numnow;
        }
        for m in &mut self.meters {
            m.fall(total);
        }
    }

    fn reset(&mut self) {
        self.filter.reset();
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the sound: the states, the glides where they are, the countdown and the meters; the settings are this one's
        self.filter.take_states(&old.filter);
        self.cutoff = old.cutoff;
        self.resonance = old.resonance;
        self.timer = old.timer;
        self.meters = old.meters;
        // a setting that moved starts its glide from where the sound is now
        self.params_changed();
        true
    }

    /// The live frame: the peaks in (L, R) and out (L, R) since the last frame, then the clip flags in the same order
    fn display(&mut self, frame: &mut [u8]) {
        let values = [
            self.peaks[0],
            self.peaks[1],
            self.peaks[2],
            self.peaks[3],
            f32::from(u8::from(self.clips[0])),
            f32::from(u8::from(self.clips[1])),
            f32::from(u8::from(self.clips[2])),
            f32::from(u8::from(self.clips[3])),
        ];
        put_f32s(frame, &values);
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", |k| MODE_KEYS.iter().position(|x| *x == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Filter::new(knobs, rate, mode)))
}
