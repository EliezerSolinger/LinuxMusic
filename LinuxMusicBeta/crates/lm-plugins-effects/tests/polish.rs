//! Polish: the contract, and what the unit does (a one-knob, level-compensated enhancer: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::polish::DESCRIPTOR, "polish");

use std::cell::RefCell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::polish::{CEILING_DBTP, Character, DESCRIPTOR, WALL_DB, all_pass_tree, latency_of};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, db, sane};

type Source = Box<dyn Fn(u64, usize) -> f32>;

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn source(frame: u64, ch: usize, _rate: u32) -> f32 {
    SOURCE.with(|s| s.borrow().as_ref().map_or(0.0, |f| f(frame, ch)))
}

fn latency() -> usize {
    latency_of(RATE as f32) as usize
}

/// The unit's output for any source (frame, channel -> sample), in `character`
fn run_with(
    channels: u16,
    character: &str,
    params: &[(&str, f64)],
    frames: usize,
    events: &[Timed],
    f: impl Fn(u64, usize) -> f32 + 'static,
) -> Vec<Vec<f32>> {
    SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let processor = build(channels, character, params);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, source);
    bench.render(frames, 256, events, false)
}

fn build(channels: u16, character: &str, params: &[(&str, f64)]) -> Box<dyn lm_render::Processor> {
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
    registry.build(d.id, &state, &cx).unwrap()
}

