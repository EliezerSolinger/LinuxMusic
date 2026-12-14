//! Calf Phaser: a chain of up to twelve first-order allpass stages whose centre is swept by a triangle LFO, with the
//! chain's output fed back into its input. Ported from Calf's `phaser_audio_module` (`modules_mod.cpp`, class
//! `phaser_audio_module`; the DSP is `dsp::simple_phaser` in `calf/audio_fx.h` and `audio_fx.cpp`, on the allpass of
//! `calf/onepole.h`, the gain smoothing of `calf/inertia.h` and the phase of `calf/fixed_point.h`; the parameters from
//! `metadata.cpp`).
//!
//! Signal path, per side (left, right), per sample: the input times Input Gain is summed with the chain's last output
//! times Feedback; the sum goes through Stages allpass stages, all at the centre frequency, and the chain's output is
//! the wet signal. The wet signal (Amount) is added to the dry input (Dry Amount) and the sum is scaled by Output Gain.
//! The centre is set every 32 samples by the LFO: a triangle of Mod Depth cents either side of Center Freq, at Mod
//! Rate Hz. The right side's LFO starts Stereo Phase degrees after the left one's. LFO on/off (`lfo`) stops the LFO
//! where it is.
//!
//! The Reset switch holds the LFOs at their start: the left LFO at 0 and the right one at Stereo Phase. Calf's button
//! is cleared by the plugin after the piece; this port keeps the switch's value, so a rise from 0 to 1 resets once and
//! the switch is set down again to reset again. Calf's Active switch is not ported: the rack's bypass takes its place.
//! Amount and Dry Amount move to their targets over 64 samples, as Calf's gain smoothing does.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `base_freq` (Hz), `mod_depth` (cents), `mod_rate` (Hz),
//! `feedback` (a coefficient, -0.99 to 0.99), `stages` (1 to 12), `stereo` (degrees), `reset` (0 or 1), `amount` and
//! `dry` (linear, 0 to 4), `level_in`, `level_out` (linear gains, 1/64 to 64), `lfo` (0 or 1). No choice fields.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). The original reports no latency, and neither does
//! this port.
//!
//! Calf's copyright (the sources ported: `modules_mod.cpp`, `calf/audio_fx.h`, `audio_fx.cpp`): Copyright (C) 2001-2010
//! Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and others; the allpass, the gain smoothing and the phase
//! (`calf/onepole.h`, `calf/inertia.h`, `calf/fixed_point.h`): Copyright (C) 2001-2007 Krzysztof Foltman.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use std::f64::consts::PI;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use super::primitives::{Allpass, GainSmoothing, Vumeter, fixed20, sanitize_f};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-phaser";

/// The most allpass stages (Calf's `MaxStages`)
const MAX_STAGES: usize = 12;

/// The knobs, in the order of the schema's params (Calf's parameter order, without the switch and the meters)
const BASE_FREQ: usize = 0;
const MOD_DEPTH: usize = 1;
const MOD_RATE: usize = 2;
const FEEDBACK: usize = 3;
const STAGES: usize = 4;
const STEREO: usize = 5;
const RESET: usize = 6;
const AMOUNT: usize = 7;
const DRY: usize = 8;
const LEVEL_IN: usize = 9;
const LEVEL_OUT: usize = 10;
const LFO: usize = 11;
const KEYS: [&str; 12] = [
    "base_freq",
    "mod_depth",
    "mod_rate",
    "feedback",
    "stages",
    "stereo",
    "reset",
    "amount",
    "dry",
    "level_in",
    "level_out",
    "lfo",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-phaser.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Input and Output Gain (64 each), Dry (4) and Amount (4) on a signal the feedback may raise by up to 1 / (1 - 0.99),
    // about 100 at the peaks of the chain: 64 x 64 x 4 x 100 is what the knobs can legitimately give
    tests: TestHints { max_level: 64.0 * 64.0 * 4.0 * 100.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-phaser", 1)
            .param(ParamSpec::new(KEYS[BASE_FREQ], 20.0, 20_000.0, 1000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[MOD_DEPTH], 0.0, 10_800.0, 4000.0).unit("cents"))
            .param(ParamSpec::new(KEYS[MOD_RATE], 0.01, 20.0, 0.1).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[FEEDBACK], -0.99, 0.99, 0.5))
            .param(ParamSpec::new(KEYS[STAGES], 1.0, 12.0, 6.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[STEREO], 0.0, 360.0, 180.0).unit("deg"))
            .param(ParamSpec::new(KEYS[RESET], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 4.0, 0.5))
            .param(ParamSpec::new(KEYS[DRY], 0.0, 4.0, 1.0))
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LFO], 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// One side (Calf's `dsp::simple_phaser`): the stages' memories, the chain's state, the LFO and the gains
#[derive(Clone, Copy, Debug)]
struct Side {
    /// The memories of each stage (Calf's `x1`, `y1`, the arrays the module gives the side)
    x1: [f32; MAX_STAGES],
    y1: [f32; MAX_STAGES],
    /// The allpass every stage uses (Calf's `stage1`)
    stage: Allpass,
    /// The chain's last output, fed back (Calf's `state`)
    state: f32,
    /// The samples since the last control step (every 32)
    cnt: i32,
    stages: i32,
    /// Calf's `base_frq`, `mod_depth` (cents) and `fb`
    base_frq: f32,
    mod_depth: f32,
    fb: f32,
    /// The LFO's phase (12.20 fixed point, a cycle is 2^32) and its increment per sample
    phase: u32,
    dphase: u32,
    /// The LFO's rate (Hz), the rate the increment is made from
    rate: f32,
    sample_rate: i32,
    /// 1 / sample rate, as the original keeps it (a float)
    odsr: f32,
    lfo_active: i32,
    wet: GainSmoothing,
    dry: GainSmoothing,
}

