//! Peak limiter: the contract, and what the unit does (a look-ahead brickwall limiter, true-peak aware, with a
//! release that can follow the programme and three characters: docs/rack-sound.md)

#![allow(clippy::print_stdout, clippy::type_complexity, clippy::manual_memcpy, clippy::manual_is_multiple_of)]

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::peak_limiter::DESCRIPTOR, "peaklimiter");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::peak_limiter::{DESCRIPTOR, latency_of, look_ahead};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, harmonics, residue_dbfs, rms, sane, tone};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

/// dBFS to linear
fn lin(level: f32) -> f32 {
    10f32.powf(level / 20.0)
}

/// A sine of `hz` and `peak`
fn sine(hz: f32, peak: f32, frame: u64) -> f32 {
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

/// A deterministic noise in -1 ..= 1 for a counter
fn noise(n: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(0x1234_5678_9abc_def1);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    ((x >> 40) as f32 / (1u64 << 23) as f32) - 1.0
}

fn bench(channels: u16, character: &str, params: &[(&str, f64)], f: impl Fn(u64, usize) -> f32 + 'static) -> Bench {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("character", Value::text(character));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, usize::from(channels), 0, source)
}

fn run_with(
    channels: u16,
    character: &str,
    params: &[(&str, f64)],
    frames: usize,
    events: &[Timed],
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    bench(channels, character, params, f).render(frames, 256, events, false)
}

fn run(
    channels: u16,
    character: &str,
    params: &[(&str, f64)],
    frames: usize,
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    run_with(channels, character, params, frames, &[], f)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// A fast Fourier transform in place (a power of two long)
fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * std::f64::consts::PI / len as f64 * if inverse { 1.0 } else { -1.0 };
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (a, b) = (i + k, i + k + len / 2);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

/// The true peak of `x[from..to]` at 4 times the rate, the ideal way (the spectrum of each block of 4096 frames
/// padded to 4 times the length and brought back: the exact band-limited interpolation, with no filter of ours in
/// it; the 256 frames at each end of a block, where the block's periodic edge shows, are left to its neighbour)
fn true_peak_4x(x: &[f32], from: usize, to: usize) -> f32 {
    const N: usize = 4096;
    const EDGE: usize = 256;
    let mut best = 0.0f64;
    let mut at = from.saturating_sub(EDGE);
    while at + N <= x.len() && at < to {
        let mut re: Vec<f64> = x[at..at + N].iter().map(|v| f64::from(*v)).collect();
        let mut im = vec![0.0; N];
        fft(&mut re, &mut im, false);
        let m = 4 * N;
        let (mut r4, mut i4) = (vec![0.0; m], vec![0.0; m]);
        for k in 0..N / 2 {
            r4[k] = re[k];
            i4[k] = im[k];
        }
        for k in 1..N / 2 {
            r4[m - k] = re[N - k];
            i4[m - k] = im[N - k];
        }
        // (the Nyquist bin goes half to each side)
        r4[N / 2] = re[N / 2] / 2.0;
        r4[m - N / 2] = re[N / 2] / 2.0;
        fft(&mut r4, &mut i4, true);
        for (i, v) in r4.iter().enumerate().take(m - 4 * EDGE).skip(4 * EDGE) {
            let frame = at + i / 4;
            if frame >= from && frame < to {
                best = best.max((v / N as f64).abs());
            }
        }
        at += N - 2 * EDGE;
    }
    best as f32
}

/// Noise band-limited to `cut` (cycles per sample, 0.5 is Nyquist), as the sound of a converter is: a long Blackman
/// low-pass over white noise, scaled to peak a little over 3
fn band_limited_noise(len: usize, seed: u64, cut: f64) -> Vec<f32> {
    let half = 200i64;
    let pi = std::f64::consts::PI;
    let h: Vec<f64> = (-half..=half)
        .map(|k| {
            let t = k as f64;
            let sinc = if k == 0 { 2.0 * cut } else { (2.0 * pi * cut * t).sin() / (pi * t) };
            let w =
                0.42 + 0.5 * (pi * t / (half as f64 + 1.0)).cos() + 0.08 * (2.0 * pi * t / (half as f64 + 1.0)).cos();
            sinc * w
        })
        .collect();
    let raw: Vec<f32> = (0..len as u64 + 2 * half as u64).map(|n| noise(n + seed)).collect();
    (0..len).map(|n| h.iter().enumerate().map(|(i, c)| c * f64::from(raw[n + i])).sum::<f64>() as f32 * 2.2).collect()
}

fn ceiling_of(params: &[(&str, f64)]) -> f32 {
    lin(params.iter().find(|(k, _)| *k == "ceiling").map_or(-1.0, |(_, v)| *v as f32))
}

/// The inputs the wall is tried with: each is (a name, the sample of the frame and channel)
fn inputs() -> Vec<(&'static str, fn(u64, usize) -> f32)> {
    vec![
        ("noise", |n, ch| 1.6 * noise(n * 2 + ch as u64)),
        ("tone at fs/4.35", |n, _| sine(11_025.0, 1.5, n)),
        ("tone at 40 Hz", |n, _| sine(40.0, 3.0, n)),
        ("square", |n, ch| if (n / (60 + ch as u64 * 7)) % 2 == 0 { 2.0 } else { -2.0 }),
        ("clicks", |n, _| if n % 5003 == 1234 { 6.0 } else { 0.01 * noise(n) }),
        ("steps", |n, _| if (n / 20_000) % 2 == 0 { 0.02 } else { 1.9 }),
        ("sweep", |n, _| sine(20.0 + (n as f32 * 0.4) % 20_000.0, 1.3, n)),
        ("dc and hf", |n, _| 0.8 + sine(23_000.0, 1.2, n)),
    ]
}

/// The wall: the output's sample peak never passes the ceiling, for any input and any setting, in every
/// character, on one channel and on two
#[test]
fn the_output_never_passes_the_ceiling() {
    let settings: [&[(&str, f64)]; 6] = [
        &[],
        &[("drive", 24.0), ("ceiling", -1.0), ("release", 20.0), ("auto", 0.0)],
        &[("drive", 24.0), ("ceiling", -20.0), ("release", 2000.0), ("auto", 0.0), ("link", 0.0)],
        &[("drive", 12.0), ("ceiling", 0.0), ("release", 50.0), ("auto", 1.0), ("link", 50.0)],
        &[("drive", 24.0), ("ceiling", -6.0), ("auto", 1.0), ("link", 0.0)],
        &[("drive", 0.0), ("ceiling", -12.0), ("release", 300.0), ("auto", 0.0), ("link", 100.0)],
    ];
    for character in ["clean", "fet", "diode"] {
        for (name, f) in inputs() {
            for params in settings {
                for channels in [1u16, 2] {
                    let out = run(channels, character, params, 60_000, f);
                    assert!(sane(&out));
                    let top = out.iter().map(|c| peak(c)).fold(0.0, f32::max);
                    let wall = ceiling_of(params);
                    assert!(top <= wall, "{character}, {name}, {params:?}, {channels} ch: peak {top} over {wall}");
                }
            }
        }
    }
}

/// The wall holds while the ceiling and the drive are moved under the signal
#[test]
fn the_wall_holds_while_the_ceiling_moves() {
    let events = |_: ()| {
        let at = |frame, key: &str, value: f32| {
            let index = DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap() as u32;
            Timed::new(frame, lm_render::EventKind::Param { index, value })
        };
        vec![
            at(20_000, "ceiling", -12.0),
            at(40_000, "ceiling", -0.5),
            at(50_000, "drive", 0.0),
            at(70_000, "ceiling", -20.0),
        ]
    };
    let out = run_with(
        2,
        "fet",
        &[("drive", 24.0), ("ceiling", -3.0), ("auto", 0.0), ("release", 50.0)],
        90_000,
        &events(()),
        |n, ch| 1.5 * noise(n * 2 + ch as u64),
    );
    // the ceiling in force at each frame
    let wall = |n: usize| match n {
        0..20_000 => lin(-3.0),
        // (a glide of 10 ms: the ceiling's own value there is not asked: a frame after the glide)
        _ => 1.0,
    };
    assert!(sane(&out));
    for (n, v) in out[0].iter().enumerate() {
        if n < 20_000 {
            assert!(v.abs() <= wall(n), "frame {n}: {v}");
        }
    }
    let after = |from: usize, to: usize| peak(&out[0][from..to]);
    assert!(after(28_000, 40_000) <= lin(-12.0), "after the fall to -12: {}", after(28_000, 40_000));
    assert!(after(48_000, 50_000) <= lin(-0.5), "after the rise: {}", after(44_000, 50_000));
    assert!(after(78_000, 90_000) <= lin(-20.0), "after the fall to -20: {}", after(78_000, 90_000));
    // and the peaks come back up to the new ceiling (the sample peaks of noise sit a little under the true peak): the
    // unit is not stuck down
    assert!(after(44_000, 50_000) > lin(-0.5) * 0.8, "{}", after(44_000, 50_000));
}

/// True peak: between two samples the wave can go over the ceiling; read at 4 times the rate, the output stays
/// within 0.1 dB of it, and a steady overdriven tone sits on it (the unit does not over-limit). The reference is
/// the ideal interpolation (by the spectrum), not a filter
#[test]
fn the_true_peak_stays_within_a_tenth_of_a_db() {
    for (hz, drive) in
        [(11_025.0f32, 12.0f64), (12_000.0, 12.0), (15_000.0, 18.0), (9_000.0, 12.0), (1_000.0, 12.0), (3_137.0, 24.0)]
    {
        for ceiling in [-1.0f64, -6.0] {
            let p = [("drive", drive), ("ceiling", ceiling), ("auto", 0.0)];
            let out = run(2, "clean", &p, 96_000, move |n, _| sine(hz, 0.25, n));
            let wall = lin(ceiling as f32);
            let tp = true_peak_4x(&out[0], 48_000, 90_000);
            let over = db(tp / wall);
            println!("{hz} Hz, drive {drive}, ceiling {ceiling}: true peak {over:+.3} dB");
            assert!(over < 0.1, "{hz} Hz, drive {drive}, ceiling {ceiling}: true peak {over:+.3} dB over the ceiling");
            assert!(over > -0.4, "{hz} Hz, drive {drive}: over-limited, true peak {over:+.3} dB");
        }
    }
    // noise band-limited to 20 kHz (the sound out of a converter), and a loud mix of tones near the top of the band
    // (the worst inter-sample peaks)
    let p = [("drive", 12.0), ("ceiling", -1.0), ("release", 100.0), ("auto", 0.0)];
    let wall = lin(-1.0);
    let noise = std::sync::Arc::new(band_limited_noise(96_000, 5, 0.42));
    let source = noise.clone();
    let out = run(2, "clean", &p, 96_000, move |n, _| source[n as usize % 96_000]);
    let over = db(true_peak_4x(&out[0], 8_000, 90_000) / wall);
    println!("band-limited noise: true peak {over:+.3} dB over the ceiling");
    assert!(over < 0.1 && over > -0.3, "noise: {over:+.3} dB");
    let out = run(2, "clean", &p, 96_000, |n, _| {
        0.1 * (sine(17_000.0, 1.0, n) + sine(18_300.0, 1.0, n) + sine(19_100.0, 1.0, n))
    });
    let over = db(true_peak_4x(&out[0], 8_000, 90_000) / wall);
    println!("tones near the top of the band: true peak {over:+.3} dB over the ceiling");
    assert!(over < 0.1 && over > -0.3, "tones near the top of the band: {over:+.3} dB");
}

/// Under the ceiling the unit is a wire: a steady tone comes out as it went in, to the floor of the box (clean)
#[test]
fn under_the_ceiling_the_clean_unit_is_a_wire() {
    for (hz, level) in [(100.0f32, -6.0f32), (1000.0, -3.0), (1000.0, -18.0), (8000.0, -4.0)] {
        let out = run(2, "clean", &[], 96_000, move |n, _| sine(hz, lin(level), n));
        let gain = db(tone(&out[0], hz, 48_000) / lin(level));
        assert!(gain.abs() < 0.02, "{hz} Hz at {level} dBFS: {gain} dB");
        let rest = residue_dbfs(&out[0], hz, 48_000);
        assert!(rest < -100.0, "{hz} Hz at {level} dBFS: residue {rest} dBFS");
    }
    let out = run(2, "clean", &[], 96_000, |n, _| sine(1000.0, NOMINAL, n));
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 1e-4 && h3 < 1e-4, "{h2} {h3}");
}

/// The floor of the box: a hiss at -106 dBFS
#[test]
fn the_floor_is_a_hiss() {
    let out = run(2, "clean", &[], 96_000, |_, _| 0.0);
    let floor = db(rms(&out[0], 48_000));
    assert!((-108.0..-104.0).contains(&floor), "{floor} dBFS");
    // DRIVE raises the input amplifier's noise with it
    let out = run(2, "clean", &[("drive", 24.0)], 96_000, |_, _| 0.0);
    let floor = db(rms(&out[0], 48_000));
    assert!((-84.0..-80.0).contains(&floor), "{floor} dBFS");
}

/// A low tone is not turned into distortion by a fast release: 40 Hz, 6 dB of limiting, the quickest release
#[test]
fn a_low_tone_is_not_modulated_by_a_fast_release() {
    for (hz, release) in [(40.0f32, 20.0f64), (60.0, 20.0), (40.0, 50.0), (30.0, 20.0)] {
        let p = [("ceiling", -1.0), ("release", release), ("auto", 0.0)];
        // a tone 6 dB over the ceiling: peak 2 x the ceiling
        let amp = 2.0 * lin(-1.0);
        let out = run(2, "clean", &p, 192_000, move |n, _| sine(hz, amp, n));
        let from = 96_000;
        let fundamental = tone(&out[0], hz, from);
        let reduction = db(fundamental / amp);
        let (h2, h3) = harmonics(&out[0], hz, from);
        let rest = residue_dbfs(&out[0], hz, from);
        let thd = 10f32.powf(rest / 20.0) / fundamental;
        println!(
            "{hz} Hz, release {release} ms: reduction {reduction:.2} dB, h2 {h2:.5} h3 {h3:.5}, THD+N {:.4} %",
            thd * 100.0
        );
        assert!((-6.2..-5.8).contains(&reduction), "{hz} Hz: {reduction} dB of limiting");
        let limit = if hz >= 40.0 { 0.001 } else { 0.01 };
        assert!(thd < limit, "{hz} Hz, release {release}: THD+N {:.4} %", thd * 100.0);
    }
}

/// The look-ahead is the latency, to the sample: a click comes out exactly that late, in every character
#[test]
fn the_look_ahead_is_the_reported_latency() {
    assert_eq!(look_ahead(48_000.0), 72);
    for key in ["clean", "fet", "diode"] {
        let mut b = bench(2, key, &[("ceiling", 0.0)], |n, _| if n == 1000 { 0.5 } else { 0.0 });
        let latency = b.processor_mut().latency();
        assert_eq!(latency, latency_of(48_000.0), "{key}");
        assert_eq!(latency, 72 + 24);
        let out = b.render(4000, 256, &[], false);
        let first = out[0].iter().position(|v| v.abs() > 0.02).unwrap();
        let top = out[0].iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m });
        println!("{key}: reported {latency}, first above 0.02 at {first}, peak at {}", top.0);
        if key == "clean" {
            // a pure delay: the click is the same click, latency samples later
            assert_eq!(top.0, 1000 + latency as usize);
            assert!((out[0][top.0] - 0.5).abs() < 1e-3);
        } else {
            // (the stage's filter spreads the click symmetrically: its peak is at the centre)
            assert!((top.0 as i64 - (1000 + latency) as i64).abs() <= 1, "{key}: peak at {}", top.0);
        }
    }
    // the look-ahead in time, at other rates: 1.5 ms
    for rate in [44_100.0f32, 96_000.0, 192_000.0] {
        let ms = look_ahead(rate) as f32 / rate * 1000.0;
        assert!((ms - 1.5).abs() < 0.02, "{rate} Hz: {ms} ms");
    }
    assert!(look_ahead(8_000.0) >= 32);
}

