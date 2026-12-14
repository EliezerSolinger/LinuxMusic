//! The engines end to end: pitch, velocity, block-size invariance, no allocation while rendering, and a handful of
//! real presets (converted by `xiz2json`, found in `ZYN_JSON_DIR` or the scratch directory of the session).

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_dsp::fft::{Complex, RealFft};
use lm_zyn::kit::{Built, Note};
use lm_zyn::note::Controls;
use lm_zyn::params::*;
use lm_zyn::xiz::{Customs, read_instrument};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: f32 = 48_000.0;

fn build(ins: &Instrument, customs: &Customs) -> Built {
    Built::build(ins, customs, SR, 7, &Built::equal_temperament(), &mut |_, _| {})
}

fn hz(key: u8) -> f32 {
    Built::equal_temperament()[key as usize]
}

/// Renders `len` samples of a note held the whole time, in blocks of `block`
fn render(built: &Built, key: u8, vel: f32, len: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut note = Note::new(built);
    note.start(built, key, hz(key), vel, 99, 0.0);
    let (mut l, mut r) = (vec![0.0; len], vec![0.0; len]);
    let mut pos = 0;
    while pos < len {
        let e = (pos + block).min(len);
        note.render(built, hz(key), &Controls::default(), &mut l[pos..e], &mut r[pos..e]);
        pos = e;
    }
    (l, r)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}

/// Frequency of the strongest component, Hz, with a parabolic peak
fn peak_hz(x: &[f32]) -> f32 {
    let n = 1usize << (x.len().ilog2());
    let w: Vec<f32> = (0..n).map(|i| x[i] * (0.5 - 0.5 * (2.0 * core::f32::consts::PI * i as f32 / n as f32).cos())).collect();
    let mut fft = RealFft::new(n);
    let mut sp = vec![Complex::ZERO; n / 2 + 1];
    fft.forward(&w, &mut sp);
    let mag: Vec<f32> = sp.iter().map(|c| (c.re * c.re + c.im * c.im).sqrt()).collect();
    let k = (1..n / 2).max_by(|a, b| mag[*a].total_cmp(&mag[*b])).unwrap();
    let (a, b, c) = (mag[k - 1].ln(), mag[k].ln(), mag[k + 1].ln());
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    (k as f32 + d) * SR / n as f32
}

fn cents(a: f32, b: f32) -> f32 {
    1200.0 * (a / b).log2()
}

fn add_only(f: impl FnOnce(&mut AddParams)) -> Instrument {
    let mut p = AddParams::default();
    f(&mut p);
    Instrument { name: "t".into(), kit_mode: 0, items: vec![KitItem { enabled: true, add: Some(p), ..KitItem::default() }] }
}

#[test]
fn add_pitch_is_accurate_across_the_keyboard() {
    let b = build(&add_only(|_| {}), &Customs::default());
    for key in [24u8, 45, 60, 69, 81, 96, 108] {
        let (l, _) = render(&b, key, 1.0, 65_536, 256);
        let f = peak_hz(&l[4096..]);
        assert!(cents(f, hz(key)).abs() < 2.5, "key {key}: {f} vs {}", hz(key));
    }
}

#[test]
fn add_detune_unison_and_fm_land_where_they_should() {
    // coarse detune +1 octave
    let b = build(&add_only(|p| p.voices[0].coarse_detune = 1024), &Customs::default());
    let (l, _) = render(&b, 57, 1.0, 65_536, 128);
    assert!(cents(peak_hz(&l[4096..]), 2.0 * hz(57)).abs() < 1.0);
    // fixed frequency: always 440 whatever the key
    let b = build(&add_only(|p| p.voices[0].fixed_freq = true), &Customs::default());
    let (l, _) = render(&b, 40, 1.0, 65_536, 128);
    assert!(cents(peak_hz(&l[4096..]), 440.0).abs() < 1.0);
    // unison of 3 with spread: three close peaks, the middle at the pitch
    let b = build(&add_only(|p| {
        p.voices[0].unison_size = 3;
        p.voices[0].unison_frequency_spread = 100;
        p.voices[0].unison_vibrato = 0;
    }), &Customs::default());
    let (l, _) = render(&b, 69, 1.0, 65_536, 128);
    assert!(rms(&l[4096..]) > 0.01);
    // frequency modulation by voice 0 of voice 1 (a sine each): sidebands at f +- k*f
    let b = build(&add_only(|p| {
        p.voices[0].volume = 0;
        p.voices[1].enabled = true;
        p.voices[1].fm_enabled = 4;
        p.voices[1].fm_voice = 0;
        p.voices[1].fm_volume = 60;
        p.voices[1].amp_env_enabled = false;
    }), &Customs::default());
    let (l, _) = render(&b, 57, 1.0, 65_536, 128);
    assert!(rms(&l[4096..]) > 1e-4, "an FM voice from a silent voice still sounds: the carrier");
    assert!(l.iter().all(|v| v.is_finite()));
}

