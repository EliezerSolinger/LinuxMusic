//! The filters the graphs' curves are made of: Calf's `biquad_coeffs` (`calf/biquad.h`) with the design functions the
//! units use and the gain at a frequency, as Calf's `freq_gain` computes it. The GUI draws from the parameters alone, so
//! it designs the same sections as the units' DSP does (the ports' own are in `lm-plugins-effects`, which the GUI does
//! not depend on).

use std::f64::consts::PI;

/// One section: `H(z) = (a0 + a1 z^-1 + a2 z^-2) / (1 + b1 z^-1 + b2 z^-2)`
#[derive(Clone, Copy, Debug)]
pub struct Bq {
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
    pub b1: f64,
    pub b2: f64,
}

impl Default for Bq {
    fn default() -> Self {
        Bq { a0: 1.0, a1: 0.0, a2: 0.0, b1: 0.0, b2: 0.0 }
    }
}

impl Bq {
    pub fn lp_rbj(fc: f32, q: f32, sr: f32, gain: f32) -> Bq {
        let omega = 2.0 * PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        let a2 = f64::from(gain) * inv * (1.0 - cs) * 0.5;
        Bq { a0: a2, a1: a2 + a2, a2, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
    }

    pub fn hp_rbj(fc: f32, q: f32, sr: f32, gain: f32) -> Bq {
        let omega = 2.0 * PI * f64::from(fc) / f64::from(sr);
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * f64::from(q));
        let inv = 1.0 / (1.0 + alpha);
        let a0 = f64::from(gain) * inv * (1.0 + cs) / 2.0;
        Bq { a0, a1: -2.0 * a0, a2: a0, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
    }

    pub fn bp_rbj(fc: f64, q: f64, sr: f64, gain: f64) -> Bq {
        let omega = 2.0 * PI * fc / sr;
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        Bq { a0: gain * inv * alpha, a1: 0.0, a2: -gain * inv * alpha, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
    }

    pub fn br_rbj(fc: f64, q: f64, sr: f64, gain: f64) -> Bq {
        let omega = 2.0 * PI * fc / sr;
        let (sn, cs) = (omega.sin(), omega.cos());
        let alpha = sn / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        Bq { a0: gain * inv, a1: -gain * inv * 2.0 * cs, a2: gain * inv, b1: -2.0 * cs * inv, b2: (1.0 - alpha) * inv }
    }

    /// `set_allpass(freq, pole_r, sr)`: Calf's bilinear second-order all-pass, the frequency held under 0.49 sr
    pub fn allpass(freq: f32, pole_r: f32, sr: f32) -> Bq {
        let f = if f64::from(freq) > f64::from(sr) * 0.49 { (f64::from(sr) * 0.49) as f32 } else { freq };
        let a = (PI * f64::from(f) / f64::from(sr)).tan();
        let q = f64::from(pole_r);
        let (aa0, aa1, aa2, ab0, ab1, ab2) = (a * a + q * q, -2.0 * a, 1.0, a * a + q * q, 2.0 * a, 1.0);
        let n = 1.0 / (ab0 + ab1 + ab2);
        Bq {
            a0: (aa0 + aa1 + aa2) * n,
            a1: 2.0 * (aa0 - aa2) * n,
            a2: (aa0 - aa1 + aa2) * n,
            b1: 2.0 * (ab0 - ab2) * n,
            b2: (ab0 - ab1 + ab2) * n,
        }
    }

    /// RBJ's peaking equaliser; `peak` is the linear gain at the peak
    pub fn peak_rbj(freq: f64, q: f64, peak: f64, sr: f64) -> Bq {
        let a = peak.sqrt();
        let w0 = freq * 2.0 * PI * (1.0 / sr);
        let alpha = w0.sin() / (2.0 * q);
        let ib0 = 1.0 / (1.0 + alpha / a);
        let a1 = -2.0 * w0.cos() * ib0;
        Bq { a0: ib0 * (1.0 + alpha * a), a1, a2: ib0 * (1.0 - alpha * a), b1: a1, b2: ib0 * (1.0 - alpha / a) }
    }

    pub fn high_shelf_rbj(freq: f32, q: f32, peak: f32, sr: f32) -> Bq {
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
        Bq { a0: a0 * ib0, a1: a1 * ib0, a2: a2 * ib0, b1: b1 * ib0, b2: b2 * ib0 }
    }

    pub fn low_shelf_rbj(freq: f32, q: f32, peak: f32, sr: f32) -> Bq {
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
        Bq { a0: a0 * ib0, a1: a1 * ib0, a2: a2 * ib0, b1: b1 * ib0, b2: b2 * ib0 }
    }

    /// H(z) at `freq`, as a complex number (re, im)
    pub fn h(&self, freq: f64, sr: f64) -> (f64, f64) {
        let w = freq * 2.0 * PI / sr;
        let z = (w.cos(), -w.sin());
        let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
        let z2 = mul(z, z);
        let num = (self.a0 + self.a1 * z.0 + self.a2 * z2.0, self.a1 * z.1 + self.a2 * z2.1);
        let den = (1.0 + self.b1 * z.0 + self.b2 * z2.0, self.b1 * z.1 + self.b2 * z2.1);
        let d = den.0 * den.0 + den.1 * den.1;
        if d <= 0.0 {
            return (0.0, 0.0);
        }
        mul(num, (den.0 / d, -den.1 / d))
    }

    /// `freq_gain(freq, sr)`: |H| at `freq`
    pub fn gain(&self, freq: f64, sr: f64) -> f64 {
        let h = self.h(freq, sr);
        h.0.hypot(h.1)
    }
}

/// `biquad_filter_module::calculate_filter(freq, q, mode, gain)`: the sections of the 13 filter types (Calf's order:
/// the 12/24/36 dB low-passes and high-passes, the 6/12/18 dB band-passes and band-rejects, the all-pass), and their
/// gain at a frequency
pub fn filter_module(freq: f32, q: f32, mode: usize, sr: f32, gain: f32) -> (Bq, usize) {
    let root_q = |order: usize| (f64::from(q).powf(1.0 / order as f64)) as f32;
    match mode {
        0..=2 => {
            let order = mode + 1;
            (Bq::lp_rbj(freq, root_q(order), sr, gain), order)
        }
        3..=5 => {
            let order = mode - 2;
            (Bq::hp_rbj(freq, root_q(order), sr, gain), order)
        }
        6..=8 => {
            let order = mode - 5;
            (Bq::bp_rbj(f64::from(freq), f64::from(q).powf(1.0 / order as f64), f64::from(sr), f64::from(gain)), order)
        }
        9..=11 => {
            let order = mode - 8;
            (Bq::br_rbj(f64::from(freq), order as f64 * 0.1 * f64::from(q), f64::from(sr), f64::from(gain)), order)
        }
        _ => (Bq::allpass(freq, 1.0, sr), 3),
    }
}

/// The gain of `order` equal sections
pub fn cascade_gain(s: &Bq, order: usize, freq: f64, sr: f64) -> f64 {
    let g = s.gain(freq, sr);
    (0..order).fold(1.0, |a, _| a * g)
}

/// `crossover`'s sections (`audio_fx.cpp`): the splits' low- and high-pass filters of a mode (0 for LR2, 1 for LR4, 2
/// for LR8), with the splits set the way Calf sets them (one at a time, each held between its neighbours, repeated
/// until they settle), and the bands' response
#[derive(Clone, Debug)]
pub struct Crossover {
    pub bands: usize,
    pub mode: i32,
    pub sr: f32,
    pub freq: Vec<f32>,
    lp: Vec<[Bq; 4]>,
    hp: Vec<[Bq; 4]>,
}

impl Crossover {
    /// `bands` bands and their `bands - 1` splits at `targets`
    pub fn new(bands: usize, mode: i32, sr: f32, targets: &[f32]) -> Crossover {
        let mut x = Crossover {
            bands,
            mode,
            sr,
            freq: vec![1.0; bands],
            lp: vec![[Bq::default(); 4]; bands],
            hp: vec![[Bq::default(); 4]; bands],
        };
        // Calf calls `set_filter` for every split at each run of the host: it takes a few runs to settle
        for _ in 0..4 {
            for (b, f) in targets.iter().enumerate().take(bands.saturating_sub(1)) {
                x.set_filter(b, *f);
            }
        }
        x
    }

    fn set_filter(&mut self, b: usize, f: f32) {
        let mut f = f;
        if b > 0 {
            f = f.max(self.freq[b - 1] * 1.1);
        }
        if b + 2 < self.bands {
            f = f.min(self.freq[b + 1] * 0.9);
        }
        f = f.clamp(10.0, 20_000.0);
        self.freq[b] = f;
        let q = match self.mode {
            1 => std::f32::consts::FRAC_1_SQRT_2,
            2 => 0.54,
            _ => 0.5,
        };
        let sr = self.sr;
        let (lp0, hp0) = (Bq::lp_rbj(f, q, sr, 1.0), Bq::hp_rbj(f, q, sr, 1.0));
        if self.mode > 1 {
            let (lp1, hp1) = (Bq::lp_rbj(f, 1.34, sr, 1.0), Bq::hp_rbj(f, 1.34, sr, 1.0));
            self.lp[b] = [lp0, lp1, lp0, lp1];
            self.hp[b] = [hp0, hp1, hp0, hp1];
        } else {
            self.lp[b] = [lp0, lp0, lp0, lp0];
            self.hp[b] = [hp0, hp0, hp0, hp0];
        }
    }

    fn count(&self) -> usize {
        match self.mode {
            1 => 2,
            2 => 4,
            _ => 1,
        }
    }

    /// `crossover::get_graph`: the gain of band `b` (times its `level`) at `freq`
    pub fn band_gain(&self, b: usize, level: f64, freq: f64) -> f64 {
        let mut ret = 1.0;
        for f in 0..self.count() {
            if b + 1 < self.bands {
                ret *= self.lp[b][f].gain(freq, f64::from(self.sr));
            }
            if b > 0 {
                ret *= self.hp[b - 1][f].gain(freq, f64::from(self.sr));
            }
        }
        ret * level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bell_reads_its_gain_at_its_centre() {
        let b = Bq::peak_rbj(1000.0, 1.0, 10f64.powf(6.0 / 20.0), 48_000.0);
        let db = 20.0 * b.gain(1000.0, 48_000.0).log10();
        assert!((db - 6.0).abs() < 0.2, "{db}");
        assert!((b.gain(40.0, 48_000.0) - 1.0).abs() < 0.02);
    }

    #[test]
    fn a_crossover_splits_into_bands_that_sum_flat_in_power() {
        let x = Crossover::new(4, 1, 48_000.0, &[120.0, 1000.0, 6000.0]);
        assert_eq!(x.freq[0], 120.0);
        assert_eq!(x.freq[1], 1000.0);
        assert_eq!(x.freq[2], 6000.0);
        // each band is -6 dB at its split
        let at = 20.0 * x.band_gain(0, 1.0, 120.0).log10();
        assert!((at + 6.0).abs() < 0.5, "{at}");
        assert!(x.band_gain(3, 1.0, 100.0) < 0.01);
    }
}
