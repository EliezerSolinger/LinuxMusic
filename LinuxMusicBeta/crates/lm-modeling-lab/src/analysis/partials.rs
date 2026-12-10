//! Partial analysis (6.2): high-resolution peak frequency of a single partial (a direct DTFT, refined by a golden
//! section search, so no bin quantisation), STFT peak picking with parabolic interpolation of the log magnitude, the
//! sliding single-bin envelope (amplitude and phase of one partial over time), and McAulay-Quatieri style tracking.

use super::fft::{Cx, fft_real_padded, hann, next_pow2};
use core::f64::consts::PI;

/// DTFT of the (already windowed) signal at `freq_hz`.
pub fn dtft(xw: &[f64], rate: f64, freq_hz: f64) -> Cx {
    let w = 2.0 * PI * freq_hz / rate;
    let step = Cx::cis(-w);
    let (mut re, mut im) = (0.0, 0.0);
    let mut z = Cx::new(1.0, 0.0);
    for (i, &v) in xw.iter().enumerate() {
        if i % 256 == 0 {
            z = Cx::cis(-w * i as f64);
        }
        re += v * z.re;
        im += v * z.im;
        z = z * step;
    }
    Cx::new(re, im)
}

/// A refined spectral peak.
#[derive(Clone, Copy, Debug)]
pub struct PeakInfo {
    pub freq: f64,
    /// Sinusoid amplitude (a sinusoid of amplitude `a` reads `a`).
    pub amp: f64,
    /// Peak magnitude over the median magnitude of the search range (a crude signal-to-noise figure).
    pub prominence: f64,
}

/// Holds the Hann-windowed signal and its zero-padded FFT, so that many partials can be looked up cheaply: the FFT
/// gives the coarse maximum, then a golden-section search on the exact DTFT refines it (no bin quantisation,
/// no interpolation bias).
#[derive(Debug)]
pub struct PeakFinder {
    rate: f64,
    xw: Vec<f64>,
    norm: f64,
    mags: Vec<f64>,
    n_fft: usize,
}

impl PeakFinder {
    pub fn new(x: &[f64], rate: f64) -> Self {
        let win = hann(x.len());
        let xw: Vec<f64> = x.iter().zip(&win).map(|(a, b)| a * b).collect();
        let norm = 2.0 / win.iter().sum::<f64>().max(1e-300);
        let n_fft = next_pow2(3 * x.len().max(16)).min(1 << 23).max(x.len().next_power_of_two());
        let spec = fft_real_padded(&xw, n_fft);
        let mags = spec[..n_fft / 2].iter().map(|c| c.abs()).collect();
        Self { rate, xw, norm, mags, n_fft }
    }

    fn bin_hz(&self) -> f64 {
        self.rate / self.n_fft as f64
    }

    /// The strongest peak within `near_hz +- half_width_hz`; `None` if the maximum lies on the edge of the range.
    pub fn find(&self, near_hz: f64, half_width_hz: f64) -> Option<PeakInfo> {
        let bh = self.bin_hz();
        let lo = (((near_hz - half_width_hz) / bh).floor().max(2.0)) as usize;
        let hi = (((near_hz + half_width_hz) / bh).ceil() as usize).min(self.mags.len() - 2);
        if hi <= lo + 3 {
            return None;
        }
        let range = &self.mags[lo..=hi];
        let (bi, &bv) = range.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
        if bi == 0 || bi == range.len() - 1 || bv <= 0.0 {
            return None;
        }
        let mut sorted = range.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let median = sorted[sorted.len() / 2].max(1e-300);
        let k = lo + bi;
        let (mut a, mut b) = ((k as f64 - 1.0) * bh, (k as f64 + 1.0) * bh);
        let gr = 0.5 * (libm::sqrt(5.0) - 1.0);
        let f = |q: f64| dtft(&self.xw, self.rate, q).abs();
        let (mut c, mut d) = (b - gr * (b - a), a + gr * (b - a));
        let (mut fc, mut fd) = (f(c), f(d));
        for _ in 0..36 {
            if fc > fd {
                b = d;
                d = c;
                fd = fc;
                c = b - gr * (b - a);
                fc = f(c);
            } else {
                a = c;
                c = d;
                fc = fd;
                d = a + gr * (b - a);
                fd = f(d);
            }
        }
        let fpk = 0.5 * (a + b);
        Some(PeakInfo { freq: fpk, amp: f(fpk) * self.norm, prominence: bv / median })
    }
}

/// The refined spectral peak of `x` within `near_hz +- half_width_hz` (Hann window over the whole signal).
/// Returns `(frequency in Hz, amplitude)`, or `None` if the maximum is at the edge of the search range.
pub fn refine_peak(x: &[f64], rate: f64, near_hz: f64, half_width_hz: f64) -> Option<(f64, f64)> {
    if x.len() < 16 {
        return None;
    }
    PeakFinder::new(x, rate).find(near_hz, half_width_hz).map(|p| (p.freq, p.amp))
}

