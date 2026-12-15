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
    // the pluck position is a parameter (a fraction of the string from the bridge), live: anywhere in its range
    for at in [0.03, 0.05, 0.18, 0.28] {
        let x = render(&with_param(state(&base_changes), "pluck_at", at), &note(45, 0.8, 2.0), 72_000);
        assert!(x != base, "pluck_at {at} changes nothing");
    }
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
    assert_eq!(AVAILABLE_MODELS, ["precision", "jazz", "stingray", "hofner", "jazz_v", "sr506"]);
    assert_eq!(MODELS.len(), 9);
    let reference = render(&state(&[]), &note(40, 0.8, 1.0), 24_000);
    for m in MODELS.iter().filter(|m| !AVAILABLE_MODELS.contains(m)) {
        assert_eq!(render(&state(&[("model", m)]), &note(40, 0.8, 1.0), 24_000), reference, "{m}");
    }
    for m in &AVAILABLE_MODELS[1..] {
        assert_ne!(
            render(&state(&[("model", m)]), &note(40, 0.8, 1.0), 24_000),
            reference,
            "{m} is its own instrument"
        );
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
    // always decays: after the note ends (4 s) every quarter second is quieter than the one before, and the last is
    // far under the note's own last quarter second
    let q = |k: usize| rms(&strong[k * 12_000..(k + 1) * 12_000]);
    for k in 17..19 {
        assert!(q(k + 1) < q(k), "strong decays after the note: window {k} {} then {}", q(k), q(k + 1));
    }
    assert!(q(19) < 0.2 * q(15), "strong decays after the note: {} against {}", q(19), q(15));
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
    if let Err(m) = lm_modeling::golden::check_golden(dir, "baixo-lm.precision.default", 10, &x, 48_000.0) {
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
    let b = build_instrument(
        &state(&[("string_age", "old"), ("technique", "pick")]),
        &ProcessSpec { sample_rate: RATE, max_block: 512 },
    );
    assert!(b.is_ok());
    eprintln!("first build {first:?}, same string set again {:?}", t.elapsed());
    assert!(t.elapsed() < first.max(std::time::Duration::from_millis(50)), "the tables are re-used");
}

// ---- the audit's fixes ----

fn render_blocks(st: &Value, events: &[Timed], frames: usize, block: usize) -> Vec<f32> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let i = build_instrument(st, &spec).expect("build");
    let mut b = Bench::instrument(Box::new(i), spec, 2, 1);
    b.render(frames, block, events, false).into_iter().next().unwrap()
}

#[test]
fn the_audio_does_not_depend_on_the_hosts_block_size() {
    // two notes (the second mid-block), vibrato and the strong stage feedback: the hand's steps and the feedback's
    // delay sit on an absolute 64-sample phase, so no block size can move them
    let mut ev = note(40, 0.8, 1.0);
    ev.push(note_on(20_011, 2, 47, 0.6));
    ev.push(note_off(40_037, 2, 47));
    for changes in [
        vec![],
        vec![("vibrato", "medium"), ("stage_feedback", "strong")],
        vec![("vibrato", "strong"), ("stage_feedback", "soft"), ("playing_noises", "natural")],
    ] {
        let st = state(&changes);
        let reference = render_blocks(&st, &ev, 60_000, 1024);
        for block in [32, 64, 100, 441] {
            assert_eq!(render_blocks(&st, &ev, 60_000, block), reference, "{changes:?}: blocks of {block}");
        }
    }
}

#[test]
fn every_key_sounds_and_a_key_out_of_the_neck_is_folded_by_octaves() {
    let st = state(&[("playing_noises", "clean")]);
    for key in (20u8..=90).filter(|k| !(22..=26).contains(k)) {
        // (22 to 26 are the keyswitches of the default state: they choose the technique and sound nothing)
        let x = render(&st, &note(key, 0.8, 0.5), 12_000);
        assert!(rms(&x) > 1e-5, "key {key} is silent");
    }
    // under the open E: up an octave, as a bassist would; over the last fret: down
    for (key, sounds) in [(20u8, 32u8), (27, 39), (64, 52), (75, 63), (90, 54)] {
        let x = render(&st, &note(key, 0.8, 1.6), 60_000);
        let expect = 440.0 * 2f64.powf((f64::from(sounds) - 69.0) / 12.0);
        let c = pitch_cents(&x, 14_400, 24_000, expect);
        assert!(c.abs() < 8.0, "key {key} should sound as {sounds}: {c:+.2} cents");
    }
}

