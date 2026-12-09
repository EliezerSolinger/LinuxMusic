//! Maletomp: the contract, and what the unit does (a tube vari-mu compressor, feedback side chain, linked, four
//! modes and a gate: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::maletomp::DESCRIPTOR, "maletomp");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::maletomp::{DESCRIPTOR, LATENCY};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, harmonics, rms, sane, tone};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

fn lin(level: f32) -> f32 {
    NOMINAL * 10f32.powf(level / 20.0)
}

/// A sine of `hz` at `level` dB re 0 VU
fn sine(hz: f32, level: f32, frame: u64) -> f32 {
    lin(level) * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

/// The unit's output (a vector per channel) for any source (frame, channel -> sample), in `mode`
fn run_with(
    channels: u16,
    mode: &str,
    params: &[(&str, f64)],
    frames: usize,
    events: &[Timed],
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, source);
    bench.render(frames, 256, events, false)
}

fn run(
    channels: u16,
    mode: &str,
    params: &[(&str, f64)],
    frames: usize,
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    run_with(channels, mode, params, frames, &[], f)
}

/// The gain in dB (the tone's level out over in) of a sine at `level` dB re 0 VU after `settle` seconds, on the
/// left side, the same signal on both
fn gain_at(mode: &str, params: &[(&str, f64)], hz: f32, level: f32) -> f32 {
    let out = run(2, mode, params, 288_000, move |n, _| sine(hz, level, n));
    db(tone(&out[0], hz, 240_000) / lin(level))
}

/// The level of the 1 kHz component of `x` in the two milliseconds from `n` (by correlation: the transients a step
/// makes in the lows and the floor stay out of it)
fn level_at(x: &[f32], n: usize) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x[n..n + 96].iter().enumerate() {
        let p = std::f64::consts::TAU * 1000.0 * (n + i) as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    (2.0 * (s * s + c * c).sqrt() / 96.0) as f32
}

/// The unit's gain over time for a 1 kHz tone that steps from `from` to `to` dB re 0 VU at `at` seconds and back at
/// `back`: one value in dB per millisecond (the level of the output over the input's, over two milliseconds)
fn gain_curve(mode: &str, params: &[(&str, f64)], from: f32, to: f32, at: f32, back: f32, seconds: f32) -> Vec<f32> {
    let (at, back) = ((at * RATE as f32) as u64, (back * RATE as f32) as u64);
    let out = run(2, mode, params, (seconds * RATE as f32) as usize, move |n, _| {
        sine(1000.0, if n >= at && n < back { to } else { from }, n)
    });
    (0..out[0].len() / 48 - 2)
        .map(|ms| {
            let n = ms as u64 * 48;
            // (the output is LATENCY samples late: a window is the input's level of its own start)
            let level = if n + 16 >= at && n + 16 < back { to } else { from };
            db(level_at(&out[0], ms * 48 + 16) / lin(level))
        })
        .collect()
}

/// The milliseconds until a gain that goes from `start` to `end` has covered 63 % of the way, from the index `from`
fn time_to_63(curve: &[f32], from: usize, start: f32, end: f32) -> usize {
    let target = start + 0.632 * (end - start);
    (from..curve.len())
        .find(|&i| (curve[i] - target).signum() == (end - target).signum() || curve[i] == target)
        .map_or(usize::MAX, |i| i - from)
}