/// What the look-ahead is for: a click far over the ceiling is brought under it before it arrives, with no step
/// (the gain is ramped over the look-ahead): the first loud sample is already limited, and the sound just before
/// it is touched by a smooth dip and not cut
#[test]
fn the_gain_comes_down_before_the_peak() {
    let out = run(2, "clean", &[("ceiling", -6.0), ("auto", 0.0), ("release", 100.0)], 6000, |n, _| {
        if (3000..3010).contains(&n) { 4.0 } else { 0.1 * sine(1000.0, 1.0, n) }
    });
    let wall = lin(-6.0);
    let at = 3000 + 96;
    let top = peak(&out[0][at..at + 10]);
    // (a click ten samples wide has a ringing between its samples that goes over: the true peak is on the ceiling,
    // the samples a little under it)
    assert!(top <= wall && top > wall * 0.8, "{top} against {wall}");
    // the step of the gain: sample to sample, the gain on a 1 kHz bed (where it is loud enough to read) changes by
    // a smooth step
    let bed = |n: usize| 0.1 * sine(1000.0, 1.0, n as u64);
    let mut worst = 0.0f32;
    let mut last: Option<f32> = None;
    for n in 2900..2995 {
        if bed(n).abs() > 0.03 {
            let g = out[0][n + 96] / bed(n);
            if let Some(l) = last {
                worst = worst.max(db((g / l).abs()).abs());
            }
            last = Some(g);
        } else {
            last = None;
        }
    }
    println!("largest step of the gain on the bed before the click: {worst:.2} dB");
    // (18 dB of reduction spread over the 41 samples of the box: 0.44 dB a sample)
    assert!(worst < 0.6, "{worst}");
    // and the gain began to fall a look-ahead earlier: at 1 kHz bed samples 60 samples before the click already lower
    let g_before = out[0][3000 - 40 + 96] / bed(3000 - 40);
    assert!(g_before.abs() < 0.97 && g_before.abs() > 0.2, "{g_before}");
}

