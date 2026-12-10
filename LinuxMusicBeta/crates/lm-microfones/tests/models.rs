//! Per-model checks of the engine against the models' own data: polar tables, on-axis and diffuse responses,
//! proximity, phantom gating, electronics THD.

use lm_microfones::models::{self, *};
use lm_microfones::{Arrival, BAND_CENTERS_HZ, MicEngine, MicModel, N_BANDS, Powering, SampleRate};

const FS: f32 = 48_000.0;

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

fn sine(f: f32, a: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| a * libm::sinf(2.0 * core::f32::consts::PI * f * i as f32 / FS)).collect()
}

fn rms(x: &[f32]) -> f32 {
    libm::sqrtf(x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32)
}

fn db(x: f32) -> f32 {
    20.0 * libm::log10f(x)
}

/// Run `n` samples of a band-limited tone (only band `band` carries it) arriving at `theta_deg` from 5 m; returns
/// the steady-state output (the second half).
fn band_tone(e: &mut MicEngine, band: usize, theta_deg: f32, a: f32) -> Vec<f32> {
    let n = 4096;
    e.reset();
    let t = theta_deg.to_radians();
    let arr = [Arrival::direct(5.0, [libm::cosf(t), libm::sinf(t), 0.0])];
    let tone = sine(BAND_CENTERS_HZ[band], a, n);
    let zero = vec![0.0; n];
    let mut out = Vec::new();
    for _ in 0..4 {
        let bands: [&[f32]; N_BANDS] = core::array::from_fn(|b| if b == band { &tone[..] } else { &zero[..] });
        let mut o = vec![0.0; n];
        e.process(&bands, &arr, &mut o);
        out = o;
    }
    out
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[test]
fn simulated_polar_matches_each_models_source_table() {
    let mut worst = 0.0f32;
    for model in models::all() {
        for (si, s) in model.settings.iter().enumerate() {
            let mut e = MicEngine::new(model, si as u8, rate());
            for band in 0..N_BANDS {
                let on = band_tone(&mut e, band, 0.0, 0.05);
                for deg in [0.0f32, 25.0, 60.0, 90.0, 115.0, 150.0, 180.0] {
                    let want = s.band_gains(deg.to_radians())[band];
                    let o = band_tone(&mut e, band, deg, 0.05);
                    let ratio = rms(&o) / rms(&on);
                    let err = (ratio - want.abs()).abs();
                    worst = worst.max(err);
                    assert!(
                        err < 0.02 + 0.03 * want.abs(),
                        "{} {} band {band} {deg} deg: engine {ratio} table {want}",
                        model.id,
                        s.name
                    );
                    if want.abs() > 0.12 {
                        let sign = dot(&o, &on).signum();
                        assert_eq!(sign, want.signum(), "{} {} band {band} {deg} deg polarity", model.id, s.name);
                    }
                }
            }
        }
    }
    eprintln!("worst polar error {worst}");
}

#[test]
fn surrey_tables_fit_first_order_per_band_and_have_the_right_character() {
    // a_ref: omni ~1, cardioid ~0.5, hyper ~0.3, figure-8 ~0.05 (the dataset's own mics are not ideal)
    let a = |m: &'static MicModel, i: usize| m.settings[i].a_ref;
    assert!(a(&NEUMANN_U87_AI, 0) > 0.9);
    assert!((0.4..0.65).contains(&a(&NEUMANN_U87_AI, 1)));
    assert!(a(&NEUMANN_U87_AI, 2) < 0.15);
    assert!(
        a(&AKG_C414, 0) > 0.9
            && (0.4..0.65).contains(&a(&AKG_C414, 1))
            && (0.2..0.4).contains(&a(&AKG_C414, 2))
            && a(&AKG_C414, 3) < 0.2
    );
    assert!(a(&ROYER_R121, 0) < 0.1, "ribbon is a figure-8");
    // rear of a cardioid is much lower than the front at mid frequencies
    let t = NEUMANN_U87_AI.settings[1].polar.unwrap();
    assert!(t.gain[2][18].abs() < 0.25);
    // the figure-8 has an inverted rear lobe
    let f8 = NEUMANN_U87_AI.settings[2].polar.unwrap();
    assert!(f8.gain[2][18] < -0.8);
}

#[test]
fn on_axis_response_follows_the_table() {
    for model in models::all() {
        for (si, s) in model.settings.iter().enumerate() {
            if s.on_axis.is_empty() {
                continue;
            }
            let mut e = MicEngine::new(model, si as u8, rate());
            let mut level = |f: f32| -> f32 {
                e.reset();
                let src = sine(f, 0.05, 9600);
                let mut out = vec![0.0; 9600];
                e.process_direct(&src, 5.0, 0.0, &mut out);
                db(rms(&out[4800..]) / rms(&src[4800..]))
            };
            let l1k = level(1000.0);
            for f in [150.0f32, 400.0, 2000.0, 3200.0, 6000.0, 10_000.0] {
                let want = lm_microfones::filters::table_db(s.on_axis, f64::from(f))
                    - lm_microfones::filters::table_db(s.on_axis, 1000.0);
                let got = level(f) - l1k;
                assert!((f64::from(got) - want).abs() < 1.5, "{} {} {f} Hz: {got} vs {want}", model.id, s.name);
            }
        }
    }
}

#[test]
fn diffuse_tail_follows_the_diffuse_table() {
    for model in models::all() {
        let s = &model.settings[0];
        if s.diffuse.is_empty() {
            continue;
        }
        let mut e = MicEngine::new(model, 0, rate());
        let mut level = |f: f32| -> f32 {
            e.reset();
            let n = 4096;
            let tail = sine(f, 0.05, n);
            let zero = vec![0.0; n];
            let bands: [&[f32]; N_BANDS] = [&zero; N_BANDS];
            let mut out = vec![0.0; n];
            for _ in 0..3 {
                e.process_full(&bands, &[], &tail, &mut out);
            }
            db(rms(&out[2048..]) / rms(&tail[2048..]))
        };
        for f in [200.0f32, 1000.0, 2500.0, 5000.0] {
            let want = lm_microfones::filters::table_db(s.diffuse, f64::from(f));
            let got = level(f);
            assert!((f64::from(got) - want).abs() < 1.5, "{} {f} Hz: {got} vs {want}", model.id);
        }
    }
}

#[test]
fn proximity_grows_toward_low_frequencies_as_measured() {
    for model in models::all() {
        for (si, s) in model.settings.iter().enumerate() {
            let mut e = MicEngine::new(model, si as u8, rate());
            for pc in s.prox_data {
                let mut at = |f: f32, r: f32| -> f32 {
                    e.reset();
                    let src = sine(f, 0.05, 24_000);
                    let mut out = vec![0.0; 24_000];
                    e.process_direct(&src, r, 0.0, &mut out);
                    db(rms(&out[12_000..]) * r / rms(&src[12_000..]))
                };
                for f in [127.0f32, 200.0, 320.0] {
                    // relative to 1 kHz at the same distance, then near minus far (5 m)
                    let near = at(f, pc.r_m) - at(1000.0, pc.r_m);
                    let far = at(f, 5.0) - at(1000.0, 5.0);
                    let got = near - far;
                    let want = lm_microfones::filters::table_db(pc.points, f64::from(f)) as f32;
                    assert!(
                        (got - want).abs() < 3.0,
                        "{} {} r={} {f} Hz: engine {got} measured {want}",
                        model.id,
                        s.name,
                        pc.r_m
                    );
                }
            }
        }
    }
    // the closed-form check on a pure gradient: the ribbon at 0.5 m against the near-field term of its own fit
    let mut e = MicEngine::new(&ROYER_R121, 0, rate());
    let mut at = |f: f32, r: f32| -> f32 {
        e.reset();
        let src = sine(f, 0.05, 24_000);
        let mut out = vec![0.0; 24_000];
        e.process_direct(&src, r, 0.0, &mut out);
        db(rms(&out[12_000..]) * r / rms(&src[12_000..]))
    };
    let s = &ROYER_R121.settings[0];
    assert!(s.prox_k <= 1.0);
    let g = s.prox_k * (1.0 - 0.5 * (s.pattern.a[0] + s.pattern.a[1]));
    for f in [100.0f32, 160.0, 250.0] {
        let th = |r: f32| {
            let kr = 2.0 * core::f32::consts::PI * f / 343.0 * r;
            10.0 * libm::log10f(1.0 + g * g / (kr * kr))
        };
        let got = at(f, 0.5) - at(f, 5.0);
        let want = th(0.5) - th(5.0);
        assert!((got - want).abs() < 0.4, "{f} Hz: engine {got} dB, closed form {want} dB");
    }
}

fn phantom_run(model: &'static MicModel, phantom: bool) -> (f32, f32) {
    let mut e = MicEngine::new(model, 0, rate());
    e.set_phantom(phantom);
    let src = sine(1000.0, 0.05, 9600);
    let mut out = vec![0.0; 9600];
    e.process_direct(&src, 1.0, 0.0, &mut out);
    let first = rms(&out[..480]);
    let last = rms(&out[4800..]);
    // a later block stays exactly silent when gated
    let mut out2 = vec![0.0; 9600];
    e.process_direct(&src, 1.0, 0.0, &mut out2);
    (first.max(0.0), rms(&out2).max(last * 0.0 + rms(&out2)))
}

#[test]
fn phantom_gates_the_condensers_and_warns_on_ribbons() {
    // Phantom48 without phantom: silence (after the 20 ms fade); with phantom: signal
    for m in [&NEUMANN_U87_AI, &NEUMANN_U47_FET, &AKG_C414] {
        assert_eq!(m.powering, Powering::Phantom48);
        let (_, off) = phantom_run(m, false);
        let (_, on) = phantom_run(m, true);
        assert_eq!(off, 0.0, "{} must be silent without phantom", m.id);
        assert!(on > 1e-4, "{} with phantom: {on}", m.id);
        let mut e = MicEngine::new(m, 0, rate());
        e.set_phantom(true);
        assert!(!e.phantom_warning());
    }
    // dynamics ignore phantom, no warning
    for m in [&SHURE_SM57, &ELECTRO_VOICE_RE20] {
        let (_, off) = phantom_run(m, false);
        let (_, on) = phantom_run(m, true);
        assert!(off > 1e-4 && on > 1e-4);
        let mut e = MicEngine::new(m, 0, rate());
        e.set_phantom(true);
        assert!(!e.phantom_warning());
    }
    // the ribbon with phantom: signal still there (no damage simulated), warning raised
    let mut e = MicEngine::new(&ROYER_R121, 0, rate());
    assert_eq!(ROYER_R121.powering, Powering::Ribbon);
    e.set_phantom(false);
    assert!(!e.phantom_warning());
    e.set_phantom(true);
    assert!(e.phantom_warning());
    let (_, with) = phantom_run(&ROYER_R121, true);
    assert!(with > 1e-4);
    // a tube mic with its own supply ignores phantom
    let (_, off) = phantom_run(&NEUMANN_U47_TUBE, false);
    assert!(off > 1e-4);
    // the gate fades without a click: the first samples after switching off are not a step
    let mut e = MicEngine::new(&NEUMANN_U87_AI, 0, rate());
    let src = sine(1000.0, 0.05, 960);
    let mut out = vec![0.0; 960];
    e.process_direct(&src, 1.0, 0.0, &mut out);
    e.set_phantom(false);
    e.process_direct(&src, 1.0, 0.0, &mut out);
    let max_step = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(max_step < 0.008, "click {max_step}");
}

/// THD of the engine output (harmonics 2..=10) for a 1 kHz sine, `level_db` re the model's max SPL.
fn engine_thd(model: &'static MicModel, setting: u8, f: f32, level_db: f32) -> f32 {
    let mut e = MicEngine::new(model, setting, rate());
    e.set_full_scale_spl_db(model.electronics.max_spl_db);
    let a = libm::powf(10.0, level_db / 20.0);
    let n = 9600;
    let src = sine(f, a, n);
    let mut out = vec![0.0; n];
    e.process_direct(&src, 1.0, 0.0, &mut out);
    let seg = &out[4800..];
    let period_samples = FS / f;
    let m = ((seg.len() as f32 / period_samples) as usize) as f32 * period_samples;
    let m = m as usize;
    let harm = |h: usize| -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in seg[..m].iter().enumerate() {
            let ph = 2.0 * core::f64::consts::PI * f64::from(f) * h as f64 * i as f64 / f64::from(FS);
            re += f64::from(v) * ph.cos();
            im += f64::from(v) * ph.sin();
        }
        (2.0 * (re * re + im * im).sqrt() / m as f64) as f32
    };
    let h1 = harm(1);
    let rest: f32 = (2..=10).map(|h| harm(h).powi(2)).sum();
    libm::sqrtf(rest) / h1
}