/// What the compression is, in numbers: the level out for the level in, with COMP at 5 and at 10: soft (nothing on
/// what is quiet, no corner), and its ratio grows with the level (it is a vari-mu: no threshold, the feedback of a
/// negative bias). Measured: COMP 5 takes 0.02 dB at -40 dB, 0.5 dB at -10, 1.4 at 0 VU, 4.8 at +12 and 9.8 at +20
/// (the ratio over the last 8 dB is 2.2); COMP 10: 0.05, 1.2, 3.3, 8.9, 15.1
#[test]
fn it_compresses_softly_with_a_ratio_that_grows() {
    for (comp, quiet, nominal, hot) in [(5.0, 0.1, (0.8, 2.0), 7.0), (10.0, 0.15, (2.5, 4.5), 12.0)] {
        let p = [("comp", comp)];
        let gains: Vec<f32> =
            [-40.0, -30.0, -20.0, -10.0, 0.0, 6.0, 12.0, 20.0].iter().map(|l| gain_at("sm", &p, 1000.0, *l)).collect();
        assert!(gains[0] > -quiet, "COMP {comp}: a quiet signal is left alone: {}", gains[0]);
        assert!((-nominal.1..-nominal.0).contains(&gains[4]), "COMP {comp}, 0 VU: {}", gains[4]);
        assert!(gains.windows(2).all(|w| w[1] < w[0]), "COMP {comp}: more level, more reduction: {gains:?}");
        // the ratio: dB in over dB out, over a stretch low and a stretch high
        let ratio = |a: f32, b: f32, la: f32, lb: f32| (lb - la) / ((lb + b) - (la + a));
        let low = ratio(gains[2], gains[3], -20.0, -10.0);
        let high = ratio(gains[6], gains[7], 12.0, 20.0);
        assert!(low < 1.15 && high > 1.8 && high > low + 0.8, "COMP {comp}: ratio {low} low, {high} high");
        assert!(-gains[7] > hot, "COMP {comp}: +20 dB: {}", gains[7]);
    }
}

/// More COMP is more reduction (the inverted threshold), and none at 0
#[test]
fn comp_is_the_amount() {
    let at = |comp: f64| gain_at("sm", &[("comp", comp)], 1000.0, 6.0);
    let g: Vec<f32> = [0.0, 2.5, 5.0, 7.5, 10.0].iter().map(|c| at(*c)).collect();
    assert!(g[0] > -0.5 && g[0] < 0.0, "COMP 0 only has the tube's curve at +6 dB: {}", g[0]);
    assert!(g.windows(2).all(|w| w[1] < w[0] - 0.5), "{g:?}");
}

/// The four modes' times, measured as the time to 63 % of the reduction (attack: after a step up of 6 dB re 0 VU
/// from -40; release: after the step back), and what each is: SP fast up and fast down, HD fast up and slow down,
/// SF slow up and fastish down, SM slow up and a two-stage release
#[test]
fn the_modes_have_their_attack_and_release() {
    let p = [("comp", 8.0)];
    let mut times = Vec::new();
    for mode in ["sp", "hd", "sm", "sf"] {
        let curve = gain_curve(mode, &p, -40.0, 6.0, 1.0, 4.0, 10.0);
        let (at, back) = (1000usize, 4000usize);
        let settled = curve[back - 20];
        let rested = curve[curve.len() - 1];
        let attack = time_to_63(&curve, at, curve[at - 5], settled);
        // the release is read on the way up from the reduction of the moment the signal falls: the first
        // millisecond's value is the quiet tone through the tube still biased
        let release = time_to_63(&curve, back + 4, curve[back + 4], rested);
        println!("{mode} curve: {:?}", &curve[back - 2..back + 8]);
        println!("{mode}: settled {settled:.2} dB, attack {attack} ms, release {release} ms");
        times.push((attack, release, settled));
    }
    let [sp, hd, sm, sf] = [times[0], times[1], times[2], times[3]];
    assert!(sp.0 <= 3 && hd.0 <= 3, "fast attacks: {} {}", sp.0, hd.0);
    assert!(sf.0 >= 8 && sm.0 >= 8, "slow attacks: {} {}", sf.0, sm.0);
    assert!(sp.1 <= 60 && sf.1 <= 100, "fast releases: {} {}", sp.1, sf.1);
    assert!(hd.1 >= 300 && sm.1 >= 150, "slow releases: {} {}", hd.1, sm.1);
    assert!(hd.1 > 5 * sp.1, "HD lets go much slower than SP");
}

