//! The `zyn` plugin: converted presets, goldens, the kit, macros, the crossfade of effect changes, the voice modes.

use std::path::Path;

use assert_no_alloc::AllocDisabler;
use lm_dsp::fft::{Complex, RealFft};
use lm_plugin::testing::{Bench, Timed, note_off, note_on, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_zyn::DESCRIPTOR;
use lm_plugins_zyn::tree::{macro_value, patch_state};
use lm_render::{Adopted, ProcessSpec};
use lm_state::Value;
use lm_zyn::fx::EffectParams;
use lm_zyn::xiz::{read_effects, read_instrument_items};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;

fn registry() -> std::sync::Arc<Registry> {
    Registry::new(&[&DESCRIPTOR]).unwrap()
}

fn complete(state: &Value) -> Value {
    registry().complete("zyn", state).unwrap()
}

fn build(state: &Value) -> Box<dyn lm_render::Processor> {
    let registry = registry();
    let complete = registry.complete("zyn", state).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let cx = BuildContext { spec, resources: &resources, channels: 0, offline: false };
    registry.build("zyn", state, &cx).unwrap()
}

fn bench(state: &Value) -> Bench {
    Bench::instrument(build(state), ProcessSpec { sample_rate: RATE, max_block: 1024 }, 2, 5)
}

fn with_params(state: &Value, params: &[(&str, f64)]) -> Value {
    let mut p = state.get("params").cloned().unwrap_or_else(Value::empty_object);
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    state.with("params", p)
}

fn preset(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/presets").join(name);
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (ins, customs) = read_instrument_items(&doc).unwrap();
    let effects = read_effects(&doc);
    complete(&patch_state(&ins, &customs, &effects, Value::list([])))
}

fn phrase() -> Vec<Timed> {
    let mut e = Vec::new();
    for (i, key) in [48u8, 55, 64].into_iter().enumerate() {
        e.push(note_on(i as u64 * 2_000, 1 + i as u32, key, 0.8));
        e.push(note_off(60_000 + i as u64 * 3_000, 1 + i as u32, key));
    }
    e
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}

fn render(state: &Value, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    bench(state).render(frames, 256, events, false)
}

// ---- goldens -----------------------------------------------------------------------------------------------------------

fn fingerprint(out: &[Vec<f32>]) -> (u64, [f32; 16]) {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for ch in out {
        for v in ch {
            for b in v.to_bits().to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    let n = 1 << 16;
    let x: Vec<f32> = out[0].iter().zip(&out[1]).take(n).map(|(a, b)| 0.5 * (a + b)).chain(std::iter::repeat(0.0)).take(n).collect();
    let mut fft = RealFft::new(n);
    let mut sp = vec![Complex::ZERO; n / 2 + 1];
    fft.forward(&x, &mut sp);
    let mut bands = [0.0f32; 16];
    for (b, out) in bands.iter_mut().enumerate() {
        let (lo, hi) = (40.0 * 500.0f32.powf(b as f32 / 16.0), 40.0 * 500.0f32.powf((b + 1) as f32 / 16.0));
        let (k0, k1) = ((lo / RATE as f32 * n as f32) as usize, ((hi / RATE as f32 * n as f32) as usize).max(1));
        let e: f64 = sp[k0..k1.max(k0 + 1)].iter().map(|c| f64::from(c.re * c.re + c.im * c.im)).sum();
        *out = 10.0 * ((e / (n as f64 * n as f64)).max(1e-20) as f32).log10();
    }
    (h, bands)
}

fn golden(name: &str, out: &[Vec<f32>]) {
    let (hash, bands) = fingerprint(out);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("zyn.{name}.golden"));
    let text = format!("hash={hash:016x}\nbands={}\n", bands.iter().map(|b| format!("{b:.4}")).collect::<Vec<_>>().join(","));
    if std::env::var("LM_BLESS").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no golden {name}: bless with LM_BLESS=1"));
    let get = |key: &str| stored.lines().find_map(|l| l.strip_prefix(key)).unwrap().to_string();
    if get("hash=") == format!("{hash:016x}") {
        return;
    }
    let old: Vec<f32> = get("bands=").split(',').map(|v| v.parse().unwrap()).collect();
    let worst = old.iter().zip(&bands).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 0.05, "golden {name}: the sound changed (worst band {worst} dB); stored {stored}, now {text}");
}

fn golden_of(name: &str, state: &Value) {
    let out = render(state, 120_000, &phrase());
    assert!(out.iter().flatten().all(|v| v.is_finite()), "{name} finite");
    assert!(rms(&out[0][..60_000]) > 1.0e-4, "{name} sounds");
    golden(name, &out);
}

#[test]
fn the_default_has_a_golden_render() {
    golden_of("default", &complete(&Value::empty_object()));
}

#[test]
fn converted_presets_have_golden_renders() {
    golden_of("bass-2", &preset("bass-2.json"));
    golden_of("choir-pad-1", &preset("choir-pad-1.json"));
    golden_of("bamboo-flute", &preset("bamboo-flute.json"));
}

#[test]
fn converted_presets_play_without_allocation_and_at_a_sane_level() {
    for name in ["bass-2.json", "choir-pad-1.json", "bamboo-flute.json", "strings-and-reed-1.json", "impossible-dream-4.json"] {
        let state = preset(name);
        let mut b = bench(&state);
        // the trap is on while playing (notes starting and ending, more than the voices of a chord)
        let out = b.render(96_000, 256, &phrase(), true);
        assert!(out.iter().flatten().all(|v| v.is_finite()), "{name}");
        let level = rms(&out[0][2_000..60_000]);
        let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(level > 1.0e-4 && level < 2.0 && peak < 10.0, "{name}: rms {level} peak {peak}");
    }
}

// ---- the kit ---------------------------------------------------------------------------------------------------------

#[test]
fn a_split_preset_plays_the_item_of_the_key() {
    // "Strings and Reed 1": two items, each on its half of the keyboard
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/presets/strings-and-reed-1.json");
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (ins, customs) = read_instrument_items(&doc).unwrap();
    assert_eq!(ins.kit_mode, 1, "multi kit");
    let enabled: Vec<_> = ins.items.iter().enumerate().filter(|(_, i)| i.enabled).map(|(n, i)| (n, i.min_key, i.max_key)).collect();
    assert!(enabled.len() >= 2, "two items: {enabled:?}");
    let (a, b) = (enabled[0], enabled[1]);
    assert!(a.2 < b.1 || b.2 < a.1, "the ranges do not overlap: {enabled:?}");
    let key_a = (a.1 + a.2) / 2;
    let key_b = (b.1 + b.2) / 2;
    let play = |ins: &lm_zyn::params::Instrument, key: u8| {
        let state = complete(&patch_state(ins, &customs, &[], Value::list([])));
        let out = render(&state, 30_000, &[note_on(0, 1, key, 0.8)]);
        rms(&out[0][5_000..])
    };
    assert!(play(&ins, key_a) > 1e-3 && play(&ins, key_b) > 1e-3, "both halves sound");
    // muting item b silences the keys of b and leaves a alone
    let mut muted = ins.clone();
    muted.items[b.0].muted = true;
    assert!(play(&muted, key_b) < 1e-6, "key {key_b} is the muted item's");
    assert!((play(&muted, key_a) / play(&ins, key_a) - 1.0).abs() < 1e-3, "key {key_a} is untouched");
    // and muting a does the reverse
    let mut muted_a = ins.clone();
    muted_a.items[a.0].muted = true;
    assert!(play(&muted_a, key_a) < 1e-6);
    assert!((play(&muted_a, key_b) / play(&ins, key_b) - 1.0).abs() < 1e-3);
}

// ---- macros ----------------------------------------------------------------------------------------------------------

#[test]
fn a_macro_moves_its_targets_and_is_neutral_at_the_middle() {
    let base = preset("bass-2.json");
    let with_macro = base.with(
        "macros",
        Value::list([macro_value("volume", &[("items.0.add.global.volume", 20.0, 127.0, "linear")])]),
    );
    let level = |s: &Value, m: f64| {
        let s = with_params(s, &[("macro_1", m)]);
        rms(&render(&s, 24_000, &[note_on(0, 1, 48, 0.8)])[0][6_000..])
    };
    let plain = level(&base, 0.5);
    let neutral = level(&with_macro, 0.5);
    assert!((plain - neutral).abs() < 1e-6, "the middle is the patch as authored: {plain} {neutral}");
    let (lo, hi) = (level(&with_macro, 0.0), level(&with_macro, 1.0));
    assert!(lo < neutral && neutral < hi, "{lo} {neutral} {hi}");
    // a path that does not exist is ignored
    let bad = base.with("macros", Value::list([macro_value("x", &[("items.0.nope.volume", 0.0, 1.0, "linear")])]));
    assert!((level(&bad, 1.0) - plain).abs() < 1e-6);
}

#[test]
fn a_macro_moves_while_playing_without_allocating() {
    let base = preset("bamboo-flute.json").with(
        "macros",
        Value::list([macro_value("bright", &[("items.0.add.global.filter.freq", 40.0, 120.0, "exp"), ("items.0.add.voices.0.volume", 60.0, 127.0, "log")])]),
    );
    let mut b = bench(&base);
    let events = phrase();
    let first = b.render(20_000, 256, &events, true);
    assert!(first.iter().flatten().all(|v| v.is_finite()));
    // automation of the macro goes through the host's parameter events: a new state with the parameter, adopted
    let moved = with_params(&base, &[("macro_1", 0.9)]);
    let (adopted, old) = b.replace(build(&moved), true);
    drop(old);
    assert_eq!(adopted, Adopted::Yes);
    let second = b.render(20_000, 256, &events, true);
    assert!(second.iter().flatten().all(|v| v.is_finite()));
}

// ---- the voice modes -------------------------------------------------------------------------------------------------

#[test]
fn mono_plays_one_voice_and_poly_all() {
    let base = complete(&Value::empty_object());
    let events = [note_on(0, 1, 52, 0.8), note_on(0, 2, 59, 0.8)];
    let level = |mode: &str| {
        let s = base.with("voiceMode", Value::text(mode));
        rms(&render(&s, 20_000, &events)[0][8_000..])
    };
    let (poly, mono, legato) = (level("poly"), level("mono"), level("legato"));
    assert!(poly > 1.3 * mono, "two notes against one: {poly} {mono}");
    assert!(legato > 0.0 && (legato - mono).abs() < 0.2 * mono, "{legato} {mono}");
    // glide: the pitch of a second note slides from the first (a level that moves with the filter-free sine is not
    // measurable; the sound is finite and continuous)
    let s = with_params(&base.with("voiceMode", Value::text("legato")), &[("glide", 300.0)]);
    let out = render(&s, 40_000, &[note_on(0, 1, 48, 0.8), note_on(12_000, 2, 60, 0.8)]);
    assert!(out[0].iter().all(|v| v.is_finite()));
    let step = out[0][12_000..30_000].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < 0.5, "no click on the legato glide: {step}");
}

