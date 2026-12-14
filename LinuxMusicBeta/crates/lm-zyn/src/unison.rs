//! Unison, in the two forms the original has:
//!
//! * [`UnisonVoices`]: the detune spread of an ADDsynth voice's sub-voices (the code in `ADnote`'s constructor and
//!   `compute_unison_freq_rap`): the frequency ratio of each, a slow random vibrato that makes them drift, and the
//!   phase inversion pattern. The engine renders each sub-voice's oscillator at `freq * ratio(k)`.
//! * [`Unison`]: the delay-line detuner (`DSP/Unison`) the reverb uses for its modulation (and any effect that wants
//!   a chorus-like voice): each of N taps of a delay line moves slowly, which shifts the pitch a little.

use crate::rng::Rng;

/// The spread, in cents, a voice's `Unison_frequency_spread` (0..127) stands for (`getUnisonFrequencySpreadCents`)
pub fn spread_cents(frequency_spread: u8) -> f32 {
    libm::powf(frequency_spread as f32 / 127.0 * 2.0, 2.0) * 50.0
}

/// The unison parameters of a voice (0..127 integers)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnisonParams {
    /// Sub-voices, 1..
    pub size: u8,
    pub frequency_spread: u8,
    pub stereo_spread: u8,
    pub vibrato: u8,
    pub vibrato_speed: u8,
    /// 0 none, 1 random, n >= 2: every n-th sub-voice
    pub invert_phase: u8,
}

impl Default for UnisonParams {
    fn default() -> Self {
        Self { size: 1, frequency_spread: 60, stereo_spread: 64, vibrato: 64, vibrato_speed: 64, invert_phase: 0 }
    }
}

/// The sub-voices of one voice of one note
#[derive(Debug)]
pub struct UnisonVoices {
    size: usize,
    base_rap: Vec<f32>,
    rap: Vec<f32>,
    invert: Vec<bool>,
    position: Vec<f32>,
    /// Position change per second
    step: Vec<f32>,
    amplitude: f32,
    stereo_spread: f32,
}

impl UnisonVoices {
    /// Room for `capacity` sub-voices, none set up (`reset` does that without allocating)
    pub fn with_capacity(capacity: usize) -> Self {
        let c = capacity.max(1);
        Self {
            size: 1,
            base_rap: Vec::with_capacity(c),
            rap: Vec::with_capacity(c),
            invert: Vec::with_capacity(c),
            position: Vec::with_capacity(c),
            step: Vec::with_capacity(c),
            amplitude: 0.0,
            stereo_spread: 0.0,
        }
    }

    pub fn new(p: &UnisonParams, rng: &mut Rng) -> Self {
        let mut u = Self::with_capacity(p.size.max(1) as usize);
        u.reset(p, rng);
        u
    }