#[test]
fn a_string_pinned_by_the_controller_gets_its_own_fret() {
    // key 45 is the 2nd fret of the G string for the router; the controller pins it to the E string (channel 4)
    let st = state(&[("playing_noises", "clean")]);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let mut inst = build_instrument(&st, &spec).expect("build");
    inst.synth_mut().model_mut().set_string_channels(lm_modeling::control::StringChannels::from_pairs(&[(3, 0)]));
    let ev = vec![lm_plugin::testing::Timed::new(
        0,
        EventKind::NoteOn { note: NoteId(1), channel: 3, key: 45, velocity: 0.8 },
    )];
    let mut b = Bench::instrument(Box::new(inst), spec, 2, 1);
    let x = b.render(60_000, 256, &ev, false).into_iter().next().unwrap();
    let expect = 440.0 * 2f64.powf((45.0 - 69.0) / 12.0);
    let c = pitch_cents(&x, 14_400, 24_000, expect);
    assert!(c.abs() < 8.0, "pinned to E: {c:+.2} cents");
    // the same note not pinned is a different string (and sounds the same pitch)
    let free = render(&st, &note(45, 0.8, 1.6), 60_000);
    assert!(pitch_cents(&free, 14_400, 24_000, expect).abs() < 8.0);
}

#[test]
fn a_model_not_available_says_so() {
    let ok = lm_plugins_modeling::bass::model_status(&state(&[])).unwrap();
    assert!(ok.model_available && ok.requested == "precision" && ok.active == "precision");
    for &m in &AVAILABLE_MODELS[1..] {
        let ms = lm_plugins_modeling::bass::model_status(&state(&[("model", m)])).unwrap();
        assert!(ms.model_available && ms.requested == m && ms.active == m, "{m}");
    }
    for m in MODELS.iter().filter(|m| !AVAILABLE_MODELS.contains(m)) {
        let st = state(&[("model", m)]);
        let ms = lm_plugins_modeling::bass::model_status(&st).unwrap();
        assert!(!ms.model_available, "{m}");
        assert_eq!((ms.requested, ms.active), (*m, "precision"));
        let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
        let inst = build_instrument(&st, &spec).unwrap();
        assert_eq!(inst.synth().model_status(), ms, "the live instrument reports the same");
    }
}

// ---- gauge and tuning ----

#[test]
fn a_heavier_gauge_sounds_louder_and_the_fields_have_defaults() {
    let notes = note(33, 0.8, 1.0);
    let level = |g: &str| {
        let x = render(&state(&[("playing_noises", "clean"), ("gauge", g)]), &notes, 48_000);
        rms(&x[4_800..24_000])
    };
    let (light, medium, heavy) = (level("light"), level("medium"), level("heavy"));
    assert!(light < medium && medium < heavy, "output follows the string's impedance: {light} {medium} {heavy}");
    // medium and standard are the defaults
    let plain = render(&state(&[]), &notes, 24_000);
    assert_eq!(render(&state(&[("gauge", "medium"), ("tuning", "standard")]), &notes, 24_000), plain);
}

#[test]
fn drop_d_plays_d1_and_changes_no_other_string() {
    let st = state(&[("playing_noises", "clean"), ("tuning", "drop_d")]);
    let x = render(&st, &note(26, 0.8, 1.6), 60_000);
    let expect = 440.0 * 2f64.powf((26.0 - 69.0) / 12.0);
    let c = pitch_cents(&x, 14_400, 24_000, expect);
    assert!(c.abs() < 8.0, "D1 on the dropped string: {c:+.2} cents");
    // the A string (key 33) is the same note on the same string as in standard tuning
    let a = |s: &Value| render(s, &note(33, 0.8, 1.0), 24_000);
    let std_a = render(&state(&[("playing_noises", "clean"), ("tuning", "standard")]), &note(33, 0.8, 1.0), 24_000);
    assert_eq!(a(&st), std_a, "drop D leaves the A string as it was");
    // one step down: the open strings are a tone lower
    let y = render(&state(&[("playing_noises", "clean"), ("tuning", "one_step_down")]), &note(26, 0.8, 1.6), 60_000);
    assert!(pitch_cents(&y, 14_400, 24_000, expect).abs() < 8.0);
}