/// The release, manual: the time the gain takes to come back (63 % of the way, in dB) follows RELEASE
#[test]
fn the_release_follows_its_knob() {
    let time = |release: f64| {
        // a loud burst, then a quiet bed: the bed's level over the ceiling-free gain shows the release
        let out = run(2, "clean", &[("ceiling", -6.0), ("release", release), ("auto", 0.0)], 120_000, |n, _| {
            if n < 24_000 { sine(1000.0, 1.0, n) } else { sine(1000.0, 0.05, n) }
        });
        let bed = 0.05f32;
        let mut gains = Vec::new();
        for n in (24_000 + 200..120_000 - 100).step_by(48) {
            let w = &out[0][n..n + 48];
            gains.push((n, db(peak(w) / bed)));
        }
        let start = gains[0].1;
        let target = 0.0;
        let aim = start + (target - start) * 0.632;
        let at = gains.iter().find(|g| g.1 >= aim).map_or(f32::MAX, |g| (g.0 - 24_000) as f32 / 48.0);
        (start, target, at)
    };
    for release in [50.0f64, 200.0, 800.0] {
        let (start, target, at) = time(release);
        println!("release {release} ms: from {start:.2} dB to {target:.2} dB, 63 % at {at:.0} ms");
        // (the hold of 16 ms comes before it)
        assert!((at - 16.0 - release as f32).abs() < 0.3 * release as f32 + 8.0, "{release}: {at} ms");
    }
}

