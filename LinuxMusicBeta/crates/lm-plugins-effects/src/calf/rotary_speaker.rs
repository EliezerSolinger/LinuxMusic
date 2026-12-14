//! Calf Rotary Speaker: a Leslie-style cabinet. The signal is folded to mono, split at 800 Hz into a bass and a treble
//! part; each part is sent through its own rotor, which Calf models as a delay line read at a moving tap (the
//! Doppler shift of the horn or the drum passing the mics: FM), with an amplitude swing on top (AM). The two mics sit
//! at the two sides, and each side hears the other through the Mic Distance mix. Ported from Calf's
//! `RotarySpeaker` (`modules_mod.cpp`, `rotary_speaker_audio_module`; parameters from `metadata.cpp`).
//!
//! Signal path, per sample: both inputs times Input Gain, summed to `atan(0.5 (L + R))`, go into a delay line of
//! 1024 samples. The treble rotor (the horn) reads it at taps moved by its phase: a band-pass at 2 kHz (Q 0.7) keeps
//! the treble part, and the FM taps of the two sides are mixed with Reflection (a mirror of the other side's tap, the
//! second harmonic at Reflection squared), then go through a band-pass at 1000 Hz times 4^Test (Q 0.7). The bass
//! rotor (the drum) reads one tap per side, the bass part is a low-pass at 800 Hz (Q 0.7). Each side's AM is the
//! mix of the signal and the rotor's swing, by AM Depth. The two bands add, each side mixes the other by Mic Distance
//! (50 % at 0 = the sides alike, 0 % at 100 %), and Output Gain follows.
//!
//! Speed (Calf's Speed Mode, a choice field `vib_speed`): Off (the rotors slow to a stop), Chorale (a slow and a fast
//! speed, the rotors ramp between them), Tremolo (the fast speed only), Hold Pedal and Mod Wheel (the controller's
//! value picks the speed; a unit in the rack receives no MIDI controllers, so these two stay at the slow speed), and
//! Manual (the Treble and Bass Motor values in rpm: each rotor ramps to its speed at 200 rpm a second, from rest).
//! The automatic modes ramp the rotors' speed factor (0..1, the fast one at 1 a second up, 0.5 a second down for the
//! horn, 0.14 and 0.2 for the drum).
//!
//! Timing: Calf's `process` works in blocks of 256 frames (the reference renderer's host block): the speed ramps,
//! the filter settings and the taps' limits are updated at each block's start and end. The port keeps that cadence on
//! its own count of frames from the start, so the rotors do not depend on the rack's pieces. This is a departure from
//! the C++: Calf makes those steps once per host block, so in Calf the rotors' ramps and their speed steps move with
//! the host's block size (the reference renderer's block is 256, so the port matches it sample by sample; a Calf in a
//! host with another block size would give different rotors, and this port does not follow that). Calf's bypass is
//! not ported (the rack bypasses). The rotors' LEDs and the meters go to the live frame (see `display`).
//!
//! Calf's copyright (the source file, `modules_mod.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use lm_plugin::StateView;

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-rotaryspeaker";

/// Calf's delay line of the rotors: 1024 samples (the taps reach about 110 of them)
const LINE: usize = 1024;
/// The frames of one of Calf's blocks (the reference's host block): the speed steps and the filter settings are
/// made once per block of this many frames
const BLOCK: u32 = 256;
/// Speed Mode 5 is Manual: the rotors' speeds are the Treble and Bass Motor values
const MANUAL: i32 = 5;

/// The knobs, in the order of the schema's params (Calf's parameter order)
const SPACING: usize = 0;
const SHIFT: usize = 1;
const MOD_DEPTH: usize = 2;
const TREBLE: usize = 3;
const BASS: usize = 4;
const MIC: usize = 5;
const REFLECTION: usize = 6;
const AM: usize = 7;
const TEST: usize = 8;
const LEVEL_IN: usize = 9;
const LEVEL_OUT: usize = 10;
const KEYS: [&str; 11] = [
    "spacing",
    "shift",
    "mod_depth",
    "treble_speed",
    "bass_speed",
    "mic_distance",
    "reflection",
    "am_depth",
    "test",
    "level_in",
    "level_out",
];

