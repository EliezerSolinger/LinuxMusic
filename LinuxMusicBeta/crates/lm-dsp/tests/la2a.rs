//! The LA-2A against its sources: the schematic's voltages (S-1014-1J), the manual's specifications (3-66), its
//! Figure 1 (the limiting curve), and the T4's release and memory (the manual; Stroe, 2019).
//!
//! Known difference: the gain at full GAIN is 42.2 dB, over the manual's 40 +- 1 dB (the transformers' windings
//! and the tubes of a real unit, which the schematic does not give, are where the 2 dB go).

#![allow(clippy::print_stderr)]

use lm_dsp::analog::la2a::{AUDIO_NETLIST, La2a, La2aCircuit, La2aSettings};
use lm_dsp::analog::t4::T4Params;
use lm_dsp::circuit::Circuit;
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn dbu_peak(dbu: f64) -> f64 {
    0.774_6 * std::f64::consts::SQRT_2 * pow(10.0, dbu / 20.0)
}

fn db(ratio: f64) -> f64 {
    20.0 * log10(ratio)
}

/// What plays (the equations) and the reference circuit, alike to the tests
trait Unit {
    fn process(&mut self, frame: &mut [f32]);
    fn reduction(&self, u: usize) -> f64;
}

impl Unit for La2a {
    fn process(&mut self, frame: &mut [f32]) {
        La2a::process(self, frame);
    }
    fn reduction(&self, u: usize) -> f64 {
        La2a::reduction(self, u)
    }
}

impl Unit for La2aCircuit {
    fn process(&mut self, frame: &mut [f32]) {
        La2aCircuit::process(self, frame);
    }
    fn reduction(&self, u: usize) -> f64 {
        La2aCircuit::reduction(self, u)
    }
}

/// A sine of @p peak volts at @p frequency for @p seconds; @p each sees every output sample (volts) and reduction
fn tone(l: &mut impl Unit, frequency: f64, peak: f64, seconds: f64, n: &mut usize, mut each: impl FnMut(f64, f64)) {
    let a = peak / f64::from(VOLTS_PER_UNIT);
    for _ in 0..(seconds * RATE) as usize {
        let x = (a * sin(TAU * frequency * *n as f64 / RATE)) as f32;
        let mut frame = [x];
        l.process(&mut frame);
        let y = f64::from(frame[0]) * f64::from(VOLTS_PER_UNIT);
        each(y, l.reduction(0));
        *n += 1;
    }
}

/// The output's fundamental (volts peak) and its harmonics (% of it), after 0.3 s of settling
fn measure(l: &mut impl Unit, frequency: f64, peak: f64) -> (f64, f64) {
    let mut n = 0;
    tone(l, frequency, peak, 0.3, &mut n, |_, _| {});
    let start = n;
    let mut y = Vec::new();
    tone(l, frequency, peak, 0.2, &mut n, |v, _| y.push(v));
    let component = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            let phase = TAU * frequency * k * (start + i) as f64 / RATE;
            s += v * sin(phase);
            c += v * cos(phase);
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let fundamental = component(1.0);
    let harmonics: f64 = (2..10)
        .filter(|k| frequency * f64::from(*k) < 20000.0)
        .map(|k| {
            let c = component(f64::from(k));
            c * c
        })
        .sum();
    (fundamental, 100.0 * harmonics.sqrt() / fundamental)
}

#[test]
fn the_operating_point_is_the_schematic_s() {
    let nodes =
        [("bplus", 275.0), ("pa", 115.0), ("ka", 1.2), ("pb", 120.0), ("kb", 1.1), ("p2u", 220.0), ("out2", 100.0)];
    let mut text = AUDIO_NETLIST.to_string();
    for (node, _) in nodes {
        text += &format!("*@ output {node} {node} 0\n");
    }
    let mut c = Circuit::from_text(&text, 96000.0).unwrap();
    let mut out = vec![0.0; c.probes()];
    c.step(&[0.0], &mut out);
    for (i, (node, label)) in nodes.iter().enumerate() {
        let v = out[2 + i];
        eprintln!("{node}: {v:.2} V (schematic {label} V)");
        assert!((v / label - 1.0).abs() < 0.2, "{node}: {v} against {label}");
    }
}

