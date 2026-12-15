//! Packet-loss concealment for PCM (docs/streaming-audio.md, section 6): the signal's own period repeated
//! (pitch-synchronous, so it continues the tail of what was heard), at full level for a few milliseconds, then faded to
//! silence by 20 ms; when real data returns the continuation is crossfaded into it. Never a hard splice.
//!
//! # Why no step is larger than the signal's own plus a bounded term
//!
//! Let `A` be the signal's peak, `s` the largest sample-to-sample step the signal itself has, `L` the period found.
//! The sample after the last real one, `x[N-1] + (x[N-1] - x[N-2])` (its linear extrapolation) is what the first
//! concealed sample is *made* to be: the copy `x[N-L]` is corrected by `delta = extrapolation - x[N-L]`, which fades
//! out over [`JOIN`] frames as a raised cosine. So:
//!
//! 1. at the join the step is the previous step of the signal: at most `s`;
//! 2. after it, the steps are those of a stretch of the signal itself (a periodic copy: at most `s`) plus the
//!    correction's own slope, at most `|delta| * pi / (2 * JOIN)` (the correction is part of the repeated period, so each wrap is a join as well), and `|delta| <= 2A` (both are within `[-A, A]`);
//! 3. the fade to silence adds at most `A * pi / (2 * (fade length))` per frame, [`FADE_SLOPE`] of `A` at 48 kHz;
//! 4. back to real data, the linear crossfade over [`CROSSFADE`] frames adds at most `|real - copy| / CROSSFADE <=
//!    2A / CROSSFADE` per frame.
//!
//! The bound is [`step_bound`]; the tests hold the output to it. It does not depend on what was measured.

const HIST: usize = 1024;
const WINDOW: usize = 384;
const LAG_MIN: usize = 24;
const LAG_MAX: usize = HIST - WINDOW;
/// Crossfade length back into real data, in frames
pub const CROSSFADE: usize = 128;
/// Frames over which the join's correction fades out
pub const JOIN: usize = 64;
/// The fade to silence's slope per frame, as a fraction of the peak (20 ms - 4 ms = 768 frames at 48 kHz)
pub const FADE_SLOPE: f32 = std::f32::consts::FRAC_PI_2 / 768.0;

/// The largest step a concealed stretch can have, for a signal of peak `peak` whose own largest step is `own`
pub fn step_bound(peak: f32, own: f32) -> f32 {
    own + 2.0 * peak * std::f32::consts::FRAC_PI_2 / JOIN as f32 + peak * FADE_SLOPE + 2.0 * peak / CROSSFADE as f32
}

#[derive(Debug)]
pub struct Conceal {
    channels: usize,
    rate: u32,
    /// The last `HIST` frames of real signal (linear, newest last)
    hist: Vec<f32>,
    filled: usize,
    /// Frozen copy at the loss start, and the lag found in it
    frozen: Vec<f32>,
    lag: usize,
    /// Frames concealed since the loss began (0: not in a loss)
    run: usize,
    /// Frames of the exit crossfade done
    xf: usize,
    /// The join's correction per channel
    delta: Vec<f32>,
    /// The correlation per lag, kept between losses
    corr: Vec<f32>,
}

impl Conceal {
    pub fn new(channels: usize, rate: u32) -> Self {
        Self {
            channels,
            rate,
            hist: vec![0.0; HIST * channels],
            filled: 0,
            frozen: vec![0.0; HIST * channels],
            lag: LAG_MIN,
            run: 0,
            xf: 0,
            delta: vec![0.0; channels],
            corr: vec![0.0; LAG_MAX + 1],
        }
    }

    pub fn in_loss(&self) -> bool {
        self.run > 0
    }

    /// Real signal went by: remember its tail
    pub fn push_real(&mut self, data: &[f32]) {
        let ch = self.channels;
        let n = data.len() / ch;
        if n >= HIST {
            self.hist.copy_from_slice(&data[(n - HIST) * ch..n * ch]);
        } else {
            self.hist.copy_within(n * ch.., 0);
            let at = (HIST - n) * ch;
            self.hist[at..].copy_from_slice(&data[..n * ch]);
        }
        self.filled = (self.filled + n).min(HIST);
    }

    fn gain(&self, r: usize) -> f32 {
        let g1 = (self.rate as usize * 4) / 1000;
        let g2 = (self.rate as usize * 20) / 1000;
        if r < g1 {
            1.0
        } else if r >= g2 {
            0.0
        } else {
            let x = (r - g1) as f32 / (g2 - g1) as f32;
            0.5 * (1.0 + (std::f32::consts::PI * x).cos())
        }
    }

    fn start_loss(&mut self) {
        self.frozen.copy_from_slice(&self.hist);
        self.lag = self.find_lag();
        let ch = self.channels;
        for c in 0..ch {
            let last = self.frozen[(HIST - 1) * ch + c];
            let prev = self.frozen[(HIST - 2) * ch + c];
            let copy = self.frozen[(HIST - self.lag) * ch + c];
            self.delta[c] = ((2.0 * last - prev) - copy).clamp(-1.0, 1.0);
        }
        self.run = 0;
        self.xf = 0;
    }

