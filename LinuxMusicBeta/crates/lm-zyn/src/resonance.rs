//! `Resonance`: a 256-point curve over a logarithmic frequency range that multiplies the harmonics of an
//! oscillator by their position on it (up to `max_db`): the formant-like colour of ADDsynth/PADsynth.

use crate::{N_RES_POINTS, rng::Rng};

#[derive(Clone, Debug, PartialEq)]
pub struct Resonance {
    pub enabled: bool,
    /// The range of the curve, dB (0..127)
    pub max_db: u8,
    pub center_freq: u8,
    pub octaves_freq: u8,
    pub protect_fundamental: bool,
    pub points: [u8; N_RES_POINTS],
    /// The controllers' multipliers (resonance center and bandwidth), 1 normally
    pub ctl_center: f32,
    pub ctl_bw: f32,
}

impl Default for Resonance {
    fn default() -> Self {
        Self {
            enabled: false,
            max_db: 20,
            center_freq: 64,
            octaves_freq: 64,
            protect_fundamental: false,
            points: [64; N_RES_POINTS],
            ctl_center: 1.0,
            ctl_bw: 1.0,
        }
    }
}

impl Resonance {
    pub fn center_freq_hz(&self) -> f32 {
        10_000.0 * libm::powf(10.0, -(1.0 - self.center_freq as f32 / 127.0) * 2.0)
    }

    pub fn octaves(&self) -> f32 {
        0.25 + 10.0 * self.octaves_freq as f32 / 127.0
    }

    /// The frequency at `x` in 0..1 along the curve
    pub fn freq_x(&self, x: f32) -> f32 {
        let octf = libm::powf(2.0, self.octaves());
        self.center_freq_hz() / libm::sqrtf(octf) * libm::powf(octf, x.min(1.0))
    }

    /// The x of `freq` along the curve
    pub fn freq_pos(&self, freq: f32) -> f32 {
        (libm::logf(freq) - libm::logf(self.freq_x(0.0))) / core::f32::consts::LN_2 / self.octaves()
    }

    /// (l1, l2, sum): the log of the left edge, the log width, the highest point (at least 1)
    fn frame(&self) -> (f32, f32, f32) {
        let l1 = libm::logf(self.freq_x(0.0) * self.ctl_center);
        let l2 = core::f32::consts::LN_2 * self.octaves() * self.ctl_bw;
        let sum = self.points.iter().copied().max().unwrap_or(1).max(1) as f32;
        (l1, l2, sum)
    }

    fn at(&self, logfreq: f32, l1: f32, l2: f32, sum: f32) -> f32 {
        let mut x = (logfreq - l1) / l2;
        if x < 0.0 {
            x = 0.0;
        }
        x *= N_RES_POINTS as f32;
        let dx = x - libm::floorf(x);
        let kx1 = (libm::floorf(x) as usize).min(N_RES_POINTS - 1);
        let kx2 = (kx1 + 1).min(N_RES_POINTS - 1);
        let y = (self.points[kx1] as f32 * (1.0 - dx) + self.points[kx2] as f32 * dx) / 127.0 - sum / 127.0;
        libm::powf(10.0, y * self.max_db as f32 / 20.0)
    }

    /// Multiplies the first `n` harmonics (bin i is harmonic i of a fundamental of `freq` Hz) of `spectrum`
    /// (`applyres`): re and im of each bin are scaled together
    pub fn apply(&self, n: usize, spectrum: &mut [lm_dsp::fft::Complex], freq: f32) {
        if !self.enabled {
            return;
        }
        let (l1, l2, sum) = self.frame();
        for i in 1..n.min(spectrum.len()) {
            let mut y = self.at(libm::logf(freq * i as f32), l1, l2, sum);
            if self.protect_fundamental && i == 1 {
                y = 1.0;
            }
            spectrum[i].re *= y;
            spectrum[i].im *= y;
        }
    }

    /// The gain at `freq` (`getfreqresponse`)
    pub fn response(&self, freq: f32) -> f32 {
        let (l1, l2, sum) = self.frame();
        self.at(libm::logf(freq), l1, l2, sum)
    }

    pub fn set_point(&mut self, n: usize, v: u8) {
        if n < N_RES_POINTS {
            self.points[n] = v;
        }
    }

    /// Smooths the curve (`smooth`)
    pub fn smooth(&mut self) {
        let mut old = self.points[0] as f32;
        for p in self.points.iter_mut() {
            old = old * 0.4 + *p as f32 * 0.6;
            *p = old as u8;
        }
        old = self.points[N_RES_POINTS - 1] as f32;
        for i in (1..N_RES_POINTS).rev() {
            old = old * 0.4 + self.points[i] as f32 * 0.6;
            self.points[i] = (old as u32 + 1).min(127) as u8;
        }
    }

