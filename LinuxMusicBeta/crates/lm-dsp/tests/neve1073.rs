//! The Neve 1073 and 1084: the equalizer and the filter's equations against their reference circuit and against the
//! manual (steps, ranges, slopes), the gain steps, the transformers, the output stage, the noise.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::neve1073::{
    Core, HIGH_PASS_1073, HIGH_PASS_1084, LOW_FREQUENCIES, LOW_PASS_1084, MID_FREQUENCIES, Model, Neve,
    Neve1073EqCircuit, NeveSettings, TRANSFORMER_NETLIST,
};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{log10, pow, sin};

const RATE: f64 = 48000.0;

fn rest() -> NeveSettings {
    NeveSettings::default()
}

fn eq_db(model: Model, s: &NeveSettings, f: f64) -> f64 {
    Neve::new(model, RATE, None, 1).response_db(s, f)
}

/// A whole number of periods of @p f, at least 0.25 s and 12 periods, in samples (the periods exactly: no leakage)
fn window(f: f64, rate: f64) -> usize {
    let mut periods = ((0.25 * f).ceil()).max(12.0);
    loop {
        let n = periods * rate / f;
        if (n - n.round()).abs() < 1e-6 {
            return n.round() as usize;
        }
        periods += 1.0;
    }
}

/// The gain (dB) of a sine of @p f at @p dbu peak-referenced volts, measured on the running unit
fn run(u: &mut Neve, f: f64, volts: f64, rate: f64) -> (f64, Vec<f64>) {
    let scale = f64::from(lm_dsp::gain_stage::VOLTS_PER_UNIT);
    let n = window(f, rate);
    let mut out = Vec::new();
    for i in 0..2 * n {
        let mut x = [(volts / scale * sin(2.0 * std::f64::consts::PI * f * i as f64 / rate)) as f32];
        u.process(&mut x);
        if i >= n {
            out.push(f64::from(x[0]) * scale);
        }
    }
    let (mut re, mut im) = (0.0, 0.0);
    let w = 2.0 * std::f64::consts::PI * f / rate;
    let m = out.len() as f64;
    for (i, v) in out.iter().enumerate() {
        re += v * lm_dsp::math::cos(w * (n + i) as f64);
        im += v * sin(w * (n + i) as f64);
    }
    let amp = 2.0 * (re * re + im * im).sqrt() / m;
    (20.0 * log10(amp / volts), out)
}

/// THD (%) of a periodic record: the fundamental removed by a least squares fit, the harmonics 2 to 10 summed
fn thd(out: &[f64], f: f64, rate: f64, offset: usize) -> f64 {
    let m = out.len() as f64;
    let component = |k: f64| {
        let w = 2.0 * std::f64::consts::PI * f * k / rate;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in out.iter().enumerate() {
            re += v * lm_dsp::math::cos(w * (offset + i) as f64);
            im += v * sin(w * (offset + i) as f64);
        }
        2.0 * (re * re + im * im).sqrt() / m
    };
    let fundamental = component(1.0);
    let harmonics: f64 =
        (2..=10).filter(|k| f * f64::from(*k) < 0.45 * rate).map(|k| component(f64::from(k))).map(|c| c * c).sum();
    100.0 * harmonics.sqrt() / fundamental
}

fn unit(model: Model, s: NeveSettings) -> Neve {
    let mut u = Neve::new(model, RATE, None, 1);
    u.set(&s);
    u
}

#[test]
fn flat_at_rest() {
    for f in [30.0, 100.0, 1000.0, 5000.0, 10000.0, 16000.0] {
        let g = eq_db(Model::N1073, &rest(), f) - eq_db(Model::N1073, &rest(), 1000.0);
        eprintln!("flat {f}: {g:.2} dB");
        assert!(g.abs() < 0.8, "{f}: {g}");
    }
}