/// Speed Mode (Calf's `vib_speed`): the keys in Calf's order, 0 to 5
const SPEED_KEYS: [&str; 6] = ["off", "chorale", "tremolo", "holdpedal", "modwheel", "manual"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-rotaryspeaker.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 40 }),
    build,
    // The input gain saturates in the atan, the output gain (64 at most) scales a sum of two rotor bands at most
    // about 2.3 each (the taps' sum, with Reflection at 100 %): 64 x 4 is the most a side gives
    tests: TestHints { max_level: 64.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-rotaryspeaker", 1)
            .param(ParamSpec::new(KEYS[SPACING], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[SHIFT], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[MOD_DEPTH], 0.0, 1.0, 0.6).unit("%"))
            .param(ParamSpec::new(KEYS[TREBLE], 10.0, 600.0, 36.0).scale(Scale::Log).unit("RPM"))
            .param(ParamSpec::new(KEYS[BASS], 10.0, 600.0, 30.0).scale(Scale::Log).unit("RPM"))
            .param(ParamSpec::new(KEYS[MIC], 0.0, 1.0, 0.7).unit("%"))
            .param(ParamSpec::new(KEYS[REFLECTION], 0.0, 1.0, 0.3).unit("%"))
            .param(ParamSpec::new(KEYS[AM], 0.0, 1.0, 0.6).unit("%"))
            .param(ParamSpec::new(KEYS[TEST], 0.0, 1.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .field(FieldSpec::choice("vib_speed", &SPEED_KEYS, "manual")),
    ]
}

fn speed_from_key(key: &str) -> Option<i32> {
    SPEED_KEYS.iter().position(|k| *k == key).map(|p| p as i32)
}

/// Calf's `pseudo_sine_scl`: a ramp (the counter, 32 bits) mapped to a sinusoid-like value in 0..65536
fn pseudo_sine_scl(counter: i32) -> i32 {
    let v = f64::from(counter) * (1.0 / (65536.0 * 32768.0));
    (32768.0 + 32768.0 * (v - v * v * v) * (1.0 / 0.3849)) as i32
}

/// Calf's `lerp` in double
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Calf's `dsp::sanitize` for doubles (the filter states)
fn sanitize_d(v: f64) -> f64 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

/// A two-pole filter in Calf's direct form II, with its RBJ coefficients (`biquad_d2`)
#[derive(Clone, Copy, Debug)]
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
    /// Calf's `biquad_coeffs()`: a unit gain with no poles or zeros
    fn null() -> Biquad {
        Biquad { a0: 1.0, a1: 0.0, a2: 0.0, b1: 0.0, b2: 0.0, w1: 0.0, w2: 0.0 }
    }

    /// `set_lp_rbj(fc, q, sr)` with the float arguments Calf takes
    fn set_lp_rbj(&mut self, fc: f32, q: f32, sr: f32) {
        let omega = 2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = inv * (1.0 - cs) * 0.5;
        self.a2 = self.a0;
        self.a1 = self.a0 + self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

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

    /// `copy_coeffs`: the coefficients of another filter, the states kept
    fn copy_coeffs(&mut self, src: &Biquad) {
        self.a0 = src.a0;
        self.a1 = src.a1;
        self.a2 = src.a2;
        self.b1 = src.b1;
        self.b2 = src.b2;
    }

    /// `biquad_d2::process`: the input is cleared when it is not a normal number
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
        let k = f64::from(self.falloff).powf(len as f64) as f32;
        self.level = sanitize(self.level * k);
        self.clip = sanitize(self.clip * k);
    }
}