impl Side {
    /// Calf's constructor and `setup(sample_rate)`: the defaults of the constructor, then `reset()`
    fn new(sample_rate: i32) -> Side {
        let mut side = Side {
            x1: [0.0; MAX_STAGES],
            y1: [0.0; MAX_STAGES],
            stage: Allpass::default(),
            state: 0.0,
            cnt: 0,
            stages: MAX_STAGES as i32,
            base_frq: 1000.0,
            mod_depth: 1000.0,
            fb: 0.0,
            phase: 0,
            dphase: 0,
            rate: 0.0,
            sample_rate,
            odsr: (1.0f64 / f64::from(sample_rate)) as f32,
            lfo_active: 1,
            wet: GainSmoothing::default(),
            dry: GainSmoothing::default(),
        };
        side.reset();
        side
    }

    /// Calf's `modulation_effect::set_rate`: the LFO's increment, from the rate at the sample rate
    fn set_rate(&mut self, rate: f32) {
        self.rate = rate;
        self.dphase = fixed20(f64::from(rate / self.sample_rate as f32 * 4096.0));
    }

    /// Calf's `reset_phase`: the LFO's phase set to `req` (in cycles)
    fn reset_phase(&mut self, req: f32) {
        self.phase = fixed20(f64::from(req) * 4096.0);
    }

    /// Calf's `inc_phase`: the LFO's phase moved on by `req` (in cycles)
    fn inc_phase(&mut self, req: f32) {
        self.phase = self.phase.wrapping_add(fixed20(f64::from(req) * 4096.0));
    }

    /// Calf's `set_stages`: a stage added takes the memories of the last one
    fn set_stages(&mut self, stages: i32) {
        let stages = stages.clamp(0, MAX_STAGES as i32);
        if stages > self.stages && self.stages > 0 {
            let last = (self.stages - 1) as usize;
            for i in self.stages as usize..stages as usize {
                self.x1[i] = self.x1[last];
                self.y1[i] = self.y1[last];
            }
        }
        self.stages = stages;
    }

    /// Calf's `simple_phaser::reset`: the memories and the LFO cleared, then a control step
    fn reset(&mut self) {
        self.cnt = 0;
        self.state = 0.0;
        self.phase = 0;
        self.x1 = [0.0; MAX_STAGES];
        self.y1 = [0.0; MAX_STAGES];
        self.control_step();
    }

    /// Calf's `simple_phaser::control_step`, every 32 samples: the centre from the LFO's triangle, the allpass set to
    /// it, the LFO advanced, the memories cleaned of the tiny and the denormal values
    fn control_step(&mut self) {
        self.cnt = 0;
        // a triangle wave from -1 to 1 over the phase, the phase shifted by a quarter cycle
        let mut v = self.phase.wrapping_add(0x4000_0000) as i32;
        let sign = v >> 31;
        v ^= sign;
        let vf = f64::from(v >> 16) * (1.0 / 16384.0) - 1.0;

        let freq = (f64::from(self.base_frq) * 2.0f64.powf(vf * f64::from(self.mod_depth) / 1200.0)) as f32;
        // dsp::clip<float>(freq, 10, 0.49 * sample rate)
        let max = (0.49 * f64::from(self.sample_rate)) as f32;
        let freq = if freq < 10.0 {
            10.0
        } else if freq > max {
            max
        } else {
            freq
        };
        self.stage.set_ap_w((f64::from(freq) * (PI / 2.0) * f64::from(self.odsr)) as f32);
        if self.lfo_active != 0 {
            self.phase = self.phase.wrapping_add(self.dphase.wrapping_mul(32));
        }
        for j in 0..self.stages as usize {
            self.x1[j] = sanitize_f(self.x1[j]);
            self.y1[j] = sanitize_f(self.y1[j]);
        }
        self.state = sanitize_f(self.state);
    }

