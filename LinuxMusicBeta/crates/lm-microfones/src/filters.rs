//! Small filter kit of the mic engine: RBJ biquads (designed in f64, state in f32), the band splitter shared by
//! all the mics of one source, and the fit of a magnitude table to a cascade of minimum-phase biquads.
//!
//! Peaking and shelving RBJ sections are minimum phase by construction (poles and zeros inside the unit circle for
//! positive Q and finite gain), so a cascade of them reproduces a magnitude curve with the minimum-phase phase
//! (microphone-simulation.md 5.3: "magnitude-only + minimum-phase construction for the on-axis curve").

use crate::model::ResponsePoint;
use crate::{N_BANDS, SampleRate};
use core::f64::consts::PI;

/// Most sections of one fitted response.
pub const MAX_SECTIONS: usize = 8;
/// Longest block the splitter handles in one call.
pub const MAX_SPLIT: usize = 4096;

/// Coefficients of one biquad, normalised so `a0 = 1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadCoefs {
    /// Feed-forward.
    pub b: [f64; 3],
    /// Feedback `a1, a2`.
    pub a: [f64; 2],
}

impl BiquadCoefs {
    /// The identity section.
    pub const IDENTITY: Self = Self { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };

    fn from_raw(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { b: [b[0] / a[0], b[1] / a[0], b[2] / a[0]], a: [a[1] / a[0], a[2] / a[0]] }
    }

    /// Peaking EQ (RBJ): `gain_db` at `f0`, bandwidth by `q`.
    pub fn peaking(fs: f64, f0: f64, q: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let al = w.sin() / (2.0 * q);
        let c = w.cos();
        Self::from_raw([1.0 + al * a, -2.0 * c, 1.0 - al * a], [1.0 + al / a, -2.0 * c, 1.0 - al / a])
    }

    /// Low shelf (RBJ, shelf slope `S = 1` scaled by `q`): `gain_db` below `f0`.
    pub fn low_shelf(fs: f64, f0: f64, q: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let (s, c) = (w.sin(), w.cos());
        let al = s / (2.0 * q);
        let sq = 2.0 * a.sqrt() * al;
        Self::from_raw(
            [
                a * ((a + 1.0) - (a - 1.0) * c + sq),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - sq),
            ],
            [(a + 1.0) + (a - 1.0) * c + sq, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - sq],
        )
    }

    /// High shelf (RBJ): `gain_db` above `f0`.
    pub fn high_shelf(fs: f64, f0: f64, q: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let (s, c) = (w.sin(), w.cos());
        let al = s / (2.0 * q);
        let sq = 2.0 * a.sqrt() * al;
        Self::from_raw(
            [
                a * ((a + 1.0) + (a - 1.0) * c + sq),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - sq),
            ],
            [(a + 1.0) - (a - 1.0) * c + sq, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - sq],
        )
    }

    /// Butterworth-type 2-pole low-pass (`q = 1/sqrt(2)` for Butterworth).
    pub fn lowpass(fs: f64, f0: f64, q: f64) -> Self {
        let w = 2.0 * PI * f0 / fs;
        let al = w.sin() / (2.0 * q);
        let c = w.cos();
        Self::from_raw([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al])
    }

    /// Butterworth-type 2-pole high-pass.
    pub fn highpass(fs: f64, f0: f64, q: f64) -> Self {
        let w = 2.0 * PI * f0 / fs;
        let al = w.sin() / (2.0 * q);
        let c = w.cos();
        Self::from_raw([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al])
    }

    /// 2-pole all-pass with the phase of the Butterworth/LR4 crossover at `f0`.
    pub fn allpass(fs: f64, f0: f64, q: f64) -> Self {
        let w = 2.0 * PI * f0 / fs;
        let al = w.sin() / (2.0 * q);
        let c = w.cos();
        Self::from_raw([1.0 - al, -2.0 * c, 1.0 + al], [1.0 + al, -2.0 * c, 1.0 - al])
    }

    /// Magnitude (linear) at `f` Hz.
    pub fn magnitude(&self, fs: f64, f: f64) -> f64 {
        let w = 2.0 * PI * f / fs;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (nr, ni) = (self.b[0] + self.b[1] * c1 + self.b[2] * c2, -(self.b[1] * s1 + self.b[2] * s2));
        let (dr, di) = (1.0 + self.a[0] * c1 + self.a[1] * c2, -(self.a[0] * s1 + self.a[1] * s2));
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    }
}

