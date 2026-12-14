//! The Calf primitives shared by the ports: Calf's `dsp::sanitize` (the under-threshold and denormal cleanups), the
//! two-pole filter of `biquad.h` (`biquad_d2`, direct form II, with the RBJ setters the units use), the peak meter of
//! `vumeter.h` (`dsp::vumeter`), the 2x resampler of `audio_fx.cpp` (`resampleN`) and Tom Szilagyi's saturation curve
//! of `audio_fx.cpp` (`tap_distortion`, used by the Saturator). Each is written line by line after the C++, in the
//! same float and double steps, so that the units built on them match the original sample by sample.
//!
//! Sources (`legado/plugins/LadspaEffect/calf/veal/src`): `calf/primitives.h`, `calf/biquad.h`, `calf/vumeter.h`,
//! `audio_fx.cpp`, `calf/audio_fx.h`. Copyright (C) 2001-2007 Krzysztof Foltman (`primitives.h`, `biquad.h`,
//! `vumeter.h`) and Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald Johansen and others
//! (`audio_fx.cpp`, `audio_fx.h`); the distortion curve is Tom Szilagyi's, used with permission in Calf.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use std::f64::consts::PI;

/// Calf's `small_value<float>` and `small_value<double>`: 2^-24
const SMALL: f64 = 1.0 / 16_777_216.0;

/// `dsp::sanitize(float)`: a value under 2^-24 is zero, and so is a denormal
#[inline]
pub fn sanitize_f(v: f32) -> f32 {
    if v.abs() < SMALL as f32 {
        return 0.0;
    }
    let bits = v.to_bits();
    if bits & 0x7F80_0000 == 0 && bits & 0x007F_FFFF != 0 {
        return 0.0;
    }
    v
}

/// `dsp::sanitize(double)`: a value under 2^-24 is zero
#[inline]
pub fn sanitize_d(v: f64) -> f64 {
    if v.abs() < SMALL { 0.0 } else { v }
}

/// `biquad_d2`: the coefficients (`biquad_coeffs`, in double) and the two states of a direct form II section.
/// A new section is the identity (`set_null`): a0 = 1, the rest 0.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
    pub b1: f64,
    pub b2: f64,
    pub w1: f64,
    pub w2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Biquad { a0: 1.0, a1: 0.0, a2: 0.0, b1: 0.0, b2: 0.0, w1: 0.0, w2: 0.0 }
    }
}

impl Biquad {
    /// `copy_coeffs`: the coefficients of `src`, the states left as they are
    pub fn copy_coeffs(&mut self, src: &Biquad) {
        self.a0 = src.a0;
        self.a1 = src.a1;
        self.a2 = src.a2;
        self.b1 = src.b1;
        self.b2 = src.b2;
    }

    /// `set_lp_rbj(fc, q, sr, gain)`: a low-pass of Robert Bristow-Johnson's, with the float arguments Calf takes
    pub fn set_lp_rbj(&mut self, fc: f32, q: f32, sr: f32, gain: f32) {
        let omega = 2.0 * PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        self.a2 = f64::from(gain) * inv * (1.0 - cs) * 0.5;
        self.a0 = self.a2;
        self.a1 = self.a0 + self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_hp_rbj(fc, q, esr, gain)`: a high-pass of Robert Bristow-Johnson's
    pub fn set_hp_rbj(&mut self, fc: f32, q: f32, esr: f32, gain: f32) {
        let omega = 2.0 * PI * f64::from(fc) / f64::from(esr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = f64::from(gain) * inv * (1.0 + cs) / 2.0;
        self.a1 = -2.0 * self.a0;
        self.a2 = self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_peakeq_rbj(freq, q, peak, sr)`: RBJ's peaking equaliser (`peak` is the linear gain at the peak)
    pub fn set_peakeq_rbj(&mut self, freq: f64, q: f64, peak: f64, sr: f64) {
        let a = peak.sqrt();
        let w0 = freq * 2.0 * PI * (1.0 / sr);
        let alpha = w0.sin() / (2.0 * q);
        let ib0 = 1.0 / (1.0 + alpha / a);
        self.a1 = -2.0 * w0.cos() * ib0;
        self.b1 = self.a1;
        self.a0 = ib0 * (1.0 + alpha * a);
        self.a2 = ib0 * (1.0 - alpha * a);
        self.b2 = ib0 * (1.0 - alpha / a);
    }

    /// `biquad_d2::process`: the input is cleared when it is not a normal number, and the states are cleaned first
    #[inline]
    pub fn process(&mut self, input: f64) -> f64 {
        let mut n = input;
        if !n.is_normal() {
            n = 0.0;
        }
        n = sanitize_d(n);
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
        let tmp = n - self.w1 * self.b1 - self.w2 * self.b2;
        let out = tmp * self.a0 + self.w1 * self.a1 + self.w2 * self.a2;
        self.w2 = self.w1;
        self.w1 = tmp;
        out
    }

    /// `biquad_d2::sanitize`: the states, cleaned
    pub fn sanitize(&mut self) {
        self.w1 = sanitize_d(self.w1);
        self.w2 = sanitize_d(self.w2);
    }

    /// The states to zero (a new run); the coefficients stay
    pub fn clear_state(&mut self) {
        self.w1 = 0.0;
        self.w2 = 0.0;
    }
}

/// `dsp::vumeter`: a peak with a falling level and a clip light (set when three samples in a row are over 0 dBFS)
#[derive(Clone, Copy, Debug)]
pub struct Vumeter {
    pub level: f32,
    pub falloff: f32,
    pub clip: f32,
    pub clip_falloff: f32,
    pub count_over: i32,
    /// `reverse`: the meter takes the smallest level (a gain meter that starts at 1, as the gate's gating meter does)
    pub reverse: bool,
}

impl Vumeter {
    /// `set_falloff(time_20db, sample_rate)`: the meter falls 20 dB in `time_20db` seconds (0.3 s if not positive)
    pub fn new(time_20db: f64, sample_rate: f64) -> Vumeter {
        let time = if time_20db <= 0.0 { 0.3 } else { time_20db };
        let falloff = 0.1f64.powf(1.0 / (sample_rate * time)) as f32;
        Vumeter { level: 0.0, falloff, clip: 0.0, clip_falloff: falloff, count_over: 0, reverse: false }
    }

    /// `set_reverse(rev)`: the meter becomes a reverse one (its level starts at 1) or a normal one; both reset
    pub fn set_reverse(&mut self, reverse: bool) {
        self.reverse = reverse;
        self.level = if reverse { 1.0 } else { 0.0 };
        self.clip = 0.0;
    }

    /// `process`: one sample into the peak and the clip count
    #[inline]
    pub fn process(&mut self, value: f32) {
        let v = value.abs();
        self.level = if self.reverse {
            if v < self.level { v } else { self.level }
        } else if self.level < v {
            v
        } else {
            self.level
        };
        if self.level > 1.0 {
            self.count_over += 1;
        } else {
            self.count_over = 0;
        }
        if self.count_over >= 3 {
            self.clip = 1.0;
        }
    }

    /// `fall`: the level and the clip light age by `len` samples (a reverse level climbs back to 1 by the same factor)
    pub fn fall(&mut self, len: usize) {
        let k = f64::from(self.falloff).powf(len as f64);
        let level = if self.reverse { f64::from(self.level) / k } else { f64::from(self.level) * k };
        self.level = sanitize_f(level as f32);
        self.clip = sanitize_f((f64::from(self.clip) * f64::from(self.clip_falloff).powf(len as f64)) as f32);
    }
}

/// Calf's `hermite_interpolation` (`primitives.h`), in float: the cubic through (x0, p0) and (x1, p1) with the slopes
/// m0 and m1 (scaled by the width of the interval)
#[allow(clippy::too_many_arguments)]
pub fn hermite_interpolation(x: f32, x0: f32, x1: f32, p0: f32, p1: f32, m0: f32, m1: f32) -> f32 {
    let width = x1 - x0;
    let t = (x - x0) / width;
    let m0 = m0 * width;
    let m1 = m1 * width;
    let t2 = t * t;
    let t3 = t2 * t;
    let ct0 = p0;
    let ct1 = m0;
    let ct2 = -3.0 * p0 - 2.0 * m0 + 3.0 * p1 - m1;
    let ct3 = 2.0 * p0 + m0 - 2.0 * p1 + m1;
    ct3 * t3 + ct2 * t2 + ct1 * t + ct0
}

/// `resampleN`: the factor-times oversampler of the distortion. Its up-sampling runs one filter (the first of the
/// chain's stages, each fed the input) `factor` times a sample, as the original does; its down-sampling cascades the
/// stages over every sample of a group. Calf sets only the first stage of the down-sampling chain's coefficients
/// when it sets the others (the chain's first stage stays the identity); kept as it is.
#[derive(Clone, Debug)]
pub struct Resampler {
    pub srate: u32,
    pub factor: usize,
    pub filters: usize,
    tmp: [f64; 16],
    filter: [[Biquad; 4]; 2],
}

impl Default for Resampler {
    fn default() -> Self {
        Resampler { srate: 0, factor: 2, filters: 2, tmp: [0.0; 16], filter: [[Biquad::default(); 4]; 2] }
    }
}

impl Resampler {
    /// `set_params(sr, factor, filters)`: the low-pass at 25 kHz (or half the rate, if that is higher) at the
    /// oversampled rate, Q 0.8
    pub fn set_params(&mut self, sr: u32, factor: i32, filters: i32) {
        self.srate = sr.max(2);
        self.factor = factor.clamp(1, 16) as usize;
        self.filters = filters.clamp(1, 4) as usize;
        let fc = (f64::from(self.srate) / 2.0).max(25_000.0) as f32;
        let oversampled = self.srate as f32 * self.factor as f32;
        let mut lp = Biquad::default();
        lp.set_lp_rbj(fc, 0.8, oversampled, 1.0);
        self.filter[0][0].copy_coeffs(&lp);
        for i in 1..self.filters {
            let first = self.filter[0][0];
            self.filter[0][i].copy_coeffs(&first);
            self.filter[1][i].copy_coeffs(&first);
        }
    }

