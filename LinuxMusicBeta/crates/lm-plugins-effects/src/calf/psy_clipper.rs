//! Calf PsyClipper: a clipper that shapes its distortion under the signal's own spectrum, so that the distortion hides
//! under loud parts of the sound. Ported from Calf's `PsyClipper` (`modules_dist.cpp`, `psyclipper_audio_module`, and
//! the clipper itself, `shaping_clipper.cpp` with `calf/shaping_clipper.h`, by Jason Jang; the parameters from the
//! `psyclipper` port table of `metadata.cpp`; the FFT stands in for the one in `pffft.c`, see below).
//!
//! Signal path. Each side is alike, with its own clipper. The input times Input Gain goes into a buffer of a quarter
//! of the clipper's frame (the overlap, `size / 4` samples: 64 at 48 kHz). Each full buffer is a run of the clipper,
//! over the last `size` samples (a Hann window, the spectrum by FFT, the mask of the psychoacoustic masking: the
//! spectrum spread on the bark-like tent curve of `generate_spread_table`, divided by the Protection curve in dB, which
//! is interpolated between the eight Protection points, with 0 Hz and 20 kHz at the ends). The clipper then runs
//! Iterations rounds: each clips the windowed frame to the Clip Level (the distortion is what goes over it), takes the
//! distortion's spectrum, limits every bin to the mask (a bin may not be louder than the mask allows), and returns to
//! the time domain; after a round the mask is raised so that the peak reaches the Clip Level, the faster as Adaptive
//! Distortion is higher. The distortion of the frame is overlapped and added (four times, the Hann squared, scaled by
//! 1/1.5), and what comes out is the input delayed by the frame's length, with the distortion added: the output is the
//! input, delayed, plus the clipping distortion of the last quarter frame (or only that distortion when Hear Difference
//! is on). Output then goes through Auto-level (divided by the Clip Level, when it is on) and Output Gain.
//!
//! Latency: the output of a sample comes out one frame later (the clipper's `size` samples: 256 at 48 kHz, 512 up to
//! 100 kHz, 1024 above): the port reports that to the host (Calf reports none). The reference renders the same delay,
//! so the A/B compares them as they are.
//!
//! The frame size and the psychoacoustic bins follow the rate as the original does: a frame of 256 up to 50 kHz, 512 up
//! to 100 kHz, 1024 above, and the mask over half the bins up to 50 kHz, a quarter up to 100 kHz, an eighth above (the
//! bins above are copies of the spectrum, Calf's shortcut for the ultrasonic).
//!
//! LOW LATENCY (`lowLatency`, off by default; off is the sound above, bit for bit): the clipper's frame is half as
//! long (128 samples at 48 kHz, an overlap of 32: a latency of 128 samples, 2.67 ms, not 256) and the rounds are at
//! most `LOW_LATENCY_ITERATIONS` (8, not 10 by default: a peak reaches the Clip Level within 4 %). The mask has half the frequency resolution (a bin is 375 Hz wide at 48 kHz, not
//! 187), so the protection under the low-mids follows the spectrum less closely, and the clipper's rounds reach the
//! Clip Level less exactly (numbers in docs/analogicos.md).
//!
//! The FFT. Calf's `shaping_clipper` calls PFFFT (`pffft.c`, the real transform, ordered output: the DC and the Nyquist
//! bin first, then the complex bins). This port computes the same real transform with its own radix-2 butterflies, in
//! f32 as PFFFT does, and the same ordered layout and scaling (the backward transform is unnormalized, and the clipper
//! divides by the size). Departure: PFFFT's SIMD passes (four lanes, its own radix-4 order) are not reproduced; the
//! rounding of the transform therefore differs in its last bits. The A/B test measures what that does (see the test).
//!
//! Departures from the original, and why:
//! - Calf's Bypass is not ported (the rack bypasses).
//! - Calf's `last_margin_shift` is not initialised in the original (a read before the first frame): it starts at 1,
//!   the value of "no margin reduction". It is a meter only, and the audio does not read it.
//! - Calf's `process` adds the offset to the sample count before it falls the meters: with the offset at 0 (the only
//!   offset a host gives) that is the count of the block, which is what the port falls.
//!
//! Meters (the live frame): the levels of Input L, Input R, Output L and Output R (after Input Gain, and after the
//! Output Gain and Auto-level), falling 20 dB a second, the four clip lights (three samples over 0 dBFS, fading), and
//! the Protection Margin Reduction (the inverse of the largest of the two clippers' margin shifts, a reverse of the
//! gain the mask was raised by; Calf's own `margin_shift` meter). The live frame is nine little-endian `f32`: the four
//! levels, the four clip lights (0 or 1), the margin reduction; the order of Calf's outputs.
//!
//! Calf's copyright (the sources `shaping_clipper.cpp`, `calf/shaping_clipper.h` and `modules_dist.cpp`): Copyright
//! (C) 2014-2021 Jason Jang (the clipper), and Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald
//! Johansen and others (the module); PFFFT (Copyright (c) 2013 Julien Pommier, BSD-style) is not copied: this port
//! reproduces its output layout and scaling only. LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Vumeter, cmax, cmin};
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};
use crate::low_latency;

