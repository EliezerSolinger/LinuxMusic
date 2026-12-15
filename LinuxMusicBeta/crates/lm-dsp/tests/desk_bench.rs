//! What the desk costs: one channel strip, stage by stage and whole, every compressor model, and the master bus, in
//! % of a core at 48 kHz, and how many channels fit in 50 % of a core. Not a test:
//! `cargo test --release -p lm-dsp --test desk_bench -- --ignored --nocapture`
#![allow(clippy::print_stderr)]

use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings, UNITY_POSITION};
use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, GateMode, GateSettings};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::master::{
    BusCompressor, BusCompressorSettings, BusRatio, MasterAnalog, PreFaders, StereoSection, StereoSettings,
};
use lm_dsp::math::sinf;
use lm_dsp::ssl_eq::{EqSettings, Series};
use lm_dsp::tolerance::ChannelTolerance;

const RATE: f32 = 48_000.0;
const BLOCK: usize = 256;
const SECONDS: usize = 3;

/// A steady, busy signal at -10 dBFS peak: it exercises every section (the gate open, the compressor reducing)
fn blocks() -> Vec<Vec<[f32; 2]>> {
    (0..SECONDS * 48_000 / BLOCK)
        .map(|b| {
            (0..BLOCK)
                .map(|n| {
                    let t = (b * BLOCK + n) as f32 / RATE;
                    let tau = std::f32::consts::TAU;
                    let l = 0.22 * sinf(t * 220.0 * tau) + 0.1 * sinf(t * 3100.0 * tau) + 0.05 * sinf(t * 61.0 * tau);
                    let r = 0.2 * sinf(t * 223.0 * tau) + 0.09 * sinf(t * 2900.0 * tau);
                    [l * 1.5, r * 1.5]
                })
                .collect()
        })
        .collect()
}

/// % of a core of @p run over the signal (best of three)
fn cost(mut run: impl FnMut(&mut Vec<[f32; 2]>, usize)) -> f64 {
    // LM_BENCH_EXACT=1: the tubes' circuit mode with the exact `libm` formulas, what it cost before its tables
    lm_dsp::gain_stage::use_exact_tube_circuit(std::env::var("LM_BENCH_EXACT").is_ok());
    let input = blocks();
    let mut best = f64::MAX;
    for _ in 0..7 {
        let t = std::time::Instant::now();
        for (b, block) in input.iter().enumerate() {
            let mut f = block.clone();
            run(&mut f, b);
            std::hint::black_box(&f);
        }
        best = best.min(t.elapsed().as_secs_f64());
    }
    best / SECONDS as f64 * 100.0
}

fn strip(settings: StripSettings) -> f64 {
    let mut s = ChannelStrip::new(RATE);
    let tol = ChannelTolerance::for_channel(3);
    cost(move |f, _| s.process(f, &settings, true, &tol, InsertPoint::PostEq, None))
}

fn base() -> StripSettings {
    StripSettings { drive: GainModel::Flat, ..StripSettings::default() }
}

fn comp(model: CompressorModel) -> CompressorSettings {
    CompressorSettings { model, amount: 0.6, ratio: 0.55, speed: CompressorSpeed::Norm, release: 0.4, fast: false }
}

fn eq() -> EqSettings {
    EqSettings {
        on: true,
        series: Series::G,
        hf: (4.0, 9000.0, false),
        hmf: (-3.0, 3500.0, 1.4, false),
        lmf: (3.0, 700.0, 0.8, false),
        lf: (3.0, 80.0, false),
    }
}

fn all_on(compressor: CompressorModel) -> StripSettings {
    StripSettings {
        gain: UNITY_POSITION + 0.1,
        drive: GainModel::OpAmp5534,
        pad: false,
        realistic: false,
        high_pass: 80.0,
        high_pass_in: true,
        low_pass: 14000.0,
        low_pass_in: true,
        mono_bass: 30.0,
        mono_bass_frequency: 120.0,
        pre_eq: false,
        split: false,
        compressor: comp(compressor),
        gate: GateSettings::from_mode(-30.0, 30.0, GateMode::Vox),
        eq: eq(),
    }
}