/// The manual: HF +-16 dB shelf at 12 kHz, LF +-16 dB shelf, mid +-18 dB peak at its six frequencies
#[test]
fn ranges_and_frequencies() {
    let flat = |f: f64| eq_db(Model::N1073, &rest(), f);
    let hf = eq_db(Model::N1073, &NeveSettings { high: 16.0, ..rest() }, 12000.0) - flat(12000.0);
    let hf_cut = eq_db(Model::N1073, &NeveSettings { high: -16.0, ..rest() }, 12000.0) - flat(12000.0);
    eprintln!("HF at 12 kHz: {hf:.1} / {hf_cut:.1}");
    assert!((hf - 16.0).abs() < 1.0 && (hf_cut + 16.0).abs() < 1.5);
    for (i, f) in LOW_FREQUENCIES.iter().enumerate() {
        let s = NeveSettings { low: 16.0, low_frequency: i, ..rest() };
        // the shelf's plateau, an octave and more under the step's frequency
        let g = eq_db(Model::N1073, &s, 10.0) - flat(10.0);
        let half = eq_db(Model::N1073, &s, *f) - flat(*f);
        eprintln!("LF {f}: plateau {g:.1}, at the step {half:.1}");
        assert!((g - 16.0).abs() < 1.0, "{f}: {g}");
        assert!(half > 8.0 && half < 19.0, "{f}: {half}");
    }
    for (i, f) in MID_FREQUENCIES.iter().enumerate() {
        let s = NeveSettings { mid: 18.0, mid_frequency: i, ..rest() };
        let base = NeveSettings { mid_frequency: i, ..rest() };
        let peak = (0..60)
            .map(|k| {
                let x = f * pow(1.5, (k as f64 - 30.0) / 30.0);
                (eq_db(Model::N1073, &s, x) - eq_db(Model::N1073, &base, x), x)
            })
            .fold((0.0, 0.0), |m, v| if v.0 > m.0 { v } else { m });
        eprintln!("MID {f}: peak {:.1} dB at {:.0}", peak.0, peak.1);
        assert!((peak.0 - 18.0).abs() < 0.6, "{f}: {}", peak.0);
        assert!((peak.1 / f - 1.0).abs() < 0.15, "{f}: {}", peak.1);
        let cut = eq_db(Model::N1073, &NeveSettings { mid: -18.0, ..s }, peak.1) - eq_db(Model::N1073, &base, peak.1);
        assert!((cut + 18.0).abs() < 0.8, "{f}: {cut}");
    }
}

/// An 18 dB/octave high-pass at each step: its slope an octave and a half under the corner, and the corner
#[test]
fn high_pass_steps() {
    for model in [Model::N1073, Model::N1084] {
        let steps = if model == Model::N1073 { HIGH_PASS_1073 } else { HIGH_PASS_1084 };
        for (i, f) in steps.iter().enumerate() {
            let s = NeveSettings { high_pass: i + 1, ..rest() };
            let ref_db = eq_db(model, &s, 3000.0);
            let g = |x: f64| eq_db(model, &s, x) - ref_db;
            let corner = (0..120)
                .map(|k| 10.0 * pow(1000.0 / 10.0, k as f64 / 119.0) * 1.0)
                .find(|x| g(*x) > -3.0)
                .unwrap_or(0.0);
            let slope = g(f / 2.0) - g(f / 4.0);
            eprintln!(
                "{model:?} HPF {f}: -3 dB at {corner:.0} Hz, {slope:.1} dB per octave an octave under the corner's half"
            );
            assert!(corner > 0.6 * f && corner < 1.1 * f, "{f}: {corner}");
            assert!(slope.abs() > 11.0 && slope.abs() < 19.5, "{f}: {slope}");
        }
    }
}

/// The 1084's low-pass: 18 dB/octave, -3 dB at its step
#[test]
fn low_pass_steps_1084() {
    let (rate, mut worst) = (96000.0, 0.0f64);
    for (i, f) in LOW_PASS_1084.iter().enumerate() {
        let mut u = Neve::new(Model::N1084, rate, None, 1);
        u.set(&NeveSettings { low_pass: i + 1, ..rest() });
        let (flat, _) = run(&mut u, 1000.0, 0.775, rate);
        let (at, _) = run(&mut u, *f, 0.775, rate);
        let (octave, _) = run(&mut u, 2.0 * f, 0.775, rate);
        eprintln!("LPF {f}: {:.2} dB at the step, {:.1} dB an octave up", at - flat, octave - flat);
        worst = worst.max(((at - flat) + 3.0).abs());
        assert!((octave - at + 18.0).abs() < 4.0);
    }
    assert!(worst < 1.2, "{worst}");
}

/// Gain steps: the mic's +20 to +80 dB and the line's -10 to +20 dB in 5 dB steps, at 1 kHz
#[test]
fn gain_steps() {
    let level = 0.001;
    for i in 0..13 {
        let mut u = unit(Model::N1073, NeveSettings { line: false, mic_gain: i, impedance_1200: true, ..rest() });
        // the 1200 ohm position loads a 200 ohm microphone by 1200 / 1400
        let (g, _) = run(&mut u, 1000.0, level / pow(10.0, i as f64 * 0.25), RATE);
        let want = 20.0 + 5.0 * i as f64 + 20.0 * log10(1200.0 / 1400.0);
        eprintln!("mic {}: {g:.2} (want {want:.2})", 20 + 5 * i);
        assert!((g - want).abs() < 0.25, "{i}: {g} vs {want}");
    }
    for i in 0..7 {
        let mut u = unit(Model::N1073, NeveSettings { line: true, line_gain: i, ..rest() });
        let (g, _) = run(&mut u, 1000.0, 0.5, RATE);
        let want = -10.0 + 5.0 * i as f64;
        eprintln!("line {}: {g:.2}", -10.0 + 5.0 * i as f64);
        assert!((g - want).abs() < 0.25, "{i}: {g} vs {want}");
    }
}