    /// The period of the tail: the shortest lag within 5% of the best normalized correlation
    fn find_lag(&mut self) -> usize {
        let ch = self.channels;
        let frozen = &self.frozen;
        let mono = |i: usize| -> f32 { (0..ch).map(|c| frozen[i * ch + c]).sum::<f32>() };
        let avail = self.filled.min(HIST);
        let window = WINDOW.min(avail / 2);
        let top = LAG_MAX.min(avail - window);
        if top < LAG_MIN + 8 {
            // Hardly any history (the start of a stream): repeat what there is
            return top.max(1);
        }
        let end = HIST;
        let corr = &mut self.corr;
        corr[..=top].fill(0.0);
        let mut best = 0.0f32;
        for (lag, slot) in corr.iter_mut().enumerate().skip(LAG_MIN) {
            let (mut xy, mut xx, mut yy) = (0.0f32, 1e-9f32, 1e-9f32);
            for i in end - window..end {
                let a = mono(i);
                let b = mono(i - lag);
                xy += a * b;
                xx += a * a;
                yy += b * b;
            }
            *slot = xy / (xx * yy).sqrt();
            best = best.max(*slot);
        }
        for (lag, c) in corr.iter().enumerate().skip(LAG_MIN) {
            if *c >= 0.95 * best && *c > 0.0 {
                // Refine to the local maximum nearby
                let mut l = lag;
                while l < top && corr[l + 1] > corr[l] {
                    l += 1;
                }
                return l;
            }
        }
        480.min(top)
    }

    fn ext(&self, r: usize, c: usize) -> f32 {
        let ch = self.channels;
        // The first period, corrected at its start, repeated: every wrap of the period is the join again
        let k = r % self.lag;
        let join_len = JOIN.min(self.lag);
        let join =
            if k < join_len { 0.5 * (1.0 + (std::f32::consts::PI * k as f32 / join_len as f32).cos()) } else { 0.0 };
        (self.frozen[(HIST - self.lag + k) * ch + c] + self.delta[c] * join) * self.gain(r)
    }

    /// Makes `frames` frames of concealment into `out` (interleaved), continuing the loss in progress
    pub fn fill(&mut self, out: &mut [f32], frames: usize) {
        // A loss during the exit crossfade of the last one starts again from what was output (which is continuous)
        if self.run == 0 || self.xf > 0 {
            self.start_loss();
        }
        let ch = self.channels;
        for f in 0..frames {
            for c in 0..ch {
                out[f * ch + c] = self.ext(self.run + f, c);
            }
        }
        self.run += frames;
    }

    /// Real data returns after a loss: the first [`CROSSFADE`] frames (over as many packets as it takes) are the
    /// linear blend of the continuation and the data (they are the same signal, so equal gain, not equal power)
    pub fn blend_in(&mut self, real: &mut [f32]) {
        if self.run == 0 {
            return;
        }
        let ch = self.channels;
        let n = real.len() / ch;
        for f in 0..n {
            if self.xf >= CROSSFADE {
                break;
            }
            let w = (self.xf as f32 + 0.5) / CROSSFADE as f32;
            for c in 0..ch {
                real[f * ch + c] = real[f * ch + c] * w + self.ext(self.run + self.xf, c) * (1.0 - w);
            }
            self.xf += 1;
        }
        if self.xf >= CROSSFADE {
            self.run = 0;
            self.xf = 0;
        }
    }

    /// Concealed frames appended to the history too (a loss that is followed by another one continues from the
    /// frozen tail, so this is only for the real-data path)
    pub fn reset(&mut self) {
        self.run = 0;
        self.xf = 0;
        self.filled = 0;
        self.hist.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f32, from: usize, n: usize, ch: usize) -> Vec<f32> {
        (0..n * ch).map(|i| 0.5 * (2.0 * std::f32::consts::PI * f * (from + i / ch) as f32 / 48000.0).sin()).collect()
    }

    #[test]
    fn a_lost_stretch_of_a_sine_has_no_click() {
        for (f, lost) in [(220.0, 128), (440.0, 128), (1000.0, 256), (3000.0, 64), (440.0, 1500)] {
            let mut c = Conceal::new(2, 48000);
            let first = sine(f, 0, 2000, 2);
            c.push_real(&first);
            let mut gap = vec![0.0; lost * 2];
            c.fill(&mut gap, lost);
            let mut next = sine(f, 2000 + lost, 256, 2);
            for part in next.chunks_mut(2 * 64) {
                c.blend_in(part);
            }
            let mut all = first[first.len() - 2 * 64..].to_vec();
            all.extend_from_slice(&gap);
            all.extend_from_slice(&next);
            // The sine's own largest step, with margin for the fade and the crossfade
            let own = 0.5 * 2.0 * (std::f32::consts::PI * f / 48000.0).sin();
            let step =
                all.chunks(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(step <= step_bound(0.5, own), "{f} Hz, {lost} lost: step {step} vs own {own}");
            assert!(all.iter().all(|x| x.is_finite() && x.abs() <= 0.55));
        }
    }

    #[test]
    fn long_loss_fades_to_silence() {
        let mut c = Conceal::new(1, 48000);
        c.push_real(&sine(440.0, 0, 2000, 1));
        let mut gap = vec![0.0; 3000];
        c.fill(&mut gap, 3000);
        assert!(gap[2000..].iter().all(|x| *x == 0.0));
        assert!(gap[..100].iter().any(|x| x.abs() > 0.1));
    }
}
