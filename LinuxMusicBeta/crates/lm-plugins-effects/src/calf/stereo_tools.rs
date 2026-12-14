//! Calf Stereo Tools: a stereo matrix (left/right, mid/side, the mono sums and the flips), with the sides' levels and
//! balance, a mute and a phase switch per side, a delay of one side against the other, a stereo base, a stereo phase
//! rotation, the balance and the level of the output, and a soft clip of the input. Ported from Calf's
//! `stereo_audio_module` (`modules_tools.cpp`, "STEREO TOOLS by Markus Schmidt"; the parameters from `metadata.cpp`,
//! `stereo_metadata`).
//!
//! Signal path, per frame, in Calf's order: the input times Input Gain; the balance of the input (Balance In moves the
//! left or the right down, whichever is the far side); the soft clip, if Softclip is on (`atan` of the side at S/C
//! Level, normalised to unity at the origin); the input meters. Then the Mode matrix, with S Level, S Bal, M Level and
//! M Pan: LR > LR (the default: the sides as they are, the mid and the side recombined with the levels and pans),
//! LR > MS (mid and side out of the pair), MS > LR (the pair read as mid and side), LR > LL and LR > RR (one side
//! copied to both), LR > L+R (the mean of the two on both sides), and LR > RL (the sides swapped, then LR > LR). Then
//! Mute L and Mute R (a side silent), Phase L and Phase R (a side inverted). Then the Delay: a positive delay holds the
//! right side back by that many milliseconds, a negative one the left; the delay line is interleaved and holds 50 ms
//! of each side. Calf reads the interleaved line back `srate * ms / 1000` samples, which is half as many frames as the
//! milliseconds say; here the delay is the time shown (the defect fixed on 09/12: the A/B references are rendered with
//! Calf's Delay at twice the port's value, which is the same delay in Calf's own reading). Then the Stereo Base (a
//! negative base is halved first): each side takes the other's part. Then the Stereo Phase: the pair turned by that
//! many degrees. Then the Balance Out, and the Output Gain.
//!
//! Mono channels (a last odd channel): the two sides are the same signal, so the knobs that only set the sides apart
//! (Balance In and Out, Mute L and R, Phase L and R, S Level, S Bal, M Pan, Stereo Base, Delay, Stereo Phase) rest at
//! their values that do nothing ([`Effect::MONO_REST`]); the Mode is a choice of the channel and stays as set. With
//! the defaults the mono channel is the signal itself: the sides are equal, so their side is zero and the stereo phase
//! is 0. The reported latency is 0, as Calf's (the delay line adds none to the sides). Calf's Bypass is
//! not ported (the rack bypasses).
//!
//! Meters (the live frame): the peak of the input and of the output of each side, falling 20 dB a second (Calf's
//! `vumeters`, one second for 20 dB), then the clip light of each of the four (three samples over 0 dBFS, fading),
//! then the Phase Correlation (Calf's `meter_phase`: the phase of the last frame, `sin` of the ratio of the difference to
//! the sum, 0 when a side is under -60 dBFS). Nine little-endian `f32`s in that order: meter_inL, meter_inR, meter_outL,
//! meter_outR, clip_inL, clip_inR, clip_outL, clip_outR, meter_phase.
//!
//! Calf's copyright (the source file, `modules_tools.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen. LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::Vumeter;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-stereotools";

/// The live frame: nine `f32`, see the header
const FRAME_BYTES: usize = 9 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, the meters, the switch of the bypass and the
/// Mode choice left out)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const BALANCE_IN: usize = 2;
const BALANCE_OUT: usize = 3;
const SOFTCLIP: usize = 4;
const MUTE_L: usize = 5;
const MUTE_R: usize = 6;
const PHASE_L: usize = 7;
const PHASE_R: usize = 8;
const S_LEVEL: usize = 9;
const S_BAL: usize = 10;
const M_LEVEL: usize = 11;
const M_PAN: usize = 12;
const STEREO_BASE: usize = 13;
const DELAY: usize = 14;
const SC_LEVEL: usize = 15;
const STEREO_PHASE: usize = 16;
const KNOBS: usize = 17;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "balance_in",
    "balance_out",
    "softclip",
    "mutel",
    "muter",
    "phasel",
    "phaser",
    "slev",
    "sbal",
    "mlev",
    "mpan",
    "stereo_base",
    "delay",
    "sc_level",
    "stereo_phase",
];