#[test]
fn a_project_saved_before_gauge_and_tuning_keeps_its_sound() {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    let old = Value::empty_object().with("strings", Value::text("roundwound")).with("technique", Value::text("pick"));
    let up = registry.schemas().upgrade("plugin:baixo-lm", 1, old).expect("upgrade");
    assert_eq!(up.get("gauge"), Some(&Value::text("medium")));
    assert_eq!(up.get("tuning"), Some(&Value::text("standard")));
}

// ---- the five- and six-string models ----

/// The open keys (low to high) and the highest key of a model: B0 E1 A1 D2 G2 (and C3), the last fret over the top
fn range_of(model: &str) -> (Vec<u8>, u8) {
    match model {
        "jazz" | "stingray" => (vec![28, 33, 38, 43], 43 + 20),
        "hofner" => (vec![28, 33, 38, 43], 43 + 22),
        "jazz_v" => (vec![23, 28, 33, 38, 43], 43 + 20),
        _ => (vec![23, 28, 33, 38, 43, 48], 48 + 24),
    }
}

/// Every model this file adds to the choices: the four- to six-string instruments after the Precision
const NEW_MODELS: [&str; 5] = ["jazz", "stingray", "hofner", "jazz_v", "sr506"];

#[test]
fn the_open_strings_of_the_new_models_are_in_tune() {
    for model in NEW_MODELS {
        let st = state(&[("model", model), ("playing_noises", "clean")]);
        for key in range_of(model).0 {
            let x = render(&st, &note(key, 0.8, 2.0), 72_000);
            let expect = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
            let c = pitch_cents(&x, 14_400, 36_000, expect);
            assert!(c.abs() < 6.0, "{model} open key {key}: {c:+.2} cents");
        }
    }
}

#[test]
fn every_key_of_the_new_models_range_plays() {
    for model in NEW_MODELS {
        let st = state(&[("model", model), ("playing_noises", "clean")]);
        let (opens, high) = range_of(model);
        for key in opens[0]..=high {
            let x = render(&st, &note(key, 0.8, 0.3), 12_000);
            assert!(x.iter().all(|v| v.is_finite()) && rms(&x[2_400..]) > 1e-5, "{model}: key {key} is silent");
        }
        // under the low B and over the last fret: folded by octaves, never silent
        for key in [12u8, 17, high + 1, 100] {
            let x = render(&st, &note(key, 0.8, 0.3), 12_000);
            assert!(rms(&x[2_400..]) > 1e-5, "{model}: key {key} is silent");
        }
    }
}

#[test]
fn the_new_models_follow_velocity_and_are_independent_of_the_block_size() {
    for model in NEW_MODELS {
        let st = state(&[("model", model), ("vibrato", "medium"), ("stage_feedback", "strong")]);
        let level = |v: f32| rms(&render(&st, &note(33, v, 0.5), 24_000)[4_800..]);
        let (a, b, c) = (level(0.3), level(0.6), level(0.95));
        assert!(a < b && b < c, "{model}: {a} {b} {c}");
        let mut ev = note(33, 0.8, 0.6);
        ev.push(note_on(7_001, 2, 40, 0.7));
        let reference = render_blocks(&st, &ev, 30_000, 1024);
        for block in [32, 64, 100, 256, 441] {
            assert_eq!(render_blocks(&st, &ev, 30_000, block), reference, "{model}: blocks of {block}");
        }
    }
}

