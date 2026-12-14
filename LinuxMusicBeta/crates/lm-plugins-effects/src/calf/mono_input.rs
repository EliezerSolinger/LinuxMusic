//! Calf Mono Input: one signal in, two out. It turns a mono signal into a stereo one with a level in and out, a
//! softclip (`atan` of the signal at S/C Level, normalised to unity at the origin), a mute and a phase switch per side,
//! a delay of one side against the other, a stereo base, a stereo phase rotation and a balance of the output. Ported
//! from Calf's `mono_audio_module` (`modules_tools.cpp`, "MONO INPUT by Markus Schmidt"; the parameters from
//! `metadata.cpp`, `mono_metadata`, the port `MonoInput`).
//!
//! In the program an effect has as many outputs as inputs, so on a stereo channel the input is the mean of the two
//! sides, as Calf's one input; the output is Calf's two outputs, side by side. On a mono channel (a last odd channel)
//! the input is the signal itself, and the output is the mean of Calf's two outputs (the fold: see
//! [`crate::effect::EffectProcessor`]).
//!
//! Signal path, per frame, in Calf's order and float arithmetic: the input times Input Gain; the softclip, if on; the
//! input meter. Then Mute L and Mute R (a side silent), Phase L and Phase R (a side inverted; the sides are the same
//! before this, so a phase switch makes them apart). Then the Delay: a positive delay holds the right side back by that
//! many milliseconds, a negative one the left; the delay line is interleaved and holds 50 ms of each side. Calf reads
//! the interleaved line back `srate * ms / 1000` samples, which is half as many frames as the milliseconds say; here the
//! delay is the time shown (the defect fixed on 09/12: the A/B references are rendered with Calf's Delay at twice the
//! port's value, which is the same delay in Calf's own reading). Then the Stereo Base (a negative base is halved first):
//! each side takes the other's part. Then the Stereo Phase: the pair turned by that many degrees. Then the Balance Out
//! (the side the balance moves down is scaled), and the Output Gain.
//!
//! Mono channels: the two outputs are what the sides make of one signal, so the knobs that only set the sides apart
//! (Balance Out, Mute L and R, Phase L and R, Delay, Stereo Base, Stereo Phase) rest at their values that do nothing
//! ([`Effect::MONO_REST`]). With the defaults the mono channel is the signal itself, at Input and Output Gain. The
//! reported latency is 0, as Calf's (the delay line adds none). Calf's Bypass is not ported (the rack bypasses).
//!
//! Meters (the live frame): the peak of the input (after the softclip) and of each output side, falling 20 dB a second
//! (Calf's `vumeters`, one second for 20 dB), then the clip light of each of the three (three samples over 0 dBFS,
//! fading, shown as 1 while lit). Six little-endian `f32`s in that order: meter_in, meter_outL, meter_outR, clip_in,
//! clip_outL, clip_outR.
//!
//! Calf's copyright (the source file, `modules_tools.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen. LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::Vumeter;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-monoinput";

/// The live frame: six `f32`, see the header
const FRAME_BYTES: usize = 6 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the bypass and the meters left out)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const BALANCE_OUT: usize = 2;
const SOFTCLIP: usize = 3;
const MUTE_L: usize = 4;
const MUTE_R: usize = 5;
const PHASE_L: usize = 6;
const PHASE_R: usize = 7;
const DELAY: usize = 8;
const STEREO_BASE: usize = 9;
const STEREO_PHASE: usize = 10;
const SC_LEVEL: usize = 11;
const KNOBS: usize = 12;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "balance_out",
    "softclip",
    "mutel",
    "muter",
    "phasel",
    "phaser",
    "delay",
    "stereo_base",
    "stereo_phase",
    "sc_level",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-monoinput.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Input and Output Gain (64 each) on a signal the softclip's gain (100) may drive, the stereo base may double a
    // side and the phase rotation may add the two sides once more: what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 100.0 * 2.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-monoinput", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[BALANCE_OUT], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SOFTCLIP], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[MUTE_L], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[MUTE_R], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[PHASE_L], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[PHASE_R], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[DELAY], -20.0, 20.0, 0.0).unit("ms"))
            .param(ParamSpec::new(KEYS[STEREO_BASE], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[STEREO_PHASE], 0.0, 360.0, 0.0).unit("deg"))
            .param(ParamSpec::new(KEYS[SC_LEVEL], 1.0, 100.0, 1.0).scale(Scale::Log)),
    ]
}

/// The settings of one piece, in float as Calf's `params_changed` and `process` read them
#[derive(Clone, Copy, Debug)]
struct Setting {
    level_in: f32,
    level_out: f32,
    balance_out: f32,
    softclip: bool,
    inv_atan: f32,
    sc: f32,
    mute: [bool; 2],
    inverted: [bool; 2],
    /// The delay's offset in the interleaved line (two samples a frame; 0 for none), and which side it is held on (true:
    /// the right side)
    delay_back: usize,
    delay_right: bool,
    stereo_base: f32,
    cos: f32,
    sin: f32,
}

/// The state of one unit: the delay line (interleaved, 50 ms of each side, Calf's `buffer`), its position, the meters
struct Mono {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// The delay line, interleaved left and right (Calf's `buffer`)
    buffer: Vec<f32>,
    pos: usize,
    /// The input, and the two outputs
    meter_in: Vumeter,
    meter_out: [Vumeter; 2],
}

