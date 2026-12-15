//! The performer's gestures on the Precision's chain (`FrettedBody for PrecisionChain`, docs/lm-performer-architecture.md
//! 2.4 and 7.3): a press and a pluck are the old note-on, a lift is the old note-off, a hammer does not strike, a pull
//! plucks sideways, a slide follows its curve, the dampers silence a string, the snapshot reads the strings, and the
//! audio does not depend on where the actions cut the blocks.

use lm_modeling::control::TuningGrid;
use lm_modeling::models::precision::{Build, PrecisionChain, PrecisionGesture, Style, Technique};
use lm_modeling::{ChainOps, ChainOut, SampleRate};
use lm_performer::fretted::action::VibratoKind;
use lm_performer::fretted::action::{Damper, Pluck};
use lm_performer::fretted::body::FrettedBody;
use lm_performer::fretted::snapshot::{AUDIBLE_DB, FrettedSnapshot};
use lm_performer::vocab::{Curve, Direction, Finger};

use assert_no_alloc::{AllocDisabler, assert_no_alloc};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: f32 = 48_000.0;

fn chain() -> PrecisionChain {
    PrecisionChain::try_build(SampleRate::new(RATE), &Build::default(), &Style::default()).expect("the chain builds")
}

fn render(c: &mut PrecisionChain, n: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; n];
    c.render(&mut ChainOut { pickup: &mut out, mics: &mut [] });
    out
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// The pitch of `x` near `near_hz`, by the autocorrelation's first strong peak in a range of an octave either side
/// (a bass note's harmonics fool a zero-crossing count), refined by a parabola, Hz
fn pitch_near(x: &[f32], near_hz: f64) -> f64 {
    let fs = f64::from(RATE);
    let (lo, hi) = ((fs / (near_hz * 2.0)) as usize, (fs / (near_hz * 0.5)) as usize);
    let n = x.len().saturating_sub(hi + 1);
    assert!(n > 2 * hi, "the window is too short for {near_hz} Hz");
    let acf: Vec<f64> = (lo..=hi)
        .map(|lag| {
            let (mut num, mut e1, mut e2) = (0.0f64, 0.0f64, 0.0f64);
            for i in 0..n {
                let (a, b) = (f64::from(x[i]), f64::from(x[i + lag]));
                num += a * b;
                e1 += a * a;
                e2 += b * b;
            }
            num / (e1 * e2).sqrt().max(1e-30)
        })
        .collect();
    let best = acf.iter().cloned().fold(f64::MIN, f64::max);
    // the first local maximum within a tenth of the best (the fundamental, not a multiple of its period)
    let k = (1..acf.len() - 1)
        .find(|&k| acf[k] >= 0.9 * best && acf[k] >= acf[k - 1] && acf[k] >= acf[k + 1])
        .expect("a peak");
    let (a, b, c) = (acf[k - 1], acf[k], acf[k + 1]);
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    fs / ((lo + k) as f64 + d)
}