/// What a block of Calf's process takes from the knobs at its start
#[derive(Clone, Copy, Debug, Default)]
struct BlockSettings {
    /// Tap Offset, in 1/65536 of a sample units (Calf's `shift`)
    shift: i32,
    /// Tap Spacing, the same units (Calf's `pdelta`)
    pdelta: i32,
    /// FM Depth in samples times 100 (Calf's `md`, scaled by the rotor's 16-bit swing)
    md: i32,
    /// Mic Distance's mix: half of the other side at 0 %
    mix: f32,
    /// Reflection, and its square
    mix2: f32,
    mix3: f32,
    /// AM Depth
    am: f64,
}

struct RotarySpeaker {
    knobs: Knobs<11>,
    rate: u32,
    /// Speed Mode: Calf's `vibrato_mode` (0 off, 1 chorale, 2 tremolo, 3 hold, 4 mod wheel, 5 manual)
    vibrato_mode: i32,
    /// Current phases and phase deltas for bass and treble rotors
    phase_l: u32,
    dphase_l: u32,
    phase_h: u32,
    dphase_h: u32,
    /// The delay line the rotors read: its write position
    line: [f32; LINE],
    pos: usize,
    /// The 800 Hz split: [0] the left side, [1] the right side (the bass part)
    crossover1: [Biquad; 2],
    /// The band-pass of the treble part (2 kHz): [0] left, [1] right
    crossover2: [Biquad; 2],
    /// The band-pass of the horn's taps (1000 Hz times 4^Test): [0] left, [1] right
    damper: [Biquad; 2],
    /// Current rotation speed for bass rotor - automatic mode (-1..1)
    aspeed_l: f32,
    /// Current rotation speed for treble rotor - automatic mode (-1..1)
    aspeed_h: f32,
    /// Desired speed (0 = slow, 1 = fast, -1 = off) - automatic mode
    dspeed: f32,
    /// Current rotation speed for bass and treble rotors - manual mode, in rpm
    maspeed_l: f32,
    maspeed_h: f32,
    /// Frames of the current block (Calf's block: the settings are made at 0 and the speeds at the end)
    blk: u32,
    settings: BlockSettings,
    /// The levels in (L, R) and out (L, R), and their clip lights
    meters: [Vumeter; 4],
    /// The rotors' swings at the last frame (0..65536): the LEDs of the two rotors
    meter_l: i32,
    meter_h: i32,
}

impl RotarySpeaker {
    fn new(knobs: Knobs<11>, vibrato_mode: i32, rate: u32) -> RotarySpeaker {
        // Calf's setup(): the bass split at 800 Hz, Q 0.7, on both sides
        let mut lp = Biquad::null();
        lp.set_lp_rbj(800.0, 0.7, rate as f32);
        RotarySpeaker {
            knobs,
            rate,
            vibrato_mode,
            phase_l: 0,
            dphase_l: 0,
            phase_h: 0,
            dphase_h: 0,
            line: [0.0; LINE],
            pos: 0,
            crossover1: [lp, lp],
            crossover2: [Biquad::null(); 2],
            damper: [Biquad::null(); 2],
            aspeed_l: 1.0,
            aspeed_h: 1.0,
            dspeed: 0.0,
            maspeed_l: 0.0,
            maspeed_h: 0.0,
            blk: 0,
            settings: BlockSettings::default(),
            meters: [Vumeter::new(rate); 4],
            meter_l: 0,
            meter_h: 0,
        }
    }

    /// Calf's `rpm2dphase`: the phase step of a rotor at `rpm` (32-bit phase, shifted by two as Calf does)
    fn rpm2dphase(&self, rpm: f32) -> u32 {
        let v = (f64::from(rpm) / (60.0 * f64::from(self.rate))) * f64::from(1u32 << 30);
        (v as u32).wrapping_shl(2)
    }