/// Calf's Mode choices (`stereo_mode_names`), in its order: the field's keys are the texts in lower case, without the
/// punctuation (the face reads them so)
const MODE_KEYS: [&str; 7] = [
    "lr_lr_stereo_default",
    "lr_ms_stereo_to_mid_side",
    "ms_lr_mid_side_to_stereo",
    "lr_ll_mono_left_channel",
    "lr_rr_mono_right_channel",
    "lr_l_r_mono_sum_l_r",
    "lr_rl_stereo_flip_channels",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-stereotools.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // Input and Output Gain (64 each) on a matrix whose mid and side may add up to 64 + 64 (both Levels at the top), the
    // stereo base may triple a side, and the phase rotation may add the two sides once more: 64 x 128 x 3 x 2 x 64 is
    // what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 128.0 * 3.0 * 2.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-stereotools", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[BALANCE_IN], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[BALANCE_OUT], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SOFTCLIP], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[MUTE_L], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[MUTE_R], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[PHASE_L], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[PHASE_R], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[S_LEVEL], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[S_BAL], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[M_LEVEL], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[M_PAN], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[STEREO_BASE], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[DELAY], -20.0, 20.0, 0.0).unit("ms"))
            .param(ParamSpec::new(KEYS[SC_LEVEL], 1.0, 100.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[STEREO_PHASE], 0.0, 360.0, 0.0).unit("deg"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, MODE_KEYS[0])),
    ]
}

fn mode_from_key(key: &str) -> Option<usize> {
    MODE_KEYS.iter().position(|k| *k == key)
}

/// The settings of one piece, in double: read once per piece (the events cut the pieces where a knob moves)
#[derive(Clone, Copy, Debug)]
struct Setting {
    level_in: f64,
    level_out: f64,
    balance_in: f64,
    balance_out: f64,
    softclip: bool,
    inv_atan: f64,
    sc: f64,
    mute: [bool; 2],
    inverted: [bool; 2],
    s_level: f64,
    s_bal: f64,
    m_level: f64,
    m_pan: f64,
    stereo_base: f64,
    /// The delay's offset in the interleaved line (two samples a frame; 0 for none), and which side it is held on (true:
    /// the right side)
    delay_back: usize,
    delay_right: bool,
    cos: f64,
    sin: f64,
}

/// The state of one unit: the delay line (interleaved, 50 ms of each side, Calf's `buffer`), its position, the
/// meters and the settings
struct Stereo {
    knobs: Knobs<KNOBS>,
    rate: u32,
    mode: usize,
    /// The delay line, interleaved left and right (Calf's `buffer`)
    buffer: Vec<f64>,
    pos: usize,
    meter_in: [Vumeter; 2],
    meter_out: [Vumeter; 2],
    /// Calf's `meter_phase`, the last frame's
    phase: f32,
}

impl Stereo {
    fn new(knobs: Knobs<KNOBS>, mode: usize, rate: u32) -> Stereo {
        let rate_f = f64::from(rate);
        Stereo {
            knobs,
            rate,
            mode,
            // Calf's `(int)(srate * 0.05 * 2)`: the interleaved line of 50 ms
            buffer: vec![0.0; (rate_f * 0.05 * 2.0) as usize],
            pos: 0,
            meter_in: [Vumeter::new(1.0, rate_f); 2],
            meter_out: [Vumeter::new(1.0, rate_f); 2],
            phase: 0.0,
        }
    }

