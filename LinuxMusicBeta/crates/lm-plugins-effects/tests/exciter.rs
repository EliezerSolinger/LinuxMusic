//! Exciter: the contract, and what the unit does (harmonics made over a corner and mixed back, the low end the same
//! way: docs/rack-sound.md). Every figure the header of src/exciter.rs prints is measured here.

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::exciter::DESCRIPTOR, "exciter");

use lm_plugin::testing::{Bench, InputFn, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::exciter::{DESCRIPTOR, LATENCY};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, Signal, change, db, gain_db, noise_dbfs, render, render_with, residue_dbfs, rms, sane, tone};

/// A run at any rate, with any input
fn run(
    rate: u32,
    channels: u16,
    params: &[(&str, f64)],
    input: InputFn,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, usize::from(channels), 0, input).render(frames, 256, events, false)
}

/// The peak of the component at `hz` of `x` at `rate`, from `from` on
fn at(x: &[f32], hz: f32, rate: u32, from: usize) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x[from..].iter().enumerate() {
        let p = f64::from(hz) * std::f64::consts::TAU * (i + from) as f64 / f64::from(rate);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    (2.0 * (s * s + c * c).sqrt() / (x.len() - from) as f64) as f32
}

/// The solo's components in dB re 0 VU at every multiple of `step` Hz from `step`, under 23.9 kHz
fn spectrum(out: &[f32], step: f32) -> Vec<(f32, f32)> {
    (1..)
        .map(|k| k as f32 * step)
        .take_while(|f| *f < 23_900.0)
        .map(|f| (f, db(tone(out, f, 48_000) / NOMINAL)))
        .collect()
}

fn solo(tune: f64) -> Vec<(&'static str, f64)> {
    vec![("tune", tune), ("solo", 1.0), ("mix", 100.0), ("low", 0.0), ("drive", 45.0)]
}

/// MIX at nothing: the unit is the wire between its two op-amp stages. Flat across the band, the color far under a
/// tenth of a percent, the same bits whatever the other knobs say, and a studio box's floor
#[test]
fn with_mix_at_zero_it_is_transparent() {
    let p = [("mix", 0.0), ("drive", 100.0), ("low", 100.0)];
    for hz in [30.0, 100.0, 1000.0, 5000.0, 10_000.0, 16_000.0] {
        let g = gain_db(&DESCRIPTOR, &p, hz);
        assert!(g.abs() < 0.15, "{hz} Hz: {g} dB");
    }
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let residue = residue_dbfs(&out[0], 1000.0, 48_000);
    println!("RESIDUE {residue}");
    assert!(residue < -89.0, "the residue of a 0 VU tone: {residue} dBFS");
    // (the same hiss, the same wire: no other knob changes a sample)
    let other = render(
        &DESCRIPTOR,
        2,
        &[("mix", 0.0), ("drive", 0.0), ("low", 0.0), ("tune", 9000.0)],
        Signal::nominal(1000.0),
        96_000,
    );
    assert_eq!(out[0], other[0]);
    let floor = noise_dbfs(&DESCRIPTOR, &p);
    assert!((-93.0..-89.0).contains(&floor), "{floor} dBFS");
}

