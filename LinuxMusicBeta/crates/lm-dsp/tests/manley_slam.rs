//! The Manley SLAM! against its owner's manual (rev. 4/21/11): the numbers the manual gives (the 10 ms ELOP attack for
//! 6 dB, the 2.5 s ELOP release, the 10:1 ELOP ratio, the FET's attack positions and release, the stereo link modes,
//! the 5 Hz low end, the +30 dBu maximum, the THD bound, the CLIP's soft clip, the noise from the dynamic range) and the
//! behaviour the model adds where the manual is silent (the knee, the thresholds' scale: named in the module's docs).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::manley_slam::{CLIP_RELEASE, Link, ManleySlam, ManleySlamSettings, RELEASE_MARKS, threshold_dbu};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

/// The peak (volts) of a sine of @p dbu, as dBu's sine convention: 0.7746 V RMS at 0 dBu
fn amp_units(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * 10f64.powf(dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

/// The dBu (sine convention) of a peak in units
fn dbu_of(peak_units: f64) -> f64 {
    20.0 * (peak_units * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746).log10()
}

fn sine(i: usize, f: f64, amp: f64) -> f32 {
    (amp * (TAU * f * i as f64 / RATE).sin()) as f32
}

/// A unit whose two control sections are both @p s (the factory's LEFT drives a stereo link alone)
fn unit(s: &ManleySlamSettings, channels: usize) -> ManleySlam {
    unit_link(s, Link::Stereo, channels)
}

fn unit_link(s: &ManleySlamSettings, link: Link, channels: usize) -> ManleySlam {
    let mut u = ManleySlam::new(RATE, Some(7), channels);
    u.set(&[*s, *s], link);
    u
}

/// Runs a sine of @p dbu at @p f through channel 0 for @p seconds; returns channel 0's output (units)
fn run(u: &mut ManleySlam, f: f64, dbu: f64, seconds: f64) -> Vec<f64> {
    let n = (seconds * RATE) as usize;
    let amp = if dbu.is_finite() { amp_units(dbu) } else { 0.0 };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut frame = [sine(i, f, amp)];
        u.process(&mut frame);
        out.push(f64::from(frame[0]));
    }
    out
}

/// The sine-convention dBu of the peak of @p xs (units)
fn peak_dbu(xs: &[f64]) -> f64 {
    dbu_of(xs.iter().fold(0.0f64, |m, v| m.max(v.abs())))
}

/// The harmonics' ratio (THD) of 1 kHz over an integer number of cycles of @p xs (the tail)
fn thd(xs: &[f64]) -> f64 {
    let n = xs.len();
    let fundamental = |h: f64| {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, x) in xs.iter().enumerate() {
            let p = TAU * h * 1000.0 * i as f64 / RATE;
            c += x * p.cos();
            s += x * p.sin();
        }
        2.0 * (c * c + s * s).sqrt() / n as f64
    };
    let base = fundamental(1.0);
    let harmonics: f64 = (2..=10).map(|h| fundamental(f64::from(h)).powi(2)).sum::<f64>().sqrt();
    harmonics / base
}

#[test]
fn small_signal_passes_at_unity() {
    let mut u = unit(&ManleySlamSettings::default(), 1);
    let out = run(&mut u, 1000.0, -20.0, 0.5);
    let level = peak_dbu(&out[out.len() - 4800..]);
    assert!((level + 20.0).abs() < 0.3, "unity: {level:.2} dBu for -20 dBu in");
}

#[test]
fn flat_from_20_hz_to_20_khz_and_five_hz_low_end() {
    let reference = {
        let mut u = unit(&ManleySlamSettings::default(), 1);
        peak_dbu(&run(&mut u, 1000.0, -20.0, 1.0)[24000..])
    };
    for f in [20.0, 100.0, 5000.0, 10000.0, 20000.0] {
        let mut u = unit(&ManleySlamSettings::default(), 1);
        let out = run(&mut u, f, -20.0, 1.0);
        let level = peak_dbu(&out[out.len() - 9600..]);
        assert!((level - reference).abs() < 0.3, "{f} Hz: {level:.2} dBu against {reference:.2}");
    }
    // The manual's 5 Hz low end: -3 dB at 5 Hz (the output transformer's end)
    let mut u = unit(&ManleySlamSettings::default(), 1);
    let out = run(&mut u, 5.0, -20.0, 3.0);
    let at5 = peak_dbu(&out[out.len() - 24000..]) - reference;
    assert!((at5 + 3.0).abs() < 0.8, "5 Hz: {at5:.2} dB");
}

