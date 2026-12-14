//! `FormantFilter`: up to 12 band pass filters in parallel whose frequency, amplitude and Q are an interpolation
//! between the vowels of a sequence, the position along the sequence being the filter's "frequency" input.
//!
//! The position moves toward its target at the original's slowness, now per second of audio (the original's was per
//! buffer), on the internal grid; the formants keep gliding to the target even when the input stops moving (the
//! original stopped dead within 0.001 of it).

use crate::analog_filter::AnalogFilter;
use crate::filter::FilterParams;
use crate::{CONTROL_GRID, FF_MAX_FORMANTS, FF_MAX_SEQUENCE, FF_MAX_VOWELS, db_to_rap};

/// The original ran at 44.1 kHz with 256-sample buffers: its slowness was per 5.8 ms
const REFERENCE_STEP_S: f32 = 256.0 / 44_100.0;

#[derive(Clone, Copy, Debug, Default)]
struct Formant {
    freq: f32,
    amp: f32,
    q: f32,
}

#[derive(Debug)]
pub struct FormantFilter {
    sr: f32,
    num: usize,
    filters: Vec<AnalogFilter>,
    par: [[Formant; FF_MAX_FORMANTS]; FF_MAX_VOWELS],
    current: [Formant; FF_MAX_FORMANTS],
    target: [Formant; FF_MAX_FORMANTS],
    old_amp: [f32; FF_MAX_FORMANTS],
    sequence: [u8; FF_MAX_SEQUENCE],
    sequencesize: usize,
    /// Per control step
    slowness: f32,
    vowelclearness: f32,
    sequencestretch: f32,
    qfactor: f32,
    outgain: f32,
    first: bool,
    phase: usize,
    scratch_in: Vec<f32>,
    scratch_out: Vec<f32>,
}

impl FormantFilter {
    pub fn new(p: &FilterParams, sample_rate: f32) -> Self {
        let num = (p.numformants as usize).clamp(1, FF_MAX_FORMANTS);
        let filters = (0..num).map(|_| AnalogFilter::new(4, 1000.0, 10.0, p.stages as usize, sample_rate)).collect();
        let mut par = [[Formant::default(); FF_MAX_FORMANTS]; FF_MAX_VOWELS];
        for (j, v) in par.iter_mut().enumerate() {
            for (i, f) in v.iter_mut().enumerate().take(num) {
                let src = p.vowels[j][i];
                *f = Formant { freq: p.formant_freq(src.freq), amp: FilterParams::formant_amp(src.amp), q: FilterParams::formant_q(src.q) };
            }
        }
        let base_slow = libm::powf(1.0 - p.formantslowness as f32 / 128.0, 3.0);
        let step = CONTROL_GRID as f32 / sample_rate;
        // the same smoothing per second as the original's per 5.8 ms
        let slowness = 1.0 - libm::powf(1.0 - base_slow, step / REFERENCE_STEP_S);
        let mut stretch = libm::powf(0.1, (p.sequencestretch as f32 - 32.0) / 48.0);
        if p.sequencereversed {
            stretch = -stretch;
        }
        let cur = Formant { freq: 1000.0, amp: 1.0, q: 2.0 };
        Self {
            sr: sample_rate,
            num,
            filters,
            par,
            current: [cur; FF_MAX_FORMANTS],
            target: [cur; FF_MAX_FORMANTS],
            old_amp: [1.0; FF_MAX_FORMANTS],
            sequence: p.sequence,
            sequencesize: (p.sequencesize as usize).clamp(1, FF_MAX_SEQUENCE),
            slowness,
            vowelclearness: libm::powf(10.0, (p.vowelclearness as f32 - 32.0) / 48.0),
            sequencestretch: stretch,
            qfactor: 1.0,
            outgain: db_to_rap(p.get_gain()),
            first: true,
            phase: 0,
            scratch_in: vec![0.0; CONTROL_GRID],
            scratch_out: vec![0.0; CONTROL_GRID],
        }
    }

    pub fn cleanup(&mut self) {
        for f in &mut self.filters {
            f.cleanup();
        }
    }