    /// Clears the filters' states
    pub fn clear_state(&mut self) {
        for f in self.filter.iter_mut().flatten() {
            f.clear_state();
        }
    }

    /// The oversampler's group of samples (`tmp`, the first `factor` entries), read and written in place between
    /// `upsample` and `downsample`, as the original's callers do with the pointer `upsample` returns
    #[inline]
    pub fn samples(&mut self) -> &mut [f64; 16] {
        &mut self.tmp
    }

    /// `upsample`: the `factor` samples of one input sample, into `tmp` (the first `factor` entries)
    #[inline]
    pub fn upsample(&mut self, sample: f64) {
        self.tmp[0] = sample;
        if self.factor > 1 {
            for f in 0..self.filters {
                self.tmp[0] = self.filter[0][f].process(sample);
            }
            for i in 1..self.factor {
                self.tmp[i] = 0.0;
                for f in 0..self.filters {
                    self.tmp[i] = self.filter[0][f].process(sample);
                }
            }
        }
    }

    /// `downsample`: the group of `factor` samples in `tmp` through the cascade, in place; the result is the first
    #[inline]
    pub fn downsample(&mut self) -> f64 {
        if self.factor > 1 {
            for s in self.tmp.iter_mut().take(self.factor) {
                for f in 0..self.filters {
                    *s = self.filter[1][f].process(*s);
                }
            }
        }
        self.tmp[0]
    }
}

/// `tap_distortion`: Tom Szilagyi's blendable saturation. The curve has a drive (Saturation) and a blend of its two
/// halves; it runs at twice the rate (once above 96 kHz) through the resampler, and the output is a high-pass
/// difference of the curve's output, so a steady level does not pass.
#[derive(Clone, Debug)]
pub struct TapDistortion {
    blend_old: f32,
    drive_old: f32,
    rdrive: f32,
    rbdr: f32,
    kpa: f32,
    kpb: f32,
    kna: f32,
    knb: f32,
    ap: f32,
    an: f32,
    kc: f32,
    srct: f32,
    pwrq: f32,
    over: usize,
    prev_med: f32,
    prev_out: f32,
    resampler: Resampler,
    /// Calf's `meter`: the largest oversampled value of the last sample's curve (`get_distortion_level`)
    pub meter: f32,
    pub srate: u32,
}

impl Default for TapDistortion {
    fn default() -> Self {
        TapDistortion {
            meter: 0.0,
            blend_old: -1.0,
            drive_old: -1.0,
            rdrive: 0.0,
            rbdr: 0.0,
            kpa: 0.0,
            kpb: 0.0,
            kna: 0.0,
            knb: 0.0,
            ap: 0.0,
            an: 0.0,
            kc: 0.0,
            srct: 0.0,
            pwrq: 0.0,
            over: 1,
            prev_med: 0.0,
            prev_out: 0.0,
            resampler: Resampler::default(),
            srate: 0,
        }
    }
}

/// `D(x)`: the square root of |x|, or 0 under 1e-8
#[inline]
fn d_root(x: f32) -> f32 {
    let x = x.abs();
    if x > 0.000_000_01 { x.sqrt() } else { 0.0 }
}

/// `M(x)`: x, or 0 under 1e-8 in magnitude
#[inline]
fn m_clean(x: f32) -> f32 {
    if x.abs() > 0.000_000_01 { x } else { 0.0 }
}

impl TapDistortion {
    /// `set_sample_rate`: the oversampling (twice the rate, once above 96 kHz)
    pub fn set_sample_rate(&mut self, sr: u32) {
        self.srate = sr;
        self.over = if self.srate * 2 > 96_000 { 1 } else { 2 };
        self.resampler.set_params(self.srate, self.over as i32, 2);
    }

    /// `set_params(blend, drive)`: the curve's coefficients, recomputed only when a setting changes
    pub fn set_params(&mut self, blend: f32, drive: f32) {
        if self.drive_old != drive || self.blend_old != blend {
            self.rdrive = 12.0 / drive;
            self.rbdr = self.rdrive / (10.5 - blend) * 780.0 / 33.0;
            self.kpa = d_root(2.0 * (self.rdrive * self.rdrive) - 1.0) + 1.0;
            self.kpb = (2.0 - self.kpa) / 2.0;
            self.ap = ((self.rdrive * self.rdrive) - self.kpa + 1.0) / 2.0;
            self.kc = self.kpa / d_root(2.0 * d_root(2.0 * (self.rdrive * self.rdrive) - 1.0) - 2.0 * self.rdrive * self.rdrive);
            self.srct = (0.1 * self.srate as f32) / (0.1 * self.srate as f32 + 1.0);
            let sq = self.kc * self.kc + 1.0;
            self.knb = -1.0 * self.rbdr / d_root(sq);
            self.kna = 2.0 * self.kc * self.rbdr / d_root(sq);
            self.an = self.rbdr * self.rbdr / sq;
            let imr = 2.0 * self.knb + d_root(2.0 * self.kna + 4.0 * self.an - 1.0);
            self.pwrq = 2.0 / (imr + 1.0);
            self.drive_old = drive;
            self.blend_old = blend;
        }
    }

    /// `process`: one sample through the oversampled curve and the difference
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let (over, srct, pwrq) = (self.over, self.srct, self.pwrq);
        let (ap, an, kpa, kpb, kna, knb) = (self.ap, self.an, self.kpa, self.kpb, self.kna, self.knb);
        self.resampler.upsample(f64::from(input));
        self.meter = 0.0;
        for o in 0..over {
            let proc = self.resampler.tmp[o] as f32;
            let med = if proc >= 0.0 {
                (d_root(ap + proc * (kpa - proc)) + kpb) * pwrq
            } else {
                (d_root(an - proc * (kna + proc)) + knb) * pwrq * -1.0
            };
            let proc = srct * (med - self.prev_med + self.prev_out);
            self.prev_med = m_clean(med);
            self.prev_out = m_clean(proc);
            self.meter = self.meter.max(proc);
            self.resampler.tmp[o] = f64::from(proc);
        }
        self.resampler.downsample() as f32
    }

    /// Clears the curve's memories (the last values and the oversampler's filters)
    pub fn clear_state(&mut self) {
        self.prev_med = 0.0;
        self.prev_out = 0.0;
        self.resampler.clear_state();
    }
}

/// `set_highshelf_rbj(freq, q, peak, sr)` (`biquad.h`): the shelf of `peak` (its square root at `freq`), with the
/// original's normalisation by b0
impl Biquad {
    pub fn set_highshelf_rbj(&mut self, freq: f32, q: f32, peak: f32, sr: f32) {
        let a = f64::from(peak).sqrt();
        let w0 = f64::from(freq) * 2.0 * PI * (1.0 / f64::from(sr));
        let alpha = w0.sin() / (2.0 * f64::from(q));
        let cw0 = w0.cos();
        let tmp = 2.0 * a.sqrt() * alpha;
        let a0 = a * ((a + 1.0) + (a - 1.0) * cw0 + tmp);
        let a1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cw0);
        let a2 = a * ((a + 1.0) + (a - 1.0) * cw0 - tmp);
        let b0 = (a + 1.0) - (a - 1.0) * cw0 + tmp;
        let b1 = 2.0 * ((a - 1.0) - (a + 1.0) * cw0);
        let b2 = (a + 1.0) - (a - 1.0) * cw0 - tmp;
        let ib0 = 1.0 / b0;
        self.b1 = b1 * ib0;
        self.b2 = b2 * ib0;
        self.a0 = a0 * ib0;
        self.a1 = a1 * ib0;
        self.a2 = a2 * ib0;
    }
}

/// `set_lowshelf_rbj(freq, q, peak, sr)` (`biquad.h`): the shelf of `peak` at 0 Hz (its square root at `freq`), with
/// the original's normalisation by b0. The square root of the float `peak` is taken in float, as C++ `sqrt(float)` does
impl Biquad {
    pub fn set_lowshelf_rbj(&mut self, freq: f32, q: f32, peak: f32, sr: f32) {
        let a = f64::from(peak.sqrt());
        let w0 = f64::from(freq) * 2.0 * PI * (1.0 / f64::from(sr));
        let alpha = w0.sin() / (2.0 * f64::from(q));
        let cw0 = w0.cos();
        let tmp = 2.0 * a.sqrt() * alpha;
        let a0 = a * ((a + 1.0) - (a - 1.0) * cw0 + tmp);
        let a1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cw0);
        let a2 = a * ((a + 1.0) - (a - 1.0) * cw0 - tmp);
        let b0 = (a + 1.0) + (a - 1.0) * cw0 + tmp;
        let b1 = -2.0 * ((a - 1.0) + (a + 1.0) * cw0);
        let b2 = (a + 1.0) + (a - 1.0) * cw0 - tmp;
        let ib0 = 1.0 / b0;
        self.b1 = b1 * ib0;
        self.b2 = b2 * ib0;
        self.a0 = a0 * ib0;
        self.a1 = a1 * ib0;
        self.a2 = a2 * ib0;
    }
}