/// Frequency of the strongest spectral peak near `near_hz` (see [`refine_peak`]).
pub fn peak_frequency(x: &[f64], rate: f64, near_hz: f64, half_width_hz: f64) -> Option<f64> {
    refine_peak(x, rate, near_hz, half_width_hz).map(|p| p.0)
}

/// Amplitude of the strongest spectral peak near `near_hz` (0 if none).
pub fn peak_magnitude(x: &[f64], rate: f64, near_hz: f64, half_width_hz: f64) -> f64 {
    refine_peak(x, rate, near_hz, half_width_hz).map(|p| p.1).unwrap_or(0.0)
}

/// One peak of a short-time spectrum.
#[derive(Clone, Copy, Debug)]
pub struct Peak {
    pub freq: f64,
    /// Sinusoid amplitude (linear) estimated at the interpolated peak.
    pub amp: f64,
}

/// Peaks of one frame: Hann window, zero padding by `pad` (power of two, >= 1), local maxima more than
/// `min_db_below_max` dB under the strongest peak are dropped, frequency and height by parabolic interpolation of
/// the log magnitude (Smith & Serra, 1987).
pub fn stft_peaks(frame: &[f64], rate: f64, pad: usize, min_db_below_max: f64) -> Vec<Peak> {
    let n = next_pow2(frame.len() * pad.max(1));
    let win = hann(frame.len());
    let xw: Vec<f64> = frame.iter().zip(&win).map(|(a, b)| a * b).collect();
    let spec = fft_real_padded(&xw, n);
    let mags: Vec<f64> = spec[..n / 2].iter().map(|c| c.abs()).collect();
    let mx = mags.iter().cloned().fold(0.0, f64::max);
    if mx <= 0.0 {
        return vec![];
    }
    let thresh = mx * libm::pow(10.0, -min_db_below_max / 20.0);
    let norm = 2.0 / win.iter().sum::<f64>();
    let mut out = vec![];
    for k in 2..n / 2 - 1 {
        if mags[k] > thresh && mags[k] > mags[k - 1] && mags[k] >= mags[k + 1] {
            let (a, b, c) =
                (libm::log(mags[k - 1].max(1e-300)), libm::log(mags[k]), libm::log(mags[k + 1].max(1e-300)));
            let den = a - 2.0 * b + c;
            let delta = if den.abs() < 1e-300 { 0.0 } else { 0.5 * (a - c) / den };
            let peak_log = b - 0.25 * (a - c) * delta;
            out.push(Peak { freq: (k as f64 + delta) * rate / n as f64, amp: libm::exp(peak_log) * norm });
        }
    }
    out
}

/// One tracked partial: `(time s, frequency Hz, amplitude)` per frame.
#[derive(Clone, Debug, Default)]
pub struct Track {
    pub points: Vec<(f64, f64, f64)>,
}

/// Tracks partials over a recording: STFT frames of `frame` samples every `hop`, peaks per frame, matched to the
/// previous frame's tracks within `max_jump_cents` (nearest first); unmatched peaks start tracks, tracks unmatched
/// for a frame end. Returns tracks with at least `min_len` points.
pub fn track_partials(
    x: &[f64],
    rate: f64,
    frame: usize,
    hop: usize,
    pad: usize,
    min_db_below_max: f64,
    max_jump_cents: f64,
    min_len: usize,
) -> Vec<Track> {
    let mut done: Vec<Track> = vec![];
    let mut active: Vec<Track> = vec![];
    let mut start = 0usize;
    while start + frame <= x.len() {
        let t = (start + frame / 2) as f64 / rate;
        let peaks = stft_peaks(&x[start..start + frame], rate, pad, min_db_below_max);
        let mut used = vec![false; peaks.len()];
        let mut next: Vec<Track> = vec![];
        for tr in active.drain(..) {
            let last = tr.points.last().unwrap().1;
            let mut best: Option<(usize, f64)> = None;
            for (i, p) in peaks.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let c = (1200.0 * libm::log2(p.freq / last)).abs();
                if c <= max_jump_cents && best.map(|b| c < b.1).unwrap_or(true) {
                    best = Some((i, c));
                }
            }
            match best {
                Some((i, _)) => {
                    used[i] = true;
                    let mut tr = tr;
                    tr.points.push((t, peaks[i].freq, peaks[i].amp));
                    next.push(tr);
                }
                None => done.push(tr),
            }
        }
        for (i, p) in peaks.iter().enumerate() {
            if !used[i] {
                next.push(Track { points: vec![(t, p.freq, p.amp)] });
            }
        }
        active = next;
        start += hop;
    }
    done.extend(active);
    done.retain(|t| t.points.len() >= min_len);
    done
}

