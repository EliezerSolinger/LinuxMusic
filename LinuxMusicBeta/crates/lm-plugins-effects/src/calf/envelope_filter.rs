//! Calf Envelope Filter: a filter whose cutoff follows the loudness of the sound. A follower measures the peak of the two
//! sides (times the activation gain) and moves the cutoff between LOWER and UPPER on a logarithmic scale, the RESPONSE
//! shaping how the envelope maps to it; the filter (one of 13 RBJ biquad types, up to three sections) is recomputed
//! whenever the envelope moves.
//!
//! Ported from the Calf Studio Gear C++ (`legado/plugins/LadspaEffect/calf/veal/src/modules_filter.cpp` and the class
//! `envelopefilter_audio_module` in `calf/modules_filter.h`; the biquads from `calf/audio_fx.cpp` and `calf/biquad.h`;
//! the meters from `calf/vumeter.h`). Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen
//! and others. The unit is by Markus Schmidt.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The signal path, as the original has it:
//! - the detector: the peak of the two sides times ACTIVATION (`gain`), followed with an attack and a release (the
//!   coefficients of Calf's `exp(log(0.01) / (ms * rate * 0.001))`, per sample);
//! - the cutoff from the envelope: `10^(log10(lower) + (log10(upper) - log10(lower)) * env^(2^(-2 * response)))`, held
//!   within LOWER and UPPER in either order; the filter is recomputed each sample the envelope moves;
//! - the input gain on both sides (metered in), the filter (per side, in double, the sections chained as the original
//!   chains them: the states sanitised after each sample), and the mix of the filtered signal with the input (the
//!   input gain applied), then the output gain (metered and clip-flagged out).
//!
//! The filter types are Calf's (`mode`, a choice field): 12, 24 and 36 dB/oct low- and high-pass, 6, 12 and 18 dB/oct
//! band-pass and band-reject, and the all-pass. Q (RES) is the RBJ resonance, spread over the sections as the original
//! spreads it.
//!
//! The SIDECHAIN input: the effect has a stereo key input (`sidechain`, the mixer's sidechain menus send to it).
//! With `sidechain_enable` on and a send routed to it, the detector listens to the key's peak (times ACTIVATION, the
//! key is not scaled by the input gain, as in the original); with it off, or with nothing routed, to the signal.
//! (Calf's own host would feed silence to an unconnected key; here nothing routed means the signal.) The bypass
//! switch is the rack's (not ported). The frequency-response graph is the window's, not the processor's.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `level_in`, `level_out`, `gain` (linear gains, 1/64 to 64),
//! `mix` (0 to 1), `res` (linear Q, 0.707 to 32), `attack`, `release` (ms), `upper`, `lower` (Hz), `response` (-1 to 1);
//! `sidechain_enable` (0 or 1); the choice field `mode` (the 13 types, in Calf's order). The live frame: eight
//! little-endian `f32`: the peaks since the last frame of the four meters (in L, in R, out L, out R: linear), then their
//! clip flags (0 or 1, in the same order).
//!
//! Latency: none (the original reports none).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports, starts_step};

pub const ID: &str = "calf-envelopefilter";
const KEYS: [&str; 11] = [
    "level_in",
    "level_out",
    "mix",
    "res",
    "attack",
    "release",
    "upper",
    "lower",
    "gain",
    "sidechain_enable",
    "response",
];
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const MIX: usize = 2;
const RES: usize = 3;
const ATTACK: usize = 4;
const RELEASE: usize = 5;
const UPPER: usize = 6;
const LOWER: usize = 7;
const GAIN: usize = 8;
const SIDECHAIN_ENABLE: usize = 9;
const RESPONSE: usize = 10;

/// Calf's filter types, in its order (`biquad_filter_module::mode_*`, metadata.cpp's `filter_choices`)
const MODE_KEYS: [&str; 13] = [
    "12db_lp", "24db_lp", "36db_lp", "12db_hp", "24db_hp", "36db_hp", "6db_bp", "12db_bp", "18db_bp", "6db_br", "12db_br",
    "18db_br", "allpass",
];
/// Calf's default: the 12 dB/oct band-pass (metadata.cpp's default 7)
const DEFAULT_MODE: &str = "12db_bp";

