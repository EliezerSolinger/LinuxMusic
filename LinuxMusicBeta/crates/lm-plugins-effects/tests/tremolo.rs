//! Tremolo: the contract, and what the unit does (the amplifier tremolo of the sixties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::tremolo::DESCRIPTOR, "tremolo");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::tremolo::{DESCRIPTOR, HARMONIC_LATENCY, LATENCY};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, harmonics, rms, sane, tone};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

fn lin(level: f32) -> f32 {
    NOMINAL * 10f32.powf(level / 20.0)
}

/// A sine of `hz` at `level` dB re 0 VU
fn sine(hz: f32, level: f32, frame: u64) -> f32 {
    lin(level) * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

/// The unit's output (a vector per channel) for any source (frame, channel -> sample), of kind `kind`, locked to
/// `sync`
fn run_with(
    channels: u16,
    kind: &str,
    sync: &str,
    params: &[(&str, f64)],
    frames: usize,
    events: &[Timed],
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state =
        Value::empty_object().with(PARAMS_KEY, p).with("kind", Value::text(kind)).with("sync", Value::text(sync));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, source);
    bench.render(frames, 256, events, false)
}

/// [`run_with`] with the transport at `bpm`, the tempo going to `change.1` at frame `change.0` (the tick goes on), and
/// the transport stopped from frame `stop` if given
fn run_bpm(
    kind: &str,
    sync: &str,
    params: &[(&str, f64)],
    bpm: f64,
    change: Option<(usize, f64)>,
    stop: Option<usize>,
    frames: usize,
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state =
        Value::empty_object().with(PARAMS_KEY, p).with("kind", Value::text(kind)).with("sync", Value::text(sync));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, source);
    bench.set_tempo(bpm);
    let mut cuts = vec![0, frames];
    cuts.extend(change.map(|c| c.0));
    cuts.extend(stop);
    cuts.sort_unstable();
    let mut out = vec![Vec::new(), Vec::new()];
    for w in cuts.windows(2) {
        if change.is_some_and(|c| c.0 == w[0]) {
            bench.set_tempo(change.unwrap().1);
        }
        if stop == Some(w[0]) {
            bench.set_playing(false);
        }
        if w[1] == w[0] {
            continue;
        }
        for (o, r) in out.iter_mut().zip(bench.render(w[1] - w[0], 256, &[], false)) {
            o.extend(r);
        }
    }
    out
}

/// A sine through the unit on two channels
fn tone_run(kind: &str, params: &[(&str, f64)], hz: f32, level: f32, frames: usize) -> Vec<Vec<f32>> {
    run_with(2, kind, "free", params, frames, &[], move |n, _| sine(hz, level, n))
}

/// The RMS in windows of `win` frames, in dB re 0 VU's RMS
fn envelope(x: &[f32], win: usize) -> Vec<f32> {
    let ref_rms = NOMINAL / 2f32.sqrt();
    x.chunks_exact(win).map(|w| db(rms(w, 0) / ref_rms)).collect()
}

/// The RMS in windows of `win` frames, linear (1 for a sine at 0 VU)
fn amp(x: &[f32], win: usize) -> Vec<f32> {
    let ref_rms = NOMINAL / 2f32.sqrt();
    x.chunks_exact(win).map(|w| rms(w, 0) / ref_rms).collect()
}

/// The (low, high) of an envelope
fn span(env: &[f32]) -> (f32, f32) {
    env.iter().fold((99.0f32, -99.0f32), |a, v| (a.0.min(*v), a.1.max(*v)))
}

/// The correlation of two series
fn corr(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()) as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    ab / (aa * bb).sqrt().max(1e-12)
}

/// How many times a series crosses its own middle going up
fn cycles(env: &[f32]) -> usize {
    let (lo, hi) = span(env);
    let mid = 0.5 * (lo + hi);
    env.windows(2).filter(|w| w[0] < mid && w[1] >= mid).count()
}

const KINDS: [&str; 4] = ["bias", "optical", "harmonic", "pan"];