    /// Sets the sub-voices up for a note (the constructor's work of `ADnote`); allocation-free while
    /// `p.size` stays within the capacity
    pub fn reset(&mut self, p: &UnisonParams, rng: &mut Rng) {
        let n = (p.size as usize).max(1);
        let spread = spread_cents(p.frequency_spread);
        let real_spread = libm::powf(2.0, spread * 0.5 / 1200.0);
        let vib_a = p.vibrato as f32 / 127.0;
        self.base_rap.clear();
        self.base_rap.resize(n, 1.0);
        let base = &mut self.base_rap;
        match n {
            1 => {}
            2 => {
                base[0] = 1.0 / real_spread;
                base[1] = real_spread;
            }
            _ => {
                let (mut min, mut max) = (-1.0e-6f32, 1.0e-6f32);
                // the raw values go into the ratios first, then are mapped in place
                for (k, v) in base.iter_mut().enumerate() {
                    let step = (k as f32 / (n - 1) as f32) * 2.0 - 1.0; // more uniform than pure noise
                    *v = step + (rng.next_f32() * 2.0 - 1.0) / (n - 1) as f32;
                    min = min.min(*v);
                    max = max.max(*v);
                }
                let diff = max - min;
                for v in base.iter_mut() {
                    // the lowest is -0.5 and the highest 0.5 (the original's comment says -1 and 1)
                    *v = libm::powf(2.0, spread * ((*v - (max + min) * 0.5) / diff) / 1200.0);
                }
            }
        }
        if n > 1 {
            for b in base.iter_mut() {
                *b = 1.0 + (*b - 1.0) * (1.0 - vib_a);
            }
        }
        let period0 = 0.25 * libm::powf(2.0, (1.0 - p.vibrato_speed as f32 / 127.0) * 4.0);
        self.position.clear();
        self.position.resize(n, 0.0);
        self.step.clear();
        self.step.resize(n, 0.0);
        for k in 0..n {
            self.position[k] = rng.next_f32() * 1.8 - 0.9;
            // the period varies at random from 50% to 200% of the base
            let period = period0 * libm::powf(2.0, rng.next_f32() * 2.0 - 1.0);
            let m = 4.0 / period;
            self.step[k] = if rng.next_f32() < 0.5 { -m } else { m };
        }
        let mut amplitude = (real_spread - 1.0) * vib_a;
        if n == 1 {
            self.step[0] = 0.0;
            self.position[0] = 0.0;
            amplitude = 0.0;
        }
        self.invert.clear();
        self.invert.resize(n, false);
        if n != 1 {
            match p.invert_phase {
                0 => {}
                1 => {
                    for v in self.invert.iter_mut() {
                        *v = rng.next_f32() > 0.5;
                    }
                }
                m => {
                    for (k, v) in self.invert.iter_mut().enumerate() {
                        *v = k % m as usize == 0;
                    }
                }
            }
        }
        self.rap.clear();
        self.rap.extend_from_slice(&self.base_rap);
        self.size = n;
        self.amplitude = amplitude;
        self.stereo_spread = p.stereo_spread as f32 / 127.0;
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// 0..1 (`Unison_stereo_spread / 127`)
    pub fn stereo_spread(&self) -> f32 {
        self.stereo_spread
    }

    /// Moves the vibratos on by `dt` seconds; `relbw` scales the whole detune (the bandwidth controller, 1 normally)
    pub fn update(&mut self, dt: f32, relbw: f32) {
        if self.size == 1 {
            self.rap[0] = 1.0;
            return;
        }
        for k in 0..self.size {
            let mut pos = self.position[k] + self.step[k] * dt;
            if pos <= -1.0 {
                pos = -1.0;
                self.step[k] = -self.step[k];
            }
            if pos >= 1.0 {
                pos = 1.0;
                self.step[k] = -self.step[k];
            }
            let vib = (pos - 0.333_333_33 * pos * pos * pos) * 1.5; // a smoother wave than the triangle
            self.rap[k] = 1.0 + ((self.base_rap[k] - 1.0) + vib * self.amplitude) * relbw;
            self.position[k] = pos;
        }
    }

    /// The frequency ratio of sub-voice `k` now
    pub fn ratio(&self, k: usize) -> f32 {
        self.rap[k]
    }

    /// Whether sub-voice `k`'s polarity is inverted
    pub fn inverted(&self, k: usize) -> bool {
        self.invert[k]
    }

    /// The ratios the detune sets before the vibrato, the spread itself
    pub fn base_ratios(&self) -> &[f32] {
        &self.base_rap
    }
}

/// The unison frequency span (`UNISON_FREQ_SPAN`)
const FREQ_SPAN: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default)]
struct Tap {
    position: f32,
    step: f32,
    realpos1: f32,
    realpos2: f32,
    relative_amplitude: f32,
}

/// The delay-line unison (`DSP/Unison`)
#[derive(Clone, Debug)]
pub struct Unison {
    size: usize,
    base_freq: f32,
    taps: Vec<Tap>,
    update_period: usize,
    update_k: usize,
    max_delay: usize,
    delay_k: usize,
    first_time: bool,
    delay_buffer: Vec<f32>,
    amplitude_samples: f32,
    bandwidth_cents: f32,
    sr: f32,
    rng: Rng,
}

impl Unison {
    /// `max_voices` is the most `set_size` will be asked for; `max_delay_s` the longest delay the amplitude may reach
    pub fn new(max_voices: usize, update_period_samples: usize, max_delay_s: f32, sample_rate: f32, seed: u32) -> Self {
        let max_delay = ((sample_rate * max_delay_s) as usize + 1).max(10);
        let mut u = Self {
            size: 1,
            base_freq: 1.0,
            taps: vec![Tap::default(); max_voices.max(1)],
            update_period: update_period_samples.max(1),
            update_k: 0,
            max_delay,
            delay_k: 0,
            first_time: true,
            delay_buffer: vec![0.0; max_delay],
            amplitude_samples: 0.0,
            bandwidth_cents: 10.0,
            sr: sample_rate,
            rng: Rng::new(seed),
        };
        u.set_size(1);
        u
    }

    pub fn set_size(&mut self, n: usize) {
        self.size = n.clamp(1, self.taps.len());
        self.first_time = true;
        self.update_parameters();
    }

    pub fn set_base_frequency(&mut self, f: f32) {
        self.base_freq = f.max(1.0e-3);
        self.update_parameters();
    }