/// AUTO: two time constants. A single peak is let go in tens of milliseconds; a long stretch of limiting is let go
/// of slowly, in a second or more
#[test]
fn auto_follows_the_programme() {
    // the gain of a quiet bed after a limited stretch of `length` ms, at `after` ms after it
    let recover = |length: f32, after: f32| {
        let n0 = 48_000;
        let end = n0 + (length * 48.0) as usize;
        let out = run(2, "clean", &[("ceiling", -6.0), ("auto", 1.0)], end + 150_000, move |n, _| {
            if (n0 as u64..end as u64).contains(&n) { sine(1000.0, 1.0, n) } else { sine(1000.0, 0.05, n) }
        });
        let from = end + (after * 48.0) as usize;
        db(peak(&out[0][from..from + 480]) / 0.05)
    };
    let one_peak = (recover(8.0, 60.0), recover(8.0, 200.0));
    let long = (recover(3000.0, 60.0), recover(3000.0, 200.0), recover(3000.0, 1000.0), recover(3000.0, 2500.0));
    println!("a short burst: {:.2} dB at 60 ms, {:.2} dB at 200 ms", one_peak.0, one_peak.1);
    println!(
        "3 s of limiting: {:.2}, {:.2}, {:.2}, {:.2} dB at 60, 200, 1000, 2500 ms",
        long.0, long.1, long.2, long.3
    );
    assert!(one_peak.0 > -2.5 && one_peak.1 > -0.4, "{one_peak:?}");
    assert!(long.0 < -2.3 && long.1 < -2.0, "after long limiting the gain stays down: {long:?}");
    assert!(long.2 > long.1 && long.3 > -0.6, "and comes back slowly: {long:?}");
}

