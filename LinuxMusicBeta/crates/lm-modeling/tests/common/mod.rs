//! Measurement helpers for the resonator tests: partial tracking by complex demodulation.
#![allow(dead_code)]

use core::f64::consts::PI;

/// Tracks one partial: demodulate at `f_guess`, smooth with two boxcars of `win` samples (triangular), return
/// the envelope and the unwrapped phase (rad) per sample.
pub struct Track {
    pub env: Vec<f64>,
    pub phase: Vec<f64>,
}

pub fn track(x: &[f32], fs: f64, f_guess: f64, win: usize) -> Track {
    track_stages(x, fs, f_guess, win, 2)
}

/// As [`track`] with `stages` cascaded boxcars: the far sidelobes of the low-pass fall `6 * stages` dB per octave, so
/// a partial 80 dB under its neighbours can be followed down a 40 dB decay.
pub fn track_stages(x: &[f32], fs: f64, f_guess: f64, win: usize, stages: usize) -> Track {
    let n = x.len();
    let w = 2.0 * PI * f_guess / fs;
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    for i in 0..n {
        let (s, c) = libm::sincos(w * i as f64);
        re[i] = f64::from(x[i]) * c;
        im[i] = -f64::from(x[i]) * s;
    }
    let boxcar = |v: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0; n];
        let mut acc = 0.0;
        for i in 0..n {
            acc += v[i];
            if i >= win {
                acc -= v[i - win];
            }
            // centred: output i - win/2
            let j = i as isize - (win / 2) as isize;
            if j >= 0 {
                out[j as usize] = acc / win as f64;
            }
        }
        out
    };
    let (mut re, mut im) = (re, im);
    for _ in 0..stages {
        re = boxcar(&re);
        im = boxcar(&im);
    }
    let mut env = vec![0.0; n];
    let mut phase = vec![0.0; n];
    let mut prev = 0.0f64;
    let mut off = 0.0f64;
    for i in 0..n {
        env[i] = 2.0 * libm::hypot(re[i], im[i]);
        let mut p = libm::atan2(im[i], re[i]);
        if i > 0 {
            let d = p + off - prev;
            if d > PI {
                off -= 2.0 * PI;
            } else if d < -PI {
                off += 2.0 * PI;
            }
        }
        p += off;
        prev = p;
        phase[i] = p;
    }
    Track { env, phase }
}

/// Frequency of the tracked partial in Hz from the phase slope over `[a, b)` (least squares).
pub fn freq_from_phase(t: &Track, fs: f64, f_guess: f64, a: usize, b: usize) -> f64 {
    let n = (b - a) as f64;
    let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    for i in a..b {
        let x = (i - a) as f64 / fs;
        let y = t.phase[i];
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
    }
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    f_guess + slope / (2.0 * PI)
}

/// Measure the frequency of the partial near `f_guess` (refined twice) in the segment `[a, b)`.
pub fn measure_freq(x: &[f32], fs: f64, f_guess: f64, win: usize, a: usize, b: usize) -> f64 {
    let t = track(x, fs, f_guess, win);
    let f = freq_from_phase(&t, fs, f_guess, a, b);
    let t = track(x, fs, f, win);
    freq_from_phase(&t, fs, f, a, b)
}

/// T60 of the partial near `f` from its envelope, from sample `a` on, down to `floor_db`.
pub fn measure_t60(x: &[f32], fs: f64, f: f64, win: usize, a: usize, floor_db: f64) -> Option<f64> {
    measure_t60_stages(x, fs, f, win, a, floor_db, 2)
}

/// As [`measure_t60`] with a low-pass of `stages` boxcars of `win` samples (4 for a weak partial between strong ones).
pub fn measure_t60_stages(
    x: &[f32],
    fs: f64,
    f: f64,
    win: usize,
    a: usize,
    floor_db: f64,
    stages: usize,
) -> Option<f64> {
    let t = track_stages(x, fs, f, win, stages);
    let mut end = x.len() - win;
    // stop at the noise floor of the smoothing (envelope below 1e-7 of the start)
    let start = t.env[a];
    for i in a..x.len() - win {
        if t.env[i] < start * 1e-4 {
            end = i;
            break;
        }
    }
    if end <= a + 8 {
        return None;
    }
    lm_modeling_lab::metrics::t60_from_envelope(&t.env[a..end], fs, floor_db)
}