    pub fn set_bandwidth(&mut self, cents: f32) {
        self.bandwidth_cents = cents.clamp(0.0, 1200.0);
        self.update_parameters();
    }

    fn update_parameters(&mut self) {
        let increments_per_second = self.sr / self.update_period as f32;
        for i in 0..self.size {
            let base = libm::powf(FREQ_SPAN, self.rng.next_f32() * 2.0 - 1.0);
            self.taps[i].relative_amplitude = base;
            let period = base / self.base_freq;
            let m = 4.0 / (period * increments_per_second);
            self.taps[i].step = if self.rng.next_f32() < 0.5 { -m } else { m };
        }
        let max_speed = libm::powf(2.0, self.bandwidth_cents / 1200.0);
        self.amplitude_samples = 0.125 * (max_speed - 1.0) * self.sr / self.base_freq;
        // a longer delay than the line holds would read what was not written yet
        let limit = (self.max_delay - 2) as f32;
        if self.amplitude_samples >= limit {
            self.amplitude_samples = limit;
        }
        self.update_data();
    }

    fn update_data(&mut self) {
        for k in 0..self.size {
            let t = &mut self.taps[k];
            let mut pos = t.position + t.step;
            if pos <= -1.0 {
                pos = -1.0;
                t.step = -t.step;
            } else if pos >= 1.0 {
                pos = 1.0;
                t.step = -t.step;
            }
            let vib = (pos - 0.333_333_33 * pos * pos * pos) * 1.5;
            let newval = 1.0 + 0.5 * (vib + 1.0) * self.amplitude_samples * t.relative_amplitude;
            // a tap never reaches past the end of the line (the relative amplitude goes up to 2x)
            let newval = newval.min((self.max_delay - 2) as f32);
            if self.first_time {
                t.realpos1 = newval;
                t.realpos2 = newval;
            } else {
                t.realpos1 = t.realpos2;
                t.realpos2 = newval;
            }
            t.position = pos;
        }
        self.first_time = false;
    }

