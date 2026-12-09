//! The dbx 166XL and 266XL against their specifications: the ratios, OverEasy's 6 dB at the threshold, the attack
//! times and release rates, the gates, PeakStop, the stereo coupling.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::dbx_xl::{ChannelSettings, DbxXl, Model, Settings, attack_time, gate_release_time, release_rate};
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

fn unit(model: Model, c: ChannelSettings) -> DbxXl {
    let mut u = DbxXl::new(model, RATE, None);
    u.set(&Settings { channels: [c; 2], couple: false });
    u
}

/// @p seconds of a 1 kHz sine at @p level (dBu); the output's peak over the last 0.05 s (dBu), and each sample's
/// gain reduction
fn tone(u: &mut DbxXl, level: f64, seconds: f64) -> (f64, Vec<f64>) {
    let a = amplitude(level);
    let n = (seconds * RATE) as usize;
    let mut peak = 0.0f64;
    let mut grs = Vec::with_capacity(n);
    for i in 0..n {
        let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32];
        u.process(&mut f);
        grs.push(u.reduction(0));
        if i >= n - (0.05 * RATE) as usize {
            peak = peak.max(f64::from(f[0]).abs());
        }
    }
    (dbu(peak), grs)
}

fn hard(ratio: f64) -> ChannelSettings {
    ChannelSettings { ratio: 1.0 - 1.0 / ratio, over_easy: false, ..Default::default() }
}

#[test]
fn ratios() {
    for model in [Model::Xl166, Model::Xl266] {
        for r in [1.0, 2.0, 4.0, f64::INFINITY] {
            let mut u = unit(model, hard(r));
            let a = tone(&mut u, 5.0, 1.0).0;
            let b = tone(&mut u, 15.0, 1.0).0;
            let want = 10.0 / r;
            eprintln!("{model:?} {r}:1: {:.2} dB out for 10 in (want {want:.2})", b - a);
            assert!((b - a - want).abs() < 0.4, "{}", b - a);
        }
    }
}

/// The original 166's manual: at infinity:1 the threshold is where there are about 6 dB of compression
#[test]
fn over_easy_at_threshold() {
    let mut u = unit(Model::Xl166, ChannelSettings { ratio: 1.0, ..Default::default() });
    let (out, _) = tone(&mut u, 0.0, 1.0);
    eprintln!("OverEasy at the threshold, infinity:1: {:.2} dB of compression", -out);
    assert!((-out - 6.0).abs() < 1.0, "{out}");
}

#[test]
fn unity_and_output_gain() {
    for model in [Model::Xl166, Model::Xl266] {
        let mut u = unit(model, ChannelSettings { output_db: 12.0, ..Default::default() });
        let (out, _) = tone(&mut u, -30.0, 0.5);
        eprintln!("{model:?}: {:.2} dB of gain", out + 30.0);
        assert!((out + 30.0 - 12.0).abs() < 0.2);
    }
}

/// The release rates: the gain reduction's fall (dB/s) after the signal drops, from 15 dB to 5 dB (ATTACK fast: the
/// mean square's own fall is no limit)
#[test]
fn release_rates() {
    for x in [0.0, 0.5, 1.0] {
        let mut u = unit(Model::Xl166, ChannelSettings { release: x, attack: 0.0, ..hard(f64::INFINITY) });
        tone(&mut u, 20.0, 1.0);
        let (_, grs) = tone(&mut u, -40.0, 8.0);
        let at = |g: f64| grs.iter().position(|r| *r <= g).unwrap() as f64 / RATE;
        let rate = 10.0 / (at(5.0) - at(15.0));
        eprintln!("RELEASE {x}: {rate:.1} dB/s (want {:.1})", release_rate(x));
        assert!((rate / release_rate(x) - 1.0).abs() < 0.1, "{rate}");
    }
}