    /// Calf's `update_speed`: the phase steps from the automatic speed factors
    fn update_speed(&mut self) {
        let speed_h = if self.aspeed_h >= 0.0 { 48.0 + 352.0 * self.aspeed_h } else { 48.0 * (1.0 + self.aspeed_h) };
        let speed_l = if self.aspeed_l >= 0.0 { 40.0 + 302.0 * self.aspeed_l } else { 40.0 * (1.0 + self.aspeed_l) };
        self.dphase_h = self.rpm2dphase(speed_h);
        self.dphase_l = self.rpm2dphase(speed_l);
    }

    /// Calf's `update_speed_manual`: the rotors move to the Treble and Bass Motor speeds, 200 rpm a second
    fn update_speed_manual(&mut self, delta: f32) {
        let ts = self.knobs.get(TREBLE);
        let bs = self.knobs.get(BASS);
        incr_towards(&mut self.maspeed_h, ts, delta * 200.0, delta * 200.0);
        incr_towards(&mut self.maspeed_l, bs, delta * 200.0, delta * 200.0);
        self.dphase_h = self.rpm2dphase(self.maspeed_h);
        self.dphase_l = self.rpm2dphase(self.maspeed_l);
    }

    /// Calf's `set_vibrato`: the speed target of the mode, then the phase steps. The hold pedal and the mod wheel
    /// read controllers the unit does not receive, so they stay at 0 (the slow speed)
    fn set_vibrato(&mut self) {
        if self.vibrato_mode == MANUAL {
            return;
        }
        if self.vibrato_mode == 0 {
            self.dspeed = -1.0;
        } else {
            let speed = (self.vibrato_mode - 1) as f32;
            let speed = if self.vibrato_mode == 3 || self.vibrato_mode == 4 { 0.0 } else { speed };
            self.dspeed = if speed < 0.5 { 0.0 } else { 1.0 };
        }
        self.update_speed();
    }

    /// Calf's `process` at its start: the speed set, the filters' settings and the taps' limits from the knobs
    fn block_start(&mut self) {
        self.set_vibrato();
        // Calf's bandpass of the treble part, and the horn's taps, both set again at each block
        let test = self.knobs.get(TEST);
        let mut bp = Biquad::null();
        bp.set_bp_rbj(2000.0, 0.7, f64::from(self.rate));
        self.crossover2[0].copy_coeffs(&bp);
        self.crossover2[1].copy_coeffs(&bp);
        let mut dp = Biquad::null();
        dp.set_bp_rbj(1000.0 * 4f64.powf(f64::from(test)), 0.7, f64::from(self.rate));
        self.damper[0].copy_coeffs(&dp);
        self.damper[1].copy_coeffs(&dp);
        let k = &self.knobs;
        self.settings = BlockSettings {
            shift: (300_000.0f32 * k.get(SHIFT)) as i32,
            pdelta: (300_000.0f32 * k.get(SPACING)) as i32,
            md: (100.0f32 * k.get(MOD_DEPTH)) as i32,
            mix: (0.5 * (1.0 - f64::from(k.get(MIC)))) as f32,
            mix2: k.get(REFLECTION),
            mix3: k.get(REFLECTION) * k.get(REFLECTION),
            am: f64::from(k.get(AM)),
        };
    }

    /// Calf's `process` at its end: the filters' cleanup, and the rotors' speeds for the next block
    fn block_end(&mut self) {
        for f in self.crossover1.iter_mut().chain(self.crossover2.iter_mut()).chain(self.damper.iter_mut()) {
            f.sanitize();
        }
        let delta = (f64::from(BLOCK) * 1.0 / f64::from(self.rate)) as f32;
        if self.vibrato_mode == MANUAL {
            self.update_speed_manual(delta);
        } else {
            let u1 = incr_towards(
                &mut self.aspeed_l,
                self.dspeed,
                (f64::from(delta) * 0.2) as f32,
                (f64::from(delta) * 0.14) as f32,
            );
            let u2 = incr_towards(&mut self.aspeed_h, self.dspeed, delta, (f64::from(delta) * 0.5) as f32);
            if u1 || u2 {
                self.set_vibrato();
            }
        }
    }