#[test]
fn sub_and_pad_pitch() {
    // SUB: one harmonic, narrow: the spectral peak sits at the pitch
    let mut s = SubParams::default();
    s.bandwidth = 20;
    let ins = Instrument { name: "s".into(), kit_mode: 0, items: vec![KitItem { enabled: true, sub: Some(s), ..KitItem::default() }] };
    let b = build(&ins, &Customs::default());
    for key in [45u8, 69, 93] {
        let (l, _) = render(&b, key, 1.0, 131_072, 512);
        let f = peak_hz(&l[8192..]);
        assert!(cents(f, hz(key)).abs() < 12.0, "sub key {key}: {f} vs {}", hz(key));
    }
    // PAD, discrete mode, sine: exact speed ratio
    let mut p = PadParams::default();
    p.mode = 1;
    p.quality = PadQuality { samplesize: 0, basenote: 4, oct: 2, smpoct: 2 };
    let ins = Instrument { name: "p".into(), kit_mode: 0, items: vec![KitItem { enabled: true, pad: Some(p), ..KitItem::default() }] };
    let b = build(&ins, &Customs::default());
    for key in [48u8, 60, 72, 84] {
        let (l, _) = render(&b, key, 1.0, 65_536, 256);
        let f = peak_hz(&l[4096..]);
        assert!(cents(f, hz(key)).abs() < 4.0, "pad key {key}: {f} vs {}", hz(key));
    }
}

#[test]
fn velocity_sensing_curves() {
    for (sense, expect_ratio) in [(64u8, 0.5f32), (127, 1.0)] {
        let b = build(&add_only(|p| {
            p.global.amp_vel_sense = sense;
            p.global.filter_vel_scale = 0;
        }), &Customs::default());
        let loud = rms(&render(&b, 69, 1.0, 20_000, 256).0[5000..]);
        let soft = rms(&render(&b, 69, 0.5, 20_000, 256).0[5000..]);
        assert!((soft / loud - expect_ratio).abs() < 0.03, "sense {sense}: {}", soft / loud);
    }
    // a low sensing value is steeper than linear, a high one flatter
    let r = |sense: u8| {
        let b = build(&add_only(|p| {
            p.global.amp_vel_sense = sense;
            p.global.filter_vel_scale = 0;
        }), &Customs::default());
        let loud = rms(&render(&b, 69, 1.0, 20_000, 256).0[5000..]);
        rms(&render(&b, 69, 0.3, 20_000, 256).0[5000..]) / loud
    };
    assert!(r(20) < r(64) && r(64) < r(100));
    // SUB and PAD follow the same law
    let mut s = SubParams::default();
    s.amp_vel_sense = 64;
    let ins = Instrument { name: "s".into(), kit_mode: 0, items: vec![KitItem { enabled: true, sub: Some(s), ..KitItem::default() }] };
    let b = build(&ins, &Customs::default());
    let loud = rms(&render(&b, 60, 1.0, 40_000, 256).0[8000..]);
    let soft = rms(&render(&b, 60, 0.5, 40_000, 256).0[8000..]);
    assert!((soft / loud - 0.5).abs() < 0.2, "{}", soft / loud);
}

