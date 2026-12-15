//! What the displays plot, computed from the state: the harmonics' magnitudes and the wave they add up to, an
//! envelope's points, an LFO's shape, a filter's response. They show the shape of what the controls set (the wave
//! is the sum of the harmonics at their phases; the filter's response is the analog prototype's), not the sound.

use std::f32::consts::TAU;

use super::doc::Doc;

/// An additive harmonic's signed magnitude from its stored value (0 to 127, 64 is silent, below it inverted) in the
/// oscillator's magnitude law (`OscilGen`): 0 is linear, 1 to 4 are 40, 60, 80 and 100 dB of range
pub fn magnitude(v: f64, law: i64) -> f32 {
    let hn = 1.0 - (v / 64.0 - 1.0).abs();
    let m = match law {
        1 => (hn * 0.01f64.ln()).exp(),
        2 => (hn * 0.001f64.ln()).exp(),
        3 => (hn * 0.0001f64.ln()).exp(),
        4 => (hn * 0.00001f64.ln()).exp(),
        _ => 1.0 - hn,
    };
    let m = if v == 64.0 { 0.0 } else { m };
    (if v < 64.0 { -m } else { m }) as f32
}

/// The bar of a SUB harmonic (0 to 127 straight)
pub fn sub_magnitude(v: f64, law: i64) -> f32 {
    let x = (v / 127.0).clamp(0.0, 1.0);
    match law {
        0 => x as f32,
        t => {
            let db = [40.0, 60.0, 80.0, 100.0][(t.clamp(1, 4) - 1) as usize];
            if v <= 0.0 { 0.0 } else { 10f64.powf(-(1.0 - x) * db / 20.0) as f32 }
        }
    }
}

/// The signed magnitudes of the 64 harmonics of an oscillator at `osc` (its path)
pub fn signed(d: &Doc, osc: &str, law: &str) -> Vec<f32> {
    let law = d.int(law);
    d.list(&format!("{osc}.harmonic_mag")).iter().take(64).map(|v| magnitude(*v, law)).collect()
}

/// The bars of an oscillator's harmonics, 0 to 1
pub fn harmonics(d: &Doc, osc: &str, law: &str) -> Vec<f32> {
    signed(d, osc, law).into_iter().map(f32::abs).collect()
}

/// One cycle of the sum of the first harmonics, at their phases
pub fn wave(d: &Doc, osc: &str, law: &str, points: usize) -> Vec<f32> {
    let mags = signed(d, osc, law);
    let phases = d.list(&format!("{osc}.harmonic_phase"));
    (0..=points)
        .map(|i| {
            let x = i as f32 / points as f32;
            mags.iter()
                .enumerate()
                .map(|(k, m)| {
                    let ph = phases.get(k).map_or(0.0, |p| (*p as f32 - 64.0) / 64.0 * std::f32::consts::PI);
                    m * (TAU * (k + 1) as f32 * x + ph).sin()
                })
                .sum()
        })
        .collect()
}

/// The seconds of an envelope's time value (0 to 127)
fn seconds(dt: f64) -> f32 {
    ((2f64.powf(dt / 127.0 * 12.0) - 1.0) * 0.01) as f32
}

/// The width of a segment of `dt` on the display: compressed, so that a long release does not hide the attack
fn span(dt: f64) -> f32 {
    (seconds(dt) + 0.03).powf(0.4)
}

