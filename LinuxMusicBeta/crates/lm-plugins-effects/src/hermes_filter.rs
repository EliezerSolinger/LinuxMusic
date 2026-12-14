//! Hermes Filter: a small modular path of its own, the swh `hermes_filter_1200` of the legacy program (Steve Harris,
//! GPL), ported to Rust and proven sample by sample against the compiled original (tests/hermes_filter.rs). It was a
//! mode of the Modulated Filter Lab; it is a unit of its own now.
//!
//! Signal path, per side (a mono channel is the same copy on both sides): two band-limited LFOs (sine, triangle, saw,
//! square, sample and hold) and two band-limited oscillators (sine, triangle, saw, square, noise) with their levels;
//! three ring and amplitude modulators (depth 0 doubles the carrier, 1 is amplitude, 2 is ring) with their levels; the
//! input gain; a soft clipper; a three-band split at two crossover frequencies (a high-pass and a low-pass state-variable
//! filter; the middle band is what is left); a waveshaper per band (drive); three state-variable filters, one per band
//! (none, low-pass, high-pass, band-pass, notch, all-pass), with a cutoff and resonance moved by the LFOs; three 2 s
//! delays with feedback and a wet level; a gain per band; and the soft clipper again on the sum.
//!
//! The arithmetic is the original's, in single precision, the band-limited tables built as its `blo` builds them, the
//! noise from the platform's `rand()` (Park-Miller, seed 1: the port draws from its own generator, one per side).
//!
//! Departures from the original (each one stated where it is made):
//! - FILTER TYPES: the original never activates its three filters (its `filt_t` is zero at every block). The unit
//!   activates them as their field says. With the types at none the A/B holds; with a type on, the port's own test
//!   checks that the filter changes the sound (the original has no filtered sound to compare with).
//! - DRIVE: the original's band distortion uses the first band's drive for all three bands. The unit uses each band's
//!   own drive. The A/B cases have the drives equal.
//! - LFO 2 NOISE: the original advances the second LFO's sample-and-hold phase with the first LFO's frequency; the unit
//!   uses the second's.
//! - The filters' LFO levels act on the LFOs; the LFOs are heard only through the filters' cutoffs (as in the original).
//! - GLIDES (the coordinator's rule for the LADSPA ports): every continuous knob ramps over the piece in which it changed
//!   (levels, gains, drives, depths, feedbacks, the delays' wet levels, the filters' resonance, Q and LFO levels). The
//!   oscillators' and LFOs' frequencies, the crossover and the filters' cutoffs are set up every 16 samples from the
//!   ramp at that sample. A delay that moves is read between two samples (at least one sample, at most its line: the
//!   original reads a time under a sample as the whole line, two seconds, which a glide would jump to); a delay that
//!   holds is read at whole samples, as the original does, which is what the A/B proves.
//! - A non-finite input sample is taken as silence (left in, it would stay in the delay lines and the filters).
//! - A delay's write is flushed to zero below the single-precision normal range, as the filters' memories are.
//! - Adopting a processor of another sample rate is refused (the delay lines are the length of the rate).
//!
//! Defaults: the original's defaults are a distortion with no sound of its own (drives at 0, the crossover at 1.5 and
//! 7.7 kHz, bands at 0 dB, the filters off), and its outputs at those defaults are near silence on a sine: the unit's
//! defaults are musical (a 400 Hz to 3 kHz split, a low-pass of 1.2 kHz on the top band, a quarter-second echo on the
//! top band, the drives at 0.3). The A/B sets every port explicitly, so its references do not depend on them.
//!
//! Latency: none. The LFOs run at the sample rate; the delays and the crossover are in samples, at the rate.
//!
//! State, version 1: parameters `lfo1Freq`, `lfo2Freq` (0 to 1000 Hz, 2 and 0.5), `osc1Freq`, `osc2Freq` (0 to 4000 Hz,
//! 110 and 55), `osc1Gain`, `osc2Gain`, `rm1Gain`, `rm2Gain`, `rm3Gain` (-70 to 20 dB, -70), `rm1Depth`, `rm2Depth`,
//! `rm3Depth` (0 to 2, 0), `inGain` (-70 to 20 dB, 0), `xoverLow` (50 to 6000 Hz, 400), `xoverHigh` (1000 to 10000
//! Hz, 3000), `drive1`..`drive3` (0 to 3, 0.3), `band1Gain`..`band3Gain` (-70 to 20 dB, 0); for each filter n = 1..3:
//! `filtNFreq` (0 to 8000 Hz, 1200 for filter 1, 440 for the others), `filtNQ` (0 to 1, 0.5 for filter 1, 0), `filtNRes`
//! (0 to 1, 0.2 for filter 1, 0), `filtNLfo1`, `filtNLfo2` (-500 to 500 Hz, 0); for each delay n = 1..3: `delayNLength`
//! (0 to 2 s, 0.25 for delay 1, 0), `delayNFeedback` (0 to 1, 0.35 for delay 1, 0), `delayNWet` (0 to 1, 0.3 for delay 1,
//! 0). Fields: `lfo1Wave`, `lfo2Wave` (`sine`, `triangle`, `saw`, `square`, `sample_hold`; `sine`), `osc1Wave`, `osc2Wave`
//! (`sine`, `triangle`, `saw`, `square`, `noise`; `sine`), `filtNType` (`none`, `lowpass`, `highpass`, `bandpass`,
//! `notch`, `allpass`; `lowpass` for filter 1, `none` for the others).
//!
//! The window has no live frame: the original publishes none.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, Velocity};
use lm_dsp::small_effects::Ramp;
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "hermesfilter";

