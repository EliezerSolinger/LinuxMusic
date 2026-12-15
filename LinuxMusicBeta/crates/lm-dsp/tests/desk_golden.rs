//! Golden hashes of the desk's renders (the channel strip's stages, each compressor, the master's chain): an
//! optimisation of the desk must leave them as they are, bit for bit (but for the tubes' circuit mode, solved with
//! tables: its renders are checked against the exact formulas by their ESR, see the test). A change that is meant to alter the sound
//! edits the entry here, with the deviation measured (see `docs/analogicos.md`).
//!
//! `LM_GOLDEN=print cargo test --release --test desk_golden -- --nocapture` prints the table.
#![allow(clippy::print_stderr, clippy::disallowed_methods)]

use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings, UNITY_POSITION};
use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, GateMode, GateSettings};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::master::{
    BusCompressor, BusCompressorSettings, BusRatio, MasterAnalog, PreFaders, StereoSection, StereoSettings,
};
use lm_dsp::math::sinf;
use lm_dsp::ssl_eq::{EqSettings, Series};
use lm_dsp::tolerance::ChannelTolerance;

const BLOCK: usize = 256;
const BLOCKS: usize = 80;

/// Loud, quiet and silent stretches, two tones and a little detuned right channel
pub fn input(block: usize) -> Vec<[f32; 2]> {
    let level = match block % 16 {
        0..=6 => 0.45,
        7..=9 => 0.03,
        10..=11 => 0.002,
        12..=13 => 0.9,
        _ => 0.0,
    };
    (0..BLOCK)
        .map(|n| {
            let t = (block * BLOCK + n) as f32 / 48_000.0;
            let tau = std::f32::consts::TAU;
            let l = level * (sinf(t * 220.0 * tau) + 0.4 * sinf(t * 3_100.0 * tau) + 0.1 * sinf(t * 61.0 * tau));
            let r = level * (0.8 * sinf(t * 223.0 * tau) + 0.3 * sinf(t * 2_900.0 * tau));
            [l, r]
        })
        .collect()
}

thread_local! {
    static SAMPLES: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn fnv(h: &mut u64, v: f32) {
    SAMPLES.with(|s| s.borrow_mut().push(v));
    for b in v.to_bits().to_le_bytes() {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x100_0000_01b3);
    }
}

fn base() -> StripSettings {
    StripSettings { drive: GainModel::Flat, ..StripSettings::default() }
}

fn strip_hash(settings: impl Fn(usize) -> StripSettings, tolerance: ChannelTolerance) -> u64 {
    let mut strip = ChannelStrip::new(48_000.0);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in 0..BLOCKS {
        let mut f = input(b);
        strip.process(&mut f, &settings(b), b % 16 < 12, &tolerance, InsertPoint::PostEq, None);
        for x in &f {
            fnv(&mut h, x[0]);
            fnv(&mut h, x[1]);
        }
        let (g, c) = strip.reductions();
        fnv(&mut h, g);
        fnv(&mut h, c);
    }
    finish(h)
}

fn comp(model: CompressorModel, b: usize) -> CompressorSettings {
    CompressorSettings {
        model,
        amount: if b < 40 { 0.6 } else { 0.9 },
        ratio: if b < 60 { 0.55 } else { 0.9 },
        speed: [CompressorSpeed::Fast, CompressorSpeed::Norm, CompressorSpeed::Slow][b / 27 % 3],
        release: 0.4,
        fast: b % 20 < 5,
    }
}

fn eq_all(b: usize, series: Series) -> EqSettings {
    let p = (b % 20) as f32 / 20.0;
    EqSettings {
        on: true,
        series,
        hf: (6.0 - 12.0 * p, 9000.0, b % 3 == 0),
        hmf: (-5.0 + 10.0 * p, 3500.0, 1.4, b % 4 == 0),
        lmf: (7.0 * p, 700.0, 0.8, b % 5 == 0),
        lf: (-4.0 + 8.0 * p, 80.0, false),
    }
}

