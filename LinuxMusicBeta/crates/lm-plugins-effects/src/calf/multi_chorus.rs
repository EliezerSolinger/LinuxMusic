//! Calf Multi Chorus: a stereo chorus of up to eight voices, each a tap on the same delay line, read at its own point
//! of a sine LFO, the taps summed, then passed through two band-pass filters in parallel. Ported from Calf's
//! `MultiChorus` (`modules_mod.cpp`, class `multichorus_audio_module`; the core `dsp::multichorus` in
//! `calf/multichorus.h`, the LFO `sine_multi_lfo`; the parameters from `metadata.cpp`).
//!
//! Signal path, per side (left, right), per sample: the input times Input Gain goes into a delay line of 4096 samples.
//! Each voice reads the line at a delay of Min Delay plus the LFO's depth (Mod Depth), the LFO's phase being that of
//! the side plus the voice's share of Inter-Voice Phase; the voices are summed (Overlap spreads the voices' sweeps
//! over the depth), scaled by 1/sqrt(voices), put through the two band-pass filters (Center Frq 1 and 2, both at Q) in
//! parallel, and mixed with the dry input (Dry Amount, Amount for the wet). Output Gain follows. The right side's LFO
//! starts Stereo Phase degrees after the left one's. LFO on/off (`lfo`) stops the LFO where it is.
//!
//! The delay line is read with linear interpolation between the two samples before the tap, as the original does (its
//! read is `get_interp`, which reads the sample at the whole delay and the one before it). The gains (Amount, Dry) move
//! to their targets over 64 samples. The original's Active switch is not ported: the rack's bypass takes its place.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `min_delay`, `mod_depth` (ms), `mod_rate` (Hz), `stereo`,
//! `vphase` (degrees), `voices` (1 to 8), `amount`, `dry` (linear, 0 to 4), `freq`, `freq2` (Hz), `q`, `overlap` (0 to
//! 1), `lfo` (0 or 1), `level_in`, `level_out` (linear gains, 1/64 to 64). No choice fields.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). The original reports no latency, and neither does
//! this port.
//!
//! Calf's copyright (the sources ported: `modules_mod.cpp`, `calf/multichorus.h`, `calf/audio_fx.h`): Copyright (C)
//! 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and others; Copyright (C) 2001-2007 Krzysztof
//! Foltman. LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use std::sync::LazyLock;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-multichorus";

/// The delay line of each side: Calf's `simple_delay<4096>`
const DELAY: usize = 4096;

/// The knobs, in the order of the schema's params (Calf's parameter order, without the switch and the meters)
const MIN_DELAY: usize = 0;
const MOD_DEPTH: usize = 1;
const MOD_RATE: usize = 2;
const STEREO: usize = 3;
const VOICES: usize = 4;
const VPHASE: usize = 5;
const AMOUNT: usize = 6;
const DRY: usize = 7;
const FREQ: usize = 8;
const FREQ2: usize = 9;
const Q: usize = 10;
const OVERLAP: usize = 11;
const LFO: usize = 12;
const LEVEL_IN: usize = 13;
const LEVEL_OUT: usize = 14;
const KEYS: [&str; 15] = [
    "min_delay",
    "mod_depth",
    "mod_rate",
    "stereo",
    "voices",
    "vphase",
    "amount",
    "dry",
    "freq",
    "freq2",
    "q",
    "overlap",
    "lfo",
    "level_in",
    "level_out",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-multichorus.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Input and Output Gain (64 each), Amount (4), and the eight voices summed at 1/sqrt(8) through two band-passes
    // (2 x sqrt(8) at the most): a level of 64 x 64 x 32 is what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 32.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-multichorus", 1)
            .param(ParamSpec::new(KEYS[MIN_DELAY], 0.1, 10.0, 5.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[MOD_DEPTH], 0.1, 10.0, 6.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[MOD_RATE], 0.01, 20.0, 0.1).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[STEREO], 0.0, 360.0, 180.0).unit("deg"))
            .param(ParamSpec::new(KEYS[VOICES], 1.0, 8.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[VPHASE], 0.0, 360.0, 64.0).unit("deg"))
            .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 4.0, 0.5))
            .param(ParamSpec::new(KEYS[DRY], 0.0, 4.0, 0.5))
            .param(ParamSpec::new(KEYS[FREQ], 10.0, 20_000.0, 100.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[FREQ2], 10.0, 20_000.0, 5000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[Q], 0.125, 8.0, 0.125).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[OVERLAP], 0.0, 1.0, 0.75).unit("%"))
            .param(ParamSpec::new(KEYS[LFO], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log)),
    ]
}