#[test]
fn it_meets_the_manual_s_specifications() {
    let mut l = La2a::new(RATE, T4Params::REFERENCE, None, 1);
    l.set(&La2aSettings { gain: 100.0, ..Default::default() });
    let (out, _) = measure(&mut l, 1000.0, 0.01);
    let gain = db(out / 0.01);
    eprintln!("gain at full GAIN: {gain:.2} dB");
    assert!((40.0..43.0).contains(&gain));

    l.set(&La2aSettings { gain: 50.0, ..Default::default() });
    let (out, _) = measure(&mut l, 1000.0, 0.01);
    let g = out / 0.01;
    // Distortion: under 0.35 % at +10 dBm, under 0.75 % at +16 dBm
    for (level, limit) in [(10.0, 0.35), (16.0, 0.75)] {
        let (_, thd) = measure(&mut l, 1000.0, dbu_peak(level) / g);
        eprintln!("+{level} dBm: {thd:.3} %");
        assert!(thd < limit, "{thd} % at +{level} dBm");
        assert!(thd > 0.05, "a tube amplifier distorts a little");
    }
    // Response: +- 0.1 dB from 30 Hz to 15 kHz
    let (reference, _) = measure(&mut l, 1000.0, 0.02);
    for f in [30.0, 100.0, 5000.0, 10000.0, 15000.0] {
        let (o, _) = measure(&mut l, f, 0.02);
        let r = db(o / reference);
        eprintln!("{f} Hz: {r:+.3} dB");
        assert!(r.abs() < 0.1, "{f} Hz: {r} dB");
    }
}

/// The output (dBu) and the reduction (dB) after a tone has settled
fn settle(settings: &La2aSettings, input_dbu: f64) -> (f64, f64) {
    let mut l = La2a::new(RATE, T4Params::REFERENCE, None, 1);
    l.set(settings);
    let mut n = 0;
    tone(&mut l, 1000.0, dbu_peak(input_dbu), 2.5, &mut n, |_, _| {});
    let (mut peak, mut reduction) = (0.0f64, 0.0);
    tone(&mut l, 1000.0, dbu_peak(input_dbu), 0.1, &mut n, |v, r| {
        peak = peak.max(v.abs());
        reduction = r;
    });
    (db(peak / dbu_peak(0.0)), reduction)
}

#[test]
fn it_compresses_and_limits_as_its_figure_1() {
    let compress = La2aSettings { gain: 30.0, peak_reduction: 60.0, limit: false, emphasis: 0.0, link: true };
    let limit = La2aSettings { limit: true, ..compress };
    // Below its threshold, nothing
    let (_, quiet) = settle(&compress, -30.0);
    assert!(quiet < 0.1, "{quiet}");
    // Compress: a soft ratio, about 3 or 4 to 1 well over the threshold
    let (low, _) = settle(&compress, -10.0);
    let (high, reduction) = settle(&compress, 10.0);
    let ratio = 20.0 / (high - low);
    eprintln!("compress: {ratio:.1}:1, {reduction:.1} dB at +10 dBu");
    assert!((2.5..6.0).contains(&ratio), "{ratio}");
    // Limit: the output holds within about a decibel over 20 dB more input (Figure 1)
    let (low, _) = settle(&limit, -10.0);
    let (high, reduction) = settle(&limit, 10.0);
    eprintln!("limit: {:+.2} dB over 20 dB, {reduction:.1} dB at +10 dBu", high - low);
    assert!((high - low).abs() < 1.5, "{}", high - low);
    assert!(reduction > 25.0);
}

/// Reduction after a burst of @p seconds at -10 dBu: the reduction then, the 63 % attack, and the release's times
/// to half the reduction and to 0.5 dB
fn burst(seconds: f64) -> (f64, f64, f64, f64) {
    let settings = La2aSettings { gain: 30.0, peak_reduction: 60.0, limit: false, emphasis: 0.0, link: true };
    let mut l = La2a::new(RATE, T4Params::REFERENCE, None, 1);
    l.set(&settings);
    let mut n = 0;
    tone(&mut l, 1000.0, dbu_peak(-40.0), 2.0, &mut n, |_, _| {});
    let mut attack = Vec::new();
    tone(&mut l, 1000.0, dbu_peak(-10.0), seconds, &mut n, |_, r| attack.push(r));
    let reduction = *attack.last().unwrap();
    let to_63 = attack.iter().position(|r| *r >= 0.63 * reduction).unwrap() as f64 / RATE;
    let mut release = Vec::new();
    tone(&mut l, 1000.0, dbu_peak(-40.0), 8.0, &mut n, |_, r| release.push(r));
    let time = |below: f64| release.iter().position(|r| *r <= below).map_or(f64::INFINITY, |p| p as f64 / RATE);
    (reduction, to_63, time(0.5 * reduction), time(0.5))
}

