//! Calf Flanger: a stereo flanger, one short delay line per side, read at a point the sine LFO sweeps, with feedback
//! into the line. Ported from Calf's `Flanger` (`modules_mod.cpp`, class `flanger_audio_module`; the core
//! `dsp::simple_flanger` in `calf/audio_fx.h`, its base `chorus_base` and `modulation_effect`; the parameters from
//! `metadata.cpp`).
//!
//! Signal path, per side (left, right), per sample: the input times Input Gain goes into a delay line of 2048 samples,
//! and the line is read at a delay of Min Delay plus the LFO's depth (Mod Depth); the read sample is the wet signal,
//! mixed with the dry input (Dry Amount for the input, Amount for the wet), and the input plus Feedback times the read
//! sample is what goes into the line. Output Gain follows. The LFO runs at Mod Rate; the right side's LFO starts
//! Stereo Phase degrees after the left one's. LFO on/off (`lfo`) stops the LFO where it is. When the delay moves (a
//! change of Min Delay or Mod Depth), the read ramps from where it was to where it goes over 1024 samples, with the
//! gains as the original has them then (its wet and dry, not smoothed, while the ramp runs).
//!
//! The delay line is read with linear interpolation between the two samples before the tap, as the original does, and
//! the read is cleaned of tiny values (`sanitize`). The gains (Amount, Dry) move to their targets over 64 samples. The
//! original's Active switch is not ported: the rack's bypass takes its place. Calf's Reset button is ported as the
//! original does it: at 1 the two LFOs are set back to their start (left at 0, right at Stereo Phase), and the button
//! goes back to 0 after the piece.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `min_delay`, `mod_depth` (ms), `mod_rate` (Hz), `feedback`
//! (-0.99 to 0.99), `stereo` (degrees), `reset` (0 or 1), `amount`, `dry` (linear, 0 to 4), `level_in`, `level_out`
//! (linear gains, 1/64 to 64), `lfo` (0 or 1). No choice fields.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading). The original reports no latency, and neither does
//! this port.
//!
//! The original processes each block of the host in one go, the ramp decision made at the block's start. This port
//! makes the same decision at each piece of the rack (a grid of 32 frames, which divides the 256-frame blocks of the
//! reference renderer: the ramps end at the same frames), so the two agree sample by sample.
//!
//! Calf's copyright (the sources ported: `modules_mod.cpp`, `calf/audio_fx.h`, `calf/delay.h`, `calf/inertia.h`):
//! Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and others. LGPL-2.1-or-later,
//! ported to Rust; distributed under the program's GPL-2.0-or-later.

use std::sync::LazyLock;

use lm_base::Result;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{GainSmoothing, SimpleDelay, Vumeter, fixed20, sanitize_f, sine_table};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-flanger";

/// The delay line of each side: Calf's `simple_flanger<float, 2048>`
const DELAY: usize = 2048;

/// The knobs, in the order of the schema's params (Calf's parameter order, without the switch and the meters)
const MIN_DELAY: usize = 0;
const MOD_DEPTH: usize = 1;
const MOD_RATE: usize = 2;
const FEEDBACK: usize = 3;
const STEREO: usize = 4;
const RESET: usize = 5;
const AMOUNT: usize = 6;
const DRY: usize = 7;
const LEVEL_IN: usize = 8;
const LEVEL_OUT: usize = 9;
const LFO: usize = 10;
const KEYS: [&str; 11] = [
    "min_delay",
    "mod_depth",
    "mod_rate",
    "feedback",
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
    name: "plugin.calf-flanger.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // The wet path at Feedback 0.99 (a gain of 100 around the line), Amount and Dry at 4, both gains at 64: the
    // input at 0.5 peak times 64 times 4 is the dry at most, the wet a hundred times that from the loop
    tests: TestHints { max_level: 64.0 * 64.0 * 404.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-flanger", 1)
            .param(ParamSpec::new(KEYS[MIN_DELAY], 0.1, 10.0, 0.5).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[MOD_DEPTH], 0.1, 10.0, 2.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[MOD_RATE], 0.01, 20.0, 0.1).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[FEEDBACK], -0.99, 0.99, 0.80))
            .param(ParamSpec::new(KEYS[STEREO], 0.0, 360.0, 90.0).unit("deg"))
            .param(ParamSpec::new(KEYS[RESET], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[AMOUNT], 0.0, 4.0, 0.5))
            .param(ParamSpec::new(KEYS[DRY], 0.0, 4.0, 1.0))
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LFO], 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// Calf's `sine_table<int, 4096, 65536>`, the LFO's table (4097 points)
static SINE: LazyLock<Vec<i32>> = LazyLock::new(|| sine_table(4096, 65536.0));

