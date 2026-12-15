//! Calf Sidechain Limiter: the multiband limiter (the signal split into four bands by a crossover, each band limited
//! by its own lookahead limiter, the sum limited again by a broadband limiter) with a fifth strip, the sidechain: the
//! unit's second stereo input (the key), times Level S/C, goes through its own oversampler and limiter, takes part in
//! the multiband coefficient with its weight, and, as in the original, is added to the output (when it is soloed or
//! nothing is: the original's "S/C" strip is one more band of the sum). Ported from Calf's `SidechainLimiter`
//! (`modules_limit.cpp`, `sidechainlimiter_audio_module`, by Markus Schmidt and Christian Holschuh; the limiters are
//! `dsp::lookahead_limiter` and the oversampler `dsp::resampleN` of `audio_fx.cpp`; the crossover is
//! `dsp::crossover`; parameters from `metadata.cpp`). The strips, the crossover and the lookaheads are those of the
//! Multiband Limiter (`primitives.rs`).
//!
//! Signal path, per frame: both sides times Input Gain, the key times Level S/C; the crossover (Calf's four bands);
//! each band, and the key, oversampled (Oversampling times); per oversampled sample, the multiband coefficient (the
//! limit over the weighted sum of the five strips, each clipped to the limit, capped at 1) is written into a delay
//! line of Lookahead milliseconds, and each strip's limiter reads that coefficient at the same positions; the soloed
//! strips (all, when none is soloed) summed; the sum through the broadband limiter (the same delay); the downsampler;
//! the output clamped to the Limit; with Auto-level the output is divided by the Limit; then Output Gain.
//!
//! The sidechain input: the effect has a stereo key input (`sidechain`, [`crate::effect::sidechain_ports`]). With
//! nothing routed to it the key is silent, as in Calf with its key inputs unconnected (the unit then limits its
//! signal alone: this unit has no "own signal" key, the key is a band of the sum).
//!
//! The settings: Calf runs its `params_changed` once per run of 256 frames (its reference renderer's blocks), and this
//! port does the same on a 256-frame grid counted from the build.
//!
//! Latency: the instant the output of a click peaks, reported to the host and asked again when a split, the attack or
//! the oversampling moves, as the Multiband Limiter's (the signal's path: the crossover, the oversamplers, the two
//! lookaheads; the key's strip adds nothing to it). Departure: Calf reports no latency.
//!
//! Calf's copyright (the source file `modules_limit.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Departures from the original, and why:
//! - Calf's bypass is not ported (the rack bypasses).
//! - The Filter Mode is a choice field read at the build (a change takes a new unit).
//! - The buffers are sized once, at the build, for the largest oversampling; a change of oversampling does not
//!   allocate (the original allocates there), it clears them as a fresh allocation would.
//! - The lookahead's buffer is never shorter than one stereo frame (see `primitives.rs`).
//! - The original's meters of the attenuation are initialised for eight of its eleven meters, so the attenuations of
//!   the Hi band and the S/C strip are never written: here all five are metered.
//!
//! LOW LATENCY (`lowLatency`, off by default; off is the sound above, bit for bit): the lookahead of both limiters is
//! capped at 2 ms (`LOW_LATENCY_LOOKAHEAD_MS`, whatever the Lookahead knob says above it) and the oversampling is held
//! at 1 (no half-band stages: no filter delay, and the oversampled strips are not run). The latency reported is the
//! true one of the mode (the two lookaheads in series: 8 ms at the default attack, 4 ms here). What is lost: the gain
//! walks to the limit twice as fast, which distorts loud low notes more, and the peaks between the samples are
//! not caught (the output is still clamped at the Limit).
//!
//! Meters (the live frame, Calf's outputs in their order): the peaks of In L, In R, Out L, Out R (falling a second per
//! 20 dB); their clip lights; the peaks of S/C L and S/C R; the attenuation of each of the five strips (the lowest gain
//! its limiter took, times the broadband's: a reverse meter that starts at 1); the effective release of each strip (in
//! ms); and the ASC light (the lit length, sample rate over 8, while an ASC release is active, counting down).
//! Twenty-one little-endian `f32`s: the four levels, the four clip lights (0 or 1), the two key levels, the five
//! attenuations, the five effective releases, then the ASC light.