/// A biquad with its state (transposed direct form II).
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// From coefficients.
    pub fn new(c: BiquadCoefs) -> Self {
        Self {
            b0: c.b[0] as f32,
            b1: c.b[1] as f32,
            b2: c.b[2] as f32,
            a1: c.a[0] as f32,
            a2: c.a[1] as f32,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Replace the coefficients, keep the state.
    pub fn set(&mut self, c: BiquadCoefs) {
        *self = Self { z1: self.z1, z2: self.z2, ..Self::new(c) };
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// One section of a fitted response.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// 0 peaking, 1 low shelf, 2 high shelf.
    pub kind: u8,
    /// Centre or corner frequency in Hz.
    pub f0: f64,
    /// Quality factor.
    pub q: f64,
    /// Gain in dB.
    pub gain_db: f64,
}

impl Section {
    fn coefs(&self, fs: f64) -> BiquadCoefs {
        match self.kind {
            0 => BiquadCoefs::peaking(fs, self.f0, self.q, self.gain_db),
            1 => BiquadCoefs::low_shelf(fs, self.f0, self.q, self.gain_db),
            _ => BiquadCoefs::high_shelf(fs, self.f0, self.q, self.gain_db),
        }
    }
}

/// A cascade of at most [`MAX_SECTIONS`] minimum-phase biquads fitted to a magnitude table.
#[derive(Clone, Debug)]
pub struct ResponseEq {
    sections: [Biquad; MAX_SECTIONS],
    n: usize,
    coefs: [BiquadCoefs; MAX_SECTIONS],
    rate: SampleRate,
}

/// Dense log-frequency grid used by the fit.
fn grid(fs: f64) -> Vec<f64> {
    let top = (0.45 * fs).min(18_000.0);
    let (lo, n) = (40.0f64, 120usize);
    (0..n).map(|i| lo * (top / lo).powf(i as f64 / (n - 1) as f64)).collect()
}

/// Table value at `f` (linear in dB over log frequency, held flat outside).
pub fn table_db(table: &[ResponsePoint], f: f64) -> f64 {
    if table.is_empty() {
        return 0.0;
    }
    if f <= f64::from(table[0].hz) {
        return f64::from(table[0].db);
    }
    for w in table.windows(2) {
        let (a, b) = (w[0], w[1]);
        if f <= f64::from(b.hz) {
            let t = (f / f64::from(a.hz)).ln() / (f64::from(b.hz) / f64::from(a.hz)).ln();
            return f64::from(a.db) * (1.0 - t) + f64::from(b.db) * t;
        }
    }
    f64::from(table[table.len() - 1].db)
}

fn total_db(secs: &[Section], fs: f64, f: f64) -> f64 {
    secs.iter().map(|s| 20.0 * s.coefs(fs).magnitude(fs, f).log10()).sum()
}

fn rms_error(secs: &[Section], fs: f64, g: &[f64], target: &[f64]) -> f64 {
    let e: f64 = g.iter().zip(target).map(|(&f, &t)| (total_db(secs, fs, f) - t).powi(2)).sum();
    (e / g.len() as f64).sqrt()
}

/// Fit a cascade to `table` (frequency, dB). Greedy: add the section that most reduces the error, then refine all
/// sections by coordinate descent. Offline-style work done in `new`; deterministic.
pub fn fit_sections(table: &[ResponsePoint], rate: SampleRate, max_sections: usize) -> Vec<Section> {
    let fs = rate.hz_f64();
    let g = grid(fs);
    let target: Vec<f64> = g.iter().map(|&f| table_db(table, f)).collect();
    let mut secs: Vec<Section> = Vec::new();
    if table.is_empty() {
        return secs;
    }
    let max_sections = max_sections.min(MAX_SECTIONS);
    let mut err = rms_error(&secs, fs, &g, &target);
    while secs.len() < max_sections && err > 0.15 {
        let resid: Vec<f64> = g.iter().zip(&target).map(|(&f, &t)| t - total_db(&secs, fs, f)).collect();
        // the largest smoothed residual
        let (mut bi, mut bv) = (0usize, 0.0f64);
        for i in 0..g.len() {
            let lo = i.saturating_sub(2);
            let hi = (i + 3).min(g.len());
            let m: f64 = resid[lo..hi].iter().sum::<f64>() / (hi - lo) as f64;
            if m.abs() > bv.abs() {
                bv = m;
                bi = i;
            }
        }
        let cands = [
            Section { kind: 0, f0: g[bi], q: 1.0, gain_db: bv },
            Section { kind: 1, f0: g[bi], q: 0.7, gain_db: bv },
            Section { kind: 2, f0: g[bi], q: 0.7, gain_db: bv },
        ];
        let mut best: Option<(f64, Section)> = None;
        for mut c in cands {
            refine_one(&mut secs, &mut c, fs, &g, &target);
            let mut trial = secs.clone();
            trial.push(c);
            let e = rms_error(&trial, fs, &g, &target);
            if best.is_none_or(|(be, _)| e < be) {
                best = Some((e, c));
            }
        }
        let (e, c) = best.unwrap();
        if e > err - 0.02 {
            break;
        }
        secs.push(c);
        err = e;
    }
    // global refinement
    for _ in 0..6 {
        for i in 0..secs.len() {
            let mut c = secs.remove(i);
            refine_one(&mut secs, &mut c, fs, &g, &target);
            secs.insert(i, c);
        }
    }
    secs
}

/// Coordinate descent on the three parameters of `c` with the other sections fixed.
fn refine_one(others: &mut Vec<Section>, c: &mut Section, fs: f64, g: &[f64], target: &[f64]) {
    let eval = |others: &mut Vec<Section>, s: Section| -> f64 {
        others.push(s);
        let e = rms_error(others, fs, g, target);
        others.pop();
        e
    };
    let mut best = eval(others, *c);
    let (fmin, fmax) = (g[0], g[g.len() - 1]);
    let mut steps = (0.25f64, 1.0f64, 0.25f64); // log2 f, dB, log2 q
    for _ in 0..24 {
        let mut improved = false;
        for dim in 0..3 {
            for sgn in [-1.0, 1.0] {
                let mut t = *c;
                match dim {
                    0 => t.f0 = (c.f0 * 2f64.powf(sgn * steps.0)).clamp(fmin, fmax),
                    1 => t.gain_db = (c.gain_db + sgn * steps.1).clamp(-30.0, 30.0),
                    _ => t.q = (c.q * 2f64.powf(sgn * steps.2)).clamp(0.3, 8.0),
                }
                let e = eval(others, t);
                if e < best - 1e-9 {
                    best = e;
                    *c = t;
                    improved = true;
                }
            }
        }
        if !improved {
            steps = (steps.0 * 0.5, steps.1 * 0.5, steps.2 * 0.5);
        }
    }
}

impl ResponseEq {
    /// A flat (empty) cascade.
    pub fn flat(rate: SampleRate) -> Self {
        Self {
            sections: [Biquad::new(BiquadCoefs::IDENTITY); MAX_SECTIONS],
            n: 0,
            coefs: [BiquadCoefs::IDENTITY; MAX_SECTIONS],
            rate,
        }
    }

    /// Fit a table (allocates while fitting; the result does not allocate again).
    pub fn fit(table: &[ResponsePoint], rate: SampleRate, max_sections: usize) -> Self {
        let mut eq = Self::flat(rate);
        let secs = fit_sections(table, rate, max_sections);
        for (i, s) in secs.iter().enumerate() {
            eq.coefs[i] = s.coefs(rate.hz_f64());
            eq.sections[i] = Biquad::new(eq.coefs[i]);
        }
        eq.n = secs.len();
        eq
    }

    /// Number of sections in use.
    pub fn len(&self) -> usize {
        self.n
    }

    /// True for a flat response.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        for s in &mut self.sections {
            s.reset();
        }
    }

    /// In-place block.
    pub fn process(&mut self, buf: &mut [f32]) {
        for s in &mut self.sections[..self.n] {
            for x in buf.iter_mut() {
                *x = s.tick(*x);
            }
        }
    }

    /// The cascade's magnitude in dB at `f`.
    pub fn magnitude_db(&self, f: f64) -> f64 {
        let fs = self.rate.hz_f64();
        self.coefs[..self.n].iter().map(|c| 20.0 * c.magnitude(fs, f).log10()).sum()
    }

    /// RMS error in dB of the fit against `table` on the fit grid.
    pub fn fit_error_db(&self, table: &[ResponsePoint]) -> f64 {
        let g = grid(self.rate.hz_f64());
        let e: f64 = g.iter().map(|&f| (self.magnitude_db(f) - table_db(table, f)).powi(2)).sum();
        (e / g.len() as f64).sqrt()
    }
}