    /// Calf's `params_changed`, read at each piece: the settings (the stereo phase, the soft clip's shape, the delay in
    /// frames)
    fn setting(&self) -> Setting {
        let k = &self.knobs;
        // the stereo phase's rotation, as Calf's: its angle in float, then the cosine and the sine in double
        let angle = f64::from(k.get(STEREO_PHASE) / 180.0_f32) * std::f64::consts::PI;
        let sc = f64::from(k.get(SC_LEVEL));
        // the delay in frames, as Calf computes it (`srate * (|delay| / 1000)` in float, truncated); the line is
        // interleaved, so the offset back is two samples a frame. Calf reads `srate * ms / 1000` samples back, half the
        // frames the milliseconds say; this port reads the frames the milliseconds say (the defect fixed on 09/12)
        let frames = (self.rate as f32 * (k.get(DELAY).abs() / 1000.0_f32)) as usize;
        let nbuf = 2 * frames;
        let delay = k.get(DELAY);
        Setting {
            level_in: f64::from(k.get(LEVEL_IN)),
            level_out: f64::from(k.get(LEVEL_OUT)),
            balance_in: f64::from(k.get(BALANCE_IN)),
            balance_out: f64::from(k.get(BALANCE_OUT)),
            softclip: k.on(SOFTCLIP),
            inv_atan: 1.0 / sc.atan(),
            sc,
            mute: [k.on(MUTE_L), k.on(MUTE_R)],
            inverted: [k.on(PHASE_L), k.on(PHASE_R)],
            s_level: f64::from(k.get(S_LEVEL)),
            s_bal: f64::from(k.get(S_BAL)),
            m_level: f64::from(k.get(M_LEVEL)),
            m_pan: f64::from(k.get(M_PAN)),
            stereo_base: f64::from(k.get(STEREO_BASE)),
            delay_back: if delay == 0.0 { 0 } else { nbuf },
            delay_right: delay > 0.0,
            cos: angle.cos(),
            sin: angle.sin(),
        }
    }

    /// The Mode's stereo matrix of the pair as Calf's LR > LR (`m` and `s` of the pair, the levels and pans)
    fn lr_lr(l: f64, r: f64, s: &Setting, s_bal: f64, m_pan: f64) -> (f64, f64) {
        let m = (l + r) * 0.5;
        let side = (l - r) * 0.5;
        let out_l = m * s.m_level * (2.0 - m_pan).min(1.0) + side * s.s_level * (2.0 - s_bal).min(1.0);
        let out_r = m * s.m_level * m_pan.min(1.0) - side * s.s_level * s_bal.min(1.0);
        (out_l, out_r)
    }

    /// Calf's Mode matrix of a pair (the modes 0 to 6)
    fn matrix(&self, mut l: f64, mut r: f64, s: &Setting) -> (f64, f64) {
        let s_bal = 1.0 + s.s_bal;
        let m_pan = 1.0 + s.m_pan;
        match self.mode {
            0 => Self::lr_lr(l, r, s, s_bal, m_pan),
            1 => {
                let a = l * (2.0 - s_bal).min(1.0);
                let b = r * s_bal.min(1.0);
                (0.5 * (a + b) * s.m_level, 0.5 * (a - b) * s.s_level)
            }
            2 => {
                let out_l = l * s.m_level * (2.0 - m_pan).min(1.0) + r * s.s_level * (2.0 - s_bal).min(1.0);
                let out_r = l * s.m_level * m_pan.min(1.0) - r * s.s_level * s_bal.min(1.0);
                (out_l, out_r)
            }
            3 => (l, l),
            4 => (r, r),
            5 => {
                let sum = (l + r) / 2.0;
                (sum, sum)
            }
            _ => {
                std::mem::swap(&mut l, &mut r);
                Self::lr_lr(l, r, s, s_bal, m_pan)
            }
        }
    }