impl Mono {
    fn new(knobs: Knobs<KNOBS>, rate: u32) -> Mono {
        let rate_f = f64::from(rate);
        Mono {
            knobs,
            rate,
            // Calf's `(int)(srate * 0.05 * 2)`: the interleaved line of 50 ms
            buffer: vec![0.0; (rate_f * 0.05 * 2.0) as usize],
            pos: 0,
            meter_in: Vumeter::new(1.0, rate_f),
            meter_out: [Vumeter::new(1.0, rate_f); 2],
        }
    }

    /// Calf's `params_changed`, read at each piece (the events cut the pieces where a knob moves)
    fn setting(&self) -> Setting {
        let k = &self.knobs;
        // Calf's `_inv_atan_shape` (double, stored in float) and the stereo phase's coefficients (float, from a double
        // cosine and sine of the angle in radians)
        let sc = k.get(SC_LEVEL);
        let angle = f64::from(k.get(STEREO_PHASE) / 180.0_f32) * std::f64::consts::PI;
        // the delay in frames, as Calf computes it (`srate * (|delay| / 1000)` in float, truncated); the line is
        // interleaved, so the offset back is two samples a frame. Calf reads `srate * ms / 1000` samples back, half the
        // frames the milliseconds say; this port reads the frames the milliseconds say (the defect fixed on 09/12)
        let delay = k.get(DELAY);
        let frames = (self.rate as f32 * (delay.abs() / 1000.0_f32)) as usize;
        Setting {
            level_in: k.get(LEVEL_IN),
            level_out: k.get(LEVEL_OUT),
            balance_out: k.get(BALANCE_OUT),
            softclip: k.on(SOFTCLIP),
            inv_atan: (1.0 / f64::from(sc).atan()) as f32,
            sc,
            mute: [k.on(MUTE_L), k.on(MUTE_R)],
            inverted: [k.on(PHASE_L), k.on(PHASE_R)],
            delay_back: if delay == 0.0 { 0 } else { 2 * frames },
            delay_right: delay > 0.0,
            stereo_base: k.get(STEREO_BASE),
            cos: angle.cos() as f32,
            sin: angle.sin() as f32,
        }
    }

    /// One frame of the unit (Calf's per-sample loop): the input is one signal, the output the two sides
    #[inline]
    fn frame(&mut self, x: f32, s: &Setting) -> [f32; 2] {
        let mut l = x * s.level_in;
        if s.softclip {
            l = s.inv_atan * (l * s.sc).atan();
        }
        // the sides are the same signal here, as Calf's R is L before the mute and the phase
        self.meter_in.process(l);
        let mut r = l;

        // mute and phase, per side
        if s.mute[0] {
            l = 0.0;
        }
        if s.mute[1] {
            r = 0.0;
        }
        if s.inverted[0] {
            l = -l;
        }
        if s.inverted[1] {
            r = -r;
        }

        // the delay line: both sides are written, and one is read back the delay's frames late
        let len = self.buffer.len();
        self.buffer[self.pos] = l;
        self.buffer[self.pos + 1] = r;
        if s.delay_back > 0 {
            let back = s.delay_back;
            if s.delay_right {
                r = self.buffer[(self.pos + len - back + 1) % len];
            } else {
                l = self.buffer[(self.pos + len - back) % len];
            }
        }

        // the stereo base (a negative one is halved), then the stereo phase
        let mut sb = s.stereo_base;
        if sb < 0.0 {
            sb *= 0.5;
        }
        let (bl, br) = (l + sb * l - sb * r, r + sb * r - sb * l);
        let (pl, pr) = (bl * s.cos - br * s.sin, bl * s.sin + br * s.cos);
        self.pos = (self.pos + 2) % len;

        // the balance out, then the output gain
        let mut l = pl * (1.0 - s.balance_out.max(0.0));
        let mut r = pr * (1.0 + s.balance_out.min(0.0));
        l *= s.level_out;
        r *= s.level_out;

        self.meter_out[0].process(l);
        self.meter_out[1].process(r);
        [l, r]
    }
}

impl Effect for Mono {
    /// Calf's mono input on one channel: the sides are the same, so the knobs that set them apart rest (see the header)
    const MONO_REST: &'static [(usize, f32)] = &[
        (BALANCE_OUT, 0.0),
        (MUTE_L, 0.0),
        (MUTE_R, 0.0),
        (PHASE_L, 0.0),
        (PHASE_R, 0.0),
        (DELAY, 0.0),
        (STEREO_BASE, 0.0),
        (STEREO_PHASE, 0.0),
    ];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.setting();
        for frame in frames.iter_mut() {
            // the input is the mean of the two sides (one signal on a mono channel, the sides' mean on a stereo one)
            let x = 0.5 * (frame[0] + frame[1]);
            *frame = self.frame(x, &s);
        }
        self.meter_in.fall(frames.len());
        for m in &mut self.meter_out {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.pos = 0;
        let rate = f64::from(self.rate);
        self.meter_in = Vumeter::new(1.0, rate);
        self.meter_out = [Vumeter::new(1.0, rate); 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.buffer.len() == self.buffer.len() {
            std::mem::swap(&mut self.buffer, &mut old.buffer);
            self.pos = old.pos;
        }
        self.meter_in = old.meter_in;
        self.meter_out = old.meter_out;
        self.knobs.adopt(&old.knobs);
        true
    }

    /// The live frame: the input's level, the two outputs' levels, then the three clip lights
    fn display(&mut self, frame: &mut [u8]) {
        let clip = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        let v = [
            self.meter_in.level,
            self.meter_out[0].level,
            self.meter_out[1].level,
            clip(&self.meter_in),
            clip(&self.meter_out[0]),
            clip(&self.meter_out[1]),
        ];
        put_f32s(frame, &v[..FRAME_BYTES / 4]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Mono::new(knobs, rate)))
}