// The parameters, in the schema's order
const LFO_FREQ: [usize; 2] = [0, 1];
const OSC_FREQ: [usize; 2] = [2, 3];
const OSC_GAIN: [usize; 2] = [4, 5];
const RM_GAIN: [usize; 3] = [9, 10, 11];
const RM_DEPTH: [usize; 3] = [6, 7, 8];
const IN_GAIN: usize = 12;
const XOVER_LOW: usize = 13;
const XOVER_HIGH: usize = 14;
const DRIVE: [usize; 3] = [15, 16, 17];
const BAND_GAIN: [usize; 3] = [18, 19, 20];
/// Filter `n` (0 to 2): its frequency, Q, resonance and the two LFO levels
const FILT_FREQ: [usize; 3] = [21, 26, 31];
const FILT_Q: [usize; 3] = [22, 27, 32];
const FILT_RES: [usize; 3] = [23, 28, 33];
const FILT_LFO: [[usize; 2]; 3] = [[24, 25], [29, 30], [34, 35]];
/// Delay `n`: its length (s), feedback and wet level
const DELAY_LEN: [usize; 3] = [36, 39, 42];
const DELAY_FB: [usize; 3] = [37, 40, 43];
const DELAY_WET: [usize; 3] = [38, 41, 44];

const KEYS: [&str; 45] = [
    "lfo1Freq",
    "lfo2Freq",
    "osc1Freq",
    "osc2Freq",
    "osc1Gain",
    "osc2Gain",
    "rm1Depth",
    "rm2Depth",
    "rm3Depth",
    "rm1Gain",
    "rm2Gain",
    "rm3Gain",
    "inGain",
    "xoverLow",
    "xoverHigh",
    "drive1",
    "drive2",
    "drive3",
    "band1Gain",
    "band2Gain",
    "band3Gain",
    "filt1Freq",
    "filt1Q",
    "filt1Res",
    "filt1Lfo1",
    "filt1Lfo2",
    "filt2Freq",
    "filt2Q",
    "filt2Res",
    "filt2Lfo1",
    "filt2Lfo2",
    "filt3Freq",
    "filt3Q",
    "filt3Res",
    "filt3Lfo1",
    "filt3Lfo2",
    "delay1Length",
    "delay1Feedback",
    "delay1Wet",
    "delay2Length",
    "delay2Feedback",
    "delay2Wet",
    "delay3Length",
    "delay3Feedback",
    "delay3Wet",
];

const LFO_WAVE_KEYS: [&str; 5] = ["sine", "triangle", "saw", "square", "sample_hold"];
const OSC_WAVE_KEYS: [&str; 5] = ["sine", "triangle", "saw", "square", "noise"];
const FILTER_KEYS: [&str; 6] = ["none", "lowpass", "highpass", "bandpass", "notch", "allpass"];

fn key_index(keys: &[&str], key: &str) -> Option<u8> {
    keys.iter().position(|k| *k == key).map(|i| i as u8)
}

/// The choice fields: the original's numbers (the wave numbers, the filter types)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    lfo_wave: [u8; 2],
    osc_wave: [u8; 2],
    filt_type: [u8; 3],
}

/// The Park-Miller generator (seed 1): the reference platform's `rand()`
#[derive(Clone, Copy, Debug)]
struct Park(u64);

impl Park {
    fn new() -> Self {
        Park(1)
    }

    /// The next `rand()` value, 1 to 2147483646
    fn next(&mut self) -> u32 {
        self.0 = self.0 * 16807 % 2_147_483_647;
        self.0 as u32
    }

    /// The original's noise: `rand() * (0.5 / RAND_MAX) - 1`, -1 to 0
    fn noise(&mut self) -> f32 {
        self.next() as f32 * (0.5f32 / 2_147_483_647f32) - 1.0
    }
}