/// LINK: at 100 % both sides take the same reduction; at 0 % a loud side does not pull the quiet one down
#[test]
fn link_ties_the_two_sides() {
    let both = |link: f64| {
        let out = run(
            2,
            "clean",
            &[("ceiling", -6.0), ("link", link), ("auto", 0.0), ("release", 100.0)],
            96_000,
            |n, ch| {
                if ch == 0 { sine(1000.0, 1.0, n) } else { sine(1000.0, 0.1, n) }
            },
        );
        (db(tone(&out[0], 1000.0, 48_000) / 1.0), db(tone(&out[1], 1000.0, 48_000) / 0.1))
    };
    let (l, r) = both(100.0);
    assert!((l - r).abs() < 0.05 && l < -5.5, "linked: {l} {r}");
    let (l, r) = both(0.0);
    assert!(l < -5.5 && r.abs() < 0.05, "unlinked: {l} {r}");
    let (l, r) = both(50.0);
    assert!(l < -5.5 && (-3.5..-2.5).contains(&r), "half linked: {l} {r}");
}

/// The characters: CLEAN adds nothing; FET colours with the even harmonics (the second first) growing with level;
/// DIODE shaves the peaks with the odd ones; both are silent while far under the wall
#[test]
fn the_characters_colour_before_the_wall() {
    let thd = |character: &str, level: f32, params: &[(&str, f64)]| {
        let out = run(2, character, params, 96_000, move |n, _| sine(1000.0, lin(level), n));
        let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
        (h2, h3, db(tone(&out[0], 1000.0, 48_000) / lin(level)))
    };
    let p = [("ceiling", 0.0)];
    let clean = thd("clean", -3.0, &p);
    assert!(clean.0 < 1e-4 && clean.1 < 1e-4, "{clean:?}");
    let low = thd("fet", -30.0, &p);
    let mid = thd("fet", -12.0, &p);
    let high = thd("fet", -3.0, &p);
    println!("fet h2/h3/gain: -30 {low:?}, -12 {mid:?}, -3 {high:?}");
    assert!(low.0 < 0.001 && mid.0 > low.0 * 5.0 && high.0 > mid.0 * 2.0, "{low:?} {mid:?} {high:?}");
    assert!(mid.0 > 2.0 * mid.1 && high.0 > 2.0 * high.1, "the second leads: {mid:?} {high:?}");
    assert!(high.0 > 0.01 && high.0 < 0.15, "{high:?}");
    // DIODE: nothing under its knee, the odd harmonics over it, and the peak comes down before the limiter
    let low = thd("diode", -6.0, &p);
    assert!(low.0 < 1e-3 && low.1 < 1e-3, "diode under the knee: {low:?}");
    let over = thd("diode", 3.0, &[("ceiling", 0.0), ("auto", 0.0), ("release", 2000.0)]);
    println!("diode +3 dBFS into a 0 dB ceiling: {over:?}");
    assert!(over.1 > 0.003 && over.1 > 1.5 * over.0, "{over:?}");
    // the wall's own gain reduction is smaller with the diodes (they took the peak first)
    let reduction = |character: &str| {
        let out = run(2, character, &[("ceiling", 0.0), ("auto", 0.0), ("release", 2000.0)], 96_000, |n, _| {
            sine(1000.0, 1.6, n)
        });
        db(tone(&out[0], 1000.0, 48_000))
    };
    let (c, d) = (reduction("clean"), reduction("diode"));
    println!("a 1.6 peak into a 0 dB ceiling: fundamental clean {c:.2} dBFS, diode {d:.2} dBFS");
    assert!(d > c, "{c} {d}");
}