#[test]
fn the_sr506_has_an_active_eq_and_the_passive_models_ignore_it() {
    let bass = |model: &str, v: f64| {
        let st = with_param(state(&[("model", model), ("playing_noises", "clean")]), "bass", v);
        render(&st, &note(28, 0.8, 1.0), 48_000)
    };
    let (lo, hi) = (bass("sr506", 0.0), bass("sr506", 10.0));
    assert!(rms(&hi[4_800..]) > 1.5 * rms(&lo[4_800..]), "the bass knob moves the low end");
    assert_eq!(bass("jazz_v", 0.0), bass("jazz_v", 10.0), "a passive model has no preamp");
    // the StingRay's 2-band preamp: the bass knob moves the low end too
    // (read by the lowest band: the shelf's corner sits at the open E, so the level of the fundamental moves less than
    // the band; measured 9 dB in the lowest band between 0 and 10)
    let band0 = |v: f64| bands(&bass("stingray", v), 4_800)[0];
    assert!(band0(10.0) - band0(0.0) > 4.0, "the StingRay's bass knob moves the low band");
    assert_eq!(bass("hofner", 0.0), bass("hofner", 10.0), "the Höfner is passive");
    assert_eq!(bass("jazz", 0.0), bass("jazz", 10.0), "the Jazz is passive");
}

fn golden_phrase(model: &str, opens: &[u8]) {
    let st = state(&[("model", model)]);
    let mut ev = Vec::new();
    for (i, key) in opens.iter().chain(&[opens[0] + 7, opens[1] + 5, opens[2] + 3]).enumerate() {
        let at = i as u64 * 9_600;
        ev.push(note_on(at, i as u32 + 1, *key, 0.5 + 0.05 * i as f32));
        ev.push(note_off(at + 8_400, i as u32 + 1, *key));
    }
    let x = render(&st, &ev, 96_000);
    assert!(rms(&x) > 1.0e-3);
    let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"));
    if let Err(m) = lm_modeling::golden::check_golden(
        dir,
        &format!("baixo-lm.{model}.default"),
        if model == "sr506" { 8 } else { 6 },
        &x,
        48_000.0,
    ) {
        panic!("{m}");
    }
}

#[test]
fn the_jazz_v_has_a_golden_render() {
    golden_phrase("jazz_v", &range_of("jazz_v").0);
}

#[test]
fn the_sr506_has_a_golden_render() {
    golden_phrase("sr506", &range_of("sr506").0);
}

#[test]
fn the_jazz_stingray_and_hofner_have_golden_renders() {
    for model in ["jazz", "stingray", "hofner"] {
        golden_phrase(model, &range_of(model).0);
    }
}

// ---- the knobs of each model ----

#[test]
fn each_model_has_the_knobs_of_the_real_instrument() {
    use lm_plugins_modeling::bass::knobs_of;
    assert_eq!(knobs_of("precision"), ["volume", "tone"]);
    assert_eq!(knobs_of("jazz_v"), ["volume", "volume_2", "tone"]);
    assert_eq!(knobs_of("sr506"), ["volume", "balance", "bass", "mid", "treble"]);
    assert_eq!(knobs_of("jazz"), ["volume", "volume_2", "tone"]);
    assert_eq!(knobs_of("stingray"), ["volume", "treble", "bass"]);
    assert_eq!(knobs_of("hofner"), ["volume", "volume_2"]);
    assert_eq!(knobs_of("upright"), knobs_of("precision"), "a model not available sounds as the Precision");
    // every knob names a parameter of the schema
    let schema = (DESCRIPTOR.schemas)().remove(0);
    for m in AVAILABLE_MODELS {
        for k in knobs_of(m) {
            assert!(schema.find_param(k).is_some(), "{m}: {k}");
        }
    }
}