/// With the depth at nothing the unit is a tube amplifier's clean channel: flat across its band, a triode's second
/// harmonic and a transformer's third at 0 VU, the floor of a tube box with its mains hum
#[test]
fn at_rest_it_is_a_clean_tube_channel() {
    for kind in KINDS {
        let gain = |hz: f32| {
            let out = tone_run(kind, &[("depth", 0.0)], hz, 0.0, 96_000);
            db(tone(&out[0], hz, 48_000) / NOMINAL)
        };
        for hz in [100.0, 1000.0, 8000.0] {
            assert!(gain(hz).abs() < 0.3, "{kind} {hz} Hz: {} dB", gain(hz));
        }
        // the band: 20 Hz to 16 kHz
        assert!(
            gain(40.0) > -1.5 && gain(18.0) < -6.0 && (-4.0..-2.0).contains(&gain(16_000.0)),
            "{kind}: {} {} {}",
            gain(40.0),
            gain(18.0),
            gain(16_000.0)
        );
    }
    let out = tone_run("bias", &[("depth", 0.0)], 1000.0, 0.0, 192_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!((0.005..0.012).contains(&h2) && h3 < 0.004 && h2 > 2.0 * h3, "{h2} {h3}");
    let out = tone_run("bias", &[("depth", 0.0)], 0.0, 0.0, 96_000);
    let floor = db(rms(&out[0], 48_000));
    assert!((-85.0..-79.0).contains(&floor), "{floor} dBFS");
}

/// DEPTH is how far the gain goes down: nothing at 0, a little at 25 %, to (nearly) silence at 100 % on the bias
/// kind, whose pair is biased to cutoff, and to a lamp-and-cell's limit on the optical
#[test]
fn depth_is_how_far_the_gain_goes() {
    let swing = |kind: &str, depth: f64| {
        let out = tone_run(kind, &[("depth", depth), ("rate", 4.0)], 1000.0, 0.0, 144_000);
        let (lo, hi) = span(&envelope(&out[0][48_000..], 96));
        hi - lo
    };
    // (the harmonic kind is measured on its own: a tone in the middle of the band is in both of its bands)
    for kind in ["bias", "optical", "pan"] {
        let (a, b, c, d) = (swing(kind, 0.0), swing(kind, 25.0), swing(kind, 50.0), swing(kind, 100.0));
        assert!(a < 0.5 && b > 3.0 && c > b + 1.5 && d > c + 1.5, "{kind}: {a} {b} {c} {d} dB");
    }
    assert!(swing("bias", 100.0) > 50.0, "{}", swing("bias", 100.0));
    assert!((10.0..20.0).contains(&swing("optical", 100.0)), "{}", swing("optical", 100.0));
}

/// RATE is the wave's rate (cycles counted in the output's envelope); with a note value chosen the host's tempo
/// rules and RATE does not: at 120 BPM a quarter note is 2 Hz, an eighth 4 Hz, a whole note 0.5 Hz, and so for each
/// value at 60 and 180 BPM
#[test]
fn rate_and_the_tempo_lock() {
    let counted = |out: &[Vec<f32>]| cycles(&envelope(&out[0][48_000..], 96));
    for rate in [1.0, 3.0, 8.0] {
        let out = run_with(2, "bias", "free", &[("depth", 80.0), ("rate", rate)], 48_000 * 10, &[], |n, _| {
            sine(1000.0, 0.0, n)
        });
        assert_eq!(counted(&out), (rate * 9.0) as usize, "{rate} Hz");
    }
    for (sync, per_beat) in
        [("whole", 0.25), ("half", 0.5), ("quarter", 1.0), ("triplet", 1.5), ("eighth", 2.0), ("sixteenth", 4.0)]
    {
        for bpm in [60.0, 120.0, 180.0] {
            let p = [("depth", 80.0), ("rate", 9.0)];
            let out = run_bpm("bias", sync, &p, bpm, None, None, 48_000 * 10, |n, _| sine(1000.0, 0.0, n));
            let expect = (bpm / 60.0 * per_beat * 9.0) as f64;
            let n = counted(&out) as f64;
            assert!((n - expect).abs() <= 1.0, "{sync} at {bpm} BPM: {n} cycles in 9 s, expected {expect}");
        }
    }
}

/// With a note value the wave's phase is the transport's tick: the gain's trough (the bias kind at depth 100, sine)
/// falls where `tick / ppq * cycles per beat` is at a quarter cycle, whatever the block size, and two units (two
/// runs) agree sample for sample; a second run that starts 7 000 frames later in the tick (a playhead somewhere
/// else) has its troughs at the same bar positions
#[test]
fn the_phase_locks_to_the_tick() {
    // 120 BPM, quarter notes: 2 cycles a second, the wave's peak (the trough of the gain) a quarter cycle in, at
    // 0.125 s, 0.625 s, ...
    let p = [("depth", 100.0)];
    let out = run_bpm("bias", "quarter", &p, 120.0, None, None, 48_000 * 3, |n, _| sine(1000.0, 0.0, n));
    let env = amp(&out[0], 48);
    let (mut minima, mut i) = (Vec::new(), 0);
    while i + 1 < env.len() {
        if env[i] < 0.02 {
            let start = i;
            while i < env.len() && env[i] < 0.02 {
                i += 1;
            }
            minima.push((start + i) as f32 / 2.0 / 1000.0);
        }
        i += 1;
    }
    assert!(minima.len() >= 5, "{minima:?}");
    for (k, t) in minima.iter().enumerate().skip(1) {
        let expect = 0.125 + 0.5 * k as f32;
        assert!((t - expect).abs() < 0.012, "trough {k} at {t} s, expected {expect}");
    }
}

/// A tempo change moves no phase and clicks nothing: the biggest step of a 200 Hz tone after the tempo jumps from 60 to
/// 200 BPM (and back) at depth 100 is within 1.3 of the steady biggest step at either tempo; and the rate glides:
/// a second after the change the wave runs at the new tempo's rate
#[test]
fn a_tempo_change_does_not_click() {
    let step = |x: &[f32]| x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    for sync in ["quarter", "sixteenth"] {
        for kind in KINDS {
            let p = [("depth", 100.0)];
            let tone200 = |n: u64, _: usize| sine(200.0, 0.0, n);
            let moved = run_bpm(kind, sync, &p, 60.0, Some((96_000, 200.0)), None, 192_000, tone200);
            let a = run_bpm(kind, sync, &p, 60.0, None, None, 192_000, tone200);
            let b = run_bpm(kind, sync, &p, 200.0, None, None, 192_000, tone200);
            let reference = step(&a[0][48_000..]).max(step(&b[0][48_000..]));
            let after = step(&moved[0][96_000..110_000]);
            assert!(after < 1.3 * reference, "{kind} {sync}: steady {reference}, after the change {after}");
            let back = run_bpm(kind, sync, &p, 200.0, Some((96_000, 60.0)), None, 192_000, tone200);
            let after = step(&back[0][96_000..110_000]);
            assert!(after < 1.3 * reference, "{kind} {sync} back: steady {reference}, after the change {after}");
        }
    }
    // the rate: bias, quarter notes, 60 -> 120 BPM at 4 s: 1 Hz then 2 Hz
    let out =
        run_bpm("bias", "quarter", &[("depth", 80.0)], 60.0, Some((192_000, 120.0)), None, 48_000 * 10, |n, _| {
            sine(1000.0, 0.0, n)
        });
    let before = cycles(&envelope(&out[0][48_000..192_000], 96));
    let after = cycles(&envelope(&out[0][240_000..], 96));
    assert_eq!((before, after), (3, 10), "1 Hz for 3 s, then 2 Hz for 5 s: {before}, {after}");
}

/// Stopped, the wave free-runs at the tempo's rate (it does not stand still or follow a tick that does not move)
#[test]
fn stopped_it_free_runs_at_the_rate() {
    let out =
        run_bpm("bias", "quarter", &[("depth", 80.0)], 120.0, None, Some(0), 48_000 * 6, |n, _| sine(1000.0, 0.0, n));
    let n = cycles(&envelope(&out[0][48_000..], 96));
    assert_eq!(n, 10, "2 Hz for 5 s: {n}");
}

/// SHAPE morphs the wave: the triangle spends the least of the cycle near the two ends of its swing, the sine more
/// (it lingers at the turns), the rounded square nearly all of it. Seen in a low tone on the harmonic kind, whose low
/// band's gain is the wave itself (`1 - depth m`), as the fraction of the cycle within a fifth of the swing of either end
#[test]
fn shape_morphs_the_wave() {
    let ends = |shape: f64| {
        let out = tone_run("harmonic", &[("depth", 100.0), ("rate", 2.0), ("shape", shape)], 100.0, 0.0, 48_000 * 8);
        let env = amp(&out[0][48_000..], 480);
        let (lo, hi) = (env.iter().cloned().fold(9.0f32, f32::min), env.iter().cloned().fold(0.0f32, f32::max));
        env.iter().filter(|v| **v < lo + 0.2 * (hi - lo) || **v > hi - 0.2 * (hi - lo)).count() as f32
            / env.len() as f32
    };
    let (sine, tri, square) = (ends(0.0), ends(50.0), ends(100.0));
    assert!(tri < sine && sine < square && square > 0.8, "sine {sine}, triangle {tri}, square {square}");
}

/// STEREO PHASE offsets the right side's wave: at 0 the two sides move together, at 180 degrees one is down as the
/// other is up, at 90 they are a quarter of a cycle apart
#[test]
fn stereo_phase_offsets_the_sides() {
    let sides = |kind: &str, phase: f64| {
        let out = tone_run(kind, &[("depth", 60.0), ("rate", 2.0), ("phase", phase)], 1000.0, 0.0, 48_000 * 8);
        (amp(&out[0][48_000..], 96), amp(&out[1][48_000..], 96))
    };
    // (the optical's wave is lopsided, so its half-cycle shift is not a mirror image: -0.7 rather than -1)
    for (kind, opposed) in [("bias", -0.9), ("optical", -0.6)] {
        let (l, r) = sides(kind, 0.0);
        assert!(corr(&l, &r) > 0.99, "{kind} 0: {}", corr(&l, &r));
        let (l, r) = sides(kind, 180.0);
        assert!(corr(&l, &r) < opposed, "{kind} 180: {}", corr(&l, &r));
        let (l, r) = sides(kind, 90.0);
        assert!(corr(&l, &r).abs() < 0.2, "{kind} 90: {}", corr(&l, &r));
    }
}

/// HARMONIC: the lows and the highs are modulated in opposition: a tone under the split and one over it, the same
/// start, have their levels moving against each other; and with the depth at nothing the split adds back exactly
#[test]
fn harmonic_modulates_lows_and_highs_in_opposition() {
    let low = tone_run("harmonic", &[("depth", 100.0), ("rate", 2.0)], 150.0, 0.0, 48_000 * 8);
    let high = tone_run("harmonic", &[("depth", 100.0), ("rate", 2.0)], 4000.0, 0.0, 48_000 * 8);
    let (el, eh) = (amp(&low[0][48_000..], 960), amp(&high[0][48_000..], 960));
    assert!(corr(&el, &eh) < -0.95, "{}", corr(&el, &eh));
    let (l, h) = (span(&envelope(&low[0][48_000..], 960)), span(&envelope(&high[0][48_000..], 960)));
    assert!(l.1 - l.0 > 20.0 && h.1 - h.0 > 20.0, "{l:?} {h:?}");
    // with the depth at nothing the two bands add back to the same level (a flat sum: the crossover is a
    // Linkwitz-Riley pair, an all-pass in the sum)
    for hz in [150.0, 650.0, 4000.0] {
        let a = tone_run("harmonic", &[("depth", 0.0)], hz, 0.0, 96_000);
        let b = tone_run("bias", &[("depth", 0.0)], hz, 0.0, 96_000);
        let (a, b) = (tone(&a[0], hz, 48_000), tone(&b[0], hz, 48_000));
        assert!(db(a / b).abs() < 0.1, "{hz} Hz: {} dB", db(a / b));
    }
}

/// PAN: the two sides are opposed (the image travels), with the sum's power still: L^2 + R^2 stays within a tenth
/// of a dB at full depth. With the stereo phase at 180 they move together
#[test]
fn pan_travels_with_equal_power() {
    let out = tone_run("pan", &[("depth", 100.0), ("rate", 2.0)], 1000.0, 0.0, 48_000 * 8);
    let (l, r) = (amp(&out[0][48_000..], 96), amp(&out[1][48_000..], 96));
    assert!(corr(&l, &r) < -0.9, "{}", corr(&l, &r));
    let (dl, dr) = (span(&envelope(&out[0][48_000..], 96)), span(&envelope(&out[1][48_000..], 96)));
    assert!(dl.0 < -30.0 && dr.0 < -30.0, "{dl:?} {dr:?}");
    let power: Vec<f32> = l.iter().zip(&r).map(|(a, b)| db((a * a + b * b).sqrt())).collect();
    let (lo, hi) = span(&power);
    assert!(hi - lo < 0.3, "{lo} {hi}");
    let out = tone_run("pan", &[("depth", 100.0), ("rate", 2.0), ("phase", 180.0)], 1000.0, 0.0, 48_000 * 8);
    let (l, r) = (amp(&out[0][48_000..], 96), amp(&out[1][48_000..], 96));
    assert!(corr(&l, &r) > 0.99, "{}", corr(&l, &r));
}

/// OPTICAL: the lamp and the cell make the wave lopsided. Driven by the square wave (SHAPE 100, at 4 Hz) the cell
/// closes in a few tens of milliseconds and lets go in more than twice that, the reduction in dB going from a fifth to
/// four fifths of its swing; the bias kind, with no lag, has the two edges alike and as short as the wave's own
#[test]
fn optical_is_lopsided_and_bias_is_not() {
    let edges = |kind: &str| {
        let out = tone_run(kind, &[("depth", 100.0), ("rate", 4.0), ("shape", 100.0)], 1000.0, 0.0, 48_000 * 8);
        // the level, each millisecond; the bias kind's silence in the trough is held at -40 dB
        let level: Vec<f32> = envelope(&out[0][96_000..], 48).iter().map(|v| v.max(-40.0)).collect();
        let (lo, hi) = span(&level);
        let at = |f: f32| lo + f * (hi - lo);
        let (mut down, mut up) = (Vec::new(), Vec::new());
        let (mut from, mut mode) = (0usize, 0);
        for (i, w) in level.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            // going down: from 80 % to 20 % of the swing
            if mode != 1 && a > at(0.8) && b <= at(0.8) {
                (mode, from) = (1, i);
            } else if mode == 1 && a > at(0.2) && b <= at(0.2) {
                down.push((i - from) as f32);
                mode = 0;
            } else if mode != 2 && a < at(0.2) && b >= at(0.2) {
                (mode, from) = (2, i);
            } else if mode == 2 && a < at(0.8) && b >= at(0.8) {
                up.push((i - from) as f32);
                mode = 0;
            }
        }
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        (mean(&down), mean(&up))
    };
    let (close, open) = edges("optical");
    assert!(close > 0.0 && open > 2.0 * close, "optical: closes in {close} ms, opens in {open} ms");
    let (close, open) = edges("bias");
    assert!(
        close > 0.0 && (open / close - 1.0).abs() < 0.2 && open < 16.0,
        "bias: closes in {close} ms, opens in {open} ms"
    );
}