/// The stage's filters are flat to the top of the band and do not alias
#[test]
fn the_stage_is_flat_and_alias_free() {
    for hz in [100.0f32, 5000.0, 12_000.0, 16_000.0, 20_000.0] {
        let out = run(2, "fet", &[("ceiling", 0.0)], 96_000, move |n, _| sine(hz, lin(-24.0), n));
        let gain = db(tone(&out[0], hz, 48_000) / lin(-24.0));
        println!("the stage at {hz} Hz: {gain:+.3} dB");
        assert!(gain.abs() < 0.3, "{hz} Hz: {gain} dB");
    }
    // a tone at 15 kHz through the diodes: its third harmonic (45 kHz) folds to 3 kHz at 48 kHz without oversampling;
    // with it, almost nothing is there
    let out =
        run(2, "diode", &[("ceiling", 0.0), ("auto", 0.0), ("release", 2000.0)], 96_000, |n, _| sine(15_000.0, 1.5, n));
    let fundamental = tone(&out[0], 15_000.0, 48_000);
    let alias = tone(&out[0], 3_000.0, 48_000);
    println!("15 kHz through the diodes: the alias at 3 kHz is {:.1} dB under the tone", db(fundamental / alias));
    assert!(db(fundamental / alias) > 40.0, "{}", db(fundamental / alias));
}

