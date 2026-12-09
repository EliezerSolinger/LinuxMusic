//! Spring reverb: the contract, and what the unit does (the tank of three springs: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::spring_reverb::DESCRIPTOR, "springreverb");

use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::spring_reverb::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE};

/// What the unit is played
#[derive(Clone, Copy, Debug)]
enum Source {
    Silence,
    /// A sine of `hz` and `peak`
    Sine(f32, f32),
    /// One sample of `peak` at the start
    Click(f32),
    /// White noise of `peak` (uniform)
    Noise(f32),
    /// White noise of `peak` for the first `frames` frames
    Burst(f32, u64),
    /// A Hann-windowed 300 Hz sine of `peak`, 40 ms long
    Pluck(f32),
    /// Not-a-number and infinities for the first 100 frames
    Poison,
}

thread_local! {
    static SOURCE: Cell<Source> = const { Cell::new(Source::Silence) };
}

/// White noise of unit peak, from the frame number alone: the same on both sides and for any block size
fn white(frame: u64) -> f32 {
    let mut z = frame.wrapping_add(0x9e37_79b9_7f4a_7c15).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 40) as f32 / 8_388_608.0 - 1.0
}

fn input(frame: u64, _ch: usize, rate: u32) -> f32 {
    match SOURCE.with(Cell::get) {
        Source::Silence => 0.0,
        Source::Sine(hz, peak) => {
            peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
        }
        Source::Click(peak) => {
            if frame == 0 {
                peak
            } else {
                0.0
            }
        }
        Source::Noise(peak) => peak * white(frame),
        Source::Pluck(peak) => {
            if frame < 1920 {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * frame as f64 / 1920.0).cos();
                peak * (w * (frame as f64 * 300.0 * std::f64::consts::TAU / 48_000.0).sin()) as f32
            } else {
                0.0
            }
        }
        Source::Poison => match frame {
            0..50 => f32::NAN,
            50..100 => f32::INFINITY,
            _ => 0.0,
        },
        Source::Burst(peak, frames) => {
            if frame < frames {
                peak * white(frame)
            } else {
                0.0
            }
        }
    }
}

/// The unit's output (one vector per channel) for `frames` of `source`, at `rate`
fn play_at(
    rate: u32,
    channels: u16,
    params: &[(&str, f64)],
    source: Source,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| s.set(source));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap_or_else(|e| panic!("{}: {e}", d.id));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, events, false)
}

fn play(channels: u16, params: &[(&str, f64)], source: Source, frames: usize) -> Vec<Vec<f32>> {
    play_at(RATE, channels, params, source, frames, &[])
}

/// What the tank alone gives for `source`: the wet signal (MIX at 100), the unit's own floor taken away (its noise is
/// the same in a run with silence: it is added at the end)
fn wet(params: &[(&str, f64)], source: Source, frames: usize) -> Vec<Vec<f32>> {
    let mut p = vec![("mix", 100.0)];
    p.extend_from_slice(params);
    let a = play(2, &p, source, frames);
    let floor = play(2, &p, Source::Silence, frames);
    a.iter().zip(&floor).map(|(x, f)| x.iter().zip(f).map(|(x, f)| x - f).collect()).collect()
}

/// The envelope of `x` around `hz` (a Gabor atom of `sigma` seconds), one value every `hop` samples, up to `until`
fn envelope(x: &[f32], hz: f32, sigma: f32, hop: usize, rate: u32) -> Vec<f32> {
    let half = (4.0 * sigma * rate as f32) as usize;
    let atom: Vec<(f32, f32)> = (0..=2 * half)
        .map(|k| {
            let t = (k as f32 - half as f32) / rate as f32;
            let g = (-0.5 * (t / sigma).powi(2)).exp();
            let p = std::f32::consts::TAU * hz * t;
            (g * p.cos(), g * p.sin())
        })
        .collect();
    (0..x.len() / hop)
        .map(|i| {
            let centre = i * hop;
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (k, (c, s)) in atom.iter().enumerate() {
                let n = centre + k;
                if n < half || n - half >= x.len() {
                    continue;
                }
                let v = x[n - half];
                re += v * c;
                im += v * s;
            }
            (re * re + im * im).sqrt()
        })
        .collect()
}

