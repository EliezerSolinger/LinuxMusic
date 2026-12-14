//! Slew Distortion (F-FX-025: legacy `plugins/SlewDistortion`, Lost Robot's): one or two bands (split by a
//! Linkwitz-Riley crossover), each a waveshaper with drive, bias, warp and crush, a limit on how fast the signal may
//! rise and fall, an envelope that drives the dynamics and the slew, its own output volume and mix.
//!
//! The unit (its rack face: a two-band boutique distortion box) is the whole signal path, not the legacy algorithm
//! with a coat of paint (docs/rack-sound.md). A boutique box is clean until it is told otherwise, so its work is in
//! the defects of the old algorithm; its character is the stages that really saturate:
//! - an input buffer, an op-amp stage clipping 22 dB over 0 VU (a hard knee at 70 % of the rail, as the op-amp curve
//!   of the kit), with the input's own hiss at -100 dBFS ahead of the drive (so a hot drive brings the hiss up with
//!   it, as in a real pedal: +24 dB of drive leaves it at -76 dBFS);
//! - the whole path runs at four times the engine's rate at the least (the knob's 1x is four times here), more when
//!   the knob asks: the legacy one clipped at the engine's own rate, and every harmonic over half of it folded back
//!   into the band as an inharmonic grit, which a boutique box must not have;
//! - the slew limiter, the drive, the bias, the shaper with its warp and crush, the envelopes and the dynamics, as the
//!   legacy ones; one band, or two split by a Linkwitz-Riley crossover that is kept running even with the bands off,
//!   so that its memories are the signal's when the switch turns it on;
//! - the knobs that scale the signal (drive, output volume, mix, warp, crush, dynamics) glide to their value over
//!   5 ms; the legacy ones jumped, and a jump in the middle of a wave is a click;
//! - the output stage: an op-amp buffer after the bands' sum, clipping 24 dB over 0 VU, which also holds the level
//!   at the rails whatever the output volume and the dynamics ask (the legacy one had no limit at all), then the
//!   floor of the box at -96 dBFS.
//!
//! The legacy plugin also let a non-finite input into its slew memory for good (one NaN from the host silenced the
//! unit until it was reset), let the dynamics scale the output by the ratio of two envelopes without limit, and left
//! the crossover's memories stale while the bands were off; the input buffer holds the first, the ratio is limited
//! to 32 (+30 dB), and the last is the always-running crossover. The oversampling filters add a delay, which the
//! unit now reports as its latency.
//!
//! State, version 1: per band `n` (1, 2), parameters `drive<n>` (−24–24 dB, 0), `slewUp<n>` and `slewDown<n>` (−96–6
//! dB, 6), `bias<n>` (−2–2, 0), `warp<n>` (0–0.99, 0), `crush<n>` (0–24 dB, 0), `outVol<n>` (−24–24 dB, 0),
//! `attack<n>` (0.01–200 ms, 2), `release<n>` (0.01–800 ms, 20), `dynamics<n>` (0–1, 0), `dynamicSlew<n>` (−8–8, 0),
//! `mix<n>` (0–1, 1), `slewLink<n>` (a switch, on), and field `type<n>` (a shape key, `hard-clip`); then
//! `dcRemove` (a switch, on), `multiband` (a switch, off), `oversample` (0–5 stages: 2^n times; 0, stepped) and
//! `split` (100–20 000 Hz, 200).
//!
//! The live frame (32 bytes) is the legacy's: eight peaks, linear, the input's four (each band's left and right,
//! times its drive) then the output's four.
//!
//! Measured (48 kHz, a sine at 0 VU = -18 dBFS, left side, the defaults): gain 0.0 dB from 100 Hz to 20 kHz (-0.5 dB at
//! 20 Hz: the DC follower), 0.0 dB with the two bands on; at 0 VU the second and third harmonic are under 0.00003 % and
//! what is left besides the tone is -94.6 dBFS (the hiss; with +24 dB of drive -76.0); the shaper's clip is at 0 dBFS,
//! so the box is clean to +18 dB over 0 VU, and then the hard clip gives the third harmonic (13 % at +21 dB, the
//! second under 0.01 %), tanh 1.8 % at +12 dB of drive and 17 % at +24, the cubic soft clip 1 % at +12; a 7 kHz hard
//! clip at +24 dB has its fifth harmonic folded to 13 kHz at -69.9 dB (legacy -26.8); the output stage holds a
//! clipped wave to 2.0 (2.55 to 2.84 with the filters' overshoot; legacy 17.7); the slew limit at -40 dB takes
//! -2.3 dB at 1 kHz, -16.2 at 5 kHz and -22.2 at 10 kHz; a drive step at the wave's peak moves it by 0.0106 (legacy
//! 0.296); turning the bands on mid-sound differs from the bands on all along by 0.00013 (legacy 0.016); the
//! oversampling's delay is 4.9 samples at four times the rate and 5.4 at 32 times.

