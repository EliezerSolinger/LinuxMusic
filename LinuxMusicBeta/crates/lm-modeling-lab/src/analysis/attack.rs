//! The attack of a note: one estimator for recordings and for renders (baixo-lm P1).
//!
//! The envelope is the magnitude of the analytic signal (Hilbert transform by FFT) of the note's first second,
//! smoothed by a [`SMOOTH_S`] moving mean. It is used instead of a short RMS window for two reasons:
//!
//! * an RMS window of `w` seconds turns a step into a ramp of its own, so the 10 to 90 % time of an instant
//!   attack reads `0.8 w` (4 ms for 5 ms): the estimator's own floor. The analytic magnitude has no window; the
//!   only smoothing is the 1 ms mean (floor 0.8 ms, see [`Attack::floor_ms`]) which removes the ripple of the upper
//!   partials;
//! * a bass fundamental of 41 Hz has a period of 24 ms: an RMS window shorter than that follows the waveform and not
//!   the level, and one longer than that is floored at ms. The analytic magnitude of a (near) sinusoid is flat.
//!
//! What stays is physical: a narrow-band note cannot rise faster than about a quarter of its period.
//!
//! The levels are found from the **peak backwards**, so a noise floor or a click before the note cannot move the
//! onset: `t10` is the last time before the peak where the envelope was under 10 % of the peak, `t90` the first
//! time after `t10` that it reaches 90 %, and the onset the last time under 2 %. Time to peak is peak minus `t10`.

use std::f64::consts::PI;

/// Length of the moving mean that smooths the envelope, seconds (the floor of the estimator is 0.8 of it).
pub const SMOOTH_S: f64 = 0.001;
/// The peak is searched in this much of the note, seconds.
pub const PEAK_WITHIN_S: f64 = 0.6;
/// Longest part of the signal analysed, seconds.
const ANALYSED_S: f64 = 1.0;

/// The attack of one note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attack {
    /// Last sample before the peak where the envelope is under 2 % of the peak.
    pub onset: usize,
    /// 10 to 90 % rise time of the envelope, milliseconds.
    pub rise_ms: f64,
    /// From the 10 % point to the envelope peak, milliseconds.
    pub to_peak_ms: f64,
    /// The estimator's own floor, milliseconds: a rise under about twice this is "at the floor".
    pub floor_ms: f64,
}

/// In-place radix-2 FFT (`inverse` scales by `1/n`).
fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * PI / len as f64 * if inverse { 1.0 } else { -1.0 };
        let (wi, wr) = ang.sin_cos();
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                (cr, ci) = (cr * wr - ci * wi, ci * wr + cr * wi);
            }
        }
        len <<= 1;
    }
    if inverse {
        let s = 1.0 / n as f64;
        re.iter_mut().for_each(|v| *v *= s);
        im.iter_mut().for_each(|v| *v *= s);
    }
}

/// The smoothed analytic-signal envelope of the first second of `x` (length of the analysed part).
pub fn envelope(x: &[f32], rate: f64) -> Vec<f64> {
    let used = x.len().min((ANALYSED_S * rate) as usize);
    if used < 16 {
        return Vec::new();
    }
    // a margin of zeros at the end keeps the circular Hilbert transform from wrapping the note's end onto its start
    let n = (used + used / 8).next_power_of_two();
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    for (d, s) in re.iter_mut().zip(&x[..used]) {
        *d = f64::from(*s);
    }
    fft(&mut re, &mut im, false);
    // analytic signal: double the positive frequencies, drop the negative ones
    for k in 1..n / 2 {
        re[k] *= 2.0;
        im[k] *= 2.0;
    }
    for k in n / 2 + 1..n {
        re[k] = 0.0;
        im[k] = 0.0;
    }
    fft(&mut re, &mut im, true);
    let mag: Vec<f64> = (0..used).map(|i| re[i].hypot(im[i])).collect();
    let w = ((SMOOTH_S * rate) as usize).max(1);
    let mut cum = vec![0.0f64; used + 1];
    for (i, v) in mag.iter().enumerate() {
        cum[i + 1] = cum[i] + v;
    }
    (0..used)
        .map(|i| {
            let (a, b) = (i.saturating_sub(w / 2), (i + w - w / 2).min(used));
            (cum[b] - cum[a]) / (b - a) as f64
        })
        .collect()
}