    /// Starts over for a new note (state cleared, the first position set at once): no allocation
    pub fn restart(&mut self) {
        let cur = Formant { freq: 1000.0, amp: 1.0, q: 2.0 };
        for f in &mut self.filters {
            f.restart();
        }
        self.current = [cur; FF_MAX_FORMANTS];
        self.target = [cur; FF_MAX_FORMANTS];
        self.old_amp = [1.0; FF_MAX_FORMANTS];
        self.qfactor = 1.0;
        self.first = true;
        self.phase = 0;
    }

    /// Position in the vowel sequence (`setpos`): the target the formants glide to
    fn set_pos(&mut self, input: f32) {
        let mut pos = libm::fmodf(input * self.sequencestretch, 1.0);
        if pos < 0.0 {
            pos += 1.0;
        }
        let n = self.sequencesize;
        let p2 = ((pos * n as f32) as usize).min(n - 1);
        let p1 = if p2 == 0 { n - 1 } else { p2 - 1 };
        let mut pos = libm::fmodf(pos * n as f32, 1.0).clamp(0.0, 1.0);
        pos = (libm::atanf((pos * 2.0 - 1.0) * self.vowelclearness) / libm::atanf(self.vowelclearness) + 1.0) * 0.5;
        let v1 = (self.sequence[p1] as usize).min(FF_MAX_VOWELS - 1);
        let v2 = (self.sequence[p2] as usize).min(FF_MAX_VOWELS - 1);
        for i in 0..self.num {
            let (a, b) = (self.par[v1][i], self.par[v2][i]);
            self.target[i] = Formant {
                freq: a.freq * (1.0 - pos) + b.freq * pos,
                amp: a.amp * (1.0 - pos) + b.amp * pos,
                q: a.q * (1.0 - pos) + b.q * pos,
            };
        }
        if self.first {
            self.current = self.target;
            self.old_amp = core::array::from_fn(|i| self.current[i].amp);
            for i in 0..self.num {
                self.filters[i].set_freq_and_q(self.current[i].freq, self.current[i].q * self.qfactor);
            }
            self.first = false;
        }
    }

    /// `frequency` in Hz (as the original's `setfreq_and_q`: converted to the position `log2(f / 1000)`) and the Q factor
    pub fn set_freq_and_q(&mut self, frequency: f32, q: f32) {
        self.qfactor = q;
        self.set_pos(libm::log2f(frequency.max(1.0e-3)) - 9.965_784);
    }

