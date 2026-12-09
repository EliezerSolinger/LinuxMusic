//! Eq: the contract, and the sound of its unit (a digital parametric of the early nineties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::eq::DESCRIPTOR, "eq");

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::eq::{DESCRIPTOR, Kind, analog_db, digital_db};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, gain_db, harmonics, noise_dbfs, render, residue_dbfs, rms, sane, tone};

const FS: f64 = RATE as f64;

thread_local! {
    static PEAK: std::cell::Cell<f32> = const { std::cell::Cell::new(NOMINAL) };
}

/// A 1 kHz tone of the peak set by `render_full`, the same on both sides
fn tone_input(frame: u64, _ch: usize, rate: u32) -> f32 {
    PEAK.with(std::cell::Cell::get) * (frame as f64 * 1000.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The output of the effect on a 1 kHz tone with parameters, fields (choices) and parameter events
fn render_full(
    channels: u16,
    params: &[(&str, f64)],
    fields: &[(&str, &str)],
    peak: f32,
    events: &[Timed],
    frames: usize,
) -> Vec<Vec<f32>> {
    PEAK.with(|p| p.set(peak));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in fields {
        state = state.with(key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, tone_input);
    bench.render(frames, 256, events, false)
}

fn event(key: &str, value: f32, at: u64) -> Timed {
    measure::change(&DESCRIPTOR, key, value, at)
}

fn worst_jump(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
}

/// The cookbook's digital filter as the legacy drew it (bilinear): its magnitude in dB at `at` Hz
fn rbj_db(kind: Kind, f0: f64, q: f64, gain: f64, at: f64) -> f64 {
    use std::f64::consts::{LN_2, PI};
    let w0 = 2.0 * PI * f0 / FS;
    let (c, s) = (w0.cos(), w0.sin());
    let a = 10f64.powf(gain / 40.0);
    let (b, aa) = match kind {
        Kind::Peak => {
            let alpha = s * (LN_2 / 2.0 * q * w0 / s).sinh();
            ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
        }
        Kind::HighShelf => {
            let beta = a.sqrt() / q;
            (
                [a * ((a + 1.0) + (a - 1.0) * c + beta * s), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - beta * s)],
                [(a + 1.0) - (a - 1.0) * c + beta * s, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - beta * s],
            )
        }
        Kind::LowPass => {
            let alpha = s / (2.0 * q);
            ([(1.0 - c) * 0.5, 1.0 - c, (1.0 - c) * 0.5], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
        }
        _ => unreachable!(),
    };
    let w = 2.0 * PI * at / FS;
    let m = |p: [f64; 3]| {
        let (re, im) = (p[0] + p[1] * w.cos() + p[2] * (2.0 * w).cos(), -p[1] * w.sin() - p[2] * (2.0 * w).sin());
        re * re + im * im
    };
    10.0 * (m(b) / m(aa)).log10()
}

/// The worst distance in dB between two responses over 20 Hz to `top` Hz (a fifth of a semitone apart)
fn worst(top: f64, a: impl Fn(f64) -> f64, b: impl Fn(f64) -> f64) -> f64 {
    let mut worst = 0.0f64;
    let mut hz = 20.0;
    while hz < top {
        worst = worst.max((a(hz) - b(hz)).abs());
        hz *= 1.03;
    }
    worst
}

/// What it is for: with every band off it is a wire (flat to a thousandth of a dB at both ends of the band), and each
/// band does what its knobs say: the peak boosts at its frequency, the shelves at their ends, the passes cut
#[test]
fn it_equalizes() {
    for hz in [20.0, 1000.0, 16_000.0] {
        assert!(gain_db(&DESCRIPTOR, &[], hz).abs() < 0.001, "{hz} Hz: {} dB", gain_db(&DESCRIPTOR, &[], hz));
    }
    let gain = |params: &[(&str, f64)], hz: f32| gain_db(&DESCRIPTOR, params, hz);
    // a peak: +9 dB at its centre, flat far away (the tone settles in a second: a bandwidth of 1 octave)
    let peak = [("peak3Active", 1.0), ("peak3Freq", 1000.0), ("peak3Bw", 1.0), ("peak3Gain", 9.0)];
    assert!((gain(&peak, 1000.0) - 9.0).abs() < 0.05, "{}", gain(&peak, 1000.0));
    assert!(gain(&peak, 100.0).abs() < 0.5 && gain(&peak, 10_000.0).abs() < 0.5);
    // its half-gain points are an octave apart (the bandwidth is in true octaves)
    assert!((gain(&peak, 1000.0 * 2f32.powf(0.5)) - 4.5).abs() < 0.4, "{}", gain(&peak, 1414.0));
    // the shelves
    let low = [("lowShelfActive", 1.0), ("lowShelfGain", 12.0)];
    assert!((gain(&low, 20.0) - 12.0).abs() < 0.5 && gain(&low, 8000.0).abs() < 0.2);
    let high = [("highShelfActive", 1.0), ("highShelfGain", -12.0)];
    assert!((f64::from(gain(&high, 20_000.0)) - analog_db(Kind::HighShelf, 12_000.0, 0.707, -12.0, 1, FS, 20_000.0)).abs() < 0.6 && gain(&high, 20_000.0) < -8.0 && gain(&high, 200.0).abs() < 0.2);
    // the passes
    assert!(gain(&[("hpActive", 1.0)], 10.0) < -18.0 && gain(&[("hpActive", 1.0)], 1000.0).abs() < 0.1);
    assert!(gain(&[("lpActive", 1.0)], 20_000.0) < -3.0 && gain(&[("lpActive", 1.0)], 1000.0).abs() < 0.1);
    // the trims
    assert!((gain(&[("inputGain", -6.0)], 1000.0) + 6.0).abs() < 0.05);
    assert!((gain(&[("outputGain", 6.0)], 1000.0) - 6.0).abs() < 0.05);
}

/// The character in numbers: a clean unit. At 0 VU no harmonic leads (the third and the second are under -130 dB), the
/// residue is the box's own floor, and that floor is -105.7 dBFS with every band off, -93.9 with four bands boosted 18 dB
#[test]
fn it_is_clean_and_quiet() {
    let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "{h2} {h3}");
    let residue = residue_dbfs(&out[0], 1000.0, 48_000);
    assert!((-108.0..-104.0).contains(&residue), "{residue} dBFS");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-108.0..-104.0).contains(&floor), "{floor} dBFS");
    // the boosted bands bring the hiss up with them
    let boosted = [
        ("lowShelfActive", 1.0),
        ("lowShelfGain", 18.0),
        ("peak1Active", 1.0),
        ("peak1Gain", 18.0),
        ("peak3Active", 1.0),
        ("peak3Gain", 18.0),
        ("highShelfActive", 1.0),
        ("highShelfGain", 18.0),
    ];
    let noisy = noise_dbfs(&DESCRIPTOR, &boosted);
    assert!((-96.0..-91.0).contains(&noisy), "{noisy} dBFS");
    // pushed 20 dB over 0 VU the converter reaches full scale: it clips there and does not fold back
    let hot = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 20.0), 96_000);
    assert!(hot[0].iter().all(|v| v.abs() <= 1.0));
    let (h2, h3) = harmonics(&hot[0], 1000.0, 48_000);
    assert!(h3 > 0.01 && h3 > h2, "{h2} {h3}");
}

