//! Calf Limiter: a stereo-linked lookahead limiter with an oversampled output and an automatic release that follows the
//! average level of the peaks (ASC). Ported from Calf's `Limiter` (`modules_limit.cpp`, `limiter_audio_module`; the
//! limiter itself is `dsp::lookahead_limiter` of `audio_fx.cpp`, the oversampler is `dsp::resampleN`; parameters from
//! `metadata.cpp`).
//!
//! Signal path, per frame: both sides times Input Gain; the oversampler (Oversampling times, each stage a low-pass at
//! half the rate, `primitives.rs`); the lookahead limiter, which works on the oversampled samples, a delay line of
//! Lookahead milliseconds in which it finds the gain each peak needs and walks the gain there before the peak arrives,
//! then back to 1 over Release (with ASC, the release walks toward the level of the peaks, when that is steeper); the
//! downsampler; the output clamped to the Limit (as the original does, "so that nothing is above the limit"); with
//! Auto-level the output is divided by the Limit; then Output Gain.
//!
//! Latency: the delay the output really has, reported to the host (and asked again when the Lookahead or the
//! Oversampling moves, as the gate does for its look-ahead): the lookahead's (the buffer's half-length less one frame,
//! in oversampled samples, each a fraction of a host sample) plus the oversampler's filter delay for the setting,
//! rounded. Departure: Calf reports no latency; this port reports what it delays. The A/B is unaffected.
//!
//! Calf's copyright (the sources `modules_limit.cpp` and `audio_fx.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman,
//! Markus Schmidt, Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Departures from the original, and why:
//! - Calf's bypass is not ported (the rack bypasses), and neither is its multiband coefficient (the limiter is not
//!   the multiband one: the coefficient is always 1).
//! - The lookahead buffer is sized once, at the build, for the largest oversampling; a change of oversampling does not
//!   allocate (the original allocates there), it clears the buffers as a fresh allocation would.
//! - The buffer is never shorter than one stereo frame, so a very short Lookahead at a very low rate cannot divide by
//!   zero (the original would read out of range there).
//!
//! LOW LATENCY (`lowLatency`, off by default; off is the sound above, bit for bit): the lookahead is capped at 2 ms
//! (`LOW_LATENCY_LOOKAHEAD_MS`, whatever the Lookahead knob says above it) and the oversampling is held at 1 (no
//! half-band stages, so no filter delay and a fifth of the work at 4 times). The latency reported is the true one of
//! the mode. What is lost: a gain that walks to the limit over 2 ms instead of 5 ms is a faster modulation, so a loud
//! low note is distorted more by the limiter (the harmonics of the gain ride), and no oversampling means no headroom
//! for the peaks between the samples (the output is still clamped at the Limit, so nothing is above it).
//!
//! Meters (the live frame): the peaks of the input and the output (in L, in R, out L, out R, after Input Gain and
//! after Output Gain), falling a second per 20 dB; the clip lights of the four; the attenuation (the gain the limiter
//! takes, 1 when it takes none, a reverse meter); and the ASC light (the original writes the lit length, sample rate
//! over 8, while the ASC release is active, and counts it down). The live frame is ten little-endian `f32`: the four
//! levels, the four clip lights (0 or 1), the attenuation, the ASC light; the order of Calf's outputs.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Resampler, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};
use crate::low_latency;

pub const ID: &str = "calf-limiter";

/// The knobs, in the order of the schema's params (Calf's parameter order, without the outputs and the bypass)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const LIMIT: usize = 2;
const ATTACK: usize = 3;
const RELEASE: usize = 4;
const ASC: usize = 5;
const ASC_COEFF: usize = 6;
const OVERSAMPLING: usize = 7;
const AUTO_LEVEL: usize = 8;
/// The lookahead cap of the low latency mode, ms
pub const LOW_LATENCY_LOOKAHEAD_MS: f32 = 2.0;

const KEYS: [&str; 9] =
    ["level_in", "level_out", "limit", "attack", "release", "asc", "asc_coeff", "oversampling", "auto_level"];

