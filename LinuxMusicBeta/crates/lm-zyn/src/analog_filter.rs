//! `AnalogFilter`: the biquads of the original (the RBJ cookbook), types 0..8 — 1-pole low and high pass, 2-pole low
//! pass, high pass, band pass, notch, peak, low shelf, high shelf — in 1 to 5 cascaded stages.
//!
//! The coefficients are recomputed on an internal grid of [`crate::CONTROL_GRID`] samples, counted from the filter's
//! own first sample, and the frequency (in the log domain) and Q move toward what the caller set with a short
//! one-pole, so a sweep is smooth and the audio is the same for any block size. The original crossfaded old and new
//! coefficients over a whole buffer when the frequency jumped by more than a factor of three, and not otherwise
//! (so small steps zippered with the buffer size); that is replaced by this smoothing.

use crate::{CONTROL_GRID, MAX_FILTER_STAGES, flush};
use core::f32::consts::PI;

/// Time constant of the frequency and Q smoothing, seconds
const SMOOTH_S: f32 = 0.002;

#[derive(Clone, Copy, Debug, Default)]
struct Stage {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

/// A cascade of biquads
#[derive(Clone, Debug)]
pub struct AnalogFilter {
    sr: f32,
    ftype: u8,
    stages: usize,
    /// Smoothed values in use
    freq: f32,
    q: f32,
    /// What the caller asked for
    freq_target: f32,
    q_target: f32,
    /// Linear gain of the shelf and peak types
    gain: f32,
    gain_tgt: f32,
    pub outgain: f32,
    order: u8,
    c: [f32; 3],
    d: [f32; 3],
    hist: [Stage; MAX_FILTER_STAGES + 1],
    phase: usize,
    first: bool,
    smooth_k: f32,
}

impl AnalogFilter {
    pub fn new(ftype: u8, freq: f32, q: f32, stages: usize, sample_rate: f32) -> Self {
        let mut f = Self {
            sr: sample_rate,
            ftype,
            stages: stages.min(MAX_FILTER_STAGES - 1),
            freq: freq.max(0.1),
            q,
            freq_target: freq.max(0.1),
            q_target: q,
            gain: 1.0,
            gain_tgt: 1.0,
            outgain: 1.0,
            order: 2,
            c: [0.0; 3],
            d: [0.0; 3],
            hist: [Stage::default(); MAX_FILTER_STAGES + 1],
            phase: 0,
            first: true,
            smooth_k: 1.0 - libm::expf(-(CONTROL_GRID as f32) / (SMOOTH_S * sample_rate)),
        };
        f.compute();
        f
    }

    /// Starts over: state cleared, the next frequency set at once
    pub fn restart(&mut self) {
        self.cleanup();
        self.first = true;
        self.phase = 0;
    }

    /// Clears the state (`cleanup`)
    pub fn cleanup(&mut self) {
        self.hist = [Stage::default(); MAX_FILTER_STAGES + 1];
    }

    pub fn set_type(&mut self, t: u8) {
        self.ftype = t;
        self.compute();
    }

    /// The number of extra stages now
    pub fn stages_now(&self) -> usize {
        self.stages
    }

    pub fn set_stages(&mut self, stages: usize) {
        self.stages = stages.min(MAX_FILTER_STAGES - 1);
        self.cleanup();
        self.compute();
    }

    /// The gain of the peak and shelf types, dB
    pub fn set_gain_db(&mut self, db: f32) {
        self.gain_tgt = crate::db_to_rap(db);
        if self.first {
            self.gain = self.gain_tgt;
            self.compute();
        }
    }

    /// Where the filter goes (smoothed); the first call sets it at once
    pub fn set_freq_and_q(&mut self, freq: f32, q: f32) {
        self.freq_target = freq.max(0.1);
        self.q_target = q.max(0.0);
        if self.first {
            self.freq = self.freq_target;
            self.q = self.q_target;
            self.first = false;
            self.compute();
        }
    }

    pub fn set_freq(&mut self, freq: f32) {
        self.set_freq_and_q(freq, self.q_target);
    }

    pub fn set_q(&mut self, q: f32) {
        self.q_target = q.max(0.0);
    }