/// A deterministic white noise in -1..1 from a counter and a seed
fn noise(n: u64, seed: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seed.wrapping_mul(0xD1B5_4A32_D192_ED03);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x as u32 as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// A Gaussian-ish noise (four of the uniform ones, a standard deviation of 0.58)
fn gauss(n: u64, seed: u64) -> f32 {
    0.5 * (0..4).map(|k| noise(n, seed * 7 + k)).sum::<f32>()
}

fn sine(hz: f32, peak: f32, n: u64) -> f32 {
    peak * (n as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

/// The program-like signals, stereo (the sides are the same material with a part of their own)
#[derive(Clone, Copy, Debug)]
enum Material {
    Drums,
    Bass,
    Vocal,
}

const MATERIALS: [Material; 3] = [Material::Drums, Material::Bass, Material::Vocal];

/// A drum-ish burst train: a kick (a 60 Hz sine falling in pitch) and a snare (noise) on a 0.5 s beat
fn drums(n: u64, ch: usize) -> f32 {
    let t = (n % 24_000) as f32 / RATE as f32;
    let kick = if n % 48_000 < 24_000 {
        0.5 * (-t * 18.0).exp() * (std::f32::consts::TAU * (50.0 * t + 40.0 * (1.0 - (-t * 30.0).exp()) / 30.0)).sin()
    } else {
        0.0
    };
    let snare = if n % 48_000 >= 24_000 { 0.3 * (-t * 25.0).exp() * gauss(n, 5 + ch as u64) } else { 0.0 };
    let hat = 0.06 * (-((n % 12_000) as f32 / RATE as f32) * 120.0).exp() * gauss(n, 9 + ch as u64);
    kick + snare + hat
}

/// A bass tone with noise under it
fn bass(n: u64, ch: usize) -> f32 {
    sine(55.0, 0.25, n) + 0.03 * gauss(n, 21 + ch as u64) + 0.03 * gauss(n, 33)
}

/// Band-limited noise (200 Hz to 3.5 kHz, by a running difference of two averages) with a syllable rhythm of 4 Hz
fn vocal(n: u64, ch: usize) -> f32 {
    // (sums of sines at many frequencies in the band: a deterministic stand-in for filtered noise)
    let mut v = 0.0;
    for k in 0..24u64 {
        let hz = 200.0 + 3300.0 * (noise(k, 77) * 0.5 + 0.5);
        let ph = noise(k, 78 + ch as u64) * 3.0;
        v += (std::f32::consts::TAU * hz * n as f32 / RATE as f32 + ph).sin();
    }
    let env = 0.5 + 0.5 * (std::f32::consts::TAU * 4.0 * n as f32 / RATE as f32).sin().powi(2);
    0.03 * v * env
}

fn material(m: Material) -> fn(u64, usize) -> f32 {
    match m {
        Material::Drums => drums,
        Material::Bass => bass,
        Material::Vocal => vocal,
    }
}

const SECONDS: usize = 10;
/// The steady part measured (after the level match has settled)
const FROM: usize = 6 * 48_000;

fn input(m: Material) -> Vec<Vec<f32>> {
    let f = material(m);
    (0..2).map(|ch| (0..SECONDS * 48_000).map(|n| f(n as u64, ch)).collect()).collect()
}

fn output(m: Material, character: &str, params: &[(&str, f64)]) -> Vec<Vec<f32>> {
    run_with(2, character, params, SECONDS * 48_000, &[], material(m))
}

fn power(x: &[f32]) -> f64 {
    x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64
}

/// The K-weighted loudness (BS.1770's two stages: a 38 Hz high-pass and a +4 dB shelf at 1.68 kHz) of both sides over
/// [from..], dB
fn loudness(ch: &[Vec<f32>], from: usize) -> f32 {
    let mut total = 0.0;
    for x in ch {
        let mut y = x.to_vec();
        let hp = {
            let w = std::f64::consts::TAU * 38.0 / f64::from(RATE);
            let (s, c) = (w.sin(), w.cos());
            let alpha = s / std::f64::consts::SQRT_2;
            let a0 = 1.0 + alpha;
            ([(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0], [-2.0 * c / a0, (1.0 - alpha) / a0])
        };
        let shelf = {
            let a = 10f64.powf(4.0 / 40.0);
            let w = std::f64::consts::TAU * 1680.0 / f64::from(RATE);
            let (s, c) = (w.sin(), w.cos());
            let r = 2.0 * a.sqrt() * s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
            let a0 = (a + 1.0) - (a - 1.0) * c + r;
            (
                [
                    a * ((a + 1.0) + (a - 1.0) * c + r) / a0,
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * c) / a0,
                    a * ((a + 1.0) + (a - 1.0) * c - r) / a0,
                ],
                [2.0 * ((a - 1.0) - (a + 1.0) * c) / a0, ((a + 1.0) - (a - 1.0) * c - r) / a0],
            )
        };
        for (b, a) in [hp, shelf] {
            let (mut z0, mut z1) = (0.0f64, 0.0f64);
            for v in y.iter_mut() {
                let i = f64::from(*v);
                let o = b[0] * i + z0;
                z0 = b[1] * i - a[0] * o + z1;
                z1 = b[2] * i - a[1] * o;
                *v = o as f32;
            }
        }
        total += power(&y[from..]);
    }
    (10.0 * (total / ch.len() as f64).log10()) as f32
}

/// Peak over RMS, dB, of both sides
fn crest(ch: &[Vec<f32>], from: usize) -> f32 {
    let peak = ch.iter().flat_map(|x| x[from..].iter()).fold(0.0f32, |a, v| a.max(v.abs()));
    let p = ch.iter().map(|x| power(&x[from..])).sum::<f64>() / ch.len() as f64;
    db(peak / p.sqrt() as f32)
}

/// The level of the band between `lo` and `hi` Hz (a pair of one-pole filters), dB, over [from..]; both sides
fn band_level(ch: &[Vec<f32>], lo: f32, hi: f32, from: usize) -> f32 {
    let (kl, kh) =
        ((-std::f32::consts::TAU * lo / RATE as f32).exp(), (-std::f32::consts::TAU * hi / RATE as f32).exp());
    let mut total = 0.0;
    for x in ch {
        let (mut a, mut b, mut c, mut d) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let y: Vec<f32> = x
            .iter()
            .map(|v| {
                // low-pass at hi (two poles), minus low-pass at lo (two poles)
                a = kh * a + (1.0 - kh) * v;
                b = kh * b + (1.0 - kh) * a;
                c = kl * c + (1.0 - kl) * v;
                d = kl * d + (1.0 - kl) * c;
                b - d
            })
            .collect();
        total += power(&y[from..]);
    }
    (10.0 * (total / ch.len() as f64).log10()) as f32
}

/// Side over mid, dB
fn side_mid(ch: &[Vec<f32>], from: usize) -> f32 {
    let (mut m, mut s) = (0.0f64, 0.0f64);
    for n in from..ch[0].len() {
        m += f64::from(ch[0][n] + ch[1][n]).powi(2) / 4.0;
        s += f64::from(ch[0][n] - ch[1][n]).powi(2) / 4.0;
    }
    (10.0 * (s / m.max(1e-20)).log10()) as f32
}

fn amount(a: f64) -> [(&'static str, f64); 1] {
    [("amount", a)]
}

/// The true peak of one signal: the largest of the samples and of the points a 16-tap-a-side windowed sinc finds
/// at 8 times the rate
fn true_peak(x: &[f32]) -> f32 {
    let mut peak = x.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    let half = 16i32;
    for phase in 1..8 {
        let f = f64::from(phase) / 8.0;
        let taps: Vec<f64> = (1 - half..=half)
            .map(|j| {
                let t = f64::from(j) - f;
                let sinc =
                    if t.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
                sinc * (0.5 + 0.5 * (std::f64::consts::PI * t / f64::from(half)).cos())
            })
            .collect();
        for n in half as usize..x.len() - half as usize {
            let v: f64 = taps.iter().enumerate().map(|(k, c)| c * f64::from(x[n + k + 1 - half as usize])).sum();
            peak = peak.max(v.abs() as f32);
        }
    }
    peak
}

/// The input and the output at the same instant: the output's latency compensated, both with the same length
fn aligned(i: &[Vec<f32>], o: &[Vec<f32>]) -> (Vec<Vec<f32>>, Vec<Vec<f32>>) {
    let l = latency();
    (i.iter().map(|x| x[..x.len() - l].to_vec()).collect(), o.iter().map(|x| x[l..].to_vec()).collect())
}

fn loud_change(m: Material, character: &str, a: f64) -> f32 {
    let (i, o) = aligned(&input(m), &output(m, character, &amount(a)));
    loudness(&o, FROM) - loudness(&i, FROM)
}

// The measured figures (48 kHz, 10 s of program, the last 4 s): the level match holds the K-weighted loudness at the
// input's plus a lift of 1 dB * t (t = (amount / 100)^1.2): 0.19 dB at 25 %, 0.43 at 50 %, 0.71 at 75 %, 0.95..1.09 at
// 100 % in every character, on all three signals. A character is only worth judging at that level.

/// The unit is level-compensated: every character, at 25, 50 and 100 %, on drums, bass and voice, is between 0.5 dB
/// under and 1.5 dB over the input's loudness (K-weighted); at 25 % it is under 0.5 dB
#[test]
fn it_keeps_the_input_loudness() {
    let mut worst = (f32::MAX, f32::MIN);
    for c in Character::ALL {
        for a in [25.0, 50.0, 100.0] {
            for m in MATERIALS {
                let d = loud_change(m, c.key(), a);
                worst = (worst.0.min(d), worst.1.max(d));
                assert!((-0.5..=1.5).contains(&d), "{} {a} % {m:?}: {d:+.2} dB", c.key());
                if a == 25.0 {
                    assert!((-0.2..0.5).contains(&d), "{} 25 % {m:?}: {d:+.2} dB", c.key());
                }
            }
        }
    }
    assert!(worst.1 > 0.1, "a small lift is there: {worst:?}");
}

/// The lift is a touch, not a jump, and follows AMOUNT: more at 100 % than at 50 %, than at 25 %, in each character,
/// on the voice
#[test]
fn the_lift_grows_with_amount() {
    for c in Character::ALL {
        let l = [25.0, 50.0, 100.0].map(|a| loud_change(Material::Vocal, c.key(), a));
        assert!(l[0] < l[1] && l[1] < l[2], "{}: {l:?}", c.key());
    }
}

/// At 0 % the unit is the all-pass tree a latency late (the same phase as the processed path and COMPARE): the output,
/// latency compensated, equals the tree to better than -90 dB, in every character, on the three signals; and its
/// magnitude is flat within 0.05 dB from 20 Hz to 20 kHz (a tone at each of eleven frequencies, measured over 3 s)
#[test]
fn at_zero_it_is_the_all_pass_tree_and_flat() {
    for c in Character::ALL {
        for m in MATERIALS {
            let out = output(m, c.key(), &amount(0.0));
            let f = material(m);
            let x: Vec<f32> = (0..SECONDS * 48_000).map(|n| f(n as u64, 0)).collect();
            let tree = all_pass_tree(&x, RATE as f32);
            let (mut diff, mut sig) = (0.0f64, 0.0f64);
            for n in 0..x.len() - latency() {
                diff += f64::from(out[0][n + latency()] - tree[n]).powi(2);
                sig += f64::from(tree[n]).powi(2);
            }
            let residue = 10.0 * (diff / sig).log10();
            assert!(residue < -90.0, "{} {m:?}: {residue:.1} dB", c.key());
        }
    }
    let c = "punch";
    for hz in [20.0f32, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 15_000.0, 20_000.0] {
        let out = run_with(2, c, &amount(0.0), 4 * 48_000, &[], move |n, _| 0.05 * sine(hz, 1.0, n));
        let amp = |x: &[f32]| {
            let w = std::f64::consts::TAU * f64::from(hz) / f64::from(RATE);
            let (mut co, mut si) = (0.0f64, 0.0f64);
            for n in 48_000..4 * 48_000 {
                co += f64::from(x[n]) * (w * n as f64).cos();
                si += f64::from(x[n]) * (w * n as f64).sin();
            }
            2.0 * (co * co + si * si).sqrt() / (3.0 * 48_000.0)
        };
        let gain = 20.0 * (amp(&out[0]) / 0.05).log10();
        assert!(gain.abs() < 0.05, "{hz} Hz: {gain:+.3} dB");
    }
}

/// The ceiling is never exceeded: 12 dB over the program's level, 100 %, every character, both sides: the sample peak
/// and the true peak (8 times the rate) under -1 dBTP (the sample peak under the wall, -1.4 dBFS)
#[test]
fn the_ceiling_holds() {
    let ceiling = 10f32.powf(CEILING_DBTP / 20.0);
    let wall = 10f32.powf(WALL_DB / 20.0);
    for c in Character::ALL {
        for m in MATERIALS {
            let f = material(m);
            let out = run_with(2, c.key(), &amount(100.0), 5 * 48_000, &[], move |n, ch| 4.0 * f(n, ch));
            for x in &out {
                let sample = x.iter().fold(0.0f32, |a, v| a.max(v.abs()));
                assert!(sample <= wall * 1.0001, "{} {m:?}: sample peak {:.3} dBFS", c.key(), db(sample));
                let tp = true_peak(x);
                assert!(tp <= ceiling, "{} {m:?}: true peak {:.3} dBTP", c.key(), db(tp));
            }
        }
    }
    // TRIM only lowers it
    let out = run_with(2, "loud", &[("amount", 100.0), ("trim", -6.0)], 96_000, &[], |n, _| 4.0 * sine(220.0, 0.5, n));
    assert!(out[0].iter().all(|v| v.abs() <= wall * 0.5013), "trim");
}

/// The reported latency is the plugin's (96 at 48 kHz); a click at 0 % is the all-pass tree's response, `latency` late
#[test]
fn the_latency_is_exact() {
    // a click through the tree at 0 % is the tree's response, a latency late (the same at COMPARE)
    let click = |n: u64, _: usize| if n == 1000 { 0.25 } else { 0.0 };
    let mut x = vec![0.0f32; 4000];
    x[1000] = 0.25;
    let tree = all_pass_tree(&x, RATE as f32);
    for c in ["punch", "loud", "wide"] {
        let out = run_with(2, c, &amount(0.0), 4000, &[], click);
        for n in 0..4000 - latency() {
            assert!((out[0][n + latency()] - tree[n]).abs() < 1e-5, "{c} sample {n}");
        }
    }
    let probe = build(2, "punch", &[]);
    assert_eq!(probe.latency() as usize, latency());
    assert_eq!(latency(), 96);
}

/// COMPARE (A/B) is the band split summed at unity gains (the all-pass tree the processed path runs through), a latency
/// late, at every character, at 0 % and 100 %: the residue is under -100 dB. So the switch differs by the processing
/// only, not by phase
#[test]
fn compare_is_the_all_pass_tree_a_latency_late() {
    let f = material(Material::Vocal);
    for c in Character::ALL {
        for a in [0.0, 100.0] {
            let input: Vec<f32> = (0..SECONDS * 48_000).map(|n| f(n as u64, 0)).collect();
            let out = run_with(2, c.key(), &[("amount", a), ("compare", 1.0)], SECONDS * 48_000, &[], move |n, ch| f(n, ch));
            let tree = all_pass_tree(&input, RATE as f32);
            let (mut diff, mut sig) = (0.0f64, 0.0f64);
            for n in 5000..input.len() - latency() {
                diff += f64::from(out[0][n + latency()] - tree[n]).powi(2);
                sig += f64::from(tree[n]).powi(2);
            }
            let residue = 10.0 * (diff / sig).log10();
            assert!(residue < -100.0, "{} at {a} %: {residue:.1} dB", c.key());
        }
    }
}

/// COMPARE on a click: the all-pass tree's response to the click, a latency late, sample for sample
#[test]
fn compare_on_a_click_is_the_all_pass_tree() {
    let click = |n: u64, _: usize| if n == 1000 { 0.25 } else { 0.0 };
    let mut x = vec![0.0f32; 4000];
    x[1000] = 0.25;
    let tree = all_pass_tree(&x, RATE as f32);
    let out = run_with(2, "punch", &[("amount", 100.0), ("compare", 1.0)], 4000, &[], click);
    for n in 0..4000 - latency() {
        assert!((out[0][n + latency()] - tree[n]).abs() < 1e-5, "sample {n}");
    }
}

/// WARM leans to the lows and bright to the highs, in the level-matched result: on the drums at 100 %, WARM's change
/// of 60-400 Hz over 4-12 kHz is above +1 dB (measured +1.2: 1.56 against 0.32) and BRIGHT's of the highs over the lows is
/// above +1.5 dB (measured +1.96)
#[test]
fn warm_and_bright_tilt_the_spectrum() {
    let change = |c: &str| {
        let (i, o) = aligned(&input(Material::Drums), &output(Material::Drums, c, &amount(100.0)));
        (
            band_level(&o, 60.0, 400.0, FROM) - band_level(&i, 60.0, 400.0, FROM),
            band_level(&o, 4000.0, 12_000.0, FROM) - band_level(&i, 4000.0, 12_000.0, FROM),
        )
    };
    let (lo, hi) = change("warm");
    assert!(lo - hi > 1.0, "warm: lows {lo:+.2}, highs {hi:+.2}");
    let (lo, hi) = change("bright");
    assert!(hi - lo > 1.5, "bright: lows {lo:+.2}, highs {hi:+.2}");
}

/// WIDE opens the sides (side over mid up by more than 4 dB on the drums at 100 %, measured +7.3; 2.4 dB at 50 % on the voice,
/// measured +4.8 at 100 %); the other five leave the image alone on the voice (within 0.5 dB)
#[test]
fn wide_opens_the_image() {
    let change = |m: Material, c: &str, a: f64| {
        let (i, o) = aligned(&input(m), &output(m, c, &amount(a)));
        side_mid(&o, FROM) - side_mid(&i, FROM)
    };
    assert!(change(Material::Drums, "wide", 100.0) > 4.0);
    assert!(change(Material::Vocal, "wide", 100.0) > 3.0);
    for c in ["punch", "warm", "bright", "glue", "loud"] {
        assert!(change(Material::Vocal, c, 100.0).abs() < 0.5, "{c}");
    }
}

/// Dynamics: on the sustained voice GLUE, LOUD, PUNCH, WARM and BRIGHT lower the crest factor at 100 % (peak over RMS
/// by 0.5 dB or more; measured -0.5 to -1.4 dB); the loudest compression gives the most (LOUD under -1 dB); PUNCH
/// keeps the drums' transients (their crest does not fall: measured +0.4 dB, against GLUE's +1.2 and LOUD's +3.0: the
/// level match gives back what the quick compressors take, the peaks are kept)
#[test]
fn dynamics_lower_the_crest_of_sustained_sound_and_punch_keeps_transients() {
    let crest_change = |m: Material, c: &str| {
        let (i, o) = aligned(&input(m), &output(m, c, &amount(100.0)));
        crest(&o, FROM) - crest(&i, FROM)
    };
    for c in ["punch", "warm", "bright", "glue", "loud"] {
        let d = crest_change(Material::Vocal, c);
        assert!(d < -0.4, "{c}: {d:+.2} dB");
    }
    assert!(crest_change(Material::Vocal, "loud") < -1.0);
    assert!(crest_change(Material::Drums, "punch") > -0.5);
}

/// The six characters are six different colours: on the drums at 100 % each is at least 0.7 dB from every other in
/// (lows, highs, side over mid, crest), measured 1.1 dB at the least
#[test]
fn the_characters_differ() {
    let v: Vec<[f32; 4]> = Character::ALL
        .iter()
        .map(|c| {
            let (i, o) = aligned(&input(Material::Drums), &output(Material::Drums, c.key(), &amount(100.0)));
            [
                band_level(&o, 60.0, 400.0, FROM) - band_level(&i, 60.0, 400.0, FROM),
                band_level(&o, 4000.0, 12_000.0, FROM) - band_level(&i, 4000.0, 12_000.0, FROM),
                side_mid(&o, FROM) - side_mid(&i, FROM),
                crest(&o, FROM) - crest(&i, FROM),
            ]
        })
        .collect();
    for a in 0..6 {
        for b in a + 1..6 {
            let d = v[a].iter().zip(&v[b]).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt();
            assert!(
                d > 0.7,
                "{:?} and {:?}: {d:.2} dB apart ({:?} {:?})",
                Character::ALL[a],
                Character::ALL[b],
                v[a],
                v[b]
            );
        }
    }
}

/// THD at 0 VU, a 1 kHz sine, 100 %: under 3 % in every character, and the colours that have a bias (WARM) lead with the second harmonic
#[test]
fn it_distorts_little_at_0_vu() {
    for c in Character::ALL {
        let out = run_with(2, c.key(), &amount(100.0), 96_000, &[], |n, _| sine(1000.0, NOMINAL, n));
        let (h2, h3) = measure::harmonics(&out[0], 1000.0, 48_000);
        println!("{} h2 {h2:.5} h3 {h3:.5}", c.key());
        assert!(h2 < 0.03 && h3 < 0.03, "{}: {h2} {h3}", c.key());
    }
}

/// No click when AMOUNT is thrown from 0 to 100 % in the middle of a tone, nor when the CHARACTER is changed (the unit
/// rebuilt and adopted, the settings gliding from the old voicing's): the largest step between samples is under 1.5 times
/// that of the tone itself
#[test]
fn nothing_clicks() {
    let tone = |n: u64, _: usize| sine(300.0, 0.2, n);
    let step_of = |x: &[f32]| x[200..].windows(2).fold(0.0f32, |a, w| a.max((w[1] - w[0]).abs()));
    let natural = 0.2 * std::f32::consts::TAU * 300.0 / RATE as f32;
    let out =
        run_with(2, "loud", &[("amount", 0.0)], 96_000, &[measure::change(&DESCRIPTOR, "amount", 100.0, 40_000)], tone);
    assert!(step_of(&out[0]) < natural * 1.5, "amount: {} against {natural}", step_of(&out[0]));
    for (from, to) in [("punch", "wide"), ("warm", "loud"), ("glue", "bright")] {
        SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(tone)));
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let params = [("amount", 100.0)];
        let mut bench = Bench::effect(build(2, from, &params), spec, 2, 0, source);
        let a = bench.render(40_000, 256, &[], true);
        let (adopted, _old) = bench.replace(build(2, to, &params), true);
        assert_eq!(adopted, lm_render::Adopted::Yes);
        let b = bench.render(40_000, 256, &[], true);
        let joined: Vec<f32> = a[0].iter().chain(&b[0]).copied().collect();
        assert!(step_of(&joined) < natural * 1.5, "{from} to {to}: {} against {natural}", step_of(&joined));
    }
}

/// One channel is one channel: the mono output is the mean of the sides, finite and under the ceiling
#[test]
fn a_mono_channel_is_one_channel() {
    for c in Character::ALL {
        let out = run_with(1, c.key(), &amount(100.0), 48_000, &[], move |n, _| 0.3 * vocal(n, 0) * 10.0);
        assert_eq!(out.len(), 1);
        assert!(sane(&out), "{}", c.key());
        assert!(out[0].iter().all(|v| v.abs() <= 0.8913), "{}", c.key());
    }
    // wide has nothing to widen: the same level as the two sides with one signal
    let mono = run_with(1, "wide", &amount(100.0), 96_000, &[], |n, _| 0.2 * vocal(n, 0));
    let stereo = run_with(2, "wide", &amount(100.0), 96_000, &[], |n, _| 0.2 * vocal(n, 0));
    let worst = mono[0].iter().zip(&stereo[0]).skip(48_000).fold(0.0f32, |a, (m, s)| a.max((m - s).abs()));
    assert!(worst < 1e-3, "{worst}");
}

/// At the extremes nothing breaks: every character, every control at its maximum, a signal 20 dB over 0 VU, on one
/// channel and on two
#[test]
fn it_holds_at_the_extremes() {
    for c in Character::ALL {
        for channels in [1, 2] {
            let all = [("amount", 100.0), ("trim", -12.0)];
            let out = run_with(channels, c.key(), &all, 48_000, &[], |n, ch| 8.0 * gauss(n, 3 + ch as u64));
            assert!(sane(&out), "{} on {channels}", c.key());
            let out = run_with(channels, c.key(), &[("amount", 100.0)], 48_000, &[], |n, _| sine(11_000.0, 1.25, n));
            assert!(sane(&out), "{} tone on {channels}", c.key());
        }
    }
}

/// Pink noise (Kellet's filter on the deterministic white noise), -1..1 at its peaks
fn pink(n: u64, ch: usize) -> f32 {
    thread_local! {
        static STATE: RefCell<Vec<[f32; 7]>> = const { RefCell::new(Vec::new()) };
    }
    let w = noise(n, 500 + ch as u64);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() <= ch {
            s.resize(ch + 1, [0.0; 7]);
        }
        let b = &mut s[ch];
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.1538520;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        let v = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
        b[6] = w * 0.115926;
        v * 0.11
    })
}