fn master_hash(variant: usize) -> u64 {
    let mut pre = PreFaders::default();
    let mut stereo = StereoSection::new(48_000.0);
    let mut bus = BusCompressor::new(48_000.0);
    let mut analog = MasterAnalog::new(48_000.0);
    let drive = [GainModel::OpAmp5534, GainModel::OpAmp4558, GainModel::Tube12AX7, GainModel::Flat][variant % 4];
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in 0..BLOCKS {
        let mut f = input(b);
        pre.process(&mut f, [1.0 + 0.2 * (b % 5) as f32, 1.1]);
        analog.process_drive(&mut f, drive, variant >= 4);
        stereo.process(
            &mut f,
            &StereoSettings { width: 130.0, mono_bass: 80.0, bass_frequency: 140.0, air: if b < 50 { 3.0 } else { 0.0 } },
        );
        bus.process(
            &mut f,
            &BusCompressorSettings {
                on: true,
                threshold: -6.0,
                ratio: [BusRatio::Two, BusRatio::Four][variant % 2],
                attack: 2,
                release: if variant < 2 { BusCompressor::AUTO_RELEASE } else { 1 },
                makeup: 2.0,
            },
        );
        analog.process_transformer(&mut f);
        for x in &f {
            fnv(&mut h, x[0]);
            fnv(&mut h, x[1]);
        }
        fnv(&mut h, bus.reduction());
    }
    finish(h)
}

thread_local! {
    /// The samples of each render, in the order of `renders()`
    static DUMPS: std::cell::RefCell<Vec<Vec<f32>>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn finish(h: u64) -> u64 {
    DUMPS.with(|d| d.borrow_mut().push(SAMPLES.with(|s| std::mem::take(&mut *s.borrow_mut()))));
    h
}

/// (name, hash) of every golden render
fn renders() -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    let tol = ChannelTolerance::for_channel(5);
    let none = ChannelTolerance::NONE;
    for model in CompressorModel::DISPLAY_ORDER.into_iter().filter(|m| *m != CompressorModel::Api2500) {
        out.push((
            format!("comp {}", model.key()),
            strip_hash(|b| StripSettings { compressor: comp(model, b), ..base() }, none),
        ));
    }
    for model in GainModel::DISPLAY_ORDER {
        for realistic in [false, true] {
            if realistic && !model.is_tube() {
                continue;
            }
            out.push((
                format!("gain {} real={realistic}", model.key()),
                strip_hash(
                    |b| StripSettings {
                        drive: model,
                        realistic,
                        gain: UNITY_POSITION + 0.2 * ((b % 10) as f32 / 10.0),
                        pad: b % 13 < 3,
                        ..base()
                    },
                    tol,
                ),
            ));
        }
    }
    out.push((
        "filters".into(),
        strip_hash(
            |b| StripSettings {
                high_pass: 40.0 + 3.0 * b as f32,
                high_pass_in: b % 10 < 8,
                low_pass: 18000.0 - 100.0 * b as f32,
                low_pass_in: b % 9 < 7,
                mono_bass: 70.0,
                mono_bass_frequency: 150.0,
                ..base()
            },
            tol,
        ),
    ));
    for series in [Series::G, Series::E] {
        out.push((format!("eq {series:?}"), strip_hash(|b| StripSettings { eq: eq_all(b, series), ..base() }, tol)));
        out.push((
            format!("eq steady {series:?}"),
            strip_hash(|_| StripSettings { eq: eq_all(7, series), ..base() }, tol),
        ));
    }
    out.push((
        "eq one band".into(),
        strip_hash(
            |_| StripSettings { eq: EqSettings { hmf: (6.0, 3000.0, 1.0, false), ..EqSettings::default() }, ..base() },
            none,
        ),
    ));
    for mode in [GateMode::Std, GateMode::Kick, GateMode::Snare, GateMode::Vox, GateMode::Expander, GateMode::Noise] {
        out.push((
            format!("gate {}", mode.key()),
            strip_hash(
                |b| StripSettings { gate: GateSettings::from_mode(-10.0, if b < 70 { 40.0 } else { 0.0 }, mode), ..base() },
                none,
            ),
        ));
    }
    for (name, pre_eq, split) in [("all", false, false), ("pre_eq", true, false), ("split", true, true)] {
        for drive in [GainModel::OpAmp5534, GainModel::Tube12AX7, GainModel::OpAmp4558] {
            out.push((
                format!("strip {name} {}", drive.key()),
                strip_hash(
                    |b| StripSettings {
                        gain: UNITY_POSITION + 0.1,
                        drive,
                        pad: false,
                        realistic: b % 2 == 0,
                        high_pass: 80.0,
                        high_pass_in: true,
                        low_pass: 14000.0,
                        low_pass_in: true,
                        mono_bass: 30.0,
                        mono_bass_frequency: 120.0,
                        pre_eq,
                        split,
                        compressor: comp(CompressorModel::Ssl, b),
                        gate: GateSettings::from_mode(-12.0, 30.0, GateMode::Vox),
                        eq: eq_all(b, if b < 40 { Series::G } else { Series::E }),
                    },
                    tol,
                ),
            ));
        }
    }
    for v in 0..8 {
        out.push((format!("master {v}"), master_hash(v)));
    }
    out
}