use std::array;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{
    CROSSOVER_BANDS, Crossover, LookaheadLimiter, Resampler, Vumeter, cmax, cmin, lookahead_capacity,
};
use crate::low_latency;
use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "calf-sidechainlimiter";

/// The bands of the crossover (Calf's four) and the strips (the bands and the sidechain)
const BANDS: usize = CROSSOVER_BANDS;
const STRIPS: usize = BANDS + 1;
/// Calf's channels (a stereo buffer, interleaved)
const CH: i32 = 2;
/// Calf's `params_changed` runs once per run of this many frames (the reference's blocks)
const RUN: u64 = 256;
/// The largest oversampling the parameter allows
const OVER_MAX: u32 = 4;
/// The live frame: 4 levels, 4 clip lights, 2 key levels, 5 attenuations, 5 effective releases, the ASC light
pub const FRAME_BYTES: usize = 21 * 4;

/// The knobs, in the order of the schema's params (Calf's port order, without the outputs and the bypass)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const FREQ: [usize; BANDS - 1] = [2, 3, 4];
const LIMIT: usize = 5;
const ATTACK: usize = 6;
const RELEASE: usize = 7;
const MINREL: usize = 8;
/// Per strip: the weight, the release, the solo (the first of each run of five)
const WEIGHT: usize = 9;
const REL_BAND: usize = 14;
const SOLO: usize = 19;
const ASC: usize = 24;
const ASC_COEFF: usize = 25;
const OVERSAMPLING: usize = 26;
const LEVEL_SC: usize = 27;
const AUTO_LEVEL: usize = 28;
/// The lookahead cap of the low latency mode, ms
pub const LOW_LATENCY_LOOKAHEAD_MS: f32 = 2.0;

const KNOBS: usize = 29;

const KEYS: [&str; KNOBS] = [
    "level_in",
    "level_out",
    "freq0",
    "freq1",
    "freq2",
    "limit",
    "attack",
    "release",
    "minrel",
    "weight0",
    "weight1",
    "weight2",
    "weight3",
    "weight_sc",
    "release0",
    "release1",
    "release2",
    "release3",
    "release_sc",
    "solo0",
    "solo1",
    "solo2",
    "solo3",
    "solo_sc",
    "asc",
    "asc_coeff",
    "oversampling",
    "level_sc",
    "auto_level",
];

/// The defaults of the strips' releases (Calf's `Release 1..4` and `Release S/C`)
const REL_DEFAULT: [f64; STRIPS] = [0.5, 0.2, -0.2, -0.5, -0.5];

const MODE_KEYS: [&str; 2] = ["lr4", "lr8"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-sidechainlimiter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The output is clamped to the Limit (at most 1) and divided by it only under Auto-level, so it stays within the
    // Output Gain (at most 64) whatever the input
    tests: TestHints { max_level: 64.0, no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut schema = NodeSchema::new("plugin:calf-sidechainlimiter", 2)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[FREQ[0]], 10.0, 20_000.0, 100.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[1]], 10.0, 20_000.0, 750.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[FREQ[2]], 10.0, 20_000.0, 5000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[LIMIT], 0.0625, 1.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[ATTACK], 0.1, 10.0, 4.0).unit("ms"))
        .param(ParamSpec::new(KEYS[RELEASE], 1.0, 1000.0, 30.0).scale(Scale::Log).unit("ms"))
        .param(ParamSpec::new(KEYS[MINREL], 0.0, 1.0, 0.0).scale(Scale::Stepped));
    for b in 0..STRIPS {
        schema = schema.param(ParamSpec::new(KEYS[WEIGHT + b], -1.0, 1.0, 0.0));
    }
    for b in 0..STRIPS {
        schema = schema.param(ParamSpec::new(KEYS[REL_BAND + b], -1.0, 1.0, REL_DEFAULT[b]));
    }
    for b in 0..STRIPS {
        schema = schema.param(ParamSpec::new(KEYS[SOLO + b], 0.0, 1.0, 0.0).scale(Scale::Stepped));
    }
    schema = schema
        .param(ParamSpec::new(KEYS[ASC], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[ASC_COEFF], 0.0, 1.0, 0.5))
        .param(ParamSpec::new(KEYS[OVERSAMPLING], 1.0, 4.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[LEVEL_SC], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[AUTO_LEVEL], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .field(FieldSpec::choice("mode", &MODE_KEYS, "lr8"))
        .field(low_latency::field())
        .upgrade(1, low_latency::upgrade);
    vec![schema]
}

fn mode_from_key(key: &str) -> Option<u8> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as u8)
}

