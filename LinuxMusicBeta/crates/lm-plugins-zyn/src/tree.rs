//! The state tree of `plugin:zyn` (docs/zyn-architecture.md, section 3): the typed parameters of `lm-zyn`
//! ([`lm_zyn::params`]) as nested nodes with their schemas, in both directions ([`Tree`] <-> `lm_state::Value`), and a
//! path reflection ([`Reflect`]) the macros use to move a parameter by its path (`items.0.add.global.filter.freq`).
//!
//! Every integer keeps the original's 0..127 meaning and range. One table per type ([`Spec`]) lists its scalar and
//! array fields once; the schema, the two conversions and the reflection are made from it, so they cannot disagree.
//! Enumerations with a few named choices (kit mode, effect kind, filter category, PAD mode, FM mode, voice kind, LFO
//! shape, macro curve) are `Choice` fields with permanent keys; the families the face names by index (base functions,
//! waveshapers, filter types, detune types...) stay integers.

use std::sync::LazyLock;

use lm_state::{FieldKind, FieldSpec, Value};
use lm_zyn::envelope::EnvelopeParams;
use lm_zyn::filter::{FilterParams, FormantPar};
use lm_zyn::fx::EffectParams;
use lm_zyn::lfo::LfoParams;
use lm_zyn::oscil::OscilParams;
use lm_zyn::params::*;
use lm_zyn::resonance::Resonance;
use lm_zyn::xiz::Customs;
use lm_zyn::{FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS, MAX_AD_HARMONICS, MAX_ENVELOPE_POINTS, N_RES_POINTS};

// ---- the field tables ----------------------------------------------------------------------------------------------

/// A number a typed field can be read and written as
pub trait Sc: Copy {
    fn to_f(self) -> f64;
    fn from_f(v: f64) -> Self;
}

macro_rules! sc_int {
    ($($t:ty),*) => {$(
        impl Sc for $t {
            fn to_f(self) -> f64 { self as f64 }
            fn from_f(v: f64) -> Self { v.round().clamp(<$t>::MIN as f64, <$t>::MAX as f64) as $t }
        }
    )*};
}
sc_int!(u8, u16, i8);

impl Sc for bool {
    fn to_f(self) -> f64 {
        f64::from(u8::from(self))
    }

    fn from_f(v: f64) -> Self {
        v >= 0.5
    }
}

impl Sc for f32 {
    fn to_f(self) -> f64 {
        f64::from(self)
    }

    fn from_f(v: f64) -> Self {
        v as f32
    }
}

#[derive(Clone, Copy)]
#[allow(missing_debug_implementations)]
pub enum K {
    B,
    I(i64, i64),
    R(f64, f64),
    C(&'static [&'static str]),
}

#[allow(missing_debug_implementations)]
pub struct S<T: 'static> {
    pub key: &'static str,
    pub k: K,
    pub get: fn(&T) -> f64,
    pub set: fn(&mut T, f64),
}

#[allow(missing_debug_implementations)]
pub struct A<T: 'static> {
    pub key: &'static str,
    pub len: usize,
    pub min: i64,
    pub max: i64,
    pub get: fn(&T, usize) -> f64,
    pub set: fn(&mut T, usize, f64),
}

#[allow(missing_debug_implementations)]
pub struct Spec<T: 'static> {
    pub s: Vec<S<T>>,
    pub a: Vec<A<T>>,
}

macro_rules! b {
    ($k:literal, $f:ident) => {
        S { key: $k, k: K::B, get: |t| t.$f.to_f(), set: |t, v| t.$f = Sc::from_f(v) }
    };
}
macro_rules! i {
    ($k:literal, $f:ident, $lo:expr, $hi:expr) => {
        S { key: $k, k: K::I($lo, $hi), get: |t| t.$f.to_f(), set: |t, v| t.$f = Sc::from_f(v) }
    };
}
macro_rules! r {
    ($k:literal, $f:ident, $lo:expr, $hi:expr) => {
        S { key: $k, k: K::R($lo, $hi), get: |t| t.$f.to_f(), set: |t, v| t.$f = Sc::from_f(v) }
    };
}
macro_rules! c {
    ($k:literal, $f:ident, $keys:expr) => {
        S { key: $k, k: K::C($keys), get: |t| t.$f.to_f(), set: |t, v| t.$f = Sc::from_f(v) }
    };
}
macro_rules! arr {
    ($k:literal, $f:ident, $len:expr, $lo:expr, $hi:expr) => {
        A { key: $k, len: $len, min: $lo, max: $hi, get: |t, i| t.$f[i].to_f(), set: |t, i, v| t.$f[i] = Sc::from_f(v) }
    };
}

pub const LFO_TYPES: &[&str] = &["sine", "triangle", "square", "ramp_up", "ramp_down", "exp_down_1", "exp_down_2"];
pub const FILTER_CATEGORIES: &[&str] = &["analog", "formant", "state_variable"];
pub const FM_MODES: &[&str] = &["off", "morph", "ring", "phase", "frequency", "pitch"];
pub const VOICE_KINDS: &[&str] = &["sound", "noise_white", "noise_pink"];
pub const PAD_MODES: &[&str] = &["bandwidth", "discrete", "continuous"];
pub const KIT_MODES: &[&str] = &["off", "multi", "single"];
pub const EFFECT_KINDS: &[&str] = &["none", "reverb", "echo", "chorus", "phaser", "alienwah", "distortion", "eq", "dynamic_filter"];
pub const CURVES: &[&str] = &["linear", "exp", "log", "s"];
pub const SUB_STARTS: &[&str] = &["zero", "random", "ones"];

fn env_spec() -> Spec<EnvelopeParams> {
    Spec {
        s: vec![
            b!("free_mode", freemode),
            i!("points", envpoints, 0, MAX_ENVELOPE_POINTS as i64),
            i!("sustain", envsustain, 0, 127),
            i!("stretch", envstretch, 0, 127),
            b!("forced_release", forcedrelease),
            b!("linear", linearenvelope),
            i!("mode", envmode, 1, 5),
            i!("a_dt", a_dt, 0, 127),
            i!("d_dt", d_dt, 0, 127),
            i!("r_dt", r_dt, 0, 127),
            i!("a_val", a_val, 0, 127),
            i!("d_val", d_val, 0, 127),
            i!("s_val", s_val, 0, 127),
            i!("r_val", r_val, 0, 127),
        ],
        a: vec![
            arr!("point_dt", envdt, MAX_ENVELOPE_POINTS, 0, 127),
            arr!("point_val", envval, MAX_ENVELOPE_POINTS, 0, 127),
        ],
    }
}

fn lfo_spec() -> Spec<LfoParams> {
    Spec {
        s: vec![
            r!("freq", freq, 0.0, 1.0),
            i!("intensity", intensity, 0, 127),
            i!("start_phase", startphase, 0, 127),
            c!("shape", lfotype, LFO_TYPES),
            i!("randomness", randomness, 0, 127),
            i!("freq_random", freqrand, 0, 127),
            i!("delay", delay, 0, 127),
            i!("stretch", stretch, 0, 127),
            b!("continuous", continuous),
            i!("use", fel, 0, 2),
        ],
        a: vec![],
    }
}