/// The flush of the swh helpers: an exponent under 2^-111 is zero
#[inline]
fn flush(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// Rounds half to even, as `lrintf` does
#[inline]
fn round_even(x: f32) -> i32 {
    x.round_ties_even() as i32
}

/// The band-limited tables of the swh `blo`: 1024 samples and four guard samples per table, 64 harmonics for each of
/// four waves (sine, triangle, square, saw), the tables of the harmonics built as the original builds them
struct BloTables {
    data: Vec<f32>,
    /// `[wave][harmonic]`: the table's offset in `data`
    h: [[usize; 64]; 4],
}

const BLO_SINE: usize = 0;
const BLO_TRI: usize = 1;
const BLO_SQUARE: usize = 2;
const BLO_SAW: usize = 3;
const BLO_NOISE: usize = 23;
const BLO_TABLE: usize = 1024;
const BLO_WR: usize = 4;

/// The original's `BLO_SIN_GEN`: a sine of a single-precision phase, in double
fn blo_sin_gen(phase: f32) -> f64 {
    let arg = phase * 2.0f32 * std::f32::consts::PI / BLO_TABLE as f32;
    f64::from(arg).sin()
}

impl BloTables {
    fn new() -> Self {
        let stride = BLO_TABLE + BLO_WR;
        let mut data: Vec<f32> = Vec::new();
        let alloc = |data: &mut Vec<f32>| -> usize {
            let at = data.len();
            data.resize(at + stride, 0.0);
            at
        };
        let mut h = [[0usize; 64]; 4];
        // the zero table (harmonic 0 of every wave) and the sine (harmonic 1 of every wave)
        let zero = alloc(&mut data);
        let sine = alloc(&mut data);
        for i in 0..stride {
            data[sine + i] = blo_sin_gen(i as f32) as f32;
        }
        for w in 0..4 {
            h[w][0] = zero;
            h[w][1] = sine;
        }
        for harm in 2..64 {
            h[BLO_SINE][harm] = sine;
        }
        // triangle: odd harmonics add sin(hp) / h^2 with alternating sign; even harmonics add nothing
        let mut prev = sine;
        for harm in 2..64 {
            if harm % 2 == 0 {
                h[BLO_TRI][harm] = prev;
            } else {
                let sign: f32 = if harm % 4 == 3 { -1.0 } else { 1.0 };
                let t = alloc(&mut data);
                for i in 0..stride {
                    let s =
                        blo_sin_gen(i as f32 * harm as f32) * f64::from(sign) / f64::from(harm as f32 * harm as f32);
                    data[t + i] = (f64::from(data[prev + i]) + s) as f32;
                }
                h[BLO_TRI][harm] = t;
                prev = t;
            }
        }
        // square: odd harmonics add sin(hp) / h
        let mut prev = sine;
        for harm in 2..64 {
            if harm % 2 == 0 {
                h[BLO_SQUARE][harm] = prev;
            } else {
                let t = alloc(&mut data);
                for i in 0..stride {
                    let s = blo_sin_gen(i as f32 * harm as f32) / harm as f32 as f64;
                    data[t + i] = (f64::from(data[prev + i]) + s) as f32;
                }
                h[BLO_SQUARE][harm] = t;
                prev = t;
            }
        }
        // saw: every harmonic adds sin(hp) / h
        let mut prev = sine;
        for harm in 2..64 {
            let t = alloc(&mut data);
            for i in 0..stride {
                let s = blo_sin_gen(i as f32 * harm as f32) / harm as f32 as f64;
                data[t + i] = (f64::from(data[prev + i]) + s) as f32;
            }
            h[BLO_SAW][harm] = t;
            prev = t;
        }
        // normalise every table but the zero one to a peak of 1 over its table
        let mut t = zero + stride;
        while t < data.len() {
            let mut max = 0.0f32;
            for i in 0..BLO_TABLE {
                if data[t + i].abs() > max {
                    max = data[t + i].abs();
                }
            }
            let inv = 1.0f32 / max;
            for i in 0..stride {
                data[t + i] *= inv;
            }
            t += stride;
        }
        Self { data, h }
    }
}

/// A band-limited oscillator of the swh `blo_h_osc` (the fixed-point phase with the table's index in its high half)
#[derive(Clone, Copy, Debug)]
struct Blo {
    wave: usize,
    ph: i32,
    om: i32,
    ph_coef: f32,
    ph_mask: i32,
    nyquist: f32,
    table: usize,
    table_b: usize,
    xfade: f32,
}

impl Blo {
    fn new(rate: f32) -> Self {
        Self {
            wave: BLO_SINE,
            ph: 0,
            om: 0,
            ph_coef: (BLO_TABLE as f32 * 65536.0f32) / rate,
            ph_mask: BLO_TABLE as i32 * 65536 - 1,
            nyquist: rate * 0.49f32,
            table: 0,
            table_b: 0,
            xfade: 0.0,
        }
    }

    /// The original's `blo_hd_set_freq`: the phase step and the two tables that bracket the frequency
    fn set_freq(&mut self, t: &BloTables, f: f32) {
        let ff = f.abs() + 0.00001f32;
        self.om = round_even(f * self.ph_coef);
        if self.wave == BLO_NOISE {
            return;
        }
        let mut tab = round_even(self.nyquist / ff - 0.5f32).abs();
        if tab >= 64 {
            tab = 63;
        } else if tab < 0 {
            tab = 0;
        }
        self.table = t.h[self.wave][tab as usize];
        self.xfade = self.nyquist / ff - tab as f32;
        if self.xfade > 1.0 {
            self.xfade = 1.0;
        }
        tab -= 1;
        if tab < 0 {
            tab = 0;
        }
        self.table_b = t.h[self.wave][tab as usize];
    }

    /// The original's `blo_hd_run_lin`: the index and fraction before the phase step; the two tables crossfaded
    fn run_lin(&mut self, data: &[f32]) -> f32 {
        let frac = (self.ph & 0xffff) as f32 * 0.00001525878f32;
        let idx = (self.ph >> 16) as usize;
        self.ph = self.ph.wrapping_add(self.om) & self.ph_mask;
        let lin = |f: f32, a: f32, b: f32| a + f * (b - a);
        let (tb, t) = (self.table_b + idx, self.table + idx);
        let low = lin(frac, data[tb], data[tb + 1]);
        let high = lin(frac, data[t], data[t + 1]);
        lin(self.xfade, low, high)
    }
}

/// The soft clip of the swh Hermes: linear under 0.8, then a curve up to 1
#[inline]
fn soft_clip(x: f32) -> f32 {
    const CLIP: f32 = 0.8;
    const MAX_AMP: f32 = 1.0;
    const CLIP_A: f32 = (MAX_AMP - CLIP) * (MAX_AMP - CLIP);
    const CLIP_B: f32 = MAX_AMP - 2.0 * CLIP;
    if x < CLIP && x > -CLIP {
        x
    } else if x > 0.0 {
        MAX_AMP - (CLIP_A / (CLIP_B + x))
    } else {
        -(MAX_AMP - (CLIP_A / (CLIP_B - x)))
    }
}

/// The swh `DB_CO`: a gain from dB, zero under -90
#[inline]
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10f32.powf(g * 0.05) } else { 0.0 }
}