/// Calf's `channels` of the limiter (a stereo buffer, interleaved)
const CH: i32 = 2;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-limiter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 40 }),
    build,
    // The output is clamped to the Limit (at most 1) and divided by it only under Auto-level, so it stays within the
    // Output Gain (at most 64) whatever the input
    // (the low latency mode is another structure: the unit is built again and the old memory is not carried over)
    tests: TestHints { max_level: 64.0, no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-limiter", 2)
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LIMIT], 0.0625, 1.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[ATTACK], 0.1, 10.0, 5.0).unit("ms"))
            .param(ParamSpec::new(KEYS[RELEASE], 1.0, 1000.0, 50.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[ASC], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[ASC_COEFF], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[OVERSAMPLING], 1.0, 4.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[AUTO_LEVEL], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .field(low_latency::field())
            .upgrade(1, low_latency::upgrade),
    ]
}

/// `dsp::lookahead_limiter`'s buffer size for a rate: `(int)(srate * 0.1 * channels) + channels`, in floats, as the
/// original sizes it (a 100 ms buffer of the lookahead, the most a Lookahead of 10 ms can need, with margin)
fn buffer_len(srate: u32) -> usize {
    ((srate as f32 * (100.0f32 / 1000.0f32) * CH as f32) as i32 + CH) as usize
}

/// `denormal(float &)` of the original: a value is added to and taken back from 1e-18 in double, then stored as float
#[inline]
fn denormal(x: f32) -> f32 {
    let y = (f64::from(x) + 1e-18) as f32;
    (f64::from(y) - 1e-18) as f32
}

/// `dsp::lookahead_limiter` (`audio_fx.h`, `audio_fx.cpp`, by Christian Holschuh and Markus Schmidt): the delay line
/// of the stereo samples (interleaved, `buffer`), the ring of the gain changes still to come (`nextpos`: where each one
/// takes effect, `nextdelta`: its step), and the ASC memory (the sum and the count of the peaks above the limit).
struct Lookahead {
    limit: f32,
    attack: f32,
    release: f32,
    weight: f32,
    /// The rate the buffers run at (the host's, times the oversampling)
    srate: u32,
    /// The gain now, the highest attenuation since it was last asked for (the meter)
    att: f32,
    att_max: f32,
    pos: i32,
    buffer_size: i32,
    delta: f32,
    auto_release: bool,
    asc_active: bool,
    buffer: Vec<f32>,
    nextiter: i32,
    nextlen: i32,
    nextpos: Vec<i32>,
    nextdelta: Vec<f32>,
    asc: f32,
    asc_c: i32,
    asc_pos: i32,
    asc_changed: bool,
    asc_coeff: f32,
    /// The buffer is being filled: the output is silent until the first cycle through the buffer is done
    sanitize: bool,
}

impl Lookahead {
    /// A limiter whose buffers can hold the largest rate (`cap` floats)
    fn new(cap: usize) -> Lookahead {
        Lookahead {
            limit: 1.0,
            attack: 0.005,
            release: 0.0,
            weight: 1.0,
            srate: 0,
            att: 1.0,
            att_max: 1.0,
            pos: 0,
            buffer_size: 0,
            delta: 0.0,
            auto_release: false,
            asc_active: false,
            buffer: vec![0.0; cap],
            nextiter: 0,
            nextlen: 0,
            nextpos: vec![-1; cap],
            nextdelta: vec![0.0; cap],
            asc: 0.0,
            asc_c: 0,
            asc_pos: -1,
            asc_changed: false,
            asc_coeff: 1.0,
            sanitize: false,
        }
    }

    /// `set_sample_rate`: the buffers for this rate, cleared (as the original's fresh allocation is), then `reset`
    fn set_sample_rate(&mut self, srate: u32) {
        self.srate = srate;
        let n = buffer_len(srate);
        self.buffer[..n].fill(0.0);
        self.nextdelta[..n].fill(0.0);
        self.nextpos[..n].fill(-1);
        self.reset();
    }

    /// `set_params(l, a, r, w, ar, arc)`: the limit (a linear factor), the lookahead and the release (in ms, as the
    /// original takes them), the weight, ASC on or off and the ASC level
    fn set_params(&mut self, limit: f32, attack_ms: f32, release_ms: f32, weight: f32, asc: bool, asc_coeff: f32) {
        self.limit = limit;
        self.attack = attack_ms / 1000.0;
        self.release = release_ms / 1000.0;
        self.auto_release = asc;
        self.asc_coeff = asc_coeff;
        self.weight = weight;
    }