/// The C `rand()` of the reference platform: the minimal-standard generator (x = 16807 x mod 2^31-1), seed 1. The
/// original draws from the process's global `rand()`; each instance of a unit here keeps its own sequence, from the
/// same seed, as a fresh instance of the original draws it.
#[derive(Clone, Copy, Debug)]
pub struct CRand(u32);

impl Default for CRand {
    fn default() -> Self {
        CRand(1)
    }
}

impl CRand {
    /// `rand()`: the next value, in 0..=RAND_MAX (2^31-1)
    #[inline]
    pub fn next(&mut self) -> u32 {
        self.0 = ((u64::from(self.0) * 16_807) % 2_147_483_647) as u32;
        self.0
    }
}

/// `dsp::transients` (`audio_fx.cpp`): the stereo-linked follower of the original, in double. Its constants come from
/// `set_sample_rate`; `set_params` takes the attack and release times and levels and the sustain threshold, and the
/// look-ahead (a delay of the sides, 0 to 100 frames, the detector not delayed). Each frame draws one number from the
/// `CRand`, for the detector's floor, as the original's `rand()` does.
#[derive(Clone, Debug)]
pub struct Transients {
    srate: u32,
    attack_coef: f64,
    release_coef: f64,
    envelope: f64,
    attack: f64,
    release: f64,
    sustain_ended: bool,
    old_return: f64,
    new_return: f64,
    maxdelta: f64,
    relfac: f64,
    att_time: f32,
    att_level: f32,
    rel_time: f32,
    rel_level: f32,
    sust_thres: f32,
    lookahead: usize,
    lookpos: usize,
    lookbuf: Vec<f32>,
}

/// The look-ahead buffer: 101 frames of two channels (the original's `looksize`)
const LOOK_FRAMES: usize = 101;

impl Transients {
    pub fn new(rate: u32) -> Self {
        let mut t = Self {
            srate: rate,
            attack_coef: 0.0,
            release_coef: 0.0,
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            sustain_ended: false,
            old_return: 1.0,
            new_return: 1.0,
            maxdelta: 0.0,
            relfac: 0.0,
            att_time: 0.0,
            att_level: 0.0,
            rel_time: 0.0,
            rel_level: 0.0,
            sust_thres: 1.0,
            lookahead: 0,
            lookpos: 0,
            lookbuf: vec![0.0; LOOK_FRAMES * 2],
        };
        t.set_sample_rate(rate);
        t
    }

    pub fn set_sample_rate(&mut self, rate: u32) {
        self.srate = rate;
        self.attack_coef = (0.01f64.ln() / (0.001 * f64::from(rate))).exp();
        // (the original multiplies by a float here)
        self.release_coef = (0.01f64.ln() / f64::from(0.2f32 * rate as f32)).exp();
        self.maxdelta = 4.0f64.powf(1.0 / (0.001 * f64::from(rate)));
        self.calc_relfac();
    }

    pub fn set_params(&mut self, att_t: f32, att_l: f32, rel_t: f32, rel_l: f32, sust_th: f32, look: usize) {
        self.lookahead = look;
        self.sust_thres = sust_th;
        self.att_time = att_t;
        self.rel_time = rel_t;
        self.att_level = if att_l > 0.0 {
            (0.25 * f64::from(att_l * 8.0).powf(2.0)) as f32
        } else {
            (-0.25 * f64::from(att_l * 4.0).powf(2.0)) as f32
        };
        self.rel_level = if rel_l > 0.0 {
            (0.5 * f64::from(rel_l * 8.0).powf(2.0)) as f32
        } else {
            (-0.25 * f64::from(rel_l * 4.0).powf(2.0)) as f32
        };
        self.calc_relfac();
    }

    fn calc_relfac(&mut self) {
        self.relfac = 0.5f64.powf(1.0 / (0.001 * f64::from(self.rel_time) * f64::from(self.srate)));
    }

    /// One frame: `input` is the two sides (replaced by the gained, delayed sides), `s` the detector's level
    #[inline]
    pub fn process(&mut self, input: &mut [f32; 2], s: f32, rand: &mut CRand) {
        let noise = 1e-10f32 * (rand.next() as f32 / 2_147_483_647f32);
        let s64 = f64::from(s.abs() + noise);
        let channels = 2;
        let total = LOOK_FRAMES * channels;
        for (i, x) in input.iter().enumerate() {
            self.lookbuf[self.lookpos + i] = *x;
        }

        // the envelope: rises as fast as the signal, falls slowly
        if s64 > self.envelope {
            self.envelope = self.attack_coef * (self.envelope - s64) + s64;
        } else {
            self.envelope = self.release_coef * (self.envelope - s64) + s64;
        }

        // the attack curve: follows the envelope at its time, never above it
        let attdelta = (self.envelope - self.attack) * 0.707
            / (f64::from(self.srate as f32 * self.att_time) * 0.001);
        if self.sustain_ended && self.envelope / self.attack - 1.0 > f64::from(0.2f32) {
            self.sustain_ended = false;
        }
        self.attack += attdelta;
        self.attack = if self.envelope < self.attack { self.envelope } else { self.attack };

        // the release curve: held above the envelope, falling once the envelope is under the sustain threshold
        if self.envelope / self.release - f64::from(self.sust_thres) < 0.0 && !self.sustain_ended {
            self.sustain_ended = true;
        }
        let reldelta = if self.sustain_ended { self.relfac } else { 1.0 };
        self.release *= reldelta;
        self.release = if self.release < self.envelope { self.envelope } else { self.release };

        let attdiff = if self.attack > 0.0 { (self.envelope / self.attack).ln() } else { 0.0 };
        let reldiff = if self.envelope > 0.0 { (self.release / self.envelope).ln() } else { 0.0 };
        let ampfactor = attdiff * f64::from(self.att_level) + reldiff * f64::from(self.rel_level);
        self.old_return = self.new_return;
        self.new_return = 1.0
            + if ampfactor < 0.0 {
                let e = ampfactor.exp() - 1.0;
                let floor = -1.0 + 1e-15;
                if e < floor { floor } else { e }
            } else {
                ampfactor
            };
        if self.new_return / self.old_return > self.maxdelta {
            self.new_return = self.old_return * self.maxdelta;
        } else if self.new_return / self.old_return < 1.0 / self.maxdelta {
            self.new_return = self.old_return / self.maxdelta;
        }

        let pos = (self.lookpos + total - self.lookahead * channels) % total;
        for (i, x) in input.iter_mut().enumerate() {
            *x = (f64::from(self.lookbuf[pos + i]) * self.new_return) as f32;
        }
        self.lookpos = (self.lookpos + channels) % total;
    }
}

/// `periodic_unit` (`primitives.h`): where a periodic unit's rate comes from (its own BPM, ms or Hz, or the host's tempo)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodicUnit {
    Bpm,
    Ms,
    Hz,
    Sync,
}

impl PeriodicUnit {
    /// The choice keys of Calf's `timing` (its order is Calf's: BPM, ms, Hz, Sync)
    pub fn from_key(key: &str) -> Option<PeriodicUnit> {
        Some(match key {
            "bpm" => PeriodicUnit::Bpm,
            "ms" => PeriodicUnit::Ms,
            "hz" => PeriodicUnit::Hz,
            "sync" => PeriodicUnit::Sync,
            _ => return None,
        })
    }
}

/// `convert_periodic(val, unit, UNIT_HZ)`: the rate in Hz of a value in `unit` (`Sync`: the host's BPM)
pub fn periodic_to_hz(val: f64, unit: PeriodicUnit) -> f64 {
    match unit {
        PeriodicUnit::Bpm => val / 60.0,
        PeriodicUnit::Ms => 1.0 / (val / 1000.0),
        PeriodicUnit::Hz => val,
        PeriodicUnit::Sync => val / 60.0,
    }
}

/// Calf's `simple_lfo` (`calf/audio_fx.h`, `audio_fx.cpp`): a wave of a phase that walks from 0 to 1 at `freq`, with an
/// offset, a pulse width (the wave's period is divided by it) and an amount. The modes: 0 sine, 1 triangle, 2 square,
/// 3 saw up, 4 saw down. The phase is kept as a float, as the original keeps it.
#[derive(Clone, Copy, Debug)]
pub struct SimpleLfo {
    pub phase: f32,
    pub freq: f32,
    pub offset: f32,
    pub amount: f32,
    pub pwidth: f32,
    pub mode: u8,
    pub srate: u32,
}

impl SimpleLfo {
    /// A new LFO at phase 0 (the original's constructor; its parameters come with `set_params`)
    pub fn new(srate: u32) -> SimpleLfo {
        SimpleLfo { phase: 0.0, freq: 0.0, offset: 0.0, amount: 1.0, pwidth: 1.0, mode: 0, srate }
    }

    /// `set_params(f, m, o, sr, a, p)`: the phase is not touched
    pub fn set_params(&mut self, freq: f32, mode: u8, offset: f32, srate: u32, amount: f32, pwidth: f32) {
        self.freq = freq;
        self.mode = mode;
        self.offset = offset;
        self.srate = srate;
        self.amount = amount;
        self.pwidth = pwidth;
    }