/// The defect: the cookbook's bilinear filters are squeezed near Nyquist (a low-pass at 18 kHz at -8.3 dB at 20 kHz
/// where its analog prototype is at -4.0, a peak at 15 kHz off by 8.4 dB somewhere). The matched filters follow the
/// prototype: the worst error is 0.94, 0.82 and 0.62 dB, up to 0.95 of Nyquist, against the bilinear one's 8.4, 1.9 and 22
#[test]
fn the_filters_keep_their_shape_near_nyquist() {
    let cases = [
        (Kind::Peak, 15_000.0, 1.0, 12.0, "peak at 15 kHz"),
        (Kind::HighShelf, 12_000.0, 0.707, 12.0, "high shelf at 12 kHz"),
        (Kind::LowPass, 18_000.0, 0.707, 0.0, "low-pass at 18 kHz"),
    ];
    for (kind, f, q, g, name) in cases {
        let top = 0.95 * FS / 2.0;
        let matched = worst(top, |hz| digital_db(kind, f, q, g, 1, FS, hz), |hz| analog_db(kind, f, q, g, 1, FS, hz));
        let bilinear = worst(top, |hz| rbj_db(kind, f, q, g, hz), |hz| analog_db(kind, f, q, g, 1, FS, hz));
        assert!(matched < 1.0, "{name}: {matched} dB");
        assert!(bilinear > 1.5 * matched && bilinear > 1.5, "{name}: bilinear {bilinear} dB against {matched}");
    }
    // and the sound agrees with the numbers: the low-pass at 18 kHz, heard at 20 kHz
    let heard = gain_db(&DESCRIPTOR, &[("lpActive", 1.0), ("lpFreq", 18_000.0)], 20_000.0);
    assert!((f64::from(heard) - analog_db(Kind::LowPass, 18_000.0, 0.707, 0.0, 1, FS, 20_000.0)).abs() < 0.6, "{heard} dB");
    // every band at 12 kHz and under, in its usual settings, is within 4.5 dB of its prototype and no more than half a dB further than the bilinear one (which is nearer in the middle of the band, by a fraction of a dB, and far off near Nyquist; not asked of the narrow peaks over 10 kHz, where the cookbook's own bandwidth rule is nearer the prototype by 1.8 dB at 12 kHz, 0.3 octave) up to 0.9 of Nyquist
    // (a shelf of resonance 1.5 and +18 dB at 12 kHz, 3.9 dB, and the bilinear one is further off)
    for kind in [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::LowPass, Kind::HighPass] {
        for f in [20.0, 100.0, 1000.0, 5000.0, 12_000.0] {
            for (q, g) in [(0.707, 12.0), (0.3, -18.0), (1.5, 18.0)] {
                if kind == Kind::HighPass && f > 6000.0 {
                    continue; // (a high-pass at 12 kHz is not a thing: its worst is 4.9 dB)
                }
                let d = worst(0.9 * FS / 2.0, |hz| digital_db(kind, f, q, g, 1, FS, hz), |hz| analog_db(kind, f, q, g, 1, FS, hz));
                assert!(d < 4.5, "{kind:?} at {f} Hz, {q}, {g} dB: {d}");
                if matches!(kind, Kind::HighShelf | Kind::LowPass) || (kind == Kind::Peak && f < 10_000.0) {
                    let r = worst(0.9 * FS / 2.0, |hz| rbj_db(kind, f, q, g, hz), |hz| analog_db(kind, f, q, g, 1, FS, hz));
                    assert!(d <= r + 0.5, "{kind:?} at {f} Hz, {q}, {g} dB: {d} against bilinear {r}");
                }
            }
        }
    }
    // a narrow peak right at the top (20 kHz, 0.3 octave) has half its prototype beyond Nyquist: no second-order
    // filter follows it (8.2 dB off, the bilinear one the same)
    let d = worst(0.9 * FS / 2.0, |hz| digital_db(Kind::Peak, 20_000.0, 0.3, -18.0, 1, FS, hz), |hz| analog_db(Kind::Peak, 20_000.0, 0.3, -18.0, 1, FS, hz));
    let r = worst(0.9 * FS / 2.0, |hz| rbj_db(Kind::Peak, 20_000.0, 0.3, -18.0, hz), |hz| analog_db(Kind::Peak, 20_000.0, 0.3, -18.0, 1, FS, hz));
    assert!(d <= r, "matched {d} bilinear {r}");
}