/// The attack times: from under the threshold to 15 dB over it, at infinity:1, until the gain reduction is within
/// 1 dB of its end
#[test]
fn attack_times() {
    for x in [0.0, 0.5, 1.0] {
        let mut u = unit(Model::Xl166, ChannelSettings { attack: x, ..hard(f64::INFINITY) });
        tone(&mut u, -20.0, 1.0);
        let (_, grs) = tone(&mut u, 15.0, 2.0);
        let t = grs.iter().position(|r| *r >= 14.0).unwrap() as f64 / RATE;
        eprintln!("ATTACK {x}: {:.1} ms (want {:.1})", t * 1e3, attack_time(x) * 1e3);
        assert!((t / attack_time(x) - 1.0).abs() < 0.3, "{t}");
    }
}

/// The 166XL's gate: 10:1 under its threshold, 60 dB at most; closing to 30 dB in its release time
#[test]
fn gate_166() {
    let s = ChannelSettings { gate_threshold_dbu: Some(-20.0), ratio: 0.0, ..Default::default() };
    let mut u = unit(Model::Xl166, s);
    let (open, _) = tone(&mut u, -10.0, 0.5);
    assert!((open + 10.0).abs() < 0.2, "{open}");
    let (shut, _) = tone(&mut u, -23.0, 1.0);
    eprintln!("3 dB under: {:.1} dB down", -23.0 - shut);
    assert!((-23.0 - shut - 27.0).abs() < 2.0, "{shut}");
    for x in [0.0, 1.0] {
        let mut u = unit(Model::Xl166, ChannelSettings { gate_release: x, ..s });
        tone(&mut u, -10.0, 0.5);
        let (_, grs) = tone(&mut u, -50.0, 5.0);
        let t = grs.iter().position(|r| *r >= 30.0).unwrap() as f64 / RATE;
        eprintln!("gate RELEASE {x}: 30 dB in {:.0} ms (want {:.0})", t * 1e3, gate_release_time(x) * 1e3);
        assert!((t / gate_release_time(x) - 1.0).abs() < 0.25, "{t}");
        assert!(grs.last().unwrap() <= &60.0);
    }
}

/// The 266XL's expander: its RATIO under the threshold
#[test]
fn expander_266() {
    let mut u = unit(
        Model::Xl266,
        ChannelSettings { gate_threshold_dbu: Some(-20.0), gate_ratio: 2.0, ratio: 0.0, ..Default::default() },
    );
    let (out, _) = tone(&mut u, -30.0, 1.0);
    eprintln!("2:1 expander, 10 dB under: {:.1} dB down", -30.0 - out);
    assert!((-30.0 - out - 10.0).abs() < 1.0, "{out}");
}

/// PeakStop: the output's peaks held near the level of a sine just clipped there
#[test]
fn peakstop() {
    let mut u = unit(Model::Xl166, ChannelSettings { peakstop_dbu: 6.0, ratio: 0.0, ..Default::default() });
    let (out, _) = tone(&mut u, 16.0, 0.3);
    eprintln!("PeakStop at +6: {out:.2} dBu peak (as a sine's rms) for +16 in");
    assert!(out < 6.2 && out > 4.0, "{out}");
    assert!(u.peakstop(0));
    let (low, _) = tone(&mut u, -10.0, 0.3);
    assert!((low + 10.0).abs() < 0.3, "{low}");
}

/// STEREO COUPLE: a loud channel 1 holds a quiet channel 2 down
#[test]
fn coupled() {
    for couple in [true, false] {
        let mut u = DbxXl::new(Model::Xl266, RATE, None);
        u.set(&Settings { channels: [hard(4.0); 2], couple });
        let a = amplitude(15.0);
        for i in 0..(1.0 * RATE) as usize {
            let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
            u.process(&mut f);
        }
        eprintln!("couple {couple}: GR {:.1} / {:.1}", u.reduction(0), u.reduction(1));
        if couple {
            assert!((u.reduction(1) - u.reduction(0)).abs() < 0.01 && u.reduction(1) > 5.0)
        } else {
            assert!(u.reduction(1) < 0.01)
        }
    }
}
