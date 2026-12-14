//! The LFO (`LFOParams` + `LFO`): seven shapes, random amplitude and frequency, a delay, a start phase (or a free
//! running phase shared by the notes of a part: *continuous*), and the three uses (frequency in cents, amplitude,
//! filter in octaves).
//!
//! Stepped by the caller with `dt` seconds per call (the engine's fixed control grid), not once per audio buffer.
//!
//! Defects fixed: the triangle returned `-3` at the exact phases 0.25 and 0.75 (strict comparisons on both sides) and
//! up to `-5` after the frequency LFO's start-phase shift of −0.25 left the phase negative (the phase is wrapped).

use crate::rng::Rng;

/// The LFO's parameters (`LFOParams`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LfoParams {
    /// 0..1: the speed (`(2^(freq*10) - 1) / 12` Hz at the pitch of 440 Hz)
    pub freq: f32,
    /// 0..127
    pub intensity: u8,
    /// 0 random, else `(v - 64) / 127` of a cycle
    pub startphase: u8,
    /// 0 sine, 1 triangle, 2 square, 3 ramp up, 4 ramp down, 5 exp down 1, 6 exp down 2
    pub lfotype: u8,
    /// Amplitude randomness, 0..127
    pub randomness: u8,
    /// Frequency randomness, 0..127
    pub freqrand: u8,
    /// 0..127: up to 4 seconds
    pub delay: u8,
    /// How the speed follows the pitch, 64: not at all
    pub stretch: u8,
    /// The phase runs on from the part's time instead of starting at `startphase`
    pub continuous: bool,
    /// What it modulates: 0 frequency (cents), 1 amplitude, 2 filter (octaves)
    pub fel: u8,
}

impl LfoParams {
    /// The original's defaults for the use `fel` of the three families (`LFOParams` constructor arguments)
    #[allow(clippy::too_many_arguments)]
    pub fn new(freq: f32, intensity: u8, startphase: u8, lfotype: u8, randomness: u8, delay: u8, continuous: bool, fel: u8) -> Self {
        Self { freq, intensity, startphase, lfotype, randomness, freqrand: 0, delay, stretch: 64, continuous, fel }
    }
}

impl Default for LfoParams {
    fn default() -> Self {
        Self::new(0.5, 0, 0, 0, 0, 0, false, 0)
    }
}

/// One note's LFO
#[derive(Clone, Debug)]
pub struct Lfo {
    x: f32,
    /// Cycles per second
    freq: f32,
    intensity: f32,
    lfornd: f32,
    freqrnd: f32,
    freqrnd_on: bool,
    amp1: f32,
    amp2: f32,
    incrnd: f32,
    nextincrnd: f32,
    lfotype: u8,
    delay: f32,
    rng: Rng,
}

impl Lfo {
    /// `time_s` is the part's time in seconds (for the continuous phase), `seed` the note's dice
    pub fn new(p: &LfoParams, basefreq: f32, time_s: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let stretch = libm::powf(basefreq.max(1.0) / 440.0, (p.stretch.max(1) as f32 - 64.0) / 63.0);
        let freq = ((libm::powf(2.0, p.freq * 10.0) - 1.0) / 12.0 * stretch).abs();
        let phase0 = (p.startphase as f32 - 64.0) / 127.0 + 1.0;
        let mut x = if !p.continuous {
            if p.startphase == 0 { rng.next_f32() } else { libm::fmodf(phase0, 1.0) }
        } else {
            let tmp = libm::fmodf(time_s * freq, 1.0);
            libm::fmodf(phase0 + tmp, 1.0)
        };
        let lfornd = (p.randomness as f32 / 127.0).clamp(0.0, 1.0);
        let freqrnd = libm::powf(p.freqrand as f32 / 127.0, 2.0) * 4.0;
        let intensity = match p.fel {
            1 => p.intensity as f32 / 127.0,
            2 => p.intensity as f32 / 127.0 * 4.0,
            _ => {
                x -= 0.25; // the frequency LFO starts a quarter cycle on
                libm::powf(2.0, p.intensity as f32 / 127.0 * 11.0) - 1.0
            }
        };
        x -= libm::floorf(x);
        let amp1 = (1.0 - lfornd) + lfornd * rng.next_f32();
        let amp2 = (1.0 - lfornd) + lfornd * rng.next_f32();
        let mut l = Self {
            x,
            freq,
            intensity,
            lfornd,
            freqrnd,
            freqrnd_on: p.freqrand != 0,
            amp1,
            amp2,
            incrnd: 1.0,
            nextincrnd: 1.0,
            lfotype: p.lfotype,
            delay: p.delay as f32 / 127.0 * 4.0,
            rng,
        };
        l.compute_next_incrnd();
        l.compute_next_incrnd();
        l
    }