    /// `reset`: the lookahead buffer is cleared as it is refilled (the output is silent for a cycle), the gain is 1
    fn reset(&mut self) {
        let bs = (self.srate as f32 * self.attack * CH as f32) as i32;
        self.buffer_size = (bs - bs % CH).max(CH);
        self.sanitize = true;
        self.pos = 0;
        self.nextpos[0] = -1;
        self.nextlen = 0;
        self.nextiter = 0;
        self.delta = 0.0;
        self.att = 1.0;
        self.reset_asc();
    }

    /// `reset_asc`: the ASC memory starts again
    fn reset_asc(&mut self) {
        self.asc = 0.0;
        self.asc_c = 0;
        self.asc_pos = self.pos;
        self.asc_changed = true;
    }

    /// The buffers cleared, for a reset of the sound (the panic command): the gain changes forgotten too
    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.nextdelta.fill(0.0);
        self.nextpos.fill(-1);
        self.reset();
    }

    /// `get_rdelta`: the release step from attenuation `att` (with ASC, toward the average level of the peaks when that
    /// is the steeper way back)
    fn get_rdelta(&mut self, att: f32, use_asc: bool) -> f32 {
        // the attenuation of the average peak: the limit over the ASC level, times the count of peaks over the limit
        let a_att = (self.limit * self.weight) / (self.asc_coeff * self.asc) * self.asc_c as f32;
        let step = self.srate as f32 * self.release;
        let mut rdelta = ((1.0 - f64::from(att)) / f64::from(step)) as f32;
        if use_asc && self.auto_release && self.asc_c > 0 && a_att > att {
            let delta = ((a_att - att) / step).max(rdelta / 10.0);
            if delta < rdelta {
                self.asc_active = true;
                rdelta = delta;
            }
        }
        rdelta
    }

    /// `process`: one oversampled stereo sample through the lookahead
    #[inline]
    fn process(&mut self, left: &mut f32, right: &mut f32) {
        let bs = self.buffer_size;
        let p = self.pos as usize;
        // fill the lookahead buffer (zeros while it is being sanitised)
        if self.sanitize {
            self.buffer[p] = 0.0;
            self.buffer[p + 1] = 0.0;
        } else {
            self.buffer[p] = *left;
            self.buffer[p + 1] = *right;
        }
        // the limit, with the weight (the multiband coefficient is always 1 here)
        let lim = self.limit * self.weight;
        // the input's peak: the louder of the two sides
        let peak = if left.abs() > right.abs() { left.abs() } else { right.abs() };
        if self.auto_release && peak > lim {
            self.asc += peak;
            self.asc_c += 1;
        }
        if peak > lim {
            // the attenuation this peak needs, and the step to walk there over the buffer
            let att_needed = (lim / peak).min(1.0);
            let rdelta = self.get_rdelta(att_needed, false);
            let d = (lim / peak - self.att) / bs as f32 * CH as f32;
            if d < self.delta {
                // the more important step: all the stored ones are forgotten
                self.nextpos[0] = self.pos;
                self.nextpos[1] = -1;
                self.nextdelta[0] = rdelta;
                self.nextlen = 1;
                self.nextiter = 0;
                self.delta = d;
            } else {
                // walk the stored steps to see whether this peak is more important than one of them
                let mut found = false;
                let mut i = self.nextiter;
                while i < self.nextiter + self.nextlen {
                    let j = (i % bs) as usize;
                    let np = self.nextpos[j] as usize;
                    let pk = if self.buffer[np].abs() > self.buffer[np + 1].abs() {
                        self.buffer[np].abs()
                    } else {
                        self.buffer[np + 1].abs()
                    };
                    let steps = ((bs - self.nextpos[j] + self.pos) % bs) / CH;
                    let d2 = (lim / peak - lim / pk) / steps as f32;
                    if d2 < self.nextdelta[j] {
                        self.nextdelta[j] = d2;
                        found = true;
                        break;
                    }
                    i += 1;
                }
                if found {
                    // throw away what comes after the important step, and add the release after this peak
                    self.nextlen = i - self.nextiter + 1;
                    let k = ((self.nextiter + self.nextlen) % bs) as usize;
                    self.nextpos[k] = self.pos;
                    self.nextdelta[k] = rdelta;
                    self.nextpos[((self.nextiter + self.nextlen + 1) % bs) as usize] = -1;
                    self.nextlen += 1;
                }
            }
        }

        // the output is the sample that left the buffer, at the gain now
        let r = (self.pos + CH) % bs;
        let ru = r as usize;
        *left = self.buffer[ru];
        *right = self.buffer[ru + 1];
        let out_peak = if left.abs() > right.abs() { left.abs() } else { right.abs() };
        if self.pos == self.asc_pos && !self.asc_changed {
            self.asc_pos = -1;
        }
        if self.auto_release && self.asc_pos == -1 && out_peak > self.limit * self.weight {
            self.asc -= out_peak;
            self.asc_c -= 1;
        }
        self.att += self.delta;
        *left *= self.att;
        *right *= self.att;
        if r == self.nextpos[self.nextiter as usize] {
            // a stored position is reached: the gain steps to its own step (or, with ASC, to the release)
            if self.auto_release {
                self.delta = self.get_rdelta(self.att, true);
                if self.nextlen > 1 {
                    let np_i = self.nextpos[((self.nextiter + 1) % bs) as usize];
                    let np = np_i as usize;
                    let pk = if self.buffer[np].abs() > self.buffer[np + 1].abs() {
                        self.buffer[np].abs()
                    } else {
                        self.buffer[np + 1].abs()
                    };
                    let steps = ((bs + np_i - r) % bs) / CH;
                    let d = (lim / pk - self.att) / steps as f32;
                    if d < self.delta {
                        self.delta = d;
                    }
                }
            } else {
                self.delta = self.nextdelta[self.nextiter as usize];
                self.att = lim / out_peak;
            }
            self.nextlen -= 1;
            self.nextpos[self.nextiter as usize] = -1;
            self.nextiter = (self.nextiter + 1) % bs;
        }

        if self.att > 1.0 {
            // the release is over: the gain is 1 and the ring is empty
            self.att = 1.0;
            self.delta = 0.0;
            self.nextiter = 0;
            self.nextlen = 0;
            self.nextpos[0] = -1;
        }
        if self.sanitize {
            *left = 0.0;
            *right = 0.0;
        }
        // the gain never reaches 0 (the original's floor), and a gain near 1 or a step near 0 is taken as 1 or 0
        if self.att <= 0.0 {
            self.att = 0.000_000_000_000_1;
            self.delta = (1.0 - self.att) / (self.srate as f32 * self.release);
        }
        if self.att != 1.0 && f64::from(1.0 - self.att) < 0.000_000_000_000_1 {
            self.att = 1.0;
        }
        if self.delta != 0.0 && f64::from(self.delta.abs()) < 0.000_000_000_000_01 {
            self.delta = 0.0;
        }
        *left = denormal(*left);
        *right = denormal(*right);
        self.att_max = if self.att < self.att_max { self.att } else { self.att_max };
        self.pos = (self.pos + CH) % bs;
        if self.sanitize && self.pos == 0 {
            self.sanitize = false;
        }
        self.asc_changed = false;
    }

    /// `get_attenuation`: the highest attenuation since the last call (1 if none), then the meter starts again
    fn get_attenuation(&mut self) -> f32 {
        let a = self.att_max;
        self.att_max = 1.0;
        a
    }

    /// `get_asc`: whether the ASC release became active since the last call
    fn get_asc(&mut self) -> bool {
        if !self.asc_active {
            return false;
        }
        self.asc_active = false;
        true
    }
}

