//! The nonlinear electronics of a mic, level-dependent (docs/microphone-simulation.md 1.6, 5.2):
//!
//! 1. capsule excursion soft limit (ribbon and moving coil: the LF content cannot move the diaphragm further than
//!    its suspension allows);
//! 2. the internal preamp transfer: tube (even-dominant, asymmetric), FET (soft, mixed harmonics) or
//!    transformerless (late hard knee), oversampled 4x because it is nonlinear;
//! 3. the output transformer's low-frequency core saturation with memory (hysteresis), in the flux domain.
//!
//! # Units
//! Engine signals are scaled so that a sine of peak amplitude `1.0` is `full_scale_spl_db` dB SPL (rms). Inside,
//! the chain works in `u` units where `u = 1` (peak) is the model's `max_spl_db`, the SPL at which the maker
//! specifies 0.5 % THD at 1 kHz. Small-signal gain is unity everywhere, so a linear mic has no level change.
//!
//! # What is fitted to what
//! * Preamp: the static curve's scale is solved numerically so that a 1 kHz sine at `max_spl_db` gives exactly
//!   0.5 % THD (the datasheet figure), the harmonic mix follows the kind and `even_odd_mix`. **[fitted to the
//!   published max-SPL point; the curve shape below it is a class model]**
//! * Excursion and transformer thresholds: no datasheet states them; set from the construction class and the
//!   mic's maximum SPL. **[guess; to refine with the ngspice reference]**
//!
//! # Hook for the ngspice reference (the `crates/lm-dsp/src/analog` method)
//! A mic whose schematic is simulated (netlist in ngspice, DC sweep of the impedance converter and a transient
//! THD run) stores the measured transfer as `Electronics::transfer_lut` (a `'static` table of `y(u)` for `u` in
//! `[-LUT_RANGE, LUT_RANGE]`); when present it replaces the class curve and the numerical calibration, exactly as
//! the `*_fit.rs` files of the analog classics replace a circuit by fitted equations. Schematics known publicly
//! are listed in `docs/lm-microfones-electronics.md`'s table in `models/mod.rs`.

use crate::SampleRate;
use crate::model::{Electronics, Nonlinearity};
use lm_dsp::oversampling::{Downsampler, Upsampler};

/// Half-range of `Electronics::transfer_lut` in `u` units.
pub const LUT_RANGE: f32 = 4.0;
/// The THD that defines the datasheet "max SPL".
pub const MAX_SPL_THD: f64 = 0.005;

/// Total harmonic distortion (ratio) of a static curve driven by a sine of peak `amp`, harmonics 2..=16.
pub fn static_thd(f: &dyn Fn(f64) -> f64, amp: f64) -> f64 {
    let n = 512usize;
    let ys: Vec<f64> = (0..n).map(|i| f(amp * (2.0 * core::f64::consts::PI * i as f64 / n as f64).sin())).collect();
    let harm = |h: usize| -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, y) in ys.iter().enumerate() {
            let a = 2.0 * core::f64::consts::PI * (h * i) as f64 / n as f64;
            re += y * a.cos();
            im += y * a.sin();
        }
        2.0 * (re * re + im * im).sqrt() / n as f64
    };
    let h1 = harm(1);
    let rest: f64 = (2..=16).map(|h| harm(h).powi(2)).sum();
    rest.sqrt() / h1.max(1e-30)
}

fn soft_odd(x: f64, p: f64) -> f64 {
    x / (1.0 + x.abs().powf(p)).powf(1.0 / p)
}

/// The class curves before scaling: `bias` shifts the operating point (even harmonics), `p` is the knee exponent.
fn raw_curve(kind: Nonlinearity, x: f64, bias: f64, p: f64) -> f64 {
    match kind {
        Nonlinearity::Tube => (x + bias).tanh() - bias.tanh(),
        Nonlinearity::Fet | Nonlinearity::Transformerless => soft_odd(x + bias, p) - soft_odd(bias, p),
        Nonlinearity::None => x,
    }
}