/// The swh `f_clamp`, the same arithmetic
#[inline]
fn f_clamp(x: f32, a: f32, b: f32) -> f32 {
    let x1 = (x - a).abs();
    let x2 = (x - b).abs();
    let mut x = x1 + a + b;
    x -= x2;
    x * 0.5
}

/// The swh `RINGMOD`: `c * (d/2 * m + (2 - d))`: depth 0 doubles the carrier, 1 is amplitude, 2 is ring
#[inline]
fn ringmod(c: f32, m: f32, d: f32) -> f32 {
    c * ((d * 0.5f32) * m + (2.0f32 - d))
}

/// The swh state-variable filter of the Hermes (three passes of the double-sampled loop): `op` is the output
#[derive(Clone, Copy, Debug, Default)]
struct Svh {
    f: f32,
    q: f32,
    qnrm: f32,
    h: f32,
    b: f32,
    l: f32,
    p: f32,
    n: f32,
    /// 0 low, 1 high, 2 band, 3 notch, 4 peaking
    op: u8,
}

impl Svh {
    /// The original's `setup_svf`: the cutoff with `sinf`, the Q with `cosf`, the output by the type
    fn setup(&mut self, fs: f32, fc: f32, q: f32, t: u8) {
        let arg = (std::f64::consts::PI * f64::from(fc) / f64::from(fs * 3.0f32)) as f32;
        self.f = 2.0f32 * arg.sin();
        self.q = 2.0f32 * ((f64::from(q.powf(0.1f32)) * std::f64::consts::PI * 0.5) as f32).cos();
        self.qnrm = (self.q * 0.5f32 + 0.01f32).sqrt();
        self.op = match t {
            1 => 0,
            2 => 1,
            3 => 2,
            4 => 3,
            _ => 4,
        };
    }

    /// The original's `setup_f_svf`: the cutoff alone, with the double `sin`
    fn setup_f(&mut self, fs: f32, fc: f32) {
        self.f = (2.0f64 * (std::f64::consts::PI * f64::from(fc) / f64::from(fs * 3.0f32)).sin()) as f32;
    }

    fn out(&self) -> f32 {
        match self.op {
            0 => self.l,
            1 => self.h,
            2 => self.b,
            3 => self.n,
            _ => self.p,
        }
    }

    /// The original's `run_svf`
    fn run(&mut self, input: f32) -> f32 {
        let mut x = self.qnrm * input;
        let mut out = 0.0;
        for _ in 0..3 {
            x = flush(x);
            self.l = flush(self.l);
            self.b = self.b - self.b * self.b * self.b * 0.001;
            self.h = x - self.l - self.q * self.b;
            self.b = self.b + self.f * self.h;
            self.l = self.l + self.f * self.b;
            self.n = self.l + self.h;
            self.p = self.l - self.h;
            out = self.out();
            x = out;
        }
        out
    }