fn filter_spec() -> Spec<FilterParams> {
    Spec {
        s: vec![
            c!("category", category, FILTER_CATEGORIES),
            i!("type", ftype, 0, 8),
            i!("freq", freq, 0, 127),
            i!("q", q, 0, 127),
            i!("stages", stages, 0, 4),
            i!("freq_track", freqtrack, 0, 127),
            i!("gain", gain, 0, 127),
            i!("num_formants", numformants, 1, FF_MAX_FORMANTS as i64),
            i!("formant_slowness", formantslowness, 0, 127),
            i!("sequence_size", sequencesize, 1, FF_MAX_SEQUENCE as i64),
            i!("sequence_stretch", sequencestretch, 0, 127),
            b!("sequence_reversed", sequencereversed),
            i!("center_freq", centerfreq, 0, 127),
            i!("octaves_freq", octavesfreq, 0, 127),
            i!("vowel_clearness", vowelclearness, 0, 127),
        ],
        a: vec![
            arr!("sequence", sequence, FF_MAX_SEQUENCE, 0, FF_MAX_VOWELS as i64 - 1),
            A {
                key: "vowel_freq",
                len: FF_MAX_VOWELS * FF_MAX_FORMANTS,
                min: 0,
                max: 127,
                get: |t, i| f64::from(t.vowels[i / FF_MAX_FORMANTS][i % FF_MAX_FORMANTS].freq),
                set: |t, i, v| t.vowels[i / FF_MAX_FORMANTS][i % FF_MAX_FORMANTS].freq = Sc::from_f(v),
            },
            A {
                key: "vowel_amp",
                len: FF_MAX_VOWELS * FF_MAX_FORMANTS,
                min: 0,
                max: 127,
                get: |t, i| f64::from(t.vowels[i / FF_MAX_FORMANTS][i % FF_MAX_FORMANTS].amp),
                set: |t, i, v| t.vowels[i / FF_MAX_FORMANTS][i % FF_MAX_FORMANTS].amp = Sc::from_f(v),
            },
            A {
                key: "vowel_q",
                len: FF_MAX_VOWELS * FF_MAX_FORMANTS,
                min: 0,
                max: 127,
                get: |t, i| f64::from(t.vowels[i / FF_MAX_FORMANTS][i % FF_MAX_FORMANTS].q),
                set: |t, i, v| t.vowels[i / FF_MAX_FORMANTS][i % FF_MAX_FORMANTS].q = Sc::from_f(v),
            },
        ],
    }
}

fn resonance_spec() -> Spec<Resonance> {
    Spec {
        s: vec![
            b!("enabled", enabled),
            i!("max_db", max_db, 0, 127),
            i!("center_freq", center_freq, 0, 127),
            i!("octaves_freq", octaves_freq, 0, 127),
            b!("protect_fundamental", protect_fundamental),
        ],
        a: vec![arr!("points", points, N_RES_POINTS, 0, 127)],
    }
}

fn oscil_spec() -> Spec<OscilParams> {
    Spec {
        s: vec![
            i!("harmonic_mag_type", hmagtype, 0, 4),
            i!("base_function", base_func, 0, 127),
            i!("base_function_par", base_par, 0, 127),
            i!("base_mod", base_mod, 0, 3),
            i!("modulation", modulation, 0, 3),
            i!("waveshaping_function", waveshaping_func, 0, 14),
            i!("waveshaping", waveshaping, 0, 127),
            i!("filter_type", filter_type, 0, 13),
            i!("filter_par1", filter_par1, 0, 127),
            i!("filter_par2", filter_par2, 0, 127),
            b!("filter_before_waveshaping", filter_before_ws),
            i!("spectrum_adjust_type", sa_type, 0, 3),
            i!("spectrum_adjust_par", sa_par, 0, 127),
            i!("phase_random", rand, 0, 127),
            i!("amp_random_type", amprand_type, 0, 2),
            i!("amp_random_power", amprand_power, 0, 127),
            i!("harmonic_shift", harmonic_shift, -64, 64),
            b!("harmonic_shift_first", harmonic_shift_first),
            i!("adaptive", adaptive, 0, 127),
            i!("adaptive_power", adaptive_power, 0, 200),
            i!("adaptive_base_freq", adaptive_basefreq, 0, 255),
            i!("adaptive_par", adaptive_par, 0, 127),
        ],
        a: vec![
            arr!("harmonic_mag", hmag, MAX_AD_HARMONICS, 0, 127),
            arr!("harmonic_phase", hphase, MAX_AD_HARMONICS, 0, 127),
            arr!("base_mod_par", base_mod_par, 3, 0, 127),
            arr!("mod_par", mod_par, 3, 0, 127),
        ],
    }
}

fn global_spec() -> Spec<Global> {
    Spec {
        s: vec![
            b!("stereo", stereo),
            i!("volume", volume, 0, 127),
            i!("panning", panning, 0, 127),
            i!("amp_velocity_sense", amp_vel_sense, 0, 127),
            i!("punch_strength", punch_strength, 0, 127),
            i!("punch_time", punch_time, 0, 127),
            i!("punch_stretch", punch_stretch, 0, 127),
            i!("punch_velocity_sense", punch_vel_sense, 0, 127),
            b!("harmonic_random_grouping", hrandgrouping),
            i!("detune", detune, 0, 16383),
            i!("coarse_detune", coarse_detune, 0, 16383),
            i!("detune_type", detune_type, 0, 4),
            i!("bandwidth", bandwidth, 0, 127),
            i!("filter_velocity_scale", filter_vel_scale, 0, 127),
            i!("filter_velocity_func", filter_vel_func, 0, 127),
        ],
        a: vec![],
    }
}

