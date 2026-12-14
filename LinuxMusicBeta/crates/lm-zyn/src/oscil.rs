//! `OscilGen`: the oscillator's wave table maker. A spectrum is built from the harmonics (magnitudes and phases) or
//! from a *base function* (15 shapes, with a parameter and a phase modulation), and then passed through the
//! harmonic filter, the waveshaper, the spectrum adjust, the oscillator modulation and the harmonic shift
//! ([`OscilGen::prepare`]). Each note's table is then made from the prepared spectrum for the note's frequency
//! ([`OscilGen::get`]): cut at the Nyquist, optionally remapped by the adaptive harmonics, the phases and
//! amplitudes randomised, the resonance applied, normalised to a fixed RMS and sent through the inverse FFT. For
//! PADsynth, `get` in AD-vs-PAD mode hands back the magnitudes of the harmonics instead.
//!
//! Everything allocates in [`OscilGen::new`]; `prepare` and `get` reuse the buffers (the original allocated
//! several arrays per call). `prepare` takes a few FFTs and `get` one: they are for the build thread or for a note
//! start in a pre-made table, never per sample. Random draws come from the caller's [`Rng`] (the phase
//! randomisation) or a generator seeded by [`OscilGen::set_rand_seed`] (the amplitude randomisation, which is the
//! same for every note of the voice by design).

use core::f32::consts::PI;
use libm::{acosf, atanf, atan2f, cosf, expf, floorf, fmodf, logf, powf, sinf};
use lm_dsp::fft::{Complex, RealFft};

use crate::resonance::Resonance;
use crate::rng::Rng;
use crate::waveshape::wave_shape;
use crate::{MAX_AD_HARMONICS, OSCIL_SIZE};

const ZERO: Complex = Complex { re: 0.0, im: 0.0 };

/// The oscillator's parameters, the original's 0..127 integers (`OscilGen`'s `P*`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OscilParams {
    /// Harmonic magnitudes (64: off; above is positive, below negative)
    pub hmag: [u8; MAX_AD_HARMONICS],
    /// Harmonic phases (64: none)
    pub hphase: [u8; MAX_AD_HARMONICS],
    /// How the magnitude scale is drawn: 0 linear, 1..4 -40, -60, -80, -100 dB
    pub hmagtype: u8,
    /// 0 sine (the harmonics make the spectrum), 1..15 the base functions, 127 a custom one
    pub base_func: u8,
    pub base_par: u8,
    /// 0 none, 1 rev, 2 sine, 3 power
    pub base_mod: u8,
    pub base_mod_par: [u8; 3],
    pub modulation: u8,
    pub mod_par: [u8; 3],
    pub waveshaping_func: u8,
    pub waveshaping: u8,
    /// 0 none, 1..13: low pass, high pass 1, high pass 2, band pass, band stop, low pass 2, high pass 3, band pass 2,
    /// band stop 2, cos, sin, low shelf, S
    pub filter_type: u8,
    pub filter_par1: u8,
    pub filter_par2: u8,
    pub filter_before_ws: bool,
    /// Spectrum adjust: 0 none, 1 pow, 2 threshold, 3 gain-and-clip
    pub sa_type: u8,
    pub sa_par: u8,
    /// Phase randomness, 64 none
    pub rand: u8,
    pub amprand_type: u8,
    pub amprand_power: u8,
    /// -64..64
    pub harmonic_shift: i8,
    pub harmonic_shift_first: bool,
    /// 0 off, 1 on, 2.. the post-process modes
    pub adaptive: u8,
    pub adaptive_power: u8,
    pub adaptive_basefreq: u8,
    pub adaptive_par: u8,
}

impl Default for OscilParams {
    fn default() -> Self {
        let mut hmag = [64u8; MAX_AD_HARMONICS];
        hmag[0] = 127;
        Self {
            hmag,
            hphase: [64; MAX_AD_HARMONICS],
            hmagtype: 0,
            base_func: 0,
            base_par: 64,
            base_mod: 0,
            base_mod_par: [64, 64, 32],
            modulation: 0,
            mod_par: [64, 64, 32],
            waveshaping_func: 0,
            waveshaping: 64,
            filter_type: 0,
            filter_par1: 64,
            filter_par2: 64,
            filter_before_ws: false,
            sa_type: 0,
            sa_par: 64,
            rand: 64,
            amprand_type: 0,
            amprand_power: 64,
            harmonic_shift: 0,
            harmonic_shift_first: false,
            adaptive: 0,
            adaptive_power: 100,
            adaptive_basefreq: 128,
            adaptive_par: 50,
        }
    }
}

impl OscilParams {
    /// The defaults for an oscillator that will feed a PADsynth (maximum phase randomness)
    pub fn for_pad() -> Self {
        Self { rand: 127, ..Self::default() }
    }
}

// ---- the base functions (`basefunc_*`) ---------------------------------------------------------------------------

fn bf_pulse(x: f32, a: f32) -> f32 {
    if fmodf(x, 1.0) < a { -1.0 } else { 1.0 }
}

fn bf_saw(x: f32, a: f32) -> f32 {
    let a = a.clamp(0.00001, 0.99999);
    let x = fmodf(x, 1.0);
    if x < a { x / a * 2.0 - 1.0 } else { (1.0 - x) / (1.0 - a) * 2.0 - 1.0 }
}

fn bf_triangle(x: f32, a: f32) -> f32 {
    let x = fmodf(x + 0.25, 1.0);
    let a = (1.0 - a).max(0.00001);
    let x = if x < 0.5 { x * 4.0 - 1.0 } else { (1.0 - x) * 4.0 - 1.0 };
    (x / -a).clamp(-1.0, 1.0)
}

fn bf_power(x: f32, a: f32) -> f32 {
    let x = fmodf(x, 1.0);
    let a = a.clamp(0.00001, 0.99999);
    powf(x, expf((a - 0.5) * 10.0)) * 2.0 - 1.0
}

fn bf_gauss(x: f32, a: f32) -> f32 {
    let x = fmodf(x, 1.0) * 2.0 - 1.0;
    let a = a.max(0.00001);
    expf(-x * x * (expf(a * 8.0) + 5.0)) * 2.0 - 1.0
}

fn bf_diode(x: f32, a: f32) -> f32 {
    let a = a.clamp(0.00001, 0.99999) * 2.0 - 1.0;
    let x = (cosf((x + 0.5) * 2.0 * PI) - a).max(0.0);
    x / (1.0 - a) * 2.0 - 1.0
}

fn bf_abssine(x: f32, a: f32) -> f32 {
    let x = fmodf(x, 1.0);
    let a = a.clamp(0.00001, 0.99999);
    sinf(powf(x, expf((a - 0.5) * 5.0)) * PI) * 2.0 - 1.0
}

fn bf_pulsesine(x: f32, a: f32) -> f32 {
    let a = a.max(0.00001);
    let x = ((fmodf(x, 1.0) - 0.5) * expf((a - 0.5) * logf(128.0))).clamp(-0.5, 0.5);
    sinf(x * PI * 2.0)
}

fn bf_stretchsine(x: f32, a: f32) -> f32 {
    let x = fmodf(x + 0.5, 1.0) * 2.0 - 1.0;
    let mut a = (a - 0.5) * 4.0;
    if a > 0.0 {
        a *= 2.0;
    }
    let a = powf(3.0, a);
    let mut b = powf(x.abs(), a);
    if x < 0.0 {
        b = -b;
    }
    -sinf(b * PI)
}