/// Calf's `modulation_effect::get_rate`-free LFO read: `sine_table::lerp_by_fract_int<int, 14, int>` of the phase
/// (12 bits of table index, 14 of fraction), in -65536..65536
#[inline]
fn lfo_value(phase: u32, sine: &[i32]) -> i32 {
    let ipart = (phase >> 20) as usize;
    let fp = ((phase & 0xF_FFFF) >> 6) as i32;
    let (v1, v2) = (sine[ipart], sine[ipart + 1]);
    v1.wrapping_add(v2.wrapping_sub(v1).wrapping_mul(fp) >> 14)
}

/// One side (Calf's `dsp::simple_flanger<float, 2048>` for one channel): the delay line, the LFO, the feedback and the
/// gains, with the state of the ramp of the delay's position
struct Side {
    delay: SimpleDelay<DELAY>,
    /// The LFO's phase (12.20 fixed point, a cycle being 2^32) and its step per sample
    phase: u32,
    dphase: u32,
    lfo_active: bool,
    /// Calf's `min_delay_samples`, `mod_depth_samples` (16.16 samples, and the depth in the same units)
    min_delay_samples: i32,
    mod_depth_samples: i32,
    fb: f32,
    /// The gains as set (the raw values, used while the delay ramps), and the smoothed ones (used otherwise)
    wet: f32,
    dry: f32,
    gs_wet: GainSmoothing,
    gs_dry: GainSmoothing,
    /// The delay's position last block, the delay it actually had at its end, and the ramp's start and step
    last_delay_pos: i32,
    last_actual_delay_pos: i32,
    ramp_delay_pos: i32,
    ramp_pos: i32,
}

impl Side {
    fn new() -> Side {
        Side {
            delay: SimpleDelay::default(),
            phase: 0,
            dphase: 0,
            lfo_active: false,
            min_delay_samples: 0,
            mod_depth_samples: 0,
            fb: 0.0,
            wet: 0.0,
            dry: 1.0,
            gs_wet: GainSmoothing::default(),
            gs_dry: GainSmoothing::default(),
            last_delay_pos: 0,
            last_actual_delay_pos: 0,
            ramp_delay_pos: 0,
            ramp_pos: 1024,
        }
    }

    /// Calf's `simple_flanger::reset`: the line and the ramp, not the LFO's phase
    fn reset(&mut self) {
        self.delay.reset();
        self.last_delay_pos = 0;
        self.last_actual_delay_pos = 0;
        self.ramp_delay_pos = 0;
        self.ramp_pos = 1024;
    }

    /// Calf's `simple_flanger::setup` at a sample rate: the line and the phase to zero (the rates and delays it sets
    /// are the ones the settings give, zero until the first settings)
    fn setup(&mut self) {
        self.delay.reset();
        self.phase = 0;
    }

    /// `reset_phase`: the LFO at `req` of a cycle
    fn reset_phase(&mut self, req: f32) {
        self.phase = fixed20(f64::from(req) * 4096.0);
    }

    /// `inc_phase`: the LFO moved on by `req` of a cycle
    fn inc_phase(&mut self, req: f32) {
        self.phase = self.phase.wrapping_add(fixed20(f64::from(req) * 4096.0));
    }