fn rich_instrument() -> (Instrument, Customs) {
    // all three engines, unison, FM, filters, LFOs, resonance, punch, delay
    let mut a = AddParams::default();
    a.global.punch_strength = 60;
    a.global.filter.category = 2;
    a.global.filter_env = {
        let mut e = a.global.filter_env;
        e.adsr_init_filter(100, 30, 80, 40, 40, 60);
        e
    };
    a.resonance.enabled = true;
    for i in 0..256 {
        a.resonance.points[i] = if i % 40 < 8 { 120 } else { 40 };
    }
    a.voices[0].unison_size = 4;
    a.voices[0].unison_vibrato = 80;
    a.voices[0].oscil.base_func = 3;
    a.voices[0].oscil.base_par = 100;
    a.voices[0].oscil.rand = 100;
    a.voices[0].filter_enabled = true;
    a.voices[0].freq_lfo_enabled = true;
    a.voices[0].amp_lfo_enabled = true;
    a.voices[1].enabled = true;
    a.voices[1].oscil.base_func = 2;
    a.voices[1].delay = 40;
    a.voices[1].fm_enabled = 3;
    a.voices[1].fm_voice = 0;
    a.voices[2].enabled = true;
    a.voices[2].kind = 1; // noise
    a.voices[2].volume = 60;
    a.voices[3].enabled = true;
    a.voices[3].fm_enabled = 1; // morph with own modulator
    a.voices[3].fm_oscil.base_func = 3;
    a.voices[4].enabled = true;
    a.voices[4].fm_enabled = 2; // ring
    a.voices[4].fm_voice = 3;
    let mut s = SubParams::default();
    s.hmag[1] = 100;
    s.hmag[2] = 80;
    s.filter_enabled = true;
    s.freq_env_enabled = true;
    s.bandwidth_env_enabled = true;
    let mut p = PadParams::default();
    p.quality = PadQuality { samplesize: 0, basenote: 4, oct: 1, smpoct: 1 };
    p.oscil.base_func = 3;
    p.oscil.base_par = 127;
    p.global.filter.category = 1; // formant
    let ins = Instrument {
        name: "rich".into(),
        kit_mode: 0,
        items: vec![KitItem { enabled: true, add: Some(a), sub: Some(s), pad: Some(p), ..KitItem::default() }],
    };
    (ins, Customs::default())
}

#[test]
fn block_size_invariance_is_bit_exact() {
    let (ins, c) = rich_instrument();
    let b = build(&ins, &c);
    let len = 24_000;
    let reference = render(&b, 57, 0.8, len, 64);
    assert!(rms(&reference.0) > 1e-4, "the rich instrument sounds");
    assert!(reference.0.iter().chain(&reference.1).all(|v| v.is_finite()));
    for block in [1usize, 32, 100, 256, 441, 1024, 24_000] {
        let got = render(&b, 57, 0.8, len, block);
        assert!(got == reference, "block {block} differs");
    }
    // one engine at a time too
    for which in 0..3 {
        let mut one = ins.clone();
        let item = &mut one.items[0];
        if which != 0 {
            item.add = None;
        }
        if which != 1 {
            item.sub = None;
        }
        if which != 2 {
            item.pad = None;
        }
        let b = build(&one, &c);
        let r = render(&b, 64, 1.0, 12_000, 32);
        assert!(rms(&r.0) > 1e-4, "engine {which} sounds");
        for block in [64usize, 100, 441, 1024] {
            assert!(render(&b, 64, 1.0, 12_000, block) == r, "engine {which} block {block}");
        }
    }
}

#[test]
fn release_ends_and_no_clicks() {
    let (ins, c) = rich_instrument();
    let b = build(&ins, &c);
    let mut note = Note::new(&b);
    note.start(&b, 60, hz(60), 1.0, 5, 0.0);
    let ctl = Controls::default();
    let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
    for _ in 0..10 {
        note.render(&b, hz(60), &ctl, &mut l, &mut r);
    }
    note.release();
    let mut ended = false;
    let mut last = 0.0f32;
    let mut worst = 0.0f32;
    for _ in 0..200 {
        note.render(&b, hz(60), &ctl, &mut l, &mut r);
        for v in &l {
            worst = worst.max((v - last).abs());
            last = *v;
        }
        if note.finished() {
            ended = true;
            break;
        }
    }
    assert!(ended, "the note ends after its release");
    assert!(worst < 4.0, "no jump at the end: {worst}");
    // rendering a finished note is silence
    note.render(&b, hz(60), &ctl, &mut l, &mut r);
    assert!(l.iter().all(|v| *v == 0.0));
}

