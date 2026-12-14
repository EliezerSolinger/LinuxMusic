//! Calf Vintage Delay: a stereo tape-style echo with four ways of routing the two sides and an optional tone for the
//! repeats. Ported from Calf's `VintageDelay` (`modules_delay.cpp`, `vintage_delay_audio_module`; parameters from
//! `metadata.cpp`).
//!
//! Signal path, per sample: the input times Input Gain goes into each side's delay line, a line of 2^19 samples
//! (about 10.9 s at 48 kHz). Each line is read at its own time (Time L, Time R, in units of the note: BPM divided by
//! Subdivide), and the read is fed back into the same line (Feedback) and sent out (Wet). The routing (Mix mode)
//! decides which line feeds which side's output and feedback: Stereo, Ping-Pong (each side repeats the other's
//! echo), L then R, R then L (one side's repeats are read at the sum of both times). Dry adds the input, and Width
//! crosses the two outputs (100 % is straight, 0 % a mono sum). Medium puts the repeats through a tone: Plain
//! (nothing), Tape (a band-pass 4.5 kHz, Q 0.25), Old Tape (that band-pass and a low-pass at 6 kHz). The tone is
//! inside the loop, so each repeat is darker than the last. Output Gain follows.
//!
//! Timing: BPM, ms or Hz give the note from the unit's own value; Sync takes the host's tempo (the transport's bpm,
//! the rack's own clock). Calf's "Active" switch is not ported: the rack's bypass takes its place. Fragmentation,
//! Pattern Beats and Pattern Fragmentation are ported as the parameters Calf has, but the C++ does not use them (its
//! pattern mode is commented out, and its page is hidden in the GUI); they change nothing.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading).
//!
//! Calf's copyright (the source file, `modules_delay.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use lm_plugin::StateView;

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};

pub const ID: &str = "calf-vintagedelay";

/// Calf's delay memory per side: 2^19 samples, the read index wraps on it
const MAX_DELAY: usize = 524_288;
const ADDR_MASK: i32 = MAX_DELAY as i32 - 1;

/// The knobs, in the order of the schema's params (Calf's parameter order)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const SUBDIV: usize = 2;
const TIME_L: usize = 3;
const TIME_R: usize = 4;
const FEEDBACK: usize = 5;
const AMOUNT: usize = 6;
const DRY: usize = 7;
const WIDTH: usize = 8;
const BPM: usize = 9;
const MS: usize = 10;
const HZ: usize = 11;
const PBEATS: usize = 12;
const PFRAG: usize = 13;
const KEYS: [&str; 14] = [
    "level_in",
    "level_out",
    "subdiv",
    "time_l",
    "time_r",
    "feedback",
    "amount",
    "dry",
    "width",
    "bpm",
    "ms",
    "hz",
    "pbeats",
    "pfrag",
];

const TIMING_KEYS: [&str; 4] = ["bpm", "ms", "hz", "sync"];
const MIX_KEYS: [&str; 4] = ["stereo", "pingpong", "lr", "rl"];
const MEDIUM_KEYS: [&str; 3] = ["plain", "tape", "oldtape"];
const FRAGMENTATION_KEYS: [&str; 2] = ["repeating", "pattern"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-vintagedelay.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Input and Output Gain (64 each, the ranges) and Dry (4) add up to this much gain at most
    tests: TestHints { max_level: 64.0 * 64.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-vintagedelay", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[SUBDIV], 1.0, 16.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TIME_L], 1.0, 16.0, 3.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TIME_R], 1.0, 16.0, 5.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FEEDBACK], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 4.0, 0.25))
            .param(ParamSpec::new(KEYS[DRY], 0.0, 4.0, 1.0))
            .param(ParamSpec::new(KEYS[WIDTH], -1.0, 1.0, 1.0).unit("%"))
            .param(ParamSpec::new(KEYS[BPM], 30.0, 300.0, 120.0).unit("BPM"))
            .param(ParamSpec::new(KEYS[MS], 10.0, 2000.0, 500.0).scale(Scale::Stepped).unit("ms"))
            .param(ParamSpec::new(KEYS[HZ], 0.01, 100.0, 2.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[PBEATS], 1.0, 8.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[PFRAG], 1.0, 8.0, 4.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("timing", &TIMING_KEYS, "bpm"))
            .field(FieldSpec::choice("mix_mode", &MIX_KEYS, "pingpong"))
            .field(FieldSpec::choice("medium", &MEDIUM_KEYS, "tape"))
            .field(FieldSpec::choice("fragmentation", &FRAGMENTATION_KEYS, "repeating")),
    ]
}

/// Timing: where the note comes from (Calf's `timing`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timing {
    Bpm,
    Ms,
    Hz,
    Sync,
}