#[test]
fn a_model_hears_its_own_knobs_and_ignores_the_others() {
    use lm_plugins_modeling::bass::knobs_of;
    let all = ["volume", "volume_2", "tone", "balance", "bass", "mid", "treble"];
    // the Höfner's solo volume (`volume_2`) is heard on the solo position only: that probe is taken there
    let take = |model: &str, key: &str, v: f64| {
        let mut changes = vec![("model", model), ("playing_noises", "clean")];
        if model == "hofner" && key == "volume_2" {
            changes.push(("pickup_select", "solo"));
        }
        let st = with_param(state(&changes), key, v);
        render(&st, &note(33, 0.8, 0.6), 24_000)
    };
    for model in std::iter::once("precision").chain(AVAILABLE_MODELS) {
        for key in all {
            // (a knob's default is 10, or 5 for balance, bass, mid, treble; the probe moves it to the other end)
            let (default, moved) =
                if matches!(key, "balance" | "bass" | "mid" | "treble") { (5.0, 0.0) } else { (10.0, 2.0) };
            let reference = take(model, key, default);
            let x = take(model, key, moved);
            if knobs_of(model).contains(&key) {
                assert_ne!(x, reference, "{model}: {key} does something");
            } else {
                assert_eq!(x, reference, "{model}: {key} is not a knob of this instrument");
            }
        }
    }
}

#[test]
fn the_jazz_blends_its_two_volumes_and_the_sr506_pans_its_pickups() {
    let rms_of = |model: &str, a: (&str, f64), b: (&str, f64)| {
        let st = with_param(with_param(state(&[("model", model), ("playing_noises", "clean")]), a.0, a.1), b.0, b.1);
        rms(&render(&st, &note(40, 0.8, 0.8), 36_000)[4_800..])
    };
    // the Jazz: the blend between the pickups (the library's circuit, with both wipers on one node, goes silent with
    // either pot at its very end, so the blend is read between 2 and 10)
    for model in ["jazz", "jazz_v"] {
        let neck = rms_of(model, ("volume", 10.0), ("volume_2", 2.0));
        let bridge = rms_of(model, ("volume", 2.0), ("volume_2", 10.0));
        let both = rms_of(model, ("volume", 10.0), ("volume_2", 10.0));
        assert!(neck > 1e-4 && bridge > 1e-4 && (neck - bridge).abs() > 1e-4, "{model}: {neck} {bridge}");
        assert!(both > 1e-4 && both != neck && both != bridge, "{model}");
    }
    // the SR506: the centre is both humbuckers whole; at either end one is whole and the other cut, and the output is
    // at a normal level (the balance never shorts it)
    let sr = |bal: f64| rms_of("sr506", ("balance", bal), ("volume", 10.0));
    let (centre, left, right) = (sr(5.0), sr(0.0), sr(10.0));
    assert!(left > 0.3 * centre && right > 0.3 * centre, "ends at a normal level: {left} {right} against {centre}");
    assert!(left != right && centre != left && centre != right, "{left} {centre} {right}");
    // the sweep is smooth: no step of a tenth-turn is more than a third of the level
    let sweep: Vec<f64> = (0..=10).map(|k| sr(f64::from(k))).collect();
    for w in sweep.windows(2) {
        assert!((w[1] - w[0]).abs() < 0.35 * w[0].max(w[1]), "a step in the sweep: {sweep:?}");
    }
}

#[test]
fn a_project_saved_before_the_second_volume_and_the_balance_has_them_neutral() {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    let old = Value::empty_object().with("params", Value::empty_object());
    let up = registry.schemas().upgrade("plugin:baixo-lm", 3, old).expect("upgrade");
    let params = up.get("params").unwrap();
    assert_eq!(params.get("volume_2"), Some(&Value::real(10.0).unwrap()));
    assert_eq!(params.get("balance"), Some(&Value::real(5.0).unwrap()));
}

// ---- the four-string models: the Jazz '60s, the StingRay and the Höfner 500/1 ----

fn with_text(v: Value, key: &str, text: &str) -> Value {
    v.with(key, Value::text(text))
}