/// Everything that sounds: Calf's `multibandlimiter_audio_module` after its constructor, its settings applied
struct Sound {
    rate: u32,
    crossover: Crossover,
    strips: [LookaheadLimiter; STRIPS],
    broadband: LookaheadLimiter,
    /// [band][side]: the oversampler's up-sampling and down-sampling of each band (the strips' own)
    resampler: [[Resampler; 2]; STRIPS],
    /// Calf's `over`: the oversampling now (a whole number from 1 to 4)
    over: f32,
    solo: [bool; STRIPS],
    no_solo: bool,
    weight: [f32; STRIPS],
    weight_old: [f32; STRIPS],
    limit_old: f32,
    asc_old: bool,
    attack_old: f32,
    oversampling_old: f32,
    /// The multiband coefficient of each oversampled sample of the delay line, and that line's length
    buffer: Vec<f32>,
    buffer_size: usize,
    pos: usize,
    sanitize: bool,
    /// The frame's oversampled strips and their sum (scratch, kept so that no frame zeroes them; only the first
    /// `over` values of each are read)
    over_l: [[f64; 16]; STRIPS],
    over_r: [[f64; 16]; STRIPS],
    res_l: [f64; 16],
    res_r: [f64; 16],
    asc_led: u32,
    /// The meters: In L, In R, S/C L, S/C R, Out L, Out R (the levels, with clip lights), then the five strips'
    /// attenuations (reverse)
    meters: [Vumeter; 11],
    /// The effective release of each band (ms), as Calf writes it to its outputs
    eff_release: [f32; STRIPS],
    /// The delay the output really has, in host samples (see the module's header)
    latency: u32,
    /// LOW LATENCY: the lookahead capped and no oversampling
    low: bool,
    /// The settings the latency was measured at (the split frequencies, the attack, the oversampling): it is measured
    /// again when one of them moves
    latency_key: [f32; 5],
    /// The ring the latency's measurement delays its impulse in (oversampled samples, allocated at the build)
    path_ring: Vec<f64>,
    /// The frames since the build (the grid of `params_changed`)
    frames: u64,
}

/// The length of the impulse response searched for the latency's peak, in host samples: about 42 ms, which covers the
/// two lookaheads at their longest (10 ms each) and the crossover's peak after them
const PATH_STEPS: usize = 2048;

impl Sound {
    fn new(rate: u32, low: bool) -> Sound {
        // the buffers take the largest oversampling (4), so that no change of it allocates
        let max = rate.saturating_mul(OVER_MAX);
        let strips = array::from_fn(|_| {
            let mut l = LookaheadLimiter::new(max);
            l.use_multi = true;
            l
        });
        let meters = array::from_fn(|i| {
            let mut m = Vumeter::new(1.0, f64::from(rate));
            m.set_reverse(i >= 6);
            m
        });
        let mut s = Sound {
            rate,
            crossover: Crossover::new(rate),
            strips,
            broadband: LookaheadLimiter::new(max),
            resampler: array::from_fn(|_| [Resampler::default(), Resampler::default()]),
            over: 1.0,
            solo: [false; STRIPS],
            no_solo: true,
            weight: [1.0; STRIPS],
            weight_old: [-1.0; STRIPS],
            limit_old: -1.0,
            asc_old: true,
            attack_old: -1.0,
            oversampling_old: -1.0,
            buffer: vec![0.0; lookahead_capacity(max)],
            buffer_size: 0,
            pos: 0,
            sanitize: false,
            over_l: [[0.0; 16]; STRIPS],
            over_r: [[0.0; 16]; STRIPS],
            res_l: [0.0; 16],
            res_r: [0.0; 16],
            asc_led: 0,
            meters,
            eff_release: [1.0; STRIPS],
            latency: 0,
            latency_key: [f32::NAN; 5],
            low,
            path_ring: vec![0.0; lookahead_capacity(max)],
            frames: 0,
        };
        s.set_srates();
        s
    }