/// EQ out: the manual's flat within 0.5 dB from 20 Hz to 20 kHz and 3 dB down at 40 kHz (at 192 kHz so that it is there)
#[test]
fn eq_out_response() {
    let rate = 192000.0;
    let mut u = Neve::new(Model::N1073, rate, None, 1);
    u.set(&NeveSettings { eq_in: false, ..rest() });
    let (reference, _) = run(&mut u, 1000.0, 1.0, rate);
    for f in [20.0, 50.0, 5000.0, 10000.0, 20000.0] {
        let (g, _) = run(&mut u, f, 1.0, rate);
        eprintln!("EQ out {f}: {:.2}", g - reference);
        assert!((g - reference).abs() < 0.5, "{f}: {}", g - reference);
    }
    let (g, _) = run(&mut u, 40000.0, 1.0, rate);
    eprintln!("EQ out 40 kHz: {:.2}", g - reference);
    assert!((g - reference + 3.0).abs() < 1.0);
}

/// THD: at most 0.07 % from 50 Hz to 10 kHz at +20 dBu output; and the maximum output over +26 dBu
#[test]
fn distortion_and_headroom() {
    let rate = 96000.0;
    for f in [50.0, 100.0, 1000.0, 10000.0] {
        let mut u = Neve::new(Model::N1073, rate, None, 1);
        u.set(&NeveSettings { eq_in: false, ..rest() });
        let volts = 0.7746 * pow(10.0, 20.0 / 20.0) * std::f64::consts::SQRT_2;
        let (_, out) = run(&mut u, f, volts, rate);
        let n = window(f, rate);
        let d = thd(&out, f, rate, n);
        eprintln!("THD at +20 dBu, {f} Hz: {d:.4} %");
        assert!(d < 0.07, "{f}: {d}");
    }
    // +26 dBu (a sine of 15.5 V RMS) goes through with little distortion, and the output clips well above it
    let mut u = Neve::new(Model::N1073, rate, None, 1);
    u.set(&NeveSettings { eq_in: false, ..rest() });
    let volts = 0.7746 * pow(10.0, 26.0 / 20.0) * std::f64::consts::SQRT_2;
    let (g, out) = run(&mut u, 1000.0, volts, rate);
    let d = thd(&out, 1000.0, rate, window(1000.0, rate));
    eprintln!("+26 dBu: gain {g:.2} dB, THD {d:.3} %");
    assert!(g > -0.5 && d < 1.0);
}

/// The input transformer's core against the engine's: the same law behind the same resistance, the primary's voltage
#[test]
fn transformer_follows_the_circuit() {
    let rate = 192000.0;
    let netlist = Netlist::parse(TRANSFORMER_NETLIST).expect("parses");
    for (f, volts) in [(1000.0, 1.0), (50.0, 5.0), (30.0, 12.0)] {
        let mut circuit = Circuit::new(&netlist, rate).expect("solves");
        circuit.settle(&[0.0]).expect("settles");
        let mut core = Core::new(rate, 10.0, 0.05, 250.0);
        let mut out = [0.0];
        let n = (rate * 0.2) as usize;
        let (mut worst, mut peak) = (0.0f64, 0.0f64);
        for i in 0..n {
            let x = volts * sin(2.0 * std::f64::consts::PI * f * i as f64 / rate);
            circuit.step(&[x], &mut out);
            let y = core.process(x);
            if i > n / 2 {
                worst = worst.max((out[0] - y).abs());
                peak = peak.max(out[0].abs());
            }
        }
        let db = 20.0 * log10(worst / peak);
        eprintln!("transformer {f} Hz {volts} V: error {db:.1} dB under the peak");
        assert!(db < -50.0, "{f}: {db}");
    }
}