/// What SOLO gives for a 500 Hz tone at TUNE 2 kHz is nothing (the band under the corner never reaches the
/// generator, and nothing it made lies under the corner); for a 3 kHz tone, the fundamental is cancelled and what is
/// left is its harmonics, every one over the corner
#[test]
fn what_is_added_lies_above_the_corner() {
    let p = solo(2000.0);
    let low = render(&DESCRIPTOR, 2, &p, Signal::nominal(500.0), 96_000);
    let worst = spectrum(&low[0], 100.0).into_iter().fold(-200.0f32, |m, (_, v)| m.max(v));
    println!("WORST500 {worst}");
    assert!(worst < -70.0, "a 500 Hz tone: the loudest component of the solo is {worst} dB re 0 VU");
    assert!(db(rms(&low[0], 48_000) / NOMINAL) < -65.0);

    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(3000.0), 96_000);
    let lines = spectrum(&out[0], 3000.0);
    let level = |hz: f32| lines.iter().find(|(f, _)| *f == hz).unwrap().1;
    assert!(level(3000.0) < -50.0, "the fundamental is taken out: {} dB re 0 VU", level(3000.0));
    assert!(level(6000.0) > -22.0 && level(9000.0) > -18.0, "2nd {} dB, 3rd {} dB", level(6000.0), level(9000.0));
    // nothing between the lines, and nothing under the corner
    for hz in (100..2900).step_by(100) {
        let v = db(tone(&out[0], hz as f32, 48_000) / NOMINAL);
        assert!(v < -75.0, "{hz} Hz: {v} dB re 0 VU");
    }
    // the corner moves the added content with it: at 6 kHz the 3 kHz tone's skirt (24 dB down in the band) is all
    // the generator gets, and what it makes is over 6 kHz; under it, only the fundamental's small remainder
    let high = render(&DESCRIPTOR, 2, &solo(6000.0), Signal::nominal(3000.0), 96_000);
    for hz in (100..5900).step_by(100) {
        let v = db(tone(&high[0], hz as f32, 48_000) / NOMINAL);
        assert!(v < -55.0, "TUNE 6 kHz, {hz} Hz: {v} dB re 0 VU");
    }
    let r = db(rms(&high[0], 48_000) / NOMINAL);
    println!("CORNER6 {r}");
}

/// The generator's aliases: the curve runs at four times the rate. A 7 kHz tone pushed as hard as DRIVE goes, all
/// of it mixed in: what is not a harmonic of it (the aliases of the harmonics over half the rate) is far under it
#[test]
fn the_aliases_are_far_under() {
    let p = [("tune", 2000.0), ("solo", 1.0), ("mix", 100.0), ("low", 0.0), ("drive", 100.0)];
    for hz in [7000.0f32, 5100.0] {
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(hz), 96_000);
        let x = &out[0];
        // fit every harmonic that fits under half the rate and take it away: what remains is the aliases and the noise
        let mut rest: Vec<f64> = x[48_000..].iter().map(|v| f64::from(*v)).collect();
        let mut strongest = 0.0f32;
        let n = rest.len() as f64;
        for k in 1..=(23_900.0 / hz) as usize {
            let f = f64::from(hz) * k as f64;
            let (mut s, mut c) = (0.0, 0.0);
            for (i, v) in rest.iter().enumerate() {
                let ph = f * std::f64::consts::TAU * (i + 48_000) as f64 / 48_000.0;
                s += v * ph.sin();
                c += v * ph.cos();
            }
            let (a, b) = (2.0 * s / n, 2.0 * c / n);
            strongest = strongest.max((a * a + b * b).sqrt() as f32);
            for (i, v) in rest.iter_mut().enumerate() {
                let ph = f * std::f64::consts::TAU * (i + 48_000) as f64 / 48_000.0;
                *v -= a * ph.sin() + b * ph.cos();
            }
        }
        let alias =
            db((rest.iter().map(|v| v * v).sum::<f64>() / n).sqrt() as f32 * std::f32::consts::SQRT_2 / strongest);
        // (and the part of it under 18 kHz, which is audible: the aliases over it are the folds of 24 to 32 kHz,
        // which the oversampling filters' transition cannot stop)
        let audible: f64 = (1..180)
            .map(|k| {
                let f = f64::from(k) * 100.0;
                let (mut s, mut c) = (0.0, 0.0);
                for (i, v) in rest.iter().enumerate() {
                    let ph = f * std::f64::consts::TAU * (i + 48_000) as f64 / 48_000.0;
                    s += v * ph.sin();
                    c += v * ph.cos();
                }
                (2.0 * s / n).powi(2) + (2.0 * c / n).powi(2)
            })
            .sum();
        let audible = db((audible / 2.0).sqrt() as f32 * std::f32::consts::SQRT_2 / strongest);
        println!("AUDIBLE {hz}: {audible}");
        println!("ALIAS {hz}: {alias} dB re the strongest harmonic");
        assert!(alias < -30.0, "{hz} Hz: {alias} dB re the strongest harmonic");
        assert!(audible < -50.0, "{hz} Hz, under 18 kHz: {audible} dB re the strongest harmonic");
    }
}