    /// `set_srates`: the limiters and the oversamplers at the oversampled rate, the position back at the start
    fn set_srates(&mut self) {
        let rate = self.rate;
        let over = self.over;
        let over_i = over as i32;
        self.broadband.set_sample_rate((rate as f32 * over) as u32);
        for s in &mut self.strips {
            s.set_sample_rate((rate as f32 * over) as u32);
        }
        for pair in &mut self.resampler {
            pair[0].set_params(rate, over_i, 2);
            pair[1].set_params(rate, over_i, 2);
        }
        self.pos = 0;
    }

    /// The latency: the instant of the peak of the path's impulse response (see [`Sound::path_delay`], which includes
    /// the lookaheads). The splits are taken where the settings settle them (the crossover clamps each split against
    /// its neighbours, so they take a few passes to reach their values), on a copy of the crossover
    fn refresh_latency(&mut self, split: [f32; BANDS - 1]) {
        let mut settled = self.crossover;
        let mut prev = [f32::NAN; BANDS - 1];
        for _ in 0..4 {
            let mut now = [0.0f32; BANDS - 1];
            for (b, f) in split.iter().enumerate() {
                now[b] = settled.set_filter(b, *f, false);
            }
            if now == prev {
                break;
            }
            prev = now;
        }
        self.latency = self.path_delay(settled).round() as u32;
    }

    /// The instant of the peak of the impulse response of the whole path, in host samples: the crossover's bands, each
    /// up-sampled as its strip's oversampler does, summed, delayed by the two lookaheads (each is the buffer's
    /// half-length less one frame, in oversampled samples; the delay is exact on the oversampled grid, so the phase of
    /// the output's samples is the original's), and down-sampled once as the original's output is. Run on fresh copies
    /// of the stages (the crossover's states cleared) and on `path_ring`, so nothing of the unit's sound is touched. A
    /// click leaves the unit at this instant. (The centroid of the response would not serve: the low-frequency tail of
    /// the lowest split is far too long for a click's peak.)
    fn path_delay(&mut self, mut xo: Crossover) -> f64 {
        let over = self.over as usize;
        let oi = over as i32;
        // the two delay lines together, in oversampled frames: each is the buffer's half-length less one frame
        let delay = (2 * (self.strips[0].buffer_size() / CH - 1)).max(0) as usize;
        let len = self.path_ring.len();
        self.path_ring.fill(0.0);
        xo.clear_states();
        let mut ups: [Resampler; BANDS] = array::from_fn(|_| {
            let mut r = Resampler::default();
            r.set_params(self.rate, oi, 2);
            r
        });
        let mut down = Resampler::default();
        down.set_params(self.rate, oi, 2);
        let (mut peak_at, mut peak) = (0usize, 0.0f64);
        for n in 0..PATH_STEPS {
            let x = if n == 0 { 1.0f32 } else { 0.0 };
            xo.process([x, x]);
            let mut group = [0.0f64; 16];
            for (b, up) in ups.iter_mut().enumerate() {
                up.upsample(f64::from(xo.out[0][b]));
                let s = up.samples();
                for (g, v) in group.iter_mut().zip(s.iter()).take(over) {
                    *g += *v;
                }
            }
            // the oversampled samples of this host sample go into the ring; the ones `delay` back come out
            let mut out = [0.0f64; 16];
            for (o, g) in group.iter().take(over).enumerate() {
                let idx = n * over + o;
                self.path_ring[idx % len] = *g;
                if idx >= delay {
                    out[o] = self.path_ring[(idx - delay) % len];
                }
            }
            *down.samples() = out;
            let y = down.downsample().abs();
            if y > peak {
                peak = y;
                peak_at = n;
            }
        }
        peak_at as f64
    }

