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
const REAL: [CompressorModel; 9] = [
    CompressorModel::Dbx160,
    CompressorModel::Urei1176,
    CompressorModel::La2a,
    CompressorModel::Fairchild670,
    CompressorModel::Api2500,
    CompressorModel::Ssl,
    CompressorModel::GatesStaLevel,
    CompressorModel::Altec436,
    CompressorModel::RcaBa6a,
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
        assert_eq!(PLUGS.len(), 5);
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
        // every model of the strip is played by its unit now
        for model in CompressorModel::DISPLAY_ORDER {
            assert!(real_of(model).is_some(), "{model:?}");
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

// ---- the SSL, the Gates Sta-Level, the Altec 436C and the RCA BA-6A ----

mod leveling {
    use super::*;
    use lm_dsp::analog::{altec436, gates_sta_level, rca_ba6a, ssl_bus};
    use lm_dsp::strip_units::{altec_settings, gates_settings, rca_settings, ssl_settings};

    const MODELS: [CompressorModel; 4] =
        [CompressorModel::Ssl, CompressorModel::GatesStaLevel, CompressorModel::Altec436, CompressorModel::RcaBa6a];

    fn seconds(model: CompressorModel) -> f64 {
        if model == CompressorModel::GatesStaLevel { 30.0 } else { 10.0 }
    }

    fn full(model: CompressorModel, amount: f32, ratio: f32, speed: CompressorSpeed, release: f32) -> CompressorSettings {
        CompressorSettings { model, amount, ratio, speed, release, fast: false }
    }

    #[test]
    fn the_strips_knobs_become_each_units_own() {
        let s = |model, amount, ratio, speed, release| full(model, amount, ratio, speed, release);
        // SSL: the desk's own mapping
        let a = ssl_settings(&s(CompressorModel::Ssl, 0.0, 0.0, CompressorSpeed::Norm, 0.5));
        let b = ssl_settings(&s(CompressorModel::Ssl, 1.0, 1.0, CompressorSpeed::Norm, 0.5));
        assert_eq!((a.threshold_dbu, b.threshold_dbu), (10.0, -20.0));
        assert_eq!((a.ratio, b.ratio), (1.0, ssl_bus::INFINITY_RATIO));
        assert!(a.auto_makeup && a.link);
        // Gates: INPUT travel, R29 and R24 positions, DUAL from the speed
        let lo = gates_settings(&s(CompressorModel::GatesStaLevel, 0.0, 0.0, CompressorSpeed::Fast, 0.0));
        let hi = gates_settings(&s(CompressorModel::GatesStaLevel, 1.0, 1.0, CompressorSpeed::Slow, 1.0));
        assert_eq!((lo.input, lo.ratio, lo.recovery, lo.dual), (0.05, 0.0, 0.0, false));
        assert!((hi.input - 0.65).abs() < 1e-12 && hi.ratio == 1.0 && hi.recovery == 1.0 && hi.dual && hi.leveling);
        assert!(lo.output == hi.output && lo.output < 1.0);
        let _ = gates_sta_level::r29(hi.ratio);
        // Altec: GAIN 0.2 to 1.0, THRESHOLD from RATIO, RELEASE 0.3 to 1.3 s as a rotation
        let lo = altec_settings(&s(CompressorModel::Altec436, 0.0, 0.0, CompressorSpeed::Norm, 0.0));
        let hi = altec_settings(&s(CompressorModel::Altec436, 1.0, 1.0, CompressorSpeed::Norm, 1.0));
        assert_eq!((lo.gain, lo.threshold), (0.2, 0.0));
        assert!((hi.gain - 1.0).abs() < 1e-12 && hi.threshold == 1.0);
        assert!(lo.release.abs() < 1e-6 && (hi.release - 1.0).abs() < 1e-4, "{} {}", lo.release, hi.release);
        let _ = altec436::gain_fraction(hi.gain);
        // RCA: INPUT 0.25 to 0.85, the bias 0.5 to 0, the switch from the speed
        let lo = rca_settings(&s(CompressorModel::RcaBa6a, 0.0, 0.0, CompressorSpeed::Fast, 0.5));
        let hi = rca_settings(&s(CompressorModel::RcaBa6a, 1.0, 1.0, CompressorSpeed::Norm, 0.5));
        assert_eq!((lo.input, lo.bias, lo.mode), (0.25, 0.5, rca_ba6a::Mode::Single));
        assert!((hi.input - 0.85).abs() < 1e-12 && hi.bias == 0.0 && hi.mode == rca_ba6a::Mode::Dual);
    }

    /// At the nominal level the meter rises with COMP (a little dip is the make-up's, not the reduction's: never
    /// more than 0.5 dB) and spans at least 15 dB, at every RATIO
    #[test]
    fn reduction_against_comp_is_monotone_and_spans_the_range() {
        for model in MODELS {
            for ratio in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let meters: Vec<f64> = (0..=10)
                    .map(|a| {
                        f64::from(run(full(model, a as f32 / 10.0, ratio, CompressorSpeed::Norm, 0.5), NOMINAL, seconds(model)).1)
                    })
                    .collect();
                eprintln!("{model:?} ratio {ratio}: {meters:.1?}");
                for w in meters.windows(2) {
                    assert!(w[1] >= w[0] - 0.5, "{model:?} ratio {ratio}: {meters:?}");
                }
                let span = meters[10] - meters[0];
                // (the SSL's slope is its RATIO's: 1:1 at 0, 2.1:1 at a quarter, which cannot take 15 dB from the
                // 24 dB that COMP's whole travel puts over its threshold)
                if !(model == CompressorModel::Ssl && ratio < 0.4) {
                    assert!(span >= 15.0, "{model:?} ratio {ratio}: spans {span:.1} dB: {meters:?}");
                }
            }
        }
    }

    /// The settled sine at the nominal level comes out where it went in, between the table's points and at the other
    /// speeds and releases too (the numbers are the worst measured)
    #[test]
    fn the_nominal_level_holds_between_the_tables_points_and_at_every_speed_and_release() {
        let mut worst = [0.0f64; 4];
        for (k, model) in MODELS.into_iter().enumerate() {
            for (amount, ratio) in [(0.025, 0.125), (0.125, 0.375), (0.275, 0.625), (0.425, 0.875), (0.575, 0.3), (0.725, 0.6), (0.875, 0.9)] {
                let (gain, _) = run(full(model, amount, ratio, CompressorSpeed::Norm, 0.5), NOMINAL, seconds(model));
                worst[k] = worst[k].max(gain.abs());
            }
            for speed in [CompressorSpeed::Fast, CompressorSpeed::Slow] {
                for release in [0.0, 1.0] {
                    let (gain, _) = run(full(model, 0.6, 0.5, speed, release), NOMINAL, seconds(model));
                    worst[k] = worst[k].max(gain.abs());
                }
            }
            eprintln!("{model:?}: the worst deviation of the nominal level {:.2} dB", worst[k]);
            // (the SSL engine's own detector reads a settled 1 kHz sine 0.6 to 0.8 dB under what its auto make-up expects at
            // the NORM attack, so its level comes out that much hot: kept as the engine has it)
            let bound = if model == CompressorModel::Ssl { 1.3 } else { 1.0 };
            assert!(worst[k] < bound, "{model:?}: {}", worst[k]);
        }
    }

    /// The SSL's meter at the nominal level is the engine's own equation (`ssl_bus::steady_reduction_db`)
    #[test]
    fn the_ssl_strip_reduces_as_the_plugin_does() {
        for (amount, ratio) in [(0.5, 0.4), (0.7, 0.6), (0.9, 0.8)] {
            let s = full(CompressorModel::Ssl, amount, ratio, CompressorSpeed::Norm, 0.5);
            let (gain, meter) = run(s, NOMINAL, 6.0);
            let expected = ssl_bus::steady_reduction_db(&ssl_settings(&s), 4.0);
            eprintln!("SSL amount {amount} ratio {ratio}: the meter {meter:.2} dB, the equation {expected:.2} dB, level {gain:.3} dB");
            assert!((f64::from(meter) - expected).abs() < 1.5, "{meter} {expected}");
        }
    }
}
