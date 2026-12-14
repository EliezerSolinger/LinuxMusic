//! Calf Emphasis: the pre-emphasis and de-emphasis curves of the record and broadcast media (the RIAA of the vinyl
//! disc, Columbia, EMI and BSI for the old 78 rpm records, the CD's and the FM broadcast's 50 and 75 microseconds, and
//! the FM curves with their Kaiser-filter style shelf): Reproduction undoes the recording's curve, Production makes it.
//!
//! Ported from the Calf Studio Gear C++ (`legado/plugins/LadspaEffect/calf/veal/src/modules_filter.cpp` and the class
//! `emphasis_audio_module` in `calf/modules_filter.h`; the curves from the class `riaacurve` in `calf/loudness.h`; the
//! biquads from `calf/biquad.h`; the meters from `calf/vumeter.h`). The unit is by Damien Zammit. Copyright (C)
//! 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and others (`modules_filter.cpp`, `modules_filter.h`)
//! and Copyright (C) 2001-2007 Krzysztof Foltman (`loudness.h`).
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The signal path, as the original has it: the input gain (metered in), the curve per side (the RIAA-style analog
//! prototype, three time constants, bilinear-transformed and normalised to 0 dB at 1 kHz; or, for the two FM-KF types,
//! a high shelf at the Nyquist's gain; behind a brick-wall low-pass at 0.45 sr (at most 21 kHz) for the curves that have
//! one), the output gain (metered out and clip-flagged). The states are cleaned every eight samples, as the original
//! does.
//!
//! NOT PORTED: the bypass switch (the rack's). The frequency-response graph is the window's, not the processor's.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `level_in`, `level_out` (linear gains, 1/64 to 64); the
//! choice fields `mode` (Reproduction, Production) and `type` (the nine curves, in Calf's order). The live frame: eight
//! little-endian `f32`: the peaks since the last frame of the four meters (in L, in R, out L, out R: linear), then
//! their clip flags (0 or 1, in the same order).
//!
//! Latency: none (the original reports none).

use std::f64::consts::PI;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::calf::primitives::{Biquad, BiquadCoeffs, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, cell_offset, no_ports, put_f32s};

pub const ID: &str = "calf-emphasis";
const KEYS: [&str; 2] = ["level_in", "level_out"];
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;

/// Calf's modes (`emphasis_filter_modes`), keys as the face derives them
const MODE_KEYS: [&str; 2] = ["reproduction", "production"];
const DEFAULT_MODE: &str = "reproduction";
/// Calf's curves (`emphasis_filter_types`), keys as the face derives them
const TYPE_KEYS: [&str; 9] =
    ["columbia", "emi", "bsi_78rpm", "riaa", "compact_disc_cd", "50µs_fm", "75µs_fm", "50µs_fm_kf", "75µs_fm_kf"];
/// Calf's default: the Compact Disc curve (metadata.cpp's default 4)
const DEFAULT_TYPE: &str = "compact_disc_cd";

/// The live frame: eight `f32`s (the four peaks, then the four clip flags)
pub const FRAME_BYTES: usize = 8 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-emphasis.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // the input gain and the output gain, 36 dB each, and the curves' boost (the Production and FM-KF curves rise by
    // more than 20 dB at the top of the band, the CD curve's zero lies far above it): a level of 64 x 64 x 16 is what
    // the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 16.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-emphasis", 1)
            .param(ParamSpec::new("level_in", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("level_out", 0.015_625, 64.0, 1.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE))
            .field(FieldSpec::choice("type", &TYPE_KEYS, DEFAULT_TYPE)),
    ]
}

/// `riaacurve` (`loudness.h`): the curve of one side, a direct form II section and the brick-wall low-pass
#[derive(Clone, Copy, Debug)]
struct Riaa {
    r1: Biquad,
    brickw: Biquad,
    use_brickw: bool,
}

impl Default for Riaa {
    fn default() -> Self {
        Riaa { r1: Biquad::default(), brickw: Biquad::default(), use_brickw: true }
    }
}