    /// Calf's `params_changed`: the settings reach the crossover, the limiters and the oversampling, and what they
    /// change is reset as the original resets it
    fn params_changed(&mut self, k: &Knobs<KNOBS>, mode: i32) {
        self.solo = array::from_fn(|b| k.get(SOLO + b) > 0.0);
        self.no_solo = !self.solo.iter().any(|s| *s);

        self.crossover.set_mode(mode + 1);
        for (b, index) in FREQ.iter().enumerate() {
            self.crossover.set_filter(b, k.get(*index), false);
        }

        let limit = k.get(LIMIT);
        let attack = if self.low { k.get(ATTACK).min(LOW_LATENCY_LOOKAHEAD_MS) } else { k.get(ATTACK) };
        let asc = k.get(ASC) != 0.0;
        // pow(0.5, (asc_coeff - 0.5) * 2 * -1), in double, as the original computes the ASC level's curve
        let arc = 0.5f64.powf(-((f64::from(k.get(ASC_COEFF)) - 0.5) * 2.0)) as f32;
        let mut rel = 0.0f32;
        for i in 0..STRIPS {
            rel = (f64::from(k.get(RELEASE)) * 0.25f64.powf(f64::from(-k.get(REL_BAND + i)))) as f32;
            // (the key's strip keeps its release as it is)
            if i < BANDS && k.get(MINREL) > 0.5 {
                let split = if i > 0 { k.get(FREQ[i - 1]) } else { 30.0 };
                rel = cmax(2500.0 * (1.0 / split), rel);
            }
            self.weight[i] = 0.25f64.powf(f64::from(-k.get(WEIGHT + i))) as f32;
            self.strips[i].set_params(limit, attack, rel, self.weight[i], asc, arc);
            self.eff_release[i] = rel;
        }
        // the broadband limiter takes the release of the last band, as the original's loop leaves it
        self.broadband.set_params(limit, attack, rel, 1.0, asc, arc);

        let over = if self.low { 1.0 } else { k.get(OVERSAMPLING) };
        if self.over != over {
            self.over = over;
            self.set_srates();
        }

        // the delay line: its length for the attack at the oversampled rate
        if attack != self.attack_old || over != self.oversampling_old {
            let bs = ((self.rate as f32 * (attack / 1000.0)) * CH as f32 * self.over) as i32;
            self.buffer_size = (bs - bs % CH) as usize;
            self.attack_old = attack;
            self.oversampling_old = over;
            self.sanitize = true;
            self.pos = 0;
            for s in &mut self.strips {
                s.reset();
            }
            self.broadband.reset();
        }
        // the latency follows the settings that shape the linear path (the splits, the attack's delay line, the
        // oversampling): measured again when one of them moves, and the host asks again
        let split = [k.get(FREQ[0]), k.get(FREQ[1]), k.get(FREQ[2])];
        let key = [split[0], split[1], split[2], attack, over];
        if key != self.latency_key {
            self.latency_key = key;
            self.refresh_latency(split);
        }
        // (the original compares the four bands' weights, not the key's)
        let weights_moved = (0..BANDS).any(|j| k.get(WEIGHT + j) != self.weight_old[j]);
        if limit != self.limit_old || asc != self.asc_old || weights_moved {
            self.asc_old = asc;
            self.limit_old = limit;
            for j in 0..STRIPS {
                self.weight_old[j] = k.get(WEIGHT + j);
                self.strips[j].reset_asc();
            }
            self.broadband.reset_asc();
        }
    }