    /// One frame of the unit (Calf's per-sample loop, the stereo case)
    #[inline]
    fn frame(&mut self, x: [f32; 2], s: &Setting) -> [f32; 2] {
        let mut l = f64::from(x[0]) * s.level_in;
        let mut r = f64::from(x[1]) * s.level_in;
        l *= 1.0 - s.balance_in.max(0.0);
        r *= 1.0 + s.balance_in.min(0.0);
        if s.softclip {
            r = s.inv_atan * (r * s.sc).atan();
            l = s.inv_atan * (l * s.sc).atan();
        }
        self.meter_in[0].process(l as f32);
        self.meter_in[1].process(r as f32);

        let (ml, mr) = self.matrix(l, r, s);
        let (mut l, mut r) = (ml, mr);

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
        let sb = if s.stereo_base < 0.0 { s.stereo_base * 0.5 } else { s.stereo_base };
        let (bl, br) = (l + sb * l - sb * r, r + sb * r - sb * l);
        let (pl, pr) = (bl * s.cos - br * s.sin, bl * s.sin + br * s.cos);
        self.pos = (self.pos + 2) % len;

        let mut l = pl * (1.0 - s.balance_out.max(0.0));
        let mut r = pr * (1.0 + s.balance_out.min(0.0));
        l *= s.level_out;
        r *= s.level_out;

        self.meter_out[0].process(l as f32);
        self.meter_out[1].process(r as f32);

        // Calf's phase correlation (the sides' difference over their sum, as a sine)
        self.phase = if l.abs() > 0.001 && r.abs() > 0.001 {
            let sum = l + r;
            (if sum.abs() > 1e-9 { ((l - r) / sum).abs().sin() } else { 0.0 }).abs() as f32
        } else {
            0.0
        };

        [l as f32, r as f32]
    }
}

impl Effect for Stereo {
    /// Calf's stereo tools on one channel: both sides the same, so the knobs that set them apart rest (see the header)
    const MONO_REST: &'static [(usize, f32)] = &[
        (BALANCE_IN, 0.0),
        (BALANCE_OUT, 0.0),
        (MUTE_L, 0.0),
        (MUTE_R, 0.0),
        (PHASE_L, 0.0),
        (PHASE_R, 0.0),
        (S_LEVEL, 1.0),
        (S_BAL, 0.0),
        (M_PAN, 0.0),
        (STEREO_BASE, 0.0),
        (DELAY, 0.0),
        (STEREO_PHASE, 0.0),
    ];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.setting();
        for frame in frames.iter_mut() {
            *frame = self.frame(*frame, &s);
        }
        for m in self.meter_in.iter_mut().chain(self.meter_out.iter_mut()) {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.pos = 0;
        let rate = f64::from(self.rate);
        self.meter_in = [Vumeter::new(1.0, rate); 2];
        self.meter_out = [Vumeter::new(1.0, rate); 2];
        self.phase = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.buffer.len() == self.buffer.len() {
            std::mem::swap(&mut self.buffer, &mut old.buffer);
            self.pos = old.pos;
        }
        self.meter_in = old.meter_in;
        self.meter_out = old.meter_out;
        self.phase = old.phase;
        self.knobs.adopt(&old.knobs);
        true
    }

    /// The live frame: the input and output levels of each side, their clip lights, then the phase correlation
    fn display(&mut self, frame: &mut [u8]) {
        let clip = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        let v = [
            self.meter_in[0].level,
            self.meter_in[1].level,
            self.meter_out[0].level,
            self.meter_out[1].level,
            clip(&self.meter_in[0]),
            clip(&self.meter_in[1]),
            clip(&self.meter_out[0]),
            clip(&self.meter_out[1]),
            self.phase,
        ];
        put_f32s(frame, &v[..FRAME_BYTES / 4]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", mode_from_key)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Stereo::new(knobs, mode, rate)))
}