/// The sliding single-bin envelope of one partial: at each hop, the Hann-windowed DTFT at `freq_hz` over `window`
/// samples. Returns `(time of window centre in s, complex amplitude)`, where the magnitude is the sinusoid amplitude and
/// the phase advance between frames gives the frequency offset (`+(1/2 pi hop)` Hz per radian). An exponentially
/// decaying sinusoid yields an exactly exponential envelope (the window only scales it), so the decay rate is unbiased.
pub fn sliding_envelope(x: &[f64], rate: f64, freq_hz: f64, window: usize, hop: usize) -> Vec<(f64, Cx)> {
    let win = hann(window);
    let norm = 2.0 / win.iter().sum::<f64>();
    let w = 2.0 * PI * freq_hz / rate;
    let mut out = vec![];
    let mut start = 0usize;
    let mut seg = vec![0.0; window];
    while start + window <= x.len() {
        for i in 0..window {
            seg[i] = x[start + i] * win[i];
        }
        // global phase reference (e^{-j w n} with n the absolute sample), so the frame-to-frame phase advance is (w1 - w) hop
        let c = dtft(&seg, rate, freq_hz);
        let rot = Cx::cis(-w * start as f64);
        out.push(((start + window / 2) as f64 / rate, (c * rot).scale(norm)));
        start += hop;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: f64, f: f64, a: f64, secs: f64) -> Vec<f64> {
        (0..(rate * secs) as usize).map(|i| a * libm::sin(2.0 * PI * f * i as f64 / rate + 0.3)).collect()
    }

    #[test]
    fn peak_frequency_is_precise_and_amplitude_correct() {
        let x = sine(48_000.0, 123.456, 0.5, 2.0);
        let (f, a) = refine_peak(&x, 48_000.0, 120.0, 8.0).unwrap();
        assert!((f - 123.456).abs() < 1e-3, "{f}");
        assert!((a - 0.5).abs() < 2e-3, "{a}");
        assert!(refine_peak(&x, 48_000.0, 300.0, 4.0).is_none() || peak_magnitude(&x, 48_000.0, 300.0, 4.0) < 1e-2);
    }

    #[test]
    fn stft_peaks_find_two_sines_with_parabolic_precision() {
        let rate = 44_100.0;
        let a = sine(rate, 440.3, 0.4, 0.5);
        let b = sine(rate, 1234.5, 0.1, 0.5);
        let x: Vec<f64> = a.iter().zip(&b).map(|(p, q)| p + q).collect();
        let peaks = stft_peaks(&x[..8192], rate, 4, 25.0);
        assert_eq!(peaks.len(), 2, "{peaks:?}");
        assert!((peaks[0].freq - 440.3).abs() < 0.5 && (peaks[1].freq - 1234.5).abs() < 0.5);
        assert!((peaks[0].amp - 0.4).abs() < 0.02 && (peaks[1].amp - 0.1).abs() < 0.01);
    }

    #[test]
    fn tracking_follows_a_glide() {
        let rate = 22_050.0;
        let n = (rate * 2.0) as usize;
        // glide 400 -> 450 Hz
        let mut ph = 0.0;
        let x: Vec<f64> = (0..n)
            .map(|i| {
                let f = 400.0 + 50.0 * i as f64 / n as f64;
                ph += 2.0 * PI * f / rate;
                libm::sin(ph)
            })
            .collect();
        let tracks = track_partials(&x, rate, 2048, 512, 4, 30.0, 60.0, 10);
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        let (t0, f0, _) = t.points[0];
        let (t1, f1, _) = *t.points.last().unwrap();
        assert!((f0 - (400.0 + 25.0 * t0)).abs() < 2.0 && (f1 - (400.0 + 25.0 * t1)).abs() < 2.0);
    }

    #[test]
    fn sliding_envelope_decays_exponentially_and_gives_frequency() {
        let rate = 16_000.0;
        let s = 3.0; // 1/s amplitude
        let x: Vec<f64> = (0..(rate * 3.0) as usize)
            .map(|i| {
                let t = i as f64 / rate;
                libm::exp(-s * t) * libm::cos(2.0 * PI * 200.7 * t)
            })
            .collect();
        let env = sliding_envelope(&x, rate, 200.0, 3200, 400);
        for w in env.windows(2) {
            let ratio = w[1].1.abs() / w[0].1.abs();
            assert!((libm::log(ratio) / (w[1].0 - w[0].0) + s).abs() < 5e-3);
        }
        // frequency from the phase advance
        let dphi = (env[1].1.arg() - env[0].1.arg()).rem_euclid(2.0 * PI);
        let df = dphi / (2.0 * PI * 400.0 / rate);
        assert!((df - 0.7).abs() < 0.05, "{df}");
    }
}