    /// `get_value_from_phase(ph)`: the wave at a phase, times the amount
    pub fn value_from_phase(&self, ph: f32) -> f32 {
        let pw = 0.01f32.max(self.pwidth).min(1.99);
        let mut phs = 100.0f32.min(ph / pw + self.offset);
        if phs > 1.0 {
            phs %= 1.0;
        }
        let val: f32 = match self.mode {
            1 => {
                // (the original's comparisons are against double literals: the steps are taken in double)
                let p = f64::from(phs);
                (if p > 0.75 {
                    (p - 0.75) * 4.0 - 1.0
                } else if p > 0.5 {
                    (p - 0.5) * 4.0 * -1.0
                } else if p > 0.25 {
                    1.0 - (p - 0.25) * 4.0
                } else {
                    p * 4.0
                }) as f32
            }
            2 => {
                if phs < 0.5 {
                    -1.0
                } else {
                    1.0
                }
            }
            3 => phs * 2.0 - 1.0,
            4 => 1.0 - phs * 2.0,
            // sine (the default, as the original's `default:`)
            _ => (f64::from(phs * 360.0) * std::f64::consts::PI / 180.0).sin() as f32,
        };
        val * self.amount
    }

    /// `get_value()`: the wave at the current phase
    pub fn value(&self) -> f32 {
        self.value_from_phase(self.phase)
    }

    /// `set_phase(ph)`: the phase, folded into 0..1 (its magnitude, as the original takes it)
    pub fn set_phase(&mut self, ph: f32) {
        self.phase = ph.abs();
        if self.phase >= 1.0 {
            self.phase %= 1.0;
        }
    }

    /// `advance(count)`: the phase walks on by `count` samples at `freq`
    pub fn advance(&mut self, count: u32) {
        let step = f64::from(count as f32 * self.freq) * (1.0 / f64::from(self.srate));
        self.set_phase((f64::from(self.phase) + step) as f32);
    }
}

/// `dsp::onepole`'s allpass (`onepole.h`: `set_ap_w`, `process_ap`), in float as the original's `onepole<float, float>`.
/// Only a0 is kept (b1 = a0 and a1 = 1); the memories x1 and y1 belong to the caller, as in the original's
/// `process_ap(in, x1, y1)`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Allpass {
    pub a0: f32,
}

impl Allpass {
    /// `set_ap_w(w)`: `w` is the phase step in radians (the frequency times pi/2 over the rate), as the original takes it
    pub fn set_ap_w(&mut self, w: f32) {
        let x = w.tan();
        let q = 1.0 / (1.0 + x);
        self.a0 = (x - 1.0) * q;
    }

    /// `process_ap(in, x1, y1)`: one sample through the allpass, its memories updated
    #[inline]
    pub fn process_ap(&self, input: f32, x1: &mut f32, y1: &mut f32) -> f32 {
        let out = (input - *y1) * self.a0 + *x1;
        *x1 = input;
        *y1 = out;
        out
    }
}

/// Calf's `gain_smoothing` (`inertia.h`: an `inertia<linear_ramp>` of 64 samples, the length the modulation effects
/// keep, as their `set_sample_rate` never changes it): a value that moves to each new target over 64 samples, in float.
#[derive(Clone, Copy, Debug)]
pub struct GainSmoothing {
    value: f32,
    old: f32,
    count: u32,
    len: u32,
    mul: f32,
    delta: f32,
}

impl Default for GainSmoothing {
    fn default() -> Self {
        GainSmoothing { value: 0.0, old: 0.0, count: 0, len: 64, mul: 1.0f32 / 64.0, delta: 0.0 }
    }
}

impl GainSmoothing {
    /// `set_now(value)`: the value and the target at once, no ramp
    pub fn set_now(&mut self, value: f32) {
        self.value = value;
        self.old = value;
        self.count = 0;
    }

    /// `set_inertia(source)`: a new target starts a ramp from the value there is now
    pub fn set_inertia(&mut self, source: f32) {
        if source != self.old {
            self.delta = self.mul * (source - self.value);
            self.count = self.len;
            self.old = source;
        }
    }

    /// `get()`: one step of the ramp, and the value
    #[inline]
    pub fn get(&mut self) -> f32 {
        if self.count == 0 {
            return self.old;
        }
        self.value += self.delta;
        self.count -= 1;
        if self.count == 0 {
            self.value = self.old;
        }
        self.value
    }
}

/// Calf's `fixed_point<unsigned int, 20>` (`fixed_point.h`) made from a double, as its `from_double`: the
/// representation, wrapping on the type; a value that is not a number, or out of range, is 0. Phases of the
/// modulation effects are kept in it (a cycle is 2^32 of them).
pub fn fixed20(v: f64) -> u32 {
    let scaled = v * 1_048_576.0;
    if !(scaled > -9.2e18 && scaled < 9.2e18) {
        return 0;
    }
    (scaled as i64) as u32
}

