//! The loop-loss fit gives the T60 the curve asks for, and gives it smoothly: the same per-partial T60 at every sample
//! rate, and no jump from one key to the next where a partial enters or leaves the fit (`design_loop_kind` weights the
//! partials the interpolators already over-damp with a smooth fade, not a cut).

use lm_modeling::SampleRate;
use lm_modeling::control::key_hz;
use lm_modeling::resonate::{StringParams, T60Curve, TuningGrid, Waveguide};
use lm_modeling::stage::{Resonator, Stage};

const RATES: [f64; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];
/// The partials measured: the first ten, then every few up to the 20th, and the ones that sit below 5 kHz on the
/// keys of the tests (a partial above 0.4 of the sample rate, or above 5 kHz, is not measured).
const PARTIALS: [usize; 15] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20];
const B: f64 = 1.2e-4;
/// The pluck's fraction of the string (the default `excite_pos` of the test string): a partial `k` is excited as
/// `|sin(k pi beta)|`, so those with a node at the pluck (`k` a multiple of 5 at 0.2) are not in the sound to be measured.
fn pluck_beta() -> f64 {
    f64::from(StringParams::default().excite_pos)
}
/// The partials the pluck leaves out, by the analytic comb: `|sin(k pi beta)|` under this bound.
const NULL_BOUND: f64 = 0.15;
fn is_null(k: usize) -> bool {
    (std::f64::consts::PI * k as f64 * pluck_beta()).sin().abs() < NULL_BOUND
}
/// Partials a key must have measured at every rate, at least: 8 up to key 67, 4 above (the highest keys, 780 Hz, have
/// six partials under 5 kHz and the pluck leaves one of them out).
fn min_measured(key: u8) -> usize {
    if key <= 67 { 8 } else { 4 }
}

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