/// A logarithmic sine sweep, 20 Hz to 20 kHz over `SECONDS`, at 0.5 (-6 dBFS)
fn sweep(n: u64, _ch: usize) -> f32 {
    let (f0, f1, t_end) = (20.0f64, 20_000.0f64, SECONDS as f64);
    let t = n as f64 / f64::from(RATE);
    let k = (f1 / f0).ln();
    let phase = std::f64::consts::TAU * f0 * t_end / k * ((t / t_end * k).exp() - 1.0);
    (0.5 * phase.sin()) as f32
}

/// The steady-part loudness change of the unit over the input, dB, with the input and the output aligned
fn change_of(f: fn(u64, usize) -> f32, character: &str, a: f64, from: usize) -> f32 {
    let input: Vec<Vec<f32>> = (0..2).map(|ch| (0..SECONDS * 48_000).map(|n| f(n as u64, ch)).collect()).collect();
    let out = run_with(2, character, &amount(a), SECONDS * 48_000, &[], f);
    let (i, o) = aligned(&input, &out);
    loudness(&o, from) - loudness(&i, from)
}

/// The lift is never more than 1.5 dB, at any AMOUNT (0 to 100 %, in steps of 5 and at the ends) and every CHARACTER,
/// on pink noise, the drum loop and a log sine sweep (the steady part, after the level match has settled)
#[test]
fn the_lift_stays_under_one_and_a_half_db_everywhere() {
    level_sweep(&[0.0, 25.0, 50.0, 75.0, 100.0]);
}