fn voice_spec() -> Spec<AddVoice> {
    Spec {
        s: vec![
            b!("enabled", enabled),
            c!("kind", kind, VOICE_KINDS),
            i!("unison_size", unison_size, 1, 50),
            i!("unison_frequency_spread", unison_frequency_spread, 0, 127),
            i!("unison_stereo_spread", unison_stereo_spread, 0, 127),
            i!("unison_vibrato", unison_vibrato, 0, 127),
            i!("unison_vibrato_speed", unison_vibrato_speed, 0, 127),
            i!("unison_invert_phase", unison_invert_phase, 0, 127),
            i!("unison_phase_randomness", unison_phase_randomness, 0, 127),
            i!("delay", delay, 0, 127),
            b!("resonance", resonance),
            i!("ext_oscil", ext_oscil, -1, 6),
            i!("ext_fm_oscil", ext_fm_oscil, -1, 6),
            i!("oscil_phase", oscil_phase, 0, 127),
            i!("fm_oscil_phase", fm_oscil_phase, 0, 127),
            b!("filter_enabled", filter_enabled),
            b!("filter_bypass", filter_bypass),
            c!("fm_mode", fm_enabled, FM_MODES),
            i!("panning", panning, 0, 127),
            i!("volume", volume, 0, 127),
            b!("volume_minus", volume_minus),
            i!("amp_velocity_sense", amp_vel_sense, 0, 127),
            b!("amp_env_enabled", amp_env_enabled),
            b!("amp_lfo_enabled", amp_lfo_enabled),
            b!("fixed_freq", fixed_freq),
            i!("fixed_freq_et", fixed_freq_et, 0, 127),
            i!("detune", detune, 0, 16383),
            i!("coarse_detune", coarse_detune, 0, 16383),
            i!("detune_type", detune_type, 0, 4),
            b!("freq_env_enabled", freq_env_enabled),
            b!("freq_lfo_enabled", freq_lfo_enabled),
            b!("filter_env_enabled", filter_env_enabled),
            b!("filter_lfo_enabled", filter_lfo_enabled),
            i!("fm_voice", fm_voice, -1, 6),
            i!("fm_volume", fm_volume, 0, 127),
            i!("fm_volume_damp", fm_volume_damp, 0, 127),
            i!("fm_velocity_sense", fm_vel_sense, 0, 127),
            i!("fm_detune", fm_detune, 0, 16383),
            i!("fm_coarse_detune", fm_coarse_detune, 0, 16383),
            i!("fm_detune_type", fm_detune_type, 0, 4),
            b!("fm_freq_env_enabled", fm_freq_env_enabled),
            b!("fm_amp_env_enabled", fm_amp_env_enabled),
        ],
        a: vec![],
    }
}

fn sub_spec() -> Spec<SubParams> {
    Spec {
        s: vec![
            i!("volume", volume, 0, 127),
            i!("panning", panning, 0, 127),
            i!("amp_velocity_sense", amp_vel_sense, 0, 127),
            b!("fixed_freq", fixed_freq),
            i!("fixed_freq_et", fixed_freq_et, 0, 127),
            i!("num_stages", num_stages, 1, 5),
            i!("bandwidth", bandwidth, 0, 127),
            i!("harmonic_mag_type", hmag_type, 0, 4),
            i!("bandwidth_scale", bw_scale, 0, 127),
            b!("stereo", stereo),
            c!("start", start, SUB_STARTS),
            i!("detune", detune, 0, 16383),
            i!("coarse_detune", coarse_detune, 0, 16383),
            i!("detune_type", detune_type, 0, 4),
            b!("freq_env_enabled", freq_env_enabled),
            b!("bandwidth_env_enabled", bandwidth_env_enabled),
            b!("filter_enabled", filter_enabled),
            i!("filter_velocity_scale", filter_vel_scale, 0, 127),
            i!("filter_velocity_func", filter_vel_func, 0, 127),
        ],
        a: vec![
            arr!("overtone_spread", spread, 4, 0, 255),
            arr!("harmonic_mag", hmag, MAX_SUB_HARMONICS, 0, 127),
            arr!("harmonic_relbw", hrelbw, MAX_SUB_HARMONICS, 0, 127),
        ],
    }
}

fn profile_spec() -> Spec<PadProfile> {
    Spec {
        s: vec![
            i!("base_type", base_type, 0, 2),
            i!("base_par1", base_par1, 0, 127),
            i!("freq_mult", freqmult, 0, 127),
            i!("mod_par1", mod_par1, 0, 127),
            i!("mod_freq", mod_freq, 0, 127),
            i!("width", width, 0, 127),
            i!("amp_type", amp_type, 0, 3),
            i!("amp_mode", amp_mode, 0, 3),
            i!("amp_par1", amp_par1, 0, 127),
            i!("amp_par2", amp_par2, 0, 127),
            b!("autoscale", autoscale),
            i!("one_half", onehalf, 0, 2),
        ],
        a: vec![],
    }
}

fn quality_spec() -> Spec<PadQuality> {
    Spec {
        s: vec![
            i!("sample_size", samplesize, 0, 6),
            i!("base_note", basenote, 0, 11),
            i!("octaves", oct, 0, 7),
            i!("samples_per_octave", smpoct, 0, 6),
        ],
        a: vec![],
    }
}

fn pad_spec() -> Spec<PadParams> {
    Spec {
        s: vec![
            c!("mode", mode, PAD_MODES),
            i!("bandwidth", bandwidth, 0, 1000),
            i!("bandwidth_scale", bw_scale, 0, 127),
            b!("fixed_freq", fixed_freq),
            i!("fixed_freq_et", fixed_freq_et, 0, 127),
        ],
        a: vec![arr!("harmonic_position", hrpos, 4, 0, 255)],
    }
}

fn effect_spec() -> Spec<EffectParams> {
    Spec {
        s: vec![
            c!("kind", kind, EFFECT_KINDS),
            i!("preset", preset, 0, 127),
            i!("route", route, 0, 2),
            b!("bypass", bypass),
        ],
        a: vec![arr!("par", par, 64, 0, 127)],
    }
}

static ENV: LazyLock<Spec<EnvelopeParams>> = LazyLock::new(env_spec);
static LFO: LazyLock<Spec<LfoParams>> = LazyLock::new(lfo_spec);
static FILTER: LazyLock<Spec<FilterParams>> = LazyLock::new(filter_spec);
static RES: LazyLock<Spec<Resonance>> = LazyLock::new(resonance_spec);
static OSC: LazyLock<Spec<OscilParams>> = LazyLock::new(oscil_spec);
static GLOBAL: LazyLock<Spec<Global>> = LazyLock::new(global_spec);
static VOICE: LazyLock<Spec<AddVoice>> = LazyLock::new(voice_spec);
static SUB: LazyLock<Spec<SubParams>> = LazyLock::new(sub_spec);
static PROFILE: LazyLock<Spec<PadProfile>> = LazyLock::new(profile_spec);
static QUALITY: LazyLock<Spec<PadQuality>> = LazyLock::new(quality_spec);
static PAD: LazyLock<Spec<PadParams>> = LazyLock::new(pad_spec);
static EFFECT: LazyLock<Spec<EffectParams>> = LazyLock::new(effect_spec);

// ---- generic conversions -------------------------------------------------------------------------------------------

fn real(v: f64) -> Value {
    Value::real(if v.is_finite() { v } else { 0.0 }).unwrap_or(Value::NULL)
}

fn scalar_value<T: 'static>(s: &S<T>, raw: f64) -> Value {
    match s.k {
        K::B => Value::bool(raw >= 0.5),
        K::I(lo, hi) => Value::int((raw.round() as i64).clamp(lo, hi)),
        K::R(lo, hi) => real(raw.clamp(lo, hi)),
        K::C(keys) => Value::text(keys[(raw.round() as usize).min(keys.len() - 1)]),
    }
}