    fn reset(&mut self) {
        self.h = 0.0;
        self.b = 0.0;
        self.l = 0.0;
        self.n = 0.0;
        self.p = 0.0;
    }
}

const DELAYS: usize = 3;

/// The values of one frame: each knob at it (a knob that holds is its value at every frame)
#[derive(Clone, Copy, Debug)]
struct Live {
    osc_gain: [f32; 2],
    in_gain: f32,
    rm_gain: [f32; 3],
    rm_depth: [f32; 3],
    band: [f32; 3],
    drive: [f32; 3],
    wet: [f32; 3],
    fb: [f32; 3],
    /// each delay's length in samples
    delay: [f32; 3],
    res: [f32; 3],
    filt_lfo: [[f32; 2]; 3],
    filt_freq: [f32; 3],
    filt_q: [f32; 3],
    /// the crossover's upper and lower frequencies
    xover: [f32; 2],
    osc_freq: [f32; 2],
    lfo_freq: [f32; 2],
}

/// The knobs of a piece as ramps, each endpoint mapped to the value the path reads (the gains to linear)
#[derive(Clone, Copy, Debug)]
struct Ramps {
    osc_gain: [Ramp; 2],
    in_gain: Ramp,
    rm_gain: [Ramp; 3],
    rm_depth: [Ramp; 3],
    band: [Ramp; 3],
    drive: [Ramp; 3],
    wet: [Ramp; 3],
    fb: [Ramp; 3],
    /// the delays in samples (see `Ramps::at`)
    delay: [Ramp; 3],
    res: [Ramp; 3],
    filt_lfo: [[Ramp; 2]; 3],
    filt_freq: [Ramp; 3],
    filt_q: [Ramp; 3],
    xover: [Ramp; 2],
    osc_freq: [Ramp; 2],
    lfo_freq: [Ramp; 2],
    /// the length of a delay line
    len: usize,
}

/// A knob's ramp with each endpoint mapped through `f`
fn mapped(r: Ramp, f: impl Fn(f32) -> f32) -> Ramp {
    Ramp { from: f(r.from), to: f(r.to) }
}

/// A delay's length in samples when it holds: the whole samples of its time, as the original reads them. A time under a
/// sample, or a negative one, is zero, which the original reads as the whole line (two seconds)
fn held_delay(samples: f32, len: usize) -> f32 {
    let off = samples as i64;
    let off = if off > len as i64 || off < 0 { 0 } else { off };
    if off == 0 { len as f32 } else { off as f32 }
}

impl Ramps {
    fn of(k: &Knobs<45>, rate: u32) -> Self {
        let sr = rate as f32;
        let lin = |i: usize| mapped(k.ramp(i), db_co);
        let raw = |i: usize| k.ramp(i);
        Self {
            osc_gain: OSC_GAIN.map(lin),
            in_gain: lin(IN_GAIN),
            rm_gain: RM_GAIN.map(lin),
            rm_depth: RM_DEPTH.map(raw),
            band: BAND_GAIN.map(lin),
            drive: DRIVE.map(raw),
            wet: DELAY_WET.map(raw),
            fb: DELAY_FB.map(raw),
            delay: DELAY_LEN.map(|i| mapped(k.ramp(i), |s| s * sr)),
            res: FILT_RES.map(raw),
            filt_lfo: FILT_LFO.map(|p| p.map(raw)),
            filt_freq: FILT_FREQ.map(raw),
            filt_q: FILT_Q.map(raw),
            xover: [XOVER_HIGH, XOVER_LOW].map(raw),
            osc_freq: OSC_FREQ.map(raw),
            lfo_freq: LFO_FREQ.map(raw),
            len: 2 * rate as usize,
        }
    }

    /// The values at frame `f` of a piece of `n` frames. A moving delay glides between samples (at least one, at most
    /// the line); a held one is the original's whole-sample reading
    fn at(&self, f: usize, n: usize) -> Live {
        let at = |r: &Ramp| r.at(f, n);
        let len = self.len as f32;
        Live {
            osc_gain: self.osc_gain.map(|r| at(&r)),
            in_gain: at(&self.in_gain),
            rm_gain: self.rm_gain.map(|r| at(&r)),
            rm_depth: self.rm_depth.map(|r| at(&r)),
            band: self.band.map(|r| at(&r)),
            drive: self.drive.map(|r| at(&r)),
            wet: self.wet.map(|r| at(&r)),
            fb: self.fb.map(|r| at(&r)),
            delay: self.delay.map(|r| if r.from == r.to { held_delay(r.to, self.len) } else { at(&r).clamp(1.0, len) }),
            res: self.res.map(|r| at(&r)),
            filt_lfo: self.filt_lfo.map(|p| p.map(|r| at(&r))),
            filt_freq: self.filt_freq.map(|r| at(&r)),
            filt_q: self.filt_q.map(|r| at(&r)),
            xover: self.xover.map(|r| at(&r)),
            osc_freq: self.osc_freq.map(|r| at(&r)),
            lfo_freq: self.lfo_freq.map(|r| at(&r)),
        }
    }
}