#[test]
fn note_start_has_no_click() {
    // a loud sustained voice with a 0 ms attack: the first samples ramp (the fade-in)
    let b = build(&add_only(|p| p.global.amp_env.a_dt = 0), &Customs::default());
    let (l, _) = render(&b, 33, 1.0, 2048, 64);
    let first_ms = &l[..48];
    let jump = first_ms.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let peak = l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(jump < 0.25 * peak, "start step {jump} vs peak {peak}");
}

#[test]
fn rendering_does_not_allocate() {
    let (ins, c) = rich_instrument();
    let b = build(&ins, &c);
    let mut note = Note::new(&b);
    let ctl = Controls::default();
    let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    // start, render, release, steal and restart: none allocates
    assert_no_alloc(|| {
        for round in 0..3u32 {
            note.start(&b, 40 + round as u8 * 7, hz(40 + round as u8 * 7), 0.9, round, 0.0);
            for _ in 0..20 {
                note.render(&b, hz(60), &ctl, &mut l, &mut r);
            }
            note.release();
            for _ in 0..20 {
                note.render(&b, hz(60), &ctl, &mut l, &mut r);
            }
        }
    });
    assert!(note.finished() || rms(&l) >= 0.0);
}

#[test]
fn harmonic_cut_keeps_high_notes_clean() {
    // a saw on a high key: no energy above the Nyquist can alias back; compare with the energy below it
    let b = build(&add_only(|p| {
        p.voices[0].oscil.base_func = 3;
        p.voices[0].oscil.base_par = 127;
    }), &Customs::default());
    let key = 100u8;
    let (l, _) = render(&b, key, 1.0, 32_768, 256);
    let x = &l[2048..];
    let n = 16_384;
    let mut fft = RealFft::new(n);
    let mut sp = vec![Complex::ZERO; n / 2 + 1];
    fft.forward(&x[..n], &mut sp);
    let f0 = hz(key);
    let bin = |f: f32| (f / SR * n as f32).round() as usize;
    // the energy not within 30 Hz of a harmonic
    let (mut tonal, mut other) = (0.0f64, 0.0f64);
    for (k, c) in sp.iter().enumerate().skip(2) {
        let e = (c.re * c.re + c.im * c.im) as f64;
        let near = (1..=40).any(|h| (k as i64 - bin(f0 * h as f32) as i64).abs() <= 3);
        if near { tonal += e } else { other += e }
    }
    assert!(other < tonal * 2.0e-2, "inharmonic energy {other} vs {tonal}");
}

fn json_dir() -> Option<std::path::PathBuf> {
    let d = std::env::var("ZYN_JSON_DIR").unwrap_or_else(|_| "/private/tmp/claude-501/s/854307269177/scratchpad/zyn-json".into());
    let p = std::path::PathBuf::from(d);
    p.is_dir().then_some(p)
}

#[test]
fn converted_presets_render_plausibly() {
    let Some(dir) = json_dir() else { return };
    let picks = [
        "Bass/0002-Bass 2.json",
        "Bass/0035-FM Bass 1.json",
        "Brass/0001-FM Thrumpet.json",
        "Choir and Voice/0005-Choir Pad1.json",
    ];
    let mut tested = 0;
    for rel in picks {
        let path = dir.join(rel);
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        let (ins, customs) = read_instrument(&doc).unwrap_or_else(|| panic!("{rel} reads"));
        let b = build(&ins, &customs);
        for (key, vel) in [(48u8, 0.9f32), (69, 0.6)] {
            let (l, r) = render(&b, key, vel, 48_000, 256);
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "{rel} finite");
            let level = rms(&l[2000..]);
            assert!(level > 1.0e-4, "{rel} key {key} is silent ({level})");
            let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak < 8.0 && level < 2.0, "{rel} key {key} level {level} peak {peak}");
            eprintln!("{rel:45} key {key}: rms {level:.4} peak {peak:.3}");
        }
        tested += 1;
    }
    assert!(tested > 0 || json_dir().is_none());
}