fn int_list(len: usize, f: impl Fn(usize) -> f64, lo: i64, hi: i64) -> Value {
    Value::list((0..len).map(|i| Value::int((f(i).round() as i64).clamp(lo, hi))))
}

/// The schema fields of the scalars and arrays of `spec`, defaults from `d`
fn spec_fields<T: 'static>(spec: &Spec<T>, d: &T) -> Vec<FieldSpec> {
    let mut out = Vec::new();
    for s in &spec.s {
        let raw = (s.get)(d);
        out.push(match s.k {
            K::B => FieldSpec::bool(s.key, raw >= 0.5),
            K::I(lo, hi) => FieldSpec::int(s.key, lo, hi, (raw.round() as i64).clamp(lo, hi)),
            K::R(lo, hi) => FieldSpec::real(s.key, lo, hi, raw.clamp(lo, hi)),
            K::C(keys) => FieldSpec::choice(s.key, keys, keys[(raw.round() as usize).min(keys.len() - 1)]),
        });
    }
    for a in &spec.a {
        out.push(
            FieldSpec::new(a.key, FieldKind::List(Box::new(FieldKind::Int { min: a.min, max: a.max })))
                .default(int_list(a.len, |i| (a.get)(d, i), a.min, a.max)),
        );
    }
    out
}

fn spec_put<T: 'static>(spec: &Spec<T>, t: &T, mut obj: Value) -> Value {
    for s in &spec.s {
        obj = obj.with(s.key, scalar_value(s, (s.get)(t)));
    }
    for a in &spec.a {
        obj = obj.with(a.key, int_list(a.len, |i| (a.get)(t, i), a.min, a.max));
    }
    obj
}

fn spec_take<T: 'static>(spec: &Spec<T>, t: &mut T, v: &Value) {
    for s in &spec.s {
        let Some(x) = v.get(s.key) else { continue };
        let raw = match (s.k, x) {
            (K::B, x) => x.as_bool().map(f64::from),
            (K::I(..), x) => x.as_int().map(|i| i as f64),
            (K::R(..), x) => x.as_real(),
            (K::C(keys), x) => x.as_text().and_then(|t| keys.iter().position(|k| *k == t)).map(|p| p as f64),
        };
        if let Some(r) = raw {
            (s.set)(t, r);
        }
    }
    for a in &spec.a {
        let Some(list) = v.get(a.key) else { continue };
        for (i, item) in list.items().enumerate().take(a.len) {
            if let Some(n) = item.as_int() {
                (a.set)(t, i, n.clamp(a.min, a.max) as f64);
            }
        }
    }
}

fn spec_get<T: 'static>(spec: &Spec<T>, t: &T, key: &str, idx: Option<usize>) -> Option<f64> {
    if let Some(s) = spec.s.iter().find(|s| s.key == key) {
        return idx.is_none().then(|| (s.get)(t));
    }
    let a = spec.a.iter().find(|a| a.key == key)?;
    let i = idx?;
    (i < a.len).then(|| (a.get)(t, i))
}

fn spec_set<T: 'static>(spec: &Spec<T>, t: &mut T, key: &str, idx: Option<usize>, v: f64) -> bool {
    if let Some(s) = spec.s.iter().find(|s| s.key == key) {
        if idx.is_some() {
            return false;
        }
        let v = match s.k {
            K::B => v,
            K::I(lo, hi) => v.round().clamp(lo as f64, hi as f64),
            K::R(lo, hi) => v.clamp(lo, hi),
            K::C(keys) => v.round().clamp(0.0, keys.len() as f64 - 1.0),
        };
        (s.set)(t, v);
        return true;
    }
    let Some(a) = spec.a.iter().find(|a| a.key == key) else { return false };
    match idx {
        Some(i) if i < a.len => {
            (a.set)(t, i, v.round().clamp(a.min as f64, a.max as f64));
            true
        }
        _ => false,
    }
}

/// A path walker: the same for every node type
pub trait Reflect {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64>;
    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool;
    fn child(&mut self, key: &str, idx: Option<usize>) -> Option<&mut dyn Reflect>;
}

/// Splits `a.b.3.c` into the steps of a path
pub fn path_steps(path: &str) -> Vec<&str> {
    path.split('.').filter(|s| !s.is_empty()).collect()
}

/// Writes the scalar at the pre-split `parts` below `root`, without allocating (the audio thread's macros)
pub fn path_set_parts(root: &mut dyn Reflect, parts: &[String], v: f64) -> bool {
    if parts.is_empty() || parts.len() > 16 {
        return false;
    }
    let mut steps = [""; 16];
    for (i, p) in parts.iter().enumerate() {
        steps[i] = p.as_str();
    }
    walk(root, &steps[..parts.len()], |n, key, idx| n.set(key, idx, v).then_some(())).is_some()
}

/// Reads the scalar at `path` below `root`
pub fn path_get(root: &mut dyn Reflect, path: &str) -> Option<f64> {
    let steps = path_steps(path);
    walk(root, &steps, |n, key, idx| n.get(key, idx))
}

/// Writes the scalar at `path` below `root`; `false` if there is none
pub fn path_set(root: &mut dyn Reflect, path: &str, v: f64) -> bool {
    let steps = path_steps(path);
    walk(root, &steps, |n, key, idx| n.set(key, idx, v).then_some(())).is_some()
}

fn walk<R>(node: &mut dyn Reflect, steps: &[&str], f: impl FnOnce(&mut dyn Reflect, &str, Option<usize>) -> Option<R>) -> Option<R> {
    let (&last, rest) = steps.split_last()?;
    // the last step is a key (a scalar), or a key followed by an index
    let (leaf_key, leaf_idx, parents): (&str, Option<usize>, &[&str]) = match last.parse::<usize>() {
        Ok(i) => {
            let (&k, p) = rest.split_last()?;
            (k, Some(i), p)
        }
        Err(_) => (last, None, rest),
    };
    let mut cur = node;
    let mut i = 0;
    while i < parents.len() {
        let key = parents[i];
        let idx = parents.get(i + 1).and_then(|s| s.parse::<usize>().ok());
        cur = cur.child(key, idx)?;
        i += if idx.is_some() { 2 } else { 1 };
    }
    f(cur, leaf_key, leaf_idx)
}

macro_rules! reflect_leaf {
    ($t:ty, $spec:ident) => {
        impl Reflect for $t {
            fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
                spec_get(&$spec, self, key, idx)
            }

            fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
                spec_set(&$spec, self, key, idx, v)
            }

            fn child(&mut self, _: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
                None
            }
        }
    };
}
reflect_leaf!(EnvelopeParams, ENV);
reflect_leaf!(LfoParams, LFO);
reflect_leaf!(Resonance, RES);
reflect_leaf!(OscilParams, OSC);
reflect_leaf!(PadProfile, PROFILE);
reflect_leaf!(PadQuality, QUALITY);