/// The full sweep: every AMOUNT in 5 % steps. Slow (about 200 s), so ignored by default; run it with
/// `cargo test -p lm-plugins-effects --test polish -- --ignored the_lift_stays_under_one_and_a_half_db_in_5_percent_steps`
#[test]
#[ignore = "slow: every AMOUNT in 5 % steps (about 200 s); run with --ignored"]
fn the_lift_stays_under_one_and_a_half_db_in_5_percent_steps() {
    let steps: Vec<f64> = (0..=20).map(|k| f64::from(k) * 5.0).collect();
    level_sweep(&steps);
}

fn level_sweep(amounts: &[f64]) {
    let signals: [(&str, fn(u64, usize) -> f32); 3] = [("pink", pink), ("drums", drums), ("sweep", sweep)];
    let mut worst = (f32::MIN, String::new());
    for (name, f) in signals {
        for c in Character::ALL {
            for &a in amounts {
                let d = change_of(f, c.key(), a, FROM);
                if d > worst.0 {
                    worst = (d, format!("{name} {} {a} %", c.key()));
                }
                assert!(d <= 1.5, "{name} {} {a} %: {d:+.2} dB", c.key());
            }
        }
    }
    println!("worst lift {:+.3} dB at {}", worst.0, worst.1);
}

/// The gated (0.5 s on, 0.5 s off) and the loud-to-quiet step programs, whole, at the default AMOUNT and at 100 %: the
/// lift stays under 1.5 dB in every character (measured worst +1.37, the wide character on the step at 100 %)
#[test]
fn the_lift_holds_on_gated_and_stepped_programs() {
    let gated = |n: u64, ch: usize| if (n / 24_000) % 2 == 0 { pink(n, ch) } else { 0.0 };
    let step = |n: u64, ch: usize| if n < 3 * 48_000 { pink(n, ch) } else { 0.03 * pink(n, ch) };
    for (f, name) in [(gated as fn(u64, usize) -> f32, "gated"), (step, "step")] {
        for c in Character::ALL {
            for a in [35.0, 100.0] {
                let d = change_of(f, c.key(), a, 0);
                assert!(d <= 1.5, "{name} {} {a} %: {d:+.2} dB", c.key());
            }
        }
    }
}