pub const ID: &str = "calf-psyclipper";

/// The knobs, in the order of the schema's params (Calf's parameter order, without the bypass and the meters)
const LEVEL_IN: usize = 0;
const LEVEL_OUT: usize = 1;
const CLIP_LEVEL: usize = 2;
const DIFF_ONLY: usize = 3;
const ADAPTIVE: usize = 4;
const ITERATIONS: usize = 5;
const AUTO_LEVEL: usize = 6;
/// The first of the eight Protection points (125 Hz); they follow in order up to 16 kHz
const PROTECTION: usize = 7;
/// The most rounds of the clipper in the low latency mode
pub const LOW_LATENCY_ITERATIONS: i32 = 8;
const KEYS: [&str; 15] = [
    "level_in",
    "level_out",
    "clip_level",
    "diff_only",
    "adaptive_distortion",
    "iterations",
    "auto_level",
    "protection125",
    "protection250",
    "protection500",
    "protection1000",
    "protection2000",
    "protection4000",
    "protection8000",
    "protection16000",
];

/// The Protection points' frequencies (Hz), and their defaults (dB) from `metadata.cpp`
const PROTECTION_HZ: [i32; 8] = [125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const PROTECTION_DEFAULTS: [f32; 8] = [14.0, 16.0, 18.0, 20.0, 20.0, 20.0, 15.0, 5.0];

/// The live frame: nine `f32`, see the header
const FRAME_BYTES: usize = 36;

/// Calf's `margin_curve` defaults, as the clipper's constructor sets them (the module overwrites them at once)
const DEFAULT_CURVE: [(i32, i32); 10] = [
    (0, 14),
    (125, 14),
    (250, 16),
    (500, 18),
    (1000, 20),
    (2000, 20),
    (4000, 20),
    (8000, 15),
    (16000, 5),
    (20000, -10),
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-psyclipper.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The output is the input, delayed, plus the distortion, scaled by Output Gain and divided by the Clip Level when
    // Auto-level is on (down to 1/16): the largest of the inputs (Input Gain 64, full scale) reaches a few thousand
    // there, and the contract suite's sweeps give the clipper's rounds room (measured below the bound)
    // (the low latency mode is another frame: the unit is built again and the old memory is not carried over)
    tests: TestHints { max_level: 64.0 * 64.0 * 16.0 * 4.0, no_adopt: &["lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut node = NodeSchema::new("plugin:calf-psyclipper", 2)
        .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[CLIP_LEVEL], 0.0625, 1.0, 1.0).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[DIFF_ONLY], 0.0, 1.0, 0.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[ADAPTIVE], 0.0, 1.0, 0.5))
        .param(ParamSpec::new(KEYS[ITERATIONS], 0.0, 20.0, 10.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[AUTO_LEVEL], 0.0, 1.0, 1.0).scale(Scale::Stepped));
    for (key, def) in KEYS[PROTECTION..].iter().zip(PROTECTION_DEFAULTS) {
        node = node.param(ParamSpec::new(key, -10.0, 20.0, f64::from(def)).scale(Scale::Stepped));
    }
    vec![node.field(low_latency::field()).upgrade(1, low_latency::upgrade)]
}

/// The FFT of one size: the real transform in PFFFT's ordered layout (the DC bin's real part, the Nyquist bin's real
/// part, then the bins 1 to size/2 - 1 as re, im pairs), unnormalized both ways, in f32. It is a complex radix-2 FFT of
/// half the size, with the usual split of the real input.
struct RealFft {
    /// Half of the real transform's size: the complex transform's size
    m: usize,
    /// The bit reversal of the complex transform's indices
    bitrev: Vec<usize>,
    /// e^(-2 pi i k / m) for k below m / 2, and e^(-2 pi i k / n) for k below m (the split's twiddles)
    split_re: Vec<f32>,
    split_im: Vec<f32>,
    /// the twiddles of each stage one after the other (contiguous per stage); the inverse's imaginary part negated
    stage_re: Vec<f32>,
    stage_im: Vec<f32>,
    stage_im_inv: Vec<f32>,
    /// The complex work buffers
    re: Vec<f32>,
    im: Vec<f32>,
}