    /// One frame: the crossover, the oversampled limiting of the bands, the key and their sum, the clamp and the
    /// output's gain, and the meters (Calf's `process`, its non-bypassed path). `key` is the sidechain input's frame
    /// (silence when nothing is routed)
    #[inline]
    fn sample(&mut self, k: &Knobs<KNOBS>, input: [f32; 2], key: [f32; 2]) -> [f32; 2] {
        let level_in = k.get(LEVEL_IN);
        let level_out = k.get(LEVEL_OUT);
        let level_sc = k.get(LEVEL_SC);
        let limit = k.get(LIMIT);
        let auto_level = k.get(AUTO_LEVEL) != 0.0;
        let over = self.over as usize;
        let limit64 = f64::from(limit);

        let (mut in_l, mut in_r, mut sc_l, mut sc_r) =
            if self.sanitize { (0.0, 0.0, 0.0, 0.0) } else { (input[0], input[1], key[0], key[1]) };
        in_r *= level_in;
        in_l *= level_in;
        sc_r *= level_sc;
        sc_l *= level_sc;

        self.crossover.process([in_l, in_r]);
        let over_l = &mut self.over_l;
        let over_r = &mut self.over_r;
        for i in 0..STRIPS {
            let (l, r) = if i < BANDS {
                (f64::from(self.crossover.out[0][i]), f64::from(self.crossover.out[1][i]))
            } else {
                (f64::from(sc_l), f64::from(sc_r))
            };
            self.resampler[i][0].upsample(l);
            let s = self.resampler[i][0].samples();
            over_l[i][..over].copy_from_slice(&s[..over]);
            self.resampler[i][1].upsample(r);
            let s = self.resampler[i][1].samples();
            over_r[i][..over].copy_from_slice(&s[..over]);
        }

        let mut asc_active = false;
        let res_l = &mut self.res_l;
        let res_r = &mut self.res_r;
        res_l[..over].fill(0.0);
        res_r[..over].fill(0.0);
        for o in 0..over {
            // the multiband coefficient: the limit over the weighted strips (each clipped to the limit), at most 1
            let mut tmp_l = 0.0f32;
            let mut tmp_r = 0.0f32;
            for i in 0..STRIPS {
                let p = over_l[i][o];
                let v = if p.abs() > limit64 { limit64 * (p.abs() / p) } else { p };
                tmp_l = (f64::from(tmp_l) + v * f64::from(self.weight[i])) as f32;
                let q = over_r[i][o];
                let w = if q.abs() > limit64 { limit64 * (q.abs() / q) } else { q };
                tmp_r = (f64::from(tmp_r) + w * f64::from(self.weight[i])) as f32;
            }
            self.buffer[self.pos] = cmin(limit / cmax(tmp_l.abs(), tmp_r.abs()), 1.0);
            self.pos = (self.pos + CH as usize) % self.buffer_size;
            if self.pos == 0 {
                self.sanitize = false;
            }

            // each strip through its limiter (all of them run; the soloed ones, or all when none is, are summed)
            for i in 0..STRIPS {
                let mut tl = over_l[i][o] as f32;
                let mut tr = over_r[i][o] as f32;
                self.strips[i].process(&mut tl, &mut tr, &self.buffer);
                if self.solo[i] || self.no_solo {
                    res_l[o] += f64::from(tl);
                    res_r[o] += f64::from(tr);
                    asc_active = asc_active || self.strips[i].get_asc();
                }
            }

            // the sum through the broadband limiter
            let mut tl = res_l[o] as f32;
            let mut tr = res_r[o] as f32;
            self.broadband.process(&mut tl, &mut tr, &[]);
            res_l[o] = f64::from(tl);
            res_r[o] = f64::from(tr);
            asc_active = asc_active || self.broadband.get_asc();
        }

        // the downsampling (the first strip's oversampler takes each side's group, as the original's does)
        let down = &mut self.resampler[0][0];
        down.samples()[..over].copy_from_slice(&res_l[..over]);
        let mut out_l = down.downsample() as f32;
        let down = &mut self.resampler[0][1];
        down.samples()[..over].copy_from_slice(&res_r[..over]);
        let mut out_r = down.downsample() as f32;

        // nothing is above the limit (the original's guard)
        out_l = cmin(cmax(out_l, -limit), limit);
        out_r = cmin(cmax(out_r, -limit), limit);

        if asc_active {
            self.asc_led = self.rate >> 3;
        }
        if auto_level {
            out_l /= limit;
            out_r /= limit;
        }
        out_l *= level_out;
        out_r *= level_out;

        let batt = self.broadband.get_attenuation();
        let mut values = [0.0f32; 11];
        values[..6].copy_from_slice(&[in_l, in_r, sc_l, sc_r, out_l, out_r]);
        for i in 0..STRIPS {
            values[6 + i] = self.strips[i].get_attenuation() * batt;
        }
        for (m, v) in self.meters.iter_mut().zip(values) {
            m.process(v);
        }
        [out_l, out_r]
    }