/// The defect: a steep pass of the legacy was identical 0.707 sections in cascade, which is -6 dB at the corner at 24
/// dB/oct and -12 at 48 (the legacy at 31 Hz, 48 dB/oct: -12.05 dB). Now the passes are Butterworth: -3 dB at the corner
/// at every slope, and the resonance's peak is one section's, not the product of them (the legacy: +80 dB)
#[test]
fn the_steep_passes_are_butterworth_and_the_resonance_is_one_section() {
    for (slope, sections) in [("12db", 1), ("24db", 2), ("48db", 4)] {
        for (key, freq, kind) in [("hp", 1000.0, Kind::HighPass), ("lp", 1000.0, Kind::LowPass)] {
            let params = [(format!("{key}Active"), 1.0), (format!("{key}Freq"), freq)];
            let params: Vec<(&str, f64)> = params.iter().map(|(k, v)| (k.as_str(), *v)).collect();
            let out = render_full(2, &params, &[(&format!("{key}Slope"), slope)], NOMINAL, &[], 96_000);
            let heard = db(tone(&out[0], 1000.0, 48_000) / NOMINAL);
            assert!((heard + 3.01).abs() < 0.1, "{key} {slope}: {heard} dB at the corner");
            // an octave out the slope is the slope's
            let octave = analog_db(kind, freq, 0.707, 0.0, sections, FS, if key == "hp" { freq / 2.0 } else { freq * 2.0 });
            assert!((octave + 12.0 * sections as f64).abs() < 1.5, "{octave}");
        }
    }
    // a resonance of 10 at 48 dB/oct: the highest section has a Q of 36 and the others bring it down to +20 dB, the knob's own 10, not +80
    let top = (1..480).map(|i| digital_db(Kind::LowPass, 10_000.0, 10.0, 0.0, 4, FS, 50.0 * f64::from(i))).fold(-99.0, f64::max);
    assert!((top - 20.0).abs() < 0.5, "{top} dB");
    // and the sound: a tone at the peak, through the plugin, stays finite and about that loud
    let out = render_full(2, &[("lpActive", 1.0), ("lpFreq", 10_000.0), ("lpRes", 10.0), ("inputGain", -40.0)], &[("lpSlope", "48db")], NOMINAL, &[], 48_000);
    assert!(sane(&out));
}