impl RealFft {
    fn new(n: usize) -> RealFft {
        assert!(n.is_power_of_two() && n >= 4);
        let m = n / 2;
        let bits = m.trailing_zeros();
        let bitrev = (0..m).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect::<Vec<_>>();
        let angle = |k: usize, of: usize| -2.0 * std::f64::consts::PI * k as f64 / of as f64;
        let tw_re: Vec<f32> = (0..m / 2).map(|k| angle(k, m).cos() as f32).collect();
        let tw_im: Vec<f32> = (0..m / 2).map(|k| angle(k, m).sin() as f32).collect();
        let split_re = (0..m).map(|k| angle(k, n).cos() as f32).collect();
        let split_im = (0..m).map(|k| angle(k, n).sin() as f32).collect();
        let (mut stage_re, mut stage_im, mut stage_im_inv) = (Vec::new(), Vec::new(), Vec::new());
        let mut len = 2;
        while len <= m {
            let step = m / len;
            for k in 0..len / 2 {
                stage_re.push(tw_re[k * step]);
                stage_im.push(tw_im[k * step]);
                stage_im_inv.push(-tw_im[k * step]);
            }
            len <<= 1;
        }
        RealFft {
            m,
            bitrev,
            split_re,
            split_im,
            stage_re,
            stage_im,
            stage_im_inv,
            re: vec![0.0; m],
            im: vec![0.0; m],
        }
    }

    /// The complex radix-2 transform of `re`/`im` in place: forward with e^(-i), or inverse (unnormalized) with e^(+i)
    fn butterflies(&mut self, inverse: bool) {
        let m = self.m;
        // the first two stages together, in groups of four: the twiddles of the first stage are 1, and the first of
        // the second stage is 1 too, so those products are skipped (x * 1 and x * 0 give the same sums)
        let (w1r, w1i) = (self.stage_re[2], if inverse { self.stage_im_inv[2] } else { self.stage_im[2] });
        for (re, im) in self.re.chunks_exact_mut(4).zip(self.im.chunks_exact_mut(4)) {
            let (r0, i0, r1, i1) = (re[0] + re[1], im[0] + im[1], re[0] - re[1], im[0] - im[1]);
            let (r2, i2, r3, i3) = (re[2] + re[3], im[2] + im[3], re[2] - re[3], im[2] - im[3]);
            let tr = w1r * r3 - w1i * i3;
            let ti = w1r * i3 + w1i * r3;
            re[0] = r0 + r2;
            im[0] = i0 + i2;
            re[2] = r0 - r2;
            im[2] = i0 - i2;
            re[1] = r1 + tr;
            im[1] = i1 + ti;
            re[3] = r1 - tr;
            im[3] = i1 - ti;
        }
        let mut len = 8;
        let mut at = 3;
        while len <= m {
            let half = len / 2;
            let wr = &self.stage_re[at..at + half];
            let wi = if inverse { &self.stage_im_inv[at..at + half] } else { &self.stage_im[at..at + half] };
            for (re, im) in self.re.chunks_exact_mut(len).zip(self.im.chunks_exact_mut(len)) {
                let (ar, br) = re.split_at_mut(half);
                let (ai, bi) = im.split_at_mut(half);
                let lanes = ar
                    .chunks_exact_mut(4)
                    .zip(br.chunks_exact_mut(4))
                    .zip(ai.chunks_exact_mut(4).zip(bi.chunks_exact_mut(4)))
                    .zip(wr.chunks_exact(4).zip(wi.chunks_exact(4)));
                for (((ar, br), (ai, bi)), (wr, wi)) in lanes {
                    for k in 0..4 {
                        let tr = wr[k] * br[k] - wi[k] * bi[k];
                        let ti = wr[k] * bi[k] + wi[k] * br[k];
                        let (xr, xi) = (ar[k], ai[k]);
                        br[k] = xr - tr;
                        bi[k] = xi - ti;
                        ar[k] = xr + tr;
                        ai[k] = xi + ti;
                    }
                }
            }
            at += half;
            len <<= 1;
        }
    }

    fn forward(&mut self, x: &[f32], out: &mut [f32]) {
        let m = self.m;
        // the input's even samples are the real parts, its odd samples the imaginary parts of a complex sequence
        for j in 0..m {
            self.re[self.bitrev[j]] = x[2 * j];
            self.im[self.bitrev[j]] = x[2 * j + 1];
        }
        self.butterflies(false);
        // the DC and the Nyquist bins are real: from the complex bin 0
        let (r0, i0) = (self.re[0], self.im[0]);
        out[0] = r0 + i0;
        out[1] = r0 - i0;
        let (re, im) = (&self.re[1..m], &self.im[1..m]);
        let split = self.split_re[1..m].iter().zip(&self.split_im[1..m]);
        let bins = out[2..2 * m].chunks_exact_mut(2);
        let mirrored = re.iter().rev().zip(im.iter().rev());
        for (((out, (&ar, &ai)), (&br, &bi)), (&wr, &wi)) in bins.zip(re.iter().zip(im)).zip(mirrored).zip(split) {
            // E = (Z_k + conj(Z_{m-k})) / 2 and D = (Z_k - conj(Z_{m-k})) / 2, the spectra of the two halves
            let er = (ar + br) * 0.5;
            let ei = (ai - bi) * 0.5;
            let dr = (ar - br) * 0.5;
            let di = (ai + bi) * 0.5;
            // O = D / i
            let or = di;
            let oi = -dr;
            out[0] = er + (wr * or - wi * oi);
            out[1] = ei + (wr * oi + wi * or);
        }
    }