    fn compute_next_incrnd(&mut self) {
        if !self.freqrnd_on {
            return;
        }
        self.incrnd = self.nextincrnd;
        self.nextincrnd =
            libm::powf(0.5, self.freqrnd) + self.rng.next_f32() * (libm::powf(2.0, self.freqrnd) - 1.0);
    }

    /// The next value (a step of `dt` seconds): `-intensity..intensity` (cents, octaves, or amplitude fraction)
    pub fn out(&mut self, dt: f32) -> f32 {
        let x = self.x;
        let mut out = match self.lfotype {
            1 => {
                if x < 0.25 {
                    4.0 * x
                } else if x < 0.75 {
                    2.0 - 4.0 * x
                } else {
                    4.0 * x - 4.0
                }
            }
            2 => {
                if x < 0.5 {
                    -1.0
                } else {
                    1.0
                }
            }
            3 => (x - 0.5) * 2.0,
            4 => (0.5 - x) * 2.0,
            5 => libm::powf(0.05, x) * 2.0 - 1.0,
            6 => libm::powf(0.001, x) * 2.0 - 1.0,
            _ => libm::cosf(x * 2.0 * core::f32::consts::PI),
        };
        if self.lfotype <= 1 {
            out *= self.intensity * (self.amp1 + x * (self.amp2 - self.amp1));
        } else {
            out *= self.intensity * self.amp2;
        }
        if self.delay < 0.00001 {
            let incx = (self.freq * dt).min(0.5);
            if !self.freqrnd_on {
                self.x += incx;
            } else {
                let tmp = (self.incrnd * (1.0 - self.x) + self.nextincrnd * self.x).clamp(0.0, 1.0);
                self.x += incx * tmp;
            }
            if self.x >= 1.0 {
                self.x = libm::fmodf(self.x, 1.0);
                self.amp1 = self.amp2;
                self.amp2 = (1.0 - self.lfornd) + self.lfornd * self.rng.next_f32();
                self.compute_next_incrnd();
            }
        } else {
            self.delay -= dt;
        }
        out
    }