/// An envelope as points of its display (x, y both 0 to 1, y up), and which of the stored points they are (free mode)
pub fn envelope(d: &Doc, env: &str) -> Vec<(f32, f32)> {
    let g = |k: &str| d.real(&format!("{env}.{k}"));
    let v = |x: f64| (x / 127.0) as f32;
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let mut widths: Vec<f32> = Vec::new();
    if d.flag(&format!("{env}.free_mode")) {
        let n = (g("points") as usize).clamp(1, 40);
        let dts = d.list(&format!("{env}.point_dt"));
        let vals = d.list(&format!("{env}.point_val"));
        for i in 0..n {
            widths.push(if i == 0 { 0.0 } else { span(dts.get(i).copied().unwrap_or(0.0)) });
            pts.push((0.0, v(vals.get(i).copied().unwrap_or(0.0))));
        }
    } else {
        match d.int(&format!("{env}.mode")) {
            1 | 2 => {
                for (w, y) in [(0.0, 0.0), (span(g("a_dt")), 1.0), (span(g("d_dt")), v(g("s_val")))] {
                    widths.push(w);
                    pts.push((0.0, y));
                }
                widths.push(0.25);
                pts.push((0.0, v(g("s_val"))));
                widths.push(span(g("r_dt")));
                pts.push((0.0, 0.0));
            }
            3 | 5 => {
                for (w, y) in [(0.0, v(g("a_val"))), (span(g("a_dt")), v(g("s_val")))] {
                    widths.push(w);
                    pts.push((0.0, y));
                }
                widths.push(0.25);
                pts.push((0.0, v(g("s_val"))));
                widths.push(span(g("r_dt")));
                pts.push((0.0, v(g("r_val"))));
            }
            _ => {
                for (w, y) in [(0.0, v(g("a_val"))), (span(g("a_dt")), v(g("d_val"))), (span(g("d_dt")), v(g("s_val")))]
                {
                    widths.push(w);
                    pts.push((0.0, y));
                }
                widths.push(0.25);
                pts.push((0.0, v(g("s_val"))));
                widths.push(span(g("r_dt")));
                pts.push((0.0, v(g("r_val"))));
            }
        }
    }
    let total: f32 = widths.iter().sum::<f32>().max(0.001);
    let mut x = 0.0;
    for (p, w) in pts.iter_mut().zip(&widths) {
        x += w / total;
        p.0 = x.min(1.0);
    }
    pts
}

/// One cycle of an LFO's shape (-1 to 1) as points of a display
pub fn lfo(shape: &str, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let y = match shape {
                "triangle" => 1.0 - 4.0 * (x - 0.5).abs() + 0.0,
                "square" => {
                    if x < 0.5 {
                        0.9
                    } else {
                        -0.9
                    }
                }
                "ramp_up" => 2.0 * x - 1.0,
                "ramp_down" => 1.0 - 2.0 * x,
                "exp_down_1" => 2.0 * (-3.0 * x).exp() - 1.0,
                "exp_down_2" => 2.0 * (-6.0 * x).exp() - 1.0,
                _ => (TAU * x).sin(),
            };
            (x, 0.5 + y * 0.42)
        })
        .collect()
}

/// A filter parameter's frequency (0 to 127) in hertz, as the original maps it
pub fn hz(p: f64) -> f64 {
    2f64.powf((p / 64.0 - 1.0) * 5.0 + 9.965_784_28).clamp(20.0, 20_000.0)
}