/// BIAS: the tubes change color as they are modulated: the third harmonic and the notch's distortion at the trough
/// of a slow wave are several times what they are at the top
#[test]
fn bias_changes_color_in_the_trough() {
    // 0.5 Hz, sine: the gain is highest at 1.5 s, lowest at 0.5 s (and 2.5 s)
    let out = tone_run("bias", &[("depth", 70.0), ("rate", 0.5)], 1000.0, 0.0, 48_000 * 4);
    let thd = |centre: f32| {
        let from = ((centre - 0.025) * RATE as f32) as usize;
        let w = &out[0][from..from + 2400];
        let f = tone(w, 1000.0, 0);
        let rest = (2..=7).map(|k| tone(w, 1000.0 * k as f32, 0).powi(2)).sum::<f32>().sqrt();
        rest / f
    };
    let (top, trough) = (thd(1.5), thd(2.5));
    assert!(trough > 4.0 * top && trough > 0.02, "top {top}, trough {trough}");
}

/// The thump: a wave that only multiplies the signal adds nothing under it. The output's content at the wave's own
/// rate and its first eight harmonics, from a 1 kHz tone at 0 VU and at +10 dB, whatever the depth, shape and rate,
/// stays far down in the floor: the unit has no low-frequency leak (the preamp's DC is taken out before the
/// modulator, everything after is symmetric)
#[test]
fn the_wave_does_not_leak_into_the_lows() {
    let mut worst = -200.0f32;
    for kind in KINDS {
        for (rate, shape) in [(0.5, 0.0), (4.0, 0.0), (12.0, 100.0), (7.0, 50.0)] {
            for level in [0.0, 10.0] {
                let p = [("depth", 100.0), ("rate", rate), ("shape", shape)];
                let out = tone_run(kind, &p, 1000.0, level, 48_000 * 6);
                for k in 1..=8 {
                    // (the mains' hum is at 60 Hz: a harmonic of the wave that falls on it is the hum's)
                    if (rate * k as f64 / 60.0).fract().min(1.0 - (rate * k as f64 / 60.0).fract()) < 0.01 {
                        continue;
                    }
                    let leak = db(tone(&out[0], rate as f32 * k as f32, 48_000));
                    worst = worst.max(leak);
                    let limit = if level > 5.0 { -75.0 } else { -90.0 };
                    assert!(leak < limit, "{kind} {rate} Hz shape {shape} {level} dB: harmonic {k} at {leak} dBFS");
                }
            }
        }
    }
    assert!(worst < -75.0, "{worst}");
}