/// C++ `std::max(a, b)`: the first argument wins a tie or a NaN
#[inline]
pub fn cmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// C++ `std::min(a, b)`: the first argument wins a tie or a NaN
#[inline]
pub fn cmin(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `dsp::vumeter` with `reverse` set (`vumeter.h`): a trough that starts at 1, takes the smallest magnitude, and rises
/// back to 1 as it falls (Calf's gain reduction meter). Its clip light is not kept: the units that show this meter
/// do not show one.
#[derive(Clone, Copy, Debug)]
pub struct ReverseVumeter {
    pub level: f32,
    pub falloff: f32,
}

impl ReverseVumeter {
    /// `set_reverse(true)` then `set_falloff(time_20db, sample_rate)`: the falloff of `Vumeter::new`
    pub fn new(time_20db: f64, sample_rate: f64) -> ReverseVumeter {
        let time = if time_20db <= 0.0 { 0.3 } else { time_20db };
        let falloff = 0.1f64.powf(1.0 / (sample_rate * time)) as f32;
        ReverseVumeter { level: 1.0, falloff }
    }

    /// `process`: the level takes the smaller magnitude
    #[inline]
    pub fn process(&mut self, value: f32) {
        self.level = cmin(self.level, value.abs());
    }

    /// `fall`: the level is divided by falloff^len (it rises back towards 1)
    pub fn fall(&mut self, len: usize) {
        self.level = sanitize_f((f64::from(self.level) / f64::from(self.falloff).powf(len as f64)) as f32);
    }
}

/// Calf's `gain_reduction_audio_module` (`modules_comp.cpp`, Thor Harald Johansen's compressor core), the stereo path:
/// the detector (RMS or peak, the two sides averaged or the louder one; the detector is the pair itself, with no side
/// chain), the attack and release of its envelope, the knee and the ratio of the curve, and the makeup. The Calf
/// `bypass` and `mute` are not here: the callers pass the pair through when they are on. `set_params` and
/// `update_curve` are run at the start of each run, as Calf's host does.
#[derive(Clone, Copy, Debug)]
pub struct GainReduction {
    attack: f32,
    release: f32,
    threshold: f32,
    ratio: f32,
    knee: f32,
    makeup: f32,
    /// 0 for RMS, 1 for peak
    detection: f32,
    /// 0 for the average of the two sides, 1 for the louder one
    stereo_link: f32,
    lin_knee_start: f32,
    adj_knee_start: f32,
    thres: f32,
    knee_start: f32,
    knee_stop: f32,
    compressed_knee_stop: f32,
    lin_slope: f32,
    srate: u32,
    /// The output's peak (after the gain and the makeup), and the gain (the compression), as Calf's meters read them
    pub meter_out: f32,
    pub meter_comp: f32,
}

impl GainReduction {
    /// Calf's constructor, then the start on silence (`activate`): the gain is 1, the output 0
    pub fn new(srate: u32) -> GainReduction {
        GainReduction {
            attack: 0.0,
            release: 0.0,
            threshold: 1.0,
            ratio: 1.0,
            knee: 1.0,
            makeup: 1.0,
            detection: 0.0,
            stereo_link: 0.0,
            lin_knee_start: 0.0,
            adj_knee_start: 0.0,
            thres: 0.0,
            knee_start: 0.0,
            knee_stop: 0.0,
            compressed_knee_stop: 0.0,
            lin_slope: 0.0,
            srate,
            meter_out: 0.0,
            meter_comp: 1.0,
        }
    }

    /// `set_params(att, rel, thr, rat, kn, mak, det, stl)` (the mute is left out: it is 0 for every unit that uses this)
    #[allow(clippy::too_many_arguments)]
    pub fn set_params(&mut self, att: f32, rel: f32, thr: f32, rat: f32, kn: f32, mak: f32, det: f32, stl: f32) {
        self.attack = att;
        self.release = rel;
        self.threshold = thr;
        self.ratio = rat;
        self.knee = kn;
        self.makeup = mak;
        self.detection = det;
        self.stereo_link = stl;
    }

    /// `update_curve`: the knee and the threshold in the log domain
    pub fn update_curve(&mut self) {
        let lin_threshold = self.threshold;
        let lin_knee_sqrt = self.knee.sqrt();
        self.lin_knee_start = lin_threshold / lin_knee_sqrt;
        self.adj_knee_start = self.lin_knee_start * self.lin_knee_start;
        let lin_knee_stop = lin_threshold * lin_knee_sqrt;
        self.thres = lin_threshold.ln();
        self.knee_start = self.lin_knee_start.ln();
        self.knee_stop = lin_knee_stop.ln();
        self.compressed_knee_stop = (self.knee_stop - self.thres) / self.ratio + self.thres;
    }

    /// `output_gain`: the gain of a detected level, from the curve
    fn output_gain(&self, lin_slope: f32, rms: bool) -> f32 {
        let start = if rms { self.adj_knee_start } else { self.lin_knee_start };
        if lin_slope > start {
            let mut slope = lin_slope.ln();
            if rms {
                slope *= 0.5;
            }
            let mut gain = (slope - self.thres) / self.ratio + self.thres;
            let delta = 1.0 / self.ratio;
            if self.knee > 1.0 && slope < self.knee_stop {
                gain = hermite_interpolation(
                    slope,
                    self.knee_start,
                    self.knee_stop,
                    self.knee_start,
                    self.compressed_knee_stop,
                    1.0,
                    delta,
                );
            }
            return (gain - slope).exp();
        }
        1.0
    }

    /// `process`: the gain of the pair, applied in place (the detector reads the pair before the gain)
    #[inline]
    pub fn process(&mut self, left: &mut f32, right: &mut f32) {
        let mut gain = 1.0_f32;
        let rms = self.detection == 0.0;
        let average = self.stereo_link == 0.0;
        let sr = self.srate as f32;
        let attack_coeff = cmin(1.0, 1.0 / (self.attack * sr / 4000.0));
        let release_coeff = cmin(1.0, 1.0 / (self.release * sr / 4000.0));
        let mut absample = if average { (left.abs() + right.abs()) * 0.5 } else { cmax(left.abs(), right.abs()) };
        if rms {
            absample *= absample;
        }
        self.lin_slope = sanitize_f(self.lin_slope);
        let coeff = if absample > self.lin_slope { attack_coeff } else { release_coeff };
        self.lin_slope += (absample - self.lin_slope) * coeff;
        if self.lin_slope > 0.0 {
            gain = self.output_gain(self.lin_slope, rms);
        }
        *left *= gain * self.makeup;
        *right *= gain * self.makeup;
        self.meter_out = cmax(left.abs(), right.abs());
        self.meter_comp = gain;
    }

    /// The envelope to zero (a new run); the settings stay
    pub fn clear_envelope(&mut self) {
        self.lin_slope = 0.0;
    }
}

/// `gain_reduction_audio_module::process` with its detector apart from the pair, as the Deesser calls it: the level is
/// taken from `det_left` and `det_right` (Calf's side chain, the pair itself when the unit has none), and the gain is
/// applied to `left` and `right`. The same arithmetic as [`GainReduction::process`].
impl GainReduction {
    #[inline]
    pub fn process_detected(&mut self, left: &mut f32, right: &mut f32, det_left: f32, det_right: f32) {
        let mut gain = 1.0_f32;
        let rms = self.detection == 0.0;
        let average = self.stereo_link == 0.0;
        let sr = self.srate as f32;
        let attack_coeff = cmin(1.0, 1.0 / (self.attack * sr / 4000.0));
        let release_coeff = cmin(1.0, 1.0 / (self.release * sr / 4000.0));
        let mut absample = if average {
            (det_left.abs() + det_right.abs()) * 0.5
        } else {
            cmax(det_left.abs(), det_right.abs())
        };
        if rms {
            absample *= absample;
        }
        self.lin_slope = sanitize_f(self.lin_slope);
        let coeff = if absample > self.lin_slope { attack_coeff } else { release_coeff };
        self.lin_slope += (absample - self.lin_slope) * coeff;
        if self.lin_slope > 0.0 {
            gain = self.output_gain(self.lin_slope, rms);
        }
        *left *= gain * self.makeup;
        *right *= gain * self.makeup;
        self.meter_out = cmax(left.abs(), right.abs());
        self.meter_comp = gain;
    }
}

/// Calf's `simple_delay<N, float>` (`delay.h`): a ring of `N` samples, written at its position and read at a
/// fractional delay by linear interpolation between the sample `delay` back and the one before it (`get_interp`).
#[derive(Debug)]
pub struct SimpleDelay<const N: usize> {
    data: Box<[f32; N]>,
    pos: usize,
}

impl<const N: usize> Default for SimpleDelay<N> {
    fn default() -> Self {
        SimpleDelay { data: Box::new([0.0; N]), pos: 0 }
    }
}

impl<const N: usize> SimpleDelay<N> {
    /// `reset`: the ring to zero, the position to 0
    pub fn reset(&mut self) {
        self.data.fill(0.0);
        self.pos = 0;
    }

    /// `put`: one sample in, the position moves on
    #[inline]
    pub fn put(&mut self, x: f32) {
        self.data[self.pos] = x;
        self.pos = wrap_around::<N>(self.pos + 1);
    }

    /// `get_interp`: the sample `delay` back (`delay` < N) and the one before it, mixed by `udelay` (0..1)
    #[inline]
    pub fn get_interp(&self, delay: usize, udelay: f32) -> f32 {
        let ppos = wrap_around::<N>(self.pos + N - delay);
        let pppos = wrap_around::<N>(ppos + N - 1);
        let (a, b) = (self.data[ppos], self.data[pppos]);
        a + (b - a) * udelay
    }
}

/// `wrap_around<N>` (`buffer.h`): a position past the end of a ring of `N`, brought back once
#[inline]
pub fn wrap_around<const N: usize>(a: usize) -> usize {
    if a >= N { a - N } else { a }
}

/// Calf's `sine_table<int, n, multiplier>` (`primitives.h`): the `n + 1` points of `multiplier * sin(i * 2 pi / n)`,
/// each truncated to an integer (the last point is there for the interpolation at the top of the table).
pub fn sine_table(n: usize, multiplier: f64) -> Vec<i32> {
    (0..=n).map(|i| (multiplier * (((i as i32) * 2) as f64 * PI * (1.0 / n as f64)).sin()) as i32).collect()
}

/// The bands of Calf's `dsp::crossover` as the four-band units use it (`init(2, 4, sr)`)
pub const CROSSOVER_BANDS: usize = 4;

/// [`Biquad::process`] then [`Biquad::sanitize`] on two sections at once (one per channel), the input and output
/// rounded through f32 as the crossover does: the same operations in the same order on each lane, so the results are the
/// single sections' own
#[inline(always)]
fn biquad_pair(a: &mut Biquad, b: &mut Biquad, x: [f32; 2]) -> [f32; 2] {
    let sections = [&*a, &*b];
    let c = |get: fn(&Biquad) -> f64| [get(sections[0]), get(sections[1])];
    let (a0, a1, a2) = (c(|s| s.a0), c(|s| s.a1), c(|s| s.a2));
    let (b1, b2) = (c(|s| s.b1), c(|s| s.b2));
    let (w1, w2) = (c(|s| s.w1), c(|s| s.w2));
    let mut out = [0.0f32; 2];
    let mut n1 = [0.0f64; 2];
    let mut n2 = [0.0f64; 2];
    for l in 0..2 {
        let v = f64::from(x[l]);
        // not a normal number, or under 2^-24: zero
        let n = if v.abs() >= SMALL && v.abs() < f64::INFINITY { v } else { 0.0 };
        let (w1, w2) = (sanitize_d(w1[l]), sanitize_d(w2[l]));
        let tmp = n - w1 * b1[l] - w2 * b2[l];
        out[l] = (tmp * a0[l] + w1 * a1[l] + w2 * a2[l]) as f32;
        n1[l] = sanitize_d(tmp);
        n2[l] = sanitize_d(w1);
    }
    a.w1 = n1[0];
    a.w2 = n2[0];
    b.w1 = n1[1];
    b.w2 = n2[1];
    out
}

/// Calf's `dsp::crossover` (`audio_fx.cpp`) for two channels and four bands (the Multiband Compressor and Gate), or two
/// to four (the X-Over units: [`Crossover::with_bands`]). The split frequencies are set one at a time, each clamped between its neighbours (the
/// clamps read the values the other splits had at the time); the mode is 0 for LR2 (one section per split, Q 0.5),
/// 1 for LR4 (two sections, Q 0.707) and 2 for LR8 (four sections, Q 0.54 and 1.34). Each band is the low-pass of the split above it times the
/// high-pass of the split below it, per channel; `out[channel][band]` holds the last sample's bands.
#[derive(Clone, Copy, Debug)]
pub struct Crossover {
    /// The mode: 1 is LR4, 2 is LR8; -1 before the first setting
    mode: i32,
    srate: u32,
    /// The bands the crossover splits into (`init(2, bands, sr)`): 2 to 4
    bands: usize,
    freq: [f32; CROSSOVER_BANDS],
    /// Each band's level (`set_level`), a factor on the band's output; 1 until set
    level: [f32; CROSSOVER_BANDS],
    /// [channel][split][section]: the low-pass of a band, and the high-pass of the band above a split
    pub lp: [[[Biquad; 4]; CROSSOVER_BANDS]; 2],
    pub hp: [[[Biquad; 4]; CROSSOVER_BANDS]; 2],
    /// The output of each band, per channel
    pub out: [[f32; CROSSOVER_BANDS]; 2],
}

impl Crossover {
    /// Calf's constructor and `init(2, 4, sr)`: the splits at 1 Hz until they are set
    pub fn new(srate: u32) -> Crossover {
        Self::with_bands(srate, CROSSOVER_BANDS)
    }

    /// `init(2, bands, sr)` for 2 to 4 bands
    pub fn with_bands(srate: u32, bands: usize) -> Crossover {
        Crossover {
            mode: -1,
            srate,
            bands: bands.clamp(2, CROSSOVER_BANDS),
            freq: [1.0; CROSSOVER_BANDS],
            level: [1.0; CROSSOVER_BANDS],
            lp: [[[Biquad::default(); 4]; CROSSOVER_BANDS]; 2],
            hp: [[[Biquad::default(); 4]; CROSSOVER_BANDS]; 2],
            out: [[0.0; CROSSOVER_BANDS]; 2],
        }
    }

    /// `set_filter(b, f, force)`: the split `b` at `f` (clamped), its filters set; returns the frequency it has
    pub fn set_filter(&mut self, b: usize, f: f32, force: bool) -> f32 {
        let mut f = f;
        if b > 0 {
            f = cmax(self.freq[b - 1] * 1.1, f);
        }
        if b + 2 < self.bands {
            f = cmin(self.freq[b + 1] * 0.9, f);
        }
        f = cmax(10.0, cmin(20_000.0, f));
        if self.freq[b] == f && !force {
            return self.freq[b];
        }
        self.freq[b] = f;
        let q = match self.mode {
            1 => 0.707_106_812_373_096_5_f32,
            2 => 0.54_f32,
            _ => 0.5_f32,
        };
        let sr = self.srate as f32;
        for c in 0..2 {
            if c == 0 {
                self.lp[c][b][0].set_lp_rbj(f, q, sr, 1.0);
                self.hp[c][b][0].set_hp_rbj(f, q, sr, 1.0);
            } else {
                let (lp, hp) = (self.lp[c - 1][b][0], self.hp[c - 1][b][0]);
                self.lp[c][b][0].copy_coeffs(&lp);
                self.hp[c][b][0].copy_coeffs(&hp);
            }
            if self.mode > 1 {
                if c == 0 {
                    self.lp[c][b][1].set_lp_rbj(f, 1.34_f32, sr, 1.0);
                    self.hp[c][b][1].set_hp_rbj(f, 1.34_f32, sr, 1.0);
                } else {
                    let (lp, hp) = (self.lp[c - 1][b][1], self.hp[c - 1][b][1]);
                    self.lp[c][b][1].copy_coeffs(&lp);
                    self.hp[c][b][1].copy_coeffs(&hp);
                }
                let (lp0, hp0) = (self.lp[c][b][0], self.hp[c][b][0]);
                self.lp[c][b][2].copy_coeffs(&lp0);
                self.hp[c][b][2].copy_coeffs(&hp0);
                let (lp1, hp1) = (self.lp[c][b][1], self.hp[c][b][1]);
                self.lp[c][b][3].copy_coeffs(&lp1);
                self.hp[c][b][3].copy_coeffs(&hp1);
            } else {
                let (lp0, hp0) = (self.lp[c][b][0], self.hp[c][b][0]);
                self.lp[c][b][1].copy_coeffs(&lp0);
                self.hp[c][b][1].copy_coeffs(&hp0);
            }
        }
        self.freq[b]
    }

    /// `set_mode(m)`: a new mode re-sets the three splits
    pub fn set_mode(&mut self, m: i32) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        for i in 0..self.bands - 1 {
            let f = self.freq[i];
            self.set_filter(i, f, true);
        }
    }

    /// `set_level(b, l)`: the factor on band `b`'s output
    pub fn set_level(&mut self, b: usize, l: f32) {
        self.level[b] = l;
    }

    /// `process`: splits one stereo sample into the bands (`out`). The two channels run side by side (two lanes, the
    /// same arithmetic as [`Biquad::process`] followed by [`Biquad::sanitize`] on each)
    pub fn process(&mut self, data: [f32; 2]) {
        // `get_filter_count`: LR2 one section, LR4 two, LR8 four (the multiband units use LR4 and LR8 only)
        let count = match self.mode {
            2 => 4,
            1 => 2,
            _ => 1,
        };
        let [lp_l, lp_r] = &mut self.lp;
        let [hp_l, hp_r] = &mut self.hp;
        for b in 0..self.bands {
            let mut o = data;
            for f in 0..count {
                if b + 1 < self.bands {
                    o = biquad_pair(&mut lp_l[b][f], &mut lp_r[b][f], o);
                }
                if b >= 1 {
                    o = biquad_pair(&mut hp_l[b - 1][f], &mut hp_r[b - 1][f], o);
                }
            }
            // (the band's level: 1 for the units that never set it, which leaves the bits as they are)
            self.out[0][b] = o[0] * self.level[b];
            self.out[1][b] = o[1] * self.level[b];
        }
    }

    /// The states to zero (a new run); the settings stay
    pub fn clear_states(&mut self) {
        for f in self.lp.iter_mut().flatten().flatten().chain(self.hp.iter_mut().flatten().flatten()) {
            f.clear_state();
        }
    }
}

