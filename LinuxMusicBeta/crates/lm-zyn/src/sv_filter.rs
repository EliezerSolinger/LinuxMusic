//! `SvFilter`: the state-variable filter of the original (a Chamberlin topology: low pass, high pass, band pass,
//! notch), 1 to 5 stages. Its frequency law is the original's (`f = 4 fc / sr`, which puts the real cutoff near
//! 0.64 of the dial: kept so the presets sound as they did), clamped below 1 for stability.
//!
//! Like [`crate::AnalogFilter`] it recomputes its coefficients on an internal grid and smooths what the caller sets,
//! in place of the original's per-buffer crossfade (which ran the filter states twice over the same buffer and
//! so was not the old filter at all).

use crate::{CONTROL_GRID, MAX_FILTER_STAGES, flush};
use core::f32::consts::PI;

const SMOOTH_S: f32 = 0.002;

#[derive(Clone, Copy, Debug, Default)]
struct Stage {
    low: f32,
    high: f32,
    band: f32,
    notch: f32,
}

#[derive(Clone, Debug)]
pub struct SvFilter {
    sr: f32,
    /// 0 low, 1 high, 2 band, 3 notch
    ftype: u8,
    stages: usize,
    freq: f32,
    q: f32,
    freq_target: f32,
    q_target: f32,
    pub outgain: f32,
    f: f32,
    qq: f32,
    q_sqrt: f32,
    st: [Stage; MAX_FILTER_STAGES + 1],
    phase: usize,
    first: bool,
    smooth_k: f32,
}

impl SvFilter {
    pub fn new(ftype: u8, freq: f32, q: f32, stages: usize, sample_rate: f32) -> Self {
        let mut s = Self {
            sr: sample_rate,
            ftype: ftype.min(3),
            stages: stages.min(MAX_FILTER_STAGES - 1),
            freq: freq.max(0.1),
            q,
            freq_target: freq.max(0.1),
            q_target: q,
            outgain: 1.0,
            f: 0.0,
            qq: 1.0,
            q_sqrt: 1.0,
            st: [Stage::default(); MAX_FILTER_STAGES + 1],
            phase: 0,
            first: true,
            smooth_k: 1.0 - libm::expf(-(CONTROL_GRID as f32) / (SMOOTH_S * sample_rate)),
        };
        s.compute();
        s
    }

    pub fn cleanup(&mut self) {
        self.st = [Stage::default(); MAX_FILTER_STAGES + 1];
    }

    pub fn set_type(&mut self, t: u8) {
        self.ftype = t.min(3);
    }

    pub fn set_stages(&mut self, stages: usize) {
        self.stages = stages.min(MAX_FILTER_STAGES - 1);
        self.cleanup();
        self.compute();
    }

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

    fn compute(&mut self) {
        self.f = (self.freq / self.sr * 4.0).min(0.99999);
        let q = 1.0 - libm::atanf(libm::sqrtf(self.q.max(0.0))) * 2.0 / PI;
        self.qq = libm::powf(q, 1.0 / (self.stages as f32 + 1.0));
        self.q_sqrt = libm::sqrtf(self.qq);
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
        if changed {
            self.compute();
        }
        for s in &mut self.st {
            s.low = flush(s.low);
            s.high = flush(s.high);
            s.band = flush(s.band);
            s.notch = flush(s.notch);
        }
    }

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
        let (f, q, qs, ty) = (self.f, self.qq, self.q_sqrt, self.ftype);
        for x in &mut self.st[..=self.stages] {
            for s in buf.iter_mut() {
                x.low += f * x.band;
                x.high = qs * *s - x.low - q * x.band;
                x.band += f * x.high;
                x.notch = x.high + x.low;
                *s = match ty {
                    0 => x.low,
                    1 => x.high,
                    2 => x.band,
                    _ => x.notch,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analog_filter::tests::measure;

    const SR: f32 = 48_000.0;

    fn gain(t: u8, fc: f32, q: f32, stages: usize, f: f32) -> f32 {
        let mut flt = SvFilter::new(t, fc, q, stages, SR);
        measure(|b| flt.process(b), SR, f)
    }

    #[test]
    fn frequency_law_is_the_originals() {
        // a resonant band pass peaks where f = 2 sin(w/2): w ~ f for small f, so at 4 fc / (2 pi) of the dial
        let fc = 2000.0f32;
        let want = fc * 4.0 / (2.0 * PI);
        let mut best = (0.0f32, 0.0f32);
        let mut hz = 200.0;
        while hz < 3000.0 {
            let g = gain(2, fc, 30.0, 0, hz);
            if g > best.1 {
                best = (hz, g);
            }
            hz += 20.0;
        }
        assert!((best.0 / want - 1.0).abs() < 0.05, "peak at {} wanted {want}", best.0);
    }

    #[test]
    fn types() {
        // low: passes lows, kills highs
        assert!(gain(0, 2000.0, 0.5, 0, 100.0) > 0.7); // DC gain is sqrt(q)
        assert!(gain(0, 2000.0, 0.5, 0, 15_000.0) < 0.05);
        assert!(gain(1, 2000.0, 0.5, 0, 15_000.0) > 0.8);
        assert!(gain(1, 2000.0, 0.5, 0, 100.0) < 0.05);
        // notch: lows and highs pass, the middle does not
        let fc_real = 2000.0 * 4.0 / (2.0 * PI);
        assert!(gain(3, 2000.0, 8.0, 0, fc_real) < 0.2);
        assert!(gain(3, 2000.0, 8.0, 0, 50.0) > 0.4, "{}", gain(3, 2000.0, 8.0, 0, 50.0));
        // stages steepen the slope
        let one = gain(0, 2000.0, 0.5, 0, 6000.0);
        let two = gain(0, 2000.0, 0.5, 1, 6000.0);
        assert!(two < one * 0.7);
    }

    #[test]
    fn invariant_stable_and_clean() {
        let n = 4096;
        let input: Vec<f32> = (0..n).map(|i| libm::sinf(i as f32 * 0.1) * 0.5).collect();
        let render = |block: usize| {
            let mut f = SvFilter::new(0, 800.0, 3.0, 0, SR);
            let mut out = input.clone();
            let mut pos = 0;
            while pos < n {
                let e = (pos + block).min(n);
                f.process(&mut out[pos..e]);
                pos = e;
            }
            out
        };
        let r = render(256);
        for b in [16, 100, 441, 1024] {
            assert_eq!(render(b), r);
        }
        let mut f = SvFilter::new(2, 20_000.0, 100.0, 4, SR);
        let mut x: Vec<f32> = (0..20_000).map(|i| libm::sinf(i as f32 * 0.4)).collect();
        f.process(&mut x);
        assert!(x.iter().all(|v| v.is_finite()));
        // a jump of the frequency is smooth
        let mut f = SvFilter::new(0, 200.0, 1.0, 0, SR);
        f.set_freq_and_q(200.0, 1.0);
        let mut x: Vec<f32> = (0..2000).map(|i| libm::sinf(i as f32 * 0.02)).collect();
        f.set_freq_and_q(10_000.0, 1.0);
        f.process(&mut x);
        let m = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(m < 0.2, "{m}");
    }
}