    /// A random curve (`randomize`): `kind` 0 few changes, 1 more, 2 every point
    pub fn randomize(&mut self, kind: u8, rng: &mut Rng) {
        let mut r = (rng.next_f32() * 127.0) as u8;
        for i in 0..N_RES_POINTS {
            self.points[i] = r;
            if rng.next_f32() < 0.1 && kind == 0 {
                r = (rng.next_f32() * 127.0) as u8;
            }
            if rng.next_f32() < 0.3 && kind == 1 {
                r = (rng.next_f32() * 127.0) as u8;
            }
            if kind == 2 {
                r = (rng.next_f32() * 127.0) as u8;
            }
        }
        self.smooth();
    }

    /// Connects the points that are not at the neutral 64 (`interpolatepeaks`): `kind` 0 cosine, else linear
    pub fn interpolate_peaks(&mut self, kind: u8) {
        let mut x1 = 0usize;
        let mut y1 = self.points[0] as f32;
        for i in 1..N_RES_POINTS {
            if self.points[i] != 64 || i + 1 == N_RES_POINTS {
                let y2 = self.points[i] as f32;
                for k in 0..i - x1 {
                    let mut x = k as f32 / (i - x1) as f32;
                    if kind == 0 {
                        x = (1.0 - libm::cosf(x * core::f32::consts::PI)) * 0.5;
                    }
                    self.points[x1 + k] = (y1 * (1.0 - x) + y2 * x) as u8;
                }
                x1 = i;
                y1 = y2;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm_dsp::fft::Complex;

    #[test]
    fn frequency_axis() {
        let r = Resonance::default();
        // the dial's middle (64 of 127) is 1018 Hz, at x = 0.5; 64 of 127 octaves is 5.3 wide
        assert!((r.center_freq_hz() - 1018.3).abs() < 1.0);
        assert!((r.octaves() - 5.29).abs() < 0.02);
        assert!((r.freq_x(0.5) - r.center_freq_hz()).abs() < 1.0);
        assert!((r.freq_x(1.0) / r.freq_x(0.0) - libm::powf(2.0, r.octaves())).abs() < 0.01);
        assert!((r.freq_pos(r.freq_x(0.3)) - 0.3).abs() < 1e-3);
    }

    #[test]
    fn peak_at_a_point_and_flat_otherwise() {
        let mut r = Resonance { enabled: true, max_db: 40, ..Default::default() };
        // all points at 64 except a peak at 127 around the 3/4 position
        for i in 0..N_RES_POINTS {
            let d = (i as f32 - 192.0).abs();
            r.points[i] = (64.0 + (63.0 - d * 6.0).max(0.0)) as u8;
        }
        let peak_f = r.freq_x(192.0 / N_RES_POINTS as f32);
        // at the peak, no attenuation: gain 1; far from it, -(127-64)/127*40 dB = -19.8 dB
        assert!((r.response(peak_f) - 1.0).abs() < 0.03, "{}", r.response(peak_f));
        let far = r.response(r.freq_x(0.1));
        let want = libm::powf(10.0, -(127.0 - 64.0) / 127.0 * 40.0 / 20.0);
        assert!((far - want).abs() < 0.005, "{far} {want}");
        // applied to a flat spectrum with a fundamental at 100 Hz: the harmonic nearest the peak is the loudest
        let mut s = vec![Complex::new(1.0, 1.0); 128];
        r.apply(100, &mut s, 100.0);
        let (best, _) = s.iter().enumerate().skip(1).take(98).fold((0, 0.0f32), |a, (i, c)| if c.re > a.1 { (i, c.re) } else { a });
        let want_h = (peak_f / 100.0).round() as i32;
        assert!((best as i32 - want_h).abs() <= 1, "best {best} want {want_h}");
        // re and im scale together (the phase is kept)
        assert_eq!(s[5].re, s[5].im);
    }

    #[test]
    fn disabled_and_protected_fundamental() {
        let mut r = Resonance::default();
        let mut s = vec![Complex::new(1.0, 0.0); 16];
        r.apply(16, &mut s, 200.0);
        assert!(s.iter().all(|c| c.re == 1.0));
        r.enabled = true;
        r.points = [0; N_RES_POINTS];
        r.points[200] = 127;
        r.max_db = 60;
        r.protect_fundamental = true;
        r.apply(16, &mut s, 200.0);
        assert_eq!(s[1].re, 1.0);
        assert!(s[2].re < 1.0);
    }

    #[test]
    fn smooth_interpolate_randomize() {
        let mut r = Resonance::default();
        r.points[100] = 127;
        r.smooth();
        assert!(r.points[100] > 64 && r.points[99] > 64 && r.points[101] >= 64);
        let mut r = Resonance::default();
        r.points[10] = 100;
        r.points[50] = 20;
        r.interpolate_peaks(1);
        assert!(r.points[30] < 100 && r.points[30] > 20);
        let mut a = Resonance::default();
        let mut b = Resonance::default();
        a.randomize(1, &mut Rng::new(5));
        b.randomize(1, &mut Rng::new(5));
        assert_eq!(a, b);
        assert!(a.points.iter().any(|p| *p != 64));
    }
}