impl Reflect for FilterParams {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
        spec_get(&FILTER, self, key, idx)
    }

    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
        spec_set(&FILTER, self, key, idx, v)
    }

    fn child(&mut self, _: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        None
    }
}

impl Reflect for EffectParams {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
        spec_get(&EFFECT, self, key, idx)
    }

    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
        spec_set(&EFFECT, self, key, idx, v)
    }

    fn child(&mut self, key: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        (key == "filter").then_some(&mut self.filter as &mut dyn Reflect)
    }
}

impl Reflect for Global {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
        spec_get(&GLOBAL, self, key, idx)
    }

    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
        spec_set(&GLOBAL, self, key, idx, v)
    }

    fn child(&mut self, key: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        Some(match key {
            "freq_env" => &mut self.freq_env as &mut dyn Reflect,
            "freq_lfo" => &mut self.freq_lfo,
            "amp_env" => &mut self.amp_env,
            "amp_lfo" => &mut self.amp_lfo,
            "filter" => &mut self.filter,
            "filter_env" => &mut self.filter_env,
            "filter_lfo" => &mut self.filter_lfo,
            _ => return None,
        })
    }
}

impl Reflect for AddVoice {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
        spec_get(&VOICE, self, key, idx)
    }

    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
        spec_set(&VOICE, self, key, idx, v)
    }

    fn child(&mut self, key: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        Some(match key {
            "oscil" => &mut self.oscil as &mut dyn Reflect,
            "fm_oscil" => &mut self.fm_oscil,
            "amp_env" => &mut self.amp_env,
            "amp_lfo" => &mut self.amp_lfo,
            "freq_env" => &mut self.freq_env,
            "freq_lfo" => &mut self.freq_lfo,
            "filter" => &mut self.filter,
            "filter_env" => &mut self.filter_env,
            "filter_lfo" => &mut self.filter_lfo,
            "fm_freq_env" => &mut self.fm_freq_env,
            "fm_amp_env" => &mut self.fm_amp_env,
            _ => return None,
        })
    }
}

impl Reflect for AddParams {
    fn get(&self, key: &str, _: Option<usize>) -> Option<f64> {
        (key == "fm_oversample").then(|| f64::from(u8::from(self.fm_oversample)))
    }

    fn set(&mut self, key: &str, _: Option<usize>, v: f64) -> bool {
        if key == "fm_oversample" {
            self.fm_oversample = v >= 0.5;
            true
        } else {
            false
        }
    }

    fn child(&mut self, key: &str, idx: Option<usize>) -> Option<&mut dyn Reflect> {
        match key {
            "global" => Some(&mut self.global),
            "resonance" => Some(&mut self.resonance),
            "voices" => self.voices.get_mut(idx?).map(|v| v as &mut dyn Reflect),
            _ => None,
        }
    }
}

impl Reflect for SubParams {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
        spec_get(&SUB, self, key, idx)
    }

    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
        spec_set(&SUB, self, key, idx, v)
    }

    fn child(&mut self, key: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        Some(match key {
            "amp_env" => &mut self.amp_env as &mut dyn Reflect,
            "freq_env" => &mut self.freq_env,
            "bandwidth_env" => &mut self.bandwidth_env,
            "filter" => &mut self.filter,
            "filter_env" => &mut self.filter_env,
            _ => return None,
        })
    }
}

impl Reflect for PadParams {
    fn get(&self, key: &str, idx: Option<usize>) -> Option<f64> {
        spec_get(&PAD, self, key, idx)
    }

    fn set(&mut self, key: &str, idx: Option<usize>, v: f64) -> bool {
        spec_set(&PAD, self, key, idx, v)
    }

    fn child(&mut self, key: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        Some(match key {
            "global" => &mut self.global as &mut dyn Reflect,
            "profile" => &mut self.profile,
            "oscil" => &mut self.oscil,
            "resonance" => &mut self.resonance,
            "quality" => &mut self.quality,
            _ => return None,
        })
    }
}

impl Reflect for KitItem {
    fn get(&self, _: &str, _: Option<usize>) -> Option<f64> {
        None
    }

    fn set(&mut self, _: &str, _: Option<usize>, _: f64) -> bool {
        false
    }

    fn child(&mut self, key: &str, _: Option<usize>) -> Option<&mut dyn Reflect> {
        match key {
            "add" => self.add.as_mut().map(|a| a as &mut dyn Reflect),
            "sub" => self.sub.as_mut().map(|a| a as &mut dyn Reflect),
            "pad" => self.pad.as_mut().map(|a| a as &mut dyn Reflect),
            _ => None,
        }
    }
}

/// The items of a built patch as the root of a macro's path
#[allow(missing_debug_implementations)]
pub struct BuiltItemsRoot<'a>(pub &'a mut [lm_zyn::kit::BuiltItem]);

impl Reflect for BuiltItemsRoot<'_> {
    fn get(&self, _: &str, _: Option<usize>) -> Option<f64> {
        None
    }

    fn set(&mut self, _: &str, _: Option<usize>, _: f64) -> bool {
        false
    }

    fn child(&mut self, key: &str, idx: Option<usize>) -> Option<&mut dyn Reflect> {
        (key == "items").then(|| self.0.get_mut(idx?).map(|b| &mut b.item as &mut dyn Reflect)).flatten()
    }
}

// ---- schema type names ------------------------------------------------------------------------------------------------

pub const T_ENV: &str = "plugin:zyn.env";
pub const T_LFO: &str = "plugin:zyn.lfo";
pub const T_FILTER: &str = "plugin:zyn.filter";
pub const T_RES: &str = "plugin:zyn.resonance";
pub const T_OSC: &str = "plugin:zyn.oscil";
pub const T_GLOBAL: &str = "plugin:zyn.global";
pub const T_VOICE: &str = "plugin:zyn.voice";
pub const T_ADD: &str = "plugin:zyn.add";
pub const T_SUB: &str = "plugin:zyn.sub";
pub const T_PROFILE: &str = "plugin:zyn.profile";
pub const T_QUALITY: &str = "plugin:zyn.quality";
pub const T_PAD: &str = "plugin:zyn.pad";
pub const T_ITEM: &str = "plugin:zyn.item";
pub const T_EFFECT: &str = "plugin:zyn.effect";
pub const T_MACRO: &str = "plugin:zyn.macro";
pub const T_TARGET: &str = "plugin:zyn.macro_target";

fn obj(key: &'static str, ty: &'static str, default: Value) -> FieldSpec {
    FieldSpec::new(key, FieldKind::Object(ty)).default(default)
}

fn list_of(key: &'static str, ty: &'static str, default: Value) -> FieldSpec {
    FieldSpec::new(key, FieldKind::List(Box::new(FieldKind::Object(ty)))).default(default)
}

// ---- encode ----------------------------------------------------------------------------------------------------------

pub fn env_value(e: &EnvelopeParams) -> Value {
    spec_put(&ENV, e, Value::empty_object())
}

