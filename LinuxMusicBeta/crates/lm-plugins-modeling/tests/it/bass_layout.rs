//! The strings of the Precision voice: how many (4 to 6), their gauge and tuning, and what the physics says of each
//! (Mersenne tensions, impedances, inharmonicity), with a synthetic five and six-string set (the voice is the same)

use lm_modeling::ChainOps;
use lm_modeling::control::FingeringPolicy;
use lm_modeling::element::RouteCtx;
use lm_modeling::models::precision::{
    Build, Gauge, MAX_FRET, PrecisionChain, PrecisionGesture, StringLayout, StringPolicy, Style, Technique, Tuning,
};
use lm_modeling::{ChainOut, SampleRate};

const L: f32 = 0.8636;

fn hz(key: i32) -> f32 {
    440.0 * 2f32.powf((key as f32 - 69.0) / 12.0)
}

#[test]
fn the_tension_of_each_string_is_mersenne_at_its_own_gauge_and_pitch() {
    for (count, gauge, tuning) in [
        (4, Gauge::Medium, Tuning::Standard),
        (4, Gauge::Light, Tuning::DropD),
        (4, Gauge::Heavy, Tuning::OneStepDown),
        (5, Gauge::Medium, Tuning::Standard),
        (6, Gauge::Heavy, Tuning::DropD),
    ] {
        let l = StringLayout::new(count, gauge, tuning);
        for s in 0..count {
            // mu from the 45-105 set's own number (.105 in = 2.667 mm, 0.0357 kg/m) by the squared diameter
            let mu = 0.0357 * (l.gauge_mm[s] / 2.667).powi(2);
            let want = mu * (2.0 * L * hz(l.open[s])).powi(2);
            let got = l.tension_n(s);
            assert!((got / want - 1.0).abs() < 1e-3, "{count} {gauge:?} {tuning:?} string {s}: {got} N, want {want} N");
            let z = (got * mu).sqrt();
            assert!((l.impedance(s) / z - 1.0).abs() < 1e-3, "impedance {s}");
        }
    }
    // the medium four: tensions of the right class (40 to 50 lbf) and not all equal
    let l = StringLayout::default();
    let t: Vec<f32> = (0..4).map(|s| l.tension_n(s) / 4.448).collect();
    assert!(t.iter().all(|x| (35.0..55.0).contains(x)), "{t:?} lbf");
    assert!(t[1] > t[0] * 1.1 && t[3] < t[1], "tensions differ per string: {t:?}");
}

#[test]
fn a_heavier_gauge_is_more_tension_and_a_lower_pitch_is_less() {
    let light = StringLayout::new(4, Gauge::Light, Tuning::Standard);
    let med = StringLayout::new(4, Gauge::Medium, Tuning::Standard);
    let heavy = StringLayout::new(4, Gauge::Heavy, Tuning::Standard);
    for s in 0..4 {
        assert!(light.tension_n(s) < med.tension_n(s) && med.tension_n(s) < heavy.tension_n(s), "string {s}");
        assert!(light.inharmonicity(s) < med.inharmonicity(s) * 1.0 + 1.0, "finite");
        assert!(heavy.impedance(s) > med.impedance(s) && med.impedance(s) > light.impedance(s));
    }
    // the medium set at standard tuning is the reference: ratio exactly 1
    assert_eq!(med.tension_ratio(0), 1.0);
    let step = StringLayout::new(4, Gauge::Medium, Tuning::OneStepDown);
    assert_eq!(step.open, [26, 31, 36, 41, step.open[4], step.open[5]]);
    for s in 0..4 {
        assert!(step.tension_n(s) < med.tension_n(s));
    }
}

#[test]
fn drop_d_lowers_only_the_e_string() {
    let std = StringLayout::new(4, Gauge::Medium, Tuning::Standard);
    let drop = StringLayout::new(4, Gauge::Medium, Tuning::DropD);
    assert_eq!(drop.open[0], std.open[0] - 2);
    for s in 1..4 {
        assert_eq!(drop.open[s], std.open[s]);
        assert_eq!(drop.tension_n(s), std.tension_n(s), "string {s} untouched");
    }
    assert!(drop.tension_n(0) < std.tension_n(0));
    // five strings: the low B stays, the E goes down
    let d5 = StringLayout::new(5, Gauge::Medium, Tuning::DropD);
    assert_eq!(d5.open[..5], [23, 26, 33, 38, 43]);
    // the router uses the dropped string: D1 (26) is the open low string of the four
    let mut p = StringPolicy::for_layout(drop);
    let ctx = RouteCtx { sounding: 0, articulation: 0, since_last_note_s: 1.0 };
    let pl = p.place(26, 0.8, &ctx).expect("D1");
    assert_eq!((pl.element, pl.fret), (0, 0.0));
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

#[test]
fn five_and_six_strings_play_every_key_of_their_range_and_fold_the_rest() {
    let rate = SampleRate::new(48_000.0);
    for (count, low, high) in [(5usize, 23u8, 63u8), (6, 23, 68)] {
        let build = Build { strings: count as u8, ..Build::default() };
        let layout = build.layout();
        assert_eq!((layout.lowest_key(), layout.highest_key()), (low, high), "{count} strings");
        let mut chain = PrecisionChain::try_build(rate, &build, &Style::default()).expect("builds");
        assert_eq!(chain.elements(), count);
        let mut policy = StringPolicy::for_layout(layout);
        let ctx = RouteCtx { sounding: 0, articulation: 0, since_last_note_s: 1.0 };
        for key in 10u8..=100 {
            let sounds = layout.fold_key(key);
            assert!((low..=high).contains(&sounds) && sounds % 12 == key % 12, "{count}: key {key} folds to {sounds}");
            let pl = policy.place(key, 0.8, &ctx).unwrap_or_else(|| panic!("{count}: key {key} has no place"));
            assert!(usize::from(pl.element) < count && pl.fret <= f32::from(MAX_FRET));
            if key % 3 != 0 && !(key == low || key == high) {
                continue;
            }
            chain.reset();
            let g = PrecisionGesture { technique: Technique::Finger, velocity: 0.8, fret: pl.fret as u8 };
            chain.note_on(usize::from(pl.element), hz(i32::from(key)), &g);
            let mut out = vec![0.0f32; 9_600];
            chain.render(&mut ChainOut { pickup: &mut out, mics: &mut [] });
            assert!(out.iter().all(|v| v.is_finite()), "{count}: key {key} finite");
            assert!(rms(&out[2_400..]) > 1e-6, "{count}: key {key} (string {}) is silent", pl.element);
        }
    }
}

#[test]
fn the_low_b_and_the_high_c_have_their_own_gauge_and_impedance() {
    let l = StringLayout::new(6, Gauge::Medium, Tuning::Standard);
    assert_eq!(l.open[..6], [23, 28, 33, 38, 43, 48]);
    let mm: Vec<f32> = l.gauge_mm[..6].iter().map(|g| g / 0.0254).collect();
    for (got, want) in mm.iter().zip([130.0, 105.0, 85.0, 65.0, 45.0, 32.0]) {
        // (the set lists the .032; the medium six-string row is .030 in this voice's gauges only for the high C)
        assert!((got - want).abs() < 3.0, "{mm:?}");
    }
    // the C is the lightest and carries the lowest mass; its tension is its own
    assert!(l.linear_density(5) < l.linear_density(4) && l.linear_density(0) > l.linear_density(1));
    assert!(l.inharmonicity(0) > l.inharmonicity(1), "the B is stiffer than the E");
    assert!(l.inharmonicity(5) < l.inharmonicity(4), "the C is less stiff than the G");
}