/// Amplitude envelope (dB) of the partial at `hz`: complex demodulation, a Hann window, a point per 10 ms. The window is
/// eight periods of the fundamental long (at least 60 ms): the main lobe of a Hann window is `+-2/T` wide and its first
/// sidelobes are 31 dB down, so with `T = 8 / f1` the neighbouring partials, `f1` away, sit beyond the main lobe by
/// four bins and in the sidelobes' tail, which is what lets a partial 20-30 dB under its neighbour be measured.
fn envelope_db(x: &[f32], fs: f64, hz: f64, f1_hz: f64) -> Vec<f64> {
    let w = std::f64::consts::TAU * hz / fs;
    let t = (8.0 / f1_hz).clamp(0.06, 0.25);
    let (win, hop) = ((t * fs) as usize, (0.01 * fs) as usize);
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
fn t60_of(x: &[f32], fs: f64, hz: f64, f1_hz: f64) -> f64 {
    let e = envelope_db(x, fs, hz, f1_hz);
    let (pk, at) = e.iter().enumerate().fold((f64::MIN, 0), |a, (i, &v)| if v > a.0 { (v, i) } else { a });
    let pts: Vec<(f64, f64)> = e
        .iter()
        .enumerate()
        .skip(at)
        .filter(|&(_, &v)| v < pk - 5.0 && v > pk - 35.0)
        .map(|(i, &v)| (i as f64 * 0.01, v))
        .collect();
    assert!(pts.len() > 5, "partial {hz} Hz: no decay to measure");
    let n = pts.len() as f64;
    let (sx, sy): (f64, f64) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
    let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
    -60.0 / ((n * sxy - sx * sy) / (n * sxx - sx * sx))
}

/// The partials a key must have measured at a rate, by the analytic rule alone, and the count actually measured.
fn assert_measured(keys: &[u8], t: &[Vec<Vec<Option<f64>>>]) {
    for (j, &key) in keys.iter().enumerate() {
        for (r, &fs) in RATES.iter().enumerate() {
            let expected: Vec<usize> = PARTIALS
                .iter()
                .cloned()
                .filter(|&k| {
                    let hz = partial_hz(f64::from(key_hz(key)), k as f64);
                    hz < 0.4 * fs && hz < 5000.0 && !is_null(k)
                })
                .collect();
            let measured: Vec<usize> =
                PARTIALS.iter().cloned().zip(&t[j][r]).filter(|(_, v)| v.is_some()).map(|(k, _)| k).collect();
            assert_eq!(measured, expected, "key {key} at {fs}: the partials measured are not the predicted ones");
            assert!(
                measured.len() >= min_measured(key),
                "key {key} at {fs}: only {} partials measured",
                measured.len()
            );
        }
    }
}

/// `[key][rate][partial]` measured T60 over the keys, `None` where the partial is above 0.4 of the sample rate or 5 kHz.
fn table(keys: &[u8]) -> Vec<Vec<Vec<Option<f64>>>> {
    keys.iter()
        .map(|&key| {
            RATES
                .iter()
                .map(|&fs| {
                    let x = render(key, fs, 2.6);
                    PARTIALS
                        .iter()
                        .map(|&k| {
                            let hz = partial_hz(f64::from(key_hz(key)), k as f64);
                            if hz < 0.4 * fs && hz < 5000.0 && !is_null(k) {
                                Some(t60_of(&x, fs, hz, f64::from(key_hz(key))))
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// Tolerances, set by the targets of the loss fit: the fundamental's T60 within 5 % of the curve, every partial up to
/// 5 kHz within 10 %, the T60 of a partial the same at every rate within 3 %, and no step of the T60 ratio from one
/// key to the next beyond 10 % (the curve itself is smooth, so a step is the fit's).
const FUND_DISTANCE: f64 = 0.05;
const PARTIAL_DISTANCE: f64 = 0.10;
const RATE_SPREAD: f64 = 0.03;
const KEY_STEP: f64 = 0.10;

#[test]
fn the_t60_of_the_partials_is_the_same_at_every_rate_and_has_no_step_between_keys() {
    let keys: Vec<u8> = (28..=67).collect();
    let t = table(&keys);
    assert_measured(&keys, &t);
    let want = |key: u8, k: usize| curve().at(partial_hz(f64::from(key_hz(key)), k as f64));
    let (mut spread, mut step, mut dist) = (0.0f64, 0.0f64, 0.0f64);
    for (j, &key) in keys.iter().enumerate() {
        for (i, &k) in PARTIALS.iter().enumerate() {
            let v: Vec<f64> = (0..RATES.len()).filter_map(|r| t[j][r][i]).collect();
            if v.len() > 1 {
                let s = v.iter().cloned().fold(0.0, f64::max) / v.iter().cloned().fold(f64::MAX, f64::min) - 1.0;
                assert!(s < RATE_SPREAD, "key {key} partial {k}: T60 over the rates {v:.2?} spreads {s:.3}");
                spread = spread.max(s);
            }
            let bound = if k == 1 { FUND_DISTANCE } else { PARTIAL_DISTANCE };
            for r in 0..RATES.len() {
                let Some(g) = t[j][r][i] else { continue };
                let d = (g / want(key, k) - 1.0).abs();
                assert!(
                    d < bound,
                    "key {key} partial {k} at {}: T60 {g:.2} against the curve's {:.2}",
                    RATES[r],
                    want(key, k)
                );
                dist = dist.max(d);
                if let Some(h) = t.get(j + 1).and_then(|row| row[r][i]) {
                    // the change of (T60 / curve) from this key to the next
                    let s = (h / want(key + 1, k)) / (g / want(key, k)) - 1.0;
                    assert!(
                        s.abs() < KEY_STEP,
                        "keys {key}..{} partial {k} at {}: the T60 ratio steps by {s:.3}",
                        key + 1,
                        RATES[r]
                    );
                    step = step.max(s.abs());
                }
            }
        }
    }
    println!(
        "T60 over keys 28..67, partials {PARTIALS:?} up to 5 kHz, rates 44.1..192 k: rate spread {spread:.3}, key step {step:.3}, curve distance {dist:.3}"
    );
}

/// The high keys (the top frets of a short scale, up to 1.6 kHz): the fundamental and the partials up to 5 kHz hold
/// the same targets there.
#[test]
fn the_t60_of_the_high_keys_follows_the_curve() {
    let keys: Vec<u8> = (60..=79).collect();
    let t = table(&keys);
    assert_measured(&keys, &t);
    let (mut spread, mut dist) = (0.0f64, 0.0f64);
    for (j, &key) in keys.iter().enumerate() {
        for (i, &k) in PARTIALS.iter().enumerate() {
            let want = curve().at(partial_hz(f64::from(key_hz(key)), k as f64));
            let v: Vec<f64> = (0..RATES.len()).filter_map(|r| t[j][r][i]).collect();
            if v.len() > 1 {
                let s = v.iter().cloned().fold(0.0, f64::max) / v.iter().cloned().fold(f64::MAX, f64::min) - 1.0;
                assert!(s < RATE_SPREAD, "high key {key} partial {k}: T60 over the rates {v:.2?} spreads {s:.3}");
                spread = spread.max(s);
            }
            let bound = if k == 1 { FUND_DISTANCE } else { PARTIAL_DISTANCE };
            for &g in v.iter() {
                let d = (g / want - 1.0).abs();
                assert!(d < bound, "high key {key} partial {k}: T60 {g:.2} against the curve's {want:.2}");
                dist = dist.max(d);
            }
        }
    }
    println!("T60 over high keys 60..79: rate spread {spread:.3}, curve distance {dist:.3}");
}