pub fn lfo_value(l: &LfoParams) -> Value {
    spec_put(&LFO, l, Value::empty_object())
}

pub fn filter_value(f: &FilterParams) -> Value {
    spec_put(&FILTER, f, Value::empty_object())
}

pub fn resonance_value(r: &Resonance) -> Value {
    spec_put(&RES, r, Value::empty_object())
}

/// An oscillator; `custom` is the custom base function (cos, sin per harmonic from harmonic 1), if any
pub fn oscil_value(o: &OscilParams, custom: Option<&[(f32, f32)]>) -> Value {
    let flat: Vec<Value> = custom
        .map(|c| c.iter().take(511).flat_map(|(a, b)| [a, b]).map(|x| real(f64::from(x.clamp(-1.0e6, 1.0e6)))).collect())
        .unwrap_or_default();
    spec_put(&OSC, o, Value::empty_object()).with("custom_base", Value::list(flat))
}

pub fn global_value(g: &Global) -> Value {
    spec_put(&GLOBAL, g, Value::empty_object())
        .with("freq_env", env_value(&g.freq_env))
        .with("freq_lfo", lfo_value(&g.freq_lfo))
        .with("amp_env", env_value(&g.amp_env))
        .with("amp_lfo", lfo_value(&g.amp_lfo))
        .with("filter", filter_value(&g.filter))
        .with("filter_env", env_value(&g.filter_env))
        .with("filter_lfo", lfo_value(&g.filter_lfo))
}

pub fn voice_value(v: &AddVoice, custom: Option<&[(f32, f32)]>, fm_custom: Option<&[(f32, f32)]>) -> Value {
    spec_put(&VOICE, v, Value::empty_object())
        .with("oscil", oscil_value(&v.oscil, custom))
        .with("fm_oscil", oscil_value(&v.fm_oscil, fm_custom))
        .with("amp_env", env_value(&v.amp_env))
        .with("amp_lfo", lfo_value(&v.amp_lfo))
        .with("freq_env", env_value(&v.freq_env))
        .with("freq_lfo", lfo_value(&v.freq_lfo))
        .with("filter", filter_value(&v.filter))
        .with("filter_env", env_value(&v.filter_env))
        .with("filter_lfo", lfo_value(&v.filter_lfo))
        .with("fm_freq_env", env_value(&v.fm_freq_env))
        .with("fm_amp_env", env_value(&v.fm_amp_env))
}

pub fn add_value(a: &AddParams, customs: &Customs) -> Value {
    let find = |v: usize, fm: bool| customs.add.iter().find(|(cv, cf, _)| *cv == v && *cf == fm).map(|(_, _, c)| c.as_slice());
    Value::empty_object()
        .with("fm_oversample", Value::bool(a.fm_oversample))
        .with("global", global_value(&a.global))
        .with("resonance", resonance_value(&a.resonance))
        .with("voices", Value::list(a.voices.iter().enumerate().map(|(i, v)| voice_value(v, find(i, false), find(i, true)))))
}

pub fn sub_value(s: &SubParams) -> Value {
    spec_put(&SUB, s, Value::empty_object())
        .with("amp_env", env_value(&s.amp_env))
        .with("freq_env", env_value(&s.freq_env))
        .with("bandwidth_env", env_value(&s.bandwidth_env))
        .with("filter", filter_value(&s.filter))
        .with("filter_env", env_value(&s.filter_env))
}

pub fn pad_value(p: &PadParams, custom: Option<&[(f32, f32)]>) -> Value {
    spec_put(&PAD, p, Value::empty_object())
        .with("global", global_value(&p.global))
        .with("profile", spec_put(&PROFILE, &p.profile, Value::empty_object()))
        .with("oscil", oscil_value(&p.oscil, custom))
        .with("resonance", resonance_value(&p.resonance))
        .with("quality", spec_put(&QUALITY, &p.quality, Value::empty_object()))
}

pub fn effect_value(e: &EffectParams) -> Value {
    spec_put(&EFFECT, e, Value::empty_object()).with("filter", filter_value(&e.filter))
}

pub fn item_value(it: &KitItem, customs: &Customs) -> Value {
    let mut v = Value::empty_object()
        .with("enabled", Value::bool(it.enabled))
        .with("name", Value::text(it.name.as_str()))
        .with("muted", Value::bool(it.muted))
        .with("min_key", Value::int(i64::from(it.min_key.min(127))))
        .with("max_key", Value::int(i64::from(it.max_key.min(127))));
    v = v.with("add", it.add.as_ref().map_or(Value::NULL, |a| add_value(a, customs)));
    v = v.with("sub", it.sub.as_ref().map_or(Value::NULL, sub_value));
    v.with("pad", it.pad.as_ref().map_or(Value::NULL, |p| pad_value(p, customs.pad.as_deref())))
}

// ---- decode ----------------------------------------------------------------------------------------------------------

pub fn take_env(v: Option<&Value>, e: &mut EnvelopeParams) {
    if let Some(v) = v {
        spec_take(&ENV, e, v);
    }
}

pub fn take_lfo(v: Option<&Value>, l: &mut LfoParams) {
    if let Some(v) = v {
        spec_take(&LFO, l, v);
    }
}

pub fn take_filter(v: Option<&Value>, f: &mut FilterParams) {
    if let Some(v) = v {
        spec_take(&FILTER, f, v);
    }
}

fn take_resonance(v: Option<&Value>, r: &mut Resonance) {
    if let Some(v) = v {
        spec_take(&RES, r, v);
    }
}

fn take_oscil(v: Option<&Value>, o: &mut OscilParams) -> Option<Vec<(f32, f32)>> {
    let v = v?;
    spec_take(&OSC, o, v);
    let flat: Vec<f32> = v.get("custom_base")?.items().filter_map(|x| x.as_real()).map(|x| x as f32).collect();
    (!flat.is_empty()).then(|| {
        // harmonic 0 is dropped; the list starts at harmonic 1, so bin k is entry k
        let mut out = vec![(0.0f32, 0.0f32)];
        out.extend(flat.chunks(2).map(|c| (c[0], c.get(1).copied().unwrap_or(0.0))));
        out
    })
}

fn take_global(v: Option<&Value>, g: &mut Global) {
    let Some(v) = v else { return };
    spec_take(&GLOBAL, g, v);
    take_env(v.get("freq_env"), &mut g.freq_env);
    take_lfo(v.get("freq_lfo"), &mut g.freq_lfo);
    take_env(v.get("amp_env"), &mut g.amp_env);
    take_lfo(v.get("amp_lfo"), &mut g.amp_lfo);
    take_filter(v.get("filter"), &mut g.filter);
    take_env(v.get("filter_env"), &mut g.filter_env);
    take_lfo(v.get("filter_lfo"), &mut g.filter_lfo);
}

