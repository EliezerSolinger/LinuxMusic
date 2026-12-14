//! Calf Tape Simulator: a tape machine's sound, by a stereo chain of a lowpass that the tape's speed and wow shift
//! (the mechanical), the hiss of the tape (the noise), the transients the tape's magnetic saturation turns into
//! (magnetical), a drive curve, and a lowpass that is before or after the drive (post-filter). Ported from Calf's
//! `TapeSimulator` (`modules_dist.cpp`, `tapesimulator_audio_module`, by Markus Schmidt; parameters from `metadata.cpp`).
//!
//! Signal path, per sample: (1) Magnetical, when on: the stereo-linked follower of the original (`transients`, the
//! sides' gain from their mean level; Speed sets its attack time, 25 ms Fast or 50 ms Slow); (2) Noise: two draws of
//! Calf's `rand() % 2 - 1` per frame, filtered (a high-pass at 120 Hz, a low-pass at 5.5 kHz, a high shelf at 1 kHz,
//! -6 dB), added at Noise / 12; (3) Mechanical: a sine LFO at 1 Hz (Fast) or 0.5 Hz (Slow) and a slower one at 0.21 Hz
//! (Fast) or 0.11 Hz (Slow), which move each side's lowpass by up to 30 % and 20 % of Mechanical, and a phase rotation
//! of the two sides by up to 36 degrees times Mechanical; (4) Input Gain; (5) the lowpass (Filter, RBJ, Q 0.707, two stages), before the
//! drive unless Post-Filter is on; (6) the drive, `x / |x| (1 - e^(-3|x|))` per side; (7) the lowpass again, if
//! Post-Filter is on; (8) Mix, the dry input added at 1 - Mix; (9) Output Gain.
//!
//! Calf's Bypass is not ported (the rack bypasses). The original's graph and its frequency response are not drawn here.
//!
//! Random numbers: the original draws from the process's global `rand()`, which its transients seed with `srand(1)`.
//! Here each instance keeps its own generator from that seed (`CRand`, the reference platform's sequence), so the
//! draws are those of a fresh instance of the original; two instances of the original in one process share a sequence,
//! two here do not.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). No latency.
//!
//! Calf's copyright (the source file, `modules_dist.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Biquad, CRand, Transients, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-tapesimulator";

/// The knobs, in the order of the schema's params (Calf's parameter order)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const MIX: usize = 2;
const LOWPASS: usize = 3;
const NOISE: usize = 4;
const MECHANICAL: usize = 5;
const KEYS: [&str; 6] = ["level_in", "level_out", "mix", "lowpass", "noise", "mechanical"];

const SPEED_KEYS: [&str; 2] = ["slow", "fast"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-tapesimulator.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Output Gain (64) against the input, its distortion at most 1 and the dry at most the input: 2 x 64 with room
    tests: TestHints { max_level: 128.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-tapesimulator", 1)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 0.5).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[MIX], 0.0, 1.0, 1.0).unit("%"))
            .param(ParamSpec::new(KEYS[LOWPASS], 1000.0, 20_000.0, 12_500.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[NOISE], 0.0, 1.0, 0.10).unit("%"))
            .param(ParamSpec::new(KEYS[MECHANICAL], 0.0, 1.0, 0.20).unit("%"))
            .field(FieldSpec::choice("speed", &SPEED_KEYS, "fast"))
            .field(FieldSpec::bool("magnetical", true))
            .field(FieldSpec::bool("post", false)),
    ]
}

/// The speed setting: 0 Slow, 1 Fast (Calf's `speed` index)
fn speed_from_key(key: &str) -> Option<f32> {
    SPEED_KEYS.iter().position(|k| *k == key).map(|p| p as f32)
}

/// Calf's `simple_lfo` with a sine, an amount of 1, no offset and a pulse width of 1: the phase walks at `freq`
#[derive(Clone, Copy, Debug)]
struct Lfo {
    phase: f32,
    freq: f32,
    srate: u32,
}

impl Lfo {
    /// `get_value()`: the sine of the phase, in -1..1
    fn value(&self) -> f32 {
        let mut phs = self.phase.min(100.0);
        if phs > 1.0 {
            phs %= 1.0;
        }
        ((f64::from(phs * 360.0) * std::f64::consts::PI) / 180.0).sin() as f32
    }

    /// `advance(1)`: one sample on, the phase kept in 0..1
    fn advance(&mut self) {
        let ph = (f64::from(self.phase) + f64::from(self.freq) * (1.0 / f64::from(self.srate))) as f32;
        let mut ph = ph.abs();
        if ph >= 1.0 {
            ph %= 1.0;
        }
        self.phase = ph;
    }
}