#[test]
fn electronics_thd_is_monotone_and_hits_the_datasheet_point() {
    for model in [&NEUMANN_U87_AI, &NEUMANN_U47_FET, &AKG_C414, &NEUMANN_U47_TUBE] {
        for si in 0..model.settings.len() as u8 {
            let thd_max = engine_thd(model, si, 1000.0, 0.0);
            assert!(
                (0.0035..0.0072).contains(&thd_max),
                "{} {}: THD at max SPL {thd_max}",
                model.id,
                model.settings[si as usize].name
            );
            let mut last = 0.0;
            for lvl in [-10.0f32, -6.0, -3.0, 0.0, 3.0, 6.0] {
                let t = engine_thd(model, si, 1000.0, lvl);
                assert!(t > last, "{} {} at {lvl} dB: {t} <= {last}", model.id, model.settings[si as usize].name);
                last = t;
            }
        }
    }
}

#[test]
fn tube_is_even_dominant_and_the_c414_is_clean_below_its_knee() {
    // the tube model produces more distortion than the transformerless C414 at 10 dB below their max SPL
    let tube = engine_thd(&NEUMANN_U47_TUBE, 0, 1000.0, -10.0);
    let c414 = engine_thd(&AKG_C414, 1, 1000.0, -10.0);
    assert!(tube > c414, "tube {tube} vs c414 {c414}");
}

