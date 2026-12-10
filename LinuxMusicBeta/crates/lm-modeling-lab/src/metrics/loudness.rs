//! Loudness (6.4): ITU-R BS.1770-4 K-weighting (a high-shelf and a high-pass biquad, designed at the given rate) and
//! the EBU R128 gated integrated loudness, in f64. For signals shorter than one 400 ms block the ungated whole-signal
//! loudness is used. `lm_dsp::loudness::Loudness` (the runtime meter, f32) is cross-checked in the tests.

use core::f64::consts::PI;

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 3],
}

fn k_weighting(rate: f64) -> [Biquad; 2] {
    // stage 1: high shelf (+4 dB above ~1.7 kHz)
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = libm::tan(PI * f0 / rate);
    let vh = libm::pow(10.0, g / 20.0);
    let vb = libm::pow(vh, 0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };
    // stage 2: RLB high-pass (~38 Hz)
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = libm::tan(PI * f0 / rate);
    let a0 = 1.0 + k / q + k * k;
    let hp = Biquad { b: [1.0, -2.0, 1.0], a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] };
    [shelf, hp]
}

/// K-weights a mono signal.
pub fn k_weight(x: &[f64], rate: f64) -> Vec<f64> {
    let mut y = x.to_vec();
    for bq in k_weighting(rate) {
        let (mut z1, mut z2) = (0.0, 0.0);
        for v in y.iter_mut() {
            let i = *v;
            let o = bq.b[0] * i + z1;
            z1 = bq.b[1] * i - bq.a[1] * o + z2;
            z2 = bq.b[2] * i - bq.a[2] * o;
            *v = o;
        }
    }
    y
}

fn lufs(ms: f64) -> f64 {
    -0.691 + 10.0 * libm::log10(ms.max(1e-30))
}

/// Ungated loudness of the whole signal in LUFS (mono: one channel with weight 1).
pub fn lufs_ungated(x: &[f64], rate: f64) -> f64 {
    let y = k_weight(x, rate);
    lufs(y.iter().map(|v| v * v).sum::<f64>() / y.len().max(1) as f64)
}

/// EBU R128 / BS.1770 gated integrated loudness of a mono signal in LUFS: 400 ms blocks every 100 ms, absolute gate
/// -70 LUFS, relative gate 10 LU under the mean of the blocks above the absolute gate. Falls back on the ungated value
/// if the signal is shorter than one block; `-inf` if every block is gated out.
pub fn lufs_integrated(x: &[f64], rate: f64) -> f64 {
    let block = (0.4 * rate) as usize;
    let step = (0.1 * rate) as usize;
    if x.len() < block {
        return lufs_ungated(x, rate);
    }
    let y = k_weight(x, rate);
    let mut ms = vec![];
    let mut s = 0;
    while s + block <= y.len() {
        ms.push(y[s..s + block].iter().map(|v| v * v).sum::<f64>() / block as f64);
        s += step;
    }
    let above: Vec<f64> = ms.iter().cloned().filter(|&m| lufs(m) > -70.0).collect();
    if above.is_empty() {
        return f64::NEG_INFINITY;
    }
    let rel = lufs(above.iter().sum::<f64>() / above.len() as f64) - 10.0;
    let gated: Vec<f64> = above.into_iter().filter(|&m| lufs(m) > rel).collect();
    if gated.is_empty() { f64::NEG_INFINITY } else { lufs(gated.iter().sum::<f64>() / gated.len() as f64) }
}

/// The highest short-term (3 s window, every 100 ms) loudness in LUFS; the whole signal if shorter than 3 s.
pub fn lufs_short_term_max(x: &[f64], rate: f64) -> f64 {
    let win = (3.0 * rate) as usize;
    if x.len() <= win {
        return lufs_ungated(x, rate);
    }
    let y = k_weight(x, rate);
    let step = (0.1 * rate) as usize;
    let mut best = f64::NEG_INFINITY;
    let mut s = 0;
    while s + win <= y.len() {
        best = best.max(lufs(y[s..s + win].iter().map(|v| v * v).sum::<f64>() / win as f64));
        s += step;
    }
    best
}