/// The crossovers between the bands: the interior of [`crate::BAND_EDGES_HZ`] (the same edges the Surrey tables
/// were computed on).
pub fn band_edges() -> [f32; N_BANDS - 1] {
    let e = crate::BAND_EDGES_HZ;
    core::array::from_fn(|i| e[i + 1])
}

/// The band splitter, one per source, shared by every mic that hears it (microphone-simulation.md 5.3).
///
/// A cascade of Linkwitz-Riley 4th order crossovers: `band_k = AP_{k+1..} LP_k(rest_k)`, `rest_{k+1} = HP_k(rest_k)`.
/// `LP + HP` of an LR4 pair is an all-pass, and each lower band is passed through the all-passes of the later
/// crossovers, so the bands sum back to an all-pass version of the input: flat magnitude, no ripple when recombined
/// whatever the per-band gains do (they only vary smoothly between neighbours).
#[derive(Clone, Debug)]
pub struct BandSplitter {
    lp: [[Biquad; 2]; N_BANDS - 1],
    hp: [[Biquad; 2]; N_BANDS - 1],
    ap: [[Biquad; N_BANDS - 2]; N_BANDS - 1],
    bands: Vec<Vec<f32>>,
    rest: Vec<f32>,
    /// Frames of the last `split`.
    len: usize,
}