fn hz(key: i32) -> f64 {
    TuningGrid::EQUAL.key_hz(key)
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

fn snap(c: &PrecisionChain) -> FrettedSnapshot {
    let mut s = FrettedSnapshot::default();
    c.snapshot(&mut s);
    s
}

#[test]
fn a_press_and_a_pluck_are_the_old_note_on_and_a_lift_the_old_note_off_bit_for_bit() {
    // the migration guarantee (7.4): every technique, an open string and a fretted one, a ghost, the note's end
    let cases: [(Technique, f32, u8, usize, Stroke); 6] = [
        (Technique::Finger, 0.8, 0, 0, Stroke::Finger),
        (Technique::Finger, 0.6, 5, 1, Stroke::Finger),
        (Technique::Pick, 0.7, 3, 2, Stroke::Pick),
        (Technique::Slap, 0.9, 0, 0, Stroke::Slap),
        (Technique::Pop, 0.8, 7, 3, Stroke::Pop),
        (Technique::Muted, 0.1, 0, 2, Stroke::Dead),
    ];
    for (t, v, fret, string, stroke) in cases {
        let (mut old, mut new) = (chain(), chain());
        let key = old.layout().open[string] + i32::from(fret);
        let hzv = hz(key) as f32;
        old.damp(string, 0.0);
        old.note_on(string, hzv, &PrecisionGesture { technique: t, velocity: v, fret });
        if fret > 0 {
            new.press(string, fret, 1.0, 0);
        }
        new.pluck(string, &stroke.how(), v, new.style().pluck_position);
        let a = render(&mut old, 12_000);
        let b = render(&mut new, 12_000);
        assert_eq!(a, b, "{t:?} on string {string} fret {fret}: the note");
        old.note_off(string, 0.0);
        old.damp(string, 1.0);
        new.lift(string, 0.15, 0.0);
        let a = render(&mut old, 12_000);
        let b = render(&mut new, 12_000);
        assert_eq!(a, b, "{t:?}: the note's end");
    }
}

#[derive(Clone, Copy)]
enum Stroke {
    Finger,
    Pick,
    Slap,
    Pop,
    Dead,
}

impl Stroke {
    fn how(self) -> Pluck {
        match self {
            Stroke::Finger => Pluck::Finger { which: Finger::Index },
            Stroke::Pick => Pluck::Pick { dir: Direction::Down, angle: 0.6 },
            Stroke::Slap => Pluck::Slap,
            Stroke::Pop => Pluck::Pop,
            Stroke::Dead => Pluck::Dead,
        }
    }
}

#[test]
fn the_snapshot_reads_the_energy_of_a_ringing_string() {
    let mut c = chain();
    let s0 = snap(&c);
    assert!(s0.reported && s0.sounding() == 0, "a quiet chain reports silence");
    c.pluck(0, &Pluck::Finger { which: Finger::Index }, 0.8, 0.09);
    render(&mut c, 2_000);
    let s1 = snap(&c);
    eprintln!("energy after a v0.8 pluck: {:?}", &s1.energy_db[..4]);
    assert!((s1.energy_db[0] + 20.0).abs() < 3.0, "a note of velocity 0.8 reads about -20 dB: {}", s1.energy_db[0]);
    assert!(s1.energy_db[1] < AUDIBLE_DB, "the strings that were not plucked are silent");
    assert_eq!(s1.sounding(), 1);
    assert!(s1.ring_age[0] >= 2_000 && s1.ring_age[0] < 2_100);
    // a damper silences it
    c.mute(0, Damper::RightThumb, 1.0, 4.0);
    render(&mut c, 48_000);
    let s2 = snap(&c);
    assert!(s2.energy_db[0] < AUDIBLE_DB, "a damped string is silent after a second: {}", s2.energy_db[0]);
}

const FINGER: Pluck = Pluck::Finger { which: Finger::Index };

#[test]
fn a_hammer_re_terminates_without_striking_and_a_pull_plucks_sideways() {
    // string 1 is the A: open, then hammered to the second fret (B), then pulled back off
    let play = |act: &dyn Fn(&mut PrecisionChain)| {
        let mut c = chain();
        c.pluck(1, &FINGER, 0.8, 0.09);
        let before = render(&mut c, 3_000);
        act(&mut c);
        let after = render(&mut c, 6_000);
        (before, after)
    };
    let (before, hammered) = play(&|c| c.hammer(1, 2, 0.8));
    // the string's energy, from the snapshot (a rail's energy swings a little over a period: the mean of eight readings)
    let mean_db = |c: &mut PrecisionChain| {
        let mut e = 0.0f64;
        for _ in 0..8 {
            render(c, 256);
            e += 10f64.powf(f64::from(snap(c).energy_db[1]) / 10.0);
        }
        10.0 * (e / 8.0).log10()
    };
    let energy = |act: &dyn Fn(&mut PrecisionChain)| {
        let mut c = chain();
        c.pluck(1, &FINGER, 0.3, 0.09);
        render(&mut c, 3_000);
        let e0 = mean_db(&mut c);
        act(&mut c);
        (e0, mean_db(&mut c))
    };
    let (e0, e_hammer) = energy(&|c| c.hammer(1, 2, 0.8));
    let (_, e_pluck) = energy(&|c| {
        c.press(1, 2, 1.0, 0);
        c.pluck(1, &FINGER, 0.8, 0.09);
    });
    // (a hammer-on to a higher fret shortens the string: its energy follows the frequency, about half a dB a tone)
    assert!(e_hammer < e0 + 2.0, "a hammer-on adds no energy but the adiabatic rise: {e0} dB to {e_hammer} dB");
    assert!(e_pluck > e0 + 4.0, "a new pluck does: {e0} dB to {e_pluck} dB");
    let _ = &before;
    let want = hz(33 + 2);
    let got = pitch_near(&hammered[1_000..6_000], want);
    assert!(cents(got, want).abs() < 15.0, "the string sounds the second fret: {got} Hz, wanted {want}");
    // a pull-off from the fifth fret to the open string: its lateral pluck adds energy a plain re-termination has not
    let pulled_down = |pull: bool| {
        let mut c = chain();
        c.press(1, 5, 1.0, 0);
        c.pluck(1, &FINGER, 0.8, 0.09);
        render(&mut c, 3_000);
        let e0 = mean_db(&mut c);
        if pull {
            c.pull(1, 0, 0.8)
        } else {
            c.hammer(1, 0, 0.8)
        }
        mean_db(&mut c) - e0
    };
    let (p, h) = (pulled_down(true), pulled_down(false));
    assert!(p > h + 1.0, "the pull-off plucks: {p} dB against {h} dB for a plain re-termination");
    let render_pull_tail = || {
        let mut c = chain();
        c.press(1, 5, 1.0, 0);
        c.pluck(1, &FINGER, 0.8, 0.09);
        render(&mut c, 3_000);
        c.pull(1, 0, 0.8);
        render(&mut c, 800);
        render(&mut c, 9_000)
    };
    let open = pitch_near(&render_pull_tail(), hz(33));
    assert!(cents(open, hz(33)).abs() < 40.0, "the open A rings after the pull-off: {open}");
}

#[test]
fn a_slide_follows_its_curve_and_ends_on_the_note() {
    let slide = |curve: Curve, upto: usize| {
        let mut c = chain();
        c.press(1, 2, 1.0, 0);
        c.pluck(1, &FINGER, 0.8, 0.09);
        render(&mut c, 2_000);
        c.slide(1, 2.0, 9.0, 800.0, curve, 1.0);
        render(&mut c, upto)
    };
    // the end: the ninth fret of the A string, once the 800 ms are over
    let end = slide(Curve::EaseInOut, 38_400 + 4_000);
    let got = pitch_near(&end[end.len() - 6_000..], hz(33 + 9));
    assert!(cents(got, hz(33 + 9)).abs() < 20.0, "the slide ends on the ninth fret: {got}");
    // a third of the way in, an ease-in is still near its start and a linear move is well on
    let third = |curve| {
        let x = slide(curve, 15_000);
        pitch_near(&x[10_000..], hz(33 + 3))
    };
    let (ease, linear) = (third(Curve::EaseIn), third(Curve::Linear));
    assert!(linear > ease * 1.04, "linear {linear} Hz, ease-in {ease} Hz at a third of the time");
    assert!(ease > hz(33 + 2) * 0.97 && linear < hz(33 + 9) * 1.03);
}

#[test]
fn a_down_stroke_and_an_up_stroke_push_the_string_opposite_ways() {
    let stroke = |dir| {
        let mut c = chain();
        c.pluck(2, &Pluck::Pick { dir, angle: 0.6 }, 0.7, 0.09);
        render(&mut c, 4_000)
    };
    let (d, u) = (stroke(Direction::Down), stroke(Direction::Up));
    let dot: f64 = d.iter().zip(&u).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum();
    assert!(dot < 0.0, "the up-stroke is the down-stroke mirrored");
    assert!(rms(&u) < rms(&d) && rms(&u) > 0.6 * rms(&d), "and a little softer: {} against {}", rms(&u), rms(&d));
}

#[test]
fn the_palm_and_the_dampers_shorten_the_note() {
    let ring = |palm: bool, mute_at: Option<usize>| {
        let mut c = chain();
        if palm {
            c.mute(0, Damper::RightPalm, 1.0, 0.0);
        }
        c.pluck(0, &FINGER, 0.8, 0.09);
        let a = render(&mut c, mute_at.unwrap_or(9_000));
        if mute_at.is_some() {
            c.mute(0, Damper::RightThumb, 1.0, 4.0);
        }
        let b = render(&mut c, 24_000);
        (a, b)
    };
    let (_, open) = ring(false, None);
    let (_, palm) = ring(true, None);
    assert!(rms(&palm[12_000..]) < 0.5 * rms(&open[12_000..]), "a palm-muted note dies sooner");
    let (_, damped) = ring(false, Some(9_000));
    assert!(rms(&damped[12_000..]) < 0.1 * rms(&open[12_000..]), "a damper stops the string");
    // the next pluck frees the string
    let mut c = chain();
    c.pluck(0, &FINGER, 0.8, 0.09);
    render(&mut c, 3_000);
    c.mute(0, Damper::RightThumb, 1.0, 0.0);
    render(&mut c, 3_000);
    c.pluck(0, &FINGER, 0.8, 0.09);
    let again = render(&mut c, 6_000);
    assert!(rms(&again) > 0.5 * rms(&open[..6_000]), "a plucked string is free again");
}

#[test]
fn a_tremolo_strikes_again_at_its_period() {
    let mut c = chain();
    c.set_beat(24_000.0);
    c.pluck(2, &Pluck::Tremolo { rate_per_beat: 4.0 }, 0.8, 0.09);
    // strokes every 6000 samples: three more before 21000 and none in the blocks between
    let mut resets: Vec<usize> = Vec::new();
    let mut last = 0u32;
    for k in 0..(21_000 / 64) {
        render(&mut c, 64);
        let age = snap(&c).ring_age[2];
        if age < last {
            resets.push(k * 64);
        }
        last = age;
    }
    assert_eq!(resets.len(), 3, "strokes at {resets:?}");
    for (i, at) in resets.iter().enumerate() {
        let want = 6_000 * (i + 1);
        assert!(at.abs_diff(want) <= 64, "the stroke {i} came at {at}, wanted {want}");
    }
    // the lift ends them
    c.lift(2, 0.15, 0.0);
    render(&mut c, 64);
    let a = snap(&c).ring_age[2];
    render(&mut c, 12_000);
    assert!(snap(&c).ring_age[2] >= a + 12_000, "no stroke after the lift");
}

#[test]
fn a_performed_vibrato_moves_the_pitch() {
    let swing = |vib: bool| {
        let mut c = chain();
        c.set_beat(24_000.0);
        c.press(1, 5, 1.0, 0);
        c.pluck(1, &FINGER, 0.8, 0.09);
        render(&mut c, 2_000);
        if vib {
            c.vibrato(1, VibratoKind::Bend, 1.0, 5.0, 0.0);
        }
        render(&mut c, 24_000);
        let mut p = Vec::new();
        for _ in 0..8 {
            p.push(pitch_near(&render(&mut c, 3_000), hz(38 + 5)));
        }
        let (lo, hi) = p.iter().fold((f64::MAX, 0.0f64), |(l, h), v| (l.min(*v), h.max(*v)));
        cents(hi, lo)
    };
    let (on, off) = (swing(true), swing(false));
    assert!(on > 8.0 && on > 3.0 * off, "the vibrato swings {on} cents against {off}");
}

/// Actions at fixed sample times against a chain, rendered in blocks of `block`: the render stops at every action
fn scheduled(block: usize) -> Vec<f32> {
    let mut c = chain();
    c.set_beat(24_000.0);
    let total = 60_000usize;
    // (at, what)
    type Act = Box<dyn Fn(&mut PrecisionChain)>;
    let acts: Vec<(usize, Act)> = vec![
        (
            0,
            Box::new(|c| {
                c.press(1, 3, 1.0, 0);
                c.pluck(1, &FINGER, 0.8, 0.09);
            }),
        ),
        (7_001, Box::new(|c| c.hammer(1, 5, 0.7))),
        (11_333, Box::new(|c| c.slide(1, 5.0, 9.0, 80.0, Curve::EaseInOut, 1.0))),
        (21_007, Box::new(|c| c.pull(1, 0, 0.6))),
        (24_001, Box::new(|c| c.pluck(2, &Pluck::Pick { dir: Direction::Up, angle: 0.6 }, 0.7, 0.09))),
        (30_011, Box::new(|c| c.mute(1, Damper::RightThumb, 1.0, 4.0))),
        (33_000, Box::new(|c| c.pluck(0, &Pluck::Tremolo { rate_per_beat: 4.0 }, 0.8, 0.09))),
        (45_555, Box::new(|c| c.lift(0, 0.15, 12.0))),
        (46_000, Box::new(|c| c.pluck(3, &Pluck::Dead, 0.5, 0.09))),
    ];
    let mut out = vec![0.0f32; total];
    let mut at = 0usize;
    let mut next = 0usize;
    while at < total {
        while next < acts.len() && acts[next].0 <= at {
            (acts[next].1)(&mut c);
            next += 1;
        }
        let mut end = ((at / block) + 1) * block;
        if next < acts.len() {
            end = end.min(acts[next].0);
        }
        let end = end.min(total);
        let n = end - at;
        c.render(&mut ChainOut { pickup: &mut out[at..end], mics: &mut [] });
        at += n;
    }
    out
}

#[test]
fn the_audio_does_not_depend_on_the_block_size_of_the_render_between_actions() {
    let reference = scheduled(1024);
    assert!(rms(&reference) > 1.0e-4);
    for block in [32, 64, 100, 441, 4096] {
        assert!(scheduled(block) == reference, "blocks of {block}");
    }
}

#[test]
fn the_gestures_and_the_snapshot_do_not_allocate() {
    let mut c = chain();
    let mut out = vec![0.0f32; 512];
    let mut s = FrettedSnapshot::default();
    assert_no_alloc(|| {
        c.set_beat(24_000.0);
        c.press(1, 3, 1.0, 0);
        c.pluck(1, &FINGER, 0.8, 0.09);
        c.render(&mut ChainOut { pickup: &mut out, mics: &mut [] });
        c.hammer(1, 5, 0.7);
        c.slide(1, 5.0, 9.0, 40.0, Curve::EaseOut, 1.0);
        c.vibrato(1, VibratoKind::Finger, 0.5, 5.0, 0.0);
        c.mute(2, Damper::LeftFinger, 0.5, 2.0);
        c.pluck(0, &Pluck::Tremolo { rate_per_beat: 8.0 }, 0.8, 0.09);
        for _ in 0..40 {
            c.render(&mut ChainOut { pickup: &mut out, mics: &mut [] });
            c.snapshot(&mut s);
        }
        c.pull(1, 0, 0.5);
        c.lift(1, 0.15, 0.0);
        c.pluck(3, &Pluck::Dead, 0.5, 0.09);
        c.render(&mut ChainOut { pickup: &mut out, mics: &mut [] });
    });
    assert!(out.iter().all(|v| v.is_finite()));
}