/// The stereo buffer length of Calf's `lookahead_limiter` for a rate, in floats, as the original sizes it (`srate *
/// 0.1 s * channels`, plus a frame: the most a 100 ms attack can need, with margin)
pub fn lookahead_capacity(srate: u32) -> usize {
    ((srate as f32 * (100.0f32 / 1000.0f32) * 2.0f32) as i32 + 2) as usize
}

/// `denormal(float &)` of `audio_fx.h`: a value is added to and taken back from 1e-18 in double, then stored as float
#[inline]
fn denormal_f(x: f32) -> f32 {
    let y = (f64::from(x) + 1e-18) as f32;
    (f64::from(y) - 1e-18) as f32
}

/// Calf's `dsp::lookahead_limiter` (`audio_fx.h`, `audio_fx.cpp`; by Christian Holschuh and Markus Schmidt), line by
/// line in its float and double steps: a stereo delay line of `attack` milliseconds (the buffer is sized at the rate
/// it is given), a ring of the gain steps still to come (`nextpos`: where each takes effect, `nextdelta`: its step),
/// and, with ASC, the memory of the peaks over the limit (their sum and count) for the release to walk toward the
/// average level. With `use_multi` (the Multiband Limiter's strips), the limit at each position of the delay line is
/// further multiplied by the coefficient the caller wrote there (`multi`, indexed by the same position), and the
/// coefficient is 1 otherwise. `buffer` and the ring are allocated by [`LookaheadLimiter::new`] for the largest rate
/// the unit will run at, so that a change of rate (the oversampling) does not allocate.
///
/// Departure: the buffer is never shorter than one stereo frame (the original would divide by zero for an attack
/// shorter than a frame at its rate; none of the units' settings reach that).
#[derive(Clone, Debug)]
pub struct LookaheadLimiter {
    pub limit: f32,
    attack: f32,
    release: f32,
    pub weight: f32,
    srate: u32,
    /// The gain now (a coefficient the output is multiplied with), and the highest attenuation since it was last read
    pub att: f32,
    att_max: f32,
    pos: i32,
    buffer_size: i32,
    delta: f32,
    pub use_multi: bool,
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
    /// The buffer is being filled: the output is silent until the first cycle through it is done
    sanitize: bool,
}