/// The limiter with its settings, the oversampler's two sides and the meters: in L, in R, out L, out R, and the
/// attenuation (a reverse meter)
struct Limiter {
    knobs: Knobs<9>,
    rate: u32,
    asc_led: u32,
    oversampling_old: i32,
    limit_old: f32,
    asc_old: bool,
    attack_old: f32,
    look: Lookahead,
    resampler: [Resampler; 2],
    meters: [Vumeter; 5],
    /// The delay the output really has (the lookahead's and the oversampler's), reported to the host
    latency: u32,
    /// LOW LATENCY: the lookahead capped and no oversampling
    low: bool,
}

/// The delay the oversampler adds, in host samples: the centroid (first moment over mass) of the impulse response of
/// its up-sampling and down-sampling chain with the lookahead at unity, simulated on fresh copies of the stages
/// (nothing allocated). Zero at one times: no stage is in the path.
fn oversampler_delay(rate: u32, over: usize) -> f64 {
    if over <= 1 {
        return 0.0;
    }
    let mut up = Resampler::default();
    up.set_params(rate, over as i32, 2);
    let mut down = up.clone();
    let (mut mass, mut moment) = (0.0f64, 0.0f64);
    for n in 0..1024usize {
        let x = if n == 0 { 1.0 } else { 0.0 };
        up.upsample(x);
        let group = *up.samples();
        *down.samples() = group;
        let y = down.downsample();
        mass += y;
        moment += n as f64 * y;
    }
    if mass.abs() < 1e-12 { 0.0 } else { moment / mass }
}

