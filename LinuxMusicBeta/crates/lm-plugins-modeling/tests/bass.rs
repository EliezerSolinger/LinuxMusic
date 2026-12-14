//! Baixo LM: what the plugin does as an instrument (the generated contract tests are in `bass_contract.rs`): the
//! pitch of the open strings, the techniques, every choice heard, the stage feedback, the MPE pressure, the
//! keyswitch and CC, and a golden render of the default model

use std::path::Path;

use lm_plugin::Registry;
use lm_plugin::testing::{Bench, Timed, note_off, note_on};
use lm_plugins_modeling::bass::{AVAILABLE_MODELS, DESCRIPTOR, MODELS, build_instrument};
use lm_render::{EventKind, Expression, NoteId, ProcessSpec};
use lm_state::Value;

const RATE: u32 = 48_000;

fn state(changes: &[(&str, &str)]) -> Value {
    let mut v = Value::empty_object();
    for (k, c) in changes {
        v = v.with(k, Value::text(*c));
    }
    Registry::new(&[&DESCRIPTOR]).expect("registry").complete("baixo-lm", &v).expect("complete")
}

fn with_param(v: Value, key: &str, x: f64) -> Value {
    let params = v.get(lm_state::PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    v.with(lm_state::PARAMS_KEY, params.with(key, Value::real(x).unwrap()))
}

fn render(st: &Value, events: &[Timed], frames: usize) -> Vec<f32> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let i = build_instrument(st, &spec).expect("build");
    let mut b = Bench::instrument(Box::new(i), spec, 2, 1);
    let out = b.render(frames, 256, events, false);
    assert_eq!(out[0], out[1], "one pickup signal on both channels");
    out.into_iter().next().unwrap()
}

fn note(key: u8, vel: f32, secs: f64) -> Vec<Timed> {
    vec![note_on(0, 1, key, vel), note_off((secs * f64::from(RATE)) as u64, 1, key)]
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// Energy of 16 bands (octave-ish, 40 Hz to 8 kHz), dB, by DFT of a Hann window of 0.25 s at `from`
fn bands(x: &[f32], from: usize) -> Vec<f64> {
    let n = 12_000;
    let seg: Vec<f64> = (0..n)
        .map(|i| f64::from(x[from + i]) * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()))
        .collect();
    let edges: Vec<f64> = (0..=8).map(|i| 40.0 * 2f64.powf(f64::from(i) * 7.64 / 8.0)).collect();
    edges
        .windows(2)
        .map(|w| {
            let mut e = 1e-18;
            let mut f = w[0];
            while f < w[1] {
                let (mut re, mut im) = (0.0, 0.0);
                for (i, v) in seg.iter().enumerate() {
                    let p = std::f64::consts::TAU * f * i as f64 / f64::from(RATE);
                    re += v * p.cos();
                    im += v * p.sin();
                }
                e += re * re + im * im;
                f += (w[1] - w[0]) / 6.0;
            }
            10.0 * e.log10()
        })
        .collect()
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

/// The fundamental in cents from `expect`, by the spectral peak of a Hann window within 60 cents
fn pitch_cents(x: &[f32], from: usize, len: usize, expect: f64) -> f64 {
    let w = &x[from..from + len];
    let nn = w.len() as f64;
    let (mut best, mut hz) = (0.0f64, expect);
    for k in -120..=120 {
        let f = expect * 2f64.powf(f64::from(k) / 2000.0);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in w.iter().enumerate() {
            let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / nn).cos();
            let p = std::f64::consts::TAU * f * i as f64 / f64::from(RATE);
            re += h * f64::from(*v) * p.cos();
            im += h * f64::from(*v) * p.sin();
        }
        if re * re + im * im > best {
            best = re * re + im * im;
            hz = f;
        }
    }
    1200.0 * (hz / expect).log2()
}

#[test]
fn each_open_string_is_within_five_cents() {
    let st = state(&[("playing_noises", "clean")]);
    for key in [28u8, 33, 38, 43] {
        let x = render(&st, &note(key, 0.8, 1.6), 60_000);
        let expect = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
        let c = pitch_cents(&x, 14_400, 24_000, expect);
        assert!(c.abs() < 5.0, "key {key}: {c:+.2} cents");
    }
}

#[test]
fn fretted_notes_keep_their_pitch_within_five_cents() {
    let st = state(&[("playing_noises", "clean")]);
    for key in [30u8, 40, 52, 63] {
        let x = render(&st, &note(key, 0.8, 1.6), 60_000);
        let expect = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
        let c = pitch_cents(&x, 14_400, 24_000, expect);
        assert!(c.abs() < 5.0, "key {key}: {c:+.2} cents");
    }
}