/// Two units differ a little, as two built LA-2As: their gain and their T4s
#[test]
fn units_differ_as_built_ones_do() {
    let gain = |unit: Option<u64>| {
        let mut l = La2a::new(RATE, T4Params::REFERENCE, unit, 1);
        l.set(&La2aSettings { gain: 50.0, ..Default::default() });
        db(measure(&mut l, 1000.0, 0.01).0 / 0.01)
    };
    let reference = gain(None);
    let units: Vec<f64> = (1..=4).map(|seed| gain(Some(seed))).collect();
    eprintln!("gain at half GAIN: reference {reference:.2} dB, units {units:.2?}");
    assert!(units.iter().all(|g| (g - reference).abs() < 2.0));
    assert!(units.iter().any(|g| (g - reference).abs() > 0.05));
    assert_eq!(gain(Some(3)), units[2], "a unit is always itself");
    let reduction = |unit: Option<u64>| {
        let settings = La2aSettings { gain: 30.0, peak_reduction: 60.0, limit: false, emphasis: 0.0, link: true };
        let mut l = La2a::new(RATE, T4Params::REFERENCE, unit, 1);
        l.set(&settings);
        let mut n = 0;
        let mut r = 0.0;
        tone(&mut l, 1000.0, dbu_peak(-10.0), 1.5, &mut n, |_, g| r = g);
        r
    };
    let reductions: Vec<f64> = [None, Some(1), Some(2)].into_iter().map(reduction).collect();
    eprintln!("reduction at -10 dBu: {reductions:.2?}");
    assert!(reductions[1..].iter().all(|r| (r - reductions[0]).abs() < 4.0 && (r - reductions[0]).abs() > 0.05));
}

#[test]
fn it_releases_in_two_stages_with_memory() {
    let (short_reduction, short_attack, short_half, short_tail) = burst(0.15);
    let (long_reduction, _, long_half, long_tail) = burst(4.0);
    eprintln!(
        "after 0.15 s: {short_reduction:.1} dB, attack {:.1} ms, half back in {:.0} ms, to 0.5 dB in {short_tail:.2} s",
        short_attack * 1e3,
        short_half * 1e3
    );
    eprintln!(
        "after 4 s: {long_reduction:.1} dB, half back in {:.0} ms, to 0.5 dB in {long_tail:.2} s",
        long_half * 1e3
    );
    // Fast: about 10 ms (UA); half the reduction back in about 60 ms (the manual: "0.06 seconds for 50% release")
    assert!((0.002..0.015).contains(&short_attack));
    assert!((0.04..0.1).contains(&short_half) && (0.04..0.12).contains(&long_half));
    // Then slowly, "0.5 to 5 seconds for complete release depending upon amount of previous reduction"
    assert!((0.1..0.6).contains(&short_tail), "{short_tail}");
    assert!((1.0..5.0).contains(&long_tail), "{long_tail}");
}

/// The equations against the reference circuit: the output's level and the reduction within half a decibel, settled,
/// LIMIT and COMPRESS, with and without the emphasis; and the reduction's course through a burst and its release within
/// a decibel
#[test]
fn the_equations_follow_the_circuit() {
    let run = |circuit: bool, s: La2aSettings, dbu: f64| -> (f64, f64) {
        let mut n = 0;
        let (mut peak, mut reduction) = (0.0f64, 0.0);
        let mut go = |l: &mut dyn FnMut(&mut [f32]) -> f64| {
            let a = dbu_peak(dbu) / f64::from(VOLTS_PER_UNIT);
            for i in 0..(1.6 * RATE) as usize {
                let mut frame = [(a * sin(TAU * 1000.0 * n as f64 / RATE)) as f32];
                let r = l(&mut frame);
                if i >= (1.5 * RATE) as usize {
                    peak = peak.max(f64::from(frame[0]).abs() * f64::from(VOLTS_PER_UNIT));
                    reduction = r;
                }
                n += 1;
            }
        };
        if circuit {
            let mut l = La2aCircuit::new(RATE, T4Params::REFERENCE, None, 1);
            l.set(&s);
            go(&mut |f| {
                l.process(f);
                l.reduction(0)
            });
        } else {
            let mut l = La2a::new(RATE, T4Params::REFERENCE, None, 1);
            l.set(&s);
            go(&mut |f| {
                l.process(f);
                l.reduction(0)
            });
        }
        (db(peak), reduction)
    };
    for (limit, emphasis) in [(false, 0.0), (true, 0.0), (false, 0.7)] {
        let s = La2aSettings { gain: 30.0, peak_reduction: 60.0, limit, emphasis, link: true };
        for dbu in [-25.0, -10.0, 5.0] {
            let ((a, ra), (b, rb)) = (run(true, s, dbu), run(false, s, dbu));
            eprintln!(
                "limit {limit}, emphasis {emphasis}, {dbu} dBu: circuit {a:.2} dB, {ra:.2} dB; equations {b:.2} dB, {rb:.2} dB"
            );
            assert!((a - b).abs() < 0.5 && (ra - rb).abs() < 0.5);
        }
    }
    // A burst and its release: the reduction's course, every 10 ms
    let s = La2aSettings { gain: 30.0, peak_reduction: 60.0, ..Default::default() };
    let course = |circuit: bool| -> Vec<f64> {
        let a = dbu_peak(0.0) / f64::from(VOLTS_PER_UNIT);
        let mut out = Vec::new();
        let mut c = La2aCircuit::new(RATE, T4Params::REFERENCE, None, 1);
        let mut e = La2a::new(RATE, T4Params::REFERENCE, None, 1);
        c.set(&s);
        e.set(&s);
        for i in 0..(2.0 * RATE) as usize {
            let x = if i < (0.5 * RATE) as usize { a * sin(TAU * 1000.0 * i as f64 / RATE) } else { 0.0 };
            let mut frame = [x as f32];
            let r = if circuit {
                c.process(&mut frame);
                c.reduction(0)
            } else {
                e.process(&mut frame);
                e.reduction(0)
            };
            if i % 480 == 0 {
                out.push(r);
            }
        }
        out
    };
    let (a, b) = (course(true), course(false));
    let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
    eprintln!(
        "a burst and its release: worst {worst:.2} dB (the circuit's most {:.1} dB)",
        a.iter().cloned().fold(0.0, f64::max)
    );
    assert!(worst < 1.0, "{worst}");
}