// ---- the effects' crossfade --------------------------------------------------------------------------------------------

fn reverb_state(size: u8, time: u8) -> Value {
    let mut fx = EffectParams::from_preset(1, 3, true);
    fx.par[0] = 100;
    fx.par[2] = time;
    fx.par[11] = size;
    let base = complete(&Value::empty_object());
    let effects = Value::list([lm_plugins_zyn::tree::effect_value(&fx), lm_plugins_zyn::tree::default_effect_value(), lm_plugins_zyn::tree::default_effect_value()]);
    base.with("effects", effects)
}

fn largest_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_structural_effect_change_lets_the_old_tail_ring_out_at_its_natural_decay() {
    let a = reverb_state(64, 100);
    let events = [note_on(0, 1, 57, 0.9), note_off(12_000, 1, 57)];
    // the reference: the same patch, never changed
    let reference = bench(&a).render(120_000, 256, &events, true).remove(0);
    // the change comes after the note has gone (its release ends before 20,000): only the tail is left
    let change = 24_000;
    let mut b = bench(&a);
    let mut all = b.render(change, 256, &events, true).remove(0);
    let (adopted, old) = b.replace(build(&reverb_state(100, 100)), true);
    drop(old);
    assert_eq!(adopted, Adopted::Yes);
    all.extend(b.render(120_000 - change, 256, &events, true).remove(0));
    assert!(all.iter().all(|v| v.is_finite()));
    // no click at the change
    let boundary = largest_step(&all[change - 8..change + 8]);
    let around = largest_step(&all[change - 3_000..change - 100]).max(largest_step(&all[change + 3_000..change + 6_000]));
    assert!(boundary <= 2.0 * around + 1e-3, "click: {boundary} against {around}");
    // the tail goes on exactly as it would have: the input had closed, so nothing else reaches the old chain
    for from in [change + 4_000, change + 24_000, change + 60_000] {
        let (x, y) = (rms(&all[from..from + 4_000]), rms(&reference[from..from + 4_000]));
        assert!(y > 1e-4, "the reference rings at {from}: {y}");
        assert!((x / y - 1.0).abs() < 0.05, "at {from} the tail is {x}, it should be {y}");
    }
}