    fn tick(&mut self) {
        let k = self.slowness;
        for i in 0..self.num {
            let (c, t) = (&mut self.current[i], self.target[i]);
            c.freq += (t.freq - c.freq) * k;
            c.amp += (t.amp - c.amp) * k;
            c.q += (t.q - c.q) * k;
            self.filters[i].set_freq_and_q(c.freq, c.q * self.qfactor);
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        let mut i = 0;
        while i < buf.len() {
            if self.phase == 0 {
                self.tick();
            }
            let n = (CONTROL_GRID - self.phase).min(buf.len() - i);
            let chunk = &mut buf[i..i + n];
            self.scratch_in[..n].copy_from_slice(chunk);
            chunk.fill(0.0);
            for j in 0..self.num {
                for (o, s) in self.scratch_out[..n].iter_mut().zip(&self.scratch_in[..n]) {
                    *o = *s * self.outgain;
                }
                self.filters[j].process(&mut self.scratch_out[..n]);
                // the amplitude moves linearly across the grid step, from the last step's to this one's
                let (a0, a1) = (self.old_amp[j], self.current[j].amp);
                for (k, (o, s)) in chunk.iter_mut().zip(&self.scratch_out[..n]).enumerate() {
                    let x = (self.phase + k) as f32 / CONTROL_GRID as f32;
                    *o += *s * (a0 + (a1 - a0) * x);
                }
                if self.phase + n == CONTROL_GRID {
                    self.old_amp[j] = a1;
                }
            }
            self.phase = (self.phase + n) % CONTROL_GRID;
            i += n;
        }
        let _ = self.sr;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analog_filter::tests::measure;

    const SR: f32 = 48_000.0;

    fn params() -> FilterParams {
        let mut p = FilterParams::new(0, 64, 64);
        p.category = 1;
        p.numformants = 2;
        p.sequencesize = 2;
        p.sequence[0] = 0;
        p.sequence[1] = 1;
        p.formantslowness = 64;
        // vowel 0: formants at 500 Hz and 2 kHz; vowel 1: at 1 kHz and 3 kHz. octaves 5.25 around 1 kHz
        let (octaves, center) = (p.octaves_freq(), p.center_freq());
        let x = move |hz: f32| {
            let lo = center / libm::sqrtf(libm::powf(2.0, octaves));
            (127.0 * libm::log2f(hz / lo) / octaves).round() as u8
        };
        for (j, fs) in [[500.0, 2000.0], [1000.0, 3000.0]].iter().enumerate() {
            for (i, hz) in fs.iter().enumerate() {
                p.vowels[j][i] = crate::filter::FormantPar { freq: x(*hz), amp: 127, q: 90 };
            }
        }
        p
    }

    /// The input (Hz of the filter's "frequency") that puts the sequence position at `pos` (0..1), for a filter of
    /// the default stretch of `params`
    fn input_for(p: &FilterParams, pos: f32) -> f32 {
        let stretch = libm::powf(0.1, (p.sequencestretch as f32 - 32.0) / 48.0);
        libm::powf(2.0, 9.965_784 + pos / stretch)
    }

    #[test]
    fn formants_sit_where_the_vowel_says() {
        let p = params();
        let g = |hz: f32, pos: f32| {
            let mut f = FormantFilter::new(&p, SR);
            f.set_freq_and_q(input_for(&p, pos), 1.0);
            measure(|b| f.process(b), SR, hz)
        };
        // two vowels in the sequence: the position 0.5 is the first (500 Hz and 2 kHz), 0 (or 1) the second (1 kHz and 3 kHz)
        assert!(g(500.0, 0.5) > 3.0 * g(1000.0, 0.5) && g(2000.0, 0.5) > 3.0 * g(4000.0, 0.5));
        assert!(g(1000.0, 0.0) > 3.0 * g(500.0, 0.0) && g(3000.0, 0.0) > 3.0 * g(2000.0, 0.0));
    }

    #[test]
    fn glides_between_vowels_and_reaches_the_target() {
        let p = params();
        let mut f = FormantFilter::new(&p, SR);
        let pos0 = 1000.0f32;
        f.set_freq_and_q(pos0, 1.0);
        let mut x = vec![0.0f32; 480];
        f.process(&mut x);
        assert_eq!(f.target[0].freq.round(), f.current[0].freq.round());
        // move to a position half way along the sequence: the formants glide there, however still the input is
        f.set_freq_and_q(pos0 * libm::powf(2.0, 0.3), 1.0);
        let t = f.target[0].freq;
        assert!((t - f.current[0].freq).abs() > 10.0);
        for _ in 0..200 {
            let mut x = vec![0.0f32; 64];
            f.process(&mut x);
        }
        assert!((f.current[0].freq - t).abs() / t < 0.01, "{} vs {}", f.current[0].freq, t);
    }

    #[test]
    fn block_invariant_and_stable() {
        let p = params();
        let input: Vec<f32> = (0..6000).map(|i| libm::sinf(i as f32 * 0.07) + libm::sinf(i as f32 * 0.31)).collect();
        let render = |block: usize| {
            let mut f = FormantFilter::new(&p, SR);
            f.set_freq_and_q(1.0, 1.0);
            let mut out = input.clone();
            let mut s = 0;
            while s < out.len() {
                let e = (s + block).min(out.len());
                if s % 64 == 0 {
                    f.set_freq_and_q(0.001 * libm::powf(1.0 + s as f32 / 6000.0, 4.0), 1.0);
                }
                let seg = ((s / 64 + 1) * 64).min(e);
                f.process(&mut out[s..seg]);
                s = seg;
            }
            out
        };
        let r = render(64);
        assert!(r.iter().all(|v| v.is_finite()));
        for b in [16, 100, 441, 1024] {
            assert_eq!(render(b), r, "block {b}");
        }
    }
}

clone_fields!(FormantFilter { sr, num, filters, par, current, target, old_amp, sequence, sequencesize, slowness, vowelclearness, sequencestretch, qfactor, outgain, first, phase, scratch_in, scratch_out });