    /// `simple_flanger::process` for one piece of one side (`active` is always on: the rack bypasses): `input` is
    /// the side's samples, `out` receives them after Output Gain
    fn process(&mut self, input: &[f32], out: &mut [f32], level_in: f32, level_out: f32, sine: &[i32]) {
        let n = input.len();
        if n == 0 {
            return;
        }
        let mds =
            self.min_delay_samples.wrapping_add(self.mod_depth_samples.wrapping_mul(1024)).wrapping_add(2 * 65536);
        let mdepth = self.mod_depth_samples;
        let mut lfo = lfo_value(self.phase, sine);
        let mut delay_pos = mds.wrapping_add(mdepth.wrapping_mul(lfo) >> 6);

        if delay_pos != self.last_delay_pos || self.ramp_pos < 1024 {
            if delay_pos != self.last_delay_pos {
                // the ramp starts from the delay the line really had, not from the last ramp's or the last target
                self.ramp_delay_pos = self.last_actual_delay_pos;
                self.ramp_pos = 0;
            }
            let mut dp: i64 = 0;
            for i in 0..n {
                let x = input[i] * level_in;
                dp = ((i64::from(self.ramp_delay_pos)) * i64::from(1024 - self.ramp_pos)
                    + i64::from(delay_pos) * i64::from(self.ramp_pos))
                    >> 10;
                self.ramp_pos += 1;
                if self.ramp_pos > 1024 {
                    self.ramp_pos = 1024;
                }
                let fd =
                    sanitize_f(self.delay.get_interp(
                        ((dp >> 16) as i32).max(0) as usize,
                        ((dp & 0xFFFF) as f64 * (1.0 / 65536.0)) as f32,
                    ));
                let sdry = x * self.dry;
                let swet = fd * self.wet;
                out[i] = (sdry + swet) * level_out;
                self.delay.put(x + self.fb * fd);
                if self.lfo_active {
                    self.phase = self.phase.wrapping_add(self.dphase);
                }
                lfo = lfo_value(self.phase, sine);
                delay_pos = mds.wrapping_add(mdepth.wrapping_mul(lfo) >> 6);
            }
            self.last_actual_delay_pos = dp as i32;
        } else {
            for i in 0..n {
                let x = input[i] * level_in;
                let fd = sanitize_f(self.delay.get_interp(
                    (delay_pos >> 16).max(0) as usize,
                    ((delay_pos & 0xFFFF) as f64 * (1.0 / 65536.0)) as f32,
                ));
                let sdry = x * self.gs_dry.get();
                let swet = fd * self.gs_wet.get();
                out[i] = (sdry + swet) * level_out;
                self.delay.put(x + self.fb * fd);
                if self.lfo_active {
                    self.phase = self.phase.wrapping_add(self.dphase);
                }
                lfo = lfo_value(self.phase, sine);
                delay_pos = mds.wrapping_add(mdepth.wrapping_mul(lfo) >> 6);
            }
            self.last_actual_delay_pos = delay_pos;
        }
        self.last_delay_pos = delay_pos;
    }
}

struct Flanger {
    knobs: Knobs<11>,
    /// The sample rate, as a number and as the float the rates are divided by
    sr: f64,
    sides: [Side; 2],
    /// The LFO shift of the right side last set (Calf's `last_r_phase`)
    last_r_phase: f32,
    /// The piece's input and output of each side, for the meters
    in_buf: [[f32; GRID]; 2],
    out_buf: [[f32; GRID]; 2],
    /// The meters: in (L, R, after Input Gain), out (L, R)
    meters: [Vumeter; 4],
}

impl Flanger {
    fn new(knobs: Knobs<11>, rate: u32) -> Flanger {
        let sr = f64::from(rate);
        let mut f = Flanger {
            knobs,
            sr,
            sides: [Side::new(), Side::new()],
            last_r_phase: 0.0,
            in_buf: [[0.0; GRID]; 2],
            out_buf: [[0.0; GRID]; 2],
            meters: [Vumeter::new(1.0, sr); 4],
        };
        // the unit's sample rate set (`set_sample_rate`), then its activation, before the first settings (as the host)
        for side in &mut f.sides {
            side.setup();
        }
        f.activate();
        f
    }