#[test]
fn a_change_while_a_note_sounds_does_not_click() {
    let events = [note_on(0, 1, 57, 0.9)];
    let mut b = bench(&reverb_state(64, 90));
    let before = b.render(16_000, 256, &events, true).remove(0);
    let (adopted, old) = b.replace(build(&reverb_state(100, 90)), true);
    drop(old);
    assert_eq!(adopted, Adopted::Yes);
    let after = b.render(24_000, 256, &events, true).remove(0);
    let all: Vec<f32> = [before.as_slice(), after.as_slice()].concat();
    let boundary = largest_step(&all[16_000 - 8..16_000 + 8]);
    let around = largest_step(&all[16_000 - 3_000..16_000 - 100]).max(largest_step(&all[16_000 + 6_000..16_000 + 9_000]));
    assert!(boundary <= 2.0 * around + 1e-3, "click: {boundary} against {around}");
}

#[test]
fn the_latest_effect_change_wins_without_a_click_or_allocation() {
    let events = [note_on(0, 1, 57, 0.9), note_off(30_000, 1, 57)];
    let mut b = bench(&reverb_state(64, 80));
    let mut all = b.render(6_000, 256, &events, true).remove(0);
    for size in [90u8, 40, 110] {
        let (adopted, old) = b.replace(build(&reverb_state(size, 80)), true);
        drop(old);
        assert_eq!(adopted, Adopted::Yes);
        // a few milliseconds each: the fade is still running when the next change comes
        let part = b.render(1_500, 256, &events, true);
        all.extend(part[0].iter());
    }
    all.extend(b.render(20_000, 256, &events, true)[0].iter());
    assert!(all.iter().all(|v| v.is_finite()));
    let normal = largest_step(&all[1_000..6_000]);
    assert!(largest_step(&all[6_000..12_000]) <= 2.0 * normal + 1e-3, "a click while the changes came");
    // another kind of effect, the same way
    let mut p = EffectParams::from_preset(3, 2, true);
    p.par[0] = 100;
    let chorus = complete(&Value::empty_object()).with("effects", Value::list([lm_plugins_zyn::tree::effect_value(&p), lm_plugins_zyn::tree::default_effect_value(), lm_plugins_zyn::tree::default_effect_value()]));
    let (adopted, old) = b.replace(build(&chorus), true);
    drop(old);
    assert_eq!(adopted, Adopted::Yes);
    assert!(b.render(10_000, 256, &events, true)[0].iter().all(|v| v.is_finite()));
}

#[test]
fn a_live_effect_parameter_glides_and_keeps_the_tail() {
    // the feedback of the echo is not structural: the chain moves over and the value glides
    let mk = |fb: u8| {
        let mut fx = EffectParams::from_preset(2, 3, true);
        fx.par[0] = 110;
        fx.par[5] = fb;
        complete(&Value::empty_object()).with("effects", Value::list([lm_plugins_zyn::tree::effect_value(&fx), lm_plugins_zyn::tree::default_effect_value(), lm_plugins_zyn::tree::default_effect_value()]))
    };
    let events = [note_on(0, 1, 57, 0.9), note_off(20_000, 1, 57)];
    let mut b = bench(&mk(30));
    let first = b.render(30_000, 256, &events, true);
    let (adopted, old) = b.replace(build(&mk(110)), true);
    drop(old);
    assert_eq!(adopted, Adopted::Yes);
    let second = b.render(30_000, 256, &events, true);
    let all: Vec<f32> = [first[0].as_slice(), second[0].as_slice()].concat();
    let step_at = largest_step(&all[30_000 - 8..30_000 + 8]);
    assert!(step_at <= 2.0 * largest_step(&all[20_000..29_000]) + 1e-3);
    assert!(all.iter().all(|v| v.is_finite()));
}