fn bf_chirp(x: f32, a: f32) -> f32 {
    let x = fmodf(x, 1.0) * 2.0 * PI;
    let mut a = (a - 0.5) * 4.0;
    if a < 0.0 {
        a *= 2.0;
    }
    let a = powf(3.0, a);
    sinf(x / 2.0) * sinf(a * x * x)
}

fn bf_absstretchsine(x: f32, a: f32) -> f32 {
    let x = fmodf(x + 0.5, 1.0) * 2.0 - 1.0;
    let a = powf(3.0, (a - 0.5) * 9.0);
    let mut b = powf(x.abs(), a);
    if x < 0.0 {
        b = -b;
    }
    let s = sinf(b * PI);
    -(s * s)
}

fn bf_chebyshev(x: f32, a: f32) -> f32 {
    let a = a * a * a * 30.0 + 1.0;
    cosf(acosf((x * 2.0 - 1.0).clamp(-1.0, 1.0)) * a)
}

fn bf_sqr(x: f32, a: f32) -> f32 {
    let a = a * a * a * a * 160.0 + 0.001;
    -atanf(sinf(x * 2.0 * PI) * a)
}

fn bf_spike(x: f32, a: f32) -> f32 {
    let b = a * 0.66666;
    if x < 0.5 {
        if x < 0.5 - b / 2.0 {
            0.0
        } else {
            let x = (x + b / 2.0 - 0.5) * (2.0 / b);
            x * (2.0 / b)
        }
    } else if x > 0.5 + b / 2.0 {
        0.0
    } else {
        let x = (x - 0.5) * (2.0 / b);
        (1.0 - x) * (2.0 / b)
    }
}

fn bf_circle(x: f32, a: f32) -> f32 {
    let b = 2.0 - a * 2.0;
    let x = x * 4.0;
    if x < 2.0 {
        let x = x - 1.0;
        if x < -b || x > b { 0.0 } else { libm::sqrtf((1.0 - x * x / (b * b)).max(0.0)) }
    } else {
        let x = x - 3.0;
        if x < -b || x > b { 0.0 } else { -libm::sqrtf((1.0 - x * x / (b * b)).max(0.0)) }
    }
}

/// The base function number `func` (1..=15), evaluated at `x` (a cycle is 0..1) with parameter `a` (0..1)
pub fn base_function(func: u8, x: f32, a: f32) -> f32 {
    match func {
        1 => bf_triangle(x, a),
        2 => bf_pulse(x, a),
        3 => bf_saw(x, a),
        4 => bf_power(x, a),
        5 => bf_gauss(x, a),
        6 => bf_diode(x, a),
        7 => bf_abssine(x, a),
        8 => bf_pulsesine(x, a),
        9 => bf_stretchsine(x, a),
        10 => bf_chirp(x, a),
        11 => bf_absstretchsine(x, a),
        12 => bf_chebyshev(x, a),
        13 => bf_sqr(x, a),
        14 => bf_spike(x, a),
        15 => bf_circle(x, a),
        _ => -sinf(2.0 * PI * x),
    }
}

// ---- the harmonic filters (`osc_*`) -------------------------------------------------------------------------------

fn osc_filter(kind: u8, i: usize, par: f32, par2: f32) -> f32 {
    let fi = i as f32;
    match kind {
        1 => {
            let mut gain = powf(1.0 - par * par * par * 0.99, fi);
            let tmp = par2 * par2 * par2 * par2 * 0.5 + 0.0001;
            if gain < tmp {
                gain = powf(gain, 10.0) / powf(tmp, 9.0);
            }
            gain
        }
        2 => {
            let gain = 1.0 - powf(1.0 - par * par, fi + 1.0);
            powf(gain, par2 * 2.0 + 0.1)
        }
        3 => {
            let par = if par < 0.2 { par * 0.25 + 0.15 } else { par };
            let gain = 1.0 - powf(1.0 - par * par * 0.999 + 0.001, fi * 0.05 * fi + 1.0);
            powf(gain, powf(5.0, par2 * 2.0))
        }
        4 => {
            let mut gain = fi + 1.0 - powf(2.0, (1.0 - par) * 7.5);
            gain = 1.0 / (1.0 + gain * gain / (fi + 1.0));
            gain = powf(gain, powf(5.0, par2 * 2.0));
            gain.max(1e-5)
        }
        5 => {
            let gain = fi + 1.0 - powf(2.0, (1.0 - par) * 7.5);
            let gain = powf(atanf(gain / (fi / 10.0 + 1.0)) / 1.57, 6.0);
            powf(gain, par2 * par2 * 3.9 + 0.1)
        }
        6 => (if fi + 1.0 > powf(2.0, (1.0 - par) * 10.0) { 0.0 } else { 1.0 }) * par2 + (1.0 - par2),
        7 => {
            if par == 1.0 {
                return 1.0;
            }
            (if fi + 1.0 > powf(2.0, (1.0 - par) * 7.0) { 1.0 } else { 0.0 }) * par2 + (1.0 - par2)
        }
        8 => {
            let on = (powf(2.0, (1.0 - par) * 7.0) - fi).abs() > (i / 2) as f32 + 1.0;
            (if on { 0.0 } else { 1.0 }) * par2 + (1.0 - par2)
        }
        9 => {
            let on = (powf(2.0, (1.0 - par) * 7.0) - fi).abs() < (i / 2) as f32 + 1.0;
            (if on { 0.0 } else { 1.0 }) * par2 + (1.0 - par2)
        }
        10 | 11 => {
            let mut tmp = powf(5.0, par2 * 2.0 - 1.0);
            tmp = powf(fi / 32.0, tmp) * 32.0;
            if (par2 * 127.0 - 64.0).abs() < 0.01 {
                tmp = fi;
            }
            let arg = par * par * PI / 2.0 * tmp;
            let g = if kind == 10 { cosf(arg) } else { sinf(arg) };
            g * g
        }
        12 => {
            let p2 = 1.0 - par + 0.2;
            let x = (fi / (64.0 * p2 * p2)).clamp(0.0, 1.0);
            let tmp = powf(1.0 - par2, 2.0);
            cosf(x * PI) * (1.0 - tmp) + 1.01 + tmp
        }
        13 => {
            let tmp = powf(2.0, (1.0 - par) * 7.2) as usize;
            if i == tmp { powf(2.0, par2 * par2 * 8.0) } else { 1.0 }
        }
        _ => 1.0,
    }
}

// ---- helpers on spectra ------------------------------------------------------------------------------------------

#[inline]
fn norm(c: Complex) -> f32 {
    c.re * c.re + c.im * c.im
}

#[inline]
fn cabs(c: Complex) -> f32 {
    libm::sqrtf(norm(c))
}

/// The phase measured from a sine (the original's `arg(imag, real)`)
#[inline]
fn arg_sine(c: Complex) -> f32 {
    atan2f(c.re, c.im)
}

#[inline]
fn polar(rho: f32, theta: f32) -> Complex {
    let x = rho * cosf(theta);
    let y = rho * sinf(theta);
    Complex::new(if x.is_nan() { 0.0 } else { x }, if y.is_nan() { 0.0 } else { y })
}

