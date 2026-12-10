//! MFCC and its distance (6.4): 13 coefficients per frame (25 ms Hann frames every 10 ms, 26 triangular mel filters,
//! log, DCT-II), compared after dynamic time warping: the mean Euclidean frame distance along the best path.

use crate::analysis::fft::{fft_real_padded, hann, next_pow2};
use core::f64::consts::PI;

pub const N_MFCC: usize = 13;
const N_MEL: usize = 26;

fn hz_to_mel(f: f64) -> f64 {
    2595.0 * libm::log10(1.0 + f / 700.0)
}
fn mel_to_hz(m: f64) -> f64 {
    700.0 * (libm::pow(10.0, m / 2595.0) - 1.0)
}

/// MFCC trajectory of `x`: one `[f64; 13]` per frame. Coefficient 0 follows the frame loudness.
pub fn mfcc(x: &[f64], rate: f64) -> Vec<[f64; N_MFCC]> {
    let frame = ((rate * 0.025) as usize).max(16);
    let hop = ((rate * 0.010) as usize).max(1);
    let n_fft = next_pow2(frame);
    let win = hann(frame);
    let (lo, hi) = (hz_to_mel(20.0), hz_to_mel((rate / 2.0).min(16_000.0)));
    let pts: Vec<f64> = (0..N_MEL + 2).map(|i| mel_to_hz(lo + (hi - lo) * i as f64 / (N_MEL + 1) as f64)).collect();
    let bin = |f: f64| f / rate * n_fft as f64;
    let mut out = vec![];
    let mut start = 0;
    let mut buf = vec![0.0; frame];
    while start + frame <= x.len() {
        for i in 0..frame {
            buf[i] = x[start + i] * win[i];
        }
        let spec = fft_real_padded(&buf, n_fft);
        let pow: Vec<f64> = spec[..n_fft / 2 + 1].iter().map(|c| c.norm_sqr() / n_fft as f64).collect();
        let mut logmel = [0.0; N_MEL];
        for m in 0..N_MEL {
            let (a, b, c) = (bin(pts[m]), bin(pts[m + 1]), bin(pts[m + 2]));
            let mut e = 0.0;
            for k in (a.floor() as usize)..=(c.ceil() as usize).min(n_fft / 2) {
                let kf = k as f64;
                let w = if kf <= a || kf >= c {
                    0.0
                } else if kf <= b {
                    (kf - a) / (b - a)
                } else {
                    (c - kf) / (c - b)
                };
                e += w * pow[k];
            }
            logmel[m] = libm::log(e.max(1e-12));
        }
        let mut coef = [0.0; N_MFCC];
        for (k, c) in coef.iter_mut().enumerate() {
            let s: f64 =
                (0..N_MEL).map(|m| logmel[m] * libm::cos(PI * k as f64 * (m as f64 + 0.5) / N_MEL as f64)).sum();
            *c = s * libm::sqrt(if k == 0 { 1.0 / N_MEL as f64 } else { 2.0 / N_MEL as f64 });
        }
        out.push(coef);
        start += hop;
    }
    out
}

fn frame_dist(a: &[f64; N_MFCC], b: &[f64; N_MFCC]) -> f64 {
    libm::sqrt(a.iter().zip(b).map(|(p, q)| (p - q) * (p - q)).sum())
}

/// Dynamic-time-warping distance between two MFCC trajectories: accumulated Euclidean frame distance along the best
/// monotone path (steps (1,0), (0,1), (1,1)), divided by the path length. `None` if either is empty.
pub fn dtw_distance(a: &[[f64; N_MFCC]], b: &[[f64; N_MFCC]]) -> Option<f64> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let (n, m) = (a.len(), b.len());
    // cost and path length per cell (rolling rows)
    let mut prev = vec![(f64::INFINITY, 0usize); m];
    let mut cur = vec![(f64::INFINITY, 0usize); m];
    for i in 0..n {
        for j in 0..m {
            let d = frame_dist(&a[i], &b[j]);
            let best = if i == 0 && j == 0 {
                (0.0, 0)
            } else {
                let mut b = (f64::INFINITY, 0usize);
                if i > 0 && prev[j].0 < b.0 {
                    b = prev[j];
                }
                if j > 0 && cur[j - 1].0 < b.0 {
                    b = cur[j - 1];
                }
                if i > 0 && j > 0 && prev[j - 1].0 < b.0 {
                    b = prev[j - 1];
                }
                b
            };
            cur[j] = (best.0 + d, best.1 + 1);
        }
        core::mem::swap(&mut prev, &mut cur);
    }
    let (c, l) = prev[m - 1];
    Some(c / l as f64)
}

/// MFCC distance between two signals at the same rate.
pub fn mfcc_distance(a: &[f64], b: &[f64], rate: f64) -> Option<f64> {
    dtw_distance(&mfcc(a, rate), &mfcc(b, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, f: f64, secs: f64) -> Vec<f64> {
        (0..(rate * secs) as usize).map(|i| 0.3 * libm::sin(2.0 * PI * f * i as f64 / rate)).collect()
    }

    fn noise(n: usize, seed0: u64) -> Vec<f64> {
        let mut s = seed0;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.6
            })
            .collect()
    }

    #[test]
    fn frames_and_shape() {
        let m = mfcc(&tone(16_000.0, 440.0, 1.0), 16_000.0);
        assert!(m.len() > 90 && m.len() < 100, "{}", m.len());
        assert!(m.iter().all(|f| f.iter().all(|v| v.is_finite())));
    }

    #[test]
    fn identical_is_zero_symmetric_and_ordered() {
        let r = 16_000.0;
        let a = tone(r, 440.0, 1.0);
        let b = tone(r, 466.0, 1.0); // a semitone up
        let c = tone(r, 1760.0, 1.0); // two octaves up
        let n = noise(16_000, 5);
        assert_eq!(mfcc_distance(&a, &a, r).unwrap(), 0.0);
        let (ab, ba) = (mfcc_distance(&a, &b, r).unwrap(), mfcc_distance(&b, &a, r).unwrap());
        assert!((ab - ba).abs() < 1e-9);
        let ac = mfcc_distance(&a, &c, r).unwrap();
        let an = mfcc_distance(&a, &n, r).unwrap();
        assert!(ab > 0.0 && ab < ac && ac < an, "{ab} {ac} {an}");
    }

    #[test]
    fn dtw_absorbs_a_time_stretch() {
        let r = 16_000.0;
        // a tone that changes pitch half way, and the same stretched by 25 %
        let mk = |stretch: f64| -> Vec<f64> {
            let mut x = tone(r, 300.0, 0.5 * stretch);
            x.extend(tone(r, 900.0, 0.5 * stretch));
            x
        };
        let d_stretch = mfcc_distance(&mk(1.0), &mk(1.25), r).unwrap();
        let d_other = mfcc_distance(
            &mk(1.0),
            &{
                let mut x = tone(r, 900.0, 0.5);
                x.extend(tone(r, 300.0, 0.5));
                x
            },
            r,
        )
        .unwrap();
        assert!(d_stretch < 0.25 * d_other, "{d_stretch} vs {d_other}");
    }
}
