//! Calf MultiSpread: the signal is split across the stereo field by peaking filters, the left and the right side
//! getting opposite gains. Ported from Calf's `multispread_audio_module` (`modules_tools.cpp`, the section "MULTIBAND
//! SPREAD by Markus Schmidt"; the class in `calf/modules_tools.h`; the parameters from `metadata.cpp`).
//!
//! Signal path, per sample: the left input (the right input, or the left one when Mono In is on) is scaled by Input
//! Gain and goes through `4 x Filters` peaking filters in series on the left side; the right side has the same
//! filters with the gains swapped. The bands are spread over 20 Hz to 20 kHz on a log scale (band `i` centred at
//! `20 Hz x 10^(3 (i + 0.5) / bands)`, Q `Filters / 3`), the odd bands of the left side boosted by the band's gain and
//! the even ones cut by its inverse, the right side the other way round. The gain of a band is its group's amount
//! (Intensity Sub for the first `Filters` bands, Low, Mid, High for the next ones, `Filters` bands each) taken to the
//! power 1 / j, where j = 1 + (1 - Intensity)^4 x 99: at Intensity 1 the amount is the gain, at 0 the bands are flat.
//! The sides' output is scaled by Output Gain.
//!
//! The defaults (Filters 2, the amounts 1, Intensity 1) are the identity: the peaking filters at 0 dB. The stereo
//! spread is in the amounts: a mono channel has the sides alike, so its amounts stay at rest (1) on it, [`MONO_REST`]
//! (the framework's rule for the knobs that only set the sides apart); on a mono channel the unit is the level
//! controls alone, and what it gives is the mean of its sides, which here is the input itself.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `level_in`, `level_out` (linear gains, 1/64 to 64),
//! `mono` (0 or 1), `filters` (1 to 16, whole), `amount0`..`amount3` (linear gains, 1/64 to 64), `intensity` (0 to 1).
//! Bypass is not ported (the rack bypasses).
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). The original reports no latency, and neither does
//! this port. Calf's phase graph (its `phase_buffer`, the stereo width plot on the face) is display data of the
//! original with no place in the live frame: it is not ported, and the face's phase graph stays empty.
//!
//! Calf's copyright (the sources ported: `modules_tools.cpp`, `calf/biquad.h` for the peaking setter and
//! `biquad_d1`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and others; the
//! biquads: Copyright (C) 2001-2007 Krzysztof Foltman.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use super::primitives::{Biquad, BiquadCoeffs, BiquadD1, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-multispread";

/// The most filters per group (Calf's `filters` at 16); the bands are four groups of them
const MAX_FILTERS: usize = 16;
/// The most bands in all (Calf's `L[4*16]`)
const MAX_BANDS: usize = 4 * MAX_FILTERS;

/// The knobs, in the order of the schema's params (Calf's parameter order, without the switch, the meters and the
/// clip lights)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const MONO: usize = 2;
const FILTERS: usize = 3;
const AMOUNT0: usize = 4;
const AMOUNT1: usize = 5;
const AMOUNT2: usize = 6;
const AMOUNT3: usize = 7;
const INTENSITY: usize = 8;
const KEYS: [&str; 9] =
    ["level_in", "level_out", "mono", "filters", "amount0", "amount1", "amount2", "amount3", "intensity"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-multispread.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Input and Output Gain (64 each) and the four amounts (64 each) on a signal the peaking bands may raise, at the
    // most, by 64 per band where the bands overlap: 64 x 64 x 64 x 64 is what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-multispread", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[MONO], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FILTERS], 1.0, 16.0, 2.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[AMOUNT0], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[AMOUNT1], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[AMOUNT2], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[AMOUNT3], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[INTENSITY], 0.0, 1.0, 1.0)),
    ]
}

struct MultiSpread {
    knobs: Knobs<9>,
    /// The sample rate (Calf's `srate`)
    srate: u32,
    /// log10(20), the centre of the first band's decade (Calf's `fcoeff`)
    fcoeff: f32,
    /// The left and the right side's bands (Calf's `L` and `R`)
    left: [BiquadD1; MAX_BANDS],
    right: [BiquadD1; MAX_BANDS],
    /// The values the bands were last computed from: amount0..3, intensity, filters (Calf's cached settings, the
    /// recompute when one differs)
    applied: [f32; 6],
    /// Input (after Input Gain) and output (after Output Gain) of each side
    meters: [Vumeter; 4],
}