impl Limiter {
    fn new(knobs: Knobs<9>, rate: u32, low: bool) -> Limiter {
        // the buffers take the largest oversampling (4), so that no change of it allocates
        let cap = buffer_len(rate.saturating_mul(4));
        let mut l = Limiter {
            knobs,
            rate,
            asc_led: 0,
            oversampling_old: -1,
            limit_old: -1.0,
            asc_old: true,
            attack_old: -1.0,
            look: Lookahead::new(cap),
            resampler: [Resampler::default(), Resampler::default()],
            meters: [Vumeter::new(1.0, f64::from(rate)); 5],
            latency: 0,
            low,
        };
        l.set_sample_rate();
        // the settings reach the limiter at the build, so that the latency it reports is the one of its settings
        l.update();
        l
    }

    /// `set_sample_rate`: the meters (the attenuation one reverse), then the oversampling at the current setting
    fn set_sample_rate(&mut self) {
        let rate = f64::from(self.rate);
        for (i, m) in self.meters.iter_mut().enumerate() {
            *m = Vumeter::new(1.0, rate);
            m.set_reverse(i == 4);
        }
        self.set_srates();
    }

    /// The oversampling, as the original takes it (whole numbers from 1 to 4)
    fn oversampling(&self) -> usize {
        if self.low { 1 } else { (self.knobs.get(OVERSAMPLING) as i32).clamp(1, 4) as usize }
    }

    /// `set_srates`: the oversampler and the lookahead at the oversampled rate
    fn set_srates(&mut self) {
        let over = self.oversampling() as i32;
        for r in &mut self.resampler {
            r.set_params(self.rate, over, 2);
        }
        self.look.set_sample_rate((self.rate as f32 * over as f32) as u32);
        self.refresh_latency();
    }

    /// The latency: the oversampler's delay, and the lookahead's (its buffer's half-length less the frame in it, in
    /// oversampled samples, each the 1/over of a host sample)
    fn refresh_latency(&mut self) {
        let over = self.oversampling();
        let look_steps = (self.look.buffer_size / CH - 1).max(0) as f64;
        let total = oversampler_delay(self.rate, over) + look_steps / over as f64;
        self.latency = total.round() as u32;
    }

    /// `params_changed`: the settings reach the limiter, and what they change is reset as the original resets it
    fn update(&mut self) {
        let limit = self.knobs.get(LIMIT);
        let attack = if self.low {
            self.knobs.get(ATTACK).min(LOW_LATENCY_LOOKAHEAD_MS)
        } else {
            self.knobs.get(ATTACK)
        };
        let release = self.knobs.get(RELEASE);
        let asc = self.knobs.on(ASC);
        let asc_coeff = self.knobs.get(ASC_COEFF);
        let over = if self.low { 1.0 } else { self.knobs.get(OVERSAMPLING) };
        // pow(0.5, (asc_coeff - 0.5) * 2 * -1), in double, as the original computes the ASC level's curve
        let arc = 0.5f64.powf(-((f64::from(asc_coeff) - 0.5) * 2.0)) as f32;
        self.look.set_params(limit, attack, release, 1.0, asc, arc);
        if attack != self.attack_old {
            self.attack_old = attack;
            self.look.reset();
            self.refresh_latency();
        }
        if limit != self.limit_old || asc != self.asc_old {
            self.asc_old = asc;
            self.limit_old = limit;
            self.look.reset_asc();
        }
        if self.oversampling_old as f32 != over {
            self.oversampling_old = over as i32;
            self.set_srates();
        }
    }

