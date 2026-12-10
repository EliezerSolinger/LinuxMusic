//! Scatter Delay: the contract, the A/B of each mode against its own LADSPA plugin (Delayorama from the compiled
//! `build/plugins/ladspa/delayorama_1402.so`, Granular Scatter from `cmt.so`, rendered by `tools/ladspa-ab/render`; the
//! references and their command lines are in `tests/data/scatterdelay/ab/`), the defects the port fixes, and that each
//! mode is heard at its defaults. The inputs are made here, by the functions below; `LM_SCATTER_REFS_OUT=<dir>` writes
//! them and the commands for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::scatter_delay::DESCRIPTOR, "scatterdelay");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::scatter_delay::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;

type InputFn = fn(u64, usize, u32) -> f32;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the echoes and the grains of it show)
fn burst(frame: u64, ch: usize, _rate: u32) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Continuous noise near full scale (a hot signal into the feedback, and grains of every level)
fn hot(frame: u64, ch: usize, _rate: u32) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its mode, its input and length (a multiple of 256 frames: the grid of the grains), the port's settings
/// (the state's keys), and the renderer's settings (the LADSPA port names)
struct Case {
    name: &'static str,
    /// The renderer's library and label
    library: &'static str,
    label: &'static str,
    mode: &'static str,
    input: InputFn,
    frames: usize,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    // Delayorama at its defaults: two taps, the second six seconds on (the dry doubled and the echo beyond the window)
    Case {
        name: "delay_defaults",
        library: "delayorama_1402.so",
        label: "delayorama",
        mode: "delayorama",
        input: burst,
        frames: 4096,
        params: &[],
        ladspa: &[],
    },
    // a short run of five taps, growing gaps and falling levels, feedback and a dry-heavy mix
    Case {
        name: "delay_echoes",
        library: "delayorama_1402.so",
        label: "delayorama",
        mode: "delayorama",
        input: burst,
        frames: 8192,
        params: &[
            ("firstDelay", 0.02),
            ("delayRange", 0.1),
            ("taps", 5.0),
            ("delayChange", 1.3),
            ("ampChange", 0.7),
            ("feedback", 40.0),
            ("wet", 0.8),
            ("inGain", -6.0),
        ],
        ladspa: &[
            ("First delay (s)", "0.02"),
            ("Delay range (s)", "0.1"),
            ("Number of taps", "5"),
            ("Delay change", "1.3"),
            ("Amplitude change", "0.7"),
            ("Feedback (%)", "40"),
            ("Dry/wet mix", "0.8"),
            ("Input gain (dB)", "-6"),
        ],
    },
    // the random: the seed, the delay and amplitude scattered per tap, over a hot signal in a feedback loop
    Case {
        name: "delay_random",
        library: "delayorama_1402.so",
        label: "delayorama",
        mode: "delayorama",
        input: hot,
        frames: 8192,
        params: &[
            ("seed", 7.0),
            ("taps", 8.0),
            ("firstDelay", 0.01),
            ("delayRange", 0.08),
            ("delayRandom", 30.0),
            ("ampRandom", 50.0),
            ("feedback", 30.0),
        ],
        ladspa: &[
            ("Random seed", "7"),
            ("Number of taps", "8"),
            ("First delay (s)", "0.01"),
            ("Delay range (s)", "0.08"),
            ("Delay random (%)", "30"),
            ("Amplitude random (%)", "50"),
            ("Feedback (%)", "30"),
        ],
    },
    // the other branches of the taps: the amplitude rising from tap to tap, the delay change at one, a gain above 0 dB
    Case {
        name: "delay_rising_taps",
        library: "delayorama_1402.so",
        label: "delayorama",
        mode: "delayorama",
        input: hot,
        frames: 4096,
        params: &[
            ("taps", 4.0),
            ("firstDelay", 0.005),
            ("delayRange", 0.03),
            ("delayChange", 1.0),
            ("ampChange", 1.5),
            ("inGain", 6.0),
        ],
        ladspa: &[
            ("Number of taps", "4"),
            ("First delay (s)", "0.005"),
            ("Delay range (s)", "0.03"),
            ("Delay change", "1"),
            ("Amplitude change", "1.5"),
            ("Input gain (dB)", "6"),
        ],
    },
    // Granular Scatter, ten grains a second (drawn per 4864-frame period, see the header) with a 0.1 s scatter: the
    // grains read the input they were made from. (At the default 2.5 s scatter they read the silence before the input
    // for the first seconds: a reference of a third of a second is silent, so the default is checked by the test below)
    Case {
        name: "grains_short_scatter",
        library: "cmt.so",
        label: "grain_scatter",
        mode: "granular",
        input: hot,
        frames: 9728,
        params: &[("scatter", 0.1)],
        ladspa: &[("Scatter (s)", "0.1")],
    },
    // a tight cloud: eight grains a second, a 50 ms scatter, short grains with a long attack
    Case {
        name: "grains_cloud",
        library: "cmt.so",
        label: "grain_scatter",
        mode: "granular",
        input: hot,
        frames: 12288,
        params: &[("density", 8.0), ("scatter", 0.05), ("grainLength", 0.1), ("grainAttack", 0.03)],
        ladspa: &[
            ("Density (Grains/s)", "8"),
            ("Scatter (s)", "0.05"),
            ("Grain Length (s)", "0.1"),
            ("Grain Attack (s)", "0.03"),
        ],
    },
];