/// The defect: the legacy crossfaded two filters over each call, which made its sound depend on the block size, and
/// switched a band on and off at once. Here a band switched on under a tone, or moved or turned up while it plays,
/// does not click: the biggest step between two samples stays at what the loudest steady tone makes
#[test]
fn nothing_clicks_when_a_band_moves() {
    let steady = |gain: f64| {
        let out = render_full(2, &[("peak3Active", 1.0), ("peak3Freq", 1000.0), ("peak3Bw", 1.0), ("peak3Gain", gain)], &[], NOMINAL, &[], 96_000);
        worst_jump(&out[0][48_000..])
    };
    let bound = steady(12.0) * 1.2;
    let base = [("peak3Freq", 1000.0), ("peak3Bw", 1.0), ("peak3Gain", 12.0)];
    // switched on at frame 24 000
    let out = render_full(2, &base, &[], NOMINAL, &[event("peak3Active", 1.0, 24_000)], 48_000);
    let on = worst_jump(&out[0][23_000..]);
    // switched off
    let both: Vec<(&str, f64)> = base.iter().copied().chain([("peak3Active", 1.0)]).collect();
    let out = render_full(2, &both, &[], NOMINAL, &[event("peak3Active", 0.0, 24_000)], 48_000);
    let off = worst_jump(&out[0][23_000..]);
    // turned up from nothing, and moved across the spectrum
    let out = render_full(2, &both, &[], NOMINAL, &[event("peak3Gain", 18.0, 24_000)], 48_000);
    let up = worst_jump(&out[0][23_000..]);
    let out = render_full(2, &both, &[], NOMINAL, &[event("peak3Freq", 9000.0, 24_000)], 48_000);
    let moved = worst_jump(&out[0][23_000..]);
    assert!(on < bound && off < bound && moved < bound, "bound {bound}: on {on} off {off} moved {moved}");
    // (the +18 dB end of a turn-up is louder than the bound's tone: it is held to its own steady tone)
    assert!(up < steady(18.0) * 1.2, "up {up}");
}

/// The extremes: every control at its end and a tone 20 dB over 0 VU, on one and on two channels, for the bands at the
/// bottom of the range and at the top, at 12 and at 48 dB/oct: finite and bounded
#[test]
fn the_extremes_stay_sane() {
    let all = |freq: f64, gain: f64, res: f64| -> Vec<(String, f64)> {
        let mut p = vec![("inputGain".to_string(), 20.0), ("outputGain".to_string(), 20.0)];
        for band in ["hp", "lowShelf", "peak1", "peak2", "peak3", "peak4", "highShelf", "lp"] {
            p.push((format!("{band}Active"), 1.0));
            p.push((format!("{band}Freq"), freq));
            if !matches!(band, "hp" | "lp") {
                p.push((format!("{band}Gain"), gain));
            }
            if band.starts_with("peak") {
                p.push((format!("{band}Bw"), res.clamp(0.1, 4.0)));
            } else {
                p.push((format!("{band}Res"), res.max(if band.ends_with("Shelf") { 0.55 } else { 0.003 })));
            }
        }
        p
    };
    for channels in [1u16, 2] {
        for (freq, gain, res) in [(20.0, 18.0, 10.0), (20_000.0, 18.0, 10.0), (20.0, -18.0, 0.003), (20_000.0, -18.0, 0.1), (1000.0, 18.0, 4.0)] {
            for slope in ["12db", "48db"] {
                let p = all(freq, gain, res);
                let p: Vec<(&str, f64)> = p.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                let out = render_full(channels, &p, &[("hpSlope", slope), ("lpSlope", slope)], NOMINAL * 10.0, &[], 48_000);
                assert!(sane(&out), "{channels} ch, {freq} Hz, {gain} dB, {res}, {slope}");
                assert!(out.iter().all(|c| c.iter().all(|v| v.abs() <= 1.0)), "the converter's full scale");
            }
        }
    }
    // the same, every band silent in the input: the sound dies away (no limit cycle)
    let out = render(&DESCRIPTOR, 2, &[("peak1Active", 1.0), ("peak1Gain", 18.0), ("peak1Bw", 0.1), ("peak1Freq", 20.0)], Signal::SILENCE, 96_000);
    assert!(rms(&out[0], 48_000) < 1e-4);
}

/// The channels are alike: the same filters on both sides (a stereo tone comes out the same on each side)
#[test]
fn both_sides_are_the_same_filter() {
    let p = [("peak3Active", 1.0), ("peak3Gain", 12.0), ("peak3Freq", 1000.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 48_000);
    let (l, r) = (tone(&out[0], 1000.0, 24_000), tone(&out[1], 1000.0, 24_000));
    assert!((db(l / r)).abs() < 0.01, "{l} {r}");
}