    /// The backward transform of the ordered spectrum `spec` into `out`: `n` times the signal (unnormalized, as
    /// PFFFT's backward is; the caller divides by the size)
    fn backward(&mut self, spec: &[f32], out: &mut [f32]) {
        let m = self.m;
        // X_k for k in 0..=m: X_0 and X_m are real. The first bin (k = 0, with X_m): the same arithmetic as the rest
        {
            let (ar, ai) = (spec[0], 0.0f32);
            let (br, bi) = (spec[1], -0.0f32);
            let (er, ei, dr, di) = (ar + br, ai + bi, ar - br, ai - bi);
            let (wr, wi) = (self.split_re[0], -self.split_im[0]);
            let or = dr * wr - di * wi;
            let oi = dr * wi + di * wr;
            self.re[self.bitrev[0]] = er - oi;
            self.im[self.bitrev[0]] = ei + or;
        }
        for k in 1..m {
            let (ar, ai) = (spec[2 * k], spec[2 * k + 1]);
            // conj(X_{m-k})
            let (br, bi) = (spec[2 * (m - k)], -spec[2 * (m - k) + 1]);
            let er = ar + br;
            let ei = ai + bi;
            let dr = ar - br;
            let di = ai - bi;
            // O = D * e^(+i 2 pi k / n)
            let (wr, wi) = (self.split_re[k], -self.split_im[k]);
            let or = dr * wr - di * wi;
            let oi = dr * wi + di * wr;
            // Z = E + i O
            self.re[self.bitrev[k]] = er - oi;
            self.im[self.bitrev[k]] = ei + or;
        }
        self.butterflies(true);
        for j in 0..m {
            out[2 * j] = self.re[j];
            out[2 * j + 1] = self.im[j];
        }
    }
}

/// `hypotf` through double precision: the squares are exact in f64, the root is correct to within a double rounding (the same f32 in every case tried),
/// and it vectorizes
#[inline]
fn hypot(re: f32, im: f32) -> f32 {
    let (re, im) = (f64::from(re), f64::from(im));
    (re * re + im * im).sqrt() as f32
}

/// The frequency of bin `j` in Calf's float arithmetic: `j * sample_rate / size`
fn bin_hz_f(j: usize, sample_rate: f32, size: usize) -> f32 {
    (j as f32 * sample_rate) / size as f32
}

/// Calf's `shaping_clipper` (`calf/shaping_clipper.h`, `shaping_clipper.cpp`): one side of the clipper. The fields are
/// Calf's members, in the same float and double steps as the original (the comments say where a double is used).
struct Shaper {
    size: usize,
    overlap: usize,
    num_psy_bins: usize,
    sample_rate: f32,
    fft: RealFft,
    clip_level: f32,
    /// Calf keeps the iteration count as a float
    iterations: f32,
    adaptive_distortion_strength: f32,
    /// the unwindowed input of the last `size` samples, and the distortion overlapped and added
    in_frame: Vec<f32>,
    out_dist_frame: Vec<f32>,
    margin_curve: Vec<f32>,
    window: Vec<f32>,
    inv_window: Vec<f32>,
    spread_table: Vec<f32>,
    spread_table_index: Vec<usize>,
    spread_table_range: Vec<(i32, i32)>,
    /// the frame's work: windowed, the distortion, its spectrum, the mask curve
    windowed: Vec<f32>,
    /// the clip level times the window, per sample of the frame
    limit: Vec<f32>,
    clipping_delta: Vec<f32>,
    spectrum: Vec<f32>,
    mask: Vec<f32>,
}