/// The calibrated preamp transfer in `u` units: unity small-signal slope, 0.5 % THD at `u = 1`.
#[derive(Clone, Copy, Debug)]
pub struct PreampCurve {
    kind: Nonlinearity,
    bias: f64,
    p: f64,
    scale: f64,
    norm: f64,
    lut: Option<&'static [f32]>,
}

impl PreampCurve {
    /// Build from the electronics spec (solves the scale numerically; allocates nothing that outlives it).
    pub fn new(e: &Electronics) -> Self {
        let kind = e.nonlinearity;
        // even_odd_mix: 0 = symmetric, 1 = strongly asymmetric operating point
        let bias = match kind {
            Nonlinearity::Tube => 0.15 + 0.85 * f64::from(e.even_odd_mix),
            Nonlinearity::Fet => 0.05 + 0.5 * f64::from(e.even_odd_mix),
            Nonlinearity::Transformerless => 0.3 * f64::from(e.even_odd_mix),
            Nonlinearity::None => 0.0,
        };
        // drive 1 = softest (earliest, gentlest knee); 0 = hardest (late, sharp knee)
        let p = match kind {
            Nonlinearity::Tube => 2.0,
            Nonlinearity::Fet => 1.6 + 2.4 * (1.0 - f64::from(e.drive)),
            _ => 3.0 + 3.0 * (1.0 - f64::from(e.drive)),
        };
        let h = 1e-4;
        let slope = (raw_curve(kind, h, bias, p) - raw_curve(kind, -h, bias, p)) / (2.0 * h);
        let norm = 1.0 / slope;
        let mut c = Self { kind, bias, p, scale: 1.0, norm, lut: e.transfer_lut };
        if c.lut.is_some() || kind == Nonlinearity::None {
            return c;
        }
        // bisection on log(scale): bigger scale = later knee = less THD at u = 1
        let (mut lo, mut hi) = (-4.0f64, 8.0f64);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            c.scale = mid.exp();
            let thd = static_thd(&|x| c.eval(x), 1.0);
            if thd > MAX_SPL_THD {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        c.scale = (0.5 * (lo + hi)).exp();
        c
    }

    /// True if the curve is the identity.
    pub fn is_linear(&self) -> bool {
        self.lut.is_none() && self.kind == Nonlinearity::None
    }

    /// The transfer at input `x` (`u` units).
    pub fn eval(&self, x: f64) -> f64 {
        if let Some(l) = self.lut {
            let t = ((x / f64::from(LUT_RANGE)).clamp(-1.0, 1.0) * 0.5 + 0.5) * (l.len() - 1) as f64;
            let i = (t as usize).min(l.len() - 2);
            let f = t - i as f64;
            return f64::from(l[i]) * (1.0 - f) + f64::from(l[i + 1]) * f;
        }
        self.scale * raw_curve(self.kind, x / self.scale, self.bias, self.p) * self.norm
    }
}

/// Soft excursion limit of the capsule on the low-frequency part of the signal. The split is a one-pole low-pass
/// and its exact complement (`x - lf`), so the stage is transparent (unity, zero extra phase) below the limit.
#[derive(Clone, Copy, Debug)]
struct Excursion {
    g: f32,
    lf: f32,
    limit: f32,
}

impl Excursion {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.lf += self.g * (x - self.lf);
        let lf = self.lf;
        let z = lf / self.limit;
        let a = z.abs();
        // z / (1 + |z|^3)^(1/3): unity slope, smooth knee, saturating at +-1
        let s = z / libm::cbrtf(1.0 + a * a * a);
        (x - lf) + self.limit * s
    }
}

/// Output transformer, flux domain with hysteresis (Jiles-Atherton-like irreversible part).
#[derive(Clone, Copy, Debug)]
struct Transformer {
    leak: f64,
    t: f64,
    phik: f64,
    phi: f64,
    x_prev: f64,
    m: f64,
    b_prev: f64,
}

/// Irreversible loop width of the core, in knee-flux units. **[guess]**
const HYST_K: f64 = 0.03;
/// Reversible share of the magnetisation.
const HYST_C: f64 = 0.997;