/// Calf's `sine_table<int, 4096, 65535>` (the LFO's table, N + 1 entries)
static SINE: LazyLock<[i32; 4097]> = LazyLock::new(|| {
    let mut t = [0i32; 4097];
    for (i, v) in t.iter_mut().enumerate() {
        *v = (65535.0 * ((i as f64 * 2.0) * std::f64::consts::PI * (1.0 / 4096.0)).sin()) as i32;
    }
    t
});

/// Calf's `dsp::sanitize` for floats: a value under 2^-24 is zero, and so is a denormal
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

/// Calf's `dsp::sanitize` for doubles (the filter states)
fn sanitize_d(v: f64) -> f64 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

/// A two-pole filter in Calf's direct form II, with its RBJ band-pass coefficients (`biquad_d2`, `set_bp_rbj`)
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    a0: f64,
    a1: f64,
    a2: f64,
    b1: f64,
    b2: f64,
    w1: f64,
    w2: f64,
}

impl Biquad {
    /// `set_bp_rbj(fc, q, esr)`, constant 0 dB peak gain
    fn set_bp_rbj(&mut self, fc: f64, q: f64, esr: f64) {
        let omega = 2.0 * std::f64::consts::PI * fc / esr;
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = inv * alpha;
        self.a1 = 0.0;
        self.a2 = -inv * alpha;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `biquad_d2::process`: the input is cleared when it is not a normal number, the states when they are tiny
    fn process(&mut self, input: f64) -> f64 {
        let n = if input.is_normal() { sanitize_d(input) } else { 0.0 };
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
        let tmp = n - self.w1 * self.b1 - self.w2 * self.b2;
        let out = tmp * self.a0 + self.w1 * self.a1 + self.w2 * self.a2;
        self.w2 = self.w1;
        self.w1 = tmp;
        out
    }

    fn sanitize(&mut self) {
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
    }
}

/// Calf's `inertia<linear_ramp>` as `gain_smoothing` makes it: a value that moves to its target over 64 samples
/// (`gain_smoothing` never has its rate set here, so the ramp is 64 samples)
#[derive(Clone, Copy, Debug)]
struct Ramped {
    value: f32,
    old: f32,
    count: u32,
    len: u32,
    mul: f32,
    delta: f32,
}

impl Ramped {
    fn with_len(len: u32) -> Ramped {
        Ramped { value: 0.0, old: 0.0, count: 0, len, mul: 1.0f32 / len as f32, delta: 0.0 }
    }

    /// `set_inertia`: a new target starts a ramp from where the value is now
    fn set(&mut self, source: f32) {
        if source != self.old {
            self.delta = self.mul * (source - self.value);
            self.count = self.len;
            self.old = source;
        }
    }