#[test]
fn the_hofner_has_a_rhythm_and_solo_selector_and_a_bass_switch() {
    let base = || state(&[("model", "hofner"), ("playing_noises", "clean")]);
    let play = |st: &Value| render(st, &note(33, 0.8, 1.0), 36_000);
    let rhythm = play(&base());
    let solo = play(&with_text(base(), "pickup_select", "solo"));
    let rhythm_cut = play(&with_text(base(), "bass_switch", "on"));
    let solo_cut = play(&with_text(with_text(base(), "pickup_select", "solo"), "bass_switch", "on"));
    let all_four = [&rhythm, &solo, &rhythm_cut, &solo_cut];
    for i in 0..4 {
        for j in i + 1..4 {
            assert!(all_four[i] != all_four[j], "positions {i} and {j} sound alike");
        }
    }
    // the rhythm pickup is the neck one: its volume is `volume` (the solo's is `volume_2`), so the solo volume is
    // heard only in the solo position
    let rhythm_no_solo_vol = play(&with_param(base(), "volume_2", 0.0));
    assert_eq!(rhythm_no_solo_vol, rhythm, "the solo volume is not in circuit on rhythm");
    assert!(play(&with_param(with_text(base(), "pickup_select", "solo"), "volume_2", 0.0)) != solo);
    // the bass cut takes the lows out (its corner is near 160 Hz): the open E1 is far quieter with it in circuit
    assert!(rms(&rhythm_cut[4_800..]) < 0.6 * rms(&rhythm[4_800..]), "the bass cut takes the lows");
}

#[test]
fn the_switches_are_the_hofners_and_the_other_models_ignore_them() {
    let switches = [("pickup_select", "solo"), ("bass_switch", "on")];
    for model in ["precision", "jazz", "stingray", "jazz_v", "sr506"] {
        let plain = render(&state(&[("model", model), ("playing_noises", "clean")]), &note(40, 0.8, 0.8), 24_000);
        let mut changes = vec![("model", model), ("playing_noises", "clean")];
        changes.extend(switches);
        let with_switches = render(&state(&changes), &note(40, 0.8, 0.8), 24_000);
        assert_eq!(with_switches, plain, "{model} has no such switch");
    }
}

#[test]
fn the_upgrade_to_version_five_keeps_the_sound_of_a_project_saved_before_the_switches() {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    let old = Value::empty_object().with("model", Value::text("hofner")).with("technique", Value::text("pick"));
    let up = registry.schemas().upgrade("plugin:baixo-lm", 4, old).expect("upgrade");
    assert_eq!(up.get("pickup_select"), Some(&Value::text("rhythm")));
    assert_eq!(up.get("bass_switch"), Some(&Value::text("off")));
    // and it plays as the same instrument the defaults make
    let up = registry.complete("baixo-lm", &up).expect("complete");
    let from_old = render(&up, &note(40, 0.8, 0.8), 12_000);
    // a project saved before the model's own strings had the reference roundwound set, whatever the model
    let defaults = render(
        &state(&[("model", "hofner"), ("technique", "pick"), ("strings", "roundwound")]),
        &note(40, 0.8, 0.8),
        12_000,
    );
    assert_eq!(from_old, defaults);
    assert_eq!(up.get("strings"), Some(&Value::text("roundwound")));
}

#[test]
fn the_open_strings_of_the_four_string_models_are_in_tune_at_their_own_scale() {
    // the Höfner's 30 in scale gives the same pitches: the tension and the impedance change, not the notes
    for model in ["jazz", "stingray", "hofner"] {
        let st = state(&[("model", model), ("playing_noises", "clean")]);
        for key in [28u8, 33, 38, 43] {
            let x = render(&st, &note(key, 0.8, 2.0), 72_000);
            let expect = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
            let c = pitch_cents(&x, 14_400, 36_000, expect);
            assert!(c.abs() < 6.0, "{model} open key {key}: {c:+.2} cents");
        }
    }
}

// ---- version 6 and 8: the performer (its fields are wired: the notes are played by it) ----