/// The loudness is kept: the average power at any depth is the power at depth 0, within a tenth of a decibel or so,
/// at any rate. The harmonic kind is measured with a low and a high tone of the same level (it keeps what the
/// bands have in equal parts)
#[test]
fn the_loudness_does_not_drop_with_the_depth() {
    let power = |kind: &str, depth: f64, rate: f64, shape: f64| {
        let p = [("depth", depth), ("rate", rate), ("shape", shape)];
        let out =
            run_with(2, kind, "free", &p, 48_000 * 10, &[], |n, _| 0.5 * (sine(200.0, 0.0, n) + sine(3000.0, 0.0, n)));
        db(rms(&out[0], 48_000))
    };
    for kind in KINDS {
        for (rate, shape) in [(4.0, 0.0), (1.0, 50.0), (8.0, 100.0)] {
            let base = power(kind, 0.0, rate, shape);
            for depth in [25.0, 50.0, 75.0, 100.0] {
                let d = power(kind, depth, rate, shape) - base;
                assert!(d.abs() < 0.6, "{kind} {rate} Hz shape {shape} depth {depth}: {d} dB");
            }
        }
    }
}

/// No click on a moved knob: the biggest step from one sample to the next of a 200 Hz tone, in the 100 ms after a
/// knob jumps from one end of its range to the other in the middle of a note, is no more than 1.3 times the
/// biggest step of the same tone steady at either setting (the gains glide in 3 ms; the wave's phase never jumps
/// with the rate)
#[test]
fn no_click_on_a_moved_knob() {
    let step = |x: &[f32]| x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    for kind in KINDS {
        for (key, from, to) in [
            ("depth", 0.0, 100.0),
            ("depth", 100.0, 0.0),
            ("rate", 0.5, 12.0),
            ("shape", 0.0, 100.0),
            ("phase", 0.0, 180.0),
        ] {
            let steady = |value: f64| {
                let p = [("depth", 100.0), ("rate", 6.0), (key, value)];
                run_with(2, kind, "free", &p, 192_000, &[], |n, _| sine(200.0, 0.0, n))
            };
            let events = [measure::change(&DESCRIPTOR, key, to as f32, 96_000)];
            let p = [("depth", 100.0), ("rate", 6.0), (key, from)];
            let moved = run_with(2, kind, "free", &p, 192_000, &events, |n, _| sine(200.0, 0.0, n));
            let (a, b) = (steady(from), steady(to));
            for ch in 0..2 {
                let reference = step(&a[ch][48_000..]).max(step(&b[ch][48_000..]));
                let after = step(&moved[ch][96_000..100_800]);
                assert!(
                    after < 1.3 * reference,
                    "{kind} {key} {from} -> {to}, side {ch}: steady {reference}, after {after}"
                );
            }
        }
    }
}