/// The Hermes Filter's path of one side: the modular path of the original, per sample. Its delay lines hold the value
/// written at each sample; a delay of `d` samples reads the value written `d` samples ago (the original's read-then-write
/// at a line of its length, for a time of zero)
struct Hermes {
    rate: f32,
    rate_i: i64,
    /// the length of a delay line
    len: usize,
    count: i64,
    lfo: [f32; 2],
    lfo_phase: [f32; 2],
    lfo_freq: [f32; 2],
    osc: [Blo; 2],
    lfo_osc: [Blo; 2],
    rng: Park,
    delay: [Vec<f32>; DELAYS],
    pos: [usize; DELAYS],
    filt: [Svh; DELAYS],
    /// each filter's type as the field gives it (0 is none)
    filt_kind: [u8; DELAYS],
    /// the crossover: `[0]` the high-pass above the upper frequency, `[1]` the low-pass below the lower one
    xover: [Svh; 2],
}

/// The original's wave number of a field: the index in the field's keys to the table's wave (saw and square swap)
fn blo_wave(index: u8) -> usize {
    match index {
        0 => BLO_SINE,
        1 => BLO_TRI,
        2 => BLO_SAW,
        3 => BLO_SQUARE,
        _ => BLO_NOISE,
    }
}

impl Hermes {
    fn new(rate: u32, fields: &Fields) -> Self {
        let rate_f = rate as f32;
        let len = 2 * rate as usize;
        // the crossover as the original's activate sets it: a high-pass at 1 kHz, a low-pass at 100 Hz (Q 0)
        let mut xover = [Svh::default(); 2];
        xover[0].setup(rate_f, 1000.0, 0.0, 2);
        xover[1].setup(rate_f, 100.0, 0.0, 1);
        let mut osc = [Blo::new(rate_f); 2];
        let mut lfo_osc = [Blo::new(rate_f); 2];
        for n in 0..2 {
            osc[n].wave = blo_wave(fields.osc_wave[n]);
            lfo_osc[n].wave = blo_wave(fields.lfo_wave[n]);
        }
        Self {
            rate: rate_f,
            rate_i: i64::from(rate),
            len,
            count: 0,
            lfo: [0.0; 2],
            lfo_phase: [0.0; 2],
            lfo_freq: [0.0; 2],
            osc,
            lfo_osc,
            rng: Park::new(),
            delay: [vec![0.0; len], vec![0.0; len], vec![0.0; len]],
            pos: [0; DELAYS],
            filt: [Svh::default(); DELAYS],
            filt_kind: fields.filt_type,
            xover,
        }
    }

    /// The set-up that follows the knobs, every 16 samples (the original's set-up per call, and its filter cutoffs
    /// per 16 samples): the oscillators and LFOs' frequencies and the crossover's cutoffs
    fn retune(&mut self, v: &Live, t: &BloTables) {
        let ufreq = f_clamp(v.xover[0], 200.0, (self.rate_i / 6) as f32);
        let lfreq = f_clamp(v.xover[1], 0.0, ufreq);
        self.xover[0].setup_f(self.rate, ufreq);
        self.xover[1].setup_f(self.rate, lfreq);
        for n in 0..2 {
            self.osc[n].set_freq(t, v.osc_freq[n]);
            self.lfo_freq[n] = v.lfo_freq[n];
            self.lfo_osc[n].set_freq(t, self.lfo_freq[n] * 16.0);
        }
    }