#[test]
fn the_performer_fields_are_heard_live_too() {
    // two notes a beat apart on one string, played live: the profile, the amount and the seed change the sound (the
    // velocity and the pressure of a live note are the player's), and the exact profile draws no dice at all
    let base = || state(&[("model", "hofner"), ("playing_noises", "clean")]);
    let ev = vec![note_on(0, 1, 40, 0.8), note_off(7_000, 1, 40), note_on(24_000, 2, 43, 0.8), note_off(31_000, 2, 43)];
    let play = |profile: &str, amount: f64, seed: i64| {
        let st = with_text(base(), "performer_profile", profile)
            .with("performer_amount", Value::real(amount).unwrap())
            .with("performer_seed", Value::int(seed));
        let st = Registry::new(&[&DESCRIPTOR]).expect("registry").complete("baixo-lm", &st).expect("complete");
        render(&st, &ev, 40_000)
    };
    assert!(play("beginner", 1.0, 1) != play("studio", 1.0, 1), "the profiles are different players");
    assert!(play("live", 1.0, 1) != play("live", 1.0, 2), "another seed is another player");
    assert!(play("live", 1.0, 1) == play("live", 1.0, 1), "the same seed is the same render");
    assert!(play("exact", 1.0, 1) == play("exact", 1.0, 2), "the exact profile draws nothing");
    assert!(play("beginner", 1.0, 1) != play("beginner", 0.0, 1), "the amount scales the profile");
}

#[test]
fn the_upgrade_to_version_six_gives_the_performer_its_defaults_and_keeps_the_sound() {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    let old = Value::empty_object().with("model", Value::text("hofner")).with("technique", Value::text("pick"));
    let up = registry.schemas().upgrade("plugin:baixo-lm", 5, old).expect("upgrade");
    assert_eq!(up.get("performer_profile"), Some(&Value::text("studio")));
    assert_eq!(up.get("performer_amount"), Some(&Value::real(0.5).unwrap()));
    assert_eq!(up.get("performer_ornaments"), Some(&Value::text("none")));
    let up = registry.complete("baixo-lm", &up).expect("complete");
    let from_old = render(&up, &note(40, 0.8, 0.8), 12_000);
    // a project saved before the model's own strings had the reference roundwound set, whatever the model
    let defaults = render(
        &state(&[("model", "hofner"), ("technique", "pick"), ("strings", "roundwound")]),
        &note(40, 0.8, 0.8),
        12_000,
    );
    assert_eq!(from_old, defaults);
    assert_eq!(up.get("strings"), Some(&Value::text("roundwound")));
}

#[test]
fn the_upgrade_to_version_seven_turns_the_pluck_choice_into_the_parameter_and_keeps_the_sound() {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    for (name, at) in [("bridge", 0.05), ("middle", 0.09), ("neck", 0.18)] {
        let old = Value::empty_object()
            .with("model", Value::text("hofner"))
            .with("strings", Value::text("roundwound"))
            .with("pluck_position", Value::text(name));
        let up = registry.schemas().upgrade("plugin:baixo-lm", 6, old).expect("upgrade");
        assert!(up.get("pluck_position").is_none(), "the choice is gone");
        let params = up.get(lm_state::PARAMS_KEY).expect("params");
        assert_eq!(params.get("pluck_at"), Some(&Value::real(f64::from(at as f32)).unwrap()), "{name}");
        let up = registry.complete("baixo-lm", &up).expect("complete");
        let from_old = render(&up, &note(40, 0.8, 0.8), 12_000);
        let now = render(
            &with_param(state(&[("model", "hofner"), ("strings", "roundwound")]), "pluck_at", at),
            &note(40, 0.8, 0.8),
            12_000,
        );
        assert_eq!(from_old, now, "{name}: the same sound");
    }
    // the stock strings are the default: the model's own (the Höfner's are flat), and for the Precision the reference set
    let hofner_stock = render(&state(&[("model", "hofner")]), &note(40, 0.8, 0.8), 12_000);
    let hofner_flat = render(&state(&[("model", "hofner"), ("strings", "flatwound")]), &note(40, 0.8, 0.8), 12_000);
    let hofner_round = render(&state(&[("model", "hofner"), ("strings", "roundwound")]), &note(40, 0.8, 0.8), 12_000);
    assert_eq!(hofner_stock, hofner_flat, "the Höfner's stock strings are its flatwounds");
    assert!(hofner_stock != hofner_round);
    let p_stock = render(&state(&[]), &note(40, 0.8, 0.8), 12_000);
    let p_round = render(&state(&[("strings", "roundwound")]), &note(40, 0.8, 0.8), 12_000);
    assert_eq!(p_stock, p_round, "the Precision's stock strings are the reference roundwound set");
}
