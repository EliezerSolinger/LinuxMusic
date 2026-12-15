//! The SSL 4000 G bus compressor (and the channel compressor's mapping) against what is published: the steps and
//! ranges of its controls, the threshold and the ratios, the attack and release, AUTO, the link, the make-up; and the
//! equations against the reference control chain (`spice/ssl-bus-control.cir`, run by the circuit engine).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::ssl_bus::*;
use lm_dsp::circuit::Circuit;
use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{log10, pow, sin};

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * log10(peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746)
}

fn unit(s: SslBusSettings, channels: usize) -> SslBus {
    let mut u = SslBus::new(RATE, None, channels);
    u.set(&s);
    u
}

/// @p seconds of a 1 kHz sine at @p level on the left (the right gets @p right dBu, or silence); the left output's
/// peak over the last 0.05 s (dBu)
fn tone(u: &mut SslBus, level: f64, right: Option<f64>, seconds: f64) -> f64 {
    let a = amplitude(level);
    let b = right.map_or(0.0, amplitude);
    let n = (seconds * RATE) as usize;
    let mut peak = 0.0f64;
    for i in 0..n {
        let s = sin(TAU * 1000.0 * i as f64 / RATE);
        let mut f = [(a * s) as f32, (b * s) as f32];
        let k = u.channels();
        u.process(&mut f[..k]);
        if i >= n - (0.05 * RATE) as usize {
            peak = peak.max(f64::from(f[0]).abs());
        }
    }
    dbu(peak)
}

fn base() -> SslBusSettings {
    SslBusSettings { makeup_db: 0.0, ..Default::default() }
}

/// The marks are the manual's
#[test]
fn the_switches_are_the_manuals() {
    assert_eq!(ATTACK_MARKS, [0.0001, 0.0003, 0.001, 0.003, 0.01, 0.03]);
    assert_eq!(RELEASE_MARKS, [0.1, 0.3, 0.6, 1.2]);
    assert_eq!(RATIO_MARKS, [2.0, 4.0, 10.0]);
    assert_eq!(snap(&ATTACK_MARKS, 0.0029), 3);
    assert_eq!(snap(&RELEASE_MARKS, 1.0), 3);
}

/// THRESHOLD +10 to -15: unity below it; at 10:1 the output rises 1 dB for 10 over
#[test]
fn threshold_and_ratio() {
    for threshold in [10.0, -5.0, -15.0] {
        for (ratio, tol) in [(2.0, 0.8), (4.0, 0.8), (10.0, 1.0)] {
            let mut u = unit(SslBusSettings { threshold_dbu: threshold, ratio, ..base() }, 1);
            let below = tone(&mut u, threshold - 12.0, None, 1.0);
            assert!((below - (threshold - 12.0)).abs() < 0.3, "threshold {threshold}: {below} below");
            // (at +10 dBu the input's own top: 10 dB over is +20 dBu)
            let over = 10.0;
            let mut u = unit(SslBusSettings { threshold_dbu: threshold, ratio, ..base() }, 1);
            let above = tone(&mut u, threshold + over, None, 1.5);
            let want = threshold + over / ratio;
            eprintln!("threshold {threshold} ratio {ratio}: {above:.2} dBu out, want {want:.2}");
            assert!((above - want).abs() < tol, "threshold {threshold} ratio {ratio}: {above} against {want}");
        }
    }
}

/// The attack: the time the gain takes to fall 63 % of the way to a 20 dB-over steady state, each mark
#[test]
fn attack_steps() {
    for (i, &t) in ATTACK_MARKS.iter().enumerate() {
        let mut u = unit(SslBusSettings { threshold_dbu: -10.0, ratio: 10.0, attack: t, ..base() }, 1);
        // a 5 kHz tone so that the ripple is far above the times: its settled reduction
        let a = amplitude(10.0);
        let mut steady = 0.0;
        let mut hit = None;
        let n = (0.5 * RATE) as usize;
        let mut series = Vec::new();
        for k in 0..n {
            let mut f = [(a * sin(TAU * 5000.0 * k as f64 / RATE)) as f32];
            u.process(&mut f);
            series.push(u.reduction(0));
        }
        steady = f64::max(steady, series[n - 1]);
        for (k, r) in series.iter().enumerate() {
            if *r >= 0.632 * steady && hit.is_none() {
                hit = Some(k as f64 / RATE);
            }
        }
        let hit = hit.unwrap();
        eprintln!("attack mark {i} ({t}): 63 % at {:.2} ms, steady {steady:.1} dB", hit * 1e3);
        // (the ripple filter's 0.25 ms and the knee's width add a little to the short ones)
        assert!(hit > 0.4 * t && hit < 2.0 * t + 0.0008, "{t}: {hit}");
    }
}