    fn sample(&mut self, input: f32, v: &Live, t: &BloTables) -> f32 {
        self.count += 1;
        let tick = (self.count & 15) == 1;
        if tick {
            self.retune(v, t);
        }
        let data = &t.data;
        let osc1 = if self.osc[0].wave == BLO_NOISE { self.rng.noise() } else { self.osc[0].run_lin(data) };
        let osc2 = if self.osc[1].wave == BLO_NOISE { self.rng.noise() } else { self.osc[1].run_lin(data) };
        if tick {
            let sr_f = self.rate;
            if self.lfo_osc[0].wave == BLO_NOISE {
                self.lfo_phase[0] += self.lfo_freq[0];
                if self.lfo_phase[0] >= sr_f {
                    self.lfo_phase[0] -= sr_f;
                    self.lfo[0] = self.rng.noise();
                }
            } else {
                self.lfo[0] = self.lfo_osc[0].run_lin(data);
            }
            if self.lfo_osc[1].wave == BLO_NOISE {
                self.lfo_phase[1] += self.lfo_freq[1];
                if self.lfo_phase[1] >= sr_f {
                    self.lfo_phase[1] -= sr_f;
                    self.lfo[1] = self.rng.noise();
                }
            } else {
                self.lfo[1] = self.lfo_osc[1].run_lin(data);
            }
        }
        let inp = input;
        let rm1 = ringmod(osc2, osc1, v.rm_depth[0]);
        let rm2 = ringmod(inp, osc2, v.rm_depth[1]);
        let rm3 = ringmod(osc1, inp, v.rm_depth[2]);
        let mixer1 = osc1 * v.osc_gain[0]
            + osc2 * v.osc_gain[1]
            + inp * v.in_gain
            + rm1 * v.rm_gain[0]
            + rm2 * v.rm_gain[1]
            + rm3 * v.rm_gain[2];
        let mixer1 = soft_clip(mixer1);
        let mut xo = [0.0f32; 3];
        xo[0] = self.xover[0].run(mixer1);
        xo[2] = self.xover[1].run(mixer1);
        // The middle band is what is left
        xo[1] = mixer1 - xo[0] - xo[2];

        let len = self.len;
        let mut mixer2 = 0.0f32;
        for i in 0..DELAYS {
            let x = xo[i];
            let ax = x.abs();
            let d = v.drive[i];
            let dist = x * (ax + d) / (x * x + (d - 1.0) * ax + 1.0);
            let filt = if self.filt_kind[i] == 0 {
                dist
            } else {
                if tick {
                    let lfo_level = v.filt_lfo[i][0] * self.lfo[0] + v.filt_lfo[i][1] * self.lfo[1];
                    self.filt[i].setup(self.rate, v.filt_freq[i], v.filt_q[i], self.filt_kind[i]);
                    self.filt[i].setup_f(self.rate, v.filt_freq[i] + lfo_level);
                }
                let fb = v.res[i] * self.filt[i].b;
                self.filt[i].run(dist + fb)
            };
            // the delay: the value written `d` samples ago, between two samples when the length moves (`frac`)
            let p = self.pos[i];
            let whole = v.delay[i] as usize;
            let frac = v.delay[i] - whole as f32;
            let a = self.delay[i][(p + 2 * len - whole) % len];
            let b = self.delay[i][(p + 2 * len - whole - 1) % len];
            let read = a + frac * (b - a);
            let dela = read * v.wet[i] + filt;
            self.delay[i][p] = flush(filt + dela * v.fb[i]);
            self.pos[i] = (p + 1) % len;
            mixer2 += v.band[i] * dela;
        }
        soft_clip(mixer2)
    }

    fn reset(&mut self) {
        self.count = 0;
        self.lfo = [0.0; 2];
        self.lfo_phase = [0.0; 2];
        for d in &mut self.delay {
            d.fill(0.0);
        }
        self.pos = [0; DELAYS];
        for f in &mut self.filt {
            f.reset();
        }
        for x in &mut self.xover {
            x.reset();
        }
    }
}

/// The unit's processor: one copy of the path per side
struct HermesFilter {
    knobs: Knobs<45>,
    rate: u32,
    tables: BloTables,
    sides: [Hermes; 2],
}

impl HermesFilter {
    fn new(knobs: Knobs<45>, fields: Fields, rate: u32) -> Self {
        let sides = [Hermes::new(rate, &fields), Hermes::new(rate, &fields)];
        Self { knobs, rate, tables: BloTables::new(), sides }
    }
}