/// The response of the filter at `f` (the path of its node), as points of a display: frequency on a log axis from 20 Hz
/// to 20 kHz, level from -36 to +24 dB
pub fn filter_response(d: &Doc, f: &str, n: usize) -> Vec<(f32, f32)> {
    let cat = d.text(&format!("{f}.category"));
    let fc = hz(d.real(&format!("{f}.freq")));
    let q = 0.5 * 2f64.powf(d.real(&format!("{f}.q")) / 127.0 * 5.0);
    let ftype = d.int(&format!("{f}.type"));
    let stages = d.int(&format!("{f}.stages")) + 1;
    let gain_db = (d.real(&format!("{f}.gain")) - 64.0) / 64.0 * 30.0;
    let formants = (d.int(&format!("{f}.num_formants")).max(1)) as usize;
    let vf = d.list(&format!("{f}.vowel_freq"));
    let va = d.list(&format!("{f}.vowel_amp"));
    let vq = d.list(&format!("{f}.vowel_q"));
    let band = |x: f64| -> f64 {
        let r = x / fc;
        let m = match (cat.as_str(), ftype) {
            ("analog", 0) => 1.0 / (1.0 + r * r).sqrt(),
            ("analog", 1) => r / (1.0 + r * r).sqrt(),
            ("analog", 2) | ("state_variable", 0) => 1.0 / ((1.0 - r * r).powi(2) + (r / q).powi(2)).sqrt(),
            ("analog", 3) | ("state_variable", 1) => r * r / ((1.0 - r * r).powi(2) + (r / q).powi(2)).sqrt(),
            ("analog", 4) | ("state_variable", 2) => (r / q) / ((1.0 - r * r).powi(2) + (r / q).powi(2)).sqrt(),
            ("analog", 5) | ("state_variable", 3) => {
                (1.0 - r * r).abs() / ((1.0 - r * r).powi(2) + (r / q).powi(2)).sqrt()
            }
            ("analog", 6) => {
                let g = 10f64.powf(gain_db / 20.0);
                let bw = (r / q).powi(2);
                (((1.0 - r * r).powi(2) + (g * r / q).powi(2)) / ((1.0 - r * r).powi(2) + bw)).sqrt()
            }
            ("analog", 7) => {
                let g = 10f64.powf(gain_db / 20.0);
                1.0 + (g - 1.0) / (1.0 + r * r)
            }
            ("analog", 8) => {
                let g = 10f64.powf(gain_db / 20.0);
                1.0 + (g - 1.0) * r * r / (1.0 + r * r)
            }
            _ => 1.0,
        };
        m.powi(stages as i32)
    };
    (0..=n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let freq = 20.0 * 1000f64.powf(f64::from(x));
            let m = if cat == "formant" {
                let mut s = 0.0;
                for k in 0..formants.min(vf.len()).min(5) {
                    let c = hz(vf[k]);
                    let qq = 0.5 + vq.get(k).copied().unwrap_or(64.0) / 127.0 * 12.0;
                    let r = freq / c;
                    let a = va.get(k).copied().unwrap_or(127.0) / 127.0;
                    s += a * (r / qq) / ((1.0 - r * r).powi(2) + (r / qq).powi(2)).sqrt();
                }
                s.max(1e-4)
            } else {
                band(freq).max(1e-4)
            };
            let db = (20.0 * m.log10()).clamp(-36.0, 24.0);
            (x, ((db + 36.0) / 60.0) as f32)
        })
        .collect()
}

/// A PAD's harmonic profile as the curve one harmonic's band takes (a bell from the profile's type and width)
pub fn pad_profile(d: &Doc, p: &str, n: usize) -> Vec<(f32, f32)> {
    let kind = d.int(&format!("{p}.base_type"));
    let width = 0.05 + d.real(&format!("{p}.base_par1")) / 127.0 * 0.4;
    (0..=n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let t = f64::from(x - 0.5) / width;
            let y = match kind {
                0 => (-t * t * 4.0).exp(),
                1 => {
                    if t.abs() < 1.0 {
                        0.95
                    } else {
                        0.03
                    }
                }
                _ => (-t.abs() * 3.0).exp(),
            };
            (x, 0.04 + y as f32 * 0.9)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_voice_is_a_sine() {
        let d = Doc::new(None);
        let h = harmonics(&d, "items.0.add.voices.0.oscil", "items.0.add.voices.0.oscil.harmonic_mag_type");
        assert_eq!(h.len(), 64);
        assert!(h[0] > 0.9 && h[1..].iter().all(|v| *v < 0.01), "{h:?}");
        let w = wave(&d, "items.0.add.voices.0.oscil", "items.0.add.voices.0.oscil.harmonic_mag_type", 64);
        assert!(w[16] > 0.9, "the first quarter is the crest: {}", w[16]);
    }

    #[test]
    fn an_adsr_has_five_points_that_rise_left_to_right() {
        let d = Doc::new(None);
        let p = envelope(&d, "items.0.add.voices.0.amp_env");
        assert_eq!(p.len(), 5);
        assert!(p.windows(2).all(|w| w[1].0 >= w[0].0));
        assert!((p[4].0 - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_lowpass_passes_the_low_end_and_cuts_the_high() {
        let d = Doc::new(None);
        let r = filter_response(&d, "items.0.add.global.filter", 64);
        assert!(r[0].1 >= r[64].1, "{:?} {:?}", r[0], r[64]);
    }
}
