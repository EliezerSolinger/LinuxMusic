//! Dual Filter: the contract, and the sound of its unit (a synthesizer filter module of the seventies:
//! docs/rack-sound.md). `ONE` is the blend all the way to the first filter, so only it is heard.

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::dual_filter::DESCRIPTOR, "dualfilter");

use std::cell::Cell;

use lm_dsp::basic_filters::FilterType;
use lm_dsp::filter_effects::{DualFilter, DualFilterSettings, DualFilterSide};
use lm_dsp::small_effects::Ramp;
use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_plugins_effects::dual_filter::DESCRIPTOR;
use lm_render::{ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, harmonics, residue_dbfs, rms, sane, tone};

const ONE: (&str, f64) = ("mix", -1.0);

thread_local! {
    static SIGNAL: Cell<Signal> = const { Cell::new(Signal::SILENCE) };
    /// The input is silence from this frame on
    static STOP: Cell<u64> = const { Cell::new(u64::MAX) };
}

fn input(frame: u64, _ch: usize, rate: u32) -> f32 {
    let s = SIGNAL.with(Cell::get);
    if s.hz <= 0.0 || frame >= STOP.with(Cell::get) {
        return 0.0;
    }
    s.peak * (frame as f64 * f64::from(s.hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The unit built with filter types `types` (keys) and `params` over the defaults
fn make(types: [&str; 2], params: &[(&str, f64)], channels: u16) -> Box<dyn Processor> {
    let d: &'static Descriptor = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object()
        .with(PARAMS_KEY, p)
        .with("filter1Type", Value::text(types[0]))
        .with("filter2Type", Value::text(types[1]));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

fn bench(p: Box<dyn Processor>, channels: u16) -> Bench {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    Bench::effect(p, spec, usize::from(channels), 0, input)
}

fn change(key: &str, value: f32, at: u64) -> Timed {
    measure::change(&DESCRIPTOR, key, value, at)
}

fn run_with(
    types: [&str; 2],
    params: &[(&str, f64)],
    signal: Signal,
    frames: usize,
    channels: u16,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SIGNAL.with(|s| s.set(signal));
    STOP.with(|s| s.set(u64::MAX));
    bench(make(types, params, channels), channels).render(frames, 256, events, false)
}

fn run(types: [&str; 2], params: &[(&str, f64)], signal: Signal, frames: usize) -> Vec<f32> {
    run_with(types, params, signal, frames, 2, &[]).swap_remove(0)
}

/// Gain in dB at `hz` for a tone `at` dB re 0 VU, side one of type `t` (cutoff and resonance in `params`)
fn gain(t: &str, params: &[(&str, f64)], hz: f32, at: f32) -> f32 {
    let s = Signal::at(hz, at);
    let mut all = vec![ONE];
    all.extend_from_slice(params);
    let out = run([t, t], &all, s, 96_000);
    db(tone(&out, hz, 48_000) / s.peak)
}

fn jump(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, v| a.max(v.abs()))
}

/// The legacy algorithm, side one only, its settings per block of 32 frames: (type, cutoff, resonance, enabled),
/// on the signal set for the new unit
fn legacy(frames: usize, settings: impl Fn(usize) -> (FilterType, f32, f32, bool)) -> Vec<f32> {
    SIGNAL.with(|_| ());
    let mut dsp = DualFilter::new(RATE as f32);
    let mut out = Vec::new();
    let mut previous = None;
    for b in 0..frames / 32 {
        let (filter, cut, q, enabled) = settings(b);
        let (from_cut, from_q) = previous.unwrap_or((cut, q));
        previous = Some((cut, q));
        let side = DualFilterSide {
            enabled,
            filter,
            cutoff: Ramp { from: from_cut, to: cut },
            resonance: Ramp { from: from_q, to: q },
            gain: Ramp::constant(100.0),
        };
        let off = DualFilterSide { enabled: false, ..side };
        let s = DualFilterSettings { sides: [side, off], mix: Ramp::constant(-1.0) };
        let mut piece: Vec<[f32; 2]> = (0..32)
            .map(|i| {
                let v = input((b * 32 + i) as u64, 0, RATE);
                [v, v]
            })
            .collect();
        dsp.process(&mut piece, &s);
        out.extend(piece.iter().map(|f| f[0]));
    }
    out
}

fn lag_samples(out: &[f32], hz: f32, from: usize) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in out[from..].iter().enumerate() {
        let p = f64::from(hz) * std::f64::consts::TAU * (i + from) as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    let lag = (-c).atan2(s).rem_euclid(std::f64::consts::TAU);
    (lag / (std::f64::consts::TAU * f64::from(hz)) * f64::from(RATE)) as f32
}

const FC: [(&str, f64); 2] = [("cutoff1", 1000.0), ("resonance1", 0.7071)];

/// What each filter is for: the response at 1 kHz with its cutoff there and a resonance of 0.7071 is the textbook
/// one of its kind
#[test]
fn every_type_does_its_function() {
    for t in lm_dsp::basic_filters::FilterType::ALL.map(|t| t.key()) {
        let g: Vec<f32> = [100.0, 1000.0, 8000.0].iter().map(|h| gain(t, &FC, *h, 0.0)).collect();
        let (low, mid, high) = (g[0], g[1], g[2]);
        match t {
            "low-pass" | "double-low-pass" | "rc-low-pass-12" | "rc-low-pass-24" | "sv-low-pass" => {
                assert!(low > -1.0 && high < mid - 25.0, "{t}: {g:?}");
            }
            "high-pass" | "rc-high-pass-12" | "rc-high-pass-24" | "sv-high-pass" => {
                assert!(high > -1.0 && low < mid - 25.0, "{t}: {g:?}");
            }
            "band-pass-csg" | "band-pass-czpg" | "rc-band-pass-12" | "rc-band-pass-24" | "sv-band-pass" => {
                assert!(mid > low + 10.0 && mid > high + 10.0, "{t}: {g:?}");
            }
            "notch" | "sv-notch" => assert!(low > -1.0 && high > -1.0 && mid < -25.0, "{t}: {g:?}"),
            "all-pass" => assert!(g.iter().all(|v| v.abs() < 1.0), "{t}: {g:?}"),
            // the ladders lose their bass to the resonance, as a ladder does, and fall away above
            "moog" | "double-moog" | "tripole" => assert!(high < low - 30.0 && low > -20.0, "{t}: {g:?}"),
            // a vowel: the formants pass and the top is gone
            "formant" | "fast-formant" => assert!(mid > -12.0 && high < mid - 20.0, "{t}: {g:?}"),
            _ => panic!("{t}: no expectation"),
        }
    }
}

/// The textbook figures of the plain types: -3 dB at the cutoff, 12 dB an octave
#[test]
fn the_plain_filters_follow_their_textbook_response() {
    let lp = |hz| gain("low-pass", &FC, hz, -20.0);
    assert!((lp(1000.0) + 3.01).abs() < 0.1, "{}", lp(1000.0));
    assert!((lp(8000.0) + 36.5).abs() < 0.5, "{}", lp(8000.0));
    let hp = |hz| gain("high-pass", &FC, hz, -20.0);
    assert!((hp(1000.0) + 3.01).abs() < 0.1 && (hp(125.0) + 36.5).abs() < 0.5);
    // a 0 dB band-pass at its centre and an all-pass that only turns the phase
    assert!(gain("band-pass-czpg", &FC, 1000.0, -20.0).abs() < 0.1);
    assert!(gain("all-pass", &FC, 1000.0, -20.0).abs() < 0.1);
    // a resonance of 10 is +20 dB at the cutoff of a low-pass (clean enough at -40 dB)
    let q10 = [("cutoff1", 1000.0), ("resonance1", 10.0)];
    assert!((gain("low-pass", &q10, 1000.0, -40.0) - 20.0).abs() < 0.3);
}

/// The defaults: a low-pass at 7 kHz, critically damped, unity in the middle; side two the same, the blend halfway
#[test]
fn the_defaults_pass_the_middle_at_unity() {
    let at = |hz| {
        let s = Signal::nominal(hz);
        db(tone(&run(["low-pass"; 2], &[], s, 96_000), hz, 48_000) / s.peak)
    };
    assert!(at(100.0).abs() < 0.3 && at(1000.0).abs() < 0.5, "{} {}", at(100.0), at(1000.0));
    assert!((at(7000.0) + 6.0).abs() < 0.3 && (at(14_000.0) + 14.8).abs() < 0.6, "{} {}", at(7000.0), at(14_000.0));
}

#[test]
fn the_blend_the_gain_and_the_switch_work() {
    // side one a low-pass, side two a high-pass, both at 1 kHz
    let p = |mix: f64| {
        vec![("cutoff1", 1000.0), ("cutoff2", 1000.0), ("resonance1", 0.7071), ("resonance2", 0.7071), ("mix", mix)]
    };
    let at = |mix: f64, hz: f32| {
        let s = Signal::at(hz, -20.0);
        db(tone(&run(["low-pass", "high-pass"], &p(mix), s, 96_000), hz, 48_000) / s.peak)
    };
    assert!(at(-1.0, 100.0) > -0.3 && at(-1.0, 8000.0) < -30.0);
    assert!(at(1.0, 8000.0) > -0.3 && at(1.0, 100.0) < -30.0);
    assert!((at(0.0, 100.0) + 6.0).abs() < 0.3 && (at(0.0, 8000.0) + 6.0).abs() < 0.3);
    // gain: 200 % is +6 dB, 0 % is silence (but for the cell's floor)
    let g = |pct: f64| {
        let s = Signal::at(1000.0, -20.0);
        let out = run(["low-pass"; 2], &[ONE, ("gain1", pct)], s, 96_000);
        db(tone(&out, 1000.0, 48_000) / s.peak)
    };
    assert!((g(200.0) - 6.0).abs() < 0.2 && (g(50.0) + 6.0).abs() < 0.2 && g(0.0) < -60.0);
    // a filter that is off is not heard, and both off is silence
    let s = Signal::nominal(1000.0);
    let off = run(["low-pass"; 2], &[ONE, ("filter1Enabled", 0.0)], s, 96_000);
    assert!(peak(&off[48_000..]) == 0.0);
    let one_off = run(["low-pass"; 2], &[("filter2Enabled", 0.0)], s, 96_000);
    assert!((db(tone(&one_off, 1000.0, 48_000) / s.peak) + 6.0).abs() < 0.5);
}

/// The unit's character: clean at 0 VU away from the resonance, a faint third harmonic at it (an op-amp and
/// transistor cell, 18 dB of headroom), more when pushed, and no second harmonic: a symmetric cell
#[test]
fn it_distorts_as_a_transistor_cell_pushed() {
    let h = |db_in: f32, q: f64| {
        let s = Signal::at(1000.0, db_in);
        let out = run(["low-pass"; 2], &[ONE, ("cutoff1", 1000.0), ("resonance1", q)], s, 96_000);
        harmonics(&out, 1000.0, 48_000)
    };
    let (h2, h3) = h(0.0, 0.7071);
    assert!(h3 > 2e-4 && h3 < 2e-3 && h2 < 1e-4, "0 VU: {h2} {h3}");
    let (h2_hot, h3_hot) = h(12.0, 0.7071);
    assert!(h3_hot > 5.0 * h3 && h3_hot < 0.05 && h2_hot < 1e-3, "+12 dB: {h2_hot} {h3_hot}");
    // far from its resonance the filter is clean
    let s = Signal::nominal(1000.0);
    let out = run(["low-pass"; 2], &[ONE], s, 96_000);
    let (_, h3_far) = harmonics(&out, 1000.0, 48_000);
    assert!(h3_far < 1e-4, "{h3_far}");
}

/// The resonance compresses: the peak gives back gain as the level goes up
#[test]
fn the_resonance_compresses() {
    let q10 = [("cutoff1", 1000.0), ("resonance1", 10.0)];
    let g: Vec<f32> = [-40.0, -20.0, 0.0, 10.0].iter().map(|l| gain("low-pass", &q10, 1000.0, *l)).collect();
    assert!(g[0] > 19.5 && g[1] < g[0] - 2.0 && g[2] < g[1] - 8.0 && g[3] < 3.0, "{g:?}");
    // and the ladder, which passes less at the top of its knob the harder it is hit
    let moog = [("cutoff1", 1000.0), ("resonance1", 2.0)];
    let (soft, hard) = (gain("moog", &moog, 1000.0, -30.0), gain("moog", &moog, 1000.0, 6.0));
    assert!(hard < soft - 1.0, "{soft} {hard}");
}

/// Past the knob's 2.5 the synth filters sing by themselves, at a level that holds; below it they are silent
#[test]
fn the_filters_sing_when_pushed() {
    for t in ["moog", "double-moog", "rc-low-pass-12", "rc-low-pass-24"] {
        let loud = run([t; 2], &[ONE, ("cutoff1", 1000.0), ("resonance1", 10.0)], Signal::SILENCE, 96_000);
        let level = db(rms(&loud, 48_000));
        assert!(level > -35.0 && peak(&loud) < 0.9, "{t}: {level} dBFS, peak {}", peak(&loud));
        let quiet = run([t; 2], &[ONE, ("cutoff1", 1000.0), ("resonance1", 1.0)], Signal::SILENCE, 96_000);
        assert!(db(rms(&quiet, 48_000)) < -85.0, "{t}: {}", db(rms(&quiet, 48_000)));
    }
    // the ladder sings near its cutoff (the saturation pulls it a little up)
    let out = run(["moog"; 2], &[ONE, ("cutoff1", 1000.0), ("resonance1", 3.5)], Signal::SILENCE, 96_000);
    let best =
        (700..1400).step_by(10).max_by(|a, b| tone(&out, *a as f32, 48_000).total_cmp(&tone(&out, *b as f32, 48_000)));
    assert!(matches!(best, Some(f) if (900..1150).contains(&f)), "{best:?}");
}

/// The cell's own noise: about -93 dBFS at the defaults, the two sides apart, the same every time
#[test]
fn it_has_the_noise_of_its_cells() {
    let a = run_with(["low-pass"; 2], &[], Signal::SILENCE, 96_000, 2, &[]);
    let level = db(rms(&a[0], 48_000));
    assert!((-96.0..-88.0).contains(&level), "{level}");
    assert!(a[0] != a[1]);
    assert_eq!(a, run_with(["low-pass"; 2], &[], Signal::SILENCE, 96_000, 2, &[]));
    // with both off it is silent: nothing is patched
    let off = run(["low-pass"; 2], &[("filter1Enabled", 0.0), ("filter2Enabled", 0.0)], Signal::SILENCE, 96_000);
    assert!(peak(&off) == 0.0);
}

/// The 2x oversampling of the cells delays the signal by what the unit reports
#[test]
fn it_reports_its_latency() {
    let p = make(["all-pass"; 2], &[ONE, ("cutoff1", 20_000.0), ("resonance1", 10.0)], 2);
    let reported = p.latency() as f32;
    SIGNAL.with(|s| s.set(Signal::nominal(500.0)));
    STOP.with(|s| s.set(u64::MAX));
    let out = bench(p, 2).render(96_000, 256, &[], false);
    let lag = lag_samples(&out[0], 500.0, 48_000);
    assert!((lag - reported).abs() < 0.6, "measured {lag}, reported {reported}");
}

/// A low cutoff is where it should be: 20 Hz, 12 dB an octave, a tone at 1 kHz at -68 dB
#[test]
fn a_very_low_cutoff_is_exact() {
    let g = gain("low-pass", &[("cutoff1", 20.0), ("resonance1", 0.7071)], 1000.0, 0.0);
    assert!((g + 67.96).abs() < 0.5, "{g}");
    let g = gain("low-pass", &[("cutoff1", 5.0), ("resonance1", 0.7071)], 1000.0, 0.0);
    assert!((g + 92.04).abs() < 1.0, "{g}");
}

/// The legacy Moog and state-variable filters had no ceiling: their feedback grew to a clamp of 10 and the output
/// curve y - y^3/6 turned it over beyond 1.4: peaks of 4 to 7 at a resonance of 3 to 10 (+12 to +17 dBFS), and 33
/// for the state-variable low-pass at 10. The cells now saturate in their loops
#[test]
fn the_resonance_has_a_ceiling() {
    let s = Signal::nominal(1000.0);
    SIGNAL.with(|c| c.set(s));
    for (kind, key, q, floor) in [
        (FilterType::Moog, "moog", 3.0, 3.0),
        (FilterType::Moog, "moog", 10.0, 3.0),
        (FilterType::LowpassSv, "sv-low-pass", 10.0, 10.0),
    ] {
        let old = peak(&legacy(96_000, |_| (kind, 1000.0, q, true))[48_000..]);
        let new = run([key; 2], &[ONE, ("cutoff1", 1000.0), ("resonance1", f64::from(q))], s, 96_000);
        assert!(old > floor, "{key}: the legacy peak was {old}");
        assert!(peak(&new[48_000..]) < 0.6, "{key} q{q}: {}", peak(&new[48_000..]));
    }
}

/// Switching a filter off cut its sound at once (a step, heard as a click); it now fades in 2 ms, and its memory
/// goes with it: the legacy filter stopped computing, kept what it had, and rang with it when it came back
#[test]
fn the_switch_does_not_click_and_comes_back_clean() {
    let s = Signal::nominal(1000.0);
    SIGNAL.with(|c| c.set(s));
    STOP.with(|c| c.set(u64::MAX));
    let old = legacy(96_000, |b| (FilterType::LowPass, 7000.0, 0.5, b < 1500));
    let new = run_with(
        ["low-pass"; 2],
        &[ONE, ("filter2Enabled", 0.0)],
        s,
        96_000,
        2,
        &[change("filter1Enabled", 0.0, 48_000)],
    )
    .swap_remove(0);
    let (old_jump, new_jump) = (jump(&old[47_000..60_000]), jump(&new[47_000..60_000]));
    // (a 1 kHz tone at 0 VU steps 0.0165 a sample by itself)
    assert!(old_jump > 0.04 && new_jump < 0.02, "legacy {old_jump}, now {new_jump}");
    // a resonant filter rings, is switched off while it does and on again over silence
    let p = [ONE, ("cutoff1", 1000.0), ("resonance1", 10.0), ("filter2Enabled", 0.0)];
    let s = Signal::at(1000.0, -10.0);
    SIGNAL.with(|c| c.set(s));
    STOP.with(|c| c.set(24_000));
    let old = legacy(96_000, |b| (FilterType::LowPass, 1000.0, 10.0, !(750..2250).contains(&b)));
    let ev = [change("filter1Enabled", 0.0, 24_000), change("filter1Enabled", 1.0, 72_000)];
    let new = bench(make(["low-pass"; 2], &p, 2), 2).render(96_000, 256, &ev, false).swap_remove(0);
    let (old_ring, new_ring) = (peak(&old[72_000..80_000]), peak(&new[72_000..80_000]));
    assert!(old_ring > 0.01, "the legacy filter rang with {old_ring}");
    assert!(new_ring < 1e-3, "now {new_ring}");
}

/// Changing a filter's type while it plays: the old filter is carried over and fades out under the new one
/// (the legacy one kept the old memory in the new filter, or started the new from nothing)
#[test]
fn a_type_change_crossfades() {
    let s = Signal::nominal(1000.0);
    SIGNAL.with(|c| c.set(s));
    STOP.with(|c| c.set(u64::MAX));
    let p = [ONE, ("cutoff1", 4000.0), ("filter2Enabled", 0.0)];
    let mut b = bench(make(["low-pass"; 2], &p, 2), 2);
    let mut out = b.render(48_000, 256, &[], false).swap_remove(0);
    let (adopted, _old) = b.replace(make(["high-pass"; 2], &p, 2), false);
    assert!(matches!(adopted, lm_render::Adopted::Yes));
    out.extend(b.render(48_000, 256, &[], false).swap_remove(0));
    let new_jump = jump(&out[47_000..52_000]);
    let old = legacy(96_000, |b| (if b < 1500 { FilterType::LowPass } else { FilterType::HiPass }, 4000.0, 0.5, true));
    let old_jump = jump(&old[47_000..52_000]);
    assert!(new_jump < NOMINAL * 0.2 && new_jump < old_jump, "legacy {old_jump}, now {new_jump}");
    // the high-pass has taken over: 1 kHz through a high-pass at 4 kHz is 12 dB or more down
    assert!(db(tone(&out, 1000.0, 90_000) / s.peak) < -10.0);
}

/// A cutoff that jumps in the middle of a resonant sound does not pop
#[test]
fn a_cutoff_step_is_smooth() {
    let s = Signal::nominal(1000.0);
    let p = [ONE, ("cutoff1", 200.0), ("resonance1", 10.0), ("filter2Enabled", 0.0)];
    let out = run_with(["low-pass"; 2], &p, s, 96_000, 2, &[change("cutoff1", 8000.0, 48_000)]).swap_remove(0);
    assert!(sane(&[out.clone()]) && jump(&out[47_000..60_000]) < 0.1, "{}", jump(&out[47_000..60_000]));
}

/// Every type at its extremes, 20 dB over 0 VU, on one and two channels: finite, bounded, and not stuck
#[test]
fn the_extremes_stay_sane() {
    for t in FilterType::ALL.map(|t| t.key()) {
        for channels in [1u16, 2] {
            for (cut, q, hz) in
                [(20_000.0, 10.0, 1000.0), (1.0, 0.01, 1000.0), (1000.0, 10.0, 1000.0), (20_000.0, 10.0, 15_000.0)]
            {
                let params = [
                    ("cutoff1", cut),
                    ("resonance1", q),
                    ("gain1", 200.0),
                    ("cutoff2", cut),
                    ("resonance2", q),
                    ("gain2", 200.0),
                    ("mix", 0.3),
                ];
                let out = run_with([t; 2], &params, Signal::at(hz, 20.0), 48_000, channels, &[]);
                assert!(sane(&out), "{t} {channels}ch cutoff {cut} q {q}");
                assert!(out.iter().all(|c| peak(c) <= 1.01), "{t}: {}", peak(&out[0]));
            }
        }
    }
}

/// A mono channel is the same filter: the gain at 1 kHz is the stereo one
#[test]
fn a_mono_channel_is_the_same_filter() {
    let s = Signal::nominal(1000.0);
    let mono = run_with(["low-pass"; 2], &[], s, 96_000, 1, &[]).swap_remove(0);
    let stereo = run(["low-pass"; 2], &[], s, 96_000);
    let (a, b) = (db(tone(&mono, 1000.0, 48_000)), db(tone(&stereo, 1000.0, 48_000)));
    assert!((a - b).abs() < 0.05, "{a} {b}");
    assert!(residue_dbfs(&mono, 1000.0, 48_000) < -85.0);
}