    /// One sample of Calf's `simple_phaser::process` (Active on): the input after Input Gain goes through the chain,
    /// and the dry and the wet are mixed and scaled by Output Gain
    #[inline]
    fn sample(&mut self, x: f32, level_in: f32, level_out: f32) -> f32 {
        self.cnt += 1;
        if self.cnt == 32 {
            self.control_step();
        }
        let inp = x * level_in;
        let mut fd = inp + self.state * self.fb;
        for j in 0..self.stages as usize {
            fd = self.stage.process_ap(fd, &mut self.x1[j], &mut self.y1[j]);
        }
        self.state = fd;
        let sdry = inp * self.dry.get();
        let swet = fd * self.wet.get();
        (sdry + swet) * level_out
    }
}

struct Phaser {
    knobs: Knobs<12>,
    sides: [Side; 2],
    /// The right side's LFO shift last set (Calf's `last_r_phase`)
    last_r_phase: f32,
    /// The Reset switch as the last piece had it (its rise is the press)
    reset_on: bool,
    meters: [Vumeter; 4],
}

impl Phaser {
    fn new(knobs: Knobs<12>, rate: u32) -> Phaser {
        let mut p = Phaser {
            knobs,
            sides: [Side::new(rate as i32), Side::new(rate as i32)],
            last_r_phase: 0.0,
            reset_on: false,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
        };
        p.activate();
        p
    }

    /// Calf's `activate`: the sides reset, the right side's LFO set to the Stereo Phase, the left one at 0
    fn activate(&mut self) {
        for side in &mut self.sides {
            side.reset();
        }
        self.last_r_phase = self.knobs.get(STEREO) * (1.0f32 / 360.0f32);
        self.sides[0].reset_phase(0.0);
        self.sides[1].reset_phase(self.last_r_phase);
    }

    /// Calf's `phaser_audio_module::params_changed`: the settings of both sides, from the knobs, and the LFO's
    /// phases (the Reset switch's rise, or the Stereo Phase moved)
    fn update(&mut self) {
        let k = &self.knobs;
        let dry = k.get(DRY);
        let wet = k.get(AMOUNT);
        let rate = k.get(MOD_RATE);
        let base_frq = k.get(BASE_FREQ);
        let mod_depth = k.get(MOD_DEPTH);
        let fb = k.get(FEEDBACK);
        let lfo_active = k.get(LFO) as i32;
        let stages = k.get(STAGES) as i32;
        let r_phase = k.get(STEREO) * (1.0f32 / 360.0f32);
        let reset_on = k.get(RESET) >= 0.5;

        for side in &mut self.sides {
            side.dry.set_inertia(dry);
            side.wet.set_inertia(wet);
            side.set_rate(rate);
            side.base_frq = base_frq;
            side.mod_depth = mod_depth;
            side.fb = fb;
            side.set_stages(stages);
            side.lfo_active = lfo_active;
        }
        if reset_on && !self.reset_on {
            self.sides[0].reset_phase(0.0);
            self.sides[1].reset_phase(r_phase);
        } else if (r_phase - self.last_r_phase).abs() > 0.0001f32 {
            let phase = self.sides[0].phase;
            self.sides[1].phase = phase;
            self.sides[1].inc_phase(r_phase);
            self.last_r_phase = r_phase;
        }
        self.reset_on = reset_on;
    }
}

impl Effect for Phaser {
    /// Calf's Stereo Phase: at 0 the two sides run the same LFO, and a mono channel is what the sides say
    const MONO_REST: &'static [(usize, f32)] = &[(STEREO, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        for frame in frames.iter_mut() {
            let ins = [frame[0] * level_in, frame[1] * level_in];
            let outs = [
                self.sides[0].sample(frame[0], level_in, level_out),
                self.sides[1].sample(frame[1], level_in, level_out),
            ];
            for (m, value) in self.meters.iter_mut().zip([ins[0], ins[1], outs[0], outs[1]]) {
                m.process(value);
            }
            *frame = outs;
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.activate();
        // the gains start again from 0, as a new unit's do (a silent piece before the mono copy may have moved them)
        for side in &mut self.sides {
            side.wet = GainSmoothing::default();
            side.dry = GainSmoothing::default();
        }
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.sides = old.sides;
        self.last_r_phase = old.last_r_phase;
        self.reset_on = old.reset_on;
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
    EffectProcessor::build(cx, || Ok(Phaser::new(knobs, rate)))
}