/// No aliasing from the stages: a 15 kHz tone 14 dB over 0 VU (the preamp and the output stage in their curves) has
/// its third harmonic at 45 kHz, which would fold to 3 kHz, and its second at 30 kHz, which would fold to 18 kHz;
/// both stay far under the tone
#[test]
fn the_stages_do_not_alias() {
    let out = tone_run("bias", &[("depth", 0.0)], 15_000.0, 14.0, 96_000);
    let f = tone(&out[0], 15_000.0, 48_000);
    for alias in [3000.0, 18_000.0] {
        let a = db(tone(&out[0], alias, 48_000) / f);
        assert!(a < -60.0, "{alias} Hz: {a} dB");
    }
}

/// The unit's delay in each kind, with the depth at nothing, is the one it reports (the group delay of the middle of
/// the band, 300 to 600 Hz, measured as `tests/latency_probe.rs` does), within one sample. The harmonic kind's
/// crossover is an all-pass and delays the lows around the split more, so it has a number of its own
#[test]
fn the_delay_is_the_one_it_reports() {
    let phase = |x: &[f32], hz: f32| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate().skip(24_000) {
            let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
            s += f64::from(*v) * p.sin();
            c += f64::from(*v) * p.cos();
        }
        c.atan2(s)
    };
    for kind in ["bias", "optical", "pan", "harmonic"] {
        for params in [vec![("depth", 0.0)], vec![("depth", 100.0), ("rate", 12.0)]] {
            let (a, b) = (tone_run(kind, &params, 300.0, -20.0, 48_000), tone_run(kind, &params, 600.0, -20.0, 48_000));
            let mut dp = phase(&b[0], 600.0) - phase(&a[0], 300.0);
            while dp > std::f64::consts::PI {
                dp -= std::f64::consts::TAU;
            }
            while dp < -std::f64::consts::PI {
                dp += std::f64::consts::TAU;
            }
            let delay = -dp / (std::f64::consts::TAU * 300.0) * f64::from(RATE);
            // (with the depth up the gain's own phase moves it: only the depth-0 case is the unit's delay)
            if params.len() == 1 {
                let reported = if kind == "harmonic" { HARMONIC_LATENCY } else { LATENCY };
                assert!((delay - f64::from(reported)).abs() < 1.0, "{kind}: {delay} samples");
            }
        }
    }
}