#[test]
fn thd_below_the_manuals_bound_at_nominal_levels() {
    for dbu in [4.0, 16.0] {
        let mut u = unit(&ManleySlamSettings::default(), 1);
        let out = run(&mut u, 1000.0, dbu, 1.0);
        let t = thd(&out[out.len() - 4800..]);
        eprintln!("THD at {dbu} dBu: {:.4} %", t * 100.0);
        assert!(t < 0.0005, "THD at {dbu} dBu: {:.4} %", t * 100.0);
    }
}

#[test]
fn elop_is_ten_to_one() {
    // The threshold at knob 5 is +6 dBu; the settled reduction is 0.9 dB per dB over it (6 dB knee, centred)
    for (dbu, want) in [(16.0, 9.0), (26.0, 18.0)] {
        let mut u = unit(&ManleySlamSettings { elop_dbu: threshold_dbu(0.0), ..Default::default() }, 1);
        run(&mut u, 1000.0, dbu, 1.5);
        let gr = u.reduction_elop(0);
        eprintln!("ELOP at {dbu} dBu: {gr:.2} dB (10:1 of {:.0} dB over)", dbu - 6.0);
        assert!((gr - want).abs() < 0.6, "ELOP at {dbu} dBu: {gr:.2} dB, want {want}");
    }
}

#[test]
fn elop_six_db_in_about_ten_milliseconds() {
    let mut u = unit(&ManleySlamSettings { elop_dbu: threshold_dbu(0.0), ..Default::default() }, 1);
    run(&mut u, 1000.0, f64::NEG_INFINITY, 0.3);
    let amp = amp_units(26.0);
    let mut t6 = None;
    for i in 0..(0.1 * RATE) as usize {
        let mut frame = [sine(i, 1000.0, amp)];
        u.process(&mut frame);
        if t6.is_none() && u.reduction_elop(0) >= 6.0 {
            t6 = Some(i as f64 / RATE * 1000.0);
        }
    }
    let ms = t6.expect("6 dB never reached");
    eprintln!("ELOP 6 dB at {ms:.1} ms (manual: approx. 10 ms)");
    assert!((6.0..=14.0).contains(&ms), "{ms:.1} ms");
}

#[test]
fn elop_release_is_two_and_a_half_seconds_to_ninety_percent() {
    let mut u = unit(&ManleySlamSettings { elop_dbu: threshold_dbu(0.0), ..Default::default() }, 1);
    run(&mut u, 1000.0, 26.0, 1.5);
    let start = u.reduction_elop(0);
    assert!(start > 16.0, "settled at {start:.2} dB before the release");
    let mut t90 = None;
    for i in 0..(4.0 * RATE) as usize {
        let mut frame = [0.0f32];
        u.process(&mut frame);
        if t90.is_none() && u.reduction_elop(0) <= 0.1 * start {
            t90 = Some(i as f64 / RATE);
            break;
        }
    }
    let t = t90.expect("no recovery");
    eprintln!("ELOP release to 90 %: {t:.2} s (manual: 2.5 s)");
    assert!((t - 2.5).abs() < 0.4, "{t:.2} s");
}

