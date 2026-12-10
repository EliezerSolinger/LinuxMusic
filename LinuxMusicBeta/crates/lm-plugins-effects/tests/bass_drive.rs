//! Bass Drive: the contract, and what the unit does (a three-band overdrive, a Linkwitz-Riley crossover that sums
//! flat, a shaper per band at eight times the rate, level compensation: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::bass_drive::DESCRIPTOR, "bassdrive");

use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::bass_drive::{DESCRIPTOR, LATENCY};
use lm_render::{EventKind, ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, residue_dbfs, rms, sane, tone};

/// What the unit hears
#[derive(Clone, Copy)]
enum Src {
    /// A sine of `hz` and `db` (re 0 VU), on both sides
    Sine(f32, f32),
    /// Two sines, each of its own level (dB re 0 VU)
    Two(f32, f32, f32, f32),
    /// A sine on the left side only
    Left(f32, f32),
    /// An impulse of 0.5 at frame 1000
    Click,
}

thread_local! {
    static SRC: Cell<Src> = const { Cell::new(Src::Click) };
}

fn amp(level: f32) -> f64 {
    f64::from(NOMINAL) * 10f64.powf(f64::from(level) / 20.0)
}

fn sine(frame: u64, hz: f32, level: f32) -> f32 {
    (amp(level) * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin()) as f32
}

fn input(frame: u64, ch: usize, _rate: u32) -> f32 {
    match SRC.with(Cell::get) {
        Src::Sine(hz, l) => sine(frame, hz, l),
        Src::Two(a, la, b, lb) => sine(frame, a, la) + sine(frame, b, lb),
        Src::Left(hz, l) => {
            if ch == 0 {
                sine(frame, hz, l)
            } else {
                0.0
            }
        }
        Src::Click => {
            if frame == 1000 {
                0.5
            } else {
                0.0
            }
        }
    }
}