impl BandSplitter {
    /// Build (allocates).
    pub fn new(rate: SampleRate) -> Self {
        let fs = rate.hz_f64();
        let edges = band_edges();
        let q = core::f64::consts::FRAC_1_SQRT_2;
        let id = Biquad::new(BiquadCoefs::IDENTITY);
        let mut lp = [[id; 2]; N_BANDS - 1];
        let mut hp = [[id; 2]; N_BANDS - 1];
        let mut ap = [[id; N_BANDS - 2]; N_BANDS - 1];
        for k in 0..N_BANDS - 1 {
            let f = f64::from(edges[k]).min(0.45 * fs);
            lp[k] = [Biquad::new(BiquadCoefs::lowpass(fs, f, q)); 2];
            hp[k] = [Biquad::new(BiquadCoefs::highpass(fs, f, q)); 2];
            for j in k + 1..N_BANDS - 1 {
                ap[k][j - k - 1] = Biquad::new(BiquadCoefs::allpass(fs, f64::from(edges[j]).min(0.45 * fs), q));
            }
        }
        Self { lp, hp, ap, bands: vec![vec![0.0; MAX_SPLIT]; N_BANDS], rest: vec![0.0; MAX_SPLIT], len: 0 }
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        for k in 0..N_BANDS - 1 {
            for b in self.lp[k].iter_mut().chain(self.hp[k].iter_mut()).chain(self.ap[k].iter_mut()) {
                b.reset();
            }
        }
    }

    /// Split `x` (at most [`MAX_SPLIT`] frames; longer input is cut to that length, debug builds assert). Allocation-free
    /// and panic-free: this runs on the audio thread.
    pub fn split(&mut self, x: &[f32]) {
        debug_assert!(x.len() <= MAX_SPLIT, "block longer than MAX_SPLIT");
        let n = x.len().min(MAX_SPLIT);
        self.len = n;
        self.rest[..n].copy_from_slice(&x[..n]);
        for k in 0..N_BANDS - 1 {
            let n_ap = N_BANDS - 2 - k;
            for i in 0..n {
                let r = self.rest[i];
                let m = self.lp[k][0].tick(r);
                let mut l = self.lp[k][1].tick(m);
                for a in &mut self.ap[k][..n_ap] {
                    l = a.tick(l);
                }
                self.bands[k][i] = l;
                let h = self.hp[k][0].tick(r);
                self.rest[i] = self.hp[k][1].tick(h);
            }
        }
        self.bands[N_BANDS - 1][..n].copy_from_slice(&self.rest[..n]);
    }

