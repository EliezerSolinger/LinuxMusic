//! The UREI 1176LN against its manuals (UREI's 1176LN manual, its specifications and Figure 3-1; the procedures of
//! UA's): gain, the factory's "Q" bias, the thresholds and ratios, the release, distortion and response, overload,
//! the stereo adapter; and the equations against the reference circuit. Levels in dBu (0.7746 V rms) at the input and
//! the output. The "Q" bias is the circuit's (the equations rest where its calibration leaves it).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::urei1176::{Q_BIAS_OVER, Ratio, Urei1176, Urei1176Circuit, Urei1176Settings};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

const RATE: f64 = 48000.0;

/// What plays (the equations) and the reference circuit, alike to the tests
trait Unit {
    fn process(&mut self, frame: &mut [f32]);
}

impl Unit for Urei1176 {
    fn process(&mut self, frame: &mut [f32]) {
        Urei1176::process(self, frame);
    }
}

impl Unit for Urei1176Circuit {
    fn process(&mut self, frame: &mut [f32]) {
        Urei1176Circuit::process(self, frame);
    }
}
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * log10(peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746)
}

/// Runs @p seconds of a sine at @p level dBu and @p hz on channel 0 (silence on the others); the output's level
/// (dBu, from its fundamental over the last 0.1 s) and its THD (%, harmonics 2 to 7)
fn tone(u: &mut impl Unit, level: f64, hz: f64, seconds: f64) -> (f64, f64) {
    let a = amplitude(level);
    let n = (seconds * RATE) as usize;
    let window = (0.1 * RATE) as usize;
    let mut y = Vec::with_capacity(window);
    let mut frame = [0.0f32; 2];
    for i in 0..n {
        frame[0] = (a * sin(TAU * hz * i as f64 / RATE)) as f32;
        frame[1] = 0.0;
        u.process(&mut frame);
        if i >= n - window {
            y.push((i, f64::from(frame[0])));
        }
    }
    let component = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for &(i, v) in &y {
            let phase = TAU * hz * k * i as f64 / RATE;
            s += v * sin(phase);
            c += v * cos(phase);
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let fundamental = component(1.0);
    let harmonics: f64 = (2..8)
        .map(|k| {
            let c = component(f64::from(k));
            c * c
        })
        .sum::<f64>()
        .sqrt();
    (dbu(fundamental), 100.0 * harmonics / fundamental)
}

fn silence(u: &mut impl Unit, seconds: f64) {
    for _ in 0..(seconds * RATE) as usize {
        u.process(&mut [0.0f32; 2]);
    }
}

fn unit(settings: Urei1176Settings) -> Urei1176 {
    let mut u = Urei1176::new(RATE, None, 1);
    u.set(&settings);
    // (a button pushed jolts the control line, as the Rev D's do: it settles within the release)
    silence(&mut u, 2.0);
    u
}

const LIMITING: Urei1176Settings = Urei1176Settings {
    input: 50.0,
    output: 50.0,
    attack: 4.0,
    release: 4.0,
    ratio: Ratio::Four,
    off: false,
    link: true,
};

/// "Maximum gain: 45 dB, ±1 dB": INPUT and OUTPUT full, below the threshold
#[test]
fn gain() {
    let mut u = unit(Urei1176Settings { off: true, ..LIMITING });
    let (out, _) = tone(&mut u, -50.0, 1000.0, 0.4);
    eprintln!("maximum gain {:.2} dB", out + 50.0);
    assert!((out + 50.0 - 45.0).abs() <= 1.0, "{}", out + 50.0);
}

/// The factory's "Q" bias (UREI's procedure): 0 dB in, OUTPUT full, ATTACK off, 20:1; INPUT for +5 dBu out (+1 on
/// the +4 meter) with the FET off; R59 turned until the output falls by 1 dB
#[test]
fn q_bias() {
    let output = |over: f64, input: f64| {
        let mut u = Urei1176Circuit::with_q_bias(RATE, None, 1, over);
        u.set(&Urei1176Settings { input, output: 50.0, off: true, ratio: Ratio::Twenty, ..LIMITING });
        silence(&mut u, 2.0);
        tone(&mut u, 0.0, 1000.0, 0.3).0
    };
    let (mut low, mut high) = (0.0, 50.0);
    for _ in 0..12 {
        let middle = 0.5 * (low + high);
        if output(-1.0, middle) > 5.0 { high = middle } else { low = middle }
    }
    let input = 0.5 * (low + high);
    let down = output(-1.0, input) - output(Q_BIAS_OVER, input);
    let (mut low, mut high) = (-0.05, 0.05);
    for _ in 0..14 {
        let middle = 0.5 * (low + high);
        if output(-1.0, input) - output(middle, input) > 1.0 { high = middle } else { low = middle }
    }
    eprintln!(
        "Q bias: INPUT {input:.2}, {down:.2} dB down at Q_BIAS_OVER; the procedure's: {:.5} V",
        0.5 * (low + high)
    );
    assert!((down - 1.0).abs() < 0.25, "{down}");
}

/// The thresholds (UREI's table: "input level at minimum limiting threshold ±2 dB", -30, -26, -25, -24 dB for 4:1,
/// 8:1, 12:1, 20:1; its Figure 3-1 puts them about 3 dB higher) and the ratios above them
/// A ratio's onset (dBu in: where the gain is 1 dB down), its slope between 10 and 20 dB over it and the output's rise
/// there (dB: what the slope is made of), by one upward sweep (the attack is fast), for the unit @p u
fn onset_and_slope(u: &mut impl Unit) -> (f64, f64, f64) {
    let quiet = tone(u, -45.0, 1000.0, 0.5).0 + 45.0;
    let sweep: Vec<(f64, f64)> = (0..=50)
        .map(|step| {
            let level = -40.0 + step as f64;
            (level, tone(u, level, 1000.0, 0.3).0)
        })
        .collect();
    let loss = |&(level, out): &(f64, f64)| quiet - (out - level);
    let k = sweep.iter().position(|p| loss(p) >= 1.0).expect("limits");
    let (l0, g0) = (sweep[k - 1].0, loss(&sweep[k - 1]));
    let onset = l0 + (1.0 - g0) / (loss(&sweep[k]) - g0);
    let at = |level: f64| sweep[((level + 40.0).round() as usize).min(50)].1;
    let rise = at(onset + 20.0) - at(onset + 10.0);
    (onset, 10.0 / rise, rise)
}

#[test]
fn thresholds_and_ratios() {
    let mut onsets = Vec::new();
    // (the slopes' ranges: the manual's nominal ratios, and the circuit's own measured ones, which the equations follow)
    for (ratio, slope_range) in [
        (Ratio::Four, (2.5, 5.5)),
        (Ratio::Eight, (4.0, 12.0)),
        (Ratio::Twelve, (6.0, 20.0)),
        (Ratio::Twenty, (10.0, 50.0)),
    ] {
        let s = Urei1176Settings { ratio, output: 30.0, ..LIMITING };
        let mut u = unit(s);
        let (onset, slope, rise) = onset_and_slope(&mut u);
        let mut c = Urei1176Circuit::with_settings(RATE, None, 1, &s);
        let (circuit_onset, circuit_slope, circuit_rise) = onset_and_slope(&mut c);
        eprintln!(
            "{ratio:?}: onset {onset:.1} dBu, ratio {slope:.1}:1 from 10 to 20 dB over it (the circuit's: {circuit_onset:.1} dBu, {circuit_slope:.1}:1; the rise {rise:.2} and {circuit_rise:.2} dB)"
        );
        assert!(slope >= slope_range.0 && slope <= slope_range.1, "{ratio:?} {slope}");
        assert!((onset - circuit_onset).abs() < 1.5, "{ratio:?} {onset} {circuit_onset}");
        // (the slope is 10 dB over a rise of a dB or two: a half dB of the equations' error moves it by a third)
        assert!((rise - circuit_rise).abs() < 0.5, "{ratio:?} {rise} {circuit_rise}");
        onsets.push(onset);
    }
    assert!(onsets.windows(2).all(|w| w[0] < w[1]), "{onsets:?}");
    // 4:1 and 20:1 between the table and the figure (2 dB of the table's tolerance on top)
    assert!(onsets[0] > -32.0 && onsets[0] < -24.0, "{onsets:?}");
    assert!(onsets[3] > -26.0 && onsets[3] < -16.0, "{onsets:?}");
}

/// "Release time: 50 milliseconds minimum, 1.1 seconds maximum (for 63 % recovery)": of the control voltage
#[test]
fn release() {
    let mut times = Vec::new();
    for release in [7.0, 1.0] {
        let mut u = unit(Urei1176Settings { release, output: 20.0, ..LIMITING });
        tone(&mut u, 0.0, 3000.0, 0.3);
        let (peak, rest) = u.control(0);
        let mut t = 0;
        loop {
            u.process(&mut [0.0f32; 2]);
            t += 1;
            let (c, _) = u.control(0);
            if peak - c >= 0.63 * (peak - rest) || t > (3.0 * RATE) as usize {
                break;
            }
        }
        times.push(t as f64 / RATE);
    }
    eprintln!("release {:.0} ms to {:.0} ms", times[0] * 1e3, times[1] * 1e3);
    assert!(times[0] > 0.035 && times[0] < 0.08, "{times:?}");
    assert!(times[1] > 0.8 && times[1] < 1.4, "{times:?}");
}

/// "Distortion: less than 0.5 % THD, 50 Hz to 15 kHz, with limiting, at 1.1 seconds release"
#[test]
fn distortion() {
    for hz in [50.0, 1000.0, 15000.0] {
        let mut u = unit(Urei1176Settings { release: 1.0, output: 20.0, ..LIMITING });
        let (out, thd) = tone(&mut u, -15.0, hz, 2.0);
        eprintln!("{hz} Hz, limiting: {out:.1} dBu out, THD {thd:.3} %, GR {:.1} dB", u.reduction(0));
        assert!(u.reduction(0) > 3.0);
        assert!(thd < 0.5, "{hz} {thd}");
    }
}

/// "Frequency response: ±1 dB, 20 to 20,000 Hz"
#[test]
fn response() {
    // (OUTPUT full: the 250 k pot's wiper loads the output amplifier's input least)
    let mut u = unit(Urei1176Settings { off: true, ..LIMITING });
    let reference = tone(&mut u, -55.0, 1000.0, 0.3).0;
    for hz in [20.0, 100.0, 10000.0, 20000.0] {
        let out = tone(&mut u, -55.0, hz, if hz < 50.0 { 1.0 } else { 0.3 }).0;
        eprintln!("{hz} Hz: {:+.2} dB", out - reference);
        assert!((out - reference).abs() <= 1.0, "{hz} {}", out - reference);
    }
}

/// "Maximum input level: +20 dB": every ratio, everything full, stays finite and bounded
#[test]
fn overload() {
    for ratio in [Ratio::Four, Ratio::Twenty, Ratio::All] {
        for off in [false, true] {
            let mut u = unit(Urei1176Settings { ratio, off, attack: 7.0, release: 7.0, ..LIMITING });
            let a = amplitude(20.0);
            let mut peak = 0.0f32;
            for i in 0..(0.5 * RATE) as usize {
                let mut frame = [(a * sin(TAU * 100.0 * i as f64 / RATE)) as f32, 0.0];
                u.process(&mut frame);
                assert!(frame[0].is_finite(), "{ratio:?} {off} at {i}");
                peak = peak.max(frame[0].abs());
            }
            eprintln!("{ratio:?} off {off}: peak {:.1} dBu", dbu(f64::from(peak)));
            // (a class A stage into its transformer: its cutoff side flies to twice the supply)
            assert!(dbu(f64::from(peak)) < 40.0, "{ratio:?} {off} {peak}");
        }
    }
}

/// The equations against the reference circuit: the output's level quiet and limiting, each ratio, within three
/// quarters of a decibel to -10 dBu and one over it, and the release's course after a burst within two decibels
#[test]
fn the_equations_follow_the_circuit() {
    for ratio in [Ratio::Four, Ratio::Eight, Ratio::Twelve, Ratio::Twenty] {
        let s = Urei1176Settings { ratio, output: 30.0, ..LIMITING };
        let mut c = Urei1176Circuit::with_settings(RATE, None, 1, &s);
        let mut e = unit(s);
        for level in [-45.0, -30.0, -20.0, -10.0, 0.0] {
            let (a, b) = (tone(&mut c, level, 1000.0, 1.0).0, tone(&mut e, level, 1000.0, 1.0).0);
            eprintln!("{ratio:?} {level} dBu: circuit {a:.2} dBu, equations {b:.2} dBu");
            // (the rectifiers' equations leave out C27's quick path, C19's and C23's charge and the bias node's C21: the
            // knee within three quarters of a decibel, driven hard within one)
            assert!((a - b).abs() < if level >= -10.0 { 1.0 } else { 0.75 }, "{ratio:?} {level}: {a} {b}");
        }
    }
    // A burst and the release after it: the output's level every 20 ms
    let s = Urei1176Settings { output: 30.0, ..LIMITING };
    let course = |u: &mut dyn FnMut(&mut [f32])| -> Vec<f64> {
        let a = amplitude(-5.0);
        let b = amplitude(-35.0);
        let mut out = Vec::new();
        let mut peak = 0.0f32;
        for i in 0..(1.5 * RATE) as usize {
            let level = if i < (0.5 * RATE) as usize { a } else { b };
            let mut frame = [(level * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
            u(&mut frame);
            peak = peak.max(frame[0].abs());
            if i % 960 == 959 {
                out.push(dbu(f64::from(peak)));
                peak = 0.0;
            }
        }
        out
    };
    let mut c = Urei1176Circuit::with_settings(RATE, None, 1, &s);
    let mut e = unit(s);
    let (a, b) = (course(&mut |f| c.process(f)), course(&mut |f| e.process(f)));
    let worst = a.iter().zip(&b).skip(1).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
    eprintln!("a burst and its release: worst {worst:.2} dB\ncircuit {a:.1?}\nequations {b:.1?}");
    assert!(worst < 2.0, "{worst}");
}

/// The 1176SA: the louder channel's gain reduction in both
#[test]
fn stereo_link() {
    for link in [true, false] {
        let mut u = Urei1176::new(RATE, None, 2);
        u.set(&Urei1176Settings { link, output: 30.0, ..LIMITING });
        silence(&mut u, 2.0);
        tone(&mut u, -10.0, 1000.0, 1.0);
        let (left, right) = (u.reduction(0), u.reduction(1));
        eprintln!("link {link}: GR left {left:.1}, right {right:.1}");
        assert!(left > 6.0);
        if link {
            assert!((left - right).abs() < 0.5, "{left} {right}");
        } else {
            assert!(right < 0.5, "{right}");
        }
    }
}

/// Units off their values (each seed its own) still meet the gain and limit
#[test]
fn units() {
    for seed in [1u64, 2, 3] {
        let mut u = Urei1176::new(RATE, Some(seed), 1);
        u.set(&Urei1176Settings { output: 30.0, ..LIMITING });
        silence(&mut u, 2.0);
        let quiet = tone(&mut u, -45.0, 1000.0, 0.5).0 + 45.0;
        tone(&mut u, -10.0, 1000.0, 1.0);
        eprintln!("unit {seed}: gain {quiet:.1} dB, GR at -10 {:.1}", u.reduction(0));
        assert!(u.reduction(0) > 6.0);
    }
}

/// The FET's drain curve: with gain reduction off, the equations' output level and distortion follow the circuit's
/// where the signal across the FET is large (INPUT 40, OUTPUT low: the output stage out of it; 1 kHz): the level within
/// 0.5 dB up to -5 dBu in, the distortion within a factor of 2 (the circuit's: 0.2 % at -15, 1.2 % at -10, 2.6 % at
/// -5 dBu)
#[test]
fn the_drain_s_distortion_is_the_circuit_s() {
    let s = Urei1176Settings { off: true, input: 40.0, output: 8.0, ..LIMITING };
    for level in [-20.0, -15.0, -10.0, -5.0] {
        let mut c = Urei1176Circuit::with_settings(RATE, None, 1, &s);
        let mut e = Urei1176::new(RATE, None, 1);
        e.set(&s);
        let (lc, tc) = tone(&mut c, level, 1000.0, 0.5);
        let (le, te) = tone(&mut e, level, 1000.0, 0.5);
        eprintln!("{level} dBu in: circuit {lc:.2} dBu THD {tc:.3} %, equations {le:.2} dBu THD {te:.3} %");
        assert!((lc - le).abs() < 0.5, "{level}: {lc} {le}");
        assert!(te < 2.0 * tc + 0.02 && te > 0.5 * tc - 0.02, "{level}: {tc} {te}");
    }
}
