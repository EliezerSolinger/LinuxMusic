//! The channel strip's compressors that are the real units (`strip_units`): through the strip's own `ChannelCompressor`,
//! a sine at the nominal level (+4 dBu RMS, -21 dBFS RMS, a sample peak of -18) comes out where it went in at every setting (the make-up's
//! tables), a louder one is compressed, the meter shows the reduction, and the controls move the compression the
//! way their names say.
#![allow(clippy::print_stderr)]

use lm_dsp::dynamics::{ChannelCompressor, CompressorModel, CompressorSettings, CompressorSpeed, DBU_TO_DBFS};
use lm_dsp::math::{log10, pow, sin};

const RATE: f32 = 48000.0;
/// dBFS RMS of +4 dBu, the desk's nominal
const NOMINAL: f64 = 4.0 + DBU_TO_DBFS as f64;
const REAL: [CompressorModel; 5] = [
    CompressorModel::Dbx160,
    CompressorModel::Urei1176,
    CompressorModel::La2a,
    CompressorModel::Fairchild670,
    CompressorModel::Api2500,
];

fn settings(model: CompressorModel, amount: f32, ratio: f32) -> CompressorSettings {
    CompressorSettings { model, amount, ratio, speed: CompressorSpeed::Norm, release: 0.5, fast: false }
}

/// The gain (dB) and the meter after @p seconds of a sine at @p dbfs_rms (`NOMINAL` is the desk's)
fn run(s: CompressorSettings, dbfs_rms: f64, seconds: f64) -> (f64, f32) {
    let mut c = ChannelCompressor::new(RATE);
    c.begin(s);
    let peak = pow(10.0, (dbfs_rms + 3.0103) / 20.0) as f32;
    let n = (seconds * f64::from(RATE)) as usize;
    let window = (0.4 * f64::from(RATE)) as usize;
    let (mut input, mut output) = (0.0f64, 0.0f64);
    for i in 0..n {
        let x = peak * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
        let (mut l, mut r) = (x, x);
        c.process(&mut l, &mut r);
        if i >= n - window {
            input += f64::from(x) * f64::from(x);
            output += f64::from(l) * f64::from(l);
        }
    }
    (10.0 * log10(output / input), c.reduction())
}

#[test]
fn the_nominal_level_comes_out_where_it_went_in() {
    for model in REAL {
        let seconds = if model == CompressorModel::La2a { 8.0 } else { 4.0 };
        for amount in [0.0, 0.15, 0.3, 0.5, 0.65, 0.8, 1.0] {
            for ratio in [0.2, 0.5, 0.8, 1.0] {
                let (gain, _) = run(settings(model, amount, ratio), NOMINAL, seconds);
                assert!(gain.abs() < 1.2, "{model:?} amount {amount} ratio {ratio}: {gain:.2} dB");
            }
        }
    }
}

#[test]
fn a_louder_signal_is_compressed_and_the_meter_shows_it() {
    for model in REAL {
        let seconds = if model == CompressorModel::La2a { 8.0 } else { 3.0 };
        let s = settings(model, 0.5, 0.6);
        let (nominal, _) = run(s, NOMINAL, seconds);
        let (loud, reduction) = run(s, NOMINAL + 10.0, seconds);
        eprintln!(
            "{model:?}: 10 dB over nominal comes out {:.1} dB over, the meter {reduction:.1} dB",
            loud - nominal + 10.0
        );
        // (the 670 limits harder than it compresses: all within the 10 dB's worth)
        assert!(loud - nominal < 8.0, "{model:?}: {loud} vs {nominal}");
        assert!(reduction > 1.0, "{model:?}: {reduction}");
    }
}

#[test]
fn more_comp_compresses_more() {
    for model in REAL {
        let seconds = if model == CompressorModel::La2a { 8.0 } else { 3.0 };
        let (_, low) = run(settings(model, 0.2, 0.6), NOMINAL, seconds);
        let (_, high) = run(settings(model, 0.8, 0.6), NOMINAL, seconds);
        eprintln!("{model:?}: the meter {low:.1} dB at COMP 0.2, {high:.1} dB at 0.8");
        assert!(high >= low, "{model:?}: {low} {high}");
    }
}

/// Changing the model at run time allocates nothing and stays finite (the strip's models all prepared at once)
#[test]
fn changing_models_stays_finite() {
    let mut c = ChannelCompressor::new(RATE);
    for (i, model) in CompressorModel::DISPLAY_ORDER.iter().cycle().take(40).enumerate() {
        c.begin(settings(*model, 0.5, 0.5));
        for n in 0..2000 {
            let x = 0.3 * sin(2.0 * std::f64::consts::PI * 440.0 * (i * 2000 + n) as f64 / f64::from(RATE)) as f32;
            let (mut l, mut r) = (x, -x);
            c.process(&mut l, &mut r);
            assert!(l.is_finite() && r.is_finite(), "{model:?}");
        }
    }
}