impl Effect for HermesFilter {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        let ramps = Ramps::of(&self.knobs, self.rate);
        let HermesFilter { tables, sides, .. } = self;
        for (f, frame) in frames.iter_mut().enumerate() {
            let v = ramps.at(f, n);
            // A non-finite input is taken as silence: left in, it would stay in the delay lines and the filters
            let [l, r] = frame.map(|x| if x.is_finite() { x } else { 0.0 });
            frame[0] = sides[0].sample(l, &v, tables);
            frame[1] = sides[1].sample(r, &v, tables);
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        for side in &mut self.sides {
            side.reset();
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the paths' memories go on where they were (their lines are the length of their rate); the knobs' ramps start
        // where the old one's ended
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.knobs.adopt(&old.knobs);
        true
    }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.hermesfilter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    tests: lm_plugin::TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:hermesfilter", 1)
            .param(ParamSpec::new("lfo1Freq", 0.0, 1000.0, 2.0).unit("Hz"))
            .param(ParamSpec::new("lfo2Freq", 0.0, 1000.0, 0.5).unit("Hz"))
            .param(ParamSpec::new("osc1Freq", 0.0, 4000.0, 110.0).unit("Hz"))
            .param(ParamSpec::new("osc2Freq", 0.0, 4000.0, 55.0).unit("Hz"))
            .param(ParamSpec::new("osc1Gain", -70.0, 20.0, -70.0).unit("dB"))
            .param(ParamSpec::new("osc2Gain", -70.0, 20.0, -70.0).unit("dB"))
            .param(ParamSpec::new("rm1Depth", 0.0, 2.0, 0.0))
            .param(ParamSpec::new("rm2Depth", 0.0, 2.0, 0.0))
            .param(ParamSpec::new("rm3Depth", 0.0, 2.0, 0.0))
            .param(ParamSpec::new("rm1Gain", -70.0, 20.0, -70.0).unit("dB"))
            .param(ParamSpec::new("rm2Gain", -70.0, 20.0, -70.0).unit("dB"))
            .param(ParamSpec::new("rm3Gain", -70.0, 20.0, -70.0).unit("dB"))
            .param(ParamSpec::new("inGain", -70.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("xoverLow", 50.0, 6000.0, 400.0).unit("Hz"))
            .param(ParamSpec::new("xoverHigh", 1000.0, 10000.0, 3000.0).unit("Hz"))
            .param(ParamSpec::new("drive1", 0.0, 3.0, 0.3))
            .param(ParamSpec::new("drive2", 0.0, 3.0, 0.3))
            .param(ParamSpec::new("drive3", 0.0, 3.0, 0.3))
            .param(ParamSpec::new("band1Gain", -70.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("band2Gain", -70.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("band3Gain", -70.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("filt1Freq", 0.0, 8000.0, 1200.0).unit("Hz"))
            .param(ParamSpec::new("filt1Q", 0.0, 1.0, 0.5))
            .param(ParamSpec::new("filt1Res", 0.0, 1.0, 0.2))
            .param(ParamSpec::new("filt1Lfo1", -500.0, 500.0, 0.0).unit("Hz"))
            .param(ParamSpec::new("filt1Lfo2", -500.0, 500.0, 0.0).unit("Hz"))
            .param(ParamSpec::new("filt2Freq", 0.0, 8000.0, 440.0).unit("Hz"))
            .param(ParamSpec::new("filt2Q", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("filt2Res", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("filt2Lfo1", -500.0, 500.0, 0.0).unit("Hz"))
            .param(ParamSpec::new("filt2Lfo2", -500.0, 500.0, 0.0).unit("Hz"))
            .param(ParamSpec::new("filt3Freq", 0.0, 8000.0, 440.0).unit("Hz"))
            .param(ParamSpec::new("filt3Q", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("filt3Res", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("filt3Lfo1", -500.0, 500.0, 0.0).unit("Hz"))
            .param(ParamSpec::new("filt3Lfo2", -500.0, 500.0, 0.0).unit("Hz"))
            .param(ParamSpec::new("delay1Length", 0.0, 2.0, 0.25).unit("s"))
            .param(ParamSpec::new("delay1Feedback", 0.0, 1.0, 0.35))
            .param(ParamSpec::new("delay1Wet", 0.0, 1.0, 0.3))
            .param(ParamSpec::new("delay2Length", 0.0, 2.0, 0.0).unit("s"))
            .param(ParamSpec::new("delay2Feedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("delay2Wet", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("delay3Length", 0.0, 2.0, 0.0).unit("s"))
            .param(ParamSpec::new("delay3Feedback", 0.0, 1.0, 0.0))
            .param(ParamSpec::new("delay3Wet", 0.0, 1.0, 0.0))
            .field(FieldSpec::choice("lfo1Wave", &LFO_WAVE_KEYS, "sine"))
            .field(FieldSpec::choice("lfo2Wave", &LFO_WAVE_KEYS, "sine"))
            .field(FieldSpec::choice("osc1Wave", &OSC_WAVE_KEYS, "sine"))
            .field(FieldSpec::choice("osc2Wave", &OSC_WAVE_KEYS, "sine"))
            .field(FieldSpec::choice("filt1Type", &FILTER_KEYS, "lowpass"))
            .field(FieldSpec::choice("filt2Type", &FILTER_KEYS, "none"))
            .field(FieldSpec::choice("filt3Type", &FILTER_KEYS, "none")),
    ]
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let fields = Fields {
        lfo_wave: [
            view.choice("lfo1Wave", |k| key_index(&LFO_WAVE_KEYS, k))?,
            view.choice("lfo2Wave", |k| key_index(&LFO_WAVE_KEYS, k))?,
        ],
        osc_wave: [
            view.choice("osc1Wave", |k| key_index(&OSC_WAVE_KEYS, k))?,
            view.choice("osc2Wave", |k| key_index(&OSC_WAVE_KEYS, k))?,
        ],
        filt_type: [
            view.choice("filt1Type", |k| key_index(&FILTER_KEYS, k))?,
            view.choice("filt2Type", |k| key_index(&FILTER_KEYS, k))?,
            view.choice("filt3Type", |k| key_index(&FILTER_KEYS, k))?,
        ],
    };
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(HermesFilter::new(knobs, fields, rate)))
}