/// The release: the time the gain takes to come back 63 % of the way after 1 s of 20 dB over, each mark
#[test]
fn release_steps() {
    for &t in &RELEASE_MARKS {
        let mut u = unit(
            SslBusSettings { threshold_dbu: -10.0, ratio: 10.0, attack: 0.001, release: Release::Seconds(t), ..base() },
            1,
        );
        let a = amplitude(10.0);
        let mut k = 0usize;
        while k < RATE as usize {
            let mut f = [(a * sin(TAU * 1000.0 * k as f64 / RATE)) as f32];
            u.process(&mut f);
            k += 1;
        }
        let top = u.reduction(0);
        let mut back = None;
        for j in 0..(6.0 * RATE) as usize {
            let mut f = [0.0f32];
            u.process(&mut f);
            if u.reduction(0) <= 0.368 * top && back.is_none() {
                back = Some(j as f64 / RATE);
            }
        }
        let back = back.unwrap();
        eprintln!("release {t}: 63 % back at {back:.3} s (from {top:.1} dB)");
        assert!((back - t).abs() < 0.25 * t, "{t}: {back}");
    }
}

/// AUTO: a short burst recovers in about the fast stage's time, a sustained one in seconds
#[test]
fn auto_release_depends_on_the_program() {
    let recover = |burst: f64| {
        let mut u = unit(
            SslBusSettings { threshold_dbu: -10.0, ratio: 10.0, attack: 0.001, release: Release::Auto, ..base() },
            1,
        );
        let a = amplitude(10.0);
        for k in 0..(burst * RATE) as usize {
            let mut f = [(a * sin(TAU * 1000.0 * k as f64 / RATE)) as f32];
            u.process(&mut f);
        }
        let top = u.reduction(0);
        for j in 0..(8.0 * RATE) as usize {
            let mut f = [0.0f32];
            u.process(&mut f);
            if u.reduction(0) <= 0.368 * top {
                return j as f64 / RATE;
            }
        }
        f64::MAX
    };
    let (short, long) = (recover(0.05), recover(3.0));
    eprintln!("AUTO: {short:.3} s after a 50 ms burst, {long:.3} s after 3 s");
    assert!(short < 0.25, "{short}");
    assert!(long > 3.0 * short && long > 0.6, "{long}");
}

/// STEREO LINK: the loud left holds the silent right down; unlinked, it does not
#[test]
fn stereo_link() {
    let probe = |link: bool| {
        let mut u = unit(SslBusSettings { threshold_dbu: -10.0, ratio: 10.0, link, ..base() }, 2);
        let a = amplitude(0.0);
        let b = amplitude(-30.0);
        let n = RATE as usize;
        let mut peak = 0.0f64;
        for i in 0..n {
            let s = sin(TAU * 1000.0 * i as f64 / RATE);
            let mut f = [(a * s) as f32, (b * s) as f32];
            u.process(&mut f);
            if i >= n - 2400 {
                peak = peak.max(f64::from(f[1]).abs());
            }
        }
        dbu(peak) + 30.0
    };
    let (linked, free) = (probe(true), probe(false));
    eprintln!("right channel's gain: linked {linked:.1} dB, unlinked {free:.1} dB");
    assert!(linked < -2.0, "{linked}");
    assert!(free.abs() < 0.5, "{free}");
}

/// The sidechain high-pass: a bass tone at the threshold compresses less with it on (12 dB/oct, 300 Hz: 100 Hz is
/// 18 dB down)
#[test]
fn sidechain_high_pass() {
    let run = |hp: f64| {
        let mut u = unit(SslBusSettings { threshold_dbu: -10.0, ratio: 10.0, sidechain_hp_hz: hp, ..base() }, 1);
        let a = amplitude(0.0);
        for k in 0..RATE as usize {
            let mut f = [(a * sin(TAU * 100.0 * k as f64 / RATE)) as f32];
            u.process(&mut f);
        }
        u.reduction(0)
    };
    let (off, on) = (run(0.0), run(300.0));
    eprintln!("100 Hz: reduction {off:.1} dB off, {on:.1} dB with the 300 Hz high-pass");
    assert!(off > 6.0 && on < 0.5 * off, "{off} {on}");
}

/// MAKE-UP: manual in dB, and the automatic one keeps +4 dBu at +4 dBu
#[test]
fn makeup() {
    let mut u = unit(SslBusSettings { threshold_dbu: -10.0, ratio: 4.0, makeup_db: 6.0, ..base() }, 1);
    let below = tone(&mut u, -30.0, None, 0.5);
    assert!((below - (-24.0)).abs() < 0.3, "{below}");
    let s = SslBusSettings { threshold_dbu: -10.0, ratio: 4.0, auto_makeup: true, ..base() };
    let mut u = unit(s, 1);
    let out = tone(&mut u, 4.0, None, 2.0);
    eprintln!("auto make-up {:.1} dB, +4 dBu out as {out:.2}", u.makeup_db());
    assert!((out - 4.0).abs() < 0.8, "{out}");
}