impl MultiSpread {
    fn new(knobs: Knobs<9>, rate: u32) -> MultiSpread {
        let mut m = MultiSpread {
            knobs,
            srate: rate,
            fcoeff: 20.0f32.log10(),
            left: [BiquadD1::default(); MAX_BANDS],
            right: [BiquadD1::default(); MAX_BANDS],
            applied: [f32::NAN; 6],
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
        };
        m.update();
        m
    }

    /// Calf's `params_changed`: when one of the amounts, the intensity or the filters moved, every band's coefficients
    /// are computed again (the states stay)
    fn update(&mut self) {
        let k = &self.knobs;
        let now = [
            k.get(AMOUNT0),
            k.get(AMOUNT1),
            k.get(AMOUNT2),
            k.get(AMOUNT3),
            k.get(INTENSITY),
            k.get(FILTERS).clamp(1.0, MAX_FILTERS as f32),
        ];
        if now == self.applied {
            return;
        }
        self.applied = now;
        let amounts = [now[0], now[1], now[2], now[3]];
        let (intensity, filters) = (now[4], now[5]);
        // (C++: float j = 1. + pow(1 - intensity, 4) * 99; the power in double, the result in float)
        let j = (1.0 + f64::from(1.0f32 - intensity).powf(4.0) * 99.0) as f32;
        // (C++: float q = filters / 3.; and int amount = filters * 4)
        let q = (f64::from(filters) / 3.0) as f32;
        let amount = (filters * 4.0) as usize;
        for i in 0..amount {
            // (C++: amount0 + int(i / filters): the group of the band)
            let group = (i as f32 / filters) as usize;
            let f = f64::from(amounts[group]).powf(1.0 / f64::from(j)) as f32;
            let gain1 = f;
            let gain2 = (1.0 / f64::from(f)) as f32;
            // (C++: pow(10, fcoeff + (0.5f + i) * 3.f / amount): float arithmetic in the exponent, the power in double)
            let exponent = self.fcoeff + (0.5f32 + i as f32) * 3.0f32 / amount as f32;
            let freq = 10.0f64.powf(f64::from(exponent));
            let (peak_l, peak_r) = if i % 2 == 1 { (gain1, gain2) } else { (gain2, gain1) };
            let mut c = Biquad::default();
            c.set_peakeq_rbj(freq, f64::from(q), f64::from(peak_l), f64::from(self.srate));
            self.left[i].c = coeffs(&c);
            c.set_peakeq_rbj(freq, f64::from(q), f64::from(peak_r), f64::from(self.srate));
            self.right[i].c = coeffs(&c);
        }
    }
}

impl Effect for MultiSpread {
    /// Calf's amounts set the two sides apart (the odd bands' gain on the left is the even bands' on the right): at
    /// their rest (1) the sides are alike, and a mono channel keeps them there
    const MONO_REST: &'static [(usize, f32)] = &[(AMOUNT0, 1.0), (AMOUNT1, 1.0), (AMOUNT2, 1.0), (AMOUNT3, 1.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let mono = self.knobs.get(MONO) > 0.5;
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        // (C++: int amount = filters * 4, the bands in use)
        let amount = (self.applied[5] * 4.0) as usize;
        for frame in frames.iter_mut() {
            let raw_l = frame[0];
            let raw_r = if mono { frame[0] } else { frame[1] };
            let in_l = raw_l * level_in;
            let in_r = raw_r * level_in;
            let (mut out_l, mut out_r) = (in_l, in_r);
            for i in 0..amount {
                // (C++: the float outL takes the double the section returns)
                out_l = self.left[i].process(f64::from(out_l)) as f32;
                out_r = self.right[i].process(f64::from(out_r)) as f32;
            }
            out_l *= level_out;
            out_r *= level_out;
            *frame = [out_l, out_r];
            for (m, value) in self.meters.iter_mut().zip([in_l, in_r, out_l, out_r]) {
                m.process(value);
            }
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for b in self.left.iter_mut().chain(self.right.iter_mut()) {
            b.reset();
        }
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.left = old.left;
        self.right = old.right;
        self.applied = old.applied;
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

/// The coefficients of a section set by the RBJ setters of [`Biquad`] (the same five numbers, in double)
fn coeffs(c: &Biquad) -> BiquadCoeffs {
    BiquadCoeffs { a0: c.a0, a1: c.a1, a2: c.a2, b1: c.b1, b2: c.b2 }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(MultiSpread::new(knobs, rate)))
}