/// The attack of the note in `x` (sample rate `rate`), `None` when it is silent or too short.
pub fn attack(x: &[f32], rate: f64) -> Option<Attack> {
    let env = envelope(x, rate);
    let head = env.len().min((PEAK_WITHIN_S * rate) as usize);
    if head < 8 {
        return None;
    }
    let (pk_at, &pk) = env[..head].iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if pk <= 1e-9 {
        return None;
    }
    let last_below = |frac: f64| env[..pk_at].iter().rposition(|&e| e < frac * pk);
    let onset = last_below(0.02).map_or(0, |i| i + 1);
    let t10 = last_below(0.1).map_or(0, |i| i + 1);
    let t90 = (t10..=pk_at).find(|&i| env[i] >= 0.9 * pk)?;
    let ms = |n: usize| n as f64 / rate * 1000.0;
    Some(Attack { onset, rise_ms: ms(t90 - t10), to_peak_ms: ms(pk_at - t10), floor_ms: 0.8 * SMOOTH_S * 1000.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sinusoid at `hz` with the envelope `env(t)`, after `lead` seconds of silence.
    fn note(hz: f64, rate: f64, lead: f64, len: f64, env: impl Fn(f64) -> f64) -> Vec<f32> {
        (0..((lead + len) * rate) as usize)
            .map(|i| {
                let t = i as f64 / rate - lead;
                if t < 0.0 { 0.0 } else { (env(t) * (2.0 * PI * hz * t).sin()) as f32 }
            })
            .collect()
    }

    #[test]
    fn a_linear_ramp_reads_its_ten_to_ninety_time_at_bass_and_treble_pitches() {
        // a ramp 0 -> 1 over T has a 10-90 % time of 0.8 T; a slow decay after it
        for &(hz, t) in &[(41.2f64, 0.025f64), (55.0, 0.040), (98.0, 0.020), (196.0, 0.010)] {
            let x = note(hz, 48_000.0, 0.1, 1.0, |s| if s < t { s / t } else { (-(s - t) * 2.0).exp() });
            let a = attack(&x, 48_000.0).expect("attack");
            let want = 0.8 * t * 1000.0;
            // a narrow-band note cannot be read to better than a fraction of its period
            let tol = 1.5 + 250.0 / hz * 0.25;
            assert!((a.rise_ms - want).abs() < tol, "{hz} Hz: {} vs {want} (tol {tol})", a.rise_ms);
        }
    }

    #[test]
    fn an_instant_attack_reads_at_the_floor_not_at_a_window() {
        // an instant start of a 1 kHz tone (a band wide enough): well under the 4 ms of a 5 ms RMS window
        let x = note(1000.0, 48_000.0, 0.1, 1.0, |s| (-s * 3.0).exp());
        let a = attack(&x, 48_000.0).expect("attack");
        assert!(a.rise_ms < 1.6, "{}", a.rise_ms);
        assert!((a.floor_ms - 0.8).abs() < 1e-9);
    }

    #[test]
    fn noise_and_a_click_before_the_note_do_not_move_it() {
        let rate = 44_100.0;
        let mut x = note(110.0, rate, 0.2, 1.0, |s| if s < 0.02 { s / 0.02 } else { (-(s - 0.02) * 2.0).exp() });
        // a noise floor at -50 dB and a small click 80 ms before the note
        let mut seed = 12345u32;
        for v in &mut x {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v += (f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5) as f32 * 0.006;
        }
        x[(0.12 * rate) as usize] += 0.04;
        let a = attack(&x, rate).expect("attack");
        let clean = attack(&note(110.0, rate, 0.2, 1.0, |s| if s < 0.02 { s / 0.02 } else { (-(s - 0.02) * 2.0).exp() }), rate)
            .expect("clean");
        assert!((a.rise_ms - clean.rise_ms).abs() < 2.0, "{} vs {}", a.rise_ms, clean.rise_ms);
        assert!((a.onset as f64 / rate - 0.2).abs() < 0.02, "{}", a.onset as f64 / rate);
    }

    #[test]
    fn silence_has_no_attack() {
        assert!(attack(&vec![0.0f32; 48_000], 48_000.0).is_none());
        assert!(attack(&[0.0; 4], 48_000.0).is_none());
    }
}