/// 15/12: the SSL, Gates Sta-Level, Altec 436C and RCA BA-6A strip compressors are the units' engines now (`strip_units`,
/// as the dbx, 1176, LA-2A, 670 and API 2500 before them), so these rows were re-recorded after that change, on purpose:
/// `comp ssl`, `comp gates-sta-level`, `comp altec436`, `comp rca-ba6a`, and the nine `strip all|pre_eq|split` rows, whose
/// compressor is the SSL (the 12ax7 ones are the exact formulas' hashes, as before). Every other row is the one recorded
/// before the desk's optimisation, bit for bit.
///
/// Recorded before the desk's optimisation (commit of this file); the API 2500 entry is the strip's behavioural
/// engine, which the real unit replaced (`comp api2500` is therefore not in the list)
const GOLDEN: &[(&str, u64)] = &[
    ("comp ssl", 0xe319714770c84afe),
    ("comp dbx160", 0x284ccba02c738d3c),
    ("comp urei1176", 0x3930c06c18e36422),
    ("comp la2a", 0x97e0eca28663bcf9),
    ("comp fairchild670", 0xadd8b1f349ce0ba5),
    ("comp gates-sta-level", 0x57c2f75962c9f762),
    ("comp altec436", 0x77a4bbfc68822913),
    ("comp rca-ba6a", 0x5671840044a84cf4),
    ("gain flat real=false", 0xae79bc5e3a5cd26c),
    ("gain 4558 real=false", 0xdb3a9b1ea7ca7c4a),
    ("gain tl072 real=false", 0xaa10c1c7c0b0b427),
    ("gain 5534 real=false", 0xe1ac6469c128a582),
    ("gain 12ax7 real=false", 0x0cd0685244eeea4b),
    ("gain 12ax7 real=true", 0x4b6f99ac549c6ac9),
    ("gain 12ax7-vintage real=false", 0x4f5bb9ab3f6d1704),
    ("gain 12ax7-vintage real=true", 0x50b6e78a17a6666c),
    ("gain 12ax7-hot real=false", 0xb5373e9cb48d0b7b),
    ("gain 12ax7-hot real=true", 0x26e6234f80a3b46e),
    ("gain 12at7 real=false", 0x5478a7f5cee37448),
    ("gain 12at7 real=true", 0x7db85c9d16d7eef6),
    ("gain 12au7 real=false", 0x30a6aef4ac3053d8),
    ("gain 12au7 real=true", 0x35e835ef74a466fc),
    ("filters", 0x259c00275f15043e),
    ("eq G", 0xc94b6bd105876619),
    ("eq steady G", 0xa9c6f1d519192492),
    ("eq E", 0xf32f1553369feecf),
    ("eq steady E", 0x67e4b15304a92e58),
    ("eq one band", 0xb714cd926421a8ff),
    ("gate std", 0x6e16a701a5f32766),
    ("gate kick", 0x32110cfa68b1c6fc),
    ("gate snare", 0x0f01ff649d9b1dd0),
    ("gate vox", 0x6e16a701a5f32766),
    ("gate expander", 0x6e16a701a5f32766),
    ("gate noise", 0x6e16a701a5f32766),
    ("strip all 5534", 0x6a0233a429d02b6d),
    ("strip all 12ax7", 0x57e7aaa5bf14fb24),
    ("strip all 4558", 0x176459a3fefbfc7e),
    ("strip pre_eq 5534", 0xa214cdd753957645),
    ("strip pre_eq 12ax7", 0x31dfd43ec123cd09),
    ("strip pre_eq 4558", 0x53136fa718c92aeb),
    ("strip split 5534", 0xeeaa1c253f1678fc),
    ("strip split 12ax7", 0x82083b2c56ed7da3),
    ("strip split 4558", 0x20f79e10238e3f36),
    ("master 0", 0xcd88eed5fa6c4764),
    ("master 1", 0xd3b9c6106560646f),
    ("master 2", 0x2e1cbad4c3377d3e),
    ("master 3", 0x8f0e9385caaad015),
    ("master 4", 0x76502d6d1956f59a),
    ("master 5", 0xc25545423b963537),
    ("master 6", 0x65cf42a1aa85dd46),
    ("master 7", 0x8f0e9385caaad015),
];