    /// The bands of the last `split` of `n` frames, in `BAND_CENTERS_HZ` order, ready for `MicEngine::process`.
    pub fn bands(&self, n: usize) -> [&[f32]; N_BANDS] {
        let n = n.min(self.len);
        core::array::from_fn(|b| &self.bands[b][..n])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f32 = 48_000.0;

    fn rate() -> SampleRate {
        SampleRate::new(FS)
    }

    fn rms(x: &[f32]) -> f32 {
        libm::sqrtf(x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32)
    }

    fn sine(f: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| libm::sinf(2.0 * core::f32::consts::PI * f * i as f32 / FS)).collect()
    }

    #[test]
    fn splitter_sums_back_flat_and_separates() {
        let mut s = BandSplitter::new(rate());
        let n = 4096;
        // the sum is an all-pass of the input: equal level at any frequency
        for f in [60.0f32, 125.0, 210.0, 595.0, 1000.0, 1414.0, 3000.0, 5657.0, 9000.0] {
            s.reset();
            let t = sine(f, n);
            s.split(&t);
            let b = s.bands(n);
            let sum: Vec<f32> = (2048..n).map(|i| (0..N_BANDS).map(|k| b[k][i]).sum()).collect();
            let g = rms(&sum) / rms(&t[2048..]);
            assert!((g - 1.0).abs() < 0.03, "{f} Hz: sum gain {g}");
        }
        // a 125 Hz tone lives in band 0; a 1 kHz tone in band 2
        let mut s = BandSplitter::new(rate());
        for (f, band) in [(125.0, 0usize), (1000.0, 2), (8000.0, 5)] {
            s.reset();
            let t = sine(f, n);
            s.split(&t);
            let b = s.bands(n);
            let own = rms(&b[band][2048..]);
            for k in 0..N_BANDS {
                // the subtractive split is exact in sum but leaks into the neighbours (about -4 dB at worst)
                let lim = if k.abs_diff(band) == 1 { 0.65 } else { 0.25 };
                if k != band {
                    assert!(rms(&b[k][2048..]) < lim * own, "{f} Hz leaks into band {k}: {}", rms(&b[k][2048..]) / own);
                }
            }
        }
    }

    #[test]
    fn rbj_sections_have_the_asked_gain() {
        let fs = f64::from(FS);
        let c = BiquadCoefs::peaking(fs, 1000.0, 1.0, 6.0);
        assert!((20.0 * c.magnitude(fs, 1000.0).log10() - 6.0).abs() < 1e-6);
        let c = BiquadCoefs::low_shelf(fs, 200.0, 0.7, -9.0);
        assert!((20.0 * c.magnitude(fs, 20.0).log10() + 9.0).abs() < 0.2);
        let c = BiquadCoefs::high_shelf(fs, 6000.0, 0.7, 4.0);
        assert!((20.0 * c.magnitude(fs, 18_000.0).log10() - 4.0).abs() < 0.3);
    }

    #[test]
    fn fit_recovers_a_curve_to_under_a_decibel() {
        // a presence peak, a bass roll-off and an HF fall, like a dynamic mic
        let table: Vec<ResponsePoint> = [
            (80.0, -10.0),
            (100.0, -7.0),
            (200.0, -2.0),
            (500.0, 0.0),
            (1000.0, 0.0),
            (3000.0, 4.0),
            (5000.0, 5.0),
            (8000.0, 1.0),
            (12000.0, -5.0),
            (16000.0, -9.0),
        ]
        .iter()
        .map(|&(hz, db)| ResponsePoint { hz, db })
        .collect();
        let eq = ResponseEq::fit(&table, rate(), MAX_SECTIONS);
        assert!(eq.len() >= 2);
        let e = eq.fit_error_db(&table);
        assert!(e < 1.0, "rms {e} dB with {} sections", eq.len());
        // and the digital filter really has that magnitude (the engine's biquads, measured with a tone)
        let mut eq = eq;
        let t = sine(5000.0, 8192);
        let mut y = t.clone();
        eq.process(&mut y);
        let got = 20.0 * libm::log10f(rms(&y[4096..]) / rms(&t[4096..]));
        assert!((f64::from(got) - table_db(&table, 5000.0)).abs() < 1.2, "{got}");
    }

    #[test]
    fn a_flat_table_gives_an_empty_cascade() {
        let eq = ResponseEq::fit(&[], rate(), 6);
        assert!(eq.is_empty());
        let eq = ResponseEq::fit(
            &[ResponsePoint { hz: 100.0, db: 0.0 }, ResponsePoint { hz: 10_000.0, db: 0.0 }],
            rate(),
            6,
        );
        assert!(eq.is_empty());
    }
}