fn take_voice(v: &Value, a: &mut AddVoice, vi: usize, customs: &mut Customs) {
    spec_take(&VOICE, a, v);
    if let Some(c) = take_oscil(v.get("oscil"), &mut a.oscil) {
        customs.add.push((vi, false, c));
    }
    if let Some(c) = take_oscil(v.get("fm_oscil"), &mut a.fm_oscil) {
        customs.add.push((vi, true, c));
    }
    take_env(v.get("amp_env"), &mut a.amp_env);
    take_lfo(v.get("amp_lfo"), &mut a.amp_lfo);
    take_env(v.get("freq_env"), &mut a.freq_env);
    take_lfo(v.get("freq_lfo"), &mut a.freq_lfo);
    take_filter(v.get("filter"), &mut a.filter);
    take_env(v.get("filter_env"), &mut a.filter_env);
    take_lfo(v.get("filter_lfo"), &mut a.filter_lfo);
    take_env(v.get("fm_freq_env"), &mut a.fm_freq_env);
    take_env(v.get("fm_amp_env"), &mut a.fm_amp_env);
}

pub fn take_add(v: &Value, customs: &mut Customs) -> AddParams {
    let mut a = AddParams::default();
    for voice in a.voices.iter_mut() {
        voice.enabled = false;
    }
    if let Some(b) = v.get("fm_oversample").and_then(Value::as_bool) {
        a.fm_oversample = b;
    }
    take_global(v.get("global"), &mut a.global);
    take_resonance(v.get("resonance"), &mut a.resonance);
    if let Some(list) = v.get("voices") {
        for (i, item) in list.items().enumerate().take(NUM_VOICES) {
            take_voice(item, &mut a.voices[i], i, customs);
        }
    }
    // a voice may only draw on earlier ones
    for i in 0..NUM_VOICES {
        let v = &mut a.voices[i];
        if i32::from(v.ext_oscil) >= i as i32 {
            v.ext_oscil = -1;
        }
        if i32::from(v.ext_fm_oscil) >= i as i32 {
            v.ext_fm_oscil = -1;
        }
        if i32::from(v.fm_voice) >= i as i32 {
            v.fm_voice = -1;
        }
    }
    a
}

pub fn take_sub(v: &Value) -> SubParams {
    let mut s = SubParams::default();
    spec_take(&SUB, &mut s, v);
    take_env(v.get("amp_env"), &mut s.amp_env);
    take_env(v.get("freq_env"), &mut s.freq_env);
    take_env(v.get("bandwidth_env"), &mut s.bandwidth_env);
    take_filter(v.get("filter"), &mut s.filter);
    take_env(v.get("filter_env"), &mut s.filter_env);
    s
}

pub fn take_pad(v: &Value, customs: &mut Customs) -> PadParams {
    let mut p = PadParams::default();
    spec_take(&PAD, &mut p, v);
    take_global(v.get("global"), &mut p.global);
    if let Some(x) = v.get("profile") {
        spec_take(&PROFILE, &mut p.profile, x);
    }
    customs.pad = take_oscil(v.get("oscil"), &mut p.oscil);
    take_resonance(v.get("resonance"), &mut p.resonance);
    if let Some(x) = v.get("quality") {
        spec_take(&QUALITY, &mut p.quality, x);
    }
    p
}

pub fn take_effect(v: &Value) -> EffectParams {
    let mut e = EffectParams::default();
    spec_take(&EFFECT, &mut e, v);
    take_filter(v.get("filter"), &mut e.filter);
    e
}

pub fn take_item(v: &Value, customs: &mut Customs) -> KitItem {
    let mut it = KitItem { enabled: true, ..KitItem::default() };
    if let Some(b) = v.get("enabled").and_then(Value::as_bool) {
        it.enabled = b;
    }
    if let Some(t) = v.get("name").and_then(Value::as_text) {
        it.name = t.to_string();
    }
    if let Some(b) = v.get("muted").and_then(Value::as_bool) {
        it.muted = b;
    }
    if let Some(n) = v.get("min_key").and_then(Value::as_int) {
        it.min_key = n.clamp(0, 127) as u8;
    }
    if let Some(n) = v.get("max_key").and_then(Value::as_int) {
        it.max_key = n.clamp(0, 127) as u8;
    }
    if let Some(a) = v.get("add").filter(|a| a.is_object()) {
        it.add = Some(take_add(a, customs));
    }
    if let Some(a) = v.get("sub").filter(|a| a.is_object()) {
        it.sub = Some(take_sub(a));
    }
    if let Some(a) = v.get("pad").filter(|a| a.is_object()) {
        it.pad = Some(take_pad(a, customs));
    }
    it
}

// ---- schemas -----------------------------------------------------------------------------------------------------------

use lm_state::NodeSchema;

fn node(name: &'static str, fields: Vec<FieldSpec>) -> NodeSchema {
    let mut n = NodeSchema::new(name, 1);
    for f in fields {
        n = n.field(f);
    }
    n
}