/// When the envelope of `x` at `hz` peaks between `from` and `to` ms: where the tank's response to a click has that
/// frequency (the group delay of the first transit)
fn arrival_ms(x: &[f32], hz: f32, from: f32, to: f32, rate: u32) -> f32 {
    let hop = (rate / 2000) as usize;
    let end = ((to * 1e-3 * rate as f32) as usize + rate as usize / 10).min(x.len());
    let e = envelope(&x[..end], hz, 0.004, hop, rate);
    let (a, b) = ((from * 1e-3 * rate as f32) as usize / hop, (to * 1e-3 * rate as f32) as usize / hop);
    let best = (a..b).max_by(|i, j| e[*i].total_cmp(&e[*j])).unwrap();
    (best * hop) as f32 * 1e3 / rate as f32
}

/// The centre of mass in time of the envelope at `hz` between `from` and `to` ms
fn centroid_ms(x: &[f32], hz: f32, from: f32, to: f32) -> f32 {
    let hop = 24;
    let e = envelope(&x[..(to * 48.0) as usize + 4000], hz, 0.004, hop, RATE);
    let (a, b) = ((from * 48.0) as usize / hop, (to * 48.0) as usize / hop);
    let (mut m0, mut m1) = (0.0f64, 0.0f64);
    for (i, v) in e.iter().enumerate().take(b).skip(a) {
        let p = f64::from(*v).powi(2);
        m0 += p;
        m1 += p * (i * hop) as f64 / 48.0;
    }
    (m1 / m0) as f32
}

/// The decay time (s) of a response: 60 dB over the time its backward-integrated energy takes from -10 to -30 dB
fn rt60(h: &[f32], rate: u32) -> f32 {
    let mut edc = vec![0.0f64; h.len()];
    let mut acc = 0.0f64;
    for i in (0..h.len()).rev() {
        acc += f64::from(h[i]).powi(2);
        edc[i] = acc;
    }
    let at = |target: f64| edc.iter().position(|e| 10.0 * (e / edc[0]).log10() < target).expect("the decay reaches it");
    3.0 * (at(-30.0) - at(-10.0)) as f32 / rate as f32
}

/// The power of `x` at `hz` (a Hann-windowed DFT bin)
fn power_at(x: &[f32], hz: f32, rate: u32) -> f64 {
    let n = x.len();
    let step = f64::from(hz) * std::f64::consts::TAU / f64::from(rate);
    let (rc, rs) = (step.cos(), step.sin());
    let (mut c, mut s) = (1.0f64, 0.0f64);
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
        re += f64::from(*v) * w * c;
        im += f64::from(*v) * w * s;
        (c, s) = (c * rc - s * rs, s * rc + c * rs);
    }
    (re * re + im * im) / n as f64
}

/// The mean power of `x` over a third of an octave round `hz`, over several windows of `x`
fn band_power(x: &[f32], hz: f32) -> f64 {
    let window = 16_384;
    let windows = x.len() / window;
    let (lo, hi) = (hz / 1.122, hz * 1.122);
    let count = (((hi - lo) / (RATE as f32 / window as f32)).ceil() as usize).max(2) * 2;
    let mut total = 0.0;
    for w in 0..windows {
        let seg = &x[w * window..(w + 1) * window];
        total += (0..count).map(|k| power_at(seg, lo + (k as f32 + 0.5) * (hi - lo) / count as f32, RATE)).sum::<f64>()
            / count as f64;
    }
    total / windows as f64
}

/// The rms of `x`
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt() as f32
}