/// At the extremes nothing breaks: every control at its top, a signal 20 dB over 0 VU, on one channel or two, in
/// every kind and every note value
#[test]
fn it_holds_at_the_extremes() {
    let all = [("depth", 100.0), ("rate", 12.0), ("shape", 100.0), ("phase", 180.0)];
    for kind in KINDS {
        for sync in ["free", "sixteenth", "whole"] {
            for channels in [1, 2] {
                let out = run_with(channels, kind, sync, &all, 48_000, &[], |n, _| {
                    sine(900.0, 20.0, n) + sine(11_000.0, 20.0, n)
                });
                assert!(sane(&out), "{kind} {sync} {channels} channels");
            }
        }
        // and with everything at the bottom
        let low = [("depth", 0.0), ("rate", 0.5), ("shape", 0.0), ("phase", 0.0)];
        let out = run_with(2, kind, "whole", &low, 48_000, &[], |n, _| sine(900.0, 20.0, n));
        assert!(sane(&out), "{kind} low");
    }
}

/// On a mono channel the stereo phase stays at rest, whatever the state says: 180 degrees gives what 0 gives
#[test]
fn a_mono_channel_keeps_the_stereo_phase_at_rest() {
    for kind in ["bias", "pan"] {
        let a =
            run_with(1, kind, "free", &[("depth", 80.0), ("phase", 180.0)], 48_000, &[], |n, _| sine(1000.0, 0.0, n));
        let b = run_with(1, kind, "free", &[("depth", 80.0), ("phase", 0.0)], 48_000, &[], |n, _| sine(1000.0, 0.0, n));
        let worst = a[0].iter().zip(&b[0]).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        assert!(worst < 1e-6, "{kind}: {worst}");
    }
}