impl Shaper {
    /// `shaping_clipper(sample_rate, fft_size, clip_level)`, with the default margin curve
    fn new(sample_rate: u32, fft_size: usize, clip_level: f32) -> Shaper {
        let size = fft_size;
        let num_psy_bins = if sample_rate <= 50_000 {
            size / 2
        } else if sample_rate <= 100_000 {
            size / 4
        } else {
            size / 8
        };
        let rows = (num_psy_bins as f64).log2() as usize * 2;
        let mut s = Shaper {
            size,
            overlap: size / 4,
            num_psy_bins,
            sample_rate: sample_rate as f32,
            fft: RealFft::new(size),
            clip_level,
            iterations: 6.0,
            adaptive_distortion_strength: 1.0,
            in_frame: vec![0.0; size],
            out_dist_frame: vec![0.0; size],
            margin_curve: vec![0.0; size / 2 + 1],
            window: vec![0.0; size],
            inv_window: vec![0.0; size],
            spread_table: vec![0.0; rows * num_psy_bins],
            spread_table_index: vec![0; num_psy_bins],
            spread_table_range: vec![(0, 0); rows],
            windowed: vec![0.0; size],
            limit: vec![0.0; size],
            clipping_delta: vec![0.0; size],
            spectrum: vec![0.0; size],
            mask: vec![0.0; size / 2 + 1],
        };
        s.generate_hann_window();
        s.set_margin_curve(&DEFAULT_CURVE);
        s.generate_spread_table();
        s
    }

    /// `generate_hann_window`: the window in float from a double, and its inverse where the window is above 0.1
    fn generate_hann_window(&mut self) {
        let pi = std::f64::consts::PI;
        for i in 0..self.size {
            let value = (0.5 * (1.0 - (2.0 * pi * i as f64 / self.size as f64).cos())) as f32;
            self.window[i] = value;
            self.inv_window[i] = if f64::from(value) > 0.1 { (1.0 / f64::from(value)) as f32 } else { 0.0 };
        }
    }

    /// `generate_spread_table`: the tent-shaped spreads, two per octave, each normalized to 1
    fn generate_spread_table(&mut self) {
        let nb = self.num_psy_bins;
        let mut table_index = 0usize;
        let mut bin = 0usize;
        let mut increment = 1usize;
        while bin < nb {
            let mut sum = 0.0f32;
            let base_idx = table_index * nb;
            let start_bin = bin * 3 / 4;
            let end_bin = nb.min(((bin + 1) * 4 + 2) / 3);
            for j in start_bin..end_bin {
                // the log of the ratio in double, kept as float; the exponent is float times an int
                let rel_idx_log = ((j as f64 + 0.5) / (bin as f64 + 0.5)).ln().abs() as f32;
                let value = if j >= bin {
                    // mask up
                    ((-rel_idx_log * 40.0f32) as f64).exp() as f32
                } else {
                    // mask down
                    ((-rel_idx_log * 80.0f32) as f64).exp() as f32
                };
                sum += value;
                let at = base_idx + nb / 2 + j - bin;
                self.spread_table[at] = value;
            }
            for j in start_bin..end_bin {
                let at = base_idx + nb / 2 + j - bin;
                self.spread_table[at] /= sum;
            }
            self.spread_table_range[table_index] = (start_bin as i32 - bin as i32, end_bin as i32 - bin as i32);

            let next_bin = if bin <= 1 {
                bin + 1
            } else {
                if bin & (bin - 1) == 0 {
                    // a power of two
                    increment = bin / 2;
                }
                bin + increment
            };
            for i in bin..next_bin.min(nb) {
                self.spread_table_index[i] = table_index;
            }
            bin = next_bin;
            table_index += 1;
        }
    }

    /// `set_margin_curve`: the Protection points (Hz, dB, integers as Calf passes them) interpolated per bin in whole
    /// dB (the integer arithmetic of the original), then to linear amplitude
    fn set_margin_curve(&mut self, points: &[(i32, i32)]) {
        let n = points.len();
        let bins = self.size / 2 + 1;
        self.margin_curve[0] = points[0].1 as f32;
        let mut j = 0usize;
        for i in 0..n - 1 {
            while j < bins && bin_hz_f(j, self.sample_rate, self.size) < points[i + 1].0 as f32 {
                // linearly interpolate between points, in integers as the original does
                let bin_hz = bin_hz_f(j, self.sample_rate, self.size) as i32;
                let db = points[i].1
                    + (bin_hz - points[i].0) * (points[i + 1].1 - points[i].1) / (points[i + 1].0 - points[i].0);
                self.margin_curve[j] = db as f32;
                j += 1;
            }
        }
        while j < bins {
            self.margin_curve[j] = points[n - 1].1 as f32;
            j += 1;
        }
        for j in 0..bins {
            let db = self.margin_curve[j] / 20.0;
            self.margin_curve[j] = 10f64.powf(f64::from(db)) as f32;
        }
    }

    /// `apply_window`: the input times the window, into `out` (or added to it)
    fn apply_window(window: &[f32], input: &[f32], out: &mut [f32], add: bool) {
        for i in 0..window.len() {
            if add {
                out[i] += input[i] * window[i];
            } else {
                out[i] = input[i] * window[i];
            }
        }
    }