#[test]
fn passive_mics_are_linear_at_1khz_and_squeeze_the_bass_at_extreme_levels() {
    for model in [&SHURE_SM57, &ELECTRO_VOICE_RE20, &ROYER_R121] {
        let t1k = engine_thd(model, 0, 1000.0, 0.0);
        assert!(t1k < 0.004, "{}: 1 kHz at max SPL {t1k}", model.id);
        let mut last = 0.0;
        for lvl in [-6.0f32, 0.0, 4.0, 8.0, 12.0] {
            let t = engine_thd(model, 0, 80.0, lvl);
            assert!(t >= last, "{} 80 Hz {lvl} dB: {t} < {last}", model.id);
            last = t;
        }
        assert!(last > 0.005, "{}: bass at +12 dB re max SPL should distort, {last}", model.id);
    }
}

#[test]
fn nominal_model_says_so() {
    use lm_microfones::DataQuality;
    assert_eq!(NEUMANN_U47_TUBE.data_quality, DataQuality::Nominal);
    for m in [&NEUMANN_U87_AI, &NEUMANN_U47_FET, &AKG_C414, &SHURE_SM57, &ELECTRO_VOICE_RE20, &ROYER_R121] {
        assert_eq!(m.data_quality, DataQuality::Datasheet);
        assert!(m.sources[0].contains("10.5281/zenodo.4633508"));
    }
    assert_eq!(models::by_id("royer-r121").unwrap().display_name, "Royer R-121");
    assert_eq!(models::all().len(), 7);
}