/// The side chain's 80 Hz high-pass: a 40 Hz tone at the level of a 1 kHz one makes much less reduction
#[test]
fn the_side_chain_ignores_the_lows() {
    let p = [("comp", 10.0)];
    let hi = gain_at("hd", &p, 1000.0, 6.0);
    let lo = gain_at("hd", &p, 40.0, 6.0);
    let hi_low = gain_at("hd", &p, 1000.0, -6.0);
    let lo_none = gain_at("hd", &[("comp", 0.0)], 40.0, 6.0);
    println!("1 kHz {hi:.2} dB, 40 Hz {lo:.2} dB, 1 kHz 12 dB lower {hi_low:.2}, 40 Hz comp 0 {lo_none:.2}");
    // (40 Hz with COMP at 0 has only the iron's and the tube's own curve: what is more is the side chain's)
    let extra = lo - lo_none;
    assert!(hi < -4.0 && extra > hi * 0.4, "{hi} {lo} {lo_none}");
    assert!((extra - hi_low).abs() < 1.0, "40 Hz is heard as a tone 12 dB lower: {extra} against {hi_low}");
}

/// LINK is permanent: a loud signal on the left alone takes the right side's gain down by the same amount, and
/// a quiet signal on the right alone takes none
#[test]
fn both_sides_share_the_gain() {
    let p = [("comp", 8.0)];
    let out = run(2, "sm", &p, 288_000, |n, ch| if ch == 0 { sine(1000.0, 6.0, n) } else { sine(1000.0, -20.0, n) });
    let left = db(tone(&out[0], 1000.0, 240_000) / lin(6.0));
    let right = db(tone(&out[1], 1000.0, 240_000) / lin(-20.0));
    let alone = run(2, "sm", &p, 288_000, |n, ch| if ch == 1 { sine(1000.0, -20.0, n) } else { 0.0 });
    let alone = db(tone(&alone[1], 1000.0, 240_000) / lin(-20.0));
    println!("left {left:.2} dB, right {right:.2} dB, right alone {alone:.2} dB");
    assert!(left < -3.0 && (left - right).abs() < 0.4, "{left} {right}");
    assert!(alone > -0.6, "{alone}");
}

/// LEFT and RIGHT are each side's input gain
#[test]
fn left_and_right_are_the_input_gains() {
    let out = run(2, "off", &[("left", 6.0), ("right", -6.0)], 96_000, |n, _| sine(1000.0, -20.0, n));
    let (l, r) = (db(tone(&out[0], 1000.0, 48_000) / lin(-20.0)), db(tone(&out[1], 1000.0, 48_000) / lin(-20.0)));
    assert!((l - 6.0).abs() < 0.3 && (r + 6.0).abs() < 0.3, "{l} {r}");
}

/// The color: a tube's, the second harmonic leads. Measured at 1 kHz with COMP 5: 0.95 % second and 0.16 % third
/// at 0 VU, 0.09 % second at -20 dB; with COMP 10 and the signal pushed, the reduction drives the tube harder
#[test]
fn it_has_the_color_of_a_tube() {
    let h = |mode: &str, comp: f64, level: f32| {
        let out = run(2, mode, &[("comp", comp)], 288_000, move |n, _| sine(1000.0, level, n));
        harmonics(&out[0], 1000.0, 240_000)
    };
    let (h2, h3) = h("sm", 5.0, 0.0);
    println!("0 VU: {h2:.4} {h3:.4}");
    assert!((0.004..0.012).contains(&h2) && h2 > 4.0 * h3, "0 VU: {h2} {h3}");
    let (q2, _) = h("sm", 5.0, -20.0);
    assert!(q2 < 0.4 * h2, "less color with less level: {q2} {h2}");
    let (p2, p3) = h("sm", 10.0, 6.0);
    println!("pushed: {p2:.4} {p3:.4}");
    assert!(p2 > 1.5 * h2 && p2 > p3, "pushed: {p2} {p3}");
}

