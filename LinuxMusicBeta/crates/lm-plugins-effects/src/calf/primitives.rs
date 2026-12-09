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
}

impl Vumeter {
    /// `set_falloff(time_20db, sample_rate)`: the meter falls 20 dB in `time_20db` seconds (0.3 s if not positive)
    pub fn new(time_20db: f64, sample_rate: f64) -> Vumeter {
        let time = if time_20db <= 0.0 { 0.3 } else { time_20db };
        let falloff = 0.1f64.powf(1.0 / (sample_rate * time)) as f32;
        Vumeter { level: 0.0, falloff, clip: 0.0, clip_falloff: falloff, count_over: 0 }
    }

    /// `process`: one sample into the peak and the clip count
    #[inline]
    pub fn process(&mut self, value: f32) {
        let v = value.abs();
        self.level = if self.level < v { v } else { self.level };
        if self.level > 1.0 {
            self.count_over += 1;
        } else {
            self.count_over = 0;
        }
        if self.count_over >= 3 {
            self.clip = 1.0;
        }
    }

    /// `fall`: the level and the clip light age by `len` samples
    pub fn fall(&mut self, len: usize) {
        self.level = sanitize_f((f64::from(self.level) * f64::from(self.falloff).powf(len as f64)) as f32);
        self.clip = sanitize_f((f64::from(self.clip) * f64::from(self.clip_falloff).powf(len as f64)) as f32);
    }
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
    pub srate: u32,
}

impl Default for TapDistortion {
    fn default() -> Self {
        TapDistortion {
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