    /// One frame: the input's gain, the oversampled limiting, the clamp and the output's gain, and the meters
    #[inline]
    fn sample(
        &mut self,
        input: [f32; 2],
        level_in: f32,
        level_out: f32,
        limit: f32,
        auto_level: bool,
        over: usize,
    ) -> [f32; 2] {
        let in_l = input[0] * level_in;
        let in_r = input[1] * level_in;
        self.resampler[0].upsample(f64::from(in_l));
        self.resampler[1].upsample(f64::from(in_r));
        for i in 0..over {
            let mut tl = self.resampler[0].samples()[i] as f32;
            let mut tr = self.resampler[1].samples()[i] as f32;
            self.look.process(&mut tl, &mut tr);
            self.resampler[0].samples()[i] = f64::from(tl);
            self.resampler[1].samples()[i] = f64::from(tr);
            if self.look.get_asc() {
                self.asc_led = self.rate >> 3;
            }
        }
        let mut out_l = self.resampler[0].downsample() as f32;
        let mut out_r = self.resampler[1].downsample() as f32;
        // nothing is above the limit (the original's guard)
        out_l = out_l.max(-limit).min(limit);
        out_r = out_r.max(-limit).min(limit);
        if auto_level {
            out_l /= limit;
            out_r /= limit;
        }
        out_l *= level_out;
        out_r *= level_out;
        let att = self.look.get_attenuation();
        let values = [in_l, in_r, out_l, out_r, att];
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        [out_l, out_r]
    }

    /// The piece: the settings, the ASC light counted down, the frames, the meters falling
    fn run(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        let limit = self.knobs.get(LIMIT);
        let auto_level = self.knobs.on(AUTO_LEVEL);
        let over = self.oversampling();
        let n = frames.len() as u32;
        self.asc_led -= self.asc_led.min(n);
        for frame in frames.iter_mut() {
            *frame = self.sample(*frame, level_in, level_out, limit, auto_level, over);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }
}

fn lit(m: &Vumeter) -> f32 {
    if m.clip > 0.0 { 1.0 } else { 0.0 }
}

impl Effect for Limiter {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.run(frames);
    }

    fn reset(&mut self) {
        self.look.clear();
        for r in &mut self.resampler {
            r.clear_state();
        }
        for m in &mut self.meters {
            let rev = m.reverse;
            m.set_reverse(rev);
        }
        self.asc_led = 0;
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate || old.low != self.low {
            return false;
        }
        self.latency = old.latency;
        std::mem::swap(&mut self.look, &mut old.look);
        std::mem::swap(&mut self.resampler, &mut old.resampler);
        self.meters = old.meters;
        self.asc_led = old.asc_led;
        self.oversampling_old = old.oversampling_old;
        self.limit_old = old.limit_old;
        self.asc_old = old.asc_old;
        self.attack_old = old.attack_old;
        true
    }

    /// The live frame: the levels (in L, in R, out L, out R), the clip lights in the same order, the attenuation, then
    /// the ASC light (Calf's outputs in their order)
    fn display(&mut self, frame: &mut [u8]) {
        let m = &self.meters;
        let v = [
            m[0].level,
            m[1].level,
            m[2].level,
            m[3].level,
            lit(&m[0]),
            lit(&m[1]),
            lit(&m[2]),
            lit(&m[3]),
            m[4].level,
            self.asc_led as f32,
        ];
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    let low = low_latency::read(state)?;
    EffectProcessor::build(cx, || Ok(Limiter::new(knobs, rate, low)))
}