/// A tone on the left and the same tone 20 dB down on the right
fn unequal(frame: u64, ch: usize, rate: u32) -> f32 {
    let a = if ch == 0 { NOMINAL } else { NOMINAL * 0.1 };
    a * (frame as f64 * 3000.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

fn hum(frame: u64, _ch: usize, rate: u32) -> f32 {
    NOMINAL * (frame as f64 * 3000.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// At moderate settings the unit does not get louder (or quieter): the level of a tone at 0 VU and 20 dB under it,
/// across the band, with the defaults, is within a dB
#[test]
fn its_loudness_does_not_cheat() {
    for level in [0.0f32, -20.0] {
        for hz in [100.0f32, 1000.0, 3000.0, 5000.0, 8000.0, 12_000.0] {
            let out = render(&DESCRIPTOR, 2, &[], Signal::at(hz, level), 96_000);
            let input = NOMINAL * 10f32.powf(level / 20.0) / std::f32::consts::SQRT_2;
            let g = db(rms(&out[0], 48_000) / input);
            println!("LOUD {hz} {level}: {g}");
            assert!(g.abs() < 1.0, "{hz} Hz at {level} dB re 0 VU: {g} dB");
        }
    }
}

/// DRIVE pushes the band harder: more harmonics, and more of the higher ones; MIX scales what comes back
#[test]
fn drive_and_mix_do_what_they_say() {
    let at = |drive: f64, mix: f64, hz: f32| {
        let p = [("tune", 2000.0), ("solo", 1.0), ("mix", mix), ("low", 0.0), ("drive", drive)];
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(3000.0), 96_000);
        db(tone(&out[0], hz, 48_000) / NOMINAL)
    };
    let (soft, hard) = (at(0.0, 100.0, 15_000.0), at(100.0, 100.0, 15_000.0));
    println!("DRIVE 5th harmonic: {soft} -> {hard}");
    assert!(hard > soft + 10.0, "the 5th harmonic: {soft} dB at DRIVE 0, {hard} dB at 100");
    let (third_soft, third_hard) = (at(0.0, 100.0, 9000.0), at(100.0, 100.0, 9000.0));
    println!("DRIVE 3rd harmonic: {third_soft} -> {third_hard}");
    assert!(third_hard > third_soft + 3.0);
    // MIX: half is 6 dB down, a quarter 12
    let full = at(45.0, 100.0, 6000.0);
    let (half, quarter) = (at(45.0, 50.0, 6000.0), at(45.0, 25.0, 6000.0));
    println!("MIX: {full} {half} {quarter}");
    assert!((full - half - 6.0).abs() < 0.3 && (full - quarter - 12.0).abs() < 0.3);
}

/// The low section makes the 2nd, 3rd... harmonics of the bottom and none of the fundamental; LOW scales it; LOW
/// TUNE says how high the bottom reaches; it adds nothing to a tone far above it
#[test]
fn the_low_section_makes_weight() {
    let p = |low: f64, tune: f64| vec![("solo", 1.0), ("mix", 100.0), ("low", low), ("lowtune", tune), ("drive", 0.0)];
    let at = |p: &[(&str, f64)], hz: f32, out: f32| {
        let o = render(&DESCRIPTOR, 2, p, Signal::nominal(hz), 96_000);
        db(tone(&o[0], out, 48_000) / NOMINAL)
    };
    let fund = at(&p(100.0, 80.0), 50.0, 50.0);
    let second = at(&p(100.0, 80.0), 50.0, 100.0);
    let third = at(&p(100.0, 80.0), 50.0, 150.0);
    println!("LOW 50 Hz: fundamental {fund}, 2nd {second}, 3rd {third}");
    assert!(fund < -40.0, "the fundamental is not added: {fund}");
    assert!(second > -14.0 && third > -10.0, "{second} {third}");
    // LOW: half is about 6 dB down; nothing at 0
    let half = at(&p(50.0, 80.0), 50.0, 100.0);
    assert!((second - half - 6.0).abs() < 0.3, "{second} {half}");
    assert!(at(&p(0.0, 80.0), 50.0, 100.0) < -90.0);
    // LOW TUNE: a 150 Hz tone is under the bottom at 200 Hz and over it at 30
    let (wide, narrow) = (at(&p(100.0, 200.0), 150.0, 300.0), at(&p(100.0, 30.0), 150.0, 300.0));
    println!("LOW TUNE 150 Hz tone: {wide} / {narrow}");
    assert!(wide > narrow + 25.0);
    // a tone far over it: nothing
    let hi = render(&DESCRIPTOR, 2, &p(100.0, 80.0), Signal::nominal(1000.0), 96_000);
    let hi = db(rms(&hi[0], 48_000) / NOMINAL);
    println!("LOW 1 kHz: {hi}");
    assert!(hi < -60.0);
    // no oversampling in the low generator, and no aliases: what it adds (the same unit with LOW at 0 is subtracted,
    // hiss and all) has nothing over 2 kHz, at its hardest (LOW TUNE 200, a tone at 190)
    let (on, off) = (
        render(&DESCRIPTOR, 2, &p(100.0, 200.0), Signal::at(190.0, 6.0), 96_000),
        render(&DESCRIPTOR, 2, &p(0.0, 200.0), Signal::at(190.0, 6.0), 96_000),
    );
    let added: Vec<f32> = on[0].iter().zip(&off[0]).map(|(a, b)| a - b).collect();
    let body = db(rms(&added, 48_000) / NOMINAL);
    let energy: f32 = (200..2390).map(|k| tone(&added, k as f32 * 10.0, 48_000).powi(2) / 2.0).sum();
    let over = db(energy.sqrt() / NOMINAL);
    println!("LOW at 190 Hz, +6 dB: {body} dB re 0 VU; over 2 kHz: {over} dB re 0 VU");
    assert!(over < body - 55.0, "{over} dB over 2 kHz, {body} in all");
}

/// LINK: with it on both sides use the louder side's amplitude, so the quiet side (20 dB under) gets less pushed and
/// makes fewer harmonics than its own amplitude would; the loud side is the same either way
#[test]
fn link_shares_the_push() {
    let p = |link: f64| [("tune", 2000.0), ("solo", 1.0), ("mix", 100.0), ("low", 0.0), ("link", link)];
    let on = run(48_000, 2, &p(1.0), unequal, 96_000, &[]);
    let off = run(48_000, 2, &p(0.0), unequal, 96_000, &[]);
    let h = |o: &[Vec<f32>], ch: usize| db(at(&o[ch], 9000.0, 48_000, 48_000) / NOMINAL);
    println!("LINK 3rd harmonic: L {} {} R {} {}", h(&on, 0), h(&off, 0), h(&on, 1), h(&off, 1));
    assert!((h(&on, 0) - h(&off, 0)).abs() < 0.5, "the louder side does not change");
    assert!(h(&on, 1) < h(&off, 1) - 6.0, "the quiet side: {} linked, {} alone", h(&on, 1), h(&off, 1));
}

/// A knob moved while a tone plays does not click: the largest step between samples after the move is no more than
/// what the steady sound at the new setting has
#[test]
fn no_click_on_a_knob_move() {
    let base = [("tune", 3000.0), ("mix", 40.0), ("drive", 30.0), ("low", 40.0)];
    let moves: [(&str, f32); 8] = [
        ("tune", 9000.0),
        ("tune", 1000.0),
        ("drive", 100.0),
        ("mix", 100.0),
        ("low", 100.0),
        ("lowtune", 200.0),
        ("solo", 1.0),
        ("link", 0.0),
    ];
    for (key, value) in moves {
        let ev = [change(&DESCRIPTOR, key, value, 48_000)];
        let out = render_with(&DESCRIPTOR, 2, &base, Signal::nominal(2500.0), 120_000, &ev);
        let step = |a: usize, b: usize| out[0][a..b].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // (the steady sound before the move and after it: SOLO takes the dry away, and a quieter sound steps less)
        let (during, steady) = (step(48_000, 60_000), step(36_000, 48_000).max(step(100_000, 120_000)));
        println!("CLICK {key} {value}: {during} vs {steady}");
        assert!(during < steady * 1.3 + 0.002, "{key} to {value}: a step of {during}, steady {steady}");
    }
}

/// Everything at its extreme, 20 dB over 0 VU, on one channel and on two; and silence, and a burst of NaN, leave it
/// sane
#[test]
fn it_holds_at_the_extremes() {
    for channels in [1, 2] {
        for (tune, lowtune) in [(1000.0, 30.0), (10_000.0, 200.0)] {
            let all =
                [("tune", tune), ("drive", 100.0), ("mix", 100.0), ("lowtune", lowtune), ("low", 100.0), ("link", 0.0)];
            for hz in [40.0, 1000.0, 9000.0, 20_000.0] {
                let out = render(&DESCRIPTOR, channels, &all, Signal::at(hz, 20.0), 48_000);
                assert!(sane(&out), "{channels} channels, {hz} Hz");
            }
        }
    }
    fn nan(frame: u64, _ch: usize, _rate: u32) -> f32 {
        match frame % 5000 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            _ => 0.1 * (frame as f32 * 0.3).sin(),
        }
    }
    let out = run(48_000, 2, &[("drive", 100.0), ("mix", 100.0)], nan, 48_000, &[]);
    assert!(sane(&out));
}

/// The same sound at any rate: the corners are in Hz, and so is what a 3 kHz tone makes
#[test]
fn it_is_the_same_at_any_rate() {
    let p = [("tune", 2000.0), ("solo", 1.0), ("mix", 100.0), ("low", 0.0)];
    let mut seen = Vec::new();
    for rate in [44_100u32, 48_000, 96_000] {
        let out = run(rate, 2, &p, hum, rate as usize * 2, &[]);
        let from = rate as usize;
        let l = |hz: f32| db(at(&out[0], hz, rate, from) / NOMINAL);
        println!("RATE {rate}: 3k {} 6k {} 9k {}", l(3000.0), l(6000.0), l(9000.0));
        seen.push((l(6000.0), l(9000.0)));
    }
    for s in &seen {
        assert!((s.0 - seen[1].0).abs() < 1.0 && (s.1 - seen[1].1).abs() < 1.0, "{seen:?}");
    }
}

/// The unit's delay, as the latency probe measures it (the group delay between 300 and 600 Hz), is what it reports
#[test]
fn it_reports_its_delay() {
    let phase = |x: &[f32], hz: f32| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate().skip(24_000) {
            let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / 48_000.0;
            s += f64::from(*v) * p.sin();
            c += f64::from(*v) * p.cos();
        }
        c.atan2(s)
    };
    let (a, b) = (
        render(&DESCRIPTOR, 2, &[], Signal::at(300.0, -20.0), 48_000),
        render(&DESCRIPTOR, 2, &[], Signal::at(600.0, -20.0), 48_000),
    );
    let mut dp = phase(&b[0], 600.0) - phase(&a[0], 300.0);
    while dp > std::f64::consts::PI {
        dp -= std::f64::consts::TAU;
    }
    while dp < -std::f64::consts::PI {
        dp += std::f64::consts::TAU;
    }
    let delay = -dp / (std::f64::consts::TAU * 300.0) * 48_000.0;
    println!("DELAY {delay} samples");
    assert!((delay - f64::from(LATENCY)).abs() < 0.5, "{delay} samples, reported {LATENCY}");
}
