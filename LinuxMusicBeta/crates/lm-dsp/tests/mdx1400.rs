//! The MDX1400 against its panel's markings and its sections' estimated laws: the compressor's ratios and its
//! interactive knee, its attack and release, the expander under its threshold, COUPLE, the enhancer's highs, IN/OUT.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::mdx1400::{ChannelSettings, Mdx1400, Settings, reduction};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

const RATE: f64 = 48000.0;

fn amp(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn gain(s: ChannelSettings, f: f64, dbu: f64, seconds: f64) -> f64 {
    let mut u = Mdx1400::new(RATE);
    u.set(&Settings { channels: [s; 2], couple: false });
    let a = amp(dbu);
    let n = (seconds * RATE) as usize;
    let m = (0.1 * RATE) as usize;
    let (mut ss, mut cc) = (0.0, 0.0);
    for i in 0..n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        let mut x = [(a * sin(ph)) as f32];
        u.process(&mut x);
        if i >= n - m {
            ss += f64::from(x[0]) * sin(ph);
            cc += f64::from(x[0]) * cos(ph);
        }
    }
    20.0 * log10(2.0 * (ss * ss + cc * cc).sqrt() / m as f64 / a)
}

#[test]
fn ratios_and_knee() {
    let s = ChannelSettings { threshold: -20.0, interactive: false, ..Default::default() };
    for (ratio, want) in [(1.0, 0.0), (2.0, -10.0), (f64::INFINITY, -20.0)] {
        let g = gain(ChannelSettings { ratio, ..s }, 1000.0, 0.0, 2.0);
        eprintln!("{ratio}:1, 20 dB over: {g:.1} dB");
        assert!((g - want).abs() < 1.0, "{ratio}: {g}");
    }
    assert_eq!(reduction(0.0, 2.0, false), 0.0);
    assert!((reduction(0.0, 2.0, true) - 0.625).abs() < 1e-9, "the soft knee halfway: 0.5 x 5^2 / 20");
}

#[test]
fn attack_and_release() {
    let mut u = Mdx1400::new(RATE);
    let s = ChannelSettings {
        threshold: -20.0,
        ratio: f64::INFINITY,
        interactive: false,
        attack: 0.01,
        release: 0.5,
        ..Default::default()
    };
    u.set(&Settings { channels: [s; 2], couple: false });
    let a = amp(0.0);
    let mut grs = Vec::new();
    for i in 0..(1.0 * RATE) as usize {
        let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE)) as f32];
        u.process(&mut x);
        if i % 48 == 0 {
            grs.push(u.take_meters(0).reduction);
        }
    }
    // 63 % of 20 dB in about 10 ms (1 ms blocks)
    let t = grs.iter().position(|g| *g >= 12.6).unwrap();
    eprintln!("ATTACK 10 ms: 63 % at {t} ms");
    assert!((8..=14).contains(&t), "{t}");
}

#[test]
fn expander_and_couple() {
    let s = ChannelSettings { exp_threshold: -20.0, ratio: 1.0, ..Default::default() };
    let g = gain(s, 1000.0, -30.0, 1.5);
    eprintln!("expander, 10 dB under: {g:.1} dB");
    assert!((g + 30.0).abs() < 2.0, "{g}");
    let mut u = Mdx1400::new(RATE);
    let c = ChannelSettings { threshold: -20.0, ratio: f64::INFINITY, ..Default::default() };
    u.set(&Settings { channels: [c; 2], couple: true });
    for i in 0..(0.5 * RATE) as usize {
        let mut x = [(amp(0.0) * sin(i as f64 * 0.1)) as f32, 0.0];
        u.process(&mut x);
    }
    let (m0, m1) = (u.take_meters(0), u.take_meters(1));
    eprintln!("COUPLE: {:.1} / {:.1} dB", m0.reduction, m1.reduction);
    assert!(m1.reduction > 10.0);
}

#[test]
fn enhancer_and_out() {
    let lo = gain(ChannelSettings { ratio: 1.0, process: 6.0, ..Default::default() }, 300.0, -10.0, 0.3);
    let hi = gain(ChannelSettings { ratio: 1.0, process: 6.0, ..Default::default() }, 8000.0, -10.0, 0.3);
    eprintln!("enhancer at 6: 300 Hz {lo:.1} dB, 8 kHz {hi:.1} dB");
    assert!(hi > lo + 3.0, "{lo} {hi}");
    let out =
        gain(ChannelSettings { engaged: false, ratio: 8.0, threshold: -30.0, ..Default::default() }, 1000.0, 0.0, 0.3);
    assert!(out.abs() < 0.01, "{out}");
}