/// How much louder the loudest spectral line of `x` is than its own third octave's mean (dB), with bins of `step` Hz
/// over 100 Hz to 4.5 kHz: a ringing frequency would stand far out; a noise-like tail does so by 8 to 10 dB at most
fn loudest_line(x: &[f32], step: f32) -> (f32, f32) {
    let count = ((4500.0 - 100.0) / step) as usize;
    let bins: Vec<(f32, f64)> =
        (0..count).map(|k| (100.0 + step * k as f32, power_at(x, 100.0 + step * k as f32, RATE))).collect();
    let (mut worst, mut at) = (f32::MIN, 0.0);
    for (hz, p) in &bins {
        let near: Vec<f64> = bins.iter().filter(|(h, _)| *h > hz / 1.122 && *h < hz * 1.122).map(|(_, p)| *p).collect();
        let mean = near.iter().sum::<f64>() / near.len() as f64;
        let r = (10.0 * (p / mean).log10()) as f32;
        if r > worst {
            (worst, at) = (r, *hz);
        }
    }
    (worst, at)
}

/// How uneven the energy of `x` is in the 100 ms from `at_ms` (the coefficient of variation of its power smoothed
/// over 2.5 ms): a few echoes give a large one, a dense wash a small one
fn unevenness(x: &[f32], at_ms: f32) -> f32 {
    let (a, len, smooth) = ((at_ms * 48.0) as usize, 4800usize, 120usize);
    let p: Vec<f32> = x[a..a + len + smooth].iter().map(|v| v * v).collect();
    let sm: Vec<f32> = (0..len).map(|i| p[i..i + smooth].iter().sum::<f32>() / smooth as f32).collect();
    let mean = sm.iter().sum::<f32>() / len as f32;
    let var = sm.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / len as f32;
    var.sqrt() / mean.max(1e-30)
}

/// The phase of the component of `x` at `hz` from `from` on
fn phase(x: &[f32], hz: f32, from: usize) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().skip(from) {
        let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    c.atan2(s)
}

fn tank_level(params: &[(&str, f64)], hz: f32, db_re_0vu: f32) -> f32 {
    let w = wet(params, Source::Sine(hz, NOMINAL * 10f32.powf(db_re_0vu / 20.0)), 96_000);
    rms(&w[0][48_000..])
}

// ---- the tank --------------------------------------------------------------------------------------------------

/// A click into the tank arrives as a chirp: the highs first, the lows after, as the springs' dispersion has it.
/// Measured (left side, 48 kHz): 4 kHz at 28.0 ms, 2 kHz at 31.5, 1 kHz at 37.5, 600 Hz at 41.5, 300 Hz at 44.0, 150 Hz
/// at 45.0 ms: 300 Hz comes 12.5 ms after 2 kHz (the right side: 11.5 ms, its 2 kHz at 39.0)
#[test]
fn a_click_arrives_as_a_chirp() {
    let click = wet(&[], Source::Click(0.5), 48_000);
    let at = |hz: f32| arrival_ms(&click[0], hz, 10.0, 90.0, RATE);
    let (a4, a2, a1, a300) = (at(4000.0), at(2000.0), at(1000.0), at(300.0));
    assert!(a4 < a2 && a2 < a1 && a1 < at(600.0) && at(600.0) < a300, "{a4} {a2} {a1} {} {a300}", at(600.0));
    let spread = a300 - a2;
    assert!((11.0..14.0).contains(&spread), "300 Hz comes {spread} ms after 2 kHz");
    assert!((29.5..33.5).contains(&a2), "2 kHz arrives at {a2} ms");
    // the right side's spring is longer and more dispersive
    let right = |hz: f32| arrival_ms(&click[1], hz, 10.0, 90.0, RATE);
    assert!(
        right(2000.0) > a2 + 4.0 && (10.0..15.0).contains(&(right(300.0) - right(2000.0))),
        "{} {}",
        right(2000.0),
        right(300.0)
    );
}