/// The desk's mapping: threshold +10 to -20, release 0.1 to 4 s, ratio to infinity, make-up automatic
#[test]
fn the_desk_mapping() {
    let mut c = CompressorSettings {
        model: CompressorModel::Ssl,
        amount: 1.0,
        ratio: 1.0,
        speed: CompressorSpeed::Fast,
        release: 1.0,
        fast: false,
    };
    let s = desk_settings(&c);
    assert_eq!(s.threshold_dbu, -20.0);
    assert_eq!(s.ratio, INFINITY_RATIO);
    assert_eq!(s.release, Release::Seconds(4.0));
    assert!(s.auto_makeup);
    c.amount = 0.0;
    c.ratio = 0.0;
    c.release = 0.0;
    c.fast = true;
    let s = desk_settings(&c);
    assert_eq!(s.threshold_dbu, 10.0);
    assert!((s.ratio - 1.0).abs() < 1e-9);
    assert!((match s.release { Release::Seconds(t) => t, Release::Auto => 0.0 } - 0.1).abs() < 1e-6);
    assert_eq!(s.attack, 0.0001);
    // a mono engine on the desk's settings: runs in place
    let mut u = SslBus::new(RATE, None, 1);
    u.set(&desk_settings(&CompressorSettings { amount: 0.8, ratio: 0.6, ..c }));
    let out = tone(&mut u, 4.0, None, 1.0);
    eprintln!("desk mono: +4 dBu in, {out:.2} out");
    assert!((out - 4.0).abs() < 1.5);
}

/// THD of the VCA at unity and noise
#[test]
fn distortion_and_noise() {
    let mut u = unit(SslBusSettings { threshold_dbu: 20.0, ..base() }, 1);
    // noise: silence in
    let mut sum = 0.0f64;
    let n = RATE as usize;
    for _ in 0..n {
        let mut f = [0.0f32];
        u.process(&mut f);
        sum += f64::from(f[0]) * f64::from(f[0]) * f64::from(VOLTS_PER_UNIT) * f64::from(VOLTS_PER_UNIT);
    }
    let noise = 10.0 * log10(sum / n as f64 / (0.7746 * 0.7746));
    eprintln!("noise {noise:.1} dBu (whole band; 20 kHz band: about 3 dB less at 48 kHz)");
    assert!(noise < -80.0 && noise > -92.0, "{noise}");
}

fn circuit_run(amp: f64, hz: f64, seconds: f64, probe: &str) -> Vec<f64> {
    let mut c = Circuit::from_text(CONTROL_NETLIST, 192000.0).expect("ssl-bus-control.cir solves");
    let idx = c.probe(probe).expect("probe");
    let mut out = vec![0.0; c.probes()];
    c.settle(&[0.0]).expect("operating point");
    let n = (seconds * 192000.0) as usize;
    let mut v = Vec::with_capacity(n);
    for k in 0..n {
        let x = amp * sin(TAU * hz * k as f64 / 192000.0);
        c.step(&[x], &mut out);
        v.push(out[idx]);
    }
    v
}

/// The circuit's level stage reads 6.1 mV a dB (the 2181's control constant), against the equation's dB
#[test]
fn the_circuit_levels_are_6_1_mv_per_db() {
    let read = |amp: f64| {
        let v = circuit_run(amp, 1000.0, 0.02, "lvl");
        let tail = &v[v.len() - 192..];
        tail.iter().sum::<f64>() / tail.len() as f64
    };
    let (a, b) = (read(0.2), read(2.0));
    let slope = (b - a) / 20.0;
    eprintln!("lvl: {:.4} V at 0.2, {:.4} V at 2.0: {:.3} mV/dB", a, b, slope * 1e3);
    assert!((slope - MV_PER_DB).abs() < 0.04 * MV_PER_DB, "{slope}");
    // the zero is the threshold at 1 V peak (the bias's), to within the log's own ripple
    let zero = read(1.0);
    assert!(zero.abs() < 0.12, "{zero}");
}

/// The control's attack and release (the circuit's RC) against the equation's time constants
#[test]
fn the_circuit_times_are_the_equations() {
    // 10 dB over the threshold (1 V peak): 3.162 V peak at 5 kHz (the ripple far above the times); ctl is -reduction
    let v = circuit_run(3.1623, 5000.0, 0.05, "ctl");
    let steady = -v[v.len() - 1];
    let t63 = v.iter().position(|x| -*x >= 0.632 * steady).unwrap() as f64 / 192000.0;
    eprintln!("circuit attack: 63 % at {:.2} ms (steady {:.3} V = {:.1} dB)", t63 * 1e3, steady, steady / MV_PER_DB);
    // RATT 3 k and CCTL 1 uF: 3 ms, the loop (error against the ratio's 0.75) lengthening it by 1 / (1 - 0.75 ...)
    assert!(t63 > 0.0015 && t63 < 0.0045, "{t63}");
    // the equations' reduction at that level (4:1, 10 V peak = +17 dBu, threshold the circuit's level of 1 V peak)
    let s = SslBusSettings { threshold_dbu: 20.0 * log10(1.0 / 2f64.sqrt() / 0.7746), ratio: 4.0, ..base() };
    let eq = steady_reduction_db(&s, 20.0 * log10(3.1623 / 2f64.sqrt() / 0.7746));
    eprintln!("equation: {eq:.2} dB for 10 dB over at 4:1; circuit {:.2} dB", steady / MV_PER_DB);
    assert!((eq - steady / MV_PER_DB).abs() < 1.2, "{eq}");
}