/// Loudness difference in LU (`a - b`) of two notes (integrated, falling back on ungated for short notes).
pub fn loudness_difference_lu(a: &[f64], b: &[f64], rate: f64) -> f64 {
    lufs_integrated(a, rate) - lufs_integrated(b, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: f64, f: f64, a: f64, secs: f64) -> Vec<f64> {
        (0..(rate * secs) as usize).map(|i| a * libm::sin(2.0 * PI * f * i as f64 / rate)).collect()
    }

    #[test]
    fn a_997_hz_sine_reads_the_standard_level() {
        // BS.1770: the K-weighting gain at 997 Hz is +0.691 dB, which the -0.691 offset cancels: a mono sine of
        // amplitude A reads 10 log10(A^2 / 2) (a stereo pair of them +3.01, so -23 dBFS peak reads -23 LUFS)
        for rate in [48_000.0, 44_100.0, 96_000.0] {
            let x = sine(rate, 997.0, 0.1, 5.0);
            let expect = 10.0 * libm::log10(0.1 * 0.1 / 2.0);
            let got = lufs_integrated(&x, rate);
            assert!((got - expect).abs() < 0.1, "rate {rate}: {got} vs {expect}");
        }
    }

    #[test]
    fn weighting_curve_matches_the_standard() {
        // the K-weighting curve: ~ -0.7 dB at 100 Hz... measured as the level ratio against 997 Hz
        let rate = 48_000.0;
        let level = |f: f64| lufs_ungated(&sine(rate, f, 0.1, 2.0), rate);
        let r = level(997.0);
        assert!((level(10_000.0) - r - 4.0).abs() < 0.7, "shelf {}", level(10_000.0) - r); // about +4 dB at HF
        assert!(level(20.0) - r < -4.0, "high pass"); // attenuated at 20 Hz
        let d100 = level(100.0) - r;
        assert!(d100 < -1.4 && d100 > -2.2, "100 Hz {d100}");
    }

    #[test]
    fn gain_changes_scale_in_lu_and_the_gate_ignores_silence() {
        let rate = 48_000.0;
        let a = sine(rate, 440.0, 0.2, 4.0);
        let b: Vec<f64> = a.iter().map(|v| v * 0.5).collect();
        assert!((loudness_difference_lu(&a, &b, rate) - 6.0206).abs() < 0.01);
        // adding 4 s of digital silence does not change the gated value
        let mut c = a.clone();
        c.extend(vec![0.0; (4.0 * rate) as usize]);
        assert!((lufs_integrated(&c, rate) - lufs_integrated(&a, rate)).abs() < 0.3); // the 3 half-silent blocks at the edge stay in the gate
        assert!(lufs_integrated(&vec![0.0; 96_000], rate) == f64::NEG_INFINITY);
        // short notes fall back on the ungated measure
        let short = sine(rate, 440.0, 0.2, 0.2);
        assert!(lufs_integrated(&short, rate).is_finite());
        assert!(lufs_short_term_max(&a, rate) > lufs_integrated(&a, rate) - 0.2);
    }

    #[test]
    fn agrees_with_the_runtime_meter() {
        let rate = 48_000.0;
        let x = sine(rate, 997.0, 0.1, 6.0);
        let f: Vec<f32> = x.iter().map(|&v| v as f32).collect();
        let mut m = lm_dsp::loudness::Loudness::new(48_000);
        m.process(&f, &f); // two identical channels: +3.01 LU
        let runtime = m.integrated();
        let lab = lufs_integrated(&x, rate) + 3.0103;
        assert!((runtime - lab).abs() < 0.1, "runtime {runtime} lab {lab}");
    }
}