    /// `clip_to_window`: the distortion that takes the windowed frame back under the clip level
    fn clip_to_window(&mut self, delta_boost: f32) {
        for ((d, &w), &limit) in self
            .clipping_delta
            .iter_mut()
            .zip(&self.windowed)
            .zip(&self.limit)
        {
            let effective_value = w + *d;
            let add = if effective_value > limit {
                (limit - effective_value) * delta_boost
            } else if effective_value < -limit {
                (-limit - effective_value) * delta_boost
            } else {
                0.0
            };
            *d += add;
        }
    }

    fn calculate_mask_curve(&mut self) {
        let size = self.size;
        let nb = self.num_psy_bins;
        let nyq = size / 2;
        for i in 0..=nyq {
            self.mask[i] = 0.0;
        }
        for i in 0..nb {
            let magnitude = if i == 0 {
                self.spectrum[0].abs()
            } else if i == nyq {
                self.spectrum[1].abs()
            } else {
                // the positive frequencies stand for both signs: doubled
                hypot(self.spectrum[2 * i], self.spectrum[2 * i + 1]) * 2.0
            };
            let table_idx = self.spread_table_index[i];
            let (first, second) = self.spread_table_range[table_idx];
            let base_idx = table_idx * nb;
            let start_bin = (i as i32 + first).max(0) as usize;
            let end_bin = (nb as i32).min(i as i32 + second) as usize;
            for j in start_bin..end_bin {
                let at = base_idx + nb / 2 + j - i;
                self.mask[j] += self.spread_table[at] * magnitude;
            }
        }
        // ultrasonic bins: the spectrum itself
        for i in nb..=nyq {
            let magnitude = if i == nyq {
                self.spectrum[1].abs()
            } else {
                hypot(self.spectrum[2 * i], self.spectrum[2 * i + 1]) * 2.0
            };
            self.mask[i] = magnitude;
        }
        for i in 0..=nyq {
            self.mask[i] /= self.margin_curve[i];
        }
    }

    /// `limit_clip_spectrum`: each bin of the distortion's spectrum is held to the mask
    fn limit_clip_spectrum(&mut self) {
        let nyq = self.size / 2;
        let mut relative = self.spectrum[0].abs() / self.mask[0];
        if relative > 1.0 {
            self.spectrum[0] /= relative;
        }
        let (bins, mask) = (&mut self.spectrum[2..nyq * 2], &self.mask[1..nyq]);
        for (bin, &mask) in bins.chunks_exact_mut(2).zip(mask) {
            relative = hypot(bin[0], bin[1]) * 2.0 / mask;
            // dividing by one leaves a bin as it is
            let scale = if relative > 1.0 { relative } else { 1.0 };
            bin[0] /= scale;
            bin[1] /= scale;
        }
        relative = self.spectrum[1].abs() / self.mask[nyq];
        if relative > 1.0 {
            self.spectrum[1] /= relative;
        }
    }