#[test]
fn fet_attack_positions_order_the_first_milliseconds() {
    // ELOP out (+26), the FET at +6 dBu, a step to +28 dBu: the reduction one millisecond on
    let mut reductions = Vec::new();
    for attack in [0.0001, 0.001, 0.010] {
        let s = ManleySlamSettings { fet_dbu: threshold_dbu(0.0), fet_attack_s: attack, ..Default::default() };
        let mut u = unit(&s, 1);
        run(&mut u, 1000.0, f64::NEG_INFINITY, 0.3);
        let amp = amp_units(28.0);
        let mut at_1ms = 0.0;
        let mut settled = 0.0;
        for i in 0..(0.3 * RATE) as usize {
            let mut frame = [sine(i, 1000.0, amp)];
            u.process(&mut frame);
            if i == 48 {
                at_1ms = u.reduction_fet(0);
            }
            settled = u.reduction_fet(0);
        }
        eprintln!("FET attack {attack}: {at_1ms:.2} dB at 1 ms, {settled:.2} dB settled");
        reductions.push((at_1ms, settled));
    }
    let (vf, _) = reductions[0];
    let (m, _) = reductions[2];
    assert!(vf > 0.5 * reductions[0].1, "VF: {vf:.2} dB of {:.2} at 1 ms", reductions[0].1);
    assert!(m < 0.5 * reductions[2].1, "M: {m:.2} dB of {:.2} at 1 ms", reductions[2].1);
    assert!((reductions[0].1 - 19.5).abs() < 1.0, "FET settles at 0.975 of 20 dB: {:.2}", reductions[0].1);
}

#[test]
fn fet_release_positions_recover_in_their_time() {
    for k in [2usize, 5, 8] {
        let s = ManleySlamSettings { fet_dbu: threshold_dbu(0.0), release: k, ..Default::default() };
        let mut u = unit(&s, 1);
        run(&mut u, 1000.0, 28.0, 1.0);
        let start = u.reduction_fet(0);
        let mut t90 = None;
        for i in 0..(3.0 * RATE) as usize {
            let mut frame = [0.0f32];
            u.process(&mut frame);
            if u.reduction_fet(0) <= 0.1 * start {
                t90 = Some(i as f64 / RATE);
                break;
            }
        }
        let t = t90.expect("no recovery");
        let want = RELEASE_MARKS[k];
        eprintln!("FET release position {k}: {t:.3} s to 90 % (mark {want} s)");
        assert!((t - want).abs() < 0.25 * want + 0.005, "position {k}: {t:.3} s, want {want}");
    }
}

#[test]
fn stereo_link_modes_react_as_the_manual_describes() {
    let threshold = threshold_dbu(0.0);
    let gr = |link: Link| {
        let mut u = unit_link(&ManleySlamSettings { elop_dbu: threshold, ..Default::default() }, link, 2);
        let amp = amp_units(30.0);
        for i in 0..(1.5 * RATE) as usize {
            let mut frame = [sine(i, 1000.0, amp), 0.0];
            u.process(&mut frame);
        }
        (u.reduction_elop(0), u.reduction_elop(1))
    };
    // DUAL MONO: the loud side alone; the quiet side has none
    let (l, r) = gr(Link::DualMono);
    assert!(l > 19.0 && r < 0.1, "dual mono: {l:.2} / {r:.2}");
    // BOTH & EXT: the larger reduction on both sides
    let (l, r) = gr(Link::BothExt);
    assert!(l > 19.0 && (l - r).abs() < 0.01, "both and ext: {l:.2} / {r:.2}");
    // STEREO LINK: one detector on the sum (half the loud side): 6 dB less over the threshold
    let (l, r) = gr(Link::Stereo);
    assert!((l - r).abs() < 0.01 && (l - 16.2).abs() < 1.0, "stereo link: {l:.2} / {r:.2}");
}

#[test]
fn each_side_has_its_own_section_in_dual_mono() {
    // LEFT limits at +6 dBu, RIGHT's threshold is out: a +20 dBu pair is limited on the left only (14 dB over)
    let left = ManleySlamSettings { elop_dbu: threshold_dbu(0.0), ..Default::default() };
    let right = ManleySlamSettings::default();
    let run = |link: Link| {
        let mut u = ManleySlam::new(RATE, Some(7), 2);
        u.set(&[left, right], link);
        for i in 0..(1.0 * RATE) as usize {
            let mut frame = [sine(i, 1000.0, amp_units(20.0)), sine(i, 1000.0, amp_units(20.0))];
            u.process(&mut frame);
        }
        (u.reduction_elop(0), u.reduction_elop(1))
    };
    let (l, r) = run(Link::DualMono);
    assert!(l > 11.0 && r < 0.1, "dual mono: left {l:.2}, right {r:.2}");
    // STEREO LINK uses the LEFT section alone on the sum (6 dB less): both sides take its reduction
    let (l, r) = run(Link::Stereo);
    assert!((l - r).abs() < 0.01 && l > 5.0, "linked: {l:.2} / {r:.2}");
}