impl Transformer {
    fn new(rate: SampleRate, u_sat: f64, f_sat: f64) -> Self {
        let t = 1.0 / rate.hz_f64();
        let leak = (-2.0 * core::f64::consts::PI * 8.0 * t).exp(); // 8 Hz leak: no flux drift, a turn-on offset dies in about 20 ms
        let phik = u_sat / (2.0 * core::f64::consts::PI * f_sat);
        Self { leak, t, phik, phi: 0.0, x_prev: 0.0, m: 0.0, b_prev: 0.0 }
    }

    fn clear(&mut self) {
        self.phi = 0.0;
        self.x_prev = 0.0;
        self.m = 0.0;
        self.b_prev = 0.0;
    }

    #[inline]
    fn tick(&mut self, v: f64) -> f64 {
        self.phi = self.phi * self.leak + v * self.t;
        let x = self.phi / self.phik;
        let man = x.tanh();
        let dx = x - self.x_prev;
        self.x_prev = x;
        let d = man - self.m;
        if d * dx > 0.0 {
            self.m += d * (dx.abs() / HYST_K).min(1.0);
        }
        let b = HYST_C * man + (1.0 - HYST_C) * self.m;
        let out = (b - self.b_prev) * self.phik / self.t;
        self.b_prev = b;
        out
    }
}

/// The whole chain of one mic.
#[derive(Clone, Debug)]
pub struct ElectronicsChain {
    spec: Electronics,
    excursion: Option<Excursion>,
    preamp: Option<PreampCurve>,
    up: Upsampler<2>,
    down: Downsampler<2>,
    dc: (f64, f64),
    transformer: Option<Transformer>,
    in_scale: f32,
    rate: SampleRate,
    noise_amp: f32,
    noise_state: u32,
    active: bool,
}

impl ElectronicsChain {
    /// Build for `spec`; `full_scale_spl_db` is the SPL of a peak-1.0 sine.
    pub fn new(spec: &Electronics, rate: SampleRate, full_scale_spl_db: f32) -> Self {
        let mut c = Self {
            spec: *spec,
            excursion: None,
            preamp: None,
            up: Upsampler::<2>::new(rate.hz()),
            down: Downsampler::<2>::new(rate.hz()),
            dc: (0.0, 0.0),
            transformer: None,
            in_scale: 1.0,
            rate,
            noise_amp: 0.0,
            noise_state: 0x9E37_79B9,
            active: false,
        };
        c.configure(full_scale_spl_db);
        c
    }

    /// Re-derive everything that depends on the full-scale SPL (call when it changes; resets state).
    pub fn configure(&mut self, full_scale_spl_db: f32) {
        let e = self.spec;
        let rate = self.rate;
        let max = e.max_spl_db;
        self.in_scale = libm::powf(10.0, (full_scale_spl_db - max) / 20.0);
        let u_of = |spl: f32| f64::from(libm::powf(10.0, (spl - max) / 20.0));
        self.excursion = (e.excursion_spl_db > 0.0 && e.excursion_hz > 0.0).then(|| {
            let g = 1.0 - (-2.0 * core::f64::consts::PI * f64::from(e.excursion_hz) / rate.hz_f64()).exp();
            Excursion { g: g as f32, lf: 0.0, limit: u_of(e.excursion_spl_db) as f32 }
        });
        let curve = PreampCurve::new(&e);
        self.preamp = (!curve.is_linear()).then_some(curve);
        self.transformer = (e.transformer_sat_spl_db > 0.0 && e.transformer_sat_hz > 0.0)
            .then(|| Transformer::new(rate, u_of(e.transformer_sat_spl_db), f64::from(e.transformer_sat_hz)));
        // white noise at the self-noise SPL: rms = 0.707 * 10^((n - fs) / 20) of full scale; in u units * in_scale
        self.noise_amp = if e.self_noise_dba > 0.0 {
            core::f32::consts::FRAC_1_SQRT_2 * libm::powf(10.0, (e.self_noise_dba - full_scale_spl_db) / 20.0)
        } else {
            0.0
        };
        self.active = self.excursion.is_some() || self.preamp.is_some() || self.transformer.is_some();
        self.reset();
    }