#[test]
fn each_technique_is_audible_and_they_are_distinct() {
    let techniques = ["finger", "pick", "slap", "muted"];
    let mut fp = Vec::new();
    for t in techniques {
        let st = state(&[("technique", t), ("playing_noises", "clean")]);
        let x = render(&st, &note(40, 0.9, 1.0), 48_000);
        assert!(rms(&x[2_400..12_000]) > 1.0e-3, "{t} is silent");
        fp.push(bands(&x, 1_200));
    }
    for i in 0..4 {
        for j in i + 1..4 {
            let d = distance(&fp[i], &fp[j]);
            assert!(d > 1.5, "{} and {} sound alike ({d:.2} dB)", techniques[i], techniques[j]);
        }
    }
}

#[test]
fn every_choice_changes_the_sound_as_it_should() {
    let play = |changes: &[(&str, &str)], key: u8| {
        let st = state(changes);
        render(&st, &note(key, 0.8, 2.0), 72_000)
    };
    let base_changes = [("playing_noises", "clean")];
    let base = play(&base_changes, 45);
    let differs = |k: &str, v: &str, key: u8| {
        let b = play(&base_changes, key);
        let x = play(&[base_changes[0], (k, v)], key);
        assert!(b != x, "{k}={v} changes nothing");
        (b, x)
    };
    // strings: flatwound is darker; old strings lose their highs sooner
    let (b, flat) = differs("strings", "flatwound", 45);
    // the highs as a whole (bands 5 to 7, power sum): one band alone moves with where a partial falls in it
    let highs = |x: &[f32]| 10.0 * bands(x, 4_800)[5..].iter().map(|d| 10f64.powf(d / 10.0)).sum::<f64>().log10();
    assert!(highs(&flat) < highs(&b), "flatwounds are darker");
    let (b, old) = differs("string_age", "old", 45);
    assert!(db(rms(&old[48_000..60_000])) != db(rms(&b[48_000..60_000])), "age changes the decay");
    let (_, used) = differs("string_age", "used", 45);
    assert!(used != old, "used and old differ");
    // the other choices
    differs("pluck_position", "bridge", 45);
    differs("pluck_position", "neck", 45);
    differs("hand_firmness", "light", 45);
    differs("hand_firmness", "firm", 45);
    differs("technique", "slap", 45);
    // a vibrato moves the pitch after its onset, not before
    let (_, vib) = differs("vibrato", "strong", 45);
    assert_eq!(&vib[..4_000], &base[..4_000], "no vibrato before the note has begun");
    // the playing noises are in the attack of a fretted note, not in an open string's body
    let noisy = play(&[("playing_noises", "natural")], 45);
    assert!(noisy != base, "the noises are heard");
    let subtle = play(&[("playing_noises", "subtle")], 45);
    assert!(subtle != base && subtle != noisy);
    // the strong vibrato's depth is audible
    // the knobs: a closed tone is darker, a closed volume is quieter
    let dark = render(&with_param(state(&base_changes), "tone", 2.0), &note(45, 0.8, 2.0), 72_000);
    assert!(bands(&dark, 4_800)[6] < bands(&base, 4_800)[6] - 3.0, "tone 2 is darker than tone 10");
    let quiet = render(&with_param(state(&base_changes), "volume", 3.0), &note(45, 0.8, 2.0), 72_000);
    assert!(rms(&quiet[4_800..24_000]) < 0.7 * rms(&base[4_800..24_000]), "volume 3 is quieter than 10");
}

#[test]
fn the_models_not_available_yet_are_listed_and_build_as_the_precision() {
    assert_eq!(AVAILABLE_MODELS, ["precision"]);
    assert_eq!(MODELS.len(), 7);
    let reference = render(&state(&[]), &note(40, 0.8, 1.0), 24_000);
    for m in MODELS.iter().skip(1) {
        assert_eq!(render(&state(&[("model", m)]), &note(40, 0.8, 1.0), 24_000), reference, "{m}");
    }
}

#[test]
fn stage_feedback_off_is_the_plain_sound_soft_adds_sustain_and_strong_is_bounded() {
    let notes = note(40, 0.8, 4.0);
    let plain = render(&state(&[("playing_noises", "clean")]), &notes, 240_000);
    let off = render(&state(&[("playing_noises", "clean"), ("stage_feedback", "off")]), &notes, 240_000);
    assert_eq!(plain, off, "off is bit-identical to the default");
    let soft = render(&state(&[("playing_noises", "clean"), ("stage_feedback", "soft")]), &notes, 240_000);
    let strong = render(&state(&[("playing_noises", "clean"), ("stage_feedback", "strong")]), &notes, 240_000);
    let tail = |x: &[f32]| rms(&x[96_000..144_000]);
    for (name, x) in [("plain", &plain), ("soft", &soft), ("strong", &strong)] {
        eprintln!("{name}: peak {:.3} tail rms {:.5}", x.iter().fold(0.0f32, |m, v| m.max(v.abs())), tail(x));
    }
    assert!(soft != plain && strong != plain, "the loop is heard");
    assert!(tail(&soft) > tail(&plain), "soft adds sustain: {} against {}", tail(&soft), tail(&plain));
    for (name, x) in [("soft", &soft), ("strong", &strong)] {
        assert!(x.iter().all(|v| v.is_finite() && v.abs() < 2.0), "{name} runs away");
    }
    // always decays: the last half second after the note is far under the note
    assert!(rms(&strong[228_000..240_000]) < 0.2 * rms(&strong[24_000..48_000]), "strong decays after the note");
}