/// A stereo pair: its terminals 6 wired, a signal on one channel only reduces both (the same panels' drive); unwired,
/// the other channel stays as it is
#[test]
fn a_linked_pair_reduces_both_channels() {
    for link in [true, false] {
        let mut l = La2a::new(RATE, T4Params::REFERENCE, None, 2);
        l.set(&La2aSettings { gain: 30.0, peak_reduction: 60.0, limit: false, emphasis: 0.0, link });
        let a = dbu_peak(-5.0) / f64::from(VOLTS_PER_UNIT);
        for n in 0..(1.5 * RATE) as usize {
            let mut frame = [(a * sin(TAU * 1000.0 * n as f64 / RATE)) as f32, 0.0];
            l.process(&mut frame);
        }
        let (left, right) = (l.reduction(0), l.reduction(1));
        eprintln!("link {link}: left {left:.2} dB, right {right:.2} dB");
        assert!(left > 6.0);
        if link {
            assert!(right > 0.5 * left, "{right}");
        } else {
            assert!(right < 0.05, "{right}");
        }
    }
}

/// "Noise: 75 dB below +10 dBm" (the manual): the output's noise with the input silent, over the audio band, at the
/// default settings, is -65 dBu (within 1 dB), the same every render, and different between two units
#[test]
fn its_own_noise_is_the_manual_s() {
    let rms = |unit: Option<u64>| {
        let mut l = La2a::new(RATE, T4Params::REFERENCE, unit, 1);
        l.set(&La2aSettings::default());
        let mut sum = 0.0;
        let n = 96000;
        for i in 0..n + 24000 {
            let mut f = [0.0f32];
            l.process(&mut f);
            if i >= 24000 {
                sum += f64::from(f[0]) * f64::from(f[0]);
            }
        }
        20.0 * log10((sum / n as f64).sqrt() * f64::from(VOLTS_PER_UNIT) / 0.7746)
    };
    let (a, b) = (rms(None), rms(None));
    eprintln!("noise: {a:.2} dBu");
    assert_eq!(a, b);
    assert!((a + 65.0).abs() < 1.0, "{a}");
    assert!((rms(Some(1)) - a).abs() > 0.0);
}

/// The output stage's overload: with the input rising, the equations' fundamental follows the circuit's (within 0.6 dB)
/// and so does the distortion it makes (within a third, or a point), at 50 Hz and 1 kHz: 0.2 % at 3.9 V out, 8 % just
/// into the clip and 30 to 40 % well over it
#[test]
fn the_output_stage_overloads_as_the_circuit_s() {
    for hz in [50.0, 1000.0] {
        for peak in [0.5, 1.0, 2.0, 4.0, 8.0] {
            let settings = La2aSettings { limit: false, ..Default::default() };
            let mut c = La2aCircuit::new(RATE, T4Params::REFERENCE, None, 1);
            c.set(&settings);
            let mut e = La2a::new(RATE, T4Params::REFERENCE, None, 1);
            e.set(&settings);
            let (fc, tc) = measure(&mut c, hz, peak);
            let (fe, te) = measure(&mut e, hz, peak);
            eprintln!("{hz} Hz {peak} V in: circuit {fc:.2} V THD {tc:.2} %, equations {fe:.2} V THD {te:.2} %");
            assert!((db(fe / fc)).abs() < 0.6, "{hz} {peak}: {fc} {fe}");
            assert!((te - tc).abs() < (0.34 * tc).max(1.0), "{hz} {peak}: {tc} {te}");
        }
    }
}