/// The drive: `x / |x| * (1 - e^(-3 |x|))` (the original's, at zero 0)
fn drive(x: f32) -> f32 {
    if x == 0.0 {
        return x;
    }
    let e = (f64::from(-3.0f32 * x.abs())).exp();
    (f64::from(x / x.abs()) * (1.0 - e)) as f32
}

struct TapeSim {
    knobs: Knobs<6>,
    rate: u32,
    /// Speed: 0 Slow, 1 Fast
    speed: f32,
    magnetical: bool,
    post: bool,
    /// The lowpass the coefficients were last set for, and Mechanical's side of 0.5 (Calf's `lp_old`, `mech_old`)
    lp_old: f32,
    mech_old: bool,
    /// The tone of each side: `lp[side][stage]`, two stages of RBJ low-pass
    lp: [[Biquad; 2]; 2],
    /// The noise's filters, per side: a high-pass, a low-pass, a high shelf
    noise_filters: [[Biquad; 3]; 2],
    transients: Transients,
    rand: CRand,
    lfo1: Lfo,
    lfo2: Lfo,
    /// Peak in L and R (after Input Gain), out L and R
    meters: [Vumeter; 4],
    // this piece's settings
    level_in: f32,
    level_out: f32,
    mix: f32,
    lowpass: f32,
    noise: f32,
    mechanical: f32,
}

impl TapeSim {
    fn new(knobs: Knobs<6>, speed: f32, magnetical: bool, post: bool, rate: u32) -> TapeSim {
        let mut noise_filters = [[Biquad::default(); 3]; 2];
        for side in &mut noise_filters {
            side[0].set_hp_rbj(120.0, 0.707, rate as f32, 1.0);
            side[1].set_lp_rbj(5500.0, 0.707, rate as f32, 1.0);
            side[2].set_highshelf_rbj(1000.0, 0.707, 0.5, rate as f32);
        }
        TapeSim {
            knobs,
            rate,
            speed,
            magnetical,
            post,
            lp_old: -1.0,
            mech_old: false,
            lp: [[Biquad::default(); 2]; 2],
            noise_filters,
            transients: Transients::new(rate),
            rand: CRand::default(),
            lfo1: Lfo { phase: 0.0, freq: 0.0, srate: rate },
            lfo2: Lfo { phase: 0.0, freq: 0.0, srate: rate },
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            level_in: 0.5,
            level_out: 1.0,
            mix: 1.0,
            lowpass: 12_500.0,
            noise: 0.10,
            mechanical: 0.20,
        }
    }

    /// Calf's `params_changed`: the coefficients of the lowpass (when the frequency or Mechanical's side changed), the
    /// transients' times and the LFOs' rates, from the settings
    fn update(&mut self) {
        let k = &self.knobs;
        self.level_in = k.get(LEVEL_IN);
        self.level_out = k.get(LEVEL_OUT);
        self.mix = k.get(MIX);
        self.lowpass = k.get(LOWPASS);
        self.noise = k.get(NOISE);
        self.mechanical = k.get(MECHANICAL);

        if self.lowpass != self.lp_old || f64::from(self.mechanical) != f64::from(u8::from(self.mech_old)) {
            let mut base = Biquad::default();
            base.set_lp_rbj(self.lowpass, 0.707, self.rate as f32, 1.0);
            for side in &mut self.lp {
                for stage in side {
                    stage.copy_coeffs(&base);
                }
            }
            self.lp_old = self.lowpass;
            self.mech_old = self.mechanical > 0.5;
        }

        let sp = self.speed;
        self.transients.set_params(50.0 / (sp + 1.0), -0.05 / (sp + 1.0), 100.0, 0.0, 1.0, 0);
        self.lfo1.freq = (sp + 1.0) / 2.0;
        self.lfo2.freq = ((f64::from(sp + 1.0)) / 9.38) as f32;
    }

    /// One noise draw, filtered as the original filters it (per side)
    fn shape_noise(&mut self, side: usize, x: f32) -> f32 {
        let f = &mut self.noise_filters[side];
        let y = f[0].process(f64::from(x));
        let y = f[1].process(y);
        f[2].process(y) as f32
    }

    /// One stage pair of the tone, on a side
    fn tone(&mut self, side: usize, x: f32) -> f32 {
        let f = &mut self.lp[side];
        let y = f[0].process(f64::from(x));
        f[1].process(y) as f32
    }