/// The live frame: eight `f32`s (the four peaks, then the four clip flags)
pub const FRAME_BYTES: usize = 8 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-envelopefilter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The input gain and the output gain (36 dB each), the activation (36 dB) and a resonance of 32 at the top of its
    // range: a level of 64 x 64 x 64 is what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-envelopefilter", 1)
            .param(ParamSpec::new("level_in", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("level_out", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("mix", 0.0, 1.0, 0.85))
            .param(ParamSpec::new("res", 0.707, 32.0, 2.0))
            .param(ParamSpec::new("attack", 1.0, 500.0, 20.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("release", 10.0, 5000.0, 200.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("upper", 10.0, 20_000.0, 3000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("lower", 10.0, 20_000.0, 80.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("gain", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("sidechain_enable", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("response", -1.0, 1.0, 0.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE)),
    ]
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

/// `dsp::sanitize` (double): a value under 2^-24 is zero
#[inline]
fn sanitize(v: f64) -> f64 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

#[inline]
fn sanitize_f(v: f32) -> f32 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

/// `envelopefilter`'s attack or release coefficient: `exp(log(0.01) / (ms * rate * 0.001))`, the product in float as
/// the original forms it
fn time_coef(ms: f32, rate: u32) -> f32 {
    let den = f64::from(ms * rate as f32) * 0.001;
    (0.01f64.ln() / den).exp() as f32
}

/// Biquad coefficients (`biquad_coeffs`), in double
#[derive(Clone, Copy, Debug, Default)]
struct Coefs {
    a0: f64,
    a1: f64,
    a2: f64,
    b1: f64,
    b2: f64,
}

/// `set_lp_rbj` (float arguments, as the original takes them)
fn rbj_lp(fc: f32, q: f32, sr: f32, gain: f32) -> Coefs {
    let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(sr);
    let sn = omega.sin();
    let cs = omega.cos();
    let alpha = sn / f64::from(2.0f32 * q);
    let inv = 1.0 / (1.0 + alpha);
    let a0 = f64::from(gain) * inv * (1.0 - cs) * 0.5;
    Coefs { a0, a1: a0 + a0, a2: a0, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
}

/// `set_hp_rbj` (float arguments)
fn rbj_hp(fc: f32, q: f32, esr: f32, gain: f32) -> Coefs {
    let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(esr);
    let sn = omega.sin();
    let cs = omega.cos();
    let alpha = sn / f64::from(2.0f32 * q);
    let inv = 1.0 / (1.0 + alpha);
    let a0 = f64::from(gain) * inv * (1.0 + cs) / 2.0;
    Coefs { a0, a1: -2.0 * a0, a2: a0, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
}

/// `set_bp_rbj` (double arguments: the original passes the Q unrounded)
fn rbj_bp(fc: f64, q: f64, esr: f64, gain: f64) -> Coefs {
    let omega = 2.0 * std::f64::consts::PI * fc / esr;
    let sn = omega.sin();
    let cs = omega.cos();
    let alpha = sn / (2.0 * q);
    let inv = 1.0 / (1.0 + alpha);
    Coefs {
        a0: gain * inv * alpha,
        a1: 0.0,
        a2: -gain * inv * alpha,
        b1: -2.0 * cs * inv,
        b2: (1.0 - alpha) * inv,
    }
}

/// `set_br_rbj` (double arguments)
fn rbj_br(fc: f64, q: f64, esr: f64, gain: f64) -> Coefs {
    let omega = 2.0 * std::f64::consts::PI * fc / esr;
    let sn = omega.sin();
    let cs = omega.cos();
    let alpha = sn / (2.0 * q);
    let inv = 1.0 / (1.0 + alpha);
    Coefs {
        a0: gain * inv,
        a1: -gain * inv * 2.0 * cs,
        a2: gain * inv,
        b1: -2.0 * cs * inv,
        b2: (1.0 - alpha) * inv,
    }
}

/// `set_allpass(freq, 1, sr)`: Calf's own (the prewarped bilinear form), with the frequency held under 0.49 sr
fn allpass(freq: f32, sr: f32) -> Coefs {
    let mut f = freq;
    if f64::from(f) > f64::from(sr) * 0.49 {
        f = (f64::from(sr) * 0.49) as f32;
    }
    let a = (std::f64::consts::PI * f64::from(f) / f64::from(sr)).tan();
    let q = 1.0f64;
    let aa0 = a * a + q * q;
    let aa1 = -2.0 * a;
    let aa2 = 1.0;
    let ab0 = a * a + q * q;
    let ab1 = 2.0 * a;
    let ab2 = 1.0;
    let k = 1.0 / (ab0 + ab1 + ab2);
    Coefs {
        a0: (aa0 + aa1 + aa2) * k,
        a1: 2.0 * (aa0 - aa2) * k,
        a2: (aa0 - aa1 + aa2) * k,
        b1: 2.0 * (ab0 - ab2) * k,
        b2: (ab0 - ab1 + ab2) * k,
    }
}

/// `pow(q, 1.0 / order)`, rounded to float where the original's parameter is one
fn root_q(q: f32, order: usize) -> f32 {
    f64::from(q).powf(1.0 / order as f64) as f32
}

/// `biquad_d1`: direct form I, four state variables, in double
#[derive(Clone, Copy, Debug, Default)]
struct Section {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Section {
    #[inline]
    fn process(&mut self, c: &Coefs, input: f64) -> f64 {
        let out = input * c.a0 + self.x1 * c.a1 + self.x2 * c.a2 - self.y1 * c.b1 - self.y2 * c.b2;
        self.x2 = self.x1;
        self.y2 = self.y1;
        self.x1 = input;
        self.y1 = out;
        out
    }

    #[inline]
    fn sanitize(&mut self) {
        self.x1 = sanitize(self.x1);
        self.y1 = sanitize(self.y1);
        self.x2 = sanitize(self.x2);
        self.y2 = sanitize(self.y2);
    }
}

/// `biquad_filter_module`: the type's sections (1 to 3, all with one set of coefficients), for each side
#[derive(Clone, Copy, Debug)]
struct Filter {
    c: Coefs,
    order: usize,
    left: [Section; 3],
    right: [Section; 3],
}

impl Default for Filter {
    fn default() -> Self {
        Self { c: Coefs::default(), order: 0, left: [Section::default(); 3], right: [Section::default(); 3] }
    }
}

impl Filter {
    /// `biquad_filter_module::calculate_filter` with its gain of 1
    fn calculate(&mut self, freq: f32, q: f32, mode: usize, rate: u32) {
        let sr = rate as f32;
        let (c, order) = match mode {
            0..=2 => {
                let order = mode + 1;
                (rbj_lp(freq, root_q(q, order), sr, 1.0), order)
            }
            3..=5 => {
                let order = mode - 2;
                (rbj_hp(freq, root_q(q, order), sr, 1.0), order)
            }
            6..=8 => {
                let order = mode - 5;
                (rbj_bp(f64::from(freq), f64::from(q).powf(1.0 / order as f64), f64::from(rate), 1.0), order)
            }
            9..=11 => {
                let order = mode - 8;
                (rbj_br(f64::from(freq), order as f64 * 0.1 * f64::from(q), f64::from(rate), 1.0), order)
            }
            _ => (allpass(freq, sr), 3),
        };
        self.c = c;
        self.order = order;
    }

    /// `process_channel` for one sample (the original calls it per sample, with the sections sanitised after it)
    #[inline]
    fn process(&mut self, side: usize, x: f32) -> f32 {
        let sections = if side == 0 { &mut self.left } else { &mut self.right };
        let c = self.c;
        let mut v = f64::from(x);
        for s in sections[..self.order].iter_mut() {
            v = s.process(&c, v);
        }
        for s in sections[..self.order].iter_mut() {
            s.sanitize();
        }
        v as f32
    }

    fn reset(&mut self) {
        self.left = [Section::default(); 3];
        self.right = [Section::default(); 3];
    }
}

/// `dsp::vumeter`: a peak meter with a clip flag, as the original's (the falloff is per call, the clip per 3 samples)
#[derive(Clone, Copy, Debug)]
struct VuMeter {
    level: f32,
    clip: f32,
    count_over: i32,
    falloff: f32,
}

impl VuMeter {
    fn new(rate: u32) -> Self {
        // 20 dB in one second
        let falloff = 0.1f64.powf(1.0 / f64::from(rate)) as f32;
        Self { level: 0.0, clip: 0.0, count_over: 0, falloff }
    }

    #[inline]
    fn process(&mut self, value: f32) {
        let v = value.abs();
        self.level = if self.level < v { v } else { self.level };
        if self.level > 1.0 {
            self.count_over += 1;
        } else {
            self.count_over = 0;
        }
        if self.count_over >= 3 {
            self.clip = 1.0;
        }
    }

    fn fall(&mut self, len: usize) {
        self.level = sanitize_f((f64::from(self.level) * f64::from(self.falloff).powf(len as f64)) as f32);
        self.clip = sanitize_f((f64::from(self.clip) * f64::from(self.falloff).powf(len as f64)) as f32);
    }

    fn clear(&mut self) {
        self.level = 0.0;
        self.clip = 0.0;
        self.count_over = 0;
    }
}

struct EnvelopeFilter {
    knobs: Knobs<11>,
    rate: u32,
    mode: usize,
    filter: Filter,
    envelope: f32,
    envelope_old: f32,
    attack: f32,
    release: f32,
    attack_old: f32,
    release_old: f32,
    q_old: f32,
    upper: f32,
    upper_old: f32,
    lower: f32,
    lower_old: f32,
    gain_old: f32,
    coefa: f32,
    coefb: f32,
    meters: [VuMeter; 4],
    peaks: [f32; 4],
    clips: [bool; 4],
}

impl EnvelopeFilter {
    fn new(knobs: Knobs<11>, rate: u32, mode: usize) -> Self {
        let mut e = Self {
            knobs,
            rate,
            mode,
            filter: Filter::default(),
            envelope: 0.0,
            envelope_old: 0.0,
            attack: -1.0,
            release: -1.0,
            attack_old: -1.0,
            release_old: -1.0,
            q_old: 0.0,
            upper: 10.0,
            upper_old: 0.0,
            lower: 10.0,
            lower_old: 0.0,
            gain_old: 0.0,
            coefa: 0.0,
            coefb: 0.0,
            meters: [VuMeter::new(rate); 4],
            peaks: [0.0; 4],
            clips: [false; 4],
        };
        e.params_changed();
        e.calc_filter();
        e
    }

    /// `envelopefilter_audio_module::params_changed`: each setting that moved takes its derived constants (the
    /// coefficients, the filter), in the original's order
    fn params_changed(&mut self) {
        let k = self.knobs;
        let attack_ms = k.get(ATTACK);
        if attack_ms != self.attack_old {
            self.attack_old = attack_ms;
            self.attack = time_coef(attack_ms, self.rate);
        }
        let release_ms = k.get(RELEASE);
        if release_ms != self.release_old {
            self.release_old = release_ms;
            self.release = time_coef(release_ms, self.rate);
        }
        let q = k.get(RES);
        if q != self.q_old {
            self.q_old = q;
            self.calc_filter();
        }
        let upper = k.get(UPPER);
        if upper != self.upper_old {
            self.upper = upper;
            self.upper_old = upper;
            self.calc_coef();
            self.calc_filter();
        }
        let lower = k.get(LOWER);
        if lower != self.lower_old {
            self.lower = lower;
            self.lower_old = lower;
            self.calc_coef();
            self.calc_filter();
        }
        let gain = k.get(GAIN);
        if gain != self.gain_old {
            self.gain_old = gain;
            self.calc_filter();
        }
    }

    fn calc_coef(&mut self) {
        self.coefa = self.upper.log10() - self.lower.log10();
        self.coefb = self.lower.log10();
    }

    fn calc_filter(&mut self) {
        let freq = self.get_freq(self.envelope);
        let q = self.knobs.get(RES);
        self.filter.calculate(freq, q, self.mode, self.rate);
    }

    /// `get_freq`: the cutoff for an envelope, on the log scale between the two ends, the response shaping the curve
    fn get_freq(&self, envelope: f32) -> f32 {
        let diff = self.upper - self.lower;
        let response = self.knobs.get(RESPONSE);
        // (pow(2, float) is the double overload in the original)
        let shape = 2.0f64.powf(f64::from(response * -2.0));
        let env = f64::from(envelope).powf(shape) as f32;
        let freq = 10.0f64.powf(f64::from(self.coefa * env + self.coefb)) as f32;
        if diff < 0.0 {
            cmax(self.upper, cmin(self.lower, freq))
        } else {
            cmin(self.upper, cmax(self.lower, freq))
        }
    }
}

impl Effect for EnvelopeFilter {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        self.params_changed();
    }

    const SIDECHAIN: bool = true;

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        // the detector listens to the key when the switch is on and a key is routed
        let key = key.filter(|_| self.knobs.on(SIDECHAIN_ENABLE));
        // (the settings' derived constants follow the glided knobs)
        if self.knobs.any_moving() && starts_step() {
            self.params_changed();
        }
        for (i, frame) in frames.iter_mut().enumerate() {
            // the detector: the peak of the two sides (of the key), times the activation gain
            let heard = key.map_or(*frame, |k| k[i]);
            let level = cmax(heard[0].abs(), heard[1].abs()) * self.knobs.get(GAIN);
            let coef = if level > self.envelope { self.attack } else { self.release };
            self.envelope = cmin(1.0, coef * (self.envelope - level) + level);
            if self.envelope != self.envelope_old {
                self.envelope_old = self.envelope;
                self.calc_filter();
            }

            let level_in = self.knobs.get(LEVEL_IN);
            let level_out = self.knobs.get(LEVEL_OUT);
            let mix = self.knobs.get(MIX);
            let in_l = frame[0] * level_in;
            let in_r = frame[1] * level_in;
            let filtered_l = self.filter.process(0, in_l);
            let filtered_r = self.filter.process(1, in_r);
            let out_l = (filtered_l * mix + in_l * (mix * -1.0 + 1.0)) * level_out;
            let out_r = (filtered_r * mix + in_r * (mix * -1.0 + 1.0)) * level_out;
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
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.envelope = 0.0;
        self.envelope_old = 0.0;
        self.filter.reset();
        self.calc_filter();
        for m in &mut self.meters {
            m.clear();
        }
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.envelope = old.envelope;
        self.envelope_old = old.envelope_old;
        self.filter.left = old.filter.left;
        self.filter.right = old.filter.right;
        self.meters = old.meters;
        // the cutoff of the adopted envelope, with the new settings
        self.calc_filter();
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
    EffectProcessor::build(cx, || Ok(EnvelopeFilter::new(knobs, rate, mode)))
}