/// The dispersion is the same at the other sample rates: the springs run at about 16 kHz whatever the rate. Measured: 2 kHz
/// at 31.4 ms and 300 Hz at 44.4 at 44.1 kHz; 31.5 and 44.0 at 96 and at 192 kHz
#[test]
fn the_chirp_is_the_same_at_other_rates() {
    for rate in [44_100u32, 96_000, 192_000] {
        let mut p = vec![("mix", 100.0)];
        p.push(("dwell", 5.0));
        let a = play_at(rate, 2, &p, Source::Click(0.5), rate as usize, &[]);
        let floor = play_at(rate, 2, &p, Source::Silence, rate as usize, &[]);
        let click: Vec<f32> = a[0].iter().zip(&floor[0]).map(|(x, f)| x - f).collect();
        let a2 = arrival_ms(&click, 2000.0, 10.0, 90.0, rate);
        let a300 = arrival_ms(&click, 300.0, 10.0, 90.0, rate);
        assert!(
            (29.0..34.0).contains(&a2) && (11.0..14.5).contains(&(a300 - a2)),
            "{rate} Hz: 2 kHz at {a2}, 300 Hz at {a300}"
        );
    }
}

/// The decay is the springs'. Measured at 48 kHz (60 dB from the energy's fall from -10 to -30 dB): 2.41 s on the left,
/// 2.24 s on the right; with the damper on 0.72 s and 0.67 s; 2.42 s at 44.1, 96 and 192 kHz
#[test]
fn the_decay_is_the_springs() {
    let click = wet(&[], Source::Click(0.5), 48_000 * 5);
    let (l, r) = (rt60(&click[0], RATE), rt60(&click[1], RATE));
    assert!((2.1..2.7).contains(&l) && (2.0..2.7).contains(&r), "RT60 {l} s left, {r} s right");
    let damped = wet(&[("damp", 1.0)], Source::Click(0.5), 48_000 * 3);
    let d = rt60(&damped[0], RATE);
    assert!((0.5..0.9).contains(&d), "damped: {d} s");
}

/// The tail is a wash, not a few frequencies ringing: in the second after the first, no spectral line is more than 12
/// dB over the mean of its third octave (measured 10.5 dB on the left at 1315 Hz, as a noise-like tail does: 8.6 dB
/// is what a random one gives for this many bins)
#[test]
fn the_tail_does_not_ring() {
    let click = wet(&[], Source::Click(0.5), 48_000 * 3);
    for (side, label) in [(0, "left"), (1, "right")] {
        let (over, at) = loudest_line(&click[side][48_000..96_000], 4.0);
        assert!(over < 12.0, "{label}: a line {over} dB over its third octave at {at} Hz");
    }
}

/// The echoes' density builds: the first echoes stand apart, the tail is a wash. Measured (the unevenness of the
/// smoothed power, left): 1.22 in the 100 ms after 30 ms, 0.83 after 60, 0.50 after 120, 0.39 after 300
#[test]
fn the_echo_density_builds() {
    let click = wet(&[], Source::Click(0.5), 48_000 * 2);
    let (early, middle, late) =
        (unevenness(&click[0], 30.0), unevenness(&click[0], 120.0), unevenness(&click[0], 800.0));
    assert!(early > 1.0 && early > 2.0 * late && middle > late, "{early} {middle} {late}");
    assert!(late < 0.5, "{late}");
}

/// The tank's band: nothing under about 100 Hz or over 5 kHz comes back (a six-pole low-pass before the springs, a
/// two-pole high-pass), the springs' step (16 kHz) leaves nothing folded in
#[test]
fn the_tank_has_the_springs_band() {
    let n = 48_000 * 2;
    let src = Source::Noise(0.3);
    SOURCE.with(|s| s.set(src));
    let noise: Vec<f32> = (0..n as u64).map(|f| input(f, 0, RATE)).collect();
    let w = wet(&[], src, n + 48_000);
    let tail = &w[0][48_000..];
    let level = |hz: f32| 10.0 * (band_power(tail, hz) / band_power(&noise, hz)).log10();
    let mid = (level(500.0) + level(1000.0) + level(2000.0)) as f64 / 3.0;
    let at = |hz: f32| f64::from(level(hz)) - mid;
    // measured, against the middle (500 Hz to 2 kHz): 60 Hz -10.9, 3 kHz -1.8, 4 kHz -2.4, 5 kHz -6.4, 6 kHz -15.9, 8 kHz -39.0,
    // 12 kHz -36.4
    assert!(at(60.0) < -5.0, "60 Hz {}", at(60.0));
    assert!(at(3000.0) > -4.0 && at(4000.0) > -5.0, "{} {}", at(3000.0), at(4000.0));
    assert!(
        at(6000.0) < -8.0 && at(8000.0) < -25.0 && at(12_000.0) < -25.0,
        "{} {} {}",
        at(6000.0),
        at(8000.0),
        at(12_000.0)
    );
}