/// The renderer's settings of a case: the defaults of its library with the case's own on top
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = match case.mode {
        "delayorama" => vec![
            ("Random seed", "0"),
            ("Input gain (dB)", "0"),
            ("Feedback (%)", "0"),
            ("Number of taps", "2"),
            ("First delay (s)", "0"),
            ("Delay range (s)", "6"),
            ("Delay change", "1"),
            ("Delay random (%)", "0"),
            ("Amplitude change", "1"),
            ("Amplitude random (%)", "0"),
            ("Dry/wet mix", "1"),
        ],
        _ => vec![
            ("Density (Grains/s)", "10"),
            ("Scatter (s)", "2.5"),
            ("Grain Length (s)", "0.2"),
            ("Grain Attack (s)", "0.05"),
        ],
    };
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

/// The port's output over `channels` channels for an input, the mode and the parameters, over `frames`
fn render_with(mode: &str, channels: u16, params: &[(&str, f64)], input: InputFn, frames: usize) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with("mode", Value::text(mode));
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, &[], false)
}

/// The renderer's output for a case, split into its channels (one for the mono references)
fn reference(name: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/scatterdelay/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut chans = vec![Vec::new(); channels];
    for frame in floats.chunks_exact(channels) {
        for (c, x) in frame.iter().enumerate() {
            chans[c].push(*x);
        }
    }
    chans
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Each case against the original's output: the largest difference under 90 dB below the reference's peak
#[test]
fn it_matches_the_original_on_every_case() {
    for case in CASES {
        let ours = render_with(case.mode, 1, case.params, case.input, case.frames);
        let theirs = reference(case.name, 1);
        assert_eq!(theirs[0].len(), case.frames, "{}", case.name);
        let peak = theirs[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let worst = ours[0].iter().zip(&theirs[0]).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("scatterdelay {}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue:.1} dB", case.name);
    }
}

/// Each mode is heard at its defaults: the output differs from the input, and is not silent
#[test]
fn each_mode_is_audible_at_its_defaults() {
    let delay = render_with("delayorama", 1, &[], burst, 4096);
    let dry = render_with("delayorama", 1, &[("wet", 0.0)], burst, 4096);
    let delay_level = rms(&delay[0]);
    assert!(delay_level > 0.1, "Delayorama at its defaults is silent ({delay_level})");
    let diff = delay[0].iter().zip(&dry[0]).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    assert!(diff > 0.1, "Delayorama at its defaults is the dry signal ({diff})");
    let grains = render_with("granular", 1, &[], hot, 14_336);
    assert!(rms(&grains[0][8192..]) > 0.05, "Granular at its defaults is silent");
}

/// The defect of the attack: a grain whose attack reaches its length kept its level for ever (and the list of grains
/// grew with it). The output stays bounded under a steady input: the level of the last part is the level of the first
#[test]
fn grains_with_an_attack_past_their_length_end() {
    // ten grains a second, 20 ms long with a 50 ms attack, over a steady input of one, scattered 50 ms
    let params = &[("grainLength", 0.02), ("grainAttack", 0.05), ("scatter", 0.05)];
    let out = render_with("granular", 1, params, |_, _, _| 1.0, 24_576);
    let first = rms(&out[0][9_728..14_592]);
    let last = rms(&out[0][19_456..24_576]);
    assert!(first > 0.05, "no grains ({first})");
    assert!(last < 1.5 * first, "the grains grow with time: {first} then {last}");
    assert!(out[0].iter().all(|x| x.is_finite() && x.abs() < 10.0), "the output is out of range");
}

/// A grain of zero length makes no sound and no NaN (the original divides by its length)
#[test]
fn zero_length_grains_are_silent() {
    let out = render_with("granular", 2, &[("grainLength", 0.0)], hot, 8192);
    assert!(out.iter().flatten().all(|x| *x == 0.0), "a grain of zero length sounds");
}

/// The window's delay of Delayorama is the one asked for: an impulse with one tap at 100 ms comes out 4800 frames on
#[test]
fn delayorama_taps_are_where_they_are_set() {
    let impulse = |f: u64, _: usize, _: u32| if f == 0 { 1.0 } else { 0.0 };
    let params = &[("taps", 2.0), ("firstDelay", 0.1), ("delayRange", 0.0001), ("wet", 1.0)];
    let out = render_with("delayorama", 1, params, impulse, 6000);
    let (at, level) = out[0]
        .iter()
        .enumerate()
        .skip(1)
        .fold((0usize, 0.0f32), |best, (i, x)| if x.abs() > best.1 { (i, x.abs()) } else { best });
    // (the first tap is at 100 ms, the second at 100 ms plus the 0.0001 s range: 4800 and 4805 frames)
    assert!((at as i64 - 4800).abs() <= 5 && level > 0.5, "the echo at {at} ({level})");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_SCATTER_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        let mut bytes = Vec::with_capacity(case.frames * 4);
        for frame in 0..case.frames as u64 {
            bytes.extend_from_slice(&(case.input)(frame, 0, RATE).to_le_bytes());
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let mut line =
            format!("render {} {} 48000 {name}.in.f32 {name}.f32", case.library, case.label, name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A steady tone, 311.7 Hz at -6 dB (not a whole number of periods in a 10 ms delay: a control swept over it shows its
/// steps against the tone's own)
fn steady(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.5 * (std::f64::consts::TAU * 311.7 * frame as f64 / f64::from(RATE)).sin() as f32
}

/// Each continuous control, swept between its ends over about half a second (an event every 32 frames) while a tone
/// plays,
/// gives no click: no sample step larger than four of the tone's own steps at the level around it (the controls glide,
/// as the other units' click tests allow; a control that jumps, or a tap set that switches under a crossfade, makes one
/// sample carry the whole change). The feedback sweeps from 0 to 50 % (its loop is unstable above: a runaway by design
/// of the sum fed back)
#[test]
fn no_control_clicks() {
    let delayorama: &[(&str, f64)] = &[
        ("taps", 4.0),
        ("firstDelay", 0.01),
        ("delayRange", 0.05),
        ("ampChange", 0.5),
        ("feedback", 0.0),
        ("wet", 0.5),
        ("inGain", -3.0),
    ];
    let granular: &[(&str, f64)] = &[("density", 8.0), ("scatter", 0.05), ("grainLength", 0.1), ("grainAttack", 0.03)];
    let cases: [(&str, &[(&str, f64)], &[&str]); 2] = [
        (
            "delayorama",
            delayorama,
            &["inGain", "feedback", "firstDelay", "delayRange", "delayChange", "ampChange", "wet"],
        ),
        ("granular", granular, &["density", "scatter", "grainLength", "grainAttack"]),
    ];
    let tone_step = std::f32::consts::TAU * 311.7 / RATE as f32;
    const START: usize = 48_000;
    // (an event every 32 frames, a grid piece: faster than the taps' fades, which the ring of tap sets carries through)
    const STEPS: usize = 750;
    const SPAN: usize = 32;
    let end = START + STEPS * SPAN;
    let mut worst = 0.0f32;
    for (mode, base, keys) in cases {
        for key in keys {
            let schema = DESCRIPTOR.schema();
            let p = schema.params.iter().find(|p| p.key == *key).unwrap();
            let index = schema.params.iter().position(|q| q.key == *key).unwrap();
            let (lo, hi) = if *key == "feedback" { (0.0, 50.0) } else { (p.min, p.max) };
            for (from, to) in [(lo, hi), (hi, lo)] {
                let mut params: Vec<(&str, f64)> = base.to_vec();
                params.retain(|(k, _)| k != key);
                params.push((key, from));
                let events: Vec<Timed> = (0..STEPS)
                    .map(|k| {
                        let v = from + (to - from) * k as f64 / (STEPS - 1) as f64;
                        Timed::new((START + k * SPAN) as u64, EventKind::Param { index: index as u32, value: v as f32 })
                    })
                    .collect();
                let out = render_events(mode, &params, steady, end + 2 * SPAN, &events);
                for n in START - 10..end + SPAN {
                    let step = (out[n] - out[n - 1]).abs();
                    let local = out[n.saturating_sub(SPAN)..(n + SPAN).min(out.len())]
                        .iter()
                        .fold(0.0f32, |m, x| m.max(x.abs()));
                    let allowed = 4.0 * tone_step * local + 1e-4;
                    worst = worst.max(step / (tone_step * local).max(1e-6));
                    assert!(step <= allowed, "{mode} {key} {from} -> {to}: step {step} at frame {n} (level {local})");
                }
            }
        }
    }
    println!("scatterdelay: largest sample step during a control sweep, against the tone's own: {worst:.2}x");
}

/// The port's left output over `frames` with timed parameter events (a mono channel)
fn render_events(mode: &str, params: &[(&str, f64)], input: InputFn, frames: usize, events: &[Timed]) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with("mode", Value::text(mode)).with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 1, 0, input);
    bench.render(frames, 256, events, false).remove(0)
}


/// The tail of a sound dies away to zero: the feedback loop does not hang in denormal numbers (slow on the processor
/// for ever after a sound, and a silent tail that never ends)
#[test]
fn the_tail_of_a_sound_reaches_zero() {
    let params = &[("feedback", 40.0), ("taps", 3.0), ("firstDelay", 0.01), ("delayRange", 0.02), ("ampChange", 0.5)];
    let out = render_events("delayorama", params, burst, 48_000 * 20, &[]);
    let subnormal = out.iter().filter(|x| x.is_subnormal()).count();
    let last_nonzero = out.iter().rposition(|x| *x != 0.0).unwrap_or(0);
    println!("scatterdelay tail: {subnormal} subnormal samples, last non-zero at frame {last_nonzero}");
    assert_eq!(subnormal, 0, "the tail holds denormal numbers");
    assert!(last_nonzero < 48_000 * 19, "the tail never reaches zero (last non-zero at {last_nonzero})");
}