    /// The buffers cleared, for a reset of the sound (the panic command); what the settings made stays
    fn clear(&mut self) {
        self.crossover.clear_states();
        for s in &mut self.strips {
            s.clear();
        }
        self.broadband.clear();
        for pair in &mut self.resampler {
            pair[0].clear_state();
            pair[1].clear_state();
        }
        self.buffer.fill(0.0);
        self.pos = 0;
        self.sanitize = true;
        self.asc_led = 0;
        for (i, m) in self.meters.iter_mut().enumerate() {
            m.set_reverse(i >= 6);
        }
    }
}

/// The unit: its settings (Calf's knobs), the Filter Mode (read at the build) and the sound
struct SidechainLimiter {
    knobs: Knobs<KNOBS>,
    mode: i32,
    sound: Sound,
}

fn lit(m: &Vumeter) -> f32 {
    if m.clip > 0.0 { 1.0 } else { 0.0 }
}

impl Effect for SidechainLimiter {
    const SIDECHAIN: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let n = frames.len() as u32;
        self.sound.asc_led -= self.sound.asc_led.min(n);
        for (i, frame) in frames.iter_mut().enumerate() {
            if self.sound.frames.is_multiple_of(RUN) {
                self.sound.params_changed(&self.knobs, self.mode);
            }
            self.sound.frames += 1;
            *frame = self.sound.sample(&self.knobs, *frame, key.map_or([0.0; 2], |k| k[i]));
        }
        for m in &mut self.sound.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.sound.clear();
    }

    fn latency(&self) -> u32 {
        self.sound.latency
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.sound.rate != self.sound.rate || old.sound.low != self.sound.low {
            return false;
        }
        std::mem::swap(&mut self.sound, &mut old.sound);
        true
    }

    /// The live frame (Calf's outputs in their order): the levels (In L, In R, Out L, Out R), the clip lights in the
    /// same order, the key's levels (S/C L, S/C R), the five attenuations, the five effective releases, the ASC light
    fn display(&mut self, frame: &mut [u8]) {
        let s = &self.sound;
        let m = &s.meters;
        let mut v = [0.0f32; 21];
        // the meters are In L, In R, S/C L, S/C R, Out L, Out R
        let level_of = [0, 1, 4, 5];
        for (i, at) in level_of.iter().enumerate() {
            v[i] = m[*at].level;
            v[4 + i] = lit(&m[*at]);
        }
        v[8] = m[2].level;
        v[9] = m[3].level;
        for i in 0..STRIPS {
            v[10 + i] = m[6 + i].level;
            v[15 + i] = s.eff_release[i];
        }
        v[20] = s.asc_led as f32;
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let mode = StateView::new(state).choice("mode", mode_from_key)?;
    let low = low_latency::read(state)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || {
        // the settings reach the module at the build, as Calf's activation does, so that the latency it reports is the
        // one of its settings
        let mut sound = Sound::new(rate, low);
        sound.params_changed(&knobs, i32::from(mode));
        Ok(SidechainLimiter { knobs, mode: i32::from(mode), sound })
    })
}