    fn feed(&mut self, input: &[f32], out: &mut [f32], diff_only: bool) -> f32 {
        let (size, overlap) = (self.size, self.overlap);
        // shift the buffers
        for i in 0..size - overlap {
            self.in_frame[i] = self.in_frame[i + overlap];
            self.out_dist_frame[i] = self.out_dist_frame[i + overlap];
        }
        for i in 0..overlap {
            self.in_frame[i + size - overlap] = input[i];
            self.out_dist_frame[i + size - overlap] = 0.0;
        }

        Shaper::apply_window(&self.window, &self.in_frame, &mut self.windowed, false);
        self.fft.forward(&self.windowed, &mut self.spectrum);
        self.calculate_mask_curve();

        // the peak of the unwindowed input (the inverse window undoes the taper, where it is above 0.1)
        for (l, &w) in self.limit.iter_mut().zip(&self.window) {
            *l = self.clip_level * w;
        }
        let mut orig_peak = 0.0f32;
        {
            let mut lanes = [0.0f32; 8];
            for (w, iw) in self.windowed.chunks_exact(8).zip(self.inv_window.chunks_exact(8)) {
                for l in 0..8 {
                    lanes[l] = cmax(lanes[l], (w[l] * iw[l]).abs());
                }
            }
            for l in lanes {
                orig_peak = cmax(orig_peak, l);
            }
        }
        orig_peak /= self.clip_level;
        let mut peak = orig_peak;

        for v in self.clipping_delta.iter_mut() {
            *v = 0.0;
        }
        let mut total_margin_shift = 1.0f32;
        let iters = self.iterations;
        let mut i = 0usize;
        while (i as f32) < iters {
            // the last third of the rounds boost the distortion, when the peaks are small enough to take it
            let mut delta_boost = 1.0f32;
            if (i as f32) >= iters - iters / 3.0 && peak < 2.0 {
                delta_boost = 2.0;
            }
            self.clip_to_window(delta_boost);

            self.fft.forward(&self.clipping_delta, &mut self.spectrum);
            self.limit_clip_spectrum();
            self.fft.backward(&self.spectrum, &mut self.clipping_delta);
            // the size is a power of two: the reciprocal is exact, the product the same as the division
            let inv_size = 1.0 / size as f32;
            for v in self.clipping_delta.iter_mut() {
                *v *= inv_size;
            }

            peak = 0.0;
            {
                let mut lanes = [0.0f32; 8];
                for ((w, d), iw) in self
                    .windowed
                    .chunks_exact(8)
                    .zip(self.clipping_delta.chunks_exact(8))
                    .zip(self.inv_window.chunks_exact(8))
                {
                    for l in 0..8 {
                        lanes[l] = cmax(lanes[l], ((w[l] + d[l]) * iw[l]).abs());
                    }
                }
                for l in lanes {
                    peak = cmax(peak, l);
                }
            }
            peak /= self.clip_level;

            // Calf raises the mask to reach the peak target: by 1 dB at least, by the ratio of what is needed to what
            // is achieved, or by the peak itself in the last rounds
            let mut mask_curve_shift = 1.122f32;
            if orig_peak > 1.0 && peak > 1.0 {
                let diff_achieved = orig_peak - peak;
                if ((i + 1) as f32) < iters - iters / 3.0 && diff_achieved > 0.0 {
                    let diff_needed = orig_peak - 1.0;
                    let mut diff_ratio = diff_needed / diff_achieved;
                    diff_ratio = cmin(diff_ratio, peak);
                    mask_curve_shift = cmax(mask_curve_shift, diff_ratio);
                } else {
                    mask_curve_shift = cmax(mask_curve_shift, peak);
                }
            }
            // the double of Calf's expression, kept as the float it is stored in
            mask_curve_shift =
                (1.0 + (f64::from(mask_curve_shift) - 1.0) * f64::from(self.adaptive_distortion_strength)) as f32;

            if f64::from(peak) > 1.01 && (i as f32) < iters - 1.0 {
                total_margin_shift *= mask_curve_shift;
            }
            // the next round is less strict
            for m in 0..=size / 2 {
                self.mask[m] *= mask_curve_shift;
            }
            i += 1;
        }

        // overlap and add: the four frames that cover the output, the squared Hann window making 1.5
        Shaper::apply_window(&self.window, &self.clipping_delta, &mut self.out_dist_frame, true);
        for i in 0..overlap {
            out[i] = (f64::from(self.out_dist_frame[i]) / 1.5) as f32;
            if !diff_only {
                out[i] += self.in_frame[i];
            }
        }
        total_margin_shift
    }

    fn reset(&mut self) {
        for v in self.in_frame.iter_mut().chain(self.out_dist_frame.iter_mut()) {
            *v = 0.0;
        }
    }
}

/// The unit: one clipper per side, the frame's buffers, and the meters
struct PsyClipper {
    knobs: Knobs<15>,
    rate: u32,
    clip: [Shaper; 2],
    in_buffer: [Vec<f32>; 2],
    out_buffer: [Vec<f32>; 2],
    buffer_offset: usize,
    /// Input L, Input R, Output L, Output R, and the margin shift
    meters: [Vumeter; 5],
    last_margin_shift: f32,
    /// the Protection points the margin curve was last set for (Calf's `old_margin_curve`)
    margin_points: Option<[i32; 8]>,
    /// LOW LATENCY: half the frame, at most `LOW_LATENCY_ITERATIONS` (8, not 10 by default: a peak reaches the Clip Level within 4 %) rounds
    low: bool,
}

impl PsyClipper {
    fn new(knobs: Knobs<15>, rate: u32, low: bool) -> PsyClipper {
        // the frame by the rate, as the module chooses it
        let fft_size = if rate > 100_000 {
            1024
        } else if rate > 50_000 {
            512
        } else {
            256
        };
        let fft_size = if low { fft_size / 2 } else { fft_size };
        let clip = [Shaper::new(rate, fft_size, 1.0), Shaper::new(rate, fft_size, 1.0)];
        let overlap = clip[0].overlap;
        let meter = || Vumeter::new(1.0, f64::from(rate));
        PsyClipper {
            knobs,
            rate,
            clip,
            in_buffer: [vec![0.0; overlap], vec![0.0; overlap]],
            out_buffer: [vec![0.0; overlap], vec![0.0; overlap]],
            buffer_offset: 0,
            meters: [meter(), meter(), meter(), meter(), meter()],
            last_margin_shift: 1.0,
            margin_points: None,
            low,
        }
    }