impl Riaa {
    /// `riaacurve::set(sr, mode, type)`: the curve's coefficients, the arithmetic in the original's float and double
    /// steps (the time constants and the analog corners in float; the bilinear normalisation in double)
    fn set(&mut self, sr: f32, mode: usize, typ: usize) {
        let (mut i, mut j, mut k): (f32, f32, f32);
        match typ {
            0 => {
                i = 100.0;
                j = 500.0;
                k = 1590.0;
            }
            1 => {
                i = 70.0;
                j = 500.0;
                k = 2500.0;
            }
            2 => {
                i = 50.0;
                j = 353.0;
                k = 3180.0;
            }
            4 => {
                let tau1 = 0.000050f32;
                let tau2 = 0.000015f32;
                let tau3 = 0.0000001f32;
                i = (1.0 / (2.0 * PI * f64::from(tau1))) as f32;
                j = (1.0 / (2.0 * PI * f64::from(tau2))) as f32;
                k = (1.0 / (2.0 * PI * f64::from(tau3))) as f32;
            }
            5 | 6 => {
                let tau1 = if typ == 5 { 0.000050f32 } else { 0.000075f32 };
                let tau2 = tau1 / 20.0;
                let tau3 = tau1 / 50.0;
                i = (1.0 / (2.0 * PI * f64::from(tau1))) as f32;
                j = (1.0 / (2.0 * PI * f64::from(tau2))) as f32;
                k = (1.0 / (2.0 * PI * f64::from(tau3))) as f32;
            }
            // RIAA, and the two FM-KF types (which take the shelf below and ignore these)
            _ => {
                let tau1 = 0.003180f32;
                let tau2 = 0.000318f32;
                let tau3 = 0.000075f32;
                i = (1.0 / (2.0 * PI * f64::from(tau1))) as f32;
                j = (1.0 / (2.0 * PI * f64::from(tau2))) as f32;
                k = (1.0 / (2.0 * PI * f64::from(tau3))) as f32;
            }
        }
        i = (f64::from(i) * (2.0 * PI)) as f32;
        j = (f64::from(j) * (2.0 * PI)) as f32;
        k = (f64::from(k) * (2.0 * PI)) as f32;
        let t = 1.0f32 / sr;

        if typ == 7 || typ == 8 {
            self.use_brickw = false;
            let tau = if typ == 7 { 0.000050f32 } else { 0.000075f32 };
            let f = (1.0 / (2.0 * PI * f64::from(tau))) as f32;
            let nyq = sr * 0.5f32;
            let gain = (1.0 + f64::from(nyq * nyq / (f * f))).sqrt() as f32;
            let cfreq = ((f64::from(gain) - 1.0) * f64::from(f) * f64::from(f)).sqrt() as f32;
            let q = if typ == 8 {
                ((f64::from(sr) / 3269.0) + 19.5).powf(-0.25) as f32
            } else {
                ((f64::from(sr) / 4750.0) + 19.5).powf(-0.25) as f32
            };
            if mode == 0 {
                self.r1.set_highshelf_rbj(cfreq, q, 1.0f32 / gain, sr);
            } else {
                self.r1.set_highshelf_rbj(cfreq, q, gain, sr);
            }
        } else {
            self.use_brickw = true;
            let (a0, a1, a2, b1, b2);
            if mode == 0 {
                // Reproduction
                let g = 1.0f32 / (4.0 + 2.0 * i * t + 2.0 * k * t + i * k * t * t);
                a0 = (2.0 * t + j * t * t) * g;
                a1 = (2.0 * j * t * t) * g;
                a2 = (-2.0 * t + j * t * t) * g;
                b1 = (-8.0 + 2.0 * i * k * t * t) * g;
                b2 = (4.0 - 2.0 * i * t - 2.0 * k * t + i * k * t * t) * g;
            } else {
                // Production
                let g = 1.0f32 / (2.0 * t + j * t * t);
                a0 = (4.0 + 2.0 * i * t + 2.0 * k * t + i * k * t * t) * g;
                a1 = (-8.0 + 2.0 * i * k * t * t) * g;
                a2 = (4.0 - 2.0 * i * t - 2.0 * k * t + i * k * t * t) * g;
                b1 = (2.0 * j * t * t) * g;
                b2 = (-2.0 * t + j * t * t) * g;
            }
            let mut coeffs = BiquadCoeffs::default();
            coeffs.set_bilinear_direct(f64::from(a0), f64::from(a1), f64::from(a2), f64::from(b1), f64::from(b2));
            // normalised to 0 dB at 1 kHz
            let gain_1khz = coeffs.freq_gain(1000.0, sr);
            let gc = (1.0 / f64::from(gain_1khz)) as f32;
            self.r1.a0 = coeffs.a0 * f64::from(gc);
            self.r1.a1 = coeffs.a1 * f64::from(gc);
            self.r1.a2 = coeffs.a2 * f64::from(gc);
            self.r1.b1 = coeffs.b1;
            self.r1.b2 = coeffs.b2;
        }
        self.r1.sanitize();
        let cutfreq = (0.45f32 * sr).min(21_000.0);
        self.brickw.set_lp_rbj(cutfreq, 0.707, sr, 1.0);
        self.brickw.sanitize();
    }