use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::basic_filters::LinkwitzRiley;
use lm_dsp::character::{Colour, Hiss, NOMINAL, db};
use lm_dsp::math::{dbfs_to_amp, expf, f32c::PI, powf};
use lm_dsp::oscillator::lerp;
use lm_dsp::oversampling::{MAX_FACTOR, MAX_STAGES, VariableDownsampler, VariableUpsampler};
use lm_dsp::slew_distortion::{SlewBand, SlewDistortionSettings, SlewShape};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "slewdistortion";
const PER_BAND: usize = 13;
const COUNT: usize = 2 * PER_BAND + 4;
const KEYS: [&str; COUNT] = [
    "drive1",
    "slewUp1",
    "slewDown1",
    "bias1",
    "warp1",
    "crush1",
    "outVol1",
    "attack1",
    "release1",
    "dynamics1",
    "dynamicSlew1",
    "mix1",
    "slewLink1",
    "drive2",
    "slewUp2",
    "slewDown2",
    "bias2",
    "warp2",
    "crush2",
    "outVol2",
    "attack2",
    "release2",
    "dynamics2",
    "dynamicSlew2",
    "mix2",
    "slewLink2",
    "dcRemove",
    "multiband",
    "oversample",
    "split",
];
const TYPE_FIELDS: [&str; 2] = ["type1", "type2"];