/// A tone far over the band does not come back folded in (the springs run at 16 kHz: 12 kHz would fold to 4 kHz).
/// Measured, against 1 kHz: 10 kHz -46.7 dB, 12 kHz -74.9, 14 kHz -74.3
#[test]
fn nothing_folds_into_the_band() {
    let inside = tank_level(&[], 1000.0, 0.0);
    for hz in [10_000.0f32, 12_000.0, 14_000.0] {
        let over = tank_level(&[], hz, 0.0);
        assert!(measure::db(over / inside) < -38.0, "{hz} Hz: {} dB", measure::db(over / inside));
    }
}

/// The springs are panned apart: the two sides' tails are different (spring 1 on the left, spring 2 on the right,
/// spring 3 on both). Measured: the tails' correlation 0.17
#[test]
fn the_springs_are_panned_apart() {
    let click = wet(&[], Source::Click(0.5), 48_000 * 2);
    let (l, r) = (&click[0][48_000..], &click[1][48_000..]);
    let dot: f64 = l.iter().zip(r).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum();
    let corr = dot / (f64::from(rms(l)) * f64::from(rms(r)) * l.len() as f64);
    assert!(corr.abs() < 0.5, "the tails' correlation {corr}");
    // each side has its own first arrival: 31 ms on the left, 37 ms on the right (at 2 kHz)
    let (a, b) = (arrival_ms(&click[0], 2000.0, 10.0, 90.0, RATE), arrival_ms(&click[1], 2000.0, 10.0, 90.0, RATE));
    assert!(b - a > 4.0, "{a} {b}");
}

// ---- the knobs --------------------------------------------------------------------------------------------------

/// DWELL is the drive into the tank: 12 dB for each half of its travel, up to the driver tube's curve. Measured on
/// noise at 0 VU (the wet's rms): -11.8 dB at 0, 0 dB at 5 (the reference), +9.5 dB at 10
#[test]
fn dwell_is_the_drive_into_the_tank() {
    let level = |dwell: f64| {
        let w = wet(&[("dwell", dwell)], Source::Noise(0.154), 48_000 * 2);
        rms(&w[0][48_000..])
    };
    let (low, mid, high) = (level(0.0), level(5.0), level(10.0));
    let (down, up) = (measure::db(low / mid), measure::db(high / mid));
    assert!((-14.5..-10.0).contains(&down), "DWELL 0: {down} dB");
    assert!((7.0..13.0).contains(&up), "DWELL 10: {up} dB");
}

/// The driver tube takes more of the signal into its curve as DWELL goes up: a quiet signal gains the 12 dB that DWELL's
/// second half asks, a loud one (+12 dB over 0 VU) gains less, the tube leaning over. Measured on a 440 Hz sine: +11.6 dB
/// at -30 dB re 0 VU, +0.7 dB at +12
#[test]
fn the_driver_tube_leans_over_with_dwell() {
    let gain = |db_in: f32| {
        let lo = tank_level(&[("dwell", 5.0)], 440.0, db_in);
        let hi = tank_level(&[("dwell", 10.0)], 440.0, db_in);
        measure::db(hi / lo)
    };
    let (quiet, loud) = (gain(-30.0), gain(12.0));
    assert!((11.0..13.0).contains(&quiet) && loud < quiet - 2.0, "quiet {quiet} dB, loud {loud} dB");
}