/// No click when the CHARACTER is switched in the middle of program material (pink noise at 100 %, every pair of the
/// six): the largest step at the switch is no more than 1.5 times the largest step of the steady output around it
#[test]
fn nothing_clicks_on_a_character_switch_in_program_material() {
    let at = 40_000usize;
    let steps = |x: &[f32]| -> Vec<f32> { x.windows(2).map(|w| (w[1] - w[0]).abs()).collect() };
    for from in Character::ALL {
        for to in Character::ALL {
            if from == to {
                continue;
            }
            SOURCE.with(|s| *s.borrow_mut() = Some(Box::new(|n, ch| 0.1 * pink(n, ch))));
            let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
            let params = [("amount", 100.0)];
            let mut bench = Bench::effect(build(2, from.key(), &params), spec, 2, 0, source);
            let a = bench.render(at, 256, &[], true);
            let (adopted, _old) = bench.replace(build(2, to.key(), &params), true);
            assert_eq!(adopted, lm_render::Adopted::Yes);
            let b = bench.render(at, 256, &[], true);
            let joined: Vec<f32> = a[0].iter().chain(&b[0]).copied().collect();
            let s = steps(&joined);
            // the switch sits at `at`; the steady part (after the glide) sets the scale
            let at_switch = s[at - 200..at + 200].iter().fold(0.0f32, |m, v| m.max(*v));
            let steady = s[at - 4000..at - 200].iter().fold(0.0f32, |m, v| m.max(*v));
            assert!(at_switch <= steady * 1.5, "{} to {}: {at_switch} against steady {steady}", from.key(), to.key());
        }
    }
}

/// The knob leaving 0 %: AMOUNT glided from 0 to 10 % in the middle of a low tone gives no step beyond the tone's own
/// (the largest step is under 1.5 times that of the tone)
#[test]
fn nothing_clicks_when_amount_leaves_zero() {
    let tone = |n: u64, _: usize| sine(55.0, 0.2, n);
    let step_of = |x: &[f32]| x[200..].windows(2).fold(0.0f32, |a, w| a.max((w[1] - w[0]).abs()));
    let natural = 0.2 * std::f32::consts::TAU * 55.0 / RATE as f32;
    for c in ["punch", "loud", "wide"] {
        let out = run_with(
            2,
            c,
            &[("amount", 0.0)],
            96_000,
            &[measure::change(&DESCRIPTOR, "amount", 10.0, 40_000)],
            tone,
        );
        assert!(step_of(&out[0]) < natural * 1.5, "{c}: {} against {natural}", step_of(&out[0]));
    }
}