impl LookaheadLimiter {
    /// A limiter whose buffers hold the largest rate it will run at (`max_srate`), as `set_sample_rate` needs them
    pub fn new(max_srate: u32) -> LookaheadLimiter {
        let cap = lookahead_capacity(max_srate);
        LookaheadLimiter {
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
            use_multi: false,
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

    /// `set_sample_rate`: the buffers for `srate`, cleared as a fresh allocation is, then `reset`
    pub fn set_sample_rate(&mut self, srate: u32) {
        self.srate = srate;
        let n = lookahead_capacity(srate).min(self.buffer.len());
        self.buffer[..n].fill(0.0);
        self.nextdelta[..n].fill(0.0);
        self.nextpos[..n].fill(-1);
        self.reset();
    }

    /// `set_params(l, a, r, w, ar, arc)`: the limit (a linear factor), the attack and the release in milliseconds, the
    /// weight, ASC on or off and the ASC level (the change takes effect at the next `reset`, as the original's)
    pub fn set_params(&mut self, limit: f32, attack_ms: f32, release_ms: f32, weight: f32, asc: bool, asc_coeff: f32) {
        self.limit = limit;
        self.attack = attack_ms / 1000.0;
        self.release = release_ms / 1000.0;
        self.auto_release = asc;
        self.asc_coeff = asc_coeff;
        self.weight = weight;
    }

    /// The length of the delay line in floats (the stereo frames times two), as the attack and the rate give it
    pub fn buffer_size(&self) -> i32 {
        self.buffer_size
    }

    /// `reset`: the delay line is sized for the attack and cleared as it refills (the output is silent for a cycle),
    /// the gain is 1 and the ring is empty
    pub fn reset(&mut self) {
        let bs = (self.srate as f32 * self.attack * 2.0) as i32;
        self.buffer_size = (bs - bs % 2).max(2);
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
    pub fn reset_asc(&mut self) {
        self.asc = 0.0;
        self.asc_c = 0;
        self.asc_pos = self.pos;
        self.asc_changed = true;
    }

    /// The buffers cleared, for a reset of the sound (the panic command): the gain changes forgotten too
    pub fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.nextdelta.fill(0.0);
        self.nextpos.fill(-1);
        self.reset();
    }

    /// `get_rdelta(peak, limit, att, asc)`: the release step from the attenuation `att` (with ASC, toward the average
    /// level of the peaks when that is the steeper way back). The original's peak and limit arguments are unused
    fn get_rdelta(&mut self, att: f32, use_asc: bool) -> f32 {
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

    /// `process(left, right, multi_buffer)`: one sample of the stereo pair through the delay line, in place
    #[inline]
    pub fn process(&mut self, left: &mut f32, right: &mut f32, multi: &[f32]) {
        let bs = self.buffer_size;
        let ch = 2i32;
        let p = self.pos as usize;
        if self.sanitize {
            self.buffer[p] = 0.0;
            self.buffer[p + 1] = 0.0;
        } else {
            self.buffer[p] = *left;
            self.buffer[p + 1] = *right;
        }
        let mc = if self.use_multi { multi[p] } else { 1.0 };
        // the real limit at this position: the limit, the multiband coefficient, the weight
        let lim = self.limit * mc * self.weight;
        let peak = if left.abs() > right.abs() { left.abs() } else { right.abs() };
        if self.auto_release && peak > lim {
            self.asc += peak;
            self.asc_c += 1;
        }
        if peak > lim || mc < 1.0 {
            let att_needed = cmin(lim / peak, 1.0);
            let rdelta = self.get_rdelta(att_needed, false);
            let d = (lim / peak - self.att) / bs as f32 * ch as f32;
            if d < self.delta {
                // the more important step: all the stored ones are forgotten
                self.nextpos[0] = self.pos;
                self.nextpos[1] = -1;
                self.nextdelta[0] = rdelta;
                self.nextlen = 1;
                self.nextiter = 0;
                self.delta = d;
            } else {
                // walk the stored steps: is this peak more important than one of them?
                let mut found = false;
                let mut i = self.nextiter;
                while i < self.nextiter + self.nextlen {
                    let j = (i % bs) as usize;
                    let np = self.nextpos[j] as usize;
                    let mcj = if self.use_multi { multi[np] } else { 1.0 };
                    let pk = if self.buffer[np].abs() > self.buffer[np + 1].abs() {
                        self.buffer[np].abs()
                    } else {
                        self.buffer[np + 1].abs()
                    };
                    let steps = ((bs - self.nextpos[j] + self.pos) % bs) / ch;
                    let d2 = (lim / peak - (self.limit * mcj * self.weight) / pk) / steps as f32;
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
                    self.nextpos[((self.nextiter + self.nextlen) % bs) as usize] = self.pos;
                    self.nextdelta[((self.nextiter + self.nextlen) % bs) as usize] = rdelta;
                    self.nextpos[((self.nextiter + self.nextlen + 1) % bs) as usize] = -1;
                    self.nextlen += 1;
                }
            }
        }

        // the output is the sample that left the delay line, at the gain now
        let r = ((self.pos + ch) % bs) as usize;
        *left = self.buffer[r];
        *right = self.buffer[r + 1];
        let out_peak = if left.abs() > right.abs() { left.abs() } else { right.abs() };
        let mc_out = if self.use_multi { multi[r] } else { 1.0 };
        if self.pos == self.asc_pos && !self.asc_changed {
            self.asc_pos = -1;
        }
        if self.auto_release && self.asc_pos == -1 && out_peak > self.limit * self.weight * mc_out {
            self.asc -= out_peak;
            self.asc_c -= 1;
        }
        self.att += self.delta;
        *left *= self.att;
        *right *= self.att;
        if r as i32 == self.nextpos[self.nextiter as usize] {
            // a stored position is reached: the gain walks to its own step (or, with ASC, to the release)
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
                    let mcn = if self.use_multi { multi[np] } else { 1.0 };
                    let steps = ((bs + np_i - r as i32) % bs) / ch;
                    let d = ((self.limit * mcn * self.weight) / pk - self.att) / steps as f32;
                    if d < self.delta {
                        self.delta = d;
                    }
                }
            } else {
                self.delta = self.nextdelta[self.nextiter as usize];
                self.att = (self.limit * self.weight * mc_out) / out_peak;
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
        *left = denormal_f(*left);
        *right = denormal_f(*right);
        self.att_max = if self.att < self.att_max { self.att } else { self.att_max };
        self.pos = (self.pos + ch) % bs;
        if self.sanitize && self.pos == 0 {
            self.sanitize = false;
        }
        self.asc_changed = false;
    }

    /// `get_attenuation`: the highest attenuation since the last call (1 if none), then the meter starts again
    pub fn get_attenuation(&mut self) -> f32 {
        let a = self.att_max;
        self.att_max = 1.0;
        a
    }

    /// `get_asc`: whether the ASC release became active since the last call
    pub fn get_asc(&mut self) -> bool {
        if !self.asc_active {
            return false;
        }
        self.asc_active = false;
        true
    }
}

// ---- the biquad filters of `biquad.h` and `audio_fx.cpp` (the filter module) and the ramps of `inertia.h` ----------

/// `biquad_coeffs` (`biquad.h`): the five coefficients, in double. A new set is the identity (`set_null`).
#[derive(Clone, Copy, Debug)]
pub struct BiquadCoeffs {
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
    pub b1: f64,
    pub b2: f64,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        BiquadCoeffs { a0: 1.0, a1: 0.0, a2: 0.0, b1: 0.0, b2: 0.0 }
    }
}

impl BiquadCoeffs {
    /// `set_bilinear_direct`: the coefficients as given
    pub fn set_bilinear_direct(&mut self, a0: f64, a1: f64, a2: f64, b1: f64, b2: f64) {
        self.a0 = a0;
        self.a1 = a1;
        self.a2 = a2;
        self.b1 = b1;
        self.b2 = b2;
    }

    /// `set_bilinear`: the analog prototype's numerator and denominator, bilinear-transformed
    fn set_bilinear(&mut self, aa0: f64, aa1: f64, aa2: f64, ab0: f64, ab1: f64, ab2: f64) {
        let q = 1.0 / (ab0 + ab1 + ab2);
        self.a0 = (aa0 + aa1 + aa2) * q;
        self.a1 = 2.0 * (aa0 - aa2) * q;
        self.a2 = (aa0 - aa1 + aa2) * q;
        self.b1 = 2.0 * (ab0 - ab2) * q;
        self.b2 = (ab0 - ab1 + ab2) * q;
    }

    /// `set_lp_rbj(fc, q, sr, gain)` (the float arguments Calf takes)
    pub fn set_lp_rbj(&mut self, fc: f32, q: f32, sr: f32, gain: f32) {
        let omega = 2.0 * PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / f64::from(2.0f32 * q);
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = f64::from(gain) * inv * (1.0 - cs) * 0.5;
        self.a2 = self.a0;
        self.a1 = self.a0 + self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_hp_rbj(fc, q, esr, gain)` (the float arguments Calf takes)
    pub fn set_hp_rbj(&mut self, fc: f32, q: f32, esr: f32, gain: f32) {
        let omega = 2.0 * PI * f64::from(fc) / f64::from(esr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / f64::from(2.0f32 * q);
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = f64::from(gain) * inv * (1.0 + cs) / 2.0;
        self.a1 = -2.0 * self.a0;
        self.a2 = self.a0;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_bp_rbj(fc, q, esr, gain)` (double arguments: the original passes the Q unrounded)
    pub fn set_bp_rbj(&mut self, fc: f64, q: f64, esr: f64, gain: f64) {
        let omega = 2.0 * PI * fc / esr;
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = gain * inv * alpha;
        self.a1 = 0.0;
        self.a2 = -gain * inv * alpha;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_br_rbj(fc, q, esr, gain)` (double arguments)
    pub fn set_br_rbj(&mut self, fc: f64, q: f64, esr: f64, gain: f64) {
        let omega = 2.0 * PI * fc / esr;
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = gain * inv;
        self.a1 = -gain * inv * 2.0 * cs;
        self.a2 = gain * inv;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }

    /// `set_allpass(freq, pole_r, sr)`: Calf's own, the bilinear transform of a second-order all-pass, with the
    /// frequency held under 0.49 sr (`prewarp`)
    pub fn set_allpass(&mut self, freq: f32, pole_r: f32, sr: f32) {
        let mut f = freq;
        if f64::from(f) > f64::from(sr) * 0.49 {
            f = (f64::from(sr) * 0.49) as f32;
        }
        let a = (PI * f64::from(f) / f64::from(sr)).tan();
        let q = f64::from(pole_r);
        self.set_bilinear(a * a + q * q, -2.0 * a, 1.0, a * a + q * q, 2.0 * a, 1.0);
    }

    /// `freq_gain(freq, sr)`: |H(z)| at `freq`, as the original computes it (the frequency rounded to float first)
    pub fn freq_gain(&self, freq: f32, sr: f32) -> f32 {
        let w = f64::from((f64::from(freq) * (2.0 * PI / f64::from(sr))) as f32);
        // z = 1 / exp(j w) = exp(-j w)
        let z = (w.cos(), -w.sin());
        let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
        let z2 = mul(z, z);
        let num = (self.a0 + self.a1 * z.0 + self.a2 * z2.0, self.a1 * z.1 + self.a2 * z2.1);
        let den = (1.0 + self.b1 * z.0 + self.b2 * z2.0, self.b1 * z.1 + self.b2 * z2.1);
        let d = den.0 * den.0 + den.1 * den.1;
        let h = mul(num, (den.0 / d, -den.1 / d));
        (h.0 * h.0 + h.1 * h.1).sqrt() as f32
    }
}

/// `biquad_d1` (`biquad.h`): the coefficients and the direct form I states (four variables), in double
#[derive(Clone, Copy, Debug, Default)]
pub struct BiquadD1 {
    pub c: BiquadCoeffs,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl BiquadD1 {
    /// `process(in)`: one sample, the states moved
    #[inline]
    pub fn process(&mut self, input: f64) -> f64 {
        let c = self.c;
        let out = input * c.a0 + self.x1 * c.a1 + self.x2 * c.a2 - self.y1 * c.b1 - self.y2 * c.b2;
        self.x2 = self.x1;
        self.y2 = self.y1;
        self.x1 = input;
        self.y1 = out;
        out
    }

    /// `sanitize`: the states cleaned of the values under 2^-24
    pub fn sanitize(&mut self) {
        self.x1 = sanitize_d(self.x1);
        self.y1 = sanitize_d(self.y1);
        self.x2 = sanitize_d(self.x2);
        self.y2 = sanitize_d(self.y2);
    }

    /// `reset`: the states to zero
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
        self.x2 = 0.0;
        self.y2 = 0.0;
    }
}

/// Calf's `biquad_filter_module` (`audio_fx.h`, `audio_fx.cpp`): one of the 13 filter types, as 1 to 3 sections (order)
/// of one set of coefficients per side. Calf's mode numbers: 0 to 2 low-pass (12, 24, 36 dB/oct), 3 to 5 high-pass,
/// 6 to 8 band-pass (6, 12, 18), 9 to 11 band-reject, 12 all-pass.
#[derive(Clone, Copy, Debug)]
pub struct BiquadFilter {
    order: usize,
    left: [BiquadD1; 3],
    right: [BiquadD1; 3],
}

impl Default for BiquadFilter {
    fn default() -> Self {
        BiquadFilter { order: 0, left: [BiquadD1::default(); 3], right: [BiquadD1::default(); 3] }
    }
}

impl BiquadFilter {
    /// `calculate_filter(freq, q, mode, gain)` at sample rate `srate`: the coefficients of the mode's sections
    pub fn calculate_filter(&mut self, freq: f32, q: f32, mode: usize, srate: u32, gain: f32) {
        let sr = srate as f32;
        let mut c = BiquadCoeffs::default();
        self.order = match mode {
            0..=2 => {
                let order = mode + 1;
                c.set_lp_rbj(freq, root_q(q, order), sr, gain);
                order
            }
            3..=5 => {
                let order = mode - 2;
                c.set_hp_rbj(freq, root_q(q, order), sr, gain);
                order
            }
            6..=8 => {
                let order = mode - 5;
                c.set_bp_rbj(f64::from(freq), f64::from(q).powf(1.0 / order as f64), f64::from(srate), f64::from(gain));
                order
            }
            9..=11 => {
                let order = mode - 8;
                c.set_br_rbj(f64::from(freq), order as f64 * 0.1 * f64::from(q), f64::from(srate), f64::from(gain));
                order
            }
            _ => {
                c.set_allpass(freq, 1.0, sr);
                3
            }
        };
        for i in 0..self.order {
            self.left[i].c = c;
            self.right[i].c = c;
        }
    }

    /// `filter_activate`: the states of the sections to zero
    pub fn reset(&mut self) {
        for i in 0..self.order {
            self.left[i].reset();
            self.right[i].reset();
        }
    }

    /// `process_channel` for one sample of one side: the input times `lvl_in`, through the sections in series, the
    /// result as a float, times `lvl_out`. The states are cleaned by [`BiquadFilter::sanitize`] at the end of a run
    #[inline]
    pub fn process(&mut self, side: usize, input: f32, lvl_in: f32, lvl_out: f32) -> f32 {
        let sections = if side == 0 { &mut self.left } else { &mut self.right };
        let mut v = f64::from(input * lvl_in);
        for s in sections[..self.order].iter_mut() {
            v = s.process(v);
        }
        (v as f32) * lvl_out
    }

    /// `sanitize` of the sections of both sides (the original does it at the end of each run of samples)
    pub fn sanitize(&mut self) {
        for i in 0..self.order {
            self.left[i].sanitize();
            self.right[i].sanitize();
        }
    }

    /// The sections' states of `other` (the sound a replacing instance takes over), with its coefficients
    pub fn take_states(&mut self, other: &BiquadFilter) {
        self.left = other.left;
        self.right = other.right;
    }
}

/// `pow(q, 1.0 / order)` rounded to float, as the original's float parameter takes it
fn root_q(q: f32, order: usize) -> f32 {
    f64::from(q).powf(1.0 / order as f64) as f32
}

/// `exponential_ramp` with `inertia<>` (`inertia.h`): a value that moves to each new target over `len` steps, each step
/// a constant factor, in float as the original computes it
#[derive(Clone, Copy, Debug)]
pub struct ExpInertia {
    pub value: f32,
    old: f32,
    count: u32,
    len: i32,
    root: f32,
    delta: f32,
}

impl ExpInertia {
    /// A new inertia of ramp length `len`, at `init` (the value and the target)
    pub fn new(len: i32, init: f32) -> Self {
        ExpInertia { value: init, old: init, count: 0, len, root: 1.0 / len as f32, delta: 1.0 }
    }

    /// `set_length`: the length of the next ramps (the one under way keeps its count)
    pub fn set_length(&mut self, len: i32) {
        self.len = len;
        self.root = 1.0 / len as f32;
    }

    pub fn length(&self) -> i32 {
        self.len
    }

    /// `set_now(value)`: the value and the target at once, no ramp
    pub fn set_now(&mut self, value: f32) {
        self.value = value;
        self.old = value;
        self.count = 0;
    }

    /// `set_inertia(source)`: a new target starts a ramp from the value there is now
    pub fn set_inertia(&mut self, source: f32) {
        if source != self.old {
            self.delta = (source / self.value).powf(self.root);
            self.count = self.len as u32;
            self.old = source;
        }
    }

    /// `step`: one step of the ramp under way (the value lands on the target when it ends)
    pub fn step(&mut self) {
        if self.count > 0 {
            self.value *= self.delta;
            self.count -= 1;
            if self.count == 0 {
                self.value = self.old;
            }
        }
    }

    /// `active`: whether a ramp is under way
    pub fn active(&self) -> bool {
        self.count > 0
    }
}

/// `once_per_n` (`inertia.h`): a countdown of `frequency` samples that says when it has run out
#[derive(Clone, Copy, Debug)]
pub struct OncePerN {
    frequency: u32,
    left: u32,
}

impl OncePerN {
    pub fn new(frequency: u32) -> Self {
        OncePerN { frequency, left: frequency }
    }

    /// `start`: the countdown from the beginning
    pub fn start(&mut self) {
        self.left = self.frequency;
    }

    /// `get(desired)`: how many of `desired` samples may go before the countdown ends (it is taken from the countdown)
    pub fn get(&mut self, desired: u32) -> u32 {
        if desired > self.left {
            let d = self.left;
            self.left = 0;
            d
        } else {
            self.left -= desired;
            desired
        }
    }

    /// `elapsed`: whether the countdown has run out (it starts again when it has)
    pub fn elapsed(&mut self) -> bool {
        if self.left == 0 {
            self.left = self.frequency;
            true
        } else {
            false
        }
    }
}

impl GainSmoothing {
    /// Calf's `gain_smoothing` with a ramp of `len` samples (its `set_sample_rate` makes it sr/100: the delay units
    /// keep that length, the modulation effects' 64 is the default above)
    pub fn with_len(len: u32) -> GainSmoothing {
        GainSmoothing { value: 0.0, old: 0.0, count: 0, len, mul: 1.0f32 / len as f32, delta: 0.0 }
    }
}

/// Calf's `dsp::overlap_window` (`audio_fx.h`): a window that ramps up over the first half of its active samples,
/// holds, and ramps down over the last half, then starts again; the reverse delay reads its line through one. As the
/// original: `set_coef` (a window of `t` of `full` samples) does nothing when the active part is not shorter than the
/// whole, and `get` is one sample of the window, the value of a window that has finished is its start again.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverlapWindow {
    val: f32,
    step: f32,
    acc: f32,
    active: u32,
    full: u32,
    counter: u32,
}

impl OverlapWindow {
    /// `set_coef(t, full_samples)`: the active part is `t` of the whole
    pub fn set_coef(&mut self, t: f32, full: u32) {
        self.set_full(0.0, full, (t * full as f32) as u32);
    }

    /// `set_full(min_val, full_samples, active_samples)`: false, and nothing changes, when the active part is not
    /// shorter than the whole
    pub fn set_full(&mut self, min_val: f32, full: u32, active: u32) -> bool {
        if active >= full {
            return false;
        }
        self.acc = min_val;
        self.val = min_val;
        self.full = full;
        self.active = active;
        self.counter = 0;
        // (a float divided by the unsigned half: 0 gives an infinite step, as the original's)
        self.step = (1.0 - min_val) / ((active / 2) as f32);
        true
    }

    /// `get()`: the window's value for the next sample
    #[inline]
    pub fn get(&mut self) -> f32 {
        let half = self.active / 2;
        if self.counter < half {
            self.acc += self.step;
            self.counter += 1;
            self.acc
        } else if self.counter >= half && self.counter <= self.full - half {
            self.counter += 1;
            1.0
        } else if self.counter > self.full - half && self.counter < self.full {
            self.acc -= self.step;
            self.counter += 1;
            self.acc
        } else if self.counter >= self.full {
            let ret = self.acc;
            self.acc = self.val;
            self.counter = 0;
            ret
        } else {
            1.0
        }
    }
}

/// `set_bp_rbj(fc, q, esr, gain)` (`biquad.h`, `biquad_coeffs`) for the two-pole sections of [`Biquad`]: the band-pass of
/// Robert Bristow-Johnson's, in double, as the original computes it (the gain at `esr / 2`)
impl Biquad {
    pub fn set_bp_rbj(&mut self, fc: f64, q: f64, esr: f64, gain: f64) {
        let omega = 2.0 * PI * fc / esr;
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        self.a0 = gain * inv * alpha;
        self.a1 = 0.0;
        self.a2 = -gain * inv * alpha;
        self.b1 = -2.0 * cs * inv;
        self.b2 = (1.0 - alpha) * inv;
    }
}