/// TONE tilts the wet about 1.4 kHz: the highs go from 10 dB down to 10 dB up, the lows stay. Measured on noise
/// (3 kHz band against 300 Hz): -7.3 dB at 0, -1.2 at 5, +8.5 at 10
#[test]
fn tone_tilts_the_wet() {
    let n = 48_000 * 2;
    let ratio = |tone: f64| {
        let w = wet(&[("tone", tone)], Source::Noise(0.154), n + 48_000);
        let tail = &w[0][48_000..];
        10.0 * (band_power(tail, 3000.0) / band_power(tail, 300.0)).log10()
    };
    let (dark, mid, bright) = (ratio(0.0), ratio(5.0), ratio(10.0));
    assert!(bright - dark > 15.0 && dark < mid && mid < bright, "{dark} {mid} {bright}");
}

/// MIX is an equal-power crossfade: 0 is the dry alone (and a wire: flat, a tube's color far under a percent), 100 is the
/// wet alone (nothing of the dry)
#[test]
fn mix_goes_from_dry_to_wet() {
    let dry = [("mix", 0.0)];
    for hz in [100.0, 1000.0, 10_000.0] {
        assert!(
            measure::gain_db(&DESCRIPTOR, &dry, hz).abs() < 0.5,
            "{hz} Hz: {}",
            measure::gain_db(&DESCRIPTOR, &dry, hz)
        );
    }
    // no tail at all at 0
    let click = play(2, &dry, Source::Click(0.5), 48_000);
    let quiet = rms(&click[0][12_000..]);
    assert!(quiet < 2e-4, "{quiet}");
    // at 100 nothing of the dry: a click comes back 30 ms late
    let wet_only = play(2, &[("mix", 100.0)], Source::Click(0.5), 48_000);
    let early = wet_only[0][..960].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(early < 0.01, "{early}");
}

/// The input stage is a triode clipping 16 dB over 0 VU: at 0 VU its second harmonic leads, well under a percent.
/// Measured, 1 kHz: second 0.84 %, third 0.16 % (at +12 dB 3.0 % and 2.4 %); the noise floor, hiss and hum, -81.5 dBFS
#[test]
fn the_dry_is_a_tube_stage_and_a_floor() {
    let out = play(2, &[("mix", 0.0)], Source::Sine(1000.0, NOMINAL), 96_000);
    let (h2, h3) = measure::harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 > h3 && (0.001..0.01).contains(&h2), "{h2} {h3}");
    let floor = measure::noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-86.0..-78.0).contains(&floor), "{floor} dBFS");
}

/// The tank's boing: the harder the tank is hit, the stiffer the springs, and the later the low frequencies come back.
/// Measured, a 40 ms pluck of 300 Hz, the centre of mass of what comes back at 300 Hz (left): 0.02 peak 67.2 ms,
/// 0.25 peak 68.1 ms, 1.0 peak 70.8 ms (the right side 69.9, 70.6, 72.4)
#[test]
fn the_tank_boings_when_hit_hard() {
    let at = |peak: f32| {
        let r = wet(&[], Source::Pluck(peak), 48_000);
        centroid_ms(&r[0], 300.0, 20.0, 130.0)
    };
    let (soft, mid, hard) = (at(0.02), at(0.25), at(1.0));
    assert!(hard - soft > 2.5, "hit 34 dB harder: {} ms later", hard - soft);
    assert!(mid - soft < 1.5 && at(0.05) - soft < 0.4, "soft playing does not feel it: {} ms", mid - soft);
}

/// The leak: the coil's field reaches the pickup at once, 38 dB down and dark, the thud before the chirp (the first 20 ms
/// against what follows it). Measured: the thud's peak 31.2 dB under the chirp's
#[test]
fn the_coil_leaks_a_thud() {
    let click = wet(&[], Source::Click(0.5), 48_000);
    let thud = click[0][..960].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let chirp = click[0][960..4800].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let down = measure::db(thud / chirp);
    assert!((-40.0..-12.0).contains(&down), "the thud is {down} dB from the chirp");
}

// ---- the faults -------------------------------------------------------------------------------------------------