/// The live frame, read the way the window reads it: for each block of 256 frames, the four numbers (the reduction
/// of each side in dB, the output's peak of each side)
fn frames_of(params: &[(&str, f64)], left: &[f32], right: &[f32]) -> Vec<[f32; 4]> {
    use lm_render::{BlockShape, Buffers, HostOutbox, ProcessContext, Rng, TransportInfo, display_channel};
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let mut processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let (mut writer, mut reader) = display_channel(16);
    let (mut rng, mut host) = (Rng::new(1), HostOutbox::default());
    let shape = BlockShape { inputs: 2, outputs: 2, sidechain: 0, in_place: true };
    let mut out = Vec::new();
    for (b, (l, r)) in left.chunks(256).zip(right.chunks(256)).enumerate() {
        let n = l.len();
        let mut data = vec![0.0f32; 512];
        data[..n].copy_from_slice(l);
        data[256..256 + n].copy_from_slice(r);
        let transport = TransportInfo {
            sample_rate: RATE,
            playing: true,
            recording: false,
            position: (b * 256) as i64,
            tick: 0,
            ppq: 960,
            bpm: 120.0,
            time_signature: Default::default(),
            frame: (b * 256) as u64,
        };
        let buffers = Buffers::from_block(&mut data, 256, n, shape);
        let mut cx = ProcessContext {
            frames: n,
            buffers,
            events: &[],
            transport: &transport,
            rng: &mut rng,
            host: &mut host,
            display: Some(&mut writer),
            upcoming: None,
            origins: &[],
        };
        processor.process(&mut cx);
        let f = reader.read();
        let v = |i: usize| f32::from_le_bytes(f[4 * i..4 * i + 4].try_into().unwrap());
        out.push([v(0), v(1), v(2), v(3)]);
    }
    out
}