#[test]
fn limit_off_passes_the_input_and_ignores_output() {
    let s = ManleySlamSettings { limit: false, output_db: 10.0, elop_dbu: threshold_dbu(0.0), ..Default::default() };
    let mut u = unit(&s, 1);
    let out = run(&mut u, 1000.0, 4.0, 0.5);
    let level = peak_dbu(&out[out.len() - 4800..]);
    assert!((level - 4.0).abs() < 0.2, "bypass: {level:.2} dBu for +4 in");
    assert_eq!(u.reduction_elop(0), 0.0);
}

#[test]
fn input_and_output_trims_are_linear_in_decibels() {
    let s = ManleySlamSettings { input_db: 6.0, ..Default::default() };
    let mut u = unit(&s, 1);
    let level = peak_dbu(&run(&mut u, 1000.0, -20.0, 1.0)[24000..]);
    assert!((level + 14.0).abs() < 0.2, "input +6: {level:.2}");
    let s = ManleySlamSettings { output_db: -6.0, ..Default::default() };
    let mut u = unit(&s, 1);
    let level = peak_dbu(&run(&mut u, 1000.0, -20.0, 1.0)[24000..]);
    assert!((level + 26.0).abs() < 0.2, "output -6: {level:.2}");
}

#[test]
fn clip_position_is_a_soft_clip_below_eighteen_dbv() {
    let s = ManleySlamSettings { release: CLIP_RELEASE, ..Default::default() };
    let mut u = unit(&s, 1);
    let out = run(&mut u, 1000.0, 30.0, 0.5);
    let level = peak_dbu(&out[out.len() - 4800..]);
    eprintln!("CLIP at +30 dBu in: {level:.2} dBu out");
    assert!((18.0..=21.5).contains(&level), "CLIP: {level:.2} dBu");
    let mut u = unit(&s, 1);
    let level = peak_dbu(&run(&mut u, 1000.0, 10.0, 1.0)[24000..]);
    assert!((level - 10.0).abs() < 0.2, "CLIP below the knee: {level:.2} dBu");
}

#[test]
fn maximum_output_is_about_plus_thirty_dbu() {
    let s = ManleySlamSettings { limit: false, ..Default::default() };
    let mut u = unit(&s, 1);
    let out = run(&mut u, 1000.0, 30.0, 0.5);
    let level = peak_dbu(&out[out.len() - 4800..]);
    eprintln!("output at +30 dBu in: {level:.2} dBu");
    assert!((28.0..=31.0).contains(&level), "maximum: {level:.2} dBu");
}

#[test]
fn noise_floor_from_the_dynamic_range() {
    let mut u = unit(&ManleySlamSettings::default(), 1);
    let out = run(&mut u, 1000.0, f64::NEG_INFINITY, 2.0);
    let tail = &out[out.len() - 48000..];
    let rms = (tail.iter().map(|x| x * x).sum::<f64>() / tail.len() as f64).sqrt();
    let dbu = 20.0 * (rms * f64::from(VOLTS_PER_UNIT) / 0.7746).log10();
    eprintln!("noise: {dbu:.2} dBu over the full band");
    assert!((-86.5..=-83.0).contains(&dbu), "noise {dbu:.2} dBu");
}

#[test]
fn stays_finite_under_overload_and_on_every_setting() {
    for link in [Link::DualMono, Link::Stereo, Link::BothExt] {
        for release in [0usize, 5, 11] {
            let s = ManleySlamSettings {
                release,
                elop_dbu: threshold_dbu(0.0),
                fet_dbu: threshold_dbu(0.0),
                ..Default::default()
            };
            let mut u = unit_link(&s, link, 2);
            for i in 0..(0.5 * RATE) as usize {
                let mut frame = [sine(i, 97.0, 40.0), sine(i, 3100.0, 40.0)];
                u.process(&mut frame);
                assert!(frame.iter().all(|x| x.is_finite()));
            }
        }
    }
}