fn master(drive: GainModel, realistic: bool) -> f64 {
    let (mut pre, mut stereo, mut bus, mut analog) =
        (PreFaders::default(), StereoSection::new(RATE), BusCompressor::new(RATE), MasterAnalog::new(RATE));
    cost(move |f, _| {
        pre.process(f, [0.9, 0.9]);
        analog.process_drive(f, drive, realistic);
        stereo.process(f, &StereoSettings { width: 130.0, mono_bass: 80.0, bass_frequency: 140.0, air: 3.0 });
        bus.process(
            f,
            &BusCompressorSettings {
                on: true,
                threshold: -6.0,
                ratio: BusRatio::Four,
                attack: 2,
                release: BusCompressor::AUTO_RELEASE,
                makeup: 2.0,
            },
        );
        analog.process_transformer(f);
    })
}

type Rows = Vec<(String, Box<dyn Fn() -> f64>)>;

fn add(rows: &mut Rows, name: impl Into<String>, f: impl Fn() -> f64 + 'static) {
    rows.push((name.into(), Box::new(f)));
}

#[test]
#[ignore]
fn cost_table() {
    // LM_BENCH_ONLY=text runs only the rows whose name has it, LM_BENCH_REPS times each (to attach a profiler)
    let only = std::env::var("LM_BENCH_ONLY").ok();
    let reps: usize = std::env::var("LM_BENCH_REPS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut rows: Rows = Vec::new();
    add(&mut rows, "strip: neutral (flat)", || strip(base()));
    add(&mut rows, "strip: HPF 18 dB/oct", || strip(StripSettings { high_pass: 80.0, high_pass_in: true, ..base() }));
    add(&mut rows, "strip: LPF 12 dB/oct", || strip(StripSettings { low_pass: 14000.0, low_pass_in: true, ..base() }));
    add(&mut rows, "strip: mono bass", || {
        strip(StripSettings { mono_bass: 30.0, mono_bass_frequency: 120.0, ..base() })
    });
    add(&mut rows, "strip: EQ 4 bands (G)", || strip(StripSettings { eq: eq(), ..base() }));
    add(&mut rows, "strip: EQ 1 band", || {
        strip(StripSettings { eq: EqSettings { hmf: (6.0, 3000.0, 1.0, false), ..EqSettings::default() }, ..base() })
    });
    add(&mut rows, "strip: gate", || {
        strip(StripSettings { gate: GateSettings::from_mode(-30.0, 30.0, GateMode::Vox), ..base() })
    });
    add(&mut rows, "strip: pad + pot gain", || strip(StripSettings { pad: true, gain: 0.5, ..base() }));
    for model in GainModel::DISPLAY_ORDER {
        for realistic in [false, true] {
            if realistic && !model.is_tube() {
                continue;
            }
            add(
                &mut rows,
                format!("strip: preamp {}{}", model.key(), if realistic { " (circuit)" } else { "" }),
                move || strip(StripSettings { drive: model, realistic, gain: UNITY_POSITION + 0.1, ..base() }),
            );
        }
    }
    for model in CompressorModel::DISPLAY_ORDER {
        add(&mut rows, format!("strip: comp {}", model.key()), move || {
            strip(StripSettings { compressor: comp(model), ..base() })
        });
    }
    for model in CompressorModel::DISPLAY_ORDER {
        add(&mut rows, format!("strip: ALL ON, comp {}", model.key()), move || strip(all_on(model)));
    }
    add(&mut rows, "master: 5534 + stereo + bus comp + transformer", || master(GainModel::OpAmp5534, false));
    add(&mut rows, "master: 12AX7 + stereo + bus comp + transformer", || master(GainModel::Tube12AX7, false));
    add(&mut rows, "master: 12AX7 circuit + stereo + bus comp + transformer", || master(GainModel::Tube12AX7, true));
    let mut done: Vec<(String, f64)> = Vec::new();
    for (name, f) in &rows {
        if only.as_ref().is_some_and(|o| match o.strip_prefix('=') {
            Some(exact) => name != exact,
            None => !name.contains(o.as_str()),
        }) {
            continue;
        }
        let mut c = 0.0;
        for _ in 0..reps {
            c = f();
        }
        done.push((name.clone(), c));
    }
    done.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    eprintln!("{:<62} {:>9} {:>11}", "stage (48 kHz, stereo)", "% core", "ch in 50 %");
    for (name, c) in &done {
        eprintln!("{name:<62} {c:>9.3} {:>11.0}", 50.0 / c);
    }
}