    fn sample(&mut self, in_l: f32, in_r: f32) -> [f32; 2] {
        let (lin, rin) = (in_l, in_r);
        let (mut l, mut r) = (in_l, in_r);

        // magnetical: the transients, stereo-linked, from the mean of the sides
        if self.magnetical {
            let mut v = [l, r];
            let s = (l + r) / 2.0;
            self.transients.process(&mut v, s, &mut self.rand);
            l = v[0];
            r = v[1];
        }

        // noise: two draws of rand() % 2 - 1 per frame, the left first
        if self.noise != 0.0 {
            let ln = (self.rand.next() % 2) as f32 - 1.0;
            let rn = (self.rand.next() % 2) as f32 - 1.0;
            let ln = self.shape_noise(0, ln);
            let rn = self.shape_noise(1, rn);
            l += ln * self.noise / 12.0;
            r += rn * self.noise / 12.0;
        }

        // mechanical: the sides' lowpasses and the phase, moved by the two LFOs
        if self.mechanical != 0.0 {
            let (lp, m) = (self.lowpass, self.mechanical);
            let (v1, v2) = (self.lfo1.value(), self.lfo2.value());
            let fl1 = (f64::from(lp) * (1.0 - f64::from(v1 + 1.0) * 0.3 * f64::from(m))) as f32;
            let fl2 = (f64::from(lp) * (1.0 - f64::from(v2 + 1.0) * 0.2 * f64::from(m))) as f32;
            let fr1 = (f64::from(lp) * (1.0 - f64::from(v1 * -1.0 + 1.0) * 0.3 * f64::from(m))) as f32;
            let fr2 = (f64::from(lp) * (1.0 - f64::from(v2 * -1.0 + 1.0) * 0.2 * f64::from(m))) as f32;
            let sr = self.rate as f32;
            self.lp[0][0].set_lp_rbj(fl1, 0.707, sr, 1.0);
            self.lp[0][1].set_lp_rbj(fl2, 0.707, sr, 1.0);
            self.lp[1][0].set_lp_rbj(fr1, 0.707, sr, 1.0);
            self.lp[1][1].set_lp_rbj(fr2, 0.707, sr, 1.0);

            let phase = v1 * m * -36.0;
            let cos = (f64::from(phase / 180.0) * std::f64::consts::PI).cos() as f32;
            let sin = (f64::from(phase / 180.0) * std::f64::consts::PI).sin() as f32;
            let (nl, nr) = (l * cos - r * sin, l * sin + r * cos);
            l = nl;
            r = nr;
        }

        // input gain
        l *= self.level_in;
        r *= self.level_in;
        let (inl, inr) = (l, r);

        // the tone, before the drive unless Post-Filter is on
        if !self.post {
            l = self.tone(0, l);
            r = self.tone(1, r);
        }
        l = drive(l);
        r = drive(r);
        if self.post {
            l = self.tone(0, l);
            r = self.tone(1, r);
        }

        // mix: the dry input at 1 - Mix (the raw input, before the transients and the noise)
        l = l * self.mix + lin * (self.mix * -1.0 + 1.0);
        r = r * self.mix + rin * (self.mix * -1.0 + 1.0);

        l *= self.level_out;
        r *= self.level_out;

        for side in &mut self.lp {
            for stage in side {
                stage.sanitize();
            }
        }
        self.lfo1.advance();
        self.lfo2.advance();

        for (m, v) in self.meters.iter_mut().zip([inl, inr, l, r]) {
            m.process(v);
        }
        [l, r]
    }
}

impl Effect for TapeSim {
    /// Mechanical sets the two sides apart (the LFOs move each side's lowpass and rotate the phase): at 0 a mono
    /// channel stays one sound
    const MONO_REST: &'static [(usize, f32)] = &[(MECHANICAL, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1]);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for side in &mut self.lp {
            for stage in side {
                stage.clear_state();
            }
        }
        for side in &mut self.noise_filters {
            for f in side {
                f.clear_state();
            }
        }
        self.transients = Transients::new(self.rate);
        self.rand = CRand::default();
        self.lfo1.phase = 0.0;
        self.lfo2.phase = 0.0;
        // the coefficients are set again at the next piece
        self.lp_old = -1.0;
        self.mech_old = false;
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.transients, &mut old.transients);
        self.rand = old.rand;
        self.lfo1 = old.lfo1;
        self.lfo2 = old.lfo2;
        self.lp = old.lp;
        self.noise_filters = old.noise_filters;
        self.lp_old = old.lp_old;
        self.mech_old = old.mech_old;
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
    let speed = view.choice("speed", speed_from_key)?;
    let magnetical = view.boolean("magnetical")?;
    let post = view.boolean("post")?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(TapeSim::new(knobs, speed, magnetical, post, rate)))
}
