//! The string driven into its pole (docs/pickup-simulation.md 1.3): the magnetic map's contact must not alias. The
//! same string motion is run through the first-order ADAA of the map at the host rate (48 kHz) and at four times it
//! (192 kHz, the reference). The power the 48 kHz output puts in 16 to 22 kHz, where folded harmonics land, is
//! compared with the reference's. The previous map floored the height with a hard clamp (a derivative kink at the
//! contact, which ADAA does not remove); it is kept here as the comparison, so the test fails for it and passes for
//! the soft contact.

use core::f64::consts::PI;
use lm_modeling::pickup::pole::{PoleMap, REF_GAP_M};

/// The previous map: the height clamped at 5 % of the gap. Its antiderivative and flux, as they were.
struct HardClamp {
    gap: f64,
    r2: f64,
    norm: f64,
    phi0: f64,
}

impl HardClamp {
    fn new(gap: f64, r: f64) -> Self {
        let r2 = r * r;
        let slope_ref = r2 / (REF_GAP_M * REF_GAP_M + r2).powf(1.5);
        let phi0 = 1.0 - gap / (gap * gap + r2).sqrt();
        Self { gap, r2, norm: 1.0 / slope_ref, phi0 }
    }
    fn h(&self, x: f64) -> f64 {
        (self.gap - x).max(0.05 * self.gap)
    }
    fn phi(&self, h: f64) -> f64 {
        1.0 - h / (h * h + self.r2).sqrt()
    }
    fn big(&self, h: f64) -> f64 {
        (h * h + self.r2).sqrt() - h
    }
    fn antiderivative(&self, x: f64) -> f64 {
        let h = self.h(x);
        self.norm * ((self.big(h) - self.big(self.gap)) - self.phi0 * (self.gap - h))
    }
}

/// The first-order ADAA of a map's flux along a sampled displacement, times the sample rate: the EMF.
fn adaa_emf(x: &[f64], fs: f64, antideriv: impl Fn(f64) -> f64, flux: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(x.len());
    let (mut x1, mut f1) = (x[0], antideriv(x[0]));
    let mut prev = flux(x[0]);
    for &xn in &x[1..] {
        let fnow = antideriv(xn);
        let dx = xn - x1;
        let d = if dx.abs() > 1e-10 { (fnow - f1) / dx } else { flux(0.5 * (xn + x1)) };
        out.push(fs * (d - prev));
        prev = d;
        x1 = xn;
        f1 = fnow;
    }
    out
}

/// The string's displacement `amp sin(2 pi f0 t)` sampled at `fs`.
fn motion(fs: f64, amp: f64, f0: f64, seconds: f64) -> Vec<f64> {
    (0..(fs * seconds) as usize).map(|i| amp * (2.0 * PI * f0 * i as f64 / fs).sin()).collect()
}

/// The complex amplitude of `x` (sampled at `fs`) at frequency `f`, per sample: comparable across sample rates.
fn bin(x: &[f64], fs: f64, f: f64) -> (f64, f64) {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let w = 2.0 * PI * f * i as f64 / fs;
        re += v * w.cos();
        im += v * w.sin();
    }
    (re / x.len() as f64, im / x.len() as f64)
}

/// The error the sampling at 48 kHz adds, in dB: the energy of the 48 kHz output's spectrum that differs from the
/// 192 kHz reference's, over the reference's energy, for the bins 50 Hz to 24 kHz (aliasing lands in them).
fn alias_error_db(amp: f64, f0: f64, gap: f64, hard: bool) -> f64 {
    let r = 0.0016;
    let run = |fs: f64| {
        let x = motion(fs, amp, f0, 0.5);
        if hard {
            let m = HardClamp::new(gap, r);
            adaa_emf(&x, fs, |v| m.antiderivative(v), |v| m.norm * (m.phi(m.h(v)) - m.phi0))
        } else {
            let m = PoleMap::new(gap, r);
            adaa_emf(&x, fs, |v| m.antiderivative(v), |v| m.flux(v))
        }
    };
    let lo = run(48_000.0);
    let hi = run(192_000.0);
    assert!(lo.iter().chain(&hi).all(|v| v.is_finite()));
    let (mut diff, mut total) = (0.0, 0.0);
    let mut f = 50.0;
    while f < 24_000.0 {
        let (a, b) = bin(&lo, 48_000.0, f);
        let (c, d) = bin(&hi, 192_000.0, f);
        diff += (a - c).powi(2) + (b - d).powi(2);
        total += c * c + d * d;
        f += 50.0;
    }
    10.0 * (diff / total).log10()
}

#[test]
fn the_soft_contact_does_not_alias_where_the_hard_clamp_did() {
    // 500 Hz, 3.1 mm into a 3 mm gap: the string runs through the rest point into the pole
    let (amp, f0, gap) = (3.1e-3, 500.0, 3e-3);
    let hard = alias_error_db(amp, f0, gap, true);
    let soft = alias_error_db(amp, f0, gap, false);
    println!("48 kHz error against 192 kHz: hard clamp {hard:+.2} dB, soft contact {soft:+.2} dB");
    assert!(soft < hard, "the soft contact aliases less: {soft:+.2} dB against {hard:+.2} dB");
    assert!(soft < -30.0, "the soft contact's error is 30 dB under the reference: {soft:+.2} dB");
}

#[test]
fn a_deep_drive_stays_bounded_and_finite() {
    let x = motion(48_000.0, 3.3e-3, 300.0, 0.5);
    let m = PoleMap::new(3e-3, 0.0016);
    let e = adaa_emf(&x, 48_000.0, |v| m.antiderivative(v), |v| m.flux(v));
    let peak = e.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    assert!(peak.is_finite() && peak > 0.0 && peak < 1e3, "bounded: {peak}");
}