    /// The delay line at `delay` (Calf's `get_interp_1616`: the integer part in the high 16 bits, the fraction low)
    fn get_interp(&self, delay: u32) -> f32 {
        let udelay = ((delay & 0xFFFF) as f64 * (1.0 / 65536.0)) as f32;
        let d = (delay >> 16) as usize;
        let ppos = wrap(self.pos + LINE - d);
        let pppos = wrap(ppos + LINE - 1);
        let (a, b) = (self.line[ppos], self.line[pppos]);
        a + (b - a) * udelay
    }

    /// One frame: the rotors, the mics, and the blocks' bookkeeping
    fn sample(&mut self, in_l: f32, in_r: f32, level_in: f32, level_out: f32) -> [f32; 2] {
        if self.blk == 0 {
            self.block_start();
        }
        let in_l = in_l * level_in;
        let in_r = in_r * level_in;
        let in_mono = f64::from(f32::atan(0.5 * (in_l + in_r)));

        let (phase_l, phase_h) = (self.phase_l as i32, self.phase_h as i32);
        let (xl, yl) = (pseudo_sine_scl(phase_l), pseudo_sine_scl(self.phase_l.wrapping_add(0x4000_0000) as i32));
        let (xh, yh) = (pseudo_sine_scl(phase_h), pseudo_sine_scl(self.phase_h.wrapping_add(0x4000_0000) as i32));
        self.meter_l = xl;
        self.meter_h = xh;

        let s = self.settings;
        let (shift, pdelta, md) = (s.shift, s.pdelta, s.md);
        let (mix2, mix3, am) = (s.mix2, s.mix3, s.am);
        let t = |v: i32| v as u32;
        // the horn: the FM taps of each side, mixed with the other side's (Reflection)
        let fm_hi_l = self.get_interp(t(shift + md * xh))
            - mix2 * self.get_interp(t(shift + md * 65536 + pdelta - md * yh))
            + mix3 * self.get_interp(t(shift + md * 65536 + pdelta + pdelta - md * xh));
        let fm_hi_r = self.get_interp(t(shift + md * 65536 - md * yh))
            - mix2 * self.get_interp(t(shift + pdelta + md * xh))
            + mix3 * self.get_interp(t(shift + pdelta + pdelta + md * yh));
        let fm_hi_l = self.damper[0].process(f64::from(fm_hi_l));
        let fm_hi_r = self.damper[1].process(f64::from(fm_hi_r));
        let out_hi_l = lerp(in_mono, fm_hi_l, lerp(0.5, f64::from(xh) / 65536.0, am)) as f32;
        let out_hi_r = lerp(in_mono, fm_hi_r, lerp(0.5, f64::from(yh) / 65536.0, am)) as f32;

        // the drum: one tap per side
        let lo_l = f64::from(self.get_interp(t(shift + ((md * xl) >> 2))));
        let lo_r = f64::from(self.get_interp(t(shift + ((md * yl) >> 2))));
        let out_lo_l = lerp(in_mono, lo_l, lerp(0.5, f64::from(yl) / 65536.0, am)) as f32;
        let out_lo_r = lerp(in_mono, lo_r, lerp(0.5, f64::from(xl) / 65536.0, am)) as f32;

        let out_hi_l = self.crossover2[0].process(f64::from(out_hi_l)) as f32;
        let out_hi_r = self.crossover2[1].process(f64::from(out_hi_r)) as f32;
        let out_lo_l = self.crossover1[0].process(f64::from(out_lo_l)) as f32;
        let out_lo_r = self.crossover1[1].process(f64::from(out_lo_r)) as f32;

        let out_l = out_hi_l + out_lo_l;
        let out_r = out_hi_r + out_lo_r;
        let mix = s.mix;
        let mic_l = out_l + mix * (out_r - out_l);
        let mic_r = out_r + mix * (out_l - out_r);
        let (ol, or) = (mic_l * level_out, mic_r * level_out);

        self.line[self.pos] = in_mono as f32;
        self.pos = wrap(self.pos + 1);
        self.phase_l = self.phase_l.wrapping_add(self.dphase_l);
        self.phase_h = self.phase_h.wrapping_add(self.dphase_h);

        for (m, value) in self.meters.iter_mut().zip([in_l, in_r, ol, or]) {
            m.process(value);
        }
        self.blk += 1;
        if self.blk == BLOCK {
            self.blk = 0;
            self.block_end();
        }
        [ol, or]
    }
}