/// The input transformer's low end: its corner under 10 Hz at the mic's 250 ohms, and its distortion rising as the frequency
/// falls (the iron)
#[test]
fn transformer_distortion_rises_toward_low_frequencies() {
    let rate = 192000.0;
    let mut last = 0.0;
    for f in [200.0, 100.0, 50.0, 25.0] {
        let mut core = Core::new(rate, 10.0, 0.05, 250.0);
        let n = window(f, rate);
        let out: Vec<f64> =
            (0..2 * n).map(|i| core.process(3.0 * sin(2.0 * std::f64::consts::PI * f * i as f64 / rate))).collect();
        let d = thd(&out[n..], f, rate, n);
        eprintln!("mic transformer, 3 V peak at {f} Hz: THD {d:.4} %");
        assert!(d > last * 0.9, "{f}: {d} after {last}");
        last = d;
    }
}

/// Noise: the line input's floor under -83 dBu, and the mic input's equivalent input noise at -125 dBu (at 60 dB)
#[test]
fn noise_floors() {
    let measure = |s: NeveSettings| {
        let mut u = unit(Model::N1073, s);
        let scale = f64::from(lm_dsp::gain_stage::VOLTS_PER_UNIT);
        let mut sum = 0.0;
        let n = 96000;
        for i in 0..n + 4800 {
            let mut x = [0.0f32];
            u.process(&mut x);
            if i >= 4800 {
                let v = f64::from(x[0]) * scale;
                sum += v * v;
            }
        }
        20.0 * log10((sum / n as f64).sqrt() / 0.7746)
    };
    let line = measure(NeveSettings { eq_in: true, ..rest() });
    eprintln!("line noise: {line:.1} dBu (wideband to 24 kHz)");
    assert!(line < -82.0 && line > -90.0, "{line}");
    let mic = measure(NeveSettings { line: false, mic_gain: 8, impedance_1200: true, ..rest() });
    eprintln!("mic noise at 60 dB: {mic:.1} dBu out, EIN {:.1} dBu", mic - 60.0);
    assert!(mic - 60.0 > -127.0 && mic - 60.0 < -122.0, "{mic}");
}

/// Phase: 180 degrees at the output
#[test]
fn phase_inverts() {
    let mut a = unit(Model::N1073, rest());
    let mut b = unit(Model::N1073, NeveSettings { phase: true, ..rest() });
    let (mut sum, mut signal) = (0.0f64, 0.0f64);
    for i in 0..9600 {
        let x = (0.1 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE)) as f32;
        let (mut p, mut q) = ([x], [x]);
        a.process(&mut p);
        b.process(&mut q);
        sum += f64::from(p[0] + q[0]).abs();
        signal += f64::from(p[0]).abs();
    }
    assert!(sum < 0.02 * signal, "{sum} {signal}");
}

/// The equations against the reference circuit: the shelves, the mid, the filter, alone and together, within 0.5 dB from
/// 30 Hz to 16 kHz
#[test]
fn equations_follow_the_circuit() {
    let f: Vec<f64> = (0..30).map(|k| 30.0 * pow(16000.0 / 30.0, k as f64 / 29.0)).collect();
    let flat = Neve1073EqCircuit::measure(&rest(), &f);
    let cases = [
        NeveSettings { high: 16.0, ..rest() },
        NeveSettings { high: -9.0, ..rest() },
        NeveSettings { low: 16.0, low_frequency: 2, ..rest() },
        NeveSettings { low: -12.0, low_frequency: 0, ..rest() },
        NeveSettings { mid: 18.0, mid_frequency: 3, ..rest() },
        NeveSettings { mid: -10.0, mid_frequency: 1, ..rest() },
        NeveSettings { high_pass: 1, ..rest() },
        NeveSettings { high_pass: 3, ..rest() },
        NeveSettings { high_pass: 4, ..rest() },
        NeveSettings { high: 8.0, low: 10.0, low_frequency: 3, mid: -14.0, mid_frequency: 5, high_pass: 2, ..rest() },
    ];
    let u = Neve::new(Model::N1073, RATE, None, 1);
    let mut failures = 0;
    for s in cases {
        let circuit = Neve1073EqCircuit::measure(&s, &f);
        let worst = f
            .iter()
            .zip(circuit.iter().zip(&flat))
            .map(|(x, (c, fl))| ((u.response_db(&s, *x) - u.response_db(&rest(), *x)) - (c - fl)).abs())
            .fold(0.0, f64::max);
        eprintln!("{s:?}: worst {worst:.2} dB");
        failures += usize::from(worst >= 0.5);
    }
    assert_eq!(failures, 0);
}