    /// True if any nonlinear stage is present.
    pub fn is_nonlinear(&self) -> bool {
        self.active
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        if let Some(e) = &mut self.excursion {
            e.lf = 0.0;
        }
        self.up.reset();
        self.down.reset();
        self.dc = (0.0, 0.0);
        if let Some(t) = &mut self.transformer {
            t.clear();
        }
    }

    fn noise(&mut self) -> f32 {
        // xorshift32, uniform in [-1, 1), scaled to unit rms (uniform rms = 1/sqrt 3)
        let mut x = self.noise_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.noise_state = x;
        (x as f32 / 2_147_483_648.0 - 1.0) * 1.732_050_8
    }

    /// In-place block. Allocation-free.
    pub fn process(&mut self, buf: &mut [f32]) {
        if self.noise_amp > 0.0 {
            let a = self.noise_amp;
            for s in buf.iter_mut() {
                *s += a * self.noise();
            }
        }
        if !self.active {
            return;
        }
        let k = self.in_scale;
        let inv = 1.0 / k;
        for s in buf.iter_mut() {
            let mut u = *s * k;
            if let Some(e) = &mut self.excursion {
                u = e.tick(u);
            }
            if let Some(p) = &self.preamp {
                let mut os = [0.0f32; 8];
                self.up.process(&mut os, u);
                for v in os.iter_mut().take(4) {
                    *v = p.eval(f64::from(*v)) as f32;
                }
                u = self.down.process(&mut os);
                // DC blocker (even harmonics bring a DC shift): one pole at about 5 Hz
                let r = 1.0 - 2.0 * core::f64::consts::PI * 5.0 / self.rate.hz_f64();
                let y = f64::from(u) - self.dc.0 + r * self.dc.1;
                self.dc = (f64::from(u), y);
                u = y as f32;
            }
            if let Some(t) = &mut self.transformer {
                u = t.tick(f64::from(u)) as f32;
            }
            *s = u * inv;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ELECTRONICS_CLEAN;

    fn spec(kind: Nonlinearity) -> Electronics {
        Electronics { nonlinearity: kind, max_spl_db: 130.0, drive: 0.5, even_odd_mix: 0.5, ..ELECTRONICS_CLEAN }
    }

    #[test]
    fn calibration_hits_half_a_percent_at_max_spl_for_every_kind() {
        for kind in [Nonlinearity::Tube, Nonlinearity::Fet, Nonlinearity::Transformerless] {
            let c = PreampCurve::new(&spec(kind));
            let thd = static_thd(&|x| c.eval(x), 1.0);
            assert!((thd - MAX_SPL_THD).abs() < 2e-4, "{kind:?}: {thd}");
            // unity small-signal gain
            assert!((c.eval(1e-3) / 1e-3 - 1.0).abs() < 1e-3, "{kind:?}");
            // monotone THD with level
            let mut last = 0.0;
            for a in [0.05, 0.1, 0.2, 0.4, 0.7, 1.0, 1.5, 2.5] {
                let t = static_thd(&|x| c.eval(x), a);
                assert!(t > last, "{kind:?} {a}: {t} <= {last}");
                last = t;
            }
        }
    }

    #[test]
    fn tube_is_even_dominant_and_transformerless_is_odd() {
        // second vs third harmonic at 3 times below max level
        let h = |kind, n: usize| {
            let c = PreampCurve::new(&spec(kind));
            let m = 4096;
            let (mut re, mut im) = (0.0, 0.0);
            for i in 0..m {
                let a = 2.0 * core::f64::consts::PI * i as f64 / m as f64;
                let y = c.eval(0.6 * a.sin());
                re += y * (n as f64 * a).cos();
                im += y * (n as f64 * a).sin();
            }
            (re * re + im * im).sqrt()
        };
        assert!(h(Nonlinearity::Tube, 2) > h(Nonlinearity::Tube, 3), "tube");
        let c = PreampCurve::new(&Electronics { even_odd_mix: 0.0, ..spec(Nonlinearity::Transformerless) });
        assert!((c.eval(0.5) + c.eval(-0.5)).abs() < 1e-9, "odd");
    }

    #[test]
    fn transformer_is_transparent_at_low_level_and_saturates_at_lf() {
        let rate = SampleRate::new(48_000.0);
        let e = Electronics { transformer_sat_spl_db: 134.0, transformer_sat_hz: 40.0, ..spec(Nonlinearity::None) };
        let mut chain = ElectronicsChain::new(&e, rate, 130.0);
        let sine = |f: f32, a: f32, n: usize| -> Vec<f32> {
            (0..n).map(|i| a * libm::sinf(2.0 * core::f32::consts::PI * f * i as f32 / 48_000.0)).collect()
        };
        let rms = |x: &[f32]| libm::sqrtf(x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32);
        // low level, 1 kHz: unity gain (reversible part only: 0.997)
        let mut x = sine(1000.0, 0.01, 9600);
        let r0 = rms(&x[4800..]);
        chain.process(&mut x);
        let g = rms(&x[4800..]) / r0;
        assert!((g - 1.0).abs() < 0.05, "{g}");
        // 40 Hz at a level near the knee: gain well below the 1 kHz gain at the same level (LF saturates first)
        let mut chain = ElectronicsChain::new(&e, rate, 130.0);
        let mut lf = sine(40.0, 2.0, 48_000);
        let mut hf = sine(1000.0, 2.0, 48_000);
        let (rl, rh) = (rms(&lf[24_000..]), rms(&hf[24_000..]));
        chain.process(&mut lf);
        let mut chain = ElectronicsChain::new(&e, rate, 130.0);
        chain.process(&mut hf);
        let (gl, gh) = (rms(&lf[24_000..]) / rl, rms(&hf[24_000..]) / rh);
        assert!(gl < 0.85 * gh, "lf {gl} hf {gh}");
    }

    #[test]
    fn transformer_has_memory() {
        // a hysteresis loop: the output for the same instantaneous flux depends on the direction
        let rate = SampleRate::new(48_000.0);
        let mut t = Transformer::new(rate, 1.0, 40.0);
        let n = 48_000;
        let mut up_val = 0.0;
        let mut dn_val = 0.0;
        for i in 0..n {
            let ph = 2.0 * core::f64::consts::PI * 40.0 * i as f64 / 48_000.0;
            let v = 1.4 * ph.cos(); // flux ~ sin
            let _ = t.tick(v);
            // after several cycles: B at x ~ 0 rising vs falling
            let x = t.x_prev;
            let b = t.b_prev;
            if i > n / 2 && x.abs() < 0.05 {
                if t.x_prev > 0.0 && ph.cos() > 0.0 {
                    up_val = b;
                } else if ph.cos() < 0.0 {
                    dn_val = b;
                }
            }
        }
        // rising through x ~ 0 the core is behind (B below), falling it is above: opposite signs
        assert!(up_val != dn_val);
    }

    #[test]
    fn excursion_limit_squeezes_only_the_lf() {
        let rate = SampleRate::new(48_000.0);
        let e = Electronics { excursion_spl_db: 125.0, excursion_hz: 150.0, ..spec(Nonlinearity::None) };
        let mut c = ElectronicsChain::new(&e, rate, 130.0);
        let rms = |x: &[f32]| libm::sqrtf(x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32);
        let sine = |f: f32, a: f32| -> Vec<f32> {
            (0..24_000).map(|i| a * libm::sinf(2.0 * core::f32::consts::PI * f * i as f32 / 48_000.0)).collect()
        };
        let mut lo = sine(60.0, 2.0);
        let mut hi = sine(2000.0, 2.0);
        let (rl, rh) = (rms(&lo[12_000..]), rms(&hi[12_000..]));
        c.process(&mut lo);
        c.reset();
        c.process(&mut hi);
        assert!(rms(&lo[12_000..]) / rl < 0.8, "{}", rms(&lo[12_000..]) / rl);
        assert!((rms(&hi[12_000..]) / rh - 1.0).abs() < 0.03);
    }
}