    /// Calf's `flanger_audio_module::activate`: the lines cleared, the left LFO at 0 and the right at Stereo Phase
    fn activate(&mut self) {
        for side in &mut self.sides {
            side.reset();
        }
        self.last_r_phase = self.knobs.get(STEREO) * (1.0f32 / 360.0f32);
        self.sides[0].reset_phase(0.0);
        self.sides[1].reset_phase(self.last_r_phase);
    }

    /// Calf's `flanger_audio_module::params_changed`: the settings of both sides, from the knobs, and the Reset button
    fn update(&mut self) {
        let sr = self.sr;
        let rate = self.sr as f32;
        let (dry, wet, mod_rate) = (self.knobs.get(DRY), self.knobs.get(AMOUNT), self.knobs.get(MOD_RATE));
        // (the millisecond settings are divided in double, as the original's, and kept as floats)
        let min_delay = (f64::from(self.knobs.get(MIN_DELAY)) / 1000.0) as f32;
        let mod_depth = (f64::from(self.knobs.get(MOD_DEPTH)) / 1000.0) as f32;
        let fb = self.knobs.get(FEEDBACK);
        let lfo_active = self.knobs.get(LFO) as i32 != 0;
        // set_rate: the step of the LFO per sample, from the rate in Hz (float, as the original's)
        let dphase = fixed20(f64::from(mod_rate / rate * 4096.0));
        let min_delay_samples = (f64::from(min_delay) * 65536.0 * sr) as i32;
        let mod_depth_samples = (f64::from(mod_depth) * 32.0 * sr) as i32;

        for side in &mut self.sides {
            side.dry = dry;
            side.gs_dry.set_inertia(dry);
            side.wet = wet;
            side.gs_wet.set_inertia(wet);
            side.dphase = dphase;
            side.min_delay_samples = min_delay_samples;
            side.mod_depth_samples = mod_depth_samples;
            side.fb = fb;
            side.lfo_active = lfo_active;
        }

        let r_phase = self.knobs.get(STEREO) * (1.0f32 / 360.0f32);
        if self.knobs.get(RESET) >= 0.5 {
            // the button: both LFOs back to their start, then the button is let go (the original's params_reset)
            self.sides[0].reset_phase(0.0);
            self.sides[1].reset_phase(r_phase);
            self.knobs.set(RESET, 0.0);
        } else if (r_phase - self.last_r_phase).abs() > 0.0001 {
            // the right side's LFO starts Stereo Phase after the left one's, from where the left one is
            self.sides[1].phase = self.sides[0].phase;
            self.sides[1].inc_phase(r_phase);
            self.last_r_phase = r_phase;
        }
    }
}

impl Effect for Flanger {
    /// Calf's Stereo Phase: at 0 the two sides run the same LFO, and a mono channel is what the sides say
    const MONO_REST: &'static [(usize, f32)] = &[(STEREO, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        let sine: &[i32] = &SINE;
        for piece in frames.chunks_mut(GRID) {
            let n = piece.len();
            for (c, side) in self.sides.iter_mut().enumerate() {
                for (i, f) in piece.iter().enumerate() {
                    self.in_buf[c][i] = f[c];
                }
                side.process(&self.in_buf[c][..n], &mut self.out_buf[c][..n], level_in, level_out, sine);
            }
            for i in 0..n {
                let ins = [self.in_buf[0][i] * level_in, self.in_buf[1][i] * level_in];
                let outs = [self.out_buf[0][i], self.out_buf[1][i]];
                for (m, value) in self.meters.iter_mut().zip([ins[0], ins[1], outs[0], outs[1]]) {
                    m.process(value);
                }
                piece[i] = outs;
            }
            for m in &mut self.meters {
                m.fall(n);
            }
        }
    }

    fn reset(&mut self) {
        self.activate();
        let rate = self.sr;
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the sound: the lines, the LFOs, the ramps and the gains; the settings are set again at the next piece
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.last_r_phase = old.last_r_phase;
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
    // (the table is made here, not on the first piece)
    LazyLock::force(&SINE);
    EffectProcessor::build(cx, || Ok(Flanger::new(knobs, rate)))
}