    /// `input` and `output` may not alias; `output` gets the detuned mix, at `1/sqrt(N)` per tap, alternate taps inverted
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let volume = 1.0 / libm::sqrtf(self.size as f32);
        let xstep = 1.0 / self.update_period as f32;
        let mut xpos = self.update_k as f32 * xstep;
        for (i, &x) in input.iter().enumerate() {
            if self.update_k >= self.update_period {
                self.update_data();
                self.update_k = 0;
                xpos = 0.0;
            }
            self.update_k += 1;
            xpos += xstep;
            let mut out = 0.0;
            let mut sign = 1.0;
            for k in 0..self.size {
                let t = &self.taps[k];
                let vpos = t.realpos1 * (1.0 - xpos) + t.realpos2 * xpos;
                let pos = (self.delay_k + self.max_delay) as f32 - vpos - 1.0;
                let fl = libm::floorf(pos);
                let mut posi = fl as usize;
                let mut next = posi + 1;
                if posi >= self.max_delay {
                    posi -= self.max_delay;
                }
                if next >= self.max_delay {
                    next -= self.max_delay;
                }
                let posf = pos - fl;
                out += ((1.0 - posf) * self.delay_buffer[posi] + posf * self.delay_buffer[next]) * sign;
                sign = -sign;
            }
            output[i] = out * volume;
            self.delay_buffer[self.delay_k] = x;
            self.delay_k += 1;
            if self.delay_k >= self.max_delay {
                self.delay_k = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cents(r: f32) -> f32 {
        1200.0 * libm::log2f(r)
    }

    #[test]
    fn spread_law() {
        assert_eq!(spread_cents(0), 0.0);
        assert!((spread_cents(127) - 200.0).abs() < 1e-3);
        assert!((spread_cents(64) - 50.0 * libm::powf(64.0 / 127.0 * 2.0, 2.0)).abs() < 1e-3);
    }

    #[test]
    fn detune_spread_is_symmetric_and_reaches_the_edges() {
        for n in 3..=16u8 {
            let p = UnisonParams { size: n, frequency_spread: 80, vibrato: 0, ..Default::default() };
            let mut rng = Rng::new(n as u32);
            let u = UnisonVoices::new(&p, &mut rng);
            let c: Vec<f32> = u.base_ratios().iter().map(|r| cents(*r)).collect();
            let spread = spread_cents(80);
            let lo = c.iter().cloned().fold(f32::MAX, f32::min);
            let hi = c.iter().cloned().fold(f32::MIN, f32::max);
            // the original's comment says -1..1, its arithmetic gives -0.5..0.5 of the spread (as with two voices):
            // the whole width is `spread` cents
            assert!((lo + spread / 2.0).abs() < 0.01 * spread.max(1.0), "n {n}: lo {lo} spread {spread}");
            assert!((hi - spread / 2.0).abs() < 0.01 * spread.max(1.0), "n {n}: hi {hi}");
            assert!(c.iter().all(|x| x.abs() <= spread / 2.0 + 0.01));
        }
        // two voices: plus and minus half the spread, in cents
        let p = UnisonParams { size: 2, frequency_spread: 127, vibrato: 0, ..Default::default() };
        let u = UnisonVoices::new(&p, &mut Rng::new(1));
        assert!((cents(u.base_ratios()[1]) - 100.0).abs() < 0.01);
        assert!((cents(u.base_ratios()[0]) + 100.0).abs() < 0.01);
        // one voice: no detune, no vibrato
        let mut u = UnisonVoices::new(&UnisonParams::default(), &mut Rng::new(1));
        u.update(0.01, 1.0);
        assert_eq!(u.ratio(0), 1.0);
    }

    #[test]
    fn vibrato_moves_the_ratios_within_bounds_and_is_reproducible() {
        let p = UnisonParams { size: 5, frequency_spread: 100, vibrato: 100, vibrato_speed: 100, ..Default::default() };
        let run = || {
            let mut u = UnisonVoices::new(&p, &mut Rng::new(3));
            let mut out = vec![];
            for _ in 0..2000 {
                u.update(0.005, 1.0);
                out.push((0..5).map(|k| u.ratio(k)).collect::<Vec<_>>());
            }
            out
        };
        let a = run();
        assert_eq!(a, run());
        let first = &a[0];
        assert!(a.iter().any(|r| r.iter().zip(first).any(|(x, y)| (x - y).abs() > 1e-4)), "they drift");
        let max_c = spread_cents(100);
        for r in &a {
            for x in r {
                // detune plus vibrato stays within the span the parameters allow
                assert!(cents(*x).abs() <= max_c * 1.1 + 1.0);
            }
        }
        // relbw 0 collapses the unison
        let mut u = UnisonVoices::new(&p, &mut Rng::new(3));
        u.update(0.01, 0.0);
        assert!((0..5).all(|k| u.ratio(k) == 1.0));
    }

    #[test]
    fn invert_patterns() {
        let mk = |inv: u8| {
            let p = UnisonParams { size: 6, invert_phase: inv, ..Default::default() };
            UnisonVoices::new(&p, &mut Rng::new(2))
        };
        assert!((0..6).all(|k| !mk(0).inverted(k)));
        let u = mk(2);
        assert_eq!((0..6).map(|k| u.inverted(k)).collect::<Vec<_>>(), [true, false, true, false, true, false]);
        let u = mk(3);
        assert_eq!((0..6).map(|k| u.inverted(k)).collect::<Vec<_>>(), [true, false, false, true, false, false]);
        let u = mk(1);
        assert!(!u.inverted(0) || (0..6).any(|k| u.inverted(k)));
    }

    #[test]
    fn delay_unison_block_invariant_and_detunes() {
        let sr = 48_000.0;
        let n = 20_000;
        let input: Vec<f32> = (0..n).map(|i| libm::sinf(2.0 * core::f32::consts::PI * 440.0 * i as f32 / sr)).collect();
        let render = |block: usize| {
            let mut u = Unison::new(4, 128, 0.05, sr, 7);
            u.set_size(3);
            u.set_base_frequency(440.0);
            u.set_bandwidth(50.0);
            let mut out = vec![0.0f32; n];
            let mut s = 0;
            while s < n {
                let e = (s + block).min(n);
                u.process(&input[s..e], &mut out[s..e]);
                s = e;
            }
            out
        };
        let r = render(256);
        for b in [1, 32, 100, 441, 1024] {
            assert_eq!(render(b), r, "block {b}");
        }
        assert!(r.iter().all(|v| v.is_finite()));
        // the mix is not silent and not a copy of the input
        let rms = (r[10_000..].iter().map(|v| v * v).sum::<f32>() / 10_000.0).sqrt();
        assert!(rms > 0.05, "{rms}");
        // one voice with no bandwidth is just a delay of two samples
        let mut u = Unison::new(1, 128, 0.05, sr, 7);
        u.set_base_frequency(440.0);
        u.set_bandwidth(0.0);
        let mut out = vec![0.0f32; 1000];
        u.process(&input[..1000], &mut out);
        // (the first update period glides from the default bandwidth's delay)
        for i in 300..1000 {
            assert!((out[i] - input[i - 2]).abs() < 1e-4, "{i}");
        }
    }
}

clone_fields!(UnisonVoices { size, base_rap, rap, invert, position, step, amplitude, stereo_spread });