impl Timing {
    fn from_key(key: &str) -> Option<Timing> {
        Some(match key {
            "bpm" => Timing::Bpm,
            "ms" => Timing::Ms,
            "hz" => Timing::Hz,
            "sync" => Timing::Sync,
            _ => return None,
        })
    }
}

/// Mix mode: which line feeds which side (Calf's `MIXMODE_*`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mix {
    Stereo,
    PingPong,
    Lr,
    Rl,
}

impl Mix {
    fn from_key(key: &str) -> Option<Mix> {
        Some(match key {
            "stereo" => Mix::Stereo,
            "pingpong" => Mix::PingPong,
            "lr" => Mix::Lr,
            "rl" => Mix::Rl,
            _ => return None,
        })
    }
}

/// Medium: the tone in the loop (0 plain, 1 tape, 2 old tape)
fn medium_from_key(key: &str) -> Option<u8> {
    MEDIUM_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

fn fragmentation_from_key(key: &str) -> Option<u8> {
    FRAGMENTATION_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

/// Calf's `inertia<linear_ramp>` (`gain_smoothing`): a value that moves to its target over a fixed number of samples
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
    /// Calf's `gain_smoothing` at a sample rate: a ramp of sr/100 samples, starting at 0
    fn new(rate: u32) -> Ramped {
        Ramped::with_len((rate / 100).max(1))
    }

    /// A ramp of `len` samples, starting at 0 (Calf's `inertia` as made with a length of its own)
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

    /// `step()`: one step, the value not read
    fn step(&mut self) {
        if self.count > 0 {
            self.value += self.delta;
            self.count -= 1;
            if self.count == 0 {
                self.value = self.old;
            }
        }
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

/// Calf's `dsp::sanitize` for doubles (the filter states)
fn sanitize_d(v: f64) -> f64 {
    if v.abs() < 1.0 / 16_777_216.0 { 0.0 } else { v }
}

/// A two-pole filter in Calf's direct form II, with its RBJ coefficients (`biquad_d2`)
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

    /// `biquad_d2::process_lp`: the low-pass form (two zeros at -1)
    fn process_lp(&mut self, input: f64) -> f64 {
        let tmp = input - self.w1 * self.b1 - self.w2 * self.b2;
        let out = (tmp + self.w2 + self.w1 * 2.0) * self.a0;
        self.w2 = self.w1;
        self.w1 = tmp;
        out
    }

    fn sanitize(&mut self) {
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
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
        Vumeter { level: 0.0, falloff: 0.1f64.powf(1.0 / (f64::from(rate) * 1.0)) as f32, clip: 0.0, count_over: 0 }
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

struct VintageDelay {
    knobs: Knobs<14>,
    rate: u32,
    timing: Timing,
    mix: Mix,
    medium: u8,
    /// The host's tempo (the transport's bpm), for Sync
    host_bpm: f64,
    buffers: [Vec<f32>; 2],
    bufptr: i32,
    /// Samples written so far, saturating at the memory's size (Calf's `age`)
    age: i32,
    deltime_l: i32,
    deltime_r: i32,
    amt_left: Ramped,
    amt_right: Ramped,
    fb_left: Ramped,
    fb_right: Ramped,
    dry: Ramped,
    chmix: Ramped,
    /// The tone of each side: [0] the low-pass, [1] the band-pass
    filt_left: [Biquad; 2],
    filt_right: [Biquad; 2],
    meters: [Vumeter; 4],
}

impl VintageDelay {
    fn new(knobs: Knobs<14>, timing: Timing, mix: Mix, medium: u8, rate: u32) -> VintageDelay {
        // Calf's calc_filters: the same coefficients on both sides, from the sample rate alone
        let mut lp = Biquad::default();
        lp.set_lp_rbj(6000.0, 0.707f32, rate as f32);
        let mut bp = Biquad::default();
        bp.set_bp_rbj(4500.0, 0.25, f64::from(rate));
        let filt = [lp, bp];
        VintageDelay {
            knobs,
            rate,
            timing,
            mix,
            medium,
            host_bpm: 120.0,
            buffers: [vec![0.0; MAX_DELAY], vec![0.0; MAX_DELAY]],
            bufptr: 0,
            age: 0,
            deltime_l: 0,
            deltime_r: 0,
            amt_left: Ramped::new(rate),
            amt_right: Ramped::new(rate),
            fb_left: Ramped::new(rate),
            fb_right: Ramped::new(rate),
            // (Calf's set_sample_rate does not reach these two: they keep the ramp of 64 samples they are made with)
            dry: Ramped::with_len(64),
            chmix: Ramped::with_len(64),
            filt_left: filt,
            filt_right: filt,
            meters: [Vumeter::new(rate); 4],
        }
    }

    /// Calf's `params_changed`: the delay times and the targets of the gains, from the settings and the tempo
    fn update(&mut self) {
        let k = &self.knobs;
        // convert_periodic: the note's tempo, in beats per minute, from the unit's own value
        let bpm = match self.timing {
            Timing::Bpm => f64::from(k.get(BPM)),
            Timing::Ms => (1.0 / (f64::from(k.get(MS)) / 1000.0)) * 60.0,
            Timing::Hz => f64::from(k.get(HZ)) * 60.0,
            Timing::Sync => (self.host_bpm / 60.0) * 60.0,
        };
        let divide = k.get(SUBDIV);
        let unit = (60.0 * f64::from(self.rate) / (bpm * f64::from(divide))) as f32;
        let (tl, tr) = (k.get(TIME_L), k.get(TIME_R));
        self.deltime_l = (unit * tl).round_ties_even() as i32;
        self.deltime_r = (unit * tr).round_ties_even() as i32;
        let deltime_fb = self.deltime_l + self.deltime_r;
        let fb = k.get(FEEDBACK);
        let amount = k.get(AMOUNT);
        self.dry.set(k.get(DRY));
        match self.mix {
            Mix::Stereo => {
                self.fb_left.set(fb);
                self.fb_right.set((f64::from(fb)).powf(f64::from(tr / tl)) as f32);
                self.amt_left.set(amount);
                self.amt_right.set(amount);
            }
            Mix::PingPong => {
                self.fb_left.set(fb);
                self.fb_right.set(fb);
                self.amt_left.set(amount);
                self.amt_right.set(amount);
            }
            Mix::Lr => {
                self.fb_left.set(fb);
                self.fb_right.set(fb);
                self.amt_left.set(amount);
                let damp = f64::from(fb).powf(1.0 * f64::from(self.deltime_r) / f64::from(deltime_fb));
                self.amt_right.set((f64::from(amount) * damp) as f32);
            }
            Mix::Rl => {
                self.fb_left.set(fb);
                self.fb_right.set(fb);
                let damp = f64::from(fb).powf(1.0 * f64::from(self.deltime_l) / f64::from(deltime_fb));
                self.amt_left.set((f64::from(amount) * damp) as f32);
                self.amt_right.set(amount);
            }
        }
        self.chmix.set(((1.0f32 - k.get(WIDTH)) as f64 * 0.5) as f32);
    }

    /// The memory at `delay` samples back (the index wraps on the memory, as Calf's mask does)
    fn tap(&self, delay: i32) -> i32 {
        self.bufptr.wrapping_sub(delay) & ADDR_MASK
    }

    /// Calf's `delayline_impl`: a line with its feedback at the same tap
    fn line(age: i32, deltime: i32, dry: f32, delayed: f32, amt: &mut Ramped, fb: &mut Ramped) -> (f32, f32) {
        if age <= deltime {
            amt.step();
            fb.step();
            (0.0, dry)
        } else {
            let delayed = sanitize(delayed);
            let out = delayed * amt.get();
            (out, dry + delayed * fb.get())
        }
    }

    /// Calf's `delayline2_impl`: a line read at one tap, fed back from another
    fn line2(
        age: i32,
        deltime: i32,
        dry: f32,
        delayed: f32,
        delayed_fb: f32,
        amt: &mut Ramped,
        fb: &mut Ramped,
    ) -> (f32, f32) {
        if age <= deltime {
            amt.step();
            fb.step();
            (0.0, dry)
        } else {
            let out = sanitize(delayed * amt.get());
            let del = sanitize(dry + delayed_fb * fb.get());
            (out, del)
        }
    }

    /// Calf's `delay_mix`: the echoes, crossed by Width, and the dry input added
    fn mix_out(&mut self, dry_l: f32, dry_r: f32, out_l: f32, out_r: f32) -> [f32; 2] {
        let dry = self.dry.get();
        let chmix = self.chmix.get();
        let tmp_l = out_l + (out_r - out_l) * chmix;
        let tmp_r = out_r + (out_l - out_r) * chmix;
        [dry_l * dry + tmp_l, dry_r * dry + tmp_r]
    }

    /// The tone of a side, applied to the repeat as it goes into the memory (Calf filters the memory after each
    /// block: the same values, read at the same taps)
    fn tone(&mut self, side: usize, x: f32) -> f32 {
        let f = if side == 0 { &mut self.filt_left } else { &mut self.filt_right };
        match self.medium {
            2 => {
                let bp = f[1].process(f64::from(x));
                f[0].process_lp(bp) as f32
            }
            _ => f[1].process(f64::from(x)) as f32,
        }
    }

    fn sample(&mut self, in_l: f32, in_r: f32, level_in: f32, level_out: f32) -> [f32; 2] {
        let (inl, inr) = (in_l * level_in, in_r * level_in);
        let age = self.age;
        let ([out_l, out_r], [del_l, del_r]) = match self.mix {
            Mix::Stereo | Mix::PingPong => {
                let v = usize::from(self.mix == Mix::PingPong);
                let tl = self.buffers[v][self.tap(self.deltime_l) as usize];
                let tr = self.buffers[1 - v][self.tap(self.deltime_r) as usize];
                let (ol, dl) = Self::line(age, self.deltime_l, inl, tl, &mut self.amt_left, &mut self.fb_left);
                let (or, dr) = Self::line(age, self.deltime_r, inr, tr, &mut self.amt_right, &mut self.fb_right);
                let out = self.mix_out(inl, inr, ol, or);
                (out, [dl, dr])
            }
            Mix::Lr | Mix::Rl => {
                let v = usize::from(self.mix == Mix::Rl);
                let deltime_fb = self.deltime_l + self.deltime_r;
                let dl_corr = if self.mix == Mix::Rl { deltime_fb } else { self.deltime_l };
                let dr_corr = if self.mix == Mix::Lr { deltime_fb } else { self.deltime_r };
                let tl = self.buffers[v][self.tap(dl_corr) as usize];
                let tl_fb = self.buffers[v][self.tap(deltime_fb) as usize];
                let tr = self.buffers[1 - v][self.tap(dr_corr) as usize];
                let tr_fb = self.buffers[1 - v][self.tap(deltime_fb) as usize];
                let (ol, dl) = Self::line2(age, self.deltime_l, inl, tl, tl_fb, &mut self.amt_left, &mut self.fb_left);
                let (or, dr) =
                    Self::line2(age, self.deltime_r, inr, tr, tr_fb, &mut self.amt_right, &mut self.fb_right);
                let out = self.mix_out(inl, inr, ol, or);
                (out, [dl, dr])
            }
        };
        self.age = (age + 1).min(MAX_DELAY as i32);
        let w = self.bufptr as usize;
        let (store_l, store_r) =
            if self.medium > 0 { (self.tone(0, del_l), self.tone(1, del_r)) } else { (del_l, del_r) };
        self.buffers[0][w] = store_l;
        self.buffers[1][w] = store_r;
        self.bufptr = (self.bufptr + 1) & ADDR_MASK;
        let (ol, or) = (out_l * level_out, out_r * level_out);
        for (m, value) in self.meters.iter_mut().zip([inl, inr, ol, or]) {
            m.process(value);
        }
        [ol, or]
    }
}

impl Effect for VintageDelay {
    /// Calf's Width: how far the two sides are crossed. At rest (straight) it does nothing to a mono signal's sides
    const MONO_REST: &'static [(usize, f32)] = &[(WIDTH, 1.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// Sync: the host's tempo
    fn transport(&mut self, t: &Transport) {
        self.host_bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1], level_in, level_out);
        }
        // Calf's per-block cleanup of the tone's memories
        if self.medium > 0 {
            for f in self.filt_left.iter_mut().chain(self.filt_right.iter_mut()) {
                f.sanitize();
            }
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for b in &mut self.buffers {
            b.fill(0.0);
        }
        self.bufptr = 0;
        self.age = 0;
        for f in self.filt_left.iter_mut().chain(self.filt_right.iter_mut()) {
            f.w1 = 0.0;
            f.w2 = 0.0;
        }
        // the smoothers start again from 0, as a new unit's do: a mono channel's copy (built after a silent piece)
        // then starts as a stereo one does
        for r in [
            &mut self.amt_left,
            &mut self.amt_right,
            &mut self.fb_left,
            &mut self.fb_right,
            &mut self.dry,
            &mut self.chmix,
        ] {
            *r = Ramped { value: 0.0, old: 0.0, count: 0, delta: 0.0, ..*r };
        }
        let rate = self.rate;
        for m in &mut self.meters {
            *m = Vumeter::new(rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.buffers, &mut old.buffers);
        self.bufptr = old.bufptr;
        self.age = old.age;
        self.filt_left = old.filt_left;
        self.filt_right = old.filt_right;
        self.amt_left = old.amt_left;
        self.amt_right = old.amt_right;
        self.fb_left = old.fb_left;
        self.fb_right = old.fb_right;
        self.dry = old.dry;
        self.chmix = old.chmix;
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
    let timing = view.choice("timing", Timing::from_key)?;
    let mix = view.choice("mix_mode", Mix::from_key)?;
    let medium = view.choice("medium", medium_from_key)?;
    // Fragmentation is read so that a bad key is refused, and then unused (Calf's pattern mode is not in its code)
    let _fragmentation = view.choice("fragmentation", fragmentation_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(VintageDelay::new(knobs, timing, mix, medium, rate)))
}
