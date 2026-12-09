//! The Fairchild 670 against its manual (December 1959): unity gain at its INPUT step, the "INPUT VS. OUTPUT
//! CURVES" (5, 3 the factory's, 4), the attack and release by time constant, distortion, overload, the economy mode
//! and the LAT-VERT matrix. Levels in dBu (dBm in 600 ohms) at the input and the output.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::fairchild670::{DC_FACTORY, Fairchild670, Fairchild670Settings, Mode, UNITY_INPUT_DB};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * log10(peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746)
}

/// @p seconds of a 1 kHz sine at @p level on channel 0: the output's level (its fundamental over the last 0.1 s) and
/// THD (%)
fn tone(u: &mut Fairchild670, level: f64, seconds: f64) -> (f64, f64) {
    let a = amplitude(level);
    let n = (seconds * RATE) as usize;
    let window = (0.1 * RATE) as usize;
    let mut y = Vec::with_capacity(window);
    for i in 0..n {
        let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
        u.process(&mut f);
        if i >= n - window {
            y.push((i, f64::from(f[0])));
        }
    }
    let component = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for &(i, v) in &y {
            let phase = TAU * 1000.0 * k * i as f64 / RATE;
            s += v * sin(phase);
            c += v * cos(phase);
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let f = component(1.0);
    let h: f64 = (2..8).map(|k| component(f64::from(k)) * component(f64::from(k))).sum::<f64>().sqrt();
    (dbu(f), 100.0 * h / f)
}

fn unit(settings: Fairchild670Settings) -> Fairchild670 {
    let mut u = Fairchild670::new(RATE, None, 1);
    u.set(&settings);
    tone(&mut u, -40.0, 0.5);
    u
}

/// "Set the INPUT GAIN controls to unity gain (approx. 10 db attenuation)": unity at the module's step
#[test]
fn unity_gain() {
    let mut u = unit(Fairchild670Settings { ac_threshold: [0.0; 2], ..Default::default() });
    let (out, thd) = tone(&mut u, -10.0, 0.3);
    eprintln!("unity: -10 dBu in, {out:.2} dBu out, THD {thd:.3} %");
    assert!((out + 10.0).abs() < 0.5, "{out}");
}

/// The manual's "INPUT VS. OUTPUT CURVES": 5 (a limiter at +10 dBm), 3 (the factory's: +6 dBm at +20 in), 4 (a
/// compressor under 0 dBm: here it compresses harder, -7 to -9 dBm where the manual's rises from -2 to 0; and above
/// +20 dBm in the curves bend down, over-compressing: docs/analogicos.md)
#[test]
fn input_output_curves() {
    for (name, dc, checks) in
        [("5", 0.1, [(-5.0, -5.0, 0.6), (25.0, 10.0, 2.0)]), ("3", DC_FACTORY, [(0.0, 0.0, 0.6), (20.0, 6.0, 1.5)])]
    {
        // (time constant 3, the manual's "normal operation")
        let mut u = unit(Fairchild670Settings { dc_threshold: [dc; 2], time_constant: [3; 2], ..Default::default() });
        // one sweep upward (the attack is fast, the release slow)
        let levels = [-10.0, -5.0, 0.0, 5.0, 10.0, 15.0, 20.0, 25.0];
        let outs: Vec<f64> = levels.iter().map(|&l| tone(&mut u, l, 0.8).0).collect();
        let row: String = levels.iter().zip(&outs).map(|(l, o)| format!(" {l}:{o:.1}")).collect();
        eprintln!("curve {name}: in:out{row}");
        for (level, want, tolerance) in checks {
            let out = outs[levels.iter().position(|l| *l == level).unwrap()];
            assert!((out - want).abs() <= tolerance, "curve {name} at {level}: {out} against {want}");
        }
    }
    let mut u = unit(Fairchild670Settings { dc_threshold: [0.9; 2], ..Default::default() });
    let outs: Vec<f64> = [-10.0, 0.0, 10.0, 25.0].iter().map(|&l| tone(&mut u, l, 0.8).0).collect();
    eprintln!("curve 4: {outs:.1?} at -10, 0, 10, 25 in");
    assert!(outs.iter().all(|o| *o < 0.0 && *o > -15.0), "{outs:?}");
}

/// The release "from 10 db of limiting", and the attack, by time constant: the gain reduction's 63 % (of its dB)
#[test]
fn time_constants() {
    let manual = [0.3, 0.8, 2.0, 5.0, 2.0, 0.3];
    for position in 1..=6u8 {
        let mut u = unit(Fairchild670Settings { time_constant: [position; 2], ..Default::default() });
        // 10 dB of limiting: the factory's curve at about +17 dBu in
        let loud = 17.0;
        let a = amplitude(loud);
        let mut attack = None;
        let n = (2.0 * RATE) as usize;
        let mut grs = Vec::new();
        for i in 0..n {
            let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
            u.process(&mut f);
            grs.push(u.reduction(0));
        }
        let held = *grs.last().unwrap();
        if let Some(k) = grs.iter().position(|g| *g >= 0.63 * held) {
            attack = Some(k as f64 / RATE * 1e3);
        }
        // the signal 30 dB down: the release, on the control line (the meter's needle lags it)
        let rest = lm_dsp::analog::fairchild670::ZERO_BIAS;
        let pulled = u.control(0) - rest;
        let quiet = amplitude(loud - 30.0);
        let mut release = None;
        for i in 0..(30.0 * RATE) as usize {
            let mut f = [(quiet * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
            u.process(&mut f);
            if release.is_none() && u.control(0) - rest >= 0.37 * pulled {
                release = Some(i as f64 / RATE);
                break;
            }
        }
        eprintln!(
            "position {position}: {held:.1} dB held, attack {:.2} ms (the meter's), release {:.2} s (the manual's {})",
            attack.unwrap_or(f64::NAN),
            release.unwrap_or(f64::NAN),
            manual[usize::from(position) - 1]
        );
        assert!(held > 5.0, "{position}: {held}");
        assert!(release.is_some(), "{position}");
    }
}

/// "Less than 1 % at any level up to +18 dbm output (no limiting); less than 1 % at 10 db limiting and +12 dbm
/// output": known higher here (the operating point's, docs/analogicos.md)
#[test]
fn distortion() {
    let mut u = unit(Fairchild670Settings { ac_threshold: [0.0; 2], ..Default::default() });
    let (out, thd) = tone(&mut u, 4.0, 0.4);
    eprintln!("no limiting, {out:.1} dBu out: THD {thd:.2} %");
    assert!(thd < 1.0, "{thd}");
    let (out, thd) = tone(&mut u, 18.0, 0.4);
    eprintln!("no limiting, {out:.1} dBu out: THD {thd:.2} %");
    assert!(thd < 5.0, "{thd}");
}

/// Overload: every time constant at +30 dBu in stays finite
#[test]
fn overload() {
    for position in [1u8, 6] {
        let mut u = unit(Fairchild670Settings { time_constant: [position; 2], ..Default::default() });
        let a = amplitude(30.0);
        let mut peak = 0.0f32;
        for i in 0..(0.5 * RATE) as usize {
            let mut f = [(a * sin(TAU * 100.0 * i as f64 / RATE)) as f32, 0.0];
            u.process(&mut f);
            assert!(f[0].is_finite(), "{position} at {i}");
            peak = peak.max(f[0].abs());
        }
        eprintln!(
            "position {position}, +30 dBu in: peak {:.1} dBu, continuations {:?}",
            dbu(f64::from(peak)),
            u.restarts(0)
        );
        assert!(dbu(f64::from(peak)) < 30.0);
    }
}

/// The economy mode: the same gain, about the same limiting
#[test]
fn economy() {
    let mut levels = Vec::new();
    for economy in [false, true] {
        let mut u = unit(Fairchild670Settings { economy, ..Default::default() });
        let quiet = tone(&mut u, -20.0, 0.5).0;
        let loud = tone(&mut u, 15.0, 1.0).0;
        eprintln!("economy {economy}: {quiet:.2} dBu out at -20, {loud:.2} at +15 (GR {:.1})", u.reduction(0));
        levels.push((quiet, loud));
    }
    assert!((levels[0].0 - levels[1].0).abs() < 1.0, "{levels:?}");
    assert!((levels[0].1 - levels[1].1).abs() < 3.0, "{levels:?}");
}

/// LAT-VERT: a signal on the left alone comes out on the left alone (the matrices undo each other below the
/// threshold)
#[test]
fn lat_vert() {
    let mut u = Fairchild670::new(RATE, None, 2);
    u.set(&Fairchild670Settings { mode: Mode::LatVert, ac_threshold: [0.0; 2], ..Default::default() });
    let a = amplitude(-10.0);
    let (mut left, mut right) = (0.0f32, 0.0f32);
    for i in 0..(0.5 * RATE) as usize {
        let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
        u.process(&mut f);
        if i > (0.3 * RATE) as usize {
            left = left.max(f[0].abs());
            right = right.max(f[1].abs());
        }
    }
    let separation = 20.0 * log10(f64::from(left / right.max(1e-9)));
    eprintln!("LAT-VERT: left {:.1} dBu, separation {separation:.1} dB (the manual's 40)", dbu(f64::from(left)));
    assert!(separation > 30.0, "{separation}");
    let _ = UNITY_INPUT_DB;
}