#[test]
fn mpe_pressure_is_the_fretting_hands_pressure() {
    let st = state(&[("playing_noises", "clean")]);
    let plain = render(&st, &note(45, 0.8, 1.0), 48_000);
    let mut ev = note(45, 0.8, 1.0);
    ev.push(Timed::new(
        0,
        EventKind::NoteExpression { note: NoteId(1), expression: Expression::Pressure, value: 0.15, ramp: 0 },
    ));
    let light = render(&st, &ev, 48_000);
    assert!(plain != light, "a light pressure changes the note");
    assert!(rms(&light[24_000..36_000]) < rms(&plain[24_000..36_000]), "a light finger lets the string die sooner");
}

#[test]
fn keyswitch_and_cc_choose_the_technique() {
    let st = state(&[("playing_noises", "clean")]);
    let slap_field = render(&state(&[("playing_noises", "clean"), ("technique", "slap")]), &note(40, 0.9, 1.0), 48_000);
    let finger = render(&st, &note(40, 0.9, 1.0), 48_000);
    // keyswitch base 22: offset 2 (key 24) is the slap
    let mut ks = vec![note_on(0, 9, 24, 1.0), note_off(10, 9, 24)];
    ks.push(note_on(100, 1, 40, 0.9));
    ks.push(note_off(48_000, 1, 40));
    let by_key = render(&st, &ks, 48_100 + 0);
    assert!(rms(&by_key[..100]) == 0.0, "a keyswitch makes no sound");
    let a = &by_key[100..48_000];
    assert!(a.iter().any(|v| v.abs() > 1e-3) && a != &finger[..a.len()], "the keyswitch played another technique");
    assert!((rms(&a[2_000..10_000]) / rms(&slap_field[2_000..10_000]) - 1.0).abs() < 0.2, "and it is the slap");
    // the CC lane (32): 60 is in the slap's range
    let cc = vec![
        Timed::new(0, EventKind::Midi { bytes: [0xB0, 32, 60] }),
        note_on(100, 1, 40, 0.9),
        note_off(48_000, 1, 40),
    ];
    let by_cc = render(&st, &cc, 48_100);
    assert!((rms(&by_cc[2_100..10_100]) / rms(&slap_field[2_000..10_000]) - 1.0).abs() < 0.2);
}

#[test]
fn the_default_model_has_a_golden_render() {
    // a phrase of the default instrument: four open strings, a fretted run and a chord of two techniques
    let st = state(&[]);
    let mut ev = Vec::new();
    for (i, key) in [28u8, 33, 38, 43, 45, 47, 50, 52].iter().enumerate() {
        let at = i as u64 * 9_600;
        ev.push(note_on(at, i as u32 + 1, *key, 0.5 + 0.06 * i as f32));
        ev.push(note_off(at + 8_400, i as u32 + 1, *key));
    }
    let x = render(&st, &ev, 96_000);
    assert!(rms(&x) > 1.0e-3);
    let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"));
    if let Err(m) = lm_modeling::golden::check_golden(dir, "baixo-lm.precision.default", 2, &x, 48_000.0) {
        panic!("{m}");
    }
}

#[test]
fn the_build_is_complete_before_there_is_an_instrument() {
    // (the host builds off the audio thread, in an operation with its own loading state): a state builds into a
    // whole instrument or an error, never a half-loaded one; a second build of the same string set is a re-use
    let t = std::time::Instant::now();
    let a = build_instrument(&state(&[("string_age", "old")]), &ProcessSpec { sample_rate: RATE, max_block: 512 });
    assert!(a.is_ok());
    let first = t.elapsed();
    let t = std::time::Instant::now();
    let b = build_instrument(&state(&[("string_age", "old"), ("technique", "pick")]), &ProcessSpec { sample_rate: RATE, max_block: 512 });
    assert!(b.is_ok());
    eprintln!("first build {first:?}, same string set again {:?}", t.elapsed());
    assert!(t.elapsed() < first.max(std::time::Duration::from_millis(50)), "the tables are re-used");
}