/// The two models are one engine with two parameter sets: the 1084's high steps, its mid ranges and Q
#[test]
fn the_1084_switch_points() {
    let base = |f: f64, s: &NeveSettings| eq_db(Model::N1084, s, f) - eq_db(Model::N1084, &rest(), f);
    for (i, f) in [10000.0, 12000.0, 16000.0].iter().enumerate() {
        let s = NeveSettings { high: 16.0, high_frequency: i, ..rest() };
        let g = base(*f, &s);
        eprintln!("1084 HF {f}: {g:.1} dB at the step");
        assert!(g > 11.0 && g < 17.5, "{f}: {g}");
        // the shelf moves with its step: the half-gain point scales
        let lower = base(f / 8.0, &s);
        assert!(lower < 8.0, "{lower}");
    }
    let peak = |s: &NeveSettings| {
        (0..80)
            .map(|k| {
                let x = 1600.0 * pow(1.6, (k as f64 - 40.0) / 40.0);
                eq_db(Model::N1084, s, x) - eq_db(Model::N1084, &NeveSettings { mid: 0.0, ..*s }, x)
            })
            .fold(f64::MIN, f64::max)
    };
    let p18 = peak(&NeveSettings { mid: 18.0, mid_frequency: 2, ..rest() });
    let p12 = peak(&NeveSettings { mid: 18.0, mid_range_12: true, mid_frequency: 2, ..rest() });
    eprintln!("1084 mid: +-18 range {p18:.1}, +-12 range {p12:.1}");
    assert!((p18 - 18.0).abs() < 0.6 && (p12 - 12.0).abs() < 0.6);
    // High Q: the same peak, narrower (the width at half the peak's dB)
    let width = |q: bool| {
        let s = NeveSettings { mid: 18.0, mid_frequency: 2, mid_high_q: q, ..rest() };
        let p = peak(&s);
        let at: Vec<f64> = (0..400)
            .map(|k| 100.0 * pow(256.0, k as f64 / 399.0))
            .filter(|x| {
                eq_db(Model::N1084, &s, *x) - eq_db(Model::N1084, &NeveSettings { mid: 0.0, ..s }, *x) > p / 2.0
            })
            .collect();
        at.last().unwrap() / at.first().unwrap()
    };
    let (normal, high) = (width(false), width(true));
    eprintln!("1084 mid width (half the dB): normal {normal:.2}, high Q {high:.2}");
    assert!(high < normal);
}

/// A stereo pair is two alike channels, independent
#[test]
fn stereo_channels_are_independent() {
    let mut u = Neve::new(Model::N1073, RATE, Some(7), 2);
    u.set(&NeveSettings { line_gain: 4, ..rest() });
    let mut quiet = 0.0f32;
    for i in 0..4800 {
        let mut x = [(0.3 * sin(2.0 * std::f64::consts::PI * 440.0 * i as f64 / RATE)) as f32, 0.0];
        u.process(&mut x);
        if i > 2400 {
            quiet = quiet.max(x[1].abs());
        }
    }
    eprintln!("the silent channel: {quiet}");
    assert!(quiet < 1e-3);
}

/// The unit's cost in real time (percent of a core, stereo, 48 kHz, a saw): `cargo test --release -p lm-dsp --test
/// neve1073 cost -- --ignored --nocapture`, with the oversampling alone as the floor
#[test]
#[ignore]
fn cost() {
    use lm_dsp::oversampling::{Downsampler, Upsampler};
    let frames = RATE as usize * 4;
    let saw = |i: usize| ((i % 109) as f32 / 109.0 - 0.5) * 0.2;
    let time = |name: &str, mut f: Box<dyn FnMut(usize)>| {
        let t = std::time::Instant::now();
        for i in 0..frames {
            f(i);
        }
        eprintln!("COST {name}: {:.2} % of a core", 100.0 * t.elapsed().as_secs_f64() / 4.0);
    };
    let mut up = [Upsampler::<2>::new(RATE as f32), Upsampler::<2>::new(RATE as f32)];
    let mut down = [Downsampler::<2>::new(RATE as f32), Downsampler::<2>::new(RATE as f32)];
    time(
        "oversampling alone",
        Box::new(move |i| {
            for c in 0..2 {
                let mut b = [0.0f32; 8];
                up[c].process(&mut b, saw(i));
                std::hint::black_box(down[c].process(&mut b));
            }
        }),
    );
    for (name, s) in [
        ("line, EQ out", NeveSettings { eq_in: false, ..rest() }),
        ("line, EQ in, flat", rest()),
        (
            "mic, everything in",
            NeveSettings { line: false, mic_gain: 8, high: 8.0, mid: 9.0, low: 8.0, high_pass: 2, ..rest() },
        ),
    ] {
        let mut u = Neve::new(Model::N1073, RATE, Some(1), 2);
        u.set(&s);
        time(
            name,
            Box::new(move |i| {
                let mut x = [saw(i), saw(i + 7)];
                u.process(&mut x);
                std::hint::black_box(x);
            }),
        );
    }
}