    /// `riaacurve::process`: one sample, the brick-wall (when there is one) then the curve, the result a float
    #[inline]
    fn process(&mut self, sample: f32) -> f32 {
        let mid = if self.use_brickw { self.brickw.process(f64::from(sample)) } else { f64::from(sample) };
        self.r1.process(mid) as f32
    }

    fn sanitize(&mut self) {
        self.r1.sanitize();
        self.brickw.sanitize();
    }

    /// The states of `other` (the sound a replacing curve takes over); the coefficients stay this one's
    fn take_states(&mut self, other: &Riaa) {
        self.r1.w1 = other.r1.w1;
        self.r1.w2 = other.r1.w2;
        self.brickw.w1 = other.brickw.w1;
        self.brickw.w2 = other.brickw.w2;
    }
}

struct Emphasis {
    knobs: Knobs<2>,
    rate: u32,
    mode: usize,
    typ: usize,
    left: Riaa,
    right: Riaa,
    meters: [Vumeter; 4],
    peaks: [f32; 4],
    clips: [bool; 4],
}

impl Emphasis {
    fn new(knobs: Knobs<2>, rate: u32, mode: usize, typ: usize) -> Self {
        let mut e = Emphasis {
            knobs,
            rate,
            mode,
            typ,
            left: Riaa::default(),
            right: Riaa::default(),
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            peaks: [0.0; 4],
            clips: [false; 4],
        };
        // `activate`: the curves for the settings
        e.params_changed();
        e
    }

    /// `emphasis_audio_module::params_changed`: the curves for the mode and the type (the original takes them again at
    /// every eight samples; the coefficients come out the same, so they are taken here when the settings move)
    fn params_changed(&mut self) {
        self.left.set(self.rate as f32, self.mode, self.typ);
        self.right.set(self.rate as f32, self.mode, self.typ);
    }
}

impl Effect for Emphasis {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let lvl_in = self.knobs.get(LEVEL_IN);
        let lvl_out = self.knobs.get(LEVEL_OUT);
        for (n, frame) in frames.iter_mut().enumerate() {
            let in_l = frame[0] * lvl_in;
            let in_r = frame[1] * lvl_in;
            let out_l = self.left.process(in_l) * lvl_out;
            let out_r = self.right.process(in_r) * lvl_out;
            frame[0] = out_l;
            frame[1] = out_r;
            // (counted from the grid cell's start, 8 dividing it: the host's blocks end where they like)
            if (cell_offset() + n) % 8 == 7 {
                self.left.sanitize();
                self.right.sanitize();
            }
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
        self.left.sanitize();
        self.right.sanitize();
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.left.r1.clear_state();
        self.left.brickw.clear_state();
        self.right.r1.clear_state();
        self.right.brickw.clear_state();
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the sound: the curves' states and the meters; the curves are this one's settings
        self.left.take_states(&old.left);
        self.right.take_states(&old.right);
        self.meters = old.meters;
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
    let typ = view.choice("type", |k| TYPE_KEYS.iter().position(|x| *x == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Emphasis::new(knobs, rate, mode, typ)))
}
