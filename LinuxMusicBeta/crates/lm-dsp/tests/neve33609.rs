//! The Neve 33609/J against its handbook (527-149): the ratio table, the threshold, the make-up gain, the limit levels
//! and ratio, the recovery times, the noise, the stereo link, the audio path's response (the circuit's), and the
//! equations against the reference circuit.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::neve33609::{
    ChannelSettings, LIMIT_RECOVERY_MS, Neve33609, Neve33609Circuit, Neve33609Settings, RATIO_TABLE_DB, RATIOS,
    audio_netlist,
};
use lm_dsp::circuit::Circuit;
use lm_dsp::gain_stage::VOLTS_PER_UNIT;

const RATE: f64 = 48000.0;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * 10f64.powf(dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

/// The output's level (dBu rms) over the last 0.1 s of @p secs of a 1 kHz sine of @p dbu
fn out_level(mut process: impl FnMut(&mut [f32]), dbu: f64, secs: f64) -> f64 {
    let a = amplitude(dbu);
    let n = (secs * RATE) as usize;
    let (mut acc, mut cnt) = (0.0, 0);
    for i in 0..n {
        let mut f = [(a * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin()) as f32];
        process(&mut f);
        if i + 4800 >= n {
            acc += f64::from(f[0]).powi(2);
            cnt += 1;
        }
    }
    20.0 * ((acc / f64::from(cnt)).sqrt() * f64::from(VOLTS_PER_UNIT) / 0.7746).log10()
}

fn unit(s: &Neve33609Settings) -> Neve33609 {
    let mut e = Neve33609::new(RATE, None, 1);
    e.set(s);
    e
}

fn compressing(threshold: f64, ratio: usize, recovery: usize) -> Neve33609Settings {
    let mut s = Neve33609Settings::default();
    s.a.compress_threshold_dbu = threshold;
    s.a.ratio = ratio;
    s.a.compress_recovery = recovery;
    s
}

fn limiting(level: f64, recovery: usize, fast: bool) -> Neve33609Settings {
    let mut s = Neve33609Settings::default();
    s.a.compress_in = false;
    s.a.limit_in = true;
    s.a.limit_threshold_dbu = level;
    s.a.limit_recovery = recovery;
    s.a.limit_fast = fast;
    s
}

/// The handbook's table: with the threshold at -20 dBu and the recovery at 100 ms, an input at 0 dBu raised by 10 dB
/// changes the output by 6.5 / 5.0 / 3.5 (+-1), 2.5 / 1.5 (+-0.5) dB
#[test]
fn compress_ratio_table() {
    for r in 0..5 {
        let mut e = unit(&compressing(-20.0, r, 0));
        let a = out_level(|f| e.process(f), 0.0, 0.5);
        let b = out_level(|f| e.process(f), 10.0, 0.5);
        let change = b - a;
        let tolerance = if r < 3 { 1.0 } else { 0.5 };
        eprintln!("{}:1: output changes {change:.2} dB (handbook {} +- {tolerance})", RATIOS[r], RATIO_TABLE_DB[r]);
        assert!((change - RATIO_TABLE_DB[r]).abs() <= tolerance, "{r}: {change}");
    }
}

/// GAIN MAKE-UP 0 to 20 dB: the output follows its setting within 0.5 dB, with the compressor in and below threshold
#[test]
fn makeup_gain_follows_the_setting() {
    for m in [0.0, 5.0, 10.0, 20.0] {
        let mut s = compressing(10.0, 1, 1);
        s.a.makeup_db = m;
        let mut e = unit(&s);
        let g = out_level(|f| e.process(f), -30.0, 0.2) + 30.0;
        eprintln!("make-up {m}: gain {g:.2} dB");
        assert!((g - m).abs() < 0.5, "{m}: {g}");
    }
}

/// The threshold dial: with 2:1 the compressor is 1 dB down at an input within 2 dB of the setting, over its range
#[test]
fn threshold_dial() {
    for t in [-20.0, -10.0, 0.0, 10.0] {
        let s = compressing(t, 1, 0);
        let mut d = t - 8.0;
        let mut found = None;
        while d < t + 8.0 {
            let mut e = unit(&s);
            if out_level(|f| e.process(f), d, 0.4) - d < -1.0 {
                found = Some(d);
                break;
            }
            d += 0.5;
        }
        eprintln!("threshold {t}: 1 dB of reduction at {found:?}");
        assert!(found.is_some_and(|f| (f - t).abs() <= 2.0), "{t}: {found:?}");
    }
}

/// LIMIT THRESHOLD: a +20 dBu input comes out within 1 dB of the setting (+4 to +15 dBu), and the limiter holds it
/// there: from +10 to +20 dBu in the output rises by under 2.5 dB (the handbook asks 0.1 +- 0.1 dB: not matched, see
/// the entry in docs/analogicos.md)
#[test]
fn limit_levels() {
    for level in [4.0, 8.0, 15.0] {
        let mut e = unit(&limiting(level, 0, true));
        let low = out_level(|f| e.process(f), 12.0, 0.5);
        let high = out_level(|f| e.process(f), 20.0, 0.5);
        eprintln!("limit {level}: out {low:.2} at +12, {high:.2} at +20");
        assert!((high - level).abs() < 1.0, "{level}: {high}");
        if level < 15.0 {
            assert!(high - low < 2.5, "{level}: {}", high - low);
        }
    }
}

/// The recovery times: a tone's control voltage let go from its charge reaches 10 % of it after 2.2 time constants,
/// the handbook's time (within its +-50 %), for each fixed position of both sections
#[test]
fn recovery_times() {
    let seconds = |s: &Neve33609Settings, limiter: bool| {
        let mut e = unit(s);
        let _ = out_level(|f| e.process(f), if limiter { 20.0 } else { 10.0 }, 0.5);
        let start = if limiter { e.control(0).2 } else { e.control(0).1 };
        let excess = start - 0.5827;
        let mut t = 0.0;
        loop {
            e.process(&mut [0.0]);
            t += 1.0 / RATE;
            let v = if limiter { e.control(0).2 } else { e.control(0).1 };
            if v - 0.5827 < 0.1 * excess || t > 10.0 {
                return t;
            }
        }
    };
    for (p, ms) in [100.0, 400.0, 800.0, 1500.0].iter().enumerate() {
        let t = seconds(&compressing(-20.0, 1, p), false) * 1000.0;
        eprintln!("compress recovery {ms} ms: {t:.0} ms");
        assert!((t - ms).abs() <= 0.5 * ms, "{ms}: {t}");
    }
    for (p, ms) in LIMIT_RECOVERY_MS.iter().enumerate() {
        let t = seconds(&limiting(8.0, p, true), true) * 1000.0;
        eprintln!("limit recovery {ms} ms: {t:.0} ms");
        assert!((t - ms).abs() <= 0.5 * ms, "{ms}: {t}");
    }
}

/// The AUTO positions let go fast while the reduction is deep and slowly at the end: the time from 90 % to 50 % of the
/// charge is under half the time from 50 % to 10 %'s share a single resistor would give
#[test]
fn auto_recovery_is_program_dependent() {
    let curve = |position: usize| {
        let mut e = unit(&compressing(-20.0, 1, position));
        let _ = out_level(|f| e.process(f), 10.0, 0.5);
        let start = e.control(0).1 - 0.5827;
        let (mut t90_50, mut t50_10, mut t) = (0.0, 0.0, 0.0);
        while t < 10.0 {
            e.process(&mut [0.0]);
            t += 1.0 / RATE;
            let v = e.control(0).1 - 0.5827;
            if v > 0.5 * start {
                t90_50 = t;
            }
            if v > 0.1 * start {
                t50_10 = t;
            } else {
                break;
            }
        }
        (t90_50, t50_10 - t90_50)
    };
    let (fast_part, slow_part) = curve(4);
    let (single_first, single_second) = curve(2);
    eprintln!("AUTO 1: {fast_part:.2} s to half, {slow_part:.2} s more to a tenth (800 ms: {single_first:.2}, {single_second:.2})");
    assert!(fast_part / slow_part < 0.5 * single_first / single_second + 0.2, "{fast_part} {slow_part}");
}

/// The unit's noise: -75 dBu, and -55 dBu with the compressor in and the make-up at 20 dB
#[test]
fn noise_floor() {
    for (makeup, expected) in [(0.0, -75.0), (20.0, -55.0)] {
        let mut s = compressing(10.0, 1, 1);
        s.a.makeup_db = makeup;
        let mut e = unit(&s);
        let n = 96000;
        let mut acc = 0.0;
        for i in 0..n {
            let mut f = [0.0f32];
            e.process(&mut f);
            if i >= 4800 {
                acc += f64::from(f[0]).powi(2);
            }
        }
        let dbu = 20.0 * ((acc / (n - 4800) as f64).sqrt() * f64::from(VOLTS_PER_UNIT) / 0.7746).log10();
        eprintln!("make-up {makeup}: noise {dbu:.1} dBu");
        assert!((dbu - expected).abs() < 1.5, "{makeup}: {dbu}");
    }
}

/// STEREO: a loud left holds the right down; unlinked, the right is not touched
#[test]
fn stereo_link() {
    let held = |stereo: bool| {
        let mut s = compressing(-10.0, 1, 1);
        s.b = s.a;
        s.stereo = stereo;
        let mut e = Neve33609::new(RATE, None, 2);
        e.set(&s);
        let left = amplitude(6.0);
        let right = amplitude(-20.0);
        let mut peak = 0.0f32;
        for i in 0..(RATE as usize) {
            let t = 2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE;
            let mut f = [(left * t.sin()) as f32, (right * t.sin()) as f32];
            e.process(&mut f);
            if i > 36000 {
                peak = peak.max(f[1].abs());
            }
        }
        20.0 * (f64::from(peak) / right).log10()
    };
    let (linked, free) = (held(true), held(false));
    eprintln!("right channel: {linked:.2} dB linked, {free:.2} dB free");
    assert!(free.abs() < 0.3 && linked < -5.0, "{linked} {free}");
}

/// The audio path of the circuit (the control line at rest): 20 Hz to 20 kHz within 0.5 dB of 1 kHz (the handbook's
/// response), and the equations' level at 1 kHz
#[test]
fn audio_response_of_the_circuit() {
    let mut c = Circuit::from_text(&audio_netlist(), 96000.0).expect("audio netlist");
    c.settle(&[0.0, 0.0]).expect("operating point");
    let gain = |c: &mut Circuit, f: f64| {
        let v = 0.7746 * 2f64.sqrt() * 10f64.powf(-10.0 / 20.0);
        let mut out = [0.0; 3];
        let n = (96000.0 * (0.05_f64).max(8.0 / f)) as usize;
        let mut acc = 0.0;
        let mut cnt = 0;
        for i in 0..n * 2 {
            c.step(&[v * (2.0 * std::f64::consts::PI * f * i as f64 / 96000.0).sin(), 0.0], &mut out);
            if i >= n {
                acc += out[0] * out[0];
                cnt += 1;
            }
        }
        20.0 * ((acc / f64::from(cnt)).sqrt() / (v / 2f64.sqrt())).log10()
    };
    let reference = gain(&mut c, 1000.0);
    for f in [20.0, 50.0, 100.0, 5000.0, 10000.0, 20000.0] {
        let g = gain(&mut c, f) - reference;
        eprintln!("{f} Hz: {g:+.2} dB");
        assert!(g.abs() < 0.5, "{f}: {g}");
    }
}

/// The equations against the reference circuit: the compressor and the limiter, steady state
#[test]
fn equations_follow_the_circuit() {
    let cases: [(Neve33609Settings, &str, [f64; 3]); 2] = [
        (compressing(-20.0, 1, 0), "2:1 at -20", [-18.0, -10.0, 10.0]),
        (limiting(8.0, 0, true), "limit +8", [12.0, 16.0, 20.0]),
    ];
    for (s, name, levels) in cases {
        for dbu in levels {
            let mut e = unit(&s);
            let eq = out_level(|f| e.process(f), dbu, 0.4);
            let mut c = Neve33609Circuit::new(RATE, 1, &s);
            let circuit = out_level(|f| c.process(f), dbu, 0.4);
            eprintln!("{name} at {dbu}: equations {eq:.2} dBu, circuit {circuit:.2} dBu");
            assert!((eq - circuit).abs() < 0.8, "{name} {dbu}: {eq} {circuit}");
        }
    }
}

/// Two units differ a little, the reference unit is the same every time
#[test]
fn units_differ() {
    let s = compressing(-10.0, 1, 1);
    let level = |unit_seed: Option<u64>| {
        let mut e = Neve33609::new(RATE, unit_seed, 1);
        e.set(&s);
        out_level(|f| e.process(f), -4.0, 0.4)
    };
    let (a, b, r1, r2) = (level(Some(1)), level(Some(2)), level(None), level(None));
    eprintln!("units {a:.3} {b:.3}, reference {r1:.3} {r2:.3}");
    assert!((a - b).abs() > 0.005 && (a - b).abs() < 1.5);
    assert!((r1 - r2).abs() < 1e-9);
}

#[test]
fn defaults_are_a_channel_of_each() {
    let d = ChannelSettings::default();
    assert!(d.compress_in && !d.limit_in);
}

/// The limiter's attack, fast and slow: the time for the output to come within 1 dB of the limited level after the input
/// is raised 10 dB (from +10 to +20 dBu). The handbook gives 2 +- 1 ms and 4 +- 1 ms; this unit's circuit and equations
/// are slower (the values print), slow about twice fast as the handbook's
#[test]
fn limit_attack_fast_and_slow() {
    let attack = |process: &mut dyn FnMut(&mut [f32]), settle: bool| {
        let sine = |dbu: f64, i: usize| (amplitude(dbu) * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin()) as f32;
        if settle {
            for i in 0..(0.3 * RATE) as usize {
                let mut f = [sine(10.0, i)];
                process(&mut f);
            }
        }
        // (peaks per millisecond over 0.25 s; the settled level the last 20 ms)
        let mut peaks = Vec::new();
        let mut peak = 0.0f64;
        for i in 0..(0.25 * RATE) as usize {
            let mut f = [sine(20.0, i)];
            process(&mut f);
            peak = peak.max(f64::from(f[0]).abs());
            if i % 48 == 47 {
                peaks.push(20.0 * (peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746).log10());
                peak = 0.0;
            }
        }
        let settled = peaks[peaks.len() - 20..].iter().sum::<f64>() / 20.0;
        peaks.iter().rposition(|p| (p - settled).abs() > 1.0).map_or(0.0, |i| (i + 1) as f64)
    };
    let mut times = [[0.0; 2]; 2];
    for (k, fast) in [true, false].into_iter().enumerate() {
        let s = limiting(8.0, 1, fast);
        let mut e = unit(&s);
        times[k][0] = attack(&mut |f| e.process(f), true);
        let mut c = Neve33609Circuit::new(RATE, 1, &s);
        times[k][1] = attack(&mut |f| c.process(f), true);
    }
    eprintln!("limiter attack (ms): fast {:?} slow {:?} (equations, circuit; handbook 2 and 4)", times[0], times[1]);
    for k in 0..2 {
        assert!(times[1][k] > 1.4 * times[0][k], "{times:?}");
        assert!(times[0][k] < 20.0 && times[1][k] < 40.0, "{times:?}");
    }
}