/// A hard onset into a unit that has not engaged (a switch of model on a hot signal, as `ab/cases.json`'s
/// comp-model-change: 0.8 of full scale into the 670 with its make-up on) never goes over full scale by more than the
/// ceiling's bend
#[test]
fn a_hard_onset_stays_under_the_ceiling() {
    for model in REAL {
        let mut c = ChannelCompressor::new(RATE);
        c.begin(settings(CompressorModel::Ssl, 0.7, 0.7));
        let sine = |n: usize| 0.8 * sin(2.0 * std::f64::consts::PI * 440.0 * n as f64 / f64::from(RATE)) as f32;
        for n in 0..12032 {
            let (mut l, mut r) = (sine(n), sine(n));
            c.process(&mut l, &mut r);
        }
        c.begin(settings(model, 0.7, 0.7));
        let mut peak = 0.0f32;
        for n in 12032..24000 {
            let (mut l, mut r) = (sine(n), sine(n));
            c.process(&mut l, &mut r);
            peak = peak.max(l.abs()).max(r.abs());
        }
        eprintln!("{model:?}: peak {peak:.2} after the switch");
        assert!(peak <= 1.0, "{model:?}: {peak}");
    }
}

// ---- the API 2500, and the hook the other units plug into ----

mod plugged {
    use super::*;
    use lm_dsp::analog::api2500::{self, Api2500, Api2500Settings, Topology};
    use lm_dsp::strip_units::{PLUGS, StripEngine, api2500_settings, makeup_db, pre_gain_db, real_of};

    #[test]
    fn the_strips_knobs_become_the_2500s_own() {
        let s = |amount, ratio, speed, release| CompressorSettings {
            model: CompressorModel::Api2500,
            amount,
            ratio,
            speed,
            release,
            fast: false,
        };
        let top = api2500_settings(&s(0.0, 0.01, CompressorSpeed::Fast, 0.0));
        let bottom = api2500_settings(&s(1.0, 1.0, CompressorSpeed::Slow, 1.0));
        // THRESH: +10 to -20 dBu, within the 2500's -20 to +20
        assert_eq!((top.threshold_dbu, bottom.threshold_dbu), (10.0, -20.0));
        // RATIO: the seven marks, 1.5:1 to infinity
        assert_eq!(top.ratio, 1.5);
        assert_eq!(bottom.ratio, api2500::INFINITY_RATIO);
        // ATTACK 0.3 / 3 / 30 ms, and RELEASE the 2500's variable (50 ms to 3 s)
        assert_eq!((top.attack, bottom.attack), (0.0003, 0.03));
        assert!((top.release - 0.05).abs() < 1e-6 && (bottom.release - 3.0).abs() < 1e-4, "{}", bottom.release);
        // TYPE OLD, auto make-up, the pair linked, the same settings the plugin's units take
        assert_eq!(top.topology, Topology::FeedBack);
        assert!(!top.manual_gain && top.link == 1.0 && top.compress_in && !top.bypass);
        let mut unit = Api2500::new(48_000.0, None, 2);
        unit.set(&top);
        unit.set(&Api2500Settings::default());
    }

    /// The steady reduction of the strip's 2500 at the nominal level is the plugin's (its own equation)
    #[test]
    fn the_strip_reduces_as_the_plugin_does() {
        for (amount, ratio) in [(0.5, 0.4), (0.7, 0.6), (0.9, 0.8)] {
            let s = settings(CompressorModel::Api2500, amount, ratio);
            let (_, meter) = run(s, NOMINAL, 4.0);
            let expected = api2500::steady_reduction_db(&api2500_settings(&s), 4.0);
            eprintln!("amount {amount} ratio {ratio}: the meter {meter:.2} dB, the plugin's equation {expected:.2} dB");
            assert!((f64::from(meter) - expected).abs() < 1.5, "{meter} {expected}");
        }
    }

    #[test]
    fn the_hooks_rows_agree_with_the_models() {
        assert_eq!(PLUGS.len(), 1);
        for p in PLUGS.iter() {
            assert_eq!(real_of(p.model), Some(p.real));
            let s = settings(p.model, 0.6, 0.6);
            assert!(pre_gain_db(p.real, &s).is_finite() && makeup_db(p.real, &s).is_finite());
            let mut e = (p.make)(48_000.0);
            e.set(&s);
            let mut frame = [0.1f32, -0.1];
            e.process(&mut frame);
            assert!(frame.iter().all(|x| x.is_finite()));
            e.reset();
        }
        // the models without an engine yet stay behavioural, whatever is plugged
        for model in
            [CompressorModel::Ssl, CompressorModel::GatesStaLevel, CompressorModel::Altec436, CompressorModel::RcaBa6a]
        {
            assert!(real_of(model).is_none(), "{model:?}");
        }
    }

    /// A unit of the hook is any engine with the trait: the strip's pre and make-up come from its row
    #[derive(Debug)]
    struct Halver;
    impl StripEngine for Halver {
        fn set(&mut self, _: &CompressorSettings) {}
        fn reset(&mut self) {}
        fn process(&mut self, frame: &mut [f32; 2]) {
            frame[0] *= 0.5;
            frame[1] *= 0.5;
        }
        fn reduction(&self) -> f32 {
            6.0
        }
    }

    #[test]
    fn any_engine_with_the_trait_can_be_boxed_into_the_hook() {
        let mut e: Box<dyn StripEngine> = Box::new(Halver);
        let mut f = [1.0f32, 1.0];
        e.process(&mut f);
        assert_eq!((f, e.reduction()), ([0.5, 0.5], 6.0));
    }
}