type Types = [&'static str; 3];
const CLEAN: Types = ["clean", "clean", "clean"];

fn build(params: &[(&str, f64)], types: Types, channels: u16) -> (Box<dyn Processor>, ProcessSpec) {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (n, t) in types.iter().enumerate() {
        state = state.with(&format!("type{}", n + 1), Value::text(*t));
    }
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    (registry.build(DESCRIPTOR.id, &state, &cx).unwrap(), spec)
}

fn change(key: &str, value: f32, at: u64) -> Timed {
    let index = DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap();
    Timed::new(at, EventKind::Param { index: index as u32, value })
}

fn run(
    channels: u16,
    params: &[(&str, f64)],
    types: Types,
    src: Src,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SRC.with(|s| s.set(src));
    let (p, spec) = build(params, types, channels);
    Bench::effect(p, spec, usize::from(channels), 0, input).render(frames, 256, events, false)
}

/// Two channels, one second of settling then one second measured
fn go(params: &[(&str, f64)], types: Types, src: Src) -> Vec<Vec<f32>> {
    run(2, params, types, src, 96_000, &[])
}

/// A band's loudness: only that band heard
fn solo(band: usize) -> (String, f64) {
    (format!("solo{band}"), 1.0)
}

fn with<'a>(base: &'a [(&'a str, f64)], more: &'a [(&'a str, f64)]) -> Vec<(&'a str, f64)> {
    base.iter().chain(more).copied().collect()
}

fn harm(x: &[f32], hz: f32, n: u32) -> f32 {
    db(tone(x, hz * n as f32, 48_000) / tone(x, hz, 48_000).max(1e-12))
}

#[test]
fn at_zero_drive_it_is_transparent() {
    // the crossover sums flat and the oversampling's round trip is clean: with no drive, unity levels and the types
    // as they come (a tube and a transistor band), what is left of a tone besides it is the box's own floor, -100 dBFS
    let zero = [("drive2", 0.0), ("drive3", 0.0)];
    for hz in [30.0, 60.0, 100.0, 150.0, 300.0, 1000.0, 1500.0, 3000.0, 9000.0, 16_000.0] {
        let out = go(&zero, ["clean", "tube", "transistor"], Src::Sine(hz, 0.0));
        let gain = db(tone(&out[0], hz, 48_000) / NOMINAL);
        let residue = residue_dbfs(&out[0], hz, 48_000);
        assert!(gain.abs() < 0.02, "{hz} Hz: {gain} dB");
        assert!(residue < -95.0, "{hz} Hz: residue {residue} dBFS");
    }
    // at the other ends of the splits
    for (lo, hi) in [(50.0f64, 500.0f64), (400.0, 5000.0), (400.0, 500.0)] {
        let p = [("drive2", 0.0), ("drive3", 0.0), ("lowSplit", lo), ("highSplit", hi)];
        for hz in [lo as f32, (lo * hi).sqrt().round() as f32, hi as f32] {
            let out = go(&p, ["clean", "fuzz", "fuzz"], Src::Sine(hz, 0.0));
            let residue = residue_dbfs(&out[0], hz, 48_000);
            let gain = db(tone(&out[0], hz, 48_000) / NOMINAL);
            assert!(gain.abs() < 0.02 && residue < -95.0, "{lo}/{hi} at {hz} Hz: {gain} dB, residue {residue}");
        }
    }
}

/// A band's own range: the low band takes the bass, the mid band the middle, the high band the top, and each leaves
/// the others' ranges 24 dB per octave down
#[test]
fn the_bands_split_where_they_are_told_to() {
    let at = |band: usize, hz: f32| {
        let (s, v) = solo(band);
        let out = go(&[(s.as_str(), v), ("drive2", 0.0), ("drive3", 0.0)], CLEAN, Src::Sine(hz, 0.0));
        db(tone(&out[0], hz, 48_000) / NOMINAL)
    };
    // the crossover point of a Linkwitz-Riley is 6 dB down on each side
    for (band, hz) in [(1, 150.0), (2, 150.0), (2, 1500.0), (3, 1500.0)] {
        let g = at(band, hz);
        assert!((g + 6.0).abs() < 0.3, "band {band} at {hz}: {g}");
    }
    assert!(at(1, 40.0).abs() < 0.3 && at(1, 600.0) < -40.0);
    assert!(at(2, 470.0).abs() < 0.3 && at(2, 40.0) < -40.0 && at(2, 8000.0) < -40.0);
    assert!(at(3, 9000.0).abs() < 0.3 && at(3, 400.0) < -40.0);
}

/// Each type's signature at a moderate drive: a tube's second harmonic leads, a transistor's third, a fuzz's are all
/// odd and many
#[test]
fn each_type_has_its_harmonic() {
    let hz = 300.0;
    let sig = |kind: &'static str, d: f64| {
        let types = ["clean", kind, "clean"];
        go(&[("drive2", d), ("solo2", 1.0)], types, Src::Sine(hz, 0.0))
    };
    let tube = sig("tube", 6.0);
    let (h2, h3) = (harm(&tube[0], hz, 2), harm(&tube[0], hz, 3));
    assert!(h2 > h3 + 10.0 && h2 > -20.0 && h2 < -10.0, "tube: 2nd {h2}, 3rd {h3} dB");
    let tube = sig("tube", 12.0);
    let (h2, h3) = (harm(&tube[0], hz, 2), harm(&tube[0], hz, 3));
    assert!(h2 > h3 + 2.0, "tube at 12 dB: 2nd {h2}, 3rd {h3} dB");

    let tr = sig("transistor", 12.0);
    let (h2, h3) = (harm(&tr[0], hz, 2), harm(&tr[0], hz, 3));
    assert!(h3 > -20.0 && h2 < h3 - 60.0, "transistor: 2nd {h2}, 3rd {h3} dB");

    let fz = sig("fuzz", 24.0);
    let odd: Vec<f32> = [3, 5, 7, 9].iter().map(|n| harm(&fz[0], hz, *n)).collect();
    let even: Vec<f32> = [2, 4, 6, 8].iter().map(|n| harm(&fz[0], hz, *n)).collect();
    assert!(odd.iter().all(|h| *h > -22.0), "fuzz odd harmonics {odd:?}");
    assert!(even.iter().all(|h| *h < -60.0), "fuzz even harmonics {even:?}");
    // square-ish: the harmonics fall off slowly (a square's 9th is -19 dB)
    assert!(odd[3] > odd[0] - 14.0, "{odd:?}");
}

/// The dirt is on the mids and highs only: a 60 Hz tone in the clean low band keeps its purity beside a 2 kHz one
/// that a hard-driven band is clipping, and the 2 kHz one is dirty
#[test]
fn the_low_band_stays_clean_while_the_high_is_driven() {
    let p = [("drive3", 30.0)];
    let out = go(&p, ["clean", "clean", "transistor"], Src::Two(60.0, 0.0, 2000.0, 0.0));
    let x = &out[0];
    let (h2, h3, h4) = (harm(x, 60.0, 2), harm(x, 60.0, 3), harm(x, 60.0, 4));
    assert!(h2 < -80.0 && h3 < -80.0 && h4 < -80.0, "60 Hz: {h2} {h3} {h4}");
    let (c3, c5) = (harm(x, 2000.0, 3), harm(x, 2000.0, 5));
    assert!(c3 > -20.0 && c5 > -30.0, "2 kHz: 3rd {c3}, 5th {c5}");
    // the 60 Hz tone itself is where it was (the clean band is level 0 dB; the other band's 60 Hz share is nil)
    let g = db(tone(x, 60.0, 48_000) / NOMINAL);
    assert!(g.abs() < 0.2, "{g}");
}

/// Level compensation: whatever the drive, type and level in, the band's loudness stays within a decibel of its
/// clean level, in each band, with the tone in the middle of it
#[test]
fn drive_changes_the_colour_not_the_volume() {
    let mut worst = 0.0f32;
    for (band, hz) in [(1usize, 60.0f32), (2, 470.0), (3, 4000.0)] {
        for kind in ["tube", "transistor", "fuzz"] {
            let mut types = CLEAN;
            types[band - 1] = kind;
            for d in [3.0, 6.0, 12.0, 20.0, 30.0, 40.0] {
                for lvl in [-12.0f32, 0.0, 6.0] {
                    let (s, v) = solo(band);
                    let dk = format!("drive{band}");
                    let out = go(&[(s.as_str(), v), (dk.as_str(), d)], types, Src::Sine(hz, lvl));
                    let clean = go(&[(s.as_str(), v), (dk.as_str(), 0.0)], types, Src::Sine(hz, lvl));
                    let g = db(rms(&out[0], 48_000) / rms(&clean[0], 48_000));
                    worst = worst.max(g.abs());
                    assert!(g.abs() < 1.0, "band {band} {kind} drive {d} at {lvl} dB: {g} dB");
                }
            }
        }
    }
    println!("level compensation: worst {worst} dB");
}

/// A mix of notes, not a tone: the compensation holds for a signal of two tones and a decaying burst too
#[test]
fn the_compensation_holds_for_a_mix() {
    let types = ["clean", "tube", "fuzz"];
    let drive = [("drive2", 24.0), ("drive3", 30.0)];
    let off = [("drive2", 0.0), ("drive3", 0.0)];
    let a = go(&drive, types, Src::Two(330.0, -6.0, 3300.0, -14.0));
    let b = go(&off, types, Src::Two(330.0, -6.0, 3300.0, -14.0));
    let g = db(rms(&a[0], 48_000) / rms(&b[0], 48_000));
    assert!(g.abs() < 1.0, "{g} dB");
}

/// Anti-aliasing: eight times the rate. A 5 kHz tone driven 40 dB into a transistor or a fuzz band: its 3rd harmonic is
/// at 15 kHz, its 5th at 25 kHz (folds to 23 kHz, inside the oversampling filters' transition: no remedy but a higher
/// rate), and every other bin where a folded harmonic could fall is far down
#[test]
fn the_shapers_do_not_alias() {
    for (kind, limit) in [("transistor", -40.0), ("fuzz", -36.0)] {
        let out = go(&[("drive3", 40.0), ("solo3", 1.0)], ["clean", "clean", kind], Src::Sine(5000.0, 0.0));
        let f = tone(&out[0], 5000.0, 48_000);
        // folded 7th (35 kHz -> 13 kHz), 9th (45 -> 3), 11th (55 -> 7), 13th (65 -> 17), and others
        for hz in [13_000.0, 3000.0, 7000.0, 17_000.0, 11_000.0, 1000.0, 9000.0, 21_000.0] {
            let a = db(tone(&out[0], hz, 48_000) / f);
            assert!(a < limit, "{kind}: alias at {hz} Hz is {a} dB");
        }
    }
}

/// LOW TIGHT sums the low band to mono: a 40 Hz tone on the left side only comes out on both sides, equal (to two
/// percent: the mid band's 24 dB/octave skirt leaves a -46 dB share of it on its own side), each the mean (half), and
/// the high band is not touched
#[test]
fn low_tight_sums_the_low_band_to_mono() {
    let p = [("lowTight", 1.0), ("tightAmount", 0.0), ("drive2", 0.0), ("drive3", 0.0)];
    let out = go(&p, CLEAN, Src::Left(40.0, 0.0));
    let (l, r) = (tone(&out[0], 40.0, 48_000), tone(&out[1], 40.0, 48_000));
    assert!((l - r).abs() < 0.02 * l && (db(l / NOMINAL) + 6.02).abs() < 0.15, "{l} {r}");
    // off: the sides stay apart
    let out = go(&[("drive2", 0.0), ("drive3", 0.0)], CLEAN, Src::Left(40.0, 0.0));
    assert!(tone(&out[1], 40.0, 48_000) < 1e-4 && (db(tone(&out[0], 40.0, 48_000) / NOMINAL)).abs() < 0.05);
    // the highs on one side stay on that side
    let out = go(&p, CLEAN, Src::Left(5000.0, 0.0));
    assert!(tone(&out[1], 5000.0, 48_000) < 1e-4 && (db(tone(&out[0], 5000.0, 48_000) / NOMINAL)).abs() < 0.05);
    // a centred bass is not changed by the sum
    let out = go(&p, CLEAN, Src::Sine(40.0, 0.0));
    assert!((db(tone(&out[0], 40.0, 48_000) / NOMINAL)).abs() < 0.05);
}

/// ... and compresses it gently: the amount sets how much of a loud bass note is taken down, a few decibels at the
/// most, and a quiet one is left alone
#[test]
fn low_tight_compresses_gently() {
    let at = |amount: f64, level: f32| {
        let p = [("lowTight", 1.0), ("tightAmount", amount), ("drive2", 0.0), ("drive3", 0.0)];
        let out = go(&p, CLEAN, Src::Sine(60.0, level));
        db(tone(&out[0], 60.0, 48_000) / (NOMINAL * 10f32.powf(level / 20.0)))
    };
    let (none, half, full) = (at(0.0, 6.0), at(50.0, 6.0), at(100.0, 6.0));
    println!("low tight at +6 dB: {none} {half} {full}");
    assert!(none.abs() < 0.05, "{none}");
    assert!(half < -1.0 && half > full && full > -9.0, "{half} {full}");
    assert!(at(100.0, -24.0).abs() < 0.3, "a quiet note: {}", at(100.0, -24.0));
}

/// Tone is a tilt around the band's middle: up brightens (the top of the band up, the bottom down), down darkens,
/// the middle stays put
#[test]
fn tone_tilts_the_band() {
    // (against the same tone with TONE in the middle: the band's own skirts are in both)
    let at = |tone_pct: f64, hz: f32| {
        let level = |t: f64| {
            let out = go(&[("solo2", 1.0), ("tone2", t), ("drive2", 0.0), ("drive3", 0.0)], CLEAN, Src::Sine(hz, 0.0));
            db(tone(&out[0], hz, 48_000) / NOMINAL)
        };
        level(tone_pct) - level(0.0)
    };
    let (lo_up, hi_up, mid_up) = (at(100.0, 160.0), at(100.0, 1400.0), at(100.0, 470.0));
    let (lo_dn, hi_dn) = (at(-100.0, 160.0), at(-100.0, 1400.0));
    println!("tilt: {lo_up} {mid_up} {hi_up} / {lo_dn} {hi_dn}");
    assert!(hi_up > 2.5 && lo_up < -2.5 && mid_up.abs() < 0.8, "{lo_up} {mid_up} {hi_up}");
    assert!(hi_dn < -2.5 && lo_dn > 2.5, "{lo_dn} {hi_dn}");
}

/// Level, mute, solo, blend and output do what they say
#[test]
fn level_mute_solo_blend_output() {
    let z = [("drive2", 0.0), ("drive3", 0.0)];
    let g = |extra: &[(&str, f64)], hz: f32| {
        let out = go(&with(&z, extra), CLEAN, Src::Sine(hz, 0.0));
        db(tone(&out[0], hz, 48_000) / NOMINAL)
    };
    // level: the band alone, -24 to +12
    assert!((g(&[("level3", 12.0), ("solo3", 1.0)], 9000.0) - 12.0).abs() < 0.1);
    assert!((g(&[("level3", -24.0), ("solo3", 1.0)], 9000.0) + 24.0).abs() < 0.1);
    // output
    assert!((g(&[("output", -6.0)], 1000.0) + 6.0).abs() < 0.1);
    // mute: the band is gone from the sum (a 9 kHz tone is all band 3), solo: only that band
    assert!(g(&[("mute3", 1.0)], 9000.0) < -55.0);
    assert!(g(&[("solo1", 1.0)], 9000.0) < -55.0);
    assert!(g(&[("solo1", 1.0), ("solo3", 1.0)], 9000.0).abs() < 0.1);
    assert!(g(&[("solo3", 1.0), ("mute3", 1.0)], 9000.0) < -55.0, "mute beats solo");
    // blend: dry is the clean sum, so with the drive at nothing the blend changes nothing; with the drive on, 0 % is
    // the clean tone and 100 % the driven one
    let hard = [("drive3", 40.0), ("solo3", 0.0)];
    let types = ["clean", "clean", "fuzz"];
    let dry = go(&with(&hard, &[("blend", 0.0)]), types, Src::Sine(5000.0, 0.0));
    let wet = go(&with(&hard, &[("blend", 100.0)]), types, Src::Sine(5000.0, 0.0));
    let half = go(&with(&hard, &[("blend", 50.0)]), types, Src::Sine(5000.0, 0.0));
    assert!(harm(&dry[0], 5000.0, 3) < -90.0 && harm(&wet[0], 5000.0, 3) > -12.0);
    let (a, b, c) = (harm(&dry[0], 5000.0, 3), harm(&wet[0], 5000.0, 3), harm(&half[0], 5000.0, 3));
    // at half the dirt is 6 dB under the wet's own (its 3rd harmonic is half, the tone about 0.5 + 0.5)
    assert!(c < b - 4.0 && c > b - 9.0 && a < c, "{a} {b} {c}");
}

/// No click on any control move: the largest step of the output around a change of each knob, from one end of its
/// range to the other and back, is no bigger than the largest step the signal itself makes before or after
#[test]
fn no_control_clicks() {
    let types = ["fuzz", "tube", "transistor"];
    let src = Src::Two(110.0, -12.0, 700.0, -12.0);
    let params = DESCRIPTOR.schema().params.iter().map(|p| (p.key, p.min as f32, p.max as f32)).collect::<Vec<_>>();
    let mut worst = 0.0f32;
    for (key, min, max) in params {
        for (from, to) in [(min, max), (max, min)] {
            let events = [change(key, to, 48_000)];
            let out = run(
                2,
                &[(key, f64::from(from)), ("drive1", 20.0), ("drive2", 20.0), ("drive3", 20.0)],
                types,
                src,
                96_000,
                &events,
            );
            let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            let (before, after, at) = (step(40_000, 47_990), step(80_000, 95_990), step(48_000, 52_000));
            let allowed = before.max(after) * 4.0 + 1e-4;
            worst = worst.max(at / before.max(after));
            assert!(at <= allowed, "{key} {from} -> {to}: step {at}, signal's own {before} / {after}");
        }
    }
    println!("largest step around a control move, against the signal's own: {worst}x");
}

/// A change of type (a rebuild that adopts the old sound) crossfades: no step in the output at the switch
#[test]
fn a_change_of_type_does_not_click() {
    let src = Src::Sine(300.0, -6.0);
    SRC.with(|s| s.set(src));
    let p = [("drive2", 24.0), ("drive3", 24.0)];
    for (a, b) in [("tube", "fuzz"), ("fuzz", "clean"), ("clean", "transistor"), ("transistor", "tube")] {
        let (first, spec) = build(&p, ["clean", a, "clean"], 2);
        let mut bench = Bench::effect(first, spec, 2, 0, input);
        let mut out = bench.render(48_000, 256, &[], false);
        let (second, _) = build(&p, ["clean", b, "clean"], 2);
        let (adopted, _old) = bench.replace(second, false);
        assert_eq!(adopted, lm_render::Adopted::Yes);
        let more = bench.render(48_000, 256, &[], false);
        out[0].extend_from_slice(&more[0]);
        let step = |x: usize, y: usize| out[0][x..y].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let (before, after, at) = (step(40_000, 47_990), step(90_000, 95_990), step(47_990, 52_000));
        assert!(at <= before.max(after) * 2.5 + 1e-4, "{a} -> {b}: step {at} against {before} / {after}");
    }
}

/// The delay it reports is the delay it has: a click comes out at its latency (at the defaults of the high end the
/// click's peak is where the oversampling and the all-pass leave it)
#[test]
fn the_latency_is_where_a_click_comes_out() {
    let out = run(2, &[("drive2", 0.0), ("drive3", 0.0)], CLEAN, Src::Click, 4000, &[]);
    let peak = out[0].iter().enumerate().fold((0, 0.0f32), |a, (i, v)| if v.abs() > a.1 { (i, v.abs()) } else { a }).0;
    assert_eq!(peak - 1000, LATENCY as usize);
    let (p, _) = build(&[], CLEAN, 2);
    assert_eq!(p.latency(), LATENCY);
}

/// The reported latency holds at the other splits too: the click's peak comes out at LATENCY wherever the crossover is
#[test]
fn the_latency_holds_at_every_split() {
    for (lo, hi) in [(50.0, 500.0), (400.0, 5000.0), (50.0, 5000.0), (400.0, 600.0), (150.0, 1500.0)] {
        let p = [("drive2", 0.0), ("drive3", 0.0), ("lowSplit", lo), ("highSplit", hi)];
        let out = run(2, &p, CLEAN, Src::Click, 4000, &[]);
        let peak = out[0].iter().enumerate().fold((0, 0.0f32), |a, (i, v)| if v.abs() > a.1 { (i, v.abs()) } else { a }).0;
        println!("split {lo}/{hi}: click peak at {}", peak as i64 - 1000);
        assert!((peak as i64 - 1000 - LATENCY as i64).abs() <= 1, "split {lo}/{hi}");
    }
}

/// A mono channel is one channel: the same sound as the left side of a stereo one fed the same, in one channel
#[test]
fn a_mono_channel_is_one_channel() {
    let p = [("lowTight", 1.0)];
    let types = ["clean", "tube", "fuzz"];
    let mono = run(1, &p, types, Src::Sine(200.0, -6.0), 48_000, &[]);
    let stereo = run(2, &p, types, Src::Sine(200.0, -6.0), 48_000, &[]);
    assert_eq!(mono.len(), 1);
    let worst = mono[0].iter().zip(&stereo[0]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    // (the floor's hiss is each side's own: the mono channel's output is the mean of two of it)
    assert!(worst < 5e-5, "{worst}");
}

/// At the extremes nothing breaks: every knob at its limit, a signal 20 dB over 0 VU, every type, on one channel or two
#[test]
fn it_holds_at_the_extremes() {
    let max = [
        ("drive1", 40.0),
        ("drive2", 40.0),
        ("drive3", 40.0),
        ("level1", 12.0),
        ("level2", 12.0),
        ("level3", 12.0),
        ("tone1", 100.0),
        ("tone2", -100.0),
        ("tone3", 100.0),
        ("output", 12.0),
        ("lowTight", 1.0),
        ("tightAmount", 100.0),
        ("lowSplit", 400.0),
        ("highSplit", 500.0),
    ];
    for types in [["fuzz", "fuzz", "fuzz"], ["tube", "transistor", "tube"], CLEAN] {
        for channels in [1, 2] {
            for src in [Src::Sine(80.0, 20.0), Src::Sine(6000.0, 20.0), Src::Two(50.0, 20.0, 12_000.0, 20.0)] {
                let out = run(channels, &max, types, src, 48_000, &[]);
                assert!(sane(&out), "{types:?}, {channels} channels");
                // the op-amp stage holds the output to its rails
                assert!(out.iter().flatten().all(|v| v.abs() < 2.1));
            }
        }
    }
    // silence in, silence out (the floor only)
    let out = run(
        2,
        &[("drive2", 40.0), ("drive3", 40.0), ("lowTight", 1.0)],
        ["tube", "tube", "fuzz"],
        Src::Sine(0.0, 0.0),
        96_000,
        &[],
    );
    assert!(db(rms(&out[0], 48_000)) < -96.0, "{}", db(rms(&out[0], 48_000)));
    // a non-finite value from the host does not stay in the unit
    let (p, spec) = build(&[], ["clean", "tube", "fuzz"], 2);
    fn poisoned(frame: u64, _ch: usize, _rate: u32) -> f32 {
        if frame == 100 { f32::NAN } else { 0.1 * (frame as f32 * 0.05).sin() }
    }
    let out = Bench::effect(p, spec, 2, 0, poisoned).render(9600, 256, &[], false);
    assert!(sane(&out));
}