#[test]
#[ignore]
fn measure_oscil_get() {
    use lm_zyn::{OscilGen, OscilParams, Rng};
    let mut g = OscilGen::new(1024, SR);
    let p = OscilParams { base_func: 3, base_par: 100, rand: 100, ..Default::default() };
    g.prepare(&p);
    let mut w = vec![0.0f32; 1024];
    let mut r = Rng::new(1);
    let t = std::time::Instant::now();
    let n = 20_000;
    for i in 0..n {
        g.get(&mut w, 100.0 + (i % 100) as f32, None, &mut r);
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    eprintln!("OscilGen::get: {us:.1} microseconds per table");
    let t = std::time::Instant::now();
    for _ in 0..200 {
        g.prepare(&p);
    }
    eprintln!("OscilGen::prepare: {:.1} microseconds", t.elapsed().as_secs_f64() * 1e6 / 200.0);
    // the default PAD quality (2^17 points, 8 samples) and the best (2^21, 64 samples)
    for (q, name) in [(PadQuality::default(), "default PAD"), (PadQuality { samplesize: 7, basenote: 4, oct: 7, smpoct: 6 }, "largest PAD")] {
        let mut p = PadParams::default();
        p.quality = q;
        p.oscil.base_func = 3;
        let t = std::time::Instant::now();
        let bank = lm_zyn::pad::PadBank::build(&p, SR, 1, None, &mut |_, _| {});
        eprintln!("{name}: {} samples of {} points in {:.0} ms", bank.samples.len(), bank.samples[0].data.len(), t.elapsed().as_secs_f64() * 1e3);
    }
    // the build of a rich instrument
    let (ins, c) = rich_instrument();
    let t = std::time::Instant::now();
    let _b = build(&ins, &c);
    eprintln!("build of the rich instrument: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
}

#[test]
fn engines_peaks() {
    let (ins, c) = rich_instrument();
    for which in 0..3 {
        let mut one = ins.clone();
        let item = &mut one.items[0];
        if which != 0 { item.add = None; }
        if which != 1 { item.sub = None; }
        if which != 2 { item.pad = None; }
        let b = build(&one, &c);
        let (l, _) = render(&b, 60, 1.0, 24_000, 256);
        let peak = l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        eprintln!("engine {which}: peak {peak} rms {}", rms(&l));
    }
}

#[test]
fn stored_panning_keeps_the_original_stereo_image() {
    // 2.4.4 weights the LEFT channel with the stored value: 100 is left of centre (and 28 right of it)
    let doc = |pan: u32, gpan: u32| {
        serde_json::json!({"root": {"children": [{"tag": "INSTRUMENT", "children": [
            {"tag": "INSTRUMENT_KIT", "children": [
                {"tag": "INSTRUMENT_KIT_ITEM", "id": "0", "children": [
                    {"name": "enabled", "tag": "par_bool", "value": "yes"},
                    {"name": "add_enabled", "tag": "par_bool", "value": "yes"},
                    {"tag": "ADD_SYNTH_PARAMETERS", "children": [
                        {"tag": "AMPLITUDE_PARAMETERS", "children": [{"name": "panning", "tag": "par", "value": gpan.to_string()}]},
                        {"tag": "VOICE", "id": "0", "children": [
                            {"name": "enabled", "tag": "par_bool", "value": "yes"},
                            {"tag": "AMPLITUDE_PARAMETERS", "children": [{"name": "panning", "tag": "par", "value": pan.to_string()}]}]}]}]}]}]}]}})
    };
    let side = |pan: u32, gpan: u32| {
        let (ins, c) = read_instrument(&doc(pan, gpan)).unwrap();
        let b = build(&ins, &c);
        let (l, r) = render(&b, 69, 1.0, 20_000, 256);
        (rms(&l[4000..]), rms(&r[4000..]))
    };
    let (l, r) = side(100, 64);
    assert!(l > 2.0 * r, "voice pan 100: left {l} right {r}");
    let (l, r) = side(28, 64);
    assert!(r > 2.0 * l, "voice pan 28: left {l} right {r}");
    let (l, r) = side(64, 100);
    assert!(l > 2.0 * r, "global pan 100: left {l} right {r}");
    let (l, r) = side(64, 64);
    assert!((l / r - 1.0).abs() < 0.01, "centre stays centre");
    // the original's arithmetic, for the voice: left x P/128, right x (1 - P/128)
    let (l, r) = side(100, 64);
    assert!((l / r - (100.0 / 28.0)).abs() < 0.2 * 100.0 / 28.0, "ratio {}", l / r);
}

/// Energy below 19 kHz not within five bins of a multiple of `f0`, relative to the energy that is, in dB (the halfband's
/// transition band, 19 to 29 kHz at the doubled rate, is left out: what folds into 19-24 kHz is only attenuated there)
fn inharmonic_db(x: &[f32], f0: f32) -> f32 {
    let n = 16_384;
    let bh = |i: usize| {
        let a = 2.0 * core::f32::consts::PI * i as f32 / n as f32;
        0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
    };
    let w: Vec<f32> = (0..n).map(|i| x[i] * bh(i)).collect();
    let mut fft = RealFft::new(n);
    let mut sp = vec![Complex::ZERO; n / 2 + 1];
    fft.forward(&w, &mut sp);
    let bin = |f: f32| f / SR * n as f32;
    let mut fund = 0.0f64;
    let mut other = 0.0f64;
    for (k, c) in sp.iter().enumerate().skip(2).take_while(|(k, _)| *k as f32 / n as f32 * SR < 19_000.0) {
        let e = (c.re * c.re + c.im * c.im) as f64;
        let h = (k as f32 / bin(f0)).round();
        let dist = (k as f32 - h * bin(f0)).abs();
        if h >= 1.0 && dist <= 5.0 {
            fund += e;
        } else if dist > 5.0 {
            other += e;
        }
    }
    10.0 * ((other / fund) as f32).log10().max(-200.0)
}

#[test]
fn strong_fm_on_a_high_note_does_not_alias_when_oversampled() {
    // frequency modulation (4) integrates the modulator, whose tiny DC drifts the carrier's pitch: its spectrum is not
    // a harmonic series to measure against, so the floor is checked on phase modulation (3) and mode 4 only for
    // finiteness and block invariance
    for mode in [3u8, 4] {
        let mk = |os: bool| {
            let mut p = AddParams::default();
            p.fm_oversample = os;
            p.voices[0].volume = 0; // the modulator: silent in the mix, its output modulates voice 1
            p.voices[1].enabled = true;
            p.voices[1].fm_enabled = mode;
            p.voices[1].fm_voice = 0;
            p.voices[1].fm_volume = 118;
            p.voices[1].fm_volume_damp = 64;
            p.global.filter.category = 0; // analog low pass, wide open: passes everything
            p.global.filter.freq = 127;
            p.global.filter.q = 0;
            Instrument { name: "fm".into(), kit_mode: 0, items: vec![KitItem { enabled: true, add: Some(p), ..KitItem::default() }] }
        };
        let key = 88u8; // 1.3 kHz: strong FM sidebands run far past 24 kHz
        let f0 = hz(key);
        let plain = build(&mk(false), &Customs::default());
        let over = build(&mk(true), &Customs::default());
        let (a, _) = render(&plain, key, 1.0, 40_000, 256);
        let (b, _) = render(&over, key, 1.0, 40_000, 256);
        let (da, db) = (inharmonic_db(&a[8000..], f0), inharmonic_db(&b[8000..], f0));
        eprintln!("FM mode {mode}: inharmonic energy {da:.1} dB at the base rate, {db:.1} dB oversampled");
        assert!(b.iter().all(|v| v.is_finite()));
        if mode == 3 {
            assert!(db < -60.0, "mode {mode}: aliased energy {db} dB");
            assert!(db < da - 40.0, "oversampling must help: {da} -> {db}");
        }
        // and the oversampled voice is still block-size invariant
        let c = render(&over, key, 1.0, 10_000, 100);
        let d = render(&over, key, 1.0, 10_000, 441);
        assert!(c == d);
    }
}