/// No click on a knob move: the knobs glide (25 ms; the damper's gain 80 ms), so the step at the move is no bigger
/// than the signal's own. Measured: the largest sample-to-sample change in the 50 ms after the move against the 500 ms
/// before it, under a 440 Hz sine at half MIX: 1.19 times for DWELL (the wet is louder after it), 1.00 for TONE, 1.00 for MIX,
/// 0.99 for the damper
#[test]
fn no_click_on_a_knob_move() {
    let moves: [(&str, f32); 4] = [("dwell", 10.0), ("tone", 0.0), ("mix", 100.0), ("damp", 1.0)];
    for (key, to) in moves {
        let events = [measure::change(&DESCRIPTOR, key, to, 96_000)];
        let from = if key == "mix" { 0.0 } else { 5.0 };
        let out = play_at(
            RATE,
            2,
            &[("mix", 50.0), (key, f64::from(if key == "damp" { 0.0 } else { from }))],
            Source::Sine(440.0, NOMINAL),
            144_000,
            &events,
        );
        let step = |a: usize, b: usize| out[0][a..b].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let (before, around) = (step(72_000, 96_000), step(96_000, 98_400));
        assert!(around < 1.6 * before + 1e-4, "{key}: a step of {around} against {before}");
    }
}

/// Not-a-number and infinite samples at the input are kept out: the tank is quiet again after them, nothing in its
/// loops
#[test]
fn bad_samples_are_kept_out() {
    let out = play(2, &[("mix", 100.0)], Source::Poison, 96_000);
    assert!(measure::sane(&out));
    let tail = rms(&out[0][48_000..]);
    let floor = measure::db(tail);
    assert!(floor < -70.0, "after the poison: {floor} dBFS");
}

/// A long silence after a loud hit ends in the floor and nothing else (no denormals left spinning, nothing stuck in
/// the loops): the last second is the hiss and the hum
#[test]
fn the_tank_empties() {
    let out = play(2, &[("mix", 100.0), ("dwell", 10.0)], Source::Burst(1.0, 4800), 48_000 * 30);
    let tail = measure::db(rms(&out[0][48_000 * 29..]));
    let floor = measure::noise_dbfs(&DESCRIPTOR, &[("mix", 100.0), ("dwell", 10.0)]);
    assert!((tail - floor).abs() < 1.0, "{tail} against the floor {floor}");
}

/// Everything at its extreme, a loud signal, on one channel and on two
#[test]
fn it_holds_at_the_extremes() {
    let all = [("dwell", 10.0), ("tone", 10.0), ("mix", 100.0), ("damp", 0.0)];
    let none = [("dwell", 0.0), ("tone", 0.0), ("mix", 0.0), ("damp", 1.0)];
    for channels in [1, 2] {
        for p in [&all, &none] {
            for source in [Source::Sine(300.0, NOMINAL * 10.0), Source::Noise(1.0), Source::Click(16.0)] {
                let out = play(channels, p, source, 96_000);
                assert!(measure::sane(&out), "{channels} channels, {p:?}, {source:?}");
            }
        }
    }
}

/// The unit's delay is the dry's (the input stage's): measured by the phase between 300 Hz and 600 Hz at MIX 0
#[test]
#[allow(clippy::print_stdout)]
fn the_latency_is_the_drys() {
    let run = |hz: f32| play(2, &[("mix", 0.0)], Source::Sine(hz, NOMINAL * 0.1), 48_000);
    let (a, b) = (run(300.0), run(600.0));
    let mut dp = phase(&b[0], 600.0, 24_000) - phase(&a[0], 300.0, 24_000);
    while dp > std::f64::consts::PI {
        dp -= std::f64::consts::TAU;
    }
    while dp < -std::f64::consts::PI {
        dp += std::f64::consts::TAU;
    }
    let delay = -dp / (std::f64::consts::TAU * 300.0) * f64::from(RATE);
    println!("measured {delay} samples, reported {}", lm_plugins_effects::spring_reverb::LATENCY);
    assert!((delay - f64::from(lm_plugins_effects::spring_reverb::LATENCY)).abs() < 1.0, "{delay}");
}