/// The box's floor: hiss and the 60 Hz hum of the mains, the level of tube gear
#[test]
fn it_has_a_tube_boxs_floor() {
    let out = run(2, "sm", &[], 96_000, |_, _| 0.0);
    let floor = db(rms(&out[0], 48_000));
    println!("floor {floor:.2} dBFS, hum {:.2} dBFS", db(tone(&out[0], 60.0, 48_000)));
    assert!((-84.0..-79.0).contains(&floor), "{floor} dBFS");
    assert!(db(tone(&out[0], 60.0, 48_000)) > floor - 10.0 && db(tone(&out[0], 60.0, 48_000)) < -78.0);
}

/// OFF: no reduction, the signal still through the tubes and the iron (a little curve at +12 dB, flat at rest)
#[test]
fn off_is_no_reduction() {
    let rest = gain_at("off", &[("comp", 10.0)], 1000.0, 0.0);
    let hot = gain_at("off", &[("comp", 10.0)], 1000.0, 12.0);
    let (h2, _) = {
        let out = run(2, "off", &[], 288_000, |n, _| sine(1000.0, 0.0, n));
        harmonics(&out[0], 1000.0, 240_000)
    };
    println!("off: 0 VU {rest:.2} dB, +12 dB {hot:.2} dB, second {h2:.4}");
    assert!(rest.abs() < 0.15 && hot > -1.5, "{rest} {hot}");
    assert!(h2 > 0.002, "still through the tubes: {h2}");
}

/// The gate: a gentle expander far under the music. A tone at -20 dB is not touched; one at -60 dB (10 dB under the
/// threshold) is taken down about 10 dB; the most is 12 dB; it does not chatter on a level that hovers round the
/// threshold; and OFF has none
#[test]
fn the_gate_is_gentle() {
    let p = [("comp", 0.0)];
    let g = |level: f32| gain_at("sm", &p, 1000.0, level) - gain_at("off", &p, 1000.0, level);
    let (a, b, c, d) = (g(-20.0), g(-40.0), g(-60.0), g(-80.0));
    println!("gate: -20 {a:.2}, -40 {b:.2}, -60 {c:.2}, -80 {d:.2}");
    assert!(a.abs() < 0.1 && b.abs() < 0.2, "{a} {b}");
    assert!((-12.0..-8.0).contains(&c), "{c}");
    assert!((-13.0..-11.0).contains(&d), "{d}");
    // a level that swells and falls across the threshold, 4 times a second: the gate's own gain (what the unit
    // does over what OFF does to the same signal, floor and all) moves smoothly
    let track = |mode: &str| -> Vec<f32> {
        let out = run(2, mode, &p, 96_000, |n, _| {
            let swell = -50.0 + 8.0 * (n as f32 / RATE as f32 * 4.0 * std::f32::consts::TAU).sin();
            lin(swell) * (n as f32 * 1000.0 * std::f32::consts::TAU / RATE as f32).sin()
        });
        (100..out[0].len() / 48 - 3).map(|ms| db(level_at(&out[0], ms * 48 + 16))).collect()
    };
    let (on, off) = (track("sm"), track("off"));
    let gate: Vec<f32> = on.iter().zip(&off).map(|(a, b)| a - b).collect();
    let jump = gate.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let (low, high) = gate.iter().fold((0.0f32, -99.0f32), |(l, h), g| (l.min(*g), h.max(*g)));
    println!("gate across the threshold: from {low:.2} to {high:.2} dB, biggest change in 1 ms {jump:.2} dB");
    // (its follower lets go in 100 ms, so a swell of 250 ms keeps it mostly open: it dips by about 2 dB)
    assert!(low < -1.0 && high > -0.1, "the swell crosses the knee: {low} {high}");
    assert!(jump < 0.3, "{jump}");
}