    /// Calf's `params_changed`: the clip level, the iterations (an integer, as the original converts it), the adaptive
    /// distortion, and the margin curve when a Protection point moved
    fn update(&mut self) {
        let k = &self.knobs;
        let iterations = k.get(ITERATIONS) as i32;
        let iterations = if self.low { iterations.min(LOW_LATENCY_ITERATIONS) } else { iterations };
        let clip_level = k.get(CLIP_LEVEL);
        let adaptive = k.get(ADAPTIVE);
        for c in &mut self.clip {
            c.clip_level = clip_level;
            c.iterations = iterations as f32;
            c.adaptive_distortion_strength = adaptive;
        }
        let mut points = [0i32; 8];
        for (p, slot) in points.iter_mut().enumerate() {
            *slot = k.get(PROTECTION + p) as i32;
        }
        if self.margin_points != Some(points) {
            self.margin_points = Some(points);
            // Calf's table: the first point at 0 Hz takes the 125 Hz value, the last is 20 kHz at -10
            let table = [
                (0, points[0]),
                (PROTECTION_HZ[0], points[0]),
                (PROTECTION_HZ[1], points[1]),
                (PROTECTION_HZ[2], points[2]),
                (PROTECTION_HZ[3], points[3]),
                (PROTECTION_HZ[4], points[4]),
                (PROTECTION_HZ[5], points[5]),
                (PROTECTION_HZ[6], points[6]),
                (PROTECTION_HZ[7], points[7]),
                (20_000, -10),
            ];
            for c in &mut self.clip {
                c.set_margin_curve(&table);
            }
        }
    }
}

impl Effect for PsyClipper {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let level_in = self.knobs.get(LEVEL_IN);
        let level_out = self.knobs.get(LEVEL_OUT);
        let limit = self.knobs.get(CLIP_LEVEL);
        let auto_level = self.knobs.get(AUTO_LEVEL) != 0.0;
        let diff_only = self.knobs.get(DIFF_ONLY) > 0.5;
        let overlap = self.clip[0].overlap;
        for frame in frames.iter_mut() {
            let in_l = frame[0] * level_in;
            let in_r = frame[1] * level_in;
            self.in_buffer[0][self.buffer_offset] = in_l;
            self.in_buffer[1][self.buffer_offset] = in_r;
            // the output of the frames before, taken from the buffer
            let mut out_l = self.out_buffer[0][self.buffer_offset];
            let mut out_r = self.out_buffer[1][self.buffer_offset];
            if auto_level {
                out_l /= limit;
                out_r /= limit;
            }
            out_l *= level_out;
            out_r *= level_out;
            *frame = [out_l, out_r];
            let values = [in_l, in_r, out_l, out_r, self.last_margin_shift];
            for (meter, v) in self.meters.iter_mut().zip(values) {
                meter.process(v);
            }
            self.buffer_offset += 1;
            if self.buffer_offset == overlap {
                let (left, right) = self.clip.split_at_mut(1);
                let ml = left[0].feed(&self.in_buffer[0], &mut self.out_buffer[0], diff_only);
                let mr = right[0].feed(&self.in_buffer[1], &mut self.out_buffer[1], diff_only);
                self.buffer_offset = 0;
                self.last_margin_shift = (1.0 / f64::from(cmax(ml, mr))) as f32;
            }
        }
        for meter in &mut self.meters {
            meter.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for c in &mut self.clip {
            c.reset();
        }
        for b in self.in_buffer.iter_mut().chain(self.out_buffer.iter_mut()) {
            b.fill(0.0);
        }
        self.buffer_offset = 0;
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
        self.last_margin_shift = 1.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.clip[0].size != self.clip[0].size || old.low != self.low {
            return false;
        }
        std::mem::swap(&mut self.clip, &mut old.clip);
        std::mem::swap(&mut self.in_buffer, &mut old.in_buffer);
        std::mem::swap(&mut self.out_buffer, &mut old.out_buffer);
        self.buffer_offset = old.buffer_offset;
        self.meters = old.meters;
        self.last_margin_shift = old.last_margin_shift;
        self.margin_points = old.margin_points;
        true
    }

    /// Calf reports no latency; the port reports the frame it delays by: the output of a sample comes out four overlaps
    /// (one frame) later
    fn latency(&self) -> u32 {
        self.clip[0].size as u32
    }

    /// The live frame: the levels of Input L, Input R, Output L, Output R, the four clip lights (three samples over
    /// 0 dBFS, fading), then the margin reduction
    fn display(&mut self, frame: &mut [u8]) {
        let m = &self.meters;
        let v = [
            m[0].level,
            m[1].level,
            m[2].level,
            m[3].level,
            if m[0].clip > 0.0 { 1.0 } else { 0.0 },
            if m[1].clip > 0.0 { 1.0 } else { 0.0 },
            if m[2].clip > 0.0 { 1.0 } else { 0.0 },
            if m[3].clip > 0.0 { 1.0 } else { 0.0 },
            m[4].level,
        ];
        put_f32s(frame, &v[..FRAME_BYTES / 4]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let low = low_latency::read(state)?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(PsyClipper::new(knobs, rate, low)))
}