    /// `get()`: one step, and the value
    fn get(&mut self) -> f32 {
        if self.count == 0 {
            return self.old;
        }
        self.value += self.delta;
        self.count -= 1;
        if self.count == 0 {
            self.value = self.old;
        }
        self.value
    }
}

/// Calf's `dsp::vumeter`: a peak with a falling level, and a clip light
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
        Vumeter { level: 0.0, falloff: 0.1f64.powf(1.0 / f64::from(rate)) as f32, clip: 0.0, count_over: 0 }
    }

    fn process(&mut self, value: f32) {
        self.level = self.level.max(value.abs());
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

/// One side (Calf's `dsp::multichorus` for one channel): the delay line, the LFO, the filters and the gains
struct Side {
    buf: Box<[f32; DELAY]>,
    pos: usize,
    /// The LFO's phase (12.20 fixed point, as `sine_multi_lfo`) and its increment
    phase: u32,
    dphase: u32,
    /// The phase between two voices (12.20), the number of voices, their output scale (1/sqrt(voices))
    vphase: u32,
    voices: u32,
    scale: f32,
    /// The LFO's spread of the voices, for Overlap: the offset per voice and the depth
    voice_offset: i32,
    voice_depth: u32,
    /// The delay of each voice in samples: the minimum, and the depth (already divided for the LFO's range)
    min_delay_samples: i32,
    mod_depth_samples: i32,
    /// The filters: [0] at Center Frq 1, [1] at Center Frq 2
    post: [Biquad; 2],
    wet: Ramped,
    dry: Ramped,
}

impl Side {
    fn new() -> Side {
        Side {
            buf: Box::new([0.0; DELAY]),
            pos: 0,
            phase: 0,
            dphase: 0,
            vphase: 0,
            // the constructor's: eight voices, scale 1/sqrt(8), no spread until Overlap is set
            voices: 8,
            scale: (1.0f64 / 8.0).sqrt() as f32,
            voice_offset: 0,
            voice_depth: 1 << 31,
            min_delay_samples: 0,
            mod_depth_samples: 0,
            post: [Biquad::default(); 2],
            wet: Ramped::with_len(64),
            dry: Ramped::with_len(64),
        }
    }

    /// Calf's `sine_multi_lfo::get_value`: the LFO of one voice, in -65535..65535
    fn lfo_value(&self, voice: u32) -> i32 {
        let voice_phase = self.phase.wrapping_add(self.vphase.wrapping_mul(voice));
        let ipart = (voice_phase >> 20) as usize;
        // the 14 most significant bits of the fraction, interpolated between two table entries
        let fp = ((voice_phase & 0xF_FFFF) >> 6) as i32;
        let (v1, v2) = (SINE[ipart], SINE[ipart + 1]);
        let intval = v1 + (((v2 - v1) * fp) >> 14);
        let r = (-65535i32 as u32)
            .wrapping_add(voice.wrapping_mul(self.voice_offset as u32))
            .wrapping_add((self.voice_depth >> 17).wrapping_mul((65536 + intval) as u32) >> 13);
        r as i32
    }

    /// Calf's `multichorus::process`, for one sample; returns the input after Input Gain and the output after Output
    /// Gain, for the meters
    fn sample(&mut self, x: f32, level_in: f32, level_out: f32, mds: i32, mdepth: i32, lfo_on: bool) -> (f32, f32) {
        let inp = x * level_in;
        // delay.put: the sample goes in, the write position moves on
        self.buf[self.pos] = inp;
        self.pos = wrap(self.pos as i32 + 1);
        let mut out = 0.0f32;
        for voice in 0..self.voices {
            let lfo = self.lfo_value(voice);
            let dv = mds + ((mdepth * lfo) >> 4);
            let ifv = dv >> 16;
            let udelay = ((dv & 0xFFFF) as f64 * (1.0 / 65536.0)) as f32;
            // get_interp: the sample at the delay and the one before it, interpolated
            let ppos = wrap(self.pos as i32 + DELAY as i32 - ifv);
            let pppos = wrap(ppos as i32 + DELAY as i32 - 1);
            let (a, b) = (self.buf[ppos], self.buf[pppos]);
            out += a + (b - a) * udelay;
        }
        // the post filter: the two band-passes in parallel, the sum in double, then the float the original keeps
        let v = f64::from(out);
        let f2 = self.post[1].process(v);
        let f1 = self.post[0].process(v);
        let out = (f2 + f1) as f32;
        let sdry = inp * self.dry.get();
        let swet = out * self.wet.get() * self.scale;
        let y = (sdry + swet) * level_out;
        if lfo_on {
            self.phase = self.phase.wrapping_add(self.dphase);
        }
        (inp, y)
    }
}

/// A position in the delay line, wrapped on its size (Calf's `wrap_around<4096>`)
fn wrap(a: i32) -> usize {
    (if a >= DELAY as i32 { a - DELAY as i32 } else { a }) as usize
}

struct MultiChorus {
    knobs: Knobs<15>,
    rate: u32,
    sides: [Side; 2],
    /// The LFO shift of the right side last set (Calf's `last_r_phase`; -1 before the first setting)
    last_r_phase: f32,
    /// The settings the filters were last computed for (Calf's `freq_old`, `freq2_old`, `q_old`)
    freq_old: f32,
    freq2_old: f32,
    q_old: f32,
    /// The LFO's switch, as the block reads it
    lfo_on: bool,
    /// Calf's `multichorus::process` constants for the block: the minimum delay plus the depth, and the depth
    mds: i32,
    mdepth: i32,
    meters: [Vumeter; 4],
}

impl MultiChorus {
    fn new(knobs: Knobs<15>, rate: u32) -> MultiChorus {
        MultiChorus {
            knobs,
            rate,
            sides: [Side::new(), Side::new()],
            last_r_phase: -1.0,
            freq_old: -1.0,
            freq2_old: -1.0,
            q_old: -1.0,
            lfo_on: true,
            mds: 0,
            mdepth: 0,
            meters: [Vumeter::new(rate); 4],
        }
    }

    /// Calf's `multichorus_audio_module::params_changed`: the settings of both sides, from the knobs
    fn update(&mut self) {
        let k = &self.knobs;
        let rate_f = self.rate as f32;
        let sr = f64::from(self.rate);
        // the same float arithmetic as the original (its divisions by 1000 are in double)
        let min_delay = ((f64::from(k.get(MIN_DELAY))) / 1000.0) as f32;
        let mod_depth = ((f64::from(k.get(MOD_DEPTH))) / 1000.0) as f32;
        let rate_hz = k.get(MOD_RATE);
        let (dry, wet) = (k.get(DRY), k.get(AMOUNT));
        let lfo_on = k.get(LFO) as i32;
        let voices = k.get(VOICES) as i32;
        let overlap = k.get(OVERLAP);
        let vphase = k.get(VPHASE) * (1.0f32 / 360.0f32);
        let r_phase = k.get(STEREO) * (1.0f32 / 360.0f32);
        let (freq, freq2, q) = (k.get(FREQ), k.get(FREQ2), k.get(Q));

        self.lfo_on = lfo_on != 0;
        // set_rate: the increment from the rate, at the sample rate (float arithmetic, as the original's)
        let dphase = from_double(f64::from(rate_hz / rate_f * 4096.0));
        // set_min_delay and set_mod_depth
        let min_delay_samples = (f64::from(min_delay) * 65536.0 * sr) as i32;
        let mod_depth_samples = (f64::from(mod_depth) * 32.0 * sr) as i32;
        // set_voices: the scale is 1/sqrt(voices)
        let v = voices.max(1) as u32;
        let scale = (1.0f64 / f64::from(v)).sqrt() as f32;
        // set_overlap: the spread of the voices
        let range = 1.0f32 + (1.0f32 - overlap) * (v - 1) as f32;
        let scaling = 1.0f32 / range;
        let voice_offset = (131_072.0f32 * (1.0f32 - overlap) / range) as i32;
        let voice_depth = (f64::from(1u32 << 30) * 1.0 * f64::from(scaling)) as u32;
        // the voices' phase step: the spread of the voices over a cycle, with the integer division of the original
        let per_voice = 4096 / (voices - 1).max(1);
        let lfo_vphase = from_double(f64::from(vphase * per_voice as f32));

        self.mds = min_delay_samples + mod_depth_samples * 1024 + 2 * 65536;
        self.mdepth = (mod_depth_samples) >> 2;

        for side in &mut self.sides {
            side.wet.set(wet);
            side.dry.set(dry);
            side.dphase = dphase;
            side.min_delay_samples = min_delay_samples;
            side.mod_depth_samples = mod_depth_samples;
            side.voices = v;
            side.scale = scale;
            side.voice_offset = voice_offset;
            side.voice_depth = voice_depth;
            side.vphase = lfo_vphase;
        }
        // the right side's phase: set again only when the setting moves (the original's guard)
        if f64::from((r_phase - self.last_r_phase).abs()) > f64::from(0.0001f32) {
            let shift = from_double(f64::from(r_phase * 4096.0));
            self.sides[1].phase = self.sides[0].phase.wrapping_add(shift);
            self.last_r_phase = r_phase;
        }
        // the filters, when one of their settings moved (both sides get the same coefficients)
        if freq != self.freq_old || freq2 != self.freq2_old || q != self.q_old {
            for side in &mut self.sides {
                side.post[0].set_bp_rbj(f64::from(freq), f64::from(q), sr);
                side.post[1].set_bp_rbj(f64::from(freq2), f64::from(q), sr);
            }
            self.freq_old = freq;
            self.freq2_old = freq2;
            self.q_old = q;
        }
    }
}

/// Calf's `fixed_point<unsigned, 20>` from a double: the representation, the value wrapping on the type
fn from_double(v: f64) -> u32 {
    let scaled = v * 1_048_576.0;
    if !(scaled > -9.2e18 && scaled < 9.2e18) {
        return 0;
    }
    (scaled as i64) as u32
}

impl Effect for MultiChorus {
    /// Calf's Stereo Phase: at 0 the two sides run the same LFO, and a mono channel is what the sides say
    const MONO_REST: &'static [(usize, f32)] = &[(STEREO, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        let (mds, mdepth, lfo_on) = (self.mds, self.mdepth, self.lfo_on);
        for frame in frames.iter_mut() {
            let mut outs = [0.0f32; 2];
            let mut ins = [0.0f32; 2];
            for (c, side) in self.sides.iter_mut().enumerate() {
                let (i, o) = side.sample(frame[c], level_in, level_out, mds, mdepth, lfo_on);
                ins[c] = i;
                outs[c] = o;
            }
            for (m, value) in self.meters.iter_mut().zip([ins[0], ins[1], outs[0], outs[1]]) {
                m.process(value);
            }
            *frame = outs;
        }
        // Calf's per-block cleanup of the filters' states
        for side in &mut self.sides {
            for f in &mut side.post {
                f.sanitize();
            }
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for side in &mut self.sides {
            side.buf.fill(0.0);
            side.pos = 0;
            side.phase = 0;
            for f in &mut side.post {
                f.w1 = 0.0;
                f.w2 = 0.0;
            }
            // the gains start again from 0, as a new unit's do
            side.wet = Ramped::with_len(64);
            side.dry = Ramped::with_len(64);
        }
        // the right side's offset is set again at the next piece
        self.last_r_phase = -1.0;
        let rate = self.rate;
        for m in &mut self.meters {
            *m = Vumeter::new(rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        for (s, o) in self.sides.iter_mut().zip(old.sides.iter_mut()) {
            std::mem::swap(&mut s.buf, &mut o.buf);
            s.pos = o.pos;
            s.phase = o.phase;
            s.post = o.post;
            s.wet = o.wet;
            s.dry = o.dry;
        }
        self.last_r_phase = old.last_r_phase;
        self.freq_old = old.freq_old;
        self.freq2_old = old.freq2_old;
        self.q_old = old.q_old;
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
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(MultiChorus::new(knobs, rate)))
}