#[inline]
fn cadd(a: Complex, b: Complex) -> Complex {
    Complex::new(a.re + b.re, a.im + b.im)
}

#[inline]
fn cscale(a: Complex, k: f32) -> Complex {
    Complex::new(a.re * k, a.im * k)
}

/// Divides by the largest magnitude (the data of ~zero is left alone)
fn normalize_spectrum(f: &mut [Complex]) {
    let max = f.iter().map(|c| norm(*c)).fold(0.0f32, f32::max);
    let max = libm::sqrtf(max);
    if max < 1e-8 {
        return;
    }
    for c in f.iter_mut() {
        *c = cscale(*c, 1.0 / max);
    }
}

/// Makes the sum of the squares of the harmonics 1 (the original's "full RMS normalize")
fn rms_normalize(f: &mut [Complex]) {
    let sum: f32 = f.iter().skip(1).map(|c| norm(*c)).sum();
    if sum < 0.000_001 {
        return;
    }
    let g = 1.0 / libm::sqrtf(sum);
    for c in f.iter_mut().skip(1) {
        *c = cscale(*c, g);
    }
}

fn normalize_samples(s: &mut [f32]) {
    let mut max = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if max < 0.00001 {
        max = 1.0;
    }
    for v in s.iter_mut() {
        *v /= max;
    }
}

/// The oscillator maker
#[derive(Clone, Debug)]
pub struct OscilGen {
    size: usize,
    sr: f32,
    fft: RealFft,
    params: OscilParams,
    /// The spectrum of the base function (bins 0..size/2)
    base: Vec<Complex>,
    /// The prepared spectrum
    spec: Vec<Complex>,
    /// The spectrum of the note being made
    out: Vec<Complex>,
    scratch_c: Vec<Complex>,
    bins: Vec<Complex>,
    tmp: Vec<f32>,
    tmp2: Vec<f32>,
    prepared: bool,
    ad_vs_pad: bool,
    rand_seed: u32,
}

impl OscilGen {
    /// `size` is a power of two (the wave table's length; [`OSCIL_SIZE`] in the original), `sample_rate` that of
    /// the notes
    pub fn new(size: usize, sample_rate: f32) -> Self {
        assert!(size.is_power_of_two() && size >= 64);
        let half = size / 2;
        Self {
            size,
            sr: sample_rate,
            fft: RealFft::new(size),
            params: OscilParams::default(),
            base: vec![ZERO; half],
            spec: vec![ZERO; half],
            out: vec![ZERO; half],
            scratch_c: vec![ZERO; half],
            bins: vec![ZERO; half + 1],
            tmp: vec![0.0; size],
            tmp2: vec![0.0; size + 2],
            prepared: false,
            ad_vs_pad: false,
            rand_seed: 1,
        }
    }