static SHAPE_KEYS: LazyLock<Box<[&'static str]>> = LazyLock::new(|| SlewShape::ALL.iter().map(|s| s.key()).collect());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.slewdistortion.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:slewdistortion", 1);
    for band in 0..2 {
        let k = |i: usize| KEYS[band * PER_BAND + i];
        s = s
            .param(ParamSpec::new(k(0), -24.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new(k(1), -96.0, 6.0, 6.0).unit("dB"))
            .param(ParamSpec::new(k(2), -96.0, 6.0, 6.0).unit("dB"))
            .param(ParamSpec::new(k(3), -2.0, 2.0, 0.0))
            .param(ParamSpec::new(k(4), 0.0, 0.99, 0.0))
            .param(ParamSpec::new(k(5), 0.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new(k(6), -24.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new(k(7), 0.01, 200.0, 2.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(k(8), 0.01, 800.0, 20.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(k(9), 0.0, 1.0, 0.0))
            .param(ParamSpec::new(k(10), -8.0, 8.0, 0.0))
            .param(ParamSpec::new(k(11), 0.0, 1.0, 1.0))
            .param(ParamSpec::new(k(12), 0.0, 1.0, 1.0).scale(Scale::Stepped));
    }
    let hard = SlewShape::HardClip.key();
    vec![
        s.param(ParamSpec::new("dcRemove", 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new("multiband", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("oversample", 0.0, 5.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("split", 100.0, 20_000.0, 200.0).scale(Scale::Log).unit("Hz"))
            .field(FieldSpec::choice(TYPE_FIELDS[0], &SHAPE_KEYS, hard))
            .field(FieldSpec::choice(TYPE_FIELDS[1], &SHAPE_KEYS, hard)),
    ]
}

/// The fewest oversampling stages the box runs (four times the engine's rate)
const MIN_STAGES: usize = 2;
/// How far the input buffer and the output buffer clip over 0 VU, dB
const INPUT_HEADROOM: f32 = 22.0;
const OUTPUT_HEADROOM: f32 = 24.0;
/// The input's hiss (ahead of the drive) and the box's floor (at the output), dBFS
const INPUT_HISS: f32 = -100.0;
const OUTPUT_HISS: f32 = -96.0;
/// How fast the scaling knobs glide, ms
const GLIDE_MS: f32 = 5.0;
/// The most the dynamics may raise the output: the ratio of the input's envelope to the output's
const MAX_DYNAMICS_GAIN: f32 = 32.0;
/// The envelopes' floor, -72 dBFS
const MIN_FLOOR: f32 = 0.0012589;
/// Hz: the DC follower's corner
const DC_FREQ: f32 = 7.0;
/// The values that glide, per band: drive, output volume, mix, warp, crush, dynamics
const GLIDING: usize = 6;

/// The delay of the oversampling's two filters at low frequencies, in samples at the engine's rate, for 4, 8, 16 and
/// 32 times (measured: a 100 Hz sine, in against out)
const LATENCY: [u32; MAX_STAGES + 1] = [0, 0, 5, 5, 5, 5];

/// One band's values for a block, worked out once
#[derive(Clone, Copy)]
struct Prepared {
    shape: SlewShape,
    slew_up: f32,
    slew_down: f32,
    attack: f32,
    release: f32,
    dynamic_slew: f32,
    slew_link: bool,
    /// The targets of the gliding values
    target: [f32; GLIDING],
}

/// The unit's whole signal path
#[derive(Clone, Debug)]
struct Engine {
    sample_rate: f32,
    stages: Option<usize>,
    upsampler: [VariableUpsampler; 2],
    downsampler: [VariableDownsampler; 2],
    lp: LinkwitzRiley,
    hp: LinkwitzRiley,
    split: Option<f32>,
    time_per_ms: f32,
    glide: f32,
    dc_coeff: f32,
    bias_coeff: f32,
    input_clip: f32,
    output_clip: f32,
    hiss_in: Hiss,
    hiss_out: Hiss,
    /// The gliding values now, per band (none before the first block)
    now: Option<[[f32; GLIDING]; 2]>,
    was_multiband: bool,
    // Per channel of each band: high (or only) left and right, low left and right
    slew_out: [f32; 4],
    dc_offset: [f32; 4],
    in_env: [f32; 4],
    out_env: [f32; 4],
    // The loudest input (times the band's drive) and output of each channel since the last `take_peaks`
    in_peak: [f32; 4],
    out_peak: [f32; 4],
    over: [[f32; MAX_FACTOR]; 2],
    true_bias: [f32; 2],
}

impl Engine {
    fn new(sample_rate: f32, seed: u64) -> Self {
        let mut e = Self {
            sample_rate,
            stages: None,
            upsampler: [VariableUpsampler::new(0, sample_rate), VariableUpsampler::new(0, sample_rate)],
            downsampler: [VariableDownsampler::new(0, sample_rate), VariableDownsampler::new(0, sample_rate)],
            lp: LinkwitzRiley::new(sample_rate),
            hp: LinkwitzRiley::new(sample_rate),
            split: None,
            time_per_ms: 0.0,
            glide: 0.0,
            dc_coeff: 0.0,
            bias_coeff: expf(-1.0 / (0.01 * sample_rate)),
            input_clip: NOMINAL * db(INPUT_HEADROOM),
            output_clip: NOMINAL * db(OUTPUT_HEADROOM),
            hiss_in: Hiss::new(seed),
            hiss_out: Hiss::new(seed ^ 0x9e37_79b9),
            now: None,
            was_multiband: false,
            slew_out: [0.0; 4],
            dc_offset: [0.0; 4],
            in_env: [0.0; 4],
            out_env: [0.0; 4],
            in_peak: [0.0; 4],
            out_peak: [0.0; 4],
            over: [[0.0; MAX_FACTOR]; 2],
            true_bias: [0.0; 2],
        };
        e.set_stages(MIN_STAGES);
        e
    }

    /// The panel's meters: the peaks since the last call, as the input's (times the band's drive) and the output's
    /// per channel (high band left and right, low band left and right), and starts again
    fn take_peaks(&mut self) -> ([f32; 4], [f32; 4]) {
        (std::mem::take(&mut self.in_peak), std::mem::take(&mut self.out_peak))
    }

    fn reset(&mut self) {
        self.clear_state();
        for (up, down) in self.upsampler.iter_mut().zip(self.downsampler.iter_mut()) {
            up.reset();
            down.reset();
        }
        self.lp.clear_history();
        self.hp.clear_history();
        self.true_bias = [0.0; 2];
        self.now = None;
    }

    fn clear_state(&mut self) {
        self.slew_out = [0.0; 4];
        self.dc_offset = [0.0; 4];
        self.in_env = [0.0; 4];
        self.out_env = [0.0; 4];
        self.over = [[0.0; MAX_FACTOR]; 2];
    }

    /// Prepared for 2^`stages` times oversampling: the filters at the new rate and the state let go (not the bias)
    fn set_stages(&mut self, stages: usize) {
        let stages = stages.clamp(MIN_STAGES, MAX_STAGES);
        let rate_over = self.sample_rate * (1 << stages) as f32;
        self.upsampler = core::array::from_fn(|_| VariableUpsampler::new(stages, self.sample_rate));
        self.downsampler = core::array::from_fn(|_| VariableDownsampler::new(stages, self.sample_rate));
        self.lp.set_sample_rate(rate_over);
        self.hp.set_sample_rate(rate_over);
        self.lp.clear_history();
        self.hp.clear_history();
        self.split = None;
        self.time_per_ms = -1.0 / (rate_over * 0.001);
        self.glide = 1.0 - expf(-1.0 / (GLIDE_MS * 0.001 * rate_over));
        self.dc_coeff = expf(-2.0 * PI * DC_FREQ / rate_over);
        self.clear_state();
        self.stages = Some(stages);
    }

    fn ms_to_coeff(&self, ms: f32) -> f32 {
        if ms == 0.0 { 0.0 } else { expf(self.time_per_ms / ms) }
    }

    fn prepare(&self, b: &SlewBand, factor: f32) -> Prepared {
        Prepared {
            shape: b.shape,
            slew_up: dbfs_to_amp(b.slew_up) / factor,
            slew_down: dbfs_to_amp(b.slew_down) / factor,
            attack: self.ms_to_coeff(b.attack),
            release: self.ms_to_coeff(b.release),
            dynamic_slew: b.dynamic_slew,
            slew_link: b.slew_link,
            target: [dbfs_to_amp(b.drive), dbfs_to_amp(b.out_volume), b.mix, b.warp, dbfs_to_amp(b.crush), b.dynamics],
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]], s: &SlewDistortionSettings) {
        let want = s.oversampling.clamp(MIN_STAGES, MAX_STAGES);
        if self.stages != Some(want) {
            self.set_stages(want);
        }
        let factor = 1usize << self.stages.unwrap_or(MIN_STAGES);
        if self.split != Some(s.split) {
            self.lp.set_lowpass(s.split);
            self.hp.set_highpass(s.split);
            self.split = Some(s.split);
        }
        if s.multiband && !self.was_multiband {
            // the low band starts from nothing: what its memories hold is from the last time it ran
            for i in 2..4 {
                self.slew_out[i] = 0.0;
                self.dc_offset[i] = 0.0;
                self.in_env[i] = 0.0;
                self.out_env[i] = 0.0;
            }
        }
        self.was_multiband = s.multiband;
        let prepared = [self.prepare(&s.bands[0], factor as f32), self.prepare(&s.bands[1], factor as f32)];
        let mut now = self.now.unwrap_or([prepared[0].target, prepared[1].target]);
        let band = [0, 0, 1, 1];
        let channels = if s.multiband { 4 } else { 2 };
        let (input_clip, output_clip) = (self.input_clip, self.output_clip);
        let buffer = |x: f32, clip: f32| Colour::OpAmp.shape(x / clip) * clip;

        // The input: a host that sends a number that is not one must not poison the memories
        for frame in frames.iter_mut() {
            for v in frame.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        self.hiss_in.add(frames, INPUT_HISS);

        for frame in frames.iter_mut() {
            // The bias glides, so that moving it does not crackle
            for (b, bias) in self.true_bias.iter_mut().zip([s.bands[0].bias, s.bands[1].bias]) {
                *b = self.bias_coeff * *b + (1.0 - self.bias_coeff) * bias;
            }
            let bias = [self.true_bias[0], self.true_bias[0], self.true_bias[1], self.true_bias[1]];
            for ch in 0..2 {
                self.upsampler[ch].process(&mut self.over[ch], frame[ch]);
            }

            for n in 0..factor {
                for (v, p) in now.iter_mut().zip(&prepared) {
                    for (x, t) in v.iter_mut().zip(&p.target) {
                        *x += (t - *x) * self.glide;
                    }
                }
                let (l, r) = (buffer(self.over[0][n], input_clip), buffer(self.over[1][n], input_clip));
                let input = if s.multiband {
                    [self.hp.update(l, 0), self.hp.update(r, 1), self.lp.update(l, 0), self.lp.update(r, 1)]
                } else {
                    // (the crossover runs on, for its memories)
                    self.hp.update(l, 0);
                    self.hp.update(r, 1);
                    self.lp.update(l, 0);
                    self.lp.update(r, 1);
                    [l, r, 0.0, 0.0]
                };
                let mut out = [0.0f32; 4];
                for i in 0..channels {
                    let p = &prepared[band[i]];
                    let [drive, out_volume, mix, warp, crush, dynamics] = now[band[i]];
                    let abs_in = input[i].abs();
                    self.in_peak[i] = self.in_peak[i].max(abs_in * drive);
                    self.in_env[i] = if abs_in > self.in_env[i] {
                        self.in_env[i] * p.attack + abs_in * (1.0 - p.attack)
                    } else {
                        self.in_env[i] * p.release + abs_in * (1.0 - p.release)
                    };
                    self.in_env[i] = self.in_env[i].max(MIN_FLOOR);

                    let mut rate = input[i] - self.slew_out[i];
                    let slew_mult = if p.dynamic_slew != 0.0 {
                        powf(self.in_env[i], p.dynamic_slew).clamp(1e-12, 1e12)
                    } else {
                        1.0
                    };
                    let true_slew = (if rate >= 0.0 || p.slew_link { p.slew_up } else { p.slew_down }) * slew_mult;
                    rate = rate.clamp(-true_slew, true_slew);
                    self.slew_out[i] += rate;

                    let biased = self.slew_out[i] * drive + bias[i];
                    let dist_in = (biased - (warp / crush).copysign(biased)) / (1.0 - warp);
                    let mut dist = shape(p.shape, dist_in, drive);
                    dist = dist * (1.0 - warp) + warp.copysign(biased);
                    if biased.abs() < warp / crush {
                        dist = biased * crush;
                    }

                    self.dc_offset[i] = self.dc_offset[i] * self.dc_coeff + dist * (1.0 - self.dc_coeff);
                    // (the envelope follows the output without its offset even when the offset is left in)
                    let abs_out = (dist - self.dc_offset[i]).abs();
                    self.out_env[i] = if abs_out > self.out_env[i] {
                        self.out_env[i] * p.attack + abs_out * (1.0 - p.attack)
                    } else {
                        self.out_env[i] * p.release + abs_out * (1.0 - p.release)
                    };
                    self.out_env[i] = self.out_env[i].max(MIN_FLOOR);
                    if s.dc_remove {
                        dist -= self.dc_offset[i];
                    }
                    dist *= lerp(1.0, (self.in_env[i] / self.out_env[i]).min(MAX_DYNAMICS_GAIN), dynamics);
                    out[i] = lerp(input[i], dist, mix) * out_volume;
                    self.out_peak[i] = self.out_peak[i].max(out[i].abs());
                }
                self.over[0][n] = buffer(out[0] + out[2], output_clip);
                self.over[1][n] = buffer(out[1] + out[3], output_clip);
            }

            *frame = [self.downsampler[0].process(&mut self.over[0]), self.downsampler[1].process(&mut self.over[1])];
        }
        self.now = Some(now);
        self.hiss_out.add(frames, OUTPUT_HISS);
    }
}

/// The waveshaper
#[inline]
fn shape(shape: SlewShape, x: f32, drive: f32) -> f32 {
    match shape {
        SlewShape::HardClip => x.clamp(-1.0, 1.0),
        SlewShape::Tanh => {
            let t = x.clamp(-3.0, 3.0);
            let t2 = t * t;
            (t * (27.0 + t2) / (27.0 + 9.0 * t2)).clamp(-1.0, 1.0)
        }
        SlewShape::FastSoftClip1 => {
            let t = x.clamp(-2.0, 2.0);
            t / (1.0 + 0.25 * t * t)
        }
        SlewShape::FastSoftClip2 => {
            let t = x.clamp(-1.5, 1.5);
            t - (4.0 / 27.0) * t * t * t
        }
        SlewShape::Sinusoidal => {
            // A polynomial sine (x - x^3/6 + x^5/120) over a folded phase
            let mut m = (x - PI * 0.5) % (2.0 * PI);
            if m < 0.0 {
                m += 2.0 * PI;
            }
            let v = (m - PI).abs() - PI * 0.5;
            let v2 = v * v;
            let v3 = v2 * v;
            let v5 = v3 * v2;
            v - (v3 / 6.0) + (v5 / 120.0)
        }
        SlewShape::Foldback => (((x - 1.0) % 4.0).abs() - 2.0).abs() - 1.0,
        SlewShape::FullRectify => x.abs(),
        SlewShape::SmoothRectify => (x * x + 0.04).sqrt() - 0.2,
        SlewShape::HalfRectify => x.max(0.0),
        SlewShape::Bitcrush => {
            let scale = 16.0 / drive;
            (x / drive * scale).round() / scale
        }
    }
}

struct Slew {
    knobs: Knobs<COUNT>,
    shapes: [SlewShape; 2],
    dsp: Engine,
}

impl Slew {
    fn settings(&self) -> SlewDistortionSettings {
        let k = &self.knobs;
        let band = |b: usize| {
            let o = b * PER_BAND;
            SlewBand {
                shape: self.shapes[b],
                drive: k.get(o),
                slew_up: k.get(o + 1),
                slew_down: k.get(o + 2),
                bias: k.get(o + 3),
                warp: k.get(o + 4),
                crush: k.get(o + 5),
                out_volume: k.get(o + 6),
                attack: k.get(o + 7),
                release: k.get(o + 8),
                dynamics: k.get(o + 9),
                dynamic_slew: k.get(o + 10),
                mix: k.get(o + 11),
                slew_link: k.on(o + 12),
            }
        };
        let g = 2 * PER_BAND;
        SlewDistortionSettings {
            bands: [band(0), band(1)],
            dc_remove: k.on(g),
            multiband: k.on(g + 1),
            oversampling: k.get(g + 2).max(0.0) as usize,
            split: k.get(g + 3),
        }
    }
}

impl Effect for Slew {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.settings();
        self.dsp.process(frames, &s);
    }

    fn reset(&mut self) {
        self.dsp.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.dsp, &mut old.dsp);
        true
    }

    fn latency(&self) -> u32 {
        LATENCY[(self.knobs.get(2 * PER_BAND + 2).max(0.0) as usize).clamp(MIN_STAGES, MAX_STAGES)]
    }

    /// The meters' frame: eight peaks (linear), the input's four (each band's left and right, times its drive) then
    /// the output's four
    fn display(&mut self, frame: &mut [u8]) {
        let (i, o) = self.dsp.take_peaks();
        put_f32s(frame, &[i[0], i[1], i[2], i[3], o[0], o[1], o[2], o[3]]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let shapes = [view.choice(TYPE_FIELDS[0], SlewShape::from_key)?, view.choice(TYPE_FIELDS[1], SlewShape::from_key)?];
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x51e3_d157u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Slew { knobs, shapes, dsp: Engine::new(rate, seed) })
    })
}