    fn tick(&mut self) {
        let mut changed = false;
        if self.freq != self.freq_target {
            let lr = libm::logf(self.freq_target / self.freq);
            if lr.abs() < 1.0e-3 {
                self.freq = self.freq_target;
            } else {
                self.freq *= libm::expf(lr * self.smooth_k);
            }
            changed = true;
        }
        if self.q != self.q_target {
            self.q += (self.q_target - self.q) * self.smooth_k;
            if (self.q - self.q_target).abs() < 1.0e-4 {
                self.q = self.q_target;
            }
            changed = true;
        }
        if self.gain != self.gain_tgt {
            let lr = libm::logf(self.gain_tgt / self.gain);
            if lr.abs() < 1.0e-3 {
                self.gain = self.gain_tgt;
            } else {
                self.gain *= libm::expf(lr * self.smooth_k);
            }
            changed = true;
        }
        if changed {
            self.compute();
        }
        for h in &mut self.hist {
            h.x1 = flush(h.x1);
            h.x2 = flush(h.x2);
            h.y1 = flush(h.y1);
            h.y2 = flush(h.y2);
        }
    }

    fn compute(&mut self) {
        let half = self.sr * 0.5;
        let mut zero = false;
        let mut freq = self.freq;
        if freq > half - 500.0 {
            freq = (half - 500.0).max(0.1);
            zero = true;
        }
        let q = self.q.max(0.0);
        let (mut tmpq, tmpgain) = if self.stages == 0 {
            (q, self.gain)
        } else {
            (
                if q > 1.0 { libm::powf(q, 1.0 / (self.stages as f32 + 1.0)) } else { q },
                libm::powf(self.gain, 1.0 / (self.stages as f32 + 1.0)),
            )
        };
        let omega = 2.0 * PI * freq / self.sr;
        let (sn, cs) = (libm::sinf(omega), libm::cosf(omega));
        let (c, d) = (&mut self.c, &mut self.d);
        match self.ftype {
            0 | 1 => {
                let tmp = if zero { 0.0 } else { libm::expf(-2.0 * PI * freq / self.sr) };
                if self.ftype == 0 {
                    *c = [1.0 - tmp, 0.0, 0.0];
                } else {
                    *c = [(1.0 + tmp) / 2.0, -(1.0 + tmp) / 2.0, 0.0];
                }
                *d = [0.0, tmp, 0.0];
                self.order = 1;
            }
            2 => {
                if !zero {
                    let alpha = sn / (2.0 * tmpq);
                    let tmp = 1.0 + alpha;
                    c[1] = (1.0 - cs) / tmp;
                    c[0] = c[1] / 2.0;
                    c[2] = c[0];
                    d[1] = 2.0 * cs / tmp;
                    d[2] = -(1.0 - alpha) / tmp;
                } else {
                    *c = [1.0, 0.0, 0.0];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
            3 => {
                if !zero {
                    let alpha = sn / (2.0 * tmpq);
                    let tmp = 1.0 + alpha;
                    c[0] = (1.0 + cs) / 2.0 / tmp;
                    c[1] = -(1.0 + cs) / tmp;
                    c[2] = c[0];
                    d[1] = 2.0 * cs / tmp;
                    d[2] = -(1.0 - alpha) / tmp;
                } else {
                    *c = [0.0; 3];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
            4 => {
                if !zero {
                    let alpha = sn / (2.0 * tmpq);
                    let tmp = 1.0 + alpha;
                    let k = libm::sqrtf(tmpq + 1.0);
                    c[0] = alpha / tmp * k;
                    c[1] = 0.0;
                    c[2] = -alpha / tmp * k;
                    d[1] = 2.0 * cs / tmp;
                    d[2] = -(1.0 - alpha) / tmp;
                } else {
                    *c = [0.0; 3];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
            5 => {
                if !zero {
                    let alpha = sn / (2.0 * libm::sqrtf(tmpq));
                    let tmp = 1.0 + alpha;
                    c[0] = 1.0 / tmp;
                    c[1] = -2.0 * cs / tmp;
                    c[2] = 1.0 / tmp;
                    d[1] = 2.0 * cs / tmp;
                    d[2] = -(1.0 - alpha) / tmp;
                } else {
                    *c = [1.0, 0.0, 0.0];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
            6 => {
                if !zero {
                    tmpq *= 3.0;
                    let alpha = sn / (2.0 * tmpq);
                    let tmp = 1.0 + alpha / tmpgain;
                    c[0] = (1.0 + alpha * tmpgain) / tmp;
                    c[1] = -2.0 * cs / tmp;
                    c[2] = (1.0 - alpha * tmpgain) / tmp;
                    d[1] = 2.0 * cs / tmp;
                    d[2] = -(1.0 - alpha / tmpgain) / tmp;
                } else {
                    *c = [1.0, 0.0, 0.0];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
            7 => {
                if !zero {
                    tmpq = libm::sqrtf(tmpq);
                    let beta = libm::sqrtf(tmpgain) / tmpq;
                    let g = tmpgain;
                    let tmp = (g + 1.0) + (g - 1.0) * cs + beta * sn;
                    c[0] = g * ((g + 1.0) - (g - 1.0) * cs + beta * sn) / tmp;
                    c[1] = 2.0 * g * ((g - 1.0) - (g + 1.0) * cs) / tmp;
                    c[2] = g * ((g + 1.0) - (g - 1.0) * cs - beta * sn) / tmp;
                    d[1] = 2.0 * ((g - 1.0) + (g + 1.0) * cs) / tmp;
                    d[2] = -((g + 1.0) + (g - 1.0) * cs - beta * sn) / tmp;
                } else {
                    *c = [tmpgain, 0.0, 0.0];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
            _ => {
                if !zero {
                    tmpq = libm::sqrtf(tmpq);
                    let beta = libm::sqrtf(tmpgain) / tmpq;
                    let g = tmpgain;
                    let tmp = (g + 1.0) - (g - 1.0) * cs + beta * sn;
                    c[0] = g * ((g + 1.0) + (g - 1.0) * cs + beta * sn) / tmp;
                    c[1] = -2.0 * g * ((g - 1.0) + (g + 1.0) * cs) / tmp;
                    c[2] = g * ((g + 1.0) + (g - 1.0) * cs - beta * sn) / tmp;
                    d[1] = -2.0 * ((g - 1.0) - (g + 1.0) * cs) / tmp;
                    d[2] = -((g + 1.0) - (g - 1.0) * cs - beta * sn) / tmp;
                } else {
                    *c = [1.0, 0.0, 0.0];
                    *d = [0.0; 3];
                }
                self.order = 2;
            }
        }
    }

    /// Filters `buf` in place
    pub fn process(&mut self, buf: &mut [f32]) {
        let mut i = 0;
        while i < buf.len() {
            if self.phase == 0 {
                self.tick();
            }
            let n = (CONTROL_GRID - self.phase).min(buf.len() - i);
            self.run(&mut buf[i..i + n]);
            self.phase = (self.phase + n) % CONTROL_GRID;
            i += n;
        }
        if self.outgain != 1.0 {
            for s in buf.iter_mut() {
                *s *= self.outgain;
            }
        }
    }

    fn run(&mut self, buf: &mut [f32]) {
        let (c, d) = (self.c, self.d);
        for h in &mut self.hist[..=self.stages] {
            if self.order == 1 {
                for s in buf.iter_mut() {
                    let y = *s * c[0] + h.x1 * c[1] + h.y1 * d[1];
                    h.y1 = y;
                    h.x1 = *s;
                    *s = y;
                }
            } else {
                for s in buf.iter_mut() {
                    let y = *s * c[0] + h.x1 * c[1] + h.x2 * c[2] + h.y1 * d[1] + h.y2 * d[2];
                    h.x2 = h.x1;
                    h.x1 = *s;
                    h.y2 = h.y1;
                    h.y1 = y;
                    *s = y;
                }
            }
        }
    }

    /// The magnitude response at `freq` Hz of the coefficients now in use, all stages (`H`)
    pub fn response(&self, freq: f32) -> f32 {
        let fr = freq as f64 / self.sr as f64 * core::f64::consts::PI * 2.0;
        let (mut x, mut y) = (self.c[0] as f64, 0.0f64);
        for n in 1..3 {
            x += (n as f64 * fr).cos() * self.c[n] as f64;
            y -= (n as f64 * fr).sin() * self.c[n] as f64;
        }
        let num = x * x + y * y;
        let (mut x, mut y) = (1.0f64, 0.0f64);
        for n in 1..3 {
            x -= (n as f64 * fr).cos() * self.d[n] as f64;
            y += (n as f64 * fr).sin() * self.d[n] as f64;
        }
        let h = num / (x * x + y * y);
        (h.powf((self.stages as f64 + 1.0) / 2.0)) as f32
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Steady-state gain of `process` at `freq`, from the RMS ratio over the second half of a long sine
    pub(crate) fn measure(mut run: impl FnMut(&mut [f32]), sr: f32, freq: f32) -> f32 {
        let n = (sr * 0.6) as usize;
        let mut x: Vec<f32> = (0..n).map(|i| libm::sinf(2.0 * PI * freq * i as f32 / sr)).collect();
        run(&mut x);
        let tail = &x[n / 2..];
        let rms = (tail.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
        (rms * core::f64::consts::SQRT_2) as f32
    }

    const SR: f32 = 48_000.0;

    #[test]
    fn two_pole_lowpass_matches_rbj() {
        // Butterworth Q: -3.01 dB at the cutoff, 12 dB per octave far above
        let mut f = AnalogFilter::new(2, 1000.0, core::f32::consts::FRAC_1_SQRT_2, 0, SR);
        let at_fc = measure(|b| f.process(b), SR, 1000.0);
        assert!((at_fc - 0.707).abs() < 0.01, "{at_fc}");
        let mut f = AnalogFilter::new(2, 1000.0, core::f32::consts::FRAC_1_SQRT_2, 0, SR);
        let low = measure(|b| f.process(b), SR, 100.0);
        assert!((low - 1.0).abs() < 0.01);
        let mut f = AnalogFilter::new(2, 1000.0, core::f32::consts::FRAC_1_SQRT_2, 0, SR);
        let a = measure(|b| f.process(b), SR, 4000.0);
        let mut f = AnalogFilter::new(2, 1000.0, core::f32::consts::FRAC_1_SQRT_2, 0, SR);
        let b = measure(|b| f.process(b), SR, 8000.0);
        assert!((3.5..5.5).contains(&(a / b)), "12 dB/oct: {a} {b}");
        // the response method agrees with the render
        let f = AnalogFilter::new(2, 1000.0, core::f32::consts::FRAC_1_SQRT_2, 0, SR);
        assert!((f.response(1000.0) - at_fc).abs() < 0.01);
        assert!((f.response(4000.0) - a).abs() < 0.005);
        // resonance: gain Q at the cutoff
        let mut f = AnalogFilter::new(2, 1000.0, 5.0, 0, SR);
        let peak = measure(|b| f.process(b), SR, 1000.0);
        assert!((peak - 5.0).abs() < 0.2, "{peak}");
    }

    #[test]
    fn types_respond_as_their_names() {
        let gain_at = |t: u8, fc: f32, q: f32, f: f32| {
            let mut flt = AnalogFilter::new(t, fc, q, 0, SR);
            measure(|b| flt.process(b), SR, f)
        };
        // 1-pole low pass: -3 dB at fc (the matched-pole design is exp(-2 pi fc / sr))
        let g = gain_at(0, 1000.0, 1.0, 1000.0);
        assert!((g - 0.707).abs() < 0.05, "{g}");
        assert!(gain_at(0, 1000.0, 1.0, 100.0) > 0.98);
        // 1-pole high pass
        assert!(gain_at(1, 1000.0, 1.0, 10_000.0) > 0.95);
        assert!(gain_at(1, 1000.0, 1.0, 50.0) < 0.1);
        // 2-pole high pass
        assert!((gain_at(3, 1000.0, 0.707, 1000.0) - 0.707).abs() < 0.02);
        assert!(gain_at(3, 1000.0, 0.707, 100.0) < 0.02);
        // band pass peaks at fc, gain sqrt(q + 1) * 1/... the original's scaling; narrow band: far off is small
        let bp = gain_at(4, 1000.0, 4.0, 1000.0);
        assert!(bp > gain_at(4, 1000.0, 4.0, 500.0) && bp > gain_at(4, 1000.0, 4.0, 2000.0));
        assert!(gain_at(4, 1000.0, 4.0, 100.0) < 0.2);
        // notch: deep at fc, flat away from it
        assert!(gain_at(5, 1000.0, 2.0, 1000.0) < 0.05);
        assert!((gain_at(5, 1000.0, 2.0, 100.0) - 1.0).abs() < 0.05);
    }

    #[test]
    fn peak_and_shelves_apply_their_gain() {
        let db = |g: f32| 20.0 * libm::log10f(g);
        let mk = |t: u8, gain_db: f32, q: f32, stages: usize| {
            let mut f = AnalogFilter::new(t, 1000.0, q, stages, SR);
            f.set_gain_db(gain_db);
            f
        };
        // The original feeds the dB knob's amplitude (10^(dB/20)) to the cookbook as its `A` (which is 10^(dB/40)), so
        // the effect is twice the dial: kept, the presets are voiced on it (docs/zyn-architecture.md)
        // peak: +12 dB on the dial is +24 dB at fc, 0 dB far away
        let mut f = mk(6, 12.0, 1.0, 0);
        let at = measure(|b| f.process(b), SR, 1000.0);
        assert!((db(at) - 24.0).abs() < 0.5, "{}", db(at));
        let mut f = mk(6, 12.0, 1.0, 0);
        assert!(db(measure(|b| f.process(b), SR, 60.0)).abs() < 0.5);
        // low shelf: +9 dial dB is +18 low, 0 dB high; high shelf the other way
        let mut f = mk(7, 9.0, 1.0, 0);
        assert!((db(measure(|b| f.process(b), SR, 40.0)) - 18.0).abs() < 0.7);
        let mut f = mk(7, 9.0, 1.0, 0);
        assert!(db(measure(|b| f.process(b), SR, 12_000.0)).abs() < 0.5);
        let mut f = mk(8, -9.0, 1.0, 0);
        assert!((db(measure(|b| f.process(b), SR, 15_000.0)) + 18.0).abs() < 1.0);
        // stages cascade: two stages of a Butterworth low pass are 24 dB/oct and -6 dB at fc
        let mut f = AnalogFilter::new(2, 1000.0, core::f32::consts::FRAC_1_SQRT_2, 1, SR);
        let at = measure(|b| f.process(b), SR, 1000.0);
        assert!((at - 0.5).abs() < 0.02, "{at}");
    }

    #[test]
    fn block_size_invariant_even_with_a_sweep() {
        let n = 8192;
        let input: Vec<f32> = (0..n).map(|i| libm::sinf(i as f32 * 0.05) + libm::sinf(i as f32 * 0.9)).collect();
        let render = |block: usize| {
            let mut f = AnalogFilter::new(2, 500.0, 2.0, 1, SR);
            f.set_freq_and_q(500.0, 2.0);
            let mut out = input.clone();
            let mut pos = 0;
            while pos < n {
                let e = (pos + block).min(n);
                // the caller sets its target on its own 64-sample grid, whatever the block
                let mut s = pos;
                while s < e {
                    let seg_end = ((s / 64 + 1) * 64).min(e);
                    if s % 64 == 0 {
                        f.set_freq_and_q(500.0 + 4.0 * s as f32, 2.0 + (s / 64) as f32 * 0.02);
                    }
                    f.process(&mut out[s..seg_end]);
                    s = seg_end;
                }
                pos = e;
            }
            out
        };
        let reference = render(64);
        for block in [16, 32, 100, 256, 441, 1024, 8192] {
            assert_eq!(render(block), reference, "block {block}");
        }
    }

    #[test]
    fn smooth_sweep_has_no_jump_and_state_is_safe() {
        let mut f = AnalogFilter::new(2, 200.0, 1.0, 0, SR);
        f.set_freq_and_q(200.0, 1.0);
        let mut x: Vec<f32> = (0..4800).map(|i| libm::sinf(i as f32 * 0.03)).collect();
        f.set_freq_and_q(8000.0, 1.0);
        f.process(&mut x);
        let max_step = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 0.2, "{max_step}");
        // silence decays to exactly zero (no denormals left)
        let mut z = vec![0.0f32; 48_000];
        z[0] = 1.0;
        f.process(&mut z);
        assert!(z.iter().all(|v| v.is_finite()));
        assert_eq!(z[z.len() - 1], 0.0);
        // non-finite input does not poison the filter for good
        let mut bad = vec![f32::NAN; 32];
        f.process(&mut bad);
        let mut ok = vec![0.0f32; 4096];
        ok[0] = 1.0;
        f.process(&mut ok);
        assert!(ok.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn above_nyquist_is_safe() {
        for t in 0..9u8 {
            let mut f = AnalogFilter::new(t, 30_000.0, 2.0, 0, SR);
            let mut x: Vec<f32> = (0..1000).map(|i| libm::sinf(i as f32 * 0.3)).collect();
            f.process(&mut x);
            assert!(x.iter().all(|v| v.is_finite() && v.abs() < 100.0), "type {t}");
        }
    }
}