    pub fn with_default_size(sample_rate: f32) -> Self {
        Self::new(OSCIL_SIZE, sample_rate)
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// For an oscillator that feeds a PADsynth: `get` returns the harmonics' magnitudes
    pub fn set_ad_vs_pad(&mut self, on: bool) {
        self.ad_vs_pad = on;
    }

    pub fn set_rand_seed(&mut self, seed: u32) {
        self.rand_seed = seed;
    }

    /// The prepared spectrum, bins 0..size/2 (bin k is harmonic k): the editor's display and the tests
    pub fn spectrum(&self) -> &[Complex] {
        &self.spec
    }

    /// Whether `params` are what the spectrum was prepared with (the base function's own parameters aside, which
    /// `prepare` reads from `params` too)
    pub fn is_prepared_for(&self, params: &OscilParams) -> bool {
        self.prepared && self.params == *params
    }

    /// The base function as the editor draws it (`getcurrentbasefunction`), `size` samples
    pub fn base_function_samples(&mut self, out: &mut [f32]) {
        if self.params.base_func != 0 {
            self.freqs2smps_base(out);
        } else {
            self.make_base_function(out);
        }
    }

    /// Sets the spectrum of the custom base function 127 (bins 1..size/2, harmonic k at bin k; DC dropped, normalised)
    pub fn set_custom_base(&mut self, spectrum: &[Complex]) {
        let n = spectrum.len().min(self.size / 2);
        self.base.fill(ZERO);
        self.base[..n].copy_from_slice(&spectrum[..n]);
        self.base[0] = ZERO;
        normalize_spectrum(&mut self.base);
        self.params.base_func = 127;
        self.prepared = false;
    }

    /// Makes the prepared spectrum the custom base function (`useasbase`)
    pub fn use_as_base(&mut self) {
        let spec = self.spec.clone();
        self.set_custom_base(&spec);
    }

    fn freqs2smps_base(&mut self, out: &mut [f32]) {
        let half = self.size / 2;
        self.bins[..half].copy_from_slice(&self.base);
        self.bins[half] = ZERO;
        self.fft.inverse(&self.bins, out);
    }

    fn smps2freqs(fft: &mut RealFft, bins: &mut [Complex], smps: &[f32], freqs: &mut [Complex]) {
        fft.forward(smps, bins);
        let half = freqs.len();
        freqs.copy_from_slice(&bins[..half]);
    }

    fn freqs2smps(fft: &mut RealFft, bins: &mut [Complex], freqs: &[Complex], smps: &mut [f32]) {
        let half = freqs.len();
        bins[..half].copy_from_slice(freqs);
        bins[half] = ZERO;
        fft.inverse(bins, smps);
    }

    /// One cycle of the base function with its parameter and modulation (`getbasefunction`)
    fn make_base_function(&self, smps: &mut [f32]) {
        let p = &self.params;
        let mut par = (p.base_par as f32 + 0.5) / 128.0;
        if p.base_par == 64 {
            par = 0.5;
        }
        let mut m1 = p.base_mod_par[0] as f32 / 127.0;
        let m2 = p.base_mod_par[1] as f32 / 127.0;
        let mut m3 = p.base_mod_par[2] as f32 / 127.0;
        match p.base_mod {
            1 => {
                m1 = (powf(2.0, m1 * 5.0) - 1.0) / 10.0;
                m3 = floorf(powf(2.0, m3 * 5.0) - 1.0);
                if m3 < 0.9999 {
                    m3 = -1.0;
                }
            }
            2 => {
                m1 = (powf(2.0, m1 * 5.0) - 1.0) / 10.0;
                m3 = 1.0 + floorf(powf(2.0, m3 * 5.0) - 1.0);
            }
            3 => {
                m1 = (powf(2.0, m1 * 7.0) - 1.0) / 10.0;
                m3 = 0.01 + (powf(2.0, m3 * 16.0) - 1.0) / 10.0;
            }
            _ => {}
        }
        let n = self.size;
        for (i, s) in smps.iter_mut().enumerate().take(n) {
            let mut t = i as f32 / n as f32;
            match p.base_mod {
                1 => t = t * m3 + sinf((t + m2) * 2.0 * PI) * m1,
                2 => t += sinf((t * m3 + m2) * 2.0 * PI) * m1,
                3 => t += powf((1.0 - cosf((t + m2) * 2.0 * PI)) * 0.5, m3) * m1,
                _ => {}
            }
            t -= floorf(t);
            *s = if p.base_func == 0 || p.base_func == 127 {
                -sinf(2.0 * PI * i as f32 / n as f32)
            } else {
                base_function(p.base_func, t, par)
            };
        }
    }

    fn change_base_function(&mut self) {
        let n = self.size;
        if self.params.base_func == 127 {
            return; // the custom one is set by `set_custom_base`
        }
        if self.params.base_func != 0 {
            let mut tmp = core::mem::take(&mut self.tmp);
            self.make_base_function(&mut tmp);
            Self::smps2freqs(&mut self.fft, &mut self.bins, &tmp, &mut self.base);
            self.tmp = tmp;
            self.base[0] = ZERO;
        } else {
            self.base.fill(ZERO);
        }
        let _ = n;
    }

    fn oscil_filter(&mut self) {
        let p = self.params;
        if p.filter_type == 0 {
            return;
        }
        let par = 1.0 - p.filter_par1 as f32 / 128.0;
        let par2 = p.filter_par2 as f32 / 127.0;
        for i in 1..self.size / 2 {
            let g = osc_filter(p.filter_type, i, par, par2);
            self.spec[i] = cscale(self.spec[i], g);
        }
        normalize_spectrum(&mut self.spec);
    }

    fn waveshape(&mut self) {
        let p = self.params;
        if p.waveshaping_func == 0 {
            return;
        }
        let half = self.size / 2;
        self.spec[0] = ZERO;
        // reduce the amplitude of the harmonics near the Nyquist
        for i in 1..self.size / 8 {
            let g = i as f32 / (self.size as f32 / 8.0);
            self.spec[half - i] = cscale(self.spec[half - i], g);
        }
        let mut tmp = core::mem::take(&mut self.tmp);
        Self::freqs2smps(&mut self.fft, &mut self.bins, &self.spec, &mut tmp);
        normalize_samples(&mut tmp);
        wave_shape(&mut tmp, p.waveshaping_func, p.waveshaping);
        Self::smps2freqs(&mut self.fft, &mut self.bins, &tmp, &mut self.spec);
        self.tmp = tmp;
    }

    fn modulation(&mut self) {
        let p = self.params;
        if p.modulation == 0 {
            return;
        }
        let m1 = p.mod_par[0] as f32 / 127.0;
        let m2 = 0.5 - p.mod_par[1] as f32 / 127.0;
        let m3 = p.mod_par[2] as f32 / 127.0;
        let (m1, m3) = match p.modulation {
            1 => {
                let a = (powf(2.0, m1 * 7.0) - 1.0) / 100.0;
                let mut b = floorf(powf(2.0, m3 * 5.0) - 1.0);
                if b < 0.9999 {
                    b = -1.0;
                }
                (a, b)
            }
            2 => ((powf(2.0, m1 * 7.0) - 1.0) / 100.0, 1.0 + floorf(powf(2.0, m3 * 5.0) - 1.0)),
            3 => ((powf(2.0, m1 * 9.0) - 1.0) / 100.0, 0.01 + (powf(2.0, m3 * 16.0) - 1.0) / 10.0),
            _ => (m1, m3),
        };
        let n = self.size;
        let half = n / 2;
        self.spec[0] = ZERO;
        for i in 1..n / 8 {
            let g = i as f32 / (n as f32 / 8.0);
            self.spec[half - i] = cscale(self.spec[half - i], g);
        }
        let mut tmp = core::mem::take(&mut self.tmp);
        Self::freqs2smps(&mut self.fft, &mut self.bins, &self.spec, &mut tmp);
        normalize_samples(&mut tmp);
        // two extra points so the interpolation can read past the end (wrapping)
        self.tmp2[..n].copy_from_slice(&tmp);
        self.tmp2[n] = tmp[0];
        self.tmp2[n + 1] = tmp[1];
        for (i, s) in tmp.iter_mut().enumerate() {
            let mut t = i as f32 / n as f32;
            match p.modulation {
                1 => t = t * m3 + sinf((t + m2) * 2.0 * PI) * m1,
                2 => t += sinf((t * m3 + m2) * 2.0 * PI) * m1,
                3 => t += powf((1.0 - cosf((t + m2) * 2.0 * PI)) * 0.5, m3) * m1,
                _ => {}
            }
            t = (t - floorf(t)) * n as f32;
            let hi = (t as usize).min(n - 1);
            let lo = t - floorf(t);
            *s = self.tmp2[hi] * (1.0 - lo) + self.tmp2[hi + 1] * lo;
        }
        Self::smps2freqs(&mut self.fft, &mut self.bins, &tmp, &mut self.spec);
        self.tmp = tmp;
    }

    fn spectrum_adjust(&mut self) {
        let p = self.params;
        if p.sa_type == 0 {
            return;
        }
        let mut par = p.sa_par as f32 / 127.0;
        match p.sa_type {
            1 => {
                par = 1.0 - par * 2.0;
                par = if par >= 0.0 { powf(5.0, par) } else { powf(8.0, par) };
            }
            2 | 3 => par = powf(10.0, (1.0 - par) * 3.0) * 0.001,
            _ => {}
        }
        normalize_spectrum(&mut self.spec);
        for i in 0..self.size / 2 {
            let c = self.spec[i];
            let mut mag = cabs(c);
            let phase = PI / 2.0 - arg_sine(c);
            match p.sa_type {
                1 => mag = powf(mag, par),
                2 => {
                    if mag < par {
                        mag = 0.0;
                    }
                }
                3 => {
                    mag /= par;
                    if mag > 1.0 {
                        mag = 1.0;
                    }
                }
                _ => {}
            }
            self.spec[i] = polar(mag, phase);
        }
    }

    fn shift_harmonics(&mut self) {
        let p = self.params;
        if p.harmonic_shift == 0 {
            return;
        }
        let hs = -(p.harmonic_shift as i32);
        let half = (self.size / 2) as i32;
        if hs > 0 {
            for i in (0..=half - 2).rev() {
                let oldh = i - hs;
                let h = if oldh < 0 { ZERO } else { self.spec[(oldh + 1) as usize] };
                self.spec[(i + 1) as usize] = h;
            }
        } else {
            for i in 0..half - 1 {
                let oldh = i + hs.abs();
                let h = if oldh >= half - 1 {
                    ZERO
                } else {
                    let h = self.spec[(oldh + 1) as usize];
                    if cabs(h) < 0.000_001 { ZERO } else { h }
                };
                self.spec[(i + 1) as usize] = h;
            }
        }
        self.spec[0] = ZERO;
    }

    /// Builds the spectrum from `params` (`prepare`): the base function, the harmonics, the filter and waveshaper in
    /// their order, the modulation, the spectrum adjust and the harmonic shift. Allocation-free after `new`, but a
    /// few FFTs of work: for the build thread, not for the audio thread
    pub fn prepare(&mut self, params: &OscilParams) {
        let old = self.params;
        self.params = *params;
        let p = self.params;
        let half = self.size / 2;
        if !self.prepared
            || old.base_func != p.base_func
            || old.base_par != p.base_par
            || old.base_mod != p.base_mod
            || old.base_mod_par != p.base_mod_par
        {
            self.change_base_function();
        }
        let mut hphase = [0.0f32; MAX_AD_HARMONICS];
        let mut hmag = [0.0f32; MAX_AD_HARMONICS];
        for i in 0..MAX_AD_HARMONICS {
            hphase[i] = (p.hphase[i] as f32 - 64.0) / 64.0 * PI / (i as f32 + 1.0);
            let hn = 1.0 - (p.hmag[i] as f32 / 64.0 - 1.0).abs();
            hmag[i] = match p.hmagtype {
                1 => expf(hn * logf(0.01)),
                2 => expf(hn * logf(0.001)),
                3 => expf(hn * logf(0.0001)),
                4 => expf(hn * logf(0.00001)),
                _ => 1.0 - hn,
            };
            if p.hmag[i] < 64 {
                hmag[i] = -hmag[i];
            }
            if p.hmag[i] == 64 {
                hmag[i] = 0.0;
            }
        }
        self.spec.fill(ZERO);
        if p.base_func == 0 {
            for i in 0..MAX_AD_HARMONICS - 1 {
                self.spec[i + 1] = Complex::new(
                    -hmag[i] * sinf(hphase[i] * (i as f32 + 1.0)) / 2.0,
                    hmag[i] * cosf(hphase[i] * (i as f32 + 1.0)) / 2.0,
                );
            }
        } else {
            for j in 0..MAX_AD_HARMONICS {
                if p.hmag[j] == 64 {
                    continue;
                }
                for i in 1..half {
                    let k = i * (j + 1);
                    if k >= half {
                        break;
                    }
                    let b = self.base[i];
                    let r = polar(hmag[j], hphase[j] * k as f32);
                    let prod = Complex::new(b.re * r.re - b.im * r.im, b.re * r.im + b.im * r.re);
                    self.spec[k] = cadd(self.spec[k], prod);
                }
            }
        }
        if p.harmonic_shift_first {
            self.shift_harmonics();
        }
        if !p.filter_before_ws {
            self.waveshape();
            self.oscil_filter();
        } else {
            self.oscil_filter();
            self.waveshape();
        }
        self.modulation();
        self.spectrum_adjust();
        if !p.harmonic_shift_first {
            self.shift_harmonics();
        }
        self.spec[0] = ZERO;
        self.prepared = true;
    }

    fn adaptive_harmonic(&mut self, freq: f32) {
        let p = self.params;
        if p.adaptive == 0 {
            return;
        }
        let freq = if freq < 1.0 { 440.0 } else { freq };
        let half = self.size / 2;
        self.scratch_c.copy_from_slice(&self.out);
        self.out.fill(ZERO);
        self.scratch_c[0] = ZERO;
        let (mut hc, mut hs) = (0.0f32, 0.0f32);
        let basefreq = 30.0 * powf(10.0, p.adaptive_basefreq as f32 / 128.0);
        let power = (p.adaptive_power as f32 + 1.0) / 101.0;
        let mut rap = powf(freq / basefreq, power);
        let mut down = false;
        if rap > 1.0 {
            rap = 1.0 / rap;
            down = true;
        }
        let inf = &self.scratch_c;
        let f = &mut self.out;
        for i in 0..half - 2 {
            let h = i as f32 * rap;
            let high = h as usize;
            let low = fmodf(h, 1.0);
            if high >= half - 2 {
                break;
            }
            if down {
                f[high] = Complex::new(f[high].re + inf[i].re * (1.0 - low), f[high].im + inf[i].im * (1.0 - low));
                f[high + 1] = Complex::new(f[high + 1].re + inf[i].re * low, f[high + 1].im + inf[i].im * low);
            } else {
                hc = inf[high].re * (1.0 - low) + inf[high + 1].re * low;
                hs = inf[high].im * (1.0 - low) + inf[high + 1].im * low;
            }
            if hc.abs() < 0.000_001 {
                hc = 0.0;
            }
            if hs.abs() < 0.000_001 {
                hs = 0.0;
            }
            if !down {
                if i == 0 {
                    // the first harmonic's amplitude is corrected
                    hc *= rap;
                    hs *= rap;
                }
                f[i] = Complex::new(hc, hs);
            }
        }
        f[1] = cadd(f[1], f[0]);
        f[0] = ZERO;
    }

    /// `size` is the length of the slice that starts at harmonic 1
    fn adaptive_post_process(&mut self, size: usize) {
        let p = self.params;
        if p.adaptive <= 1 {
            return;
        }
        let mut par = p.adaptive_par as f32 * 0.01;
        par = 1.0 - powf(1.0 - par, 1.5);
        let size = size.min(self.out.len() - 1);
        let f = &mut self.out[1..1 + size];
        let inf = &mut self.scratch_c[..size];
        for i in 0..size {
            inf[i] = cscale(f[i], par);
            f[i] = cscale(f[i], 1.0 - par);
        }
        if p.adaptive == 2 {
            for i in (0..size).step_by(2) {
                f[i] = cadd(f[i], inf[i]);
            }
        } else {
            let nh = ((p.adaptive as usize - 3) / 2 + 2).max(1);
            let sub_vs_add = (p.adaptive as usize - 3) % 2;
            if sub_vs_add == 0 {
                for i in 0..size {
                    if (i + 1) % nh == 0 {
                        f[i] = cadd(f[i], inf[i]);
                    }
                }
            } else {
                for i in 0..(size / nh).saturating_sub(1) {
                    let k = (i + 1) * nh - 1;
                    f[k] = cadd(f[k], inf[i]);
                }
            }
        }
    }

    /// The wave table of one note of frequency `freq_hz` into `smps` (`size` samples; `size/2 - 1` magnitudes in
    /// AD-vs-PAD mode), from the spectrum [`OscilGen::prepare`] built. Returns the start position the phase
    /// randomness asks for (`Prand < 64`), else 0. `rng` draws the phase randomness
    pub fn get(&mut self, smps: &mut [f32], freq_hz: f32, resonance: Option<&Resonance>, rng: &mut Rng) -> usize {
        debug_assert!(self.prepared, "prepare first");
        let p = self.params;
        let n = self.size;
        let half = n / 2;
        let outpos_f = (rng.next_f32() * 2.0 - 1.0) * n as f32 * (p.rand as f32 - 64.0) / 64.0;
        let outpos = (((outpos_f as i64) + 2 * n as i64) % n as i64) as usize;
        self.out.fill(ZERO);
        let mut nyquist = if self.ad_vs_pad {
            half
        } else {
            ((0.5 * self.sr / freq_hz.abs().max(1.0e-3)).min(half as f32) as usize + 2).min(half)
        };
        // the harmonics up to the Nyquist (all of them with the adaptive remap, cut afterwards)
        let real_nyquist = nyquist;
        if p.adaptive != 0 {
            nyquist = half;
        }
        for i in 1..nyquist.saturating_sub(1) {
            self.out[i] = self.spec[i];
        }
        self.adaptive_harmonic(freq_hz);
        self.adaptive_post_process(half - 1);
        nyquist = real_nyquist;
        if p.adaptive != 0 {
            for i in nyquist..half {
                self.out[i] = ZERO;
            }
        }
        // phase randomness of each harmonic (the "block" type is the start position, below)
        if p.rand > 64 && freq_hz >= 0.0 && !self.ad_vs_pad {
            let rnd = PI * powf((p.rand as f32 - 64.0) / 64.0, 2.0);
            for i in 1..nyquist.saturating_sub(1) {
                let r = polar(1.0, rnd * i as f32 * rng.next_f32());
                let c = self.out[i];
                self.out[i] = Complex::new(c.re * r.re - c.im * r.im, c.re * r.im + c.im * r.re);
            }
        }
        // amplitude randomness: the same dice for every note of the voice
        if freq_hz > 0.1 && !self.ad_vs_pad && p.amprand_type != 0 {
            let mut dice = Rng::new(self.rand_seed);
            let mut power = p.amprand_power as f32 / 127.0;
            let normalize = 1.0 / (1.2 - power);
            match p.amprand_type {
                1 => {
                    power = power * 2.0 - 0.5;
                    power = powf(15.0, power);
                    for i in 1..nyquist.saturating_sub(1) {
                        let g = powf(dice.next_f32(), power) * normalize;
                        self.out[i] = cscale(self.out[i], g);
                    }
                }
                2 => {
                    power = power * 2.0 - 0.5;
                    power = powf(15.0, power) * 2.0;
                    let rndfreq = 2.0 * PI * dice.next_f32();
                    for i in 1..nyquist.saturating_sub(1) {
                        let g = powf(sinf(i as f32 * rndfreq).abs(), power) * normalize;
                        self.out[i] = cscale(self.out[i], g);
                    }
                }
                _ => {}
            }
        }
        if let Some(res) = resonance {
            if freq_hz > 0.1 {
                res.apply(nyquist.saturating_sub(1), &mut self.out, freq_hz);
            }
        }
        rms_normalize(&mut self.out);
        if self.ad_vs_pad && freq_hz > 0.1 {
            for i in 1..half {
                smps[i - 1] = cabs(self.out[i]);
            }
        } else {
            Self::freqs2smps(&mut self.fft, &mut self.bins, &self.out, &mut smps[..n]);
            for s in smps[..n].iter_mut() {
                *s *= 0.25; // the amplitude correction
            }
        }
        if p.rand < 64 { outpos } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    const N: usize = 1024;

    fn mags(g: &OscilGen) -> Vec<f32> {
        g.spectrum().iter().map(|c| cabs(*c)).collect()
    }

    fn wave(g: &mut OscilGen, p: &OscilParams, freq: f32) -> Vec<f32> {
        g.prepare(p);
        let mut w = vec![0.0f32; N];
        g.get(&mut w, freq, None, &mut Rng::new(1));
        w
    }

    fn rms(w: &[f32]) -> f32 {
        libm::sqrtf(w.iter().map(|v| v * v).sum::<f32>() / w.len() as f32)
    }

    /// The DFT magnitude of harmonic `k` of a table, normalised to 1 for a unit sine
    fn harm(w: &[f32], k: usize) -> f32 {
        let n = w.len() as f64;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in w.iter().enumerate() {
            let a = 2.0 * core::f64::consts::PI * k as f64 * i as f64 / n;
            re += *v as f64 * a.cos();
            im += *v as f64 * a.sin();
        }
        ((re * re + im * im).sqrt() * 2.0 / n) as f32
    }

    #[test]
    fn sine_is_the_default_and_has_the_original_level() {
        let mut g = OscilGen::new(N, SR);
        let w = wave(&mut g, &OscilParams::default(), 100.0);
        // one harmonic of unit RMS-norm: amplitude 2 after the inverse FFT, times 0.25
        assert!((harm(&w, 1) - 0.5).abs() < 0.01, "{}", harm(&w, 1));
        assert!(harm(&w, 2) < 0.005);
        assert!((rms(&w) - 0.5 / core::f32::consts::SQRT_2).abs() < 0.005);
        // a table is one cycle: two zero crossings
        let crossings = w.windows(2).filter(|p| (p[0] < 0.0) != (p[1] < 0.0)).count();
        assert!((1..=2).contains(&crossings), "{crossings}");
    }

    #[test]
    fn every_base_function_is_finite_and_has_the_same_rms() {
        // after the RMS normalisation of `get`, every shape has the same RMS: sqrt(2) * 0.25
        let want = core::f32::consts::SQRT_2 * 0.25;
        for f in 0..=15u8 {
            for par in [0u8, 40, 64, 100, 127] {
                let mut g = OscilGen::new(N, SR);
                let p = OscilParams { base_func: f, base_par: par, ..Default::default() };
                let w = wave(&mut g, &p, 50.0);
                assert!(w.iter().all(|v| v.is_finite()), "func {f} par {par}");
                let r = rms(&w);
                if r > 1e-6 {
                    assert!((r - want).abs() < 0.01 * want + 0.002, "func {f} par {par}: rms {r}");
                }
            }
        }
    }

    #[test]
    fn base_function_spectra() {
        let mut g = OscilGen::new(N, SR);
        // pulse at 50%: a square, odd harmonics at 1/k
        g.prepare(&OscilParams { base_func: 2, base_par: 64, ..Default::default() });
        let m = mags(&g);
        for k in [3usize, 5, 7, 9] {
            assert!((m[k] / m[1] - 1.0 / k as f32).abs() < 0.02 / k as f32 * 3.0 + 0.005, "k {k}: {}", m[k] / m[1]);
        }
        for k in [2usize, 4, 6, 8] {
            assert!(m[k] / m[1] < 0.01, "even {k}: {}", m[k] / m[1]);
        }
        // triangle: odd harmonics at 1/k^2
        g.prepare(&OscilParams { base_func: 1, base_par: 64, ..Default::default() });
        let m = mags(&g);
        // the default parameter of the triangle makes it a *pointed* one (a = 0.5): 1/k^2 up to the sign
        for k in [3usize, 5, 7] {
            assert!((m[k] / m[1] - 1.0 / (k * k) as f32).abs() < 0.01, "k {k}: {}", m[k] / m[1]);
        }
        // saw (parameter near 1: rising ramp, falling edge): all harmonics at 1/k
        g.prepare(&OscilParams { base_func: 3, base_par: 127, ..Default::default() });
        let m = mags(&g);
        for k in [2usize, 3, 4, 5, 8] {
            assert!((m[k] / m[1] - 1.0 / k as f32).abs() < 0.04, "k {k}: {}", m[k] / m[1]);
        }
        // the saw at the middle parameter is a triangle (a = 0.5)
        g.prepare(&OscilParams { base_func: 3, base_par: 64, ..Default::default() });
        let m = mags(&g);
        assert!(m[2] / m[1] < 0.01);
        // gauss, circle and spike are non-silent with harmonic content
        for f in [5u8, 14, 15] {
            g.prepare(&OscilParams { base_func: f, ..Default::default() });
            assert!(mags(&g)[1] > 0.0 && mags(&g).iter().skip(1).sum::<f32>() > 0.0, "func {f}");
        }
        // sqr (13) at a high parameter approaches a square: odd harmonics dominate
        g.prepare(&OscilParams { base_func: 13, base_par: 127, ..Default::default() });
        let m = mags(&g);
        assert!(m[3] > 3.0 * m[2] && m[3] > 0.2 * m[1]);
    }

    #[test]
    fn harmonics_magnitudes_and_phases() {
        let mut g = OscilGen::new(N, SR);
        // harmonic 1 off, harmonic 3 at full, harmonic 2 at half
        let mut p = OscilParams::default();
        p.hmag[0] = 64;
        p.hmag[1] = 96; // +32: half scale
        p.hmag[2] = 127;
        let w = wave(&mut g, &p, 100.0);
        assert!(harm(&w, 1) < 1e-3);
        let (h2, h3) = (harm(&w, 2), harm(&w, 3));
        assert!((h2 / h3 - (1.0 - (1.0 - (96.0f32 / 64.0 - 1.0).abs())) / (1.0 - (1.0 - (127.0f32 / 64.0 - 1.0).abs()))).abs() < 0.02);
        // a negative magnitude is a polarity inversion
        let mut q = OscilParams::default();
        q.hmag[0] = 127;
        let a = wave(&mut g, &q, 100.0);
        q.hmag[0] = 1;
        let b = wave(&mut g, &q, 100.0);
        for i in 0..N {
            assert!((a[i] + b[i]).abs() < 0.02);
        }
        // phase: a quarter cycle of the fundamental turns the sine into a cosine
        let mut ph = OscilParams::default();
        ph.hphase[0] = 96; // +32/64 * pi
        let w = wave(&mut g, &ph, 100.0);
        let peak = w.iter().cloned().fold(f32::MIN, f32::max);
        assert!((w[0].abs() - peak).abs() < 0.02, "starts at a peak: {} {}", w[0], peak);
        // magnitude scales (dB types): a quieter harmonic at the same dial
        let mut db = OscilParams::default();
        db.hmag[1] = 96;
        db.hmagtype = 1;
        let w = wave(&mut g, &db, 100.0);
        // dial 96: hn = 0.5 -> 10^(-2*0.5) = 0.1 of the fundamental (which is 0.984)
        assert!((harm(&w, 2) / harm(&w, 1) - 0.1 / 0.984).abs() < 0.02, "{}", harm(&w, 2) / harm(&w, 1));
    }

    #[test]
    fn harmonic_filter_shapes_the_spectrum() {
        let mut g = OscilGen::new(N, SR);
        let base = OscilParams { base_func: 2, base_par: 64, ..Default::default() };
        g.prepare(&base);
        let flat = mags(&g);
        let mut lp = base;
        lp.filter_type = 1;
        lp.filter_par1 = 60;
        g.prepare(&lp);
        let m = mags(&g);
        assert!(m[15] / m[1] < flat[15] / flat[1] * 0.7, "low pass lowers the highs");
        // high pass 1 lowers the fundamental relative to the highs
        let mut hp = base;
        hp.filter_type = 2;
        hp.filter_par1 = 30;
        g.prepare(&hp);
        let m = mags(&g);
        assert!(m[1] / m[9] < flat[1] / flat[9]);
        // band pass 2 (type 8): only a band around 2^((1-par)*7) harmonics remains
        let mut bp = base;
        bp.filter_type = 8;
        bp.filter_par1 = 127; // the band is centred on harmonic 2^((1 - 1/128) * 7) = 123
        bp.filter_par2 = 127;
        g.prepare(&bp);
        let m = mags(&g);
        let peak = m.iter().enumerate().skip(1).take(400).fold((0, 0.0f32), |a, (i, v)| if *v > a.1 { (i, *v) } else { a }).0;
        // 1/k square spectrum inside the band 123 +- (k/2 + 1): the loudest is the lowest, k ~ 82
        assert!((80..=90).contains(&peak), "{peak}");
        assert!(m[1] < 1e-3, "{}", m[1]);
    }

    #[test]
    fn waveshaper_adds_harmonics() {
        let mut g = OscilGen::new(N, SR);
        let sine = wave(&mut g, &OscilParams::default(), 100.0);
        assert!(harm(&sine, 3) < 0.005);
        let mut p = OscilParams::default();
        p.waveshaping_func = 1; // arctangent, driven hard: a square
        p.waveshaping = 120;
        let w = wave(&mut g, &p, 100.0);
        assert!(harm(&w, 3) / harm(&w, 1) > 0.25, "{}", harm(&w, 3) / harm(&w, 1));
        assert!(harm(&w, 2) / harm(&w, 1) < 0.02, "a symmetric shaper keeps the odd ones");
        // asymmetric shaping adds the even ones
        p.waveshaping_func = 2;
        p.waveshaping = 100;
        let w = wave(&mut g, &p, 100.0);
        assert!(harm(&w, 2) > 0.02);
    }

    #[test]
    fn modulation_and_spectrum_adjust() {
        let mut g = OscilGen::new(N, SR);
        let mut p = OscilParams::default();
        p.modulation = 2; // sine phase modulation of the cycle
        p.mod_par = [100, 64, 32];
        g.prepare(&p);
        let m = mags(&g);
        // a modulation symmetric over the half cycle (two periods of it) makes odd sidebands only
        assert!(m[3] > 0.05 * m[1], "modulation makes sidebands: {}", m[3] / m[1]);
        // base function modulation too
        let mut q = OscilParams { base_func: 2, ..Default::default() };
        g.prepare(&q);
        let plain = mags(&g);
        q.base_mod = 2;
        q.base_mod_par = [90, 64, 32];
        g.prepare(&q);
        let modded = mags(&g);
        assert!((modded[3] / modded[1] - plain[3] / plain[1]).abs() > 0.01, "the base function's modulation reshapes it");
        // spectrum adjust, type 2: harmonics under the threshold vanish
        let mut s = OscilParams { base_func: 3, base_par: 127, ..Default::default() };
        s.sa_type = 2;
        s.sa_par = 100; // threshold 10^((1-0.787)*3)*0.001 = 0.0043 of the loudest
        g.prepare(&s);
        let m = mags(&g);
        assert!(m[1] > 0.99 && m[300] == 0.0 && m[2] > 0.1);
    }

    #[test]
    fn harmonic_shift_moves_the_harmonics() {
        let mut g = OscilGen::new(N, SR);
        let mut p = OscilParams::default();
        p.hmag[0] = 127;
        p.harmonic_shift = -2; // a negative shift goes up: harmonic 1 becomes harmonic 3
        g.prepare(&p);
        let m = mags(&g);
        assert!(m[3] > 0.1 && m[1] == 0.0, "{} {}", m[3], m[1]);
        p.harmonic_shift = 1; // a positive shift goes down: harmonic 2 becomes harmonic 1, the fundamental is lost
        p.hmag[1] = 127;
        g.prepare(&p);
        let m = mags(&g);
        assert!(m[1] > 0.1 && m[2] == 0.0);
    }

    #[test]
    fn nyquist_cut_and_adaptive_harmonics() {
        let mut g = OscilGen::new(N, SR);
        let p = OscilParams { base_func: 2, base_par: 64, ..Default::default() };
        g.prepare(&p);
        // at 6 kHz only 3 harmonics fit under 24 kHz (+2 of the original's slack): no energy above the 5th
        let mut w = vec![0.0f32; N];
        g.get(&mut w, 6000.0, None, &mut Rng::new(1));
        assert!(harm(&w, 3) > 0.1);
        for k in 6..40 {
            assert!(harm(&w, k) < 1e-3, "harmonic {k}: {}", harm(&w, k));
        }
        // adaptive harmonics at the base frequency (300 Hz at the default dial, power 1): the identity
        let mut a = p;
        a.adaptive = 1;
        g.prepare(&a);
        let mut w1 = vec![0.0f32; N];
        g.get(&mut w1, 300.0, None, &mut Rng::new(1));
        let mut w2 = vec![0.0f32; N];
        let mut plain = OscilGen::new(N, SR);
        plain.prepare(&p);
        plain.get(&mut w2, 300.0, None, &mut Rng::new(1));
        for k in [1usize, 3, 5] {
            assert!((harm(&w1, k) - harm(&w2, k)).abs() < 0.01, "k {k}");
        }
        // an octave above: the harmonics are pulled down by half (harmonic 3 lands between 1 and 2)
        let mut s = OscilParams::default();
        s.hmag[1] = 127; // only harmonic 2
        s.hmag[0] = 64;
        s.adaptive = 1;
        g.prepare(&s);
        let mut w = vec![0.0f32; N];
        g.get(&mut w, 600.0, None, &mut Rng::new(1));
        assert!(harm(&w, 1) > 0.3 && harm(&w, 2) < 0.02, "{} {}", harm(&w, 1), harm(&w, 2));
    }

    #[test]
    fn randomness_is_deterministic_and_changes_what_it_should() {
        let mut g = OscilGen::new(N, SR);
        let mut p = OscilParams { base_func: 3, base_par: 127, ..Default::default() };
        p.rand = 120;
        g.prepare(&p);
        let (mut a, mut b, mut c) = (vec![0.0; N], vec![0.0; N], vec![0.0; N]);
        g.get(&mut a, 200.0, None, &mut Rng::new(5));
        g.get(&mut b, 200.0, None, &mut Rng::new(5));
        g.get(&mut c, 200.0, None, &mut Rng::new(6));
        assert_eq!(a, b);
        assert_ne!(a, c);
        // the magnitudes do not change with phase randomness
        assert!((harm(&a, 3) - harm(&c, 3)).abs() < 0.01);
        // rand below 64 returns a start position, above returns 0
        let mut q = p;
        q.rand = 20;
        g.prepare(&q);
        let pos = g.get(&mut a, 200.0, None, &mut Rng::new(5));
        assert!(pos < N);
        g.prepare(&p);
        assert_eq!(g.get(&mut a, 200.0, None, &mut Rng::new(5)), 0);
        // amplitude randomness: the same on every call (seeded by the voice), different from none
        let mut r = OscilParams { base_func: 3, base_par: 127, ..Default::default() };
        r.amprand_type = 1;
        r.amprand_power = 100;
        g.prepare(&r);
        g.set_rand_seed(3);
        let mut x = vec![0.0; N];
        let mut y = vec![0.0; N];
        g.get(&mut x, 200.0, None, &mut Rng::new(1));
        g.get(&mut y, 200.0, None, &mut Rng::new(2));
        assert_eq!(x, y);
        g.prepare(&OscilParams { base_func: 3, base_par: 127, ..Default::default() });
        g.get(&mut y, 200.0, None, &mut Rng::new(2));
        assert_ne!(x, y);
    }

    #[test]
    fn resonance_colours_the_table() {
        let mut g = OscilGen::new(N, SR);
        g.prepare(&OscilParams { base_func: 3, base_par: 127, ..Default::default() });
        let mut res = Resonance { enabled: true, max_db: 60, ..Default::default() };
        for i in 0..crate::N_RES_POINTS {
            res.points[i] = if (110..140).contains(&i) { 127 } else { 30 };
        }
        let (mut plain, mut coloured) = (vec![0.0; N], vec![0.0; N]);
        g.get(&mut plain, 100.0, None, &mut Rng::new(1));
        g.get(&mut coloured, 100.0, Some(&res), &mut Rng::new(1));
        let peak_f = res.freq_x(125.0 / 256.0);
        let hk = (peak_f / 100.0).round() as usize;
        let ratio = |w: &[f32]| harm(w, hk) / harm(w, 1);
        assert!(ratio(&coloured) > 3.0 * ratio(&plain), "{} {}", ratio(&coloured), ratio(&plain));
        assert!((rms(&coloured) - rms(&plain)).abs() < 0.005, "the level is kept by the normalisation");
    }

    #[test]
    fn pad_mode_gives_the_harmonic_magnitudes() {
        let mut g = OscilGen::new(N, SR);
        g.set_ad_vs_pad(true);
        g.prepare(&OscilParams { base_func: 2, base_par: 64, ..Default::default() });
        let mut mag = vec![0.0f32; N];
        g.get(&mut mag, 100.0, None, &mut Rng::new(1));
        // magnitudes of harmonics 1.., 1/k for the odd ones; RMS-normalised: sum of squares 1
        assert!((mag[2] / mag[0] - 1.0 / 3.0).abs() < 0.02);
        assert!(mag[1] / mag[0] < 0.01);
        let s: f32 = mag[..N / 2 - 1].iter().map(|v| v * v).sum();
        assert!((s - 1.0).abs() < 0.02, "{s}");
    }

    #[test]
    fn custom_base_function_round_trip() {
        let mut g = OscilGen::new(N, SR);
        g.prepare(&OscilParams { base_func: 2, base_par: 64, ..Default::default() });
        let spec = g.spectrum().to_vec();
        let mut h = OscilGen::new(N, SR);
        h.set_custom_base(&spec);
        h.prepare(&OscilParams { base_func: 127, ..Default::default() });
        let a = mags(&g);
        let b = mags(&h);
        // the base function's harmonic 1 repeated by harmonic 1 of the default: the same shape up to the level
        for k in [1usize, 3, 5] {
            assert!((a[k] / a[1] - b[k] / b[1]).abs() < 0.01, "k {k}");
        }
    }

    #[test]
    fn prepare_is_reproducible_and_reports_staleness() {
        let mut g = OscilGen::new(N, SR);
        let p = OscilParams { base_func: 7, waveshaping_func: 4, waveshaping: 90, filter_type: 1, ..Default::default() };
        assert!(!g.is_prepared_for(&p));
        g.prepare(&p);
        assert!(g.is_prepared_for(&p));
        let first = g.spectrum().to_vec();
        g.prepare(&OscilParams { base_func: 3, ..p });
        assert!(!g.is_prepared_for(&p));
        g.prepare(&p);
        assert_eq!(first, g.spectrum());
        // no allocation after construction: the buffers keep their capacity
        let caps = (g.spec.capacity(), g.out.capacity(), g.tmp.capacity());
        g.prepare(&p);
        let mut w = vec![0.0f32; N];
        g.get(&mut w, 123.0, None, &mut Rng::new(1));
        assert_eq!(caps, (g.spec.capacity(), g.out.capacity(), g.tmp.capacity()));
    }

    #[test]
    fn spectrum_has_no_dc_and_is_finite_for_all_combinations() {
        let mut g = OscilGen::new(N, SR);
        for (i, f) in [0u8, 1, 4, 7, 12, 15].into_iter().enumerate() {
            for ws in [0u8, 3, 9, 14] {
                for flt in [0u8, 3, 12, 13] {
                    let p = OscilParams {
                        base_func: f,
                        waveshaping_func: ws,
                        waveshaping: 70 + i as u8 * 10,
                        filter_type: flt,
                        filter_par1: 50,
                        modulation: (i % 4) as u8,
                        sa_type: (i % 4) as u8,
                        ..Default::default()
                    };
                    g.prepare(&p);
                    assert_eq!(g.spectrum()[0], ZERO);
                    assert!(g.spectrum().iter().all(|c| c.re.is_finite() && c.im.is_finite()), "{f} {ws} {flt}");
                    let mut w = vec![0.0f32; N];
                    g.get(&mut w, 220.0, None, &mut Rng::new(1));
                    assert!(w.iter().all(|v| v.is_finite()));
                }
            }
        }
    }
}