/// The meters: the live frame holds the gain reduction in dB and the output's peak, per side; and the reduction
/// comes back to nothing when the signal is under the ceiling
#[test]
fn the_live_frame_reads_the_meters() {
    let n = 96_000usize;
    let left: Vec<f32> =
        (0..n as u64).map(|i| if i < 48_000 { sine(1000.0, 1.0, i) } else { sine(1000.0, 0.01, i) }).collect();
    let right: Vec<f32> = (0..n as u64).map(|i| sine(1000.0, 0.1, i)).collect();
    let p = [("ceiling", -6.0), ("auto", 0.0), ("release", 100.0), ("link", 0.0)];
    let frames = frames_of(&p, &left, &right);
    let at = |ms: f32| frames[(ms * 48.0 / 256.0) as usize];
    let loud = at(800.0);
    println!("frame in the loud part: {loud:?}; after: {:?}", at(1900.0));
    assert!((loud[0] - 6.0).abs() < 0.6, "left reduction {} dB", loud[0]);
    assert!(loud[1] < 0.1, "right reduction {} dB", loud[1]);
    assert!((db(loud[2]) + 6.0).abs() < 0.3, "left peak {} dBFS", db(loud[2]));
    assert!((db(loud[3]) + 20.0).abs() < 0.3, "right peak {} dBFS", db(loud[3]));
    let after = at(1900.0);
    assert!(after[0] < 0.1 && db(after[2]) < -35.0, "{after:?}");
}

/// Moving a knob under a steady limited tone makes no click: DRIVE, CEILING, RELEASE, AUTO, LINK
#[test]
fn a_moved_knob_makes_no_click() {
    let ev = |key: &str, value: f32| {
        let index = DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap() as u32;
        Timed::new(60_000, lm_render::EventKind::Param { index, value })
    };
    let base = [("drive", 6.0), ("ceiling", -3.0), ("release", 200.0), ("auto", 0.0), ("link", 100.0)];
    let still = run(2, "clean", &base, 90_000, |n, _| sine(440.0, 0.5, n));
    let rough = |x: &[f32]| x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0f32, f32::max);
    let reference = rough(&still[0][40_000..80_000]);
    for (key, value) in [
        ("drive", 12.0),
        ("drive", 0.0),
        ("ceiling", -9.0),
        ("ceiling", 0.0),
        ("release", 20.0),
        ("auto", 1.0),
        ("link", 0.0),
    ] {
        let out = run_with(2, "clean", &base, 90_000, &[ev(key, value)], |n, _| sine(440.0, 0.5, n));
        let r = rough(&out[0][59_000..70_000]);
        println!("{key} -> {value}: roughness {r:.5} (steady {reference:.5})");
        assert!(r < reference * 1.5 + 1e-4, "{key} -> {value}: {r} against {reference}");
    }
}

/// At the extremes nothing breaks, on one channel or two, and what is not a number is kept out
#[test]
fn it_holds_at_the_extremes() {
    let all = [("drive", 24.0), ("ceiling", -20.0), ("release", 20.0), ("auto", 1.0), ("link", 0.0)];
    for character in ["clean", "fet", "diode"] {
        for channels in [1, 2] {
            let out = run(channels, character, &all, 48_000, |n, ch| 8.0 * noise(n + ch as u64 * 77));
            assert!(sane(&out), "{character} {channels}");
            assert!(out.iter().all(|c| peak(c) <= lin(-20.0)));
        }
    }
    let out = run(2, "clean", &[("drive", 24.0)], 48_000, |n, _| match n % 1000 {
        0 => f32::NAN,
        1 => f32::INFINITY,
        2 => f32::NEG_INFINITY,
        _ => sine(500.0, 0.3, n),
    });
    assert!(sane(&out));
    assert!(peak(&out[0]) <= lin(-1.0));
    // silence stays silent (to the floor), and no denormal lingers after a loud burst
    let out = run(2, "clean", &[], 96_000, |n, _| if n < 4800 { sine(100.0, 2.0, n) } else { 0.0 });
    assert!(out[0][90_000..].iter().all(|v| *v == 0.0 || v.abs() > 1e-30), "denormals");
    assert!(db(rms(&out[0], 60_000)) < -100.0);
}
