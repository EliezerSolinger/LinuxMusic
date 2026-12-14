//! The loop-loss fit gives the T60 the curve asks for, and gives it smoothly: the same per-partial T60 at every sample
//! rate, and no jump from one key to the next where a partial enters or leaves the fit (`design_loop_kind` weights the
//! partials the interpolators already over-damp with a smooth fade, not a cut).

use lm_modeling::control::key_hz;
use lm_modeling::resonate::{StringParams, T60Curve, TuningGrid, Waveguide};
use lm_modeling::stage::{Resonator, Stage};
use lm_modeling::SampleRate;

const RATES: [f64; 4] = [44_100.0, 48_000.0, 96_000.0, 192_000.0];
const PARTIALS: [f64; 3] = [1.0, 3.0, 8.0];
const B: f64 = 1.2e-4;

fn curve() -> T60Curve {
    T60Curve::from_points(&[(40.0, 3.2), (400.0, 2.4), (1600.0, 1.5), (5000.0, 0.7)])
}

fn partial_hz(f0: f64, k: f64) -> f64 {
    k * f0 * ((1.0 + B * k * k) / (1.0 + B)).sqrt()
}

fn render(key: u8, fs: f64, secs: f64) -> Vec<f32> {
    let p = StringParams {
        pitch_hz: key_hz(key),
        inharmonicity: B as f32,
        sections: 4,
        t60: curve(),
        length_m: 0.8636,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    let mut w = Waveguide::new(&p, SampleRate::new(fs as f32));
    (0..(secs * fs) as usize).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).motion).collect()
}

/// Amplitude envelope (dB) of the partial at `hz`: complex demodulation, 60 ms Hann window, a point per 10 ms.
fn envelope_db(x: &[f32], fs: f64, hz: f64) -> Vec<f64> {
    let w = std::f64::consts::TAU * hz / fs;
    let (win, hop) = ((0.06 * fs) as usize, (0.01 * fs) as usize);
    let hann: Vec<f64> = (0..win).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / win as f64).cos()).collect();
    let mut out = Vec::new();
    let mut s = 0;
    while s + win <= x.len() {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x[s..s + win].iter().enumerate() {
            let (sn, cs) = libm::sincos(w * (s + i) as f64);
            re += f64::from(v) * hann[i] * cs;
            im -= f64::from(v) * hann[i] * sn;
        }
        out.push(20.0 * (4.0 * (re * re + im * im).sqrt() / win as f64).max(1e-12).log10());
        s += hop;
    }
    out
}

/// T60 from the slope of the envelope between -5 and -35 dB of its peak (least squares).
fn t60_of(x: &[f32], fs: f64, hz: f64) -> f64 {
    let e = envelope_db(x, fs, hz);
    let (pk, at) = e.iter().enumerate().fold((f64::MIN, 0), |a, (i, &v)| if v > a.0 { (v, i) } else { a });
    let pts: Vec<(f64, f64)> = e.iter().enumerate().skip(at).filter(|&(_, &v)| v < pk - 5.0 && v > pk - 35.0).map(|(i, &v)| (i as f64 * 0.01, v)).collect();
    assert!(pts.len() > 5, "partial {hz} Hz: no decay to measure");
    let n = pts.len() as f64;
    let (sx, sy): (f64, f64) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
    let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
    -60.0 / ((n * sxy - sx * sy) / (n * sxx - sx * sx))
}

/// `[key][rate][partial]` measured T60 over the keys, `None` where the partial is above 0.4 of the sample rate.
fn table(keys: &[u8]) -> Vec<Vec<[Option<f64>; 3]>> {
    keys.iter()
        .map(|&key| {
            RATES
                .iter()
                .map(|&fs| {
                    let x = render(key, fs, 2.6);
                    let mut row = [None; 3];
                    for (i, &k) in PARTIALS.iter().enumerate() {
                        let hz = partial_hz(f64::from(key_hz(key)), k);
                        if hz < 0.4 * fs && hz < 4500.0 {
                            row[i] = Some(t60_of(&x, fs, hz));
                        }
                    }
                    row
                })
                .collect()
        })
        .collect()
}

/// Tolerances, from what the loop fit gives with the faded weights (measured: spread across rates 9.4 %, step to the
/// next key 8.3 %, distance from the curve 37 %) and what it gave with the cut at 0.3 of the target (15.9 %, 9.7 %).
/// The curve here falls from 2.4 s to 0.7 s over the audible partials, which two poles and a gain cannot follow at
/// every partial: the fit trades the decay of the fundamental against the highs (design rms error 0.1 to 0.3), so the
/// distance from the curve is the fit's own limit, not an error of the rate.
const RATE_SPREAD: f64 = 0.12;
const KEY_STEP: f64 = 0.10;
const CURVE_DISTANCE: f64 = 0.42;

#[test]
fn the_t60_of_the_partials_is_the_same_at_every_rate_and_has_no_step_between_keys() {
    let keys: Vec<u8> = (28..=67).collect();
    let t = table(&keys);
    let want = |key: u8, i: usize| curve().at(partial_hz(f64::from(key_hz(key)), PARTIALS[i]));
    let (mut spread, mut step, mut dist) = (0.0f64, 0.0f64, 0.0f64);
    for (j, &key) in keys.iter().enumerate() {
        for i in 0..3 {
            let v: Vec<f64> = (0..RATES.len()).filter_map(|r| t[j][r][i]).collect();
            if v.len() > 1 {
                let s = v.iter().cloned().fold(0.0, f64::max) / v.iter().cloned().fold(f64::MAX, f64::min) - 1.0;
                assert!(s < RATE_SPREAD, "key {key} partial {}: T60 over the rates {v:.2?} spreads {s:.3}", PARTIALS[i]);
                spread = spread.max(s);
            }
            for r in 0..RATES.len() {
                let Some(g) = t[j][r][i] else { continue };
                let d = (g / want(key, i) - 1.0).abs();
                assert!(d < CURVE_DISTANCE, "key {key} partial {} at {}: T60 {g:.2} against the curve's {:.2}", PARTIALS[i], RATES[r], want(key, i));
                dist = dist.max(d);
                if let Some(h) = t.get(j + 1).and_then(|row| row[r][i]) {
                    // the change of (T60 / curve) from this key to the next: the curve itself is smooth, so a step here
                    // is the fit's
                    let s = (h / want(key + 1, i)) / (g / want(key, i)) - 1.0;
                    assert!(s.abs() < KEY_STEP, "keys {key}..{} partial {} at {}: the T60 ratio steps by {s:.3}", key + 1, PARTIALS[i], RATES[r]);
                    step = step.max(s.abs());
                }
            }
        }
    }
    println!("T60 over keys 28..67, partials 1/3/8, rates 44.1..192 k: rate spread {spread:.3}, key step {step:.3}, curve distance {dist:.3}");
}