/// The renders that run a tube's circuit mode (a gain stage with `realistic`, a strip or the master with a tube in
/// circuit mode): solved with tables of Koren's currents, so not bit for bit what the exact formulas gave
fn is_circuit(name: &str) -> bool {
    name.ends_with("real=true") || (name.starts_with("strip ") && name.ends_with("12ax7")) || name == "master 6"
}

/// The samples of the render @p i of the last `renders()` call
fn dump(i: usize) -> Vec<f32> {
    DUMPS.with(|d| d.borrow()[i].clone())
}

#[test]
fn the_desks_renders_are_bit_for_bit_the_golden_ones() {
    DUMPS.with(|d| d.borrow_mut().clear());
    let all = renders();
    if let Ok(dir) = std::env::var("LM_GOLDEN_DUMP") {
        // The renders' samples, for measuring what a change that is meant to alter the sound alters
        for (i, (n, _)) in all.iter().enumerate() {
            let bytes: Vec<u8> = dump(i).iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(format!("{dir}/{}.f32", n.replace([' ', '='], "_")), bytes).unwrap();
        }
        return;
    }
    if std::env::var("LM_GOLDEN").as_deref() == Ok("print") {
        // (the circuit renders' golden hashes are the exact formulas' ones: see below)
        lm_dsp::gain_stage::use_exact_tube_circuit(true);
        let exact = renders();
        lm_dsp::gain_stage::use_exact_tube_circuit(false);
        for ((n, h), (_, e)) in all.iter().zip(&exact) {
            eprintln!("    (\"{n}\", {:#018x}),", if is_circuit(n) { e } else { h });
        }
        return;
    }
    assert!(!GOLDEN.is_empty(), "no golden hashes recorded");
    for (name, hash) in &all {
        match GOLDEN.iter().find(|(n, _)| n == name) {
            // (the circuit renders are checked below, against the exact formulas)
            Some((_, g)) => {
                if !is_circuit(name) {
                    assert_eq!(hash, g, "{name}");
                }
            }
            None => panic!("{name} has no golden hash"),
        }
    }
    for (n, _) in GOLDEN {
        assert!(all.iter().any(|(m, _)| m == n), "{n} is golden but not rendered");
    }

    // The circuit renders, by the tables, against the same renders with the exact `libm` formulas: the exact ones are
    // still bit for bit the golden ones (the reference is what it was), and the tables deviate from them by an ESR
    // (error energy over signal energy) under -100 dB
    let fast: Vec<Vec<f32>> = (0..all.len()).map(dump).collect();
    DUMPS.with(|d| d.borrow_mut().clear());
    lm_dsp::gain_stage::use_exact_tube_circuit(true);
    let exact = renders();
    lm_dsp::gain_stage::use_exact_tube_circuit(false);
    let mut checked = 0;
    for (i, (name, hash)) in exact.iter().enumerate() {
        if !is_circuit(name) {
            continue;
        }
        let golden = GOLDEN.iter().find(|(n, _)| n == name).unwrap().1;
        assert_eq!(*hash, golden, "{name}: the exact reference has changed");
        let reference = dump(i);
        let (mut error, mut energy, mut largest) = (0.0f64, 0.0f64, 0.0f32);
        for (a, b) in fast[i].iter().zip(&reference) {
            error += f64::from(a - b).powi(2);
            energy += f64::from(*b).powi(2);
            largest = largest.max((a - b).abs());
        }
        let esr_db = 10.0 * (error / energy).log10();
        eprintln!("{name}: ESR {esr_db:.1} dB, largest difference {largest:.2e}");
        assert!(esr_db < -100.0, "{name}: ESR {esr_db} dB");
        assert!(largest < 1e-4, "{name}: largest difference {largest}");
        checked += 1;
    }
    assert_eq!(checked, 9, "the circuit renders");
}