/// A knob that moves in the middle of the sound makes no click: the step between samples never passes what the
/// wave itself does
#[test]
fn no_clicks_when_a_knob_moves() {
    let slope = 1.5 * std::f32::consts::TAU * 200.0 / RATE as f32;
    let cases = [("left", 12.0), ("right", -12.0), ("comp", 10.0), ("bypass", 1.0)];
    for (key, value) in cases {
        let d = &DESCRIPTOR;
        let ev = [measure::change(d, key, value, 24_000)];
        let out = run_with(2, "sm", &[("comp", 3.0)], 48_000, &ev, |n, _| sine(200.0, -6.0, n));
        let peak = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let step = out[0].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        println!("{key}: step {step:.4} of at most {:.4}", slope * peak);
        assert!(step < slope * peak, "{key}: {step} over {}", slope * peak);
    }
}

/// BYP is a relay to the dry signal, in step with the path's own delay: the dry comes out as it went in, exactly
/// LATENCY samples later
#[test]
fn bypass_gives_the_dry_signal_in_step() {
    let out = run(2, "sm", &[("bypass", 1.0), ("left", 12.0), ("comp", 10.0)], 48_000, |n, _| sine(300.0, 0.0, n));
    let mut worst = 0.0f32;
    for n in 24_000..48_000usize {
        worst = worst.max((out[0][n] - sine(300.0, 0.0, (n - LATENCY as usize) as u64)).abs());
    }
    assert!(worst < 0.002 * NOMINAL + 3e-5, "{worst}");
}

/// The delay it reports is the delay it has: the group delay between 300 and 600 Hz (the same measure
/// tests/latency_probe.rs prints; 15.9 samples)
#[test]
fn the_latency_is_the_measured_delay() {
    let phase = |x: &[f32], hz: f32| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate().skip(24_000) {
            let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
            s += f64::from(*v) * p.sin();
            c += f64::from(*v) * p.cos();
        }
        c.atan2(s)
    };
    let a = run(2, "off", &[], 48_000, |n, _| sine(300.0, -20.0, n));
    let b = run(2, "off", &[], 48_000, |n, _| sine(600.0, -20.0, n));
    let mut dp = phase(&b[0], 600.0) - phase(&a[0], 300.0);
    while dp > std::f64::consts::PI {
        dp -= std::f64::consts::TAU;
    }
    while dp < -std::f64::consts::PI {
        dp += std::f64::consts::TAU;
    }
    let delay = -dp / (std::f64::consts::TAU * 300.0) * f64::from(RATE);
    println!("delay {delay:.2} samples, reported {LATENCY}");
    assert!((delay - f64::from(LATENCY)).abs() < 1.0, "{delay}");
}

/// A mono channel is one channel: LEFT is its input gain, whatever RIGHT says
#[test]
fn a_mono_channel_is_one_channel() {
    let out = run(1, "off", &[("left", 6.0), ("right", -12.0)], 96_000, |n, _| sine(1000.0, -20.0, n));
    let g = db(tone(&out[0], 1000.0, 48_000) / lin(-20.0));
    assert!((g - 6.0).abs() < 0.3, "{g}");
}

/// At the extremes nothing breaks, in each mode, on one channel or two
#[test]
fn it_holds_at_the_extremes() {
    for mode in ["off", "sp", "hd", "sm", "sf"] {
        for channels in [1, 2] {
            for (left, right, comp) in [(24.0, 24.0, 10.0), (-12.0, -12.0, 0.0), (24.0, -12.0, 10.0)] {
                let p = [("left", left), ("right", right), ("comp", comp)];
                let out = run(channels, mode, &p, 48_000, |n, ch| sine(if ch == 0 { 80.0 } else { 7000.0 }, 20.0, n));
                assert!(sane(&out), "{mode}, {channels} channels, {p:?}");
            }
        }
    }
}