/// The nested node types of the tree (the root's schema is in `lib.rs`)
pub fn nested_schemas() -> Vec<NodeSchema> {
    let d_env = EnvelopeParams::new(64, false);
    let d_lfo = LfoParams::default();
    let d_filter = FilterParams::default();
    let d_global = Global::default();
    let d_voice = AddVoice::default();
    let d_add = AddParams::default();
    let d_sub = SubParams::default();
    let d_pad = PadParams::default();
    let d_eff = EffectParams::default();
    let none = Customs::default();
    let mut oscil_fields = spec_fields(&OSC, &OscilParams::default());
    oscil_fields.push(
        FieldSpec::new("custom_base", FieldKind::List(Box::new(FieldKind::Real { min: -1.0e6, max: 1.0e6 })))
            .default(Value::list([])),
    );
    let mut global_fields = spec_fields(&GLOBAL, &d_global);
    global_fields.push(obj("freq_env", T_ENV, env_value(&d_global.freq_env)));
    global_fields.push(obj("freq_lfo", T_LFO, lfo_value(&d_global.freq_lfo)));
    global_fields.push(obj("amp_env", T_ENV, env_value(&d_global.amp_env)));
    global_fields.push(obj("amp_lfo", T_LFO, lfo_value(&d_global.amp_lfo)));
    global_fields.push(obj("filter", T_FILTER, filter_value(&d_global.filter)));
    global_fields.push(obj("filter_env", T_ENV, env_value(&d_global.filter_env)));
    global_fields.push(obj("filter_lfo", T_LFO, lfo_value(&d_global.filter_lfo)));
    let mut voice_fields = spec_fields(&VOICE, &d_voice);
    voice_fields.push(obj("oscil", T_OSC, oscil_value(&d_voice.oscil, None)));
    voice_fields.push(obj("fm_oscil", T_OSC, oscil_value(&d_voice.fm_oscil, None)));
    voice_fields.push(obj("amp_env", T_ENV, env_value(&d_voice.amp_env)));
    voice_fields.push(obj("amp_lfo", T_LFO, lfo_value(&d_voice.amp_lfo)));
    voice_fields.push(obj("freq_env", T_ENV, env_value(&d_voice.freq_env)));
    voice_fields.push(obj("freq_lfo", T_LFO, lfo_value(&d_voice.freq_lfo)));
    voice_fields.push(obj("filter", T_FILTER, filter_value(&d_voice.filter)));
    voice_fields.push(obj("filter_env", T_ENV, env_value(&d_voice.filter_env)));
    voice_fields.push(obj("filter_lfo", T_LFO, lfo_value(&d_voice.filter_lfo)));
    voice_fields.push(obj("fm_freq_env", T_ENV, env_value(&d_voice.fm_freq_env)));
    voice_fields.push(obj("fm_amp_env", T_ENV, env_value(&d_voice.fm_amp_env)));
    let add_fields = vec![
        FieldSpec::bool("fm_oversample", true),
        obj("global", T_GLOBAL, global_value(&d_add.global)),
        obj("resonance", T_RES, resonance_value(&d_add.resonance)),
        list_of("voices", T_VOICE, add_value(&d_add, &none).get("voices").cloned().unwrap_or(Value::list([]))),
    ];
    let mut sub_fields = spec_fields(&SUB, &d_sub);
    sub_fields.push(obj("amp_env", T_ENV, env_value(&d_sub.amp_env)));
    sub_fields.push(obj("freq_env", T_ENV, env_value(&d_sub.freq_env)));
    sub_fields.push(obj("bandwidth_env", T_ENV, env_value(&d_sub.bandwidth_env)));
    sub_fields.push(obj("filter", T_FILTER, filter_value(&d_sub.filter)));
    sub_fields.push(obj("filter_env", T_ENV, env_value(&d_sub.filter_env)));
    let mut pad_fields = spec_fields(&PAD, &d_pad);
    pad_fields.push(obj("global", T_GLOBAL, global_value(&d_pad.global)));
    pad_fields.push(obj("profile", T_PROFILE, spec_put(&PROFILE, &d_pad.profile, Value::empty_object())));
    pad_fields.push(obj("oscil", T_OSC, oscil_value(&d_pad.oscil, None)));
    pad_fields.push(obj("resonance", T_RES, resonance_value(&d_pad.resonance)));
    pad_fields.push(obj("quality", T_QUALITY, spec_put(&QUALITY, &d_pad.quality, Value::empty_object())));
    let mut effect_fields = spec_fields(&EFFECT, &d_eff);
    effect_fields.push(obj("filter", T_FILTER, filter_value(&d_eff.filter)));
    let item_fields = vec![
        FieldSpec::bool("enabled", true),
        FieldSpec::text("name", ""),
        FieldSpec::bool("muted", false),
        FieldSpec::int("min_key", 0, 127, 0),
        FieldSpec::int("max_key", 0, 127, 127),
        FieldSpec::new("add", FieldKind::Object(T_ADD)).nullable().default(Value::NULL),
        FieldSpec::new("sub", FieldKind::Object(T_SUB)).nullable().default(Value::NULL),
        FieldSpec::new("pad", FieldKind::Object(T_PAD)).nullable().default(Value::NULL),
    ];
    let macro_fields = vec![
        FieldSpec::text("name", ""),
        list_of("targets", T_TARGET, Value::list([])),
    ];
    let target_fields = vec![
        FieldSpec::text("path", ""),
        FieldSpec::real("from", -1.0e6, 1.0e6, 0.0),
        FieldSpec::real("to", -1.0e6, 1.0e6, 127.0),
        FieldSpec::choice("curve", CURVES, "linear"),
    ];
    vec![
        node(T_ENV, spec_fields(&ENV, &d_env)),
        node(T_LFO, spec_fields(&LFO, &d_lfo)),
        node(T_FILTER, spec_fields(&FILTER, &d_filter)),
        node(T_RES, spec_fields(&RES, &Resonance::default())),
        node(T_OSC, oscil_fields),
        node(T_GLOBAL, global_fields),
        node(T_VOICE, voice_fields),
        node(T_ADD, add_fields),
        node(T_SUB, sub_fields),
        node(T_PROFILE, spec_fields(&PROFILE, &PadProfile::default())),
        node(T_QUALITY, spec_fields(&QUALITY, &PadQuality::default())),
        node(T_PAD, pad_fields),
        node(T_EFFECT, effect_fields),
        node(T_ITEM, item_fields),
        node(T_MACRO, macro_fields),
        node(T_TARGET, target_fields),
    ]
}

/// The default item (an ADD engine with one voice, as the original's default instrument)
pub fn default_item_value() -> Value {
    item_value(&KitItem { enabled: true, add: Some(AddParams::default()), ..KitItem::default() }, &Customs::default())
}

/// The value of an engine of an item at its defaults (`add`, `sub` or `pad`): what the face puts in an item to turn
/// the engine on
pub fn default_engine_value(engine: &str) -> Option<Value> {
    let it = KitItem {
        enabled: true,
        add: Some(AddParams::default()),
        sub: Some(SubParams::default()),
        pad: Some(PadParams::default()),
        ..KitItem::default()
    };
    item_value(&it, &Customs::default()).get(engine).cloned()
}

/// An empty effect slot's value
pub fn default_effect_value() -> Value {
    effect_value(&EffectParams::default())
}

#[allow(dead_code)]
fn _unused(_: FormantPar) {}

/// The complete `plugin:zyn` state of a patch (what a converted preset becomes): the fields of the tree, the parameters
/// and the instrument functions at their defaults (the registry completes those). `customs` are each item's custom
/// base functions, `macros` the macro list (see [`macro_value`])
pub fn patch_state(ins: &Instrument, customs: &[Customs], effects: &[EffectParams], macros: Value) -> Value {
    let none = Customs::default();
    let items = ins.items.iter().enumerate().map(|(i, it)| item_value(it, customs.get(i).unwrap_or(&none)));
    let mut fx: Vec<Value> = effects.iter().take(3).map(effect_value).collect();
    while fx.len() < 3 {
        fx.push(default_effect_value());
    }
    Value::empty_object()
        .with("name", Value::text(ins.name.as_str()))
        .with("kit_mode", Value::text(KIT_MODES[(ins.kit_mode as usize).min(2)]))
        .with("velocity_sense", Value::int(64))
        .with("velocity_offset", Value::int(64))
        .with("items", Value::list(items))
        .with("effects", Value::list(fx))
        .with("macros", macros)
}

/// A macro: a name and its targets `(path, from, to, curve)`
pub fn macro_value(name: &str, targets: &[(&str, f64, f64, &str)]) -> Value {
    Value::empty_object().with("name", Value::text(name)).with(
        "targets",
        Value::list(targets.iter().map(|(p, from, to, c)| {
            Value::empty_object()
                .with("path", Value::text(*p))
                .with("from", real(*from))
                .with("to", real(*to))
                .with("curve", Value::text(*c))
        })),
    )
}