    /// The next value as an amplitude factor (`amplfoout`): `1 - intensity + out`, kept in -1..1
    pub fn amp_out(&mut self, dt: f32) -> f32 {
        (1.0 - self.intensity + self.out(dt)).clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 1000.0;

    fn params(freq: f32, shape: u8, fel: u8, intensity: u8) -> LfoParams {
        let mut p = LfoParams::new(freq, intensity, 64, shape, 0, 0, false, fel);
        p.stretch = 64;
        p
    }

    fn hz(p: &LfoParams) -> f32 {
        (libm::powf(2.0, p.freq * 10.0) - 1.0) / 12.0
    }

    /// Zero crossings per second over 20 s
    fn measured_freq(p: &LfoParams) -> f32 {
        let mut l = Lfo::new(p, 440.0, 0.0, 1);
        let mut prev = l.out(DT);
        let mut crossings = 0;
        let n = 20_000;
        for _ in 0..n {
            let v = l.out(DT);
            if (prev < 0.0) != (v < 0.0) {
                crossings += 1;
            }
            prev = v;
        }
        crossings as f32 / 2.0 / (n as f32 * DT)
    }

    #[test]
    fn frequency_law() {
        for f in [0.3, 0.5, 0.7] {
            let p = params(f, 0, 1, 127);
            let want = hz(&p);
            let got = measured_freq(&p);
            assert!((got / want - 1.0).abs() < 0.03, "freq {f}: want {want} got {got}");
        }
    }

    #[test]
    fn shapes_and_ranges() {
        // amplitude use, full intensity: shapes in -1..1; the first value of each shape at phase 0
        let first = |shape: u8| Lfo::new(&params(0.5, shape, 1, 127), 440.0, 0.0, 1).out(DT);
        // startphase 64 is phase 0; fel 1 does not shift
        assert!((first(0) - 1.0).abs() < 1e-5, "cosine starts at 1");
        assert!((first(1) - 0.0).abs() < 1e-5, "triangle starts at 0");
        assert_eq!(first(2), -1.0);
        assert!((first(3) + 1.0).abs() < 1e-5);
        assert!((first(4) - 1.0).abs() < 1e-5);
        assert!((first(5) - 1.0).abs() < 1e-5);
        assert!((first(6) - 1.0).abs() < 1e-5);
        for shape in 0..=6 {
            let mut l = Lfo::new(&params(0.6, shape, 1, 127), 440.0, 0.0, 3);
            for _ in 0..20_000 {
                let v = l.out(DT);
                assert!((-1.0001..=1.0001).contains(&v), "shape {shape}: {v}");
            }
        }
        // exp down 1 passes through 0.05 * 2 - 1 = -0.9 at the end of the cycle
        let mut l = Lfo::new(&params(0.5, 5, 1, 127), 440.0, 0.0, 1);
        let f = hz(&params(0.5, 5, 1, 127));
        let n = (0.999 / f / DT) as usize;
        let mut v = 0.0;
        for _ in 0..n {
            v = l.out(DT);
        }
        assert!((v + 0.9).abs() < 0.05, "{v}");
    }

    #[test]
    fn triangle_has_no_spikes() {
        // the original returned -3 at the phases 0.25 and 0.75 exactly, and -5 after the start shift
        for fel in 0..3 {
            let mut l = Lfo::new(&params(0.55, 1, fel, 127), 440.0, 0.0, 4);
            let scale = if fel == 0 { libm::powf(2.0, 11.0) - 1.0 } else if fel == 2 { 4.0 } else { 1.0 };
            for _ in 0..30_000 {
                let v = l.out(DT);
                assert!(v.abs() <= scale * 1.0001, "fel {fel}: {v}");
            }
        }
        // exactly on the corner
        let mut l = Lfo::new(&params(0.5, 1, 1, 127), 440.0, 0.0, 4);
        l.x = 0.25;
        assert!((l.out(DT) - 1.0).abs() < 1e-6);
        l.x = 0.75;
        assert!((l.out(DT) + 1.0).abs() < 1e-6);
    }

    #[test]
    fn intensity_units() {
        // frequency LFO: 127 is 2^11 - 1 = 2047 cents; filter: 4 octaves; amplitude: 1
        let peak = |fel: u8| {
            let mut l = Lfo::new(&params(0.6, 0, fel, 127), 440.0, 0.0, 1);
            (0..20_000).map(|_| l.out(DT).abs()).fold(0.0f32, f32::max)
        };
        assert!((peak(0) - 2047.0).abs() < 10.0);
        assert!((peak(1) - 1.0).abs() < 0.01);
        assert!((peak(2) - 4.0).abs() < 0.02);
    }

    #[test]
    fn delay_and_amp_out() {
        let mut p = params(0.6, 0, 1, 127);
        p.delay = 32; // 32/127*4 s = ~1 s
        let mut l = Lfo::new(&p, 440.0, 0.0, 1);
        let first = l.out(DT);
        for _ in 0..900 {
            assert_eq!(l.out(DT), first, "frozen during the delay");
        }
        for _ in 0..300 {
            l.out(DT);
        }
        assert_ne!(l.out(DT), first);
        // amp_out: 1 - intensity + out
        let mut l = Lfo::new(&params(0.6, 0, 1, 64), 440.0, 0.0, 1);
        for _ in 0..1000 {
            let v = l.amp_out(DT);
            assert!((-1.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn deterministic_and_continuous_phase() {
        let p = params(0.6, 0, 1, 100);
        let a: Vec<f32> = {
            let mut l = Lfo::new(&p, 440.0, 0.0, 9);
            (0..100).map(|_| l.out(DT)).collect()
        };
        let b: Vec<f32> = {
            let mut l = Lfo::new(&p, 440.0, 0.0, 9);
            (0..100).map(|_| l.out(DT)).collect()
        };
        assert_eq!(a, b);
        // continuous: a note born at t=0.3 s is where a note born at 0 is at 0.3 s
        let mut pc = p;
        pc.continuous = true;
        let mut old = Lfo::new(&pc, 440.0, 0.0, 9);
        for _ in 0..300 {
            old.out(DT);
        }
        let mut young = Lfo::new(&pc, 440.0, 0.3, 9);
        assert!((old.out(DT) - young.out(DT)).abs() < 0.02);
    }

    #[test]
    fn random_amplitude_changes_each_cycle() {
        let mut p = params(0.7, 0, 1, 127);
        p.randomness = 127;
        let mut l = Lfo::new(&p, 440.0, 0.0, 5);
        let f = hz(&p);
        let cyc = (1.0 / f / DT) as usize;
        let peak = |l: &mut Lfo| (0..cyc).map(|_| l.out(DT).abs()).fold(0.0f32, f32::max);
        let a = peak(&mut l);
        let b = peak(&mut l);
        let c = peak(&mut l);
        assert!(a != b || b != c);
    }
}