/// The delay line's index, wrapped once (the line is 1024 long, the index never reaches 2048)
fn wrap(a: usize) -> usize {
    if a >= LINE { a - LINE } else { a }
}

/// Calf's `incr_towards`: the speed moves to the target at the given rates, the flag tells whether it moved
fn incr_towards(aspeed: &mut f32, raspeed: f32, delta_decc: f32, delta_acc: f32) -> bool {
    if *aspeed < raspeed {
        *aspeed = raspeed.min(*aspeed + delta_acc);
        true
    } else if *aspeed > raspeed {
        *aspeed = raspeed.max(*aspeed - delta_decc);
        true
    } else {
        false
    }
}

impl Effect for RotarySpeaker {
    /// Mic Distance at 0 % puts both sides' mix at half: the two mics hear the same, the mono mean
    const MONO_REST: &'static [(usize, f32)] = &[(MIC, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1], level_in, level_out);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        // as a new unit: the rotors and their speeds from rest, the line and the filters empty
        self.blk = 0;
        self.phase_l = 0;
        self.phase_h = 0;
        self.dphase_l = 0;
        self.dphase_h = 0;
        self.maspeed_l = 0.0;
        self.maspeed_h = 0.0;
        self.aspeed_l = 1.0;
        self.aspeed_h = 1.0;
        self.dspeed = 0.0;
        self.line = [0.0; LINE];
        self.pos = 0;
        for f in self.crossover1.iter_mut().chain(self.crossover2.iter_mut()).chain(self.damper.iter_mut()) {
            f.w1 = 0.0;
            f.w2 = 0.0;
        }
        for m in &mut self.meters {
            *m = Vumeter::new(self.rate);
        }
        self.meter_l = 0;
        self.meter_h = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.line, &mut old.line);
        self.pos = old.pos;
        self.blk = old.blk;
        self.phase_l = old.phase_l;
        self.phase_h = old.phase_h;
        self.dphase_l = old.dphase_l;
        self.dphase_h = old.dphase_h;
        self.aspeed_l = old.aspeed_l;
        self.aspeed_h = old.aspeed_h;
        self.dspeed = old.dspeed;
        self.maspeed_l = old.maspeed_l;
        self.maspeed_h = old.maspeed_h;
        self.crossover1 = old.crossover1;
        self.crossover2 = old.crossover2;
        self.damper = old.damper;
        self.settings = old.settings;
        self.meters = old.meters;
        self.meter_l = old.meter_l;
        self.meter_h = old.meter_h;
        true
    }

    /// The live frame: the levels in (L, R) and out (L, R), the clip lights in the same order, then the low and the
    /// high rotor's LEDs (their swing, 0..1)
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0f32; 10];
        for (i, m) in self.meters.iter().enumerate() {
            v[i] = m.level;
            v[4 + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        v[8] = self.meter_l as f32 / 65536.0;
        v[9] = self.meter_h as f32 / 65536.0;
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let vibrato_mode = view.choice("vib_speed", speed_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(RotarySpeaker::new(knobs, vibrato_mode, rate)))
}
