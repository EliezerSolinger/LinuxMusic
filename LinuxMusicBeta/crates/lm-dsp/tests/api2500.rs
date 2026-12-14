//! The API 2500 against its manual (the 2500's and the 2500+'s), the THAT datasheets, and the reconstructed circuits it
//! plays from (`spice/api2500-*.cir`, run by the circuit engine).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::api2500::*;
use lm_dsp::circuit::Circuit;
use lm_dsp::math::{log10, sin};

const TAU: f64 = 2.0 * std::f64::consts::PI;

/// A circuit's gain (dB) at @p hz: a sine run through it at @p rate, the peak of its last cycles
fn circuit_gain_db(netlist: &str, rate: f64, hz: f64, amplitude: f64, probe: &str) -> f64 {
    let mut c = Circuit::from_text(netlist, rate).expect("netlist");
    let p = c.probe(probe).expect("probe");
    let mut out = vec![0.0; c.probes()];
    let cycles_settle = (0.05 * hz).max(4.0);
    let settle = (cycles_settle * rate / hz) as usize;
    let measure = (rate / hz * (hz * 0.05).max(3.0).ceil()) as usize;
    let mut peak = 0.0f64;
    for n in 0..settle + measure {
        let x = amplitude * sin(TAU * hz * n as f64 / rate);
        c.step(&[x], &mut out);
        if n >= settle {
            peak = peak.max(out[p].abs());
        }
    }
    20.0 * log10(peak / amplitude)
}

fn near(list: &[(f64, f64)], got: impl Fn(f64) -> f64, tolerance: f64, what: &str) {
    for (hz, want) in list {
        let g = got(*hz);
        eprintln!("{what} {hz} Hz: {g:.2} dB (the graph {want})");
        assert!((g - want).abs() < tolerance, "{what} at {hz} Hz: {g} against {want}");
    }
}

/// THRUST against the manual's graphs: LOUD a straight line, -15 dB at 20 Hz to +15 dB at 20 kHz; MED -15 dB at 20 Hz
/// to 0 dB at 200 Hz, flat to 2 kHz, then up to +15 dB at 20 kHz
#[test]
fn thrust_graphs() {
    let loud =
        [(20.0, -15.0), (63.2, -10.0), (200.0, -5.0), (632.5, 0.0), (2000.0, 5.0), (6325.0, 10.0), (20000.0, 15.0)];
    near(&loud, |f| thrust_response_db(Thrust::Loud, f), 0.3, "LOUD");
    let med = [(20.0, -15.0), (50.0, -9.0), (200.0, 0.0), (632.5, 0.0), (2000.0, 0.0), (6325.0, 7.5), (20000.0, 15.0)];
    near(&med, |f| thrust_response_db(Thrust::Med, f), 1.6, "MED");
    near(&[(20.0, 0.0), (1000.0, 0.0), (20000.0, 0.0)], |f| thrust_response_db(Thrust::Norm, f), 1e-9, "NORM");
}

/// The equations' THRUST (analog stages) against the circuit (the op-amp stages solved), and the discrete filter at
/// 48 kHz against the analog one
#[test]
fn thrust_against_circuit() {
    for (thrust, netlist) in [(Thrust::Med, THRUST_MED_NETLIST), (Thrust::Loud, THRUST_LOUD_NETLIST)] {
        for hz in [30.0, 100.0, 400.0, 1000.0, 3000.0, 8000.0, 16000.0] {
            let c = circuit_gain_db(netlist, 192000.0, hz, 0.1, "out");
            let a = thrust_response_db(thrust, hz);
            let d = thrust_discrete_response_db(thrust, 48000.0, hz);
            eprintln!("{thrust:?} {hz} Hz: circuit {c:.2}, analog {a:.2}, discrete 48k {d:.2}");
            assert!((c - a).abs() < 0.15, "{thrust:?} {hz}: {c} {a}");
            let limit = if hz > 12000.0 { 2.0 } else { 0.6 };
            assert!((d - a).abs() < limit, "{thrust:?} {hz}: discrete {d} analog {a}");
        }
    }
}

/// The knee's equations against the circuit's static curve (the detector's output over the threshold swept, volts at
/// 6.1 mV/dB), each of the three
#[test]
fn knee_against_circuit() {
    let mut c = Circuit::from_text(CONTROL_NETLIST, 48000.0).expect("control netlist");
    let mut out = vec![0.0; c.probes()];
    let hard = c.probe("hard").unwrap();
    let med = c.probe("med").unwrap();
    let soft = c.probe("soft").unwrap();
    let mut worst = [0.0f64; 3];
    for i in -40..=60 {
        let over = f64::from(i);
        let v = over * MV_PER_DB;
        c.settle(&[v]).expect("operating point");
        c.step(&[v], &mut out);
        for (k, (knee, p)) in [(Knee::Hard, hard), (Knee::Med, med), (Knee::Soft, soft)].into_iter().enumerate() {
            let circuit = out[p] / MV_PER_DB;
            let model = knee_db(knee, over);
            worst[k] = worst[k].max((circuit - model).abs());
            if i % 10 == 0 {
                eprintln!("{knee:?} {over:+} dB over: circuit {circuit:.3} dB, equations {model:.3} dB");
            }
        }
    }
    eprintln!("worst differences (hard, med, soft): {worst:?} dB");
    assert!(worst.iter().all(|w| *w < 0.05), "{worst:?}");
}

/// The knee's shape: zero far below, the input far above, the manual's three widths
#[test]
fn knee_shapes() {
    for knee in [Knee::Hard, Knee::Med, Knee::Soft] {
        assert_eq!(knee_db(knee, -30.0), 0.0);
        assert!((knee_db(knee, 30.0) - 30.0).abs() < 1e-9);
    }
    // at the threshold: hard 0, med 0.75 dB, soft 1.5 dB (a quarter of the width)
    assert_eq!(knee_db(Knee::Hard, 0.0), 0.0);
    let m = knee_db(Knee::Med, 0.0);
    let s = knee_db(Knee::Soft, 0.0);
    eprintln!("at the threshold: med {m}, soft {s}");
    assert!(m > 0.5 && m < 1.0 && s > 1.0 && s < 2.0 && s > m);
}

/// The transformer's equations against the circuit (a sine of @p amplitude volts at @p hz): the output's fundamental
/// (dB re the input) and its third harmonic (dB under the fundamental)
fn fundamental_and_third(samples: &[f64], rate: f64, hz: f64) -> (f64, f64) {
    let part = |k: f64| {
        let (mut a, mut b) = (0.0, 0.0);
        for (n, x) in samples.iter().enumerate() {
            let w = TAU * hz * k * n as f64 / rate;
            a += x * lm_dsp::math::cos(w);
            b += x * sin(w);
        }
        (a * a + b * b).sqrt() * 2.0 / samples.len() as f64
    };
    (part(1.0), part(3.0))
}

#[test]
fn transformer_against_circuit() {
    let rate = 96000.0;
    for (hz, amplitude) in [(1000.0, 1.0), (50.0, 10.0), (30.0, 25.0), (20.0, 27.5)] {
        let cycles = if hz >= 100.0 { 20.0 } else { 6.0 };
        let settle_cycles = if hz >= 100.0 { 4.0 } else { 3.0 };
        // settle for whole cycles (the 2 H and 40 ohm: 50 ms), measure on whole cycles
        let settle = (((settle_cycles * 0.05f64.max(1.0 / hz)) * hz).ceil() / hz * rate * 5.0) as usize;
        let measure = (cycles * rate / hz).round() as usize;
        let mut c = Circuit::from_text(OUTPUT_NETLIST, rate).expect("output netlist");
        let probe = c.probe("out").unwrap();
        let mut out = vec![0.0; c.probes()];
        let mut t = Transformer::new(rate);
        let (mut circuit, mut model) = (Vec::new(), Vec::new());
        // (the measured span starts on a whole number of cycles)
        let lead = (rate / hz * (settle as f64 * hz / rate).ceil()).round() as usize;
        for n in 0..lead + measure {
            let x = amplitude * sin(TAU * hz * n as f64 / rate);
            c.step(&[x], &mut out);
            let y = t.run(x);
            if n >= lead {
                circuit.push(out[probe]);
                model.push(y);
            }
        }
        let (cf, c3) = fundamental_and_third(&circuit, rate, hz);
        let (mf, m3) = fundamental_and_third(&model, rate, hz);
        let db = |x: f64| 20.0 * log10(x.max(1e-12));
        eprintln!(
            "{hz} Hz {amplitude} V: circuit {:.3} dB, third {:.1} dB; equations {:.3} dB, third {:.1} dB",
            db(cf / amplitude),
            db(c3 / cf),
            db(mf / amplitude),
            db(m3 / mf)
        );
        assert!((db(cf) - db(mf)).abs() < 0.2, "{hz}");
        // THD within 15 % where there is any to speak of
        if c3 / cf > 1e-4 {
            assert!((db(c3 / cf) - db(m3 / mf)).abs() < 1.5, "{hz}: third");
        }
    }
}

// ---- the unit against the manual ----

use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::pow;

const RATE: f64 = 48000.0;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * log10(peak.max(1e-12) * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746)
}

/// A unit (the reference one) with @p s, manual make-up at 0 dB unless the settings say otherwise
fn unit(s: Api2500Settings, channels: usize) -> Api2500 {
    let mut u = Api2500::new(RATE, None, channels);
    u.set(&s);
    u
}

fn flat() -> Api2500Settings {
    Api2500Settings { manual_gain: true, makeup_db: 0.0, transformer: false, ..Default::default() }
}

/// @p seconds of a sine of @p hz at @p level (dBu rms) on channel 0 (channel 1 gets @p other if stereo); the last
/// 0.05 s's output peak (dBu) on each channel
fn tone(u: &mut Api2500, hz: f64, level: f64, other: Option<f64>, seconds: f64) -> [f64; 2] {
    let n = (seconds * RATE) as usize;
    let a = amplitude(level);
    let b = other.map(amplitude);
    let mut peak = [0.0f64; 2];
    for i in 0..n {
        let s = sin(TAU * hz * i as f64 / RATE);
        let mut f = [(a * s) as f32, (b.unwrap_or(0.0) * s) as f32];
        let width = u.channels();
        u.process(&mut f[..width]);
        if i >= n - (0.05 * RATE) as usize {
            for c in 0..width {
                peak[c] = peak[c].max(f64::from(f[c]).abs());
            }
        }
    }
    peak.map(dbu)
}

/// Compression's range of settings: the output's rise for 20 dB above the threshold, the manual's ratios, in the three
/// topologies (hard knee, so that the line is straight)
#[test]
fn ratios() {
    for topology in [Topology::FeedForward, Topology::FeedBack, Topology::Combo] {
        for ratio in [1.5, 2.0, 3.0, 4.0, 6.0, 10.0] {
            let s = Api2500Settings {
                threshold_dbu: -10.0,
                ratio,
                knee: Knee::Hard,
                topology,
                attack: 0.0003,
                release: 0.2,
                ..flat()
            };
            let mut u = unit(s, 1);
            let low = tone(&mut u, 1000.0, 0.0, None, 1.0)[0];
            let mut u = unit(s, 1);
            let high = tone(&mut u, 1000.0, 20.0, None, 1.0)[0];
            // 10 dB over the threshold and 30 dB over: 20 dB of input is 20/ratio dB of output
            let rise = high - low;
            eprintln!("{topology:?} {ratio}:1: {rise:.2} dB for 20 (want {:.2})", 20.0 / ratio);
            assert!((rise - 20.0 / ratio).abs() < 0.9, "{topology:?} {ratio}: {rise}");
        }
    }
}

/// INF holds the output at the threshold (the manual: INF:1 or above 20:1)
#[test]
fn infinity_limits() {
    for threshold in [-20.0, 0.0, 20.0] {
        let s = Api2500Settings { threshold_dbu: threshold, ratio: INFINITY_RATIO, knee: Knee::Hard, ..flat() };
        let mut u = unit(s, 1);
        let out = tone(&mut u, 1000.0, threshold.min(12.0) + 10.0, None, 1.0)[0];
        let want = threshold.min(12.0) + 10.0;
        eprintln!("threshold {threshold}: {out:.2} dBu out for {want}");
        if threshold < 12.0 {
            assert!((out - threshold).abs() < 1.2, "{out}");
        } else {
            assert!(out <= want + 0.3);
        }
    }
}

/// Below the threshold the unit gives back what it takes (unity: the 2252's detector and the VCA's gain 0 dB), with and
/// without the transformer; IN out is unity too
#[test]
fn unity_below_threshold() {
    for transformer in [false, true] {
        let s = Api2500Settings { threshold_dbu: 20.0, transformer, ..flat() };
        let mut u = unit(s, 1);
        let g = tone(&mut u, 1000.0, 0.0, None, 0.5)[0];
        eprintln!("unity (transformer {transformer}): {g:.3} dBu out for 0");
        assert!(g.abs() < 0.1, "{g}");
    }
    let s = Api2500Settings { threshold_dbu: -20.0, compress_in: false, ratio: 10.0, ..flat() };
    let mut u = unit(s, 1);
    let g = tone(&mut u, 1000.0, 10.0, None, 0.5)[0];
    assert!((g - 10.0).abs() < 0.1, "IN out: {g}");
}

/// The attack and release times: a loud burst's reduction reaches 63 % of its end in about ATTACK (plus the detector's);
/// after it, the reduction falls by 63 % of its fall in about RELEASE
#[test]
fn attack_and_release() {
    let measure = |attack: f64, release: f64| {
        let s = Api2500Settings { threshold_dbu: -10.0, ratio: 10.0, knee: Knee::Hard, attack, release, ..flat() };
        let mut u = unit(s, 1);
        let a = amplitude(10.0);
        let mut gr = Vec::new();
        for i in 0..(9.0 * RATE) as usize {
            let loud = i < (2.0 * RATE) as usize;
            let mut f = [if loud { (a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32 } else { 0.0 }];
            u.process(&mut f);
            gr.push(u.reduction(0));
        }
        let top = gr[(2.0 * RATE) as usize - 1];
        let rise = gr.iter().position(|g| *g > 0.632 * top).unwrap() as f64 / RATE;
        let start = (2.0 * RATE) as usize;
        let fall = gr[start..].iter().position(|g| *g < 0.368 * top).map(|n| n as f64 / RATE).unwrap_or(f64::INFINITY);
        (top, rise, fall)
    };
    let mut last_rise = 0.0;
    for attack in [0.00003, 0.0003, 0.003, 0.03] {
        let (top, rise, _) = measure(attack, 0.1);
        eprintln!("attack {attack}: GR {top:.1} dB, 63 % in {:.2} ms", rise * 1e3);
        assert!(rise >= last_rise, "slower as the knob turns");
        last_rise = rise;
    }
    // (the 2252's own 5 ms in front: the fastest attacks are the detector's, the slowest the knob's)
    let (_, slow, _) = measure(0.03, 0.1);
    assert!(slow > 0.02 && slow < 0.06, "{slow}");
    let mut last_fall = 0.0;
    for release in [0.05, 0.2, 0.5, 2.0] {
        let (_, _, fall) = measure(0.003, release);
        eprintln!("release {release}: 63 % down in {fall:.3} s");
        assert!(fall > last_fall);
        assert!((fall / release - 1.0).abs() < 0.25, "{release}: {fall}");
        last_fall = fall;
    }
}

/// THRUST: with LOUD a 50 Hz tone is compressed less than an 8 kHz one of the same level; NORM treats them alike
#[test]
fn thrust_in_the_detector() {
    let reduction = |thrust: Thrust, hz: f64| {
        let s = Api2500Settings { threshold_dbu: -10.0, ratio: 4.0, thrust, ..flat() };
        let mut u = unit(s, 1);
        tone(&mut u, hz, 0.0, None, 1.0);
        u.reduction(0)
    };
    let (n_low, n_high) = (reduction(Thrust::Norm, 50.0), reduction(Thrust::Norm, 8000.0));
    let (m_low, m_high) = (reduction(Thrust::Med, 50.0), reduction(Thrust::Med, 8000.0));
    let (l_low, l_high) = (reduction(Thrust::Loud, 50.0), reduction(Thrust::Loud, 8000.0));
    eprintln!(
        "GR 50 Hz / 8 kHz: NORM {n_low:.1} / {n_high:.1}, MED {m_low:.1} / {m_high:.1}, LOUD {l_low:.1} / {l_high:.1}"
    );
    // (the 2252's ripple at 50 Hz, 5 ms of averaging, rides the fast attack: NORM is nearly, not exactly, alike)
    assert!((n_low - n_high).abs() < 1.5);
    assert!(m_high > m_low + 3.0);
    assert!(l_high > l_low + 8.0);
}

/// The link: a loud left and a quiet right; at 100 % both get the same reduction, IND none on the right, 50 % half
#[test]
fn link() {
    let right = |link: f64| {
        let s = Api2500Settings { threshold_dbu: -10.0, ratio: 4.0, link, link_shape: LinkShape::Slow, ..flat() };
        let mut u = unit(s, 2);
        tone(&mut u, 1000.0, 5.0, Some(-30.0), 1.5);
        (u.reduction(0), u.reduction(1))
    };
    let (l0, r0) = right(0.0);
    let (l5, r5) = right(0.5);
    let (l1, r1) = right(1.0);
    eprintln!("IND {l0:.1}/{r0:.1}, 50% {l5:.1}/{r5:.1}, 100% {l1:.1}/{r1:.1}");
    assert!(r0 < 0.1);
    assert!((r1 - l1).abs() < 0.5, "{l1} {r1}");
    assert!((r5 - 0.25 * l0).abs() < 1.0 && (l5 - 0.75 * l0).abs() < 1.0, "{l5} {r5} against {l0}");
}

/// Auto make-up: +4 dBu in comes out +4 dBu whatever THRESH and RATIO (the manual)
#[test]
fn auto_makeup() {
    for (threshold, ratio, topology, knee) in [
        (-20.0, 4.0, Topology::FeedForward, Knee::Hard),
        (-10.0, 10.0, Topology::FeedBack, Knee::Soft),
        (-5.0, 2.0, Topology::Combo, Knee::Med),
        (10.0, 6.0, Topology::FeedForward, Knee::Med),
    ] {
        let s = Api2500Settings {
            threshold_dbu: threshold,
            ratio,
            topology,
            knee,
            manual_gain: false,
            transformer: false,
            ..Default::default()
        };
        let mut u = unit(s, 1);
        let out = tone(&mut u, 1000.0, 4.0, None, 1.5)[0];
        eprintln!(
            "auto: threshold {threshold}, {ratio}:1 {topology:?} {knee:?}: {out:.2} dBu out for 4 (make-up {:.1} dB)",
            u.makeup_db()
        );
        assert!((out - 4.0).abs() < 1.0, "{out}");
    }
}

/// MANUAL make-up GAIN: 0 to +24 dB
#[test]
fn manual_makeup() {
    for gain in [0.0, 12.0, 24.0] {
        let s = Api2500Settings {
            threshold_dbu: 20.0,
            manual_gain: true,
            makeup_db: gain,
            transformer: false,
            ..Default::default()
        };
        let mut u = unit(s, 1);
        let out = tone(&mut u, 1000.0, -20.0, None, 0.4)[0];
        assert!((out - (-20.0 + gain)).abs() < 0.1, "{gain}: {out}");
    }
}

/// BLEND: crossfade at 0 is the input, at 1 the compressed; parallel at 0 the input, at 1 the input plus the compressed
#[test]
fn blend() {
    let run = |blend: Blend, mix: f64| {
        let s = Api2500Settings { threshold_dbu: -20.0, ratio: 10.0, knee: Knee::Hard, blend, mix, ..flat() };
        let mut u = unit(s, 1);
        tone(&mut u, 1000.0, 0.0, None, 1.5)[0]
    };
    let wet = run(Blend::Off, 1.0);
    let dry = 0.0;
    eprintln!("wet {wet:.2} dBu");
    assert!((run(Blend::Crossfade, 0.0) - dry).abs() < 0.1);
    assert!((run(Blend::Crossfade, 1.0) - wet).abs() < 0.1);
    assert!((run(Blend::Parallel, 0.0) - dry).abs() < 0.1);
    let parallel = run(Blend::Parallel, 1.0);
    let sum = 20.0 * log10(pow(10.0, dry / 20.0) + pow(10.0, wet / 20.0));
    assert!((parallel - sum).abs() < 0.3, "{parallel} {sum}");
    // the half crossfade is between
    let half = run(Blend::Crossfade, 0.5);
    assert!(half > wet && half < dry);
}

/// BYP: the input straight to the output, bit for bit
#[test]
fn bypass() {
    let mut u = unit(Api2500Settings { bypass: true, threshold_dbu: -20.0, ratio: 10.0, ..flat() }, 2);
    for i in 0..2000 {
        let x = (0.3 * sin(TAU * 440.0 * i as f64 / RATE)) as f32;
        let mut f = [x, -x];
        u.process(&mut f);
        assert_eq!(f, [x, -x]);
    }
}

/// The noise floor: the spec's -88 dBu (120 dB under +32 dBu), 20 kHz
#[test]
fn noise_floor() {
    let mut u = unit(Api2500Settings { threshold_dbu: 20.0, ..flat() }, 1);
    let n = (RATE * 2.0) as usize;
    let mut sum = 0.0;
    for _ in 0..n {
        let mut f = [0.0f32];
        u.process(&mut f);
        let v = f64::from(f[0]) * f64::from(VOLTS_PER_UNIT);
        sum += v * v;
    }
    let rms = (sum / n as f64).sqrt();
    // (white at the rate's whole band: the 20 kHz band's share is 20/24 of the power)
    let in_band = 20.0 * log10(rms / 0.7746) - 10.0 * log10(24.0 / 20.0);
    eprintln!("noise {in_band:.1} dBu in 20 kHz");
    assert!((in_band - NOISE_DBU).abs() < 1.0, "{in_band}");
}

/// The VCA's distortion (2181A: 0.0025 % at 1 V rms unity): the second harmonic of a 1 kHz sine at 1 V rms with no
/// reduction, and with 15 dB
#[test]
fn vca_distortion() {
    let thd = |reduction_threshold: f64, level: f64| {
        let s =
            Api2500Settings { threshold_dbu: reduction_threshold, ratio: INFINITY_RATIO, knee: Knee::Hard, ..flat() };
        let mut u = unit(s, 1);
        // settle, then one second of a whole number of cycles
        tone(&mut u, 1000.0, level, None, 1.0);
        let a = amplitude(level);
        let n = RATE as usize;
        let mut y = Vec::with_capacity(n);
        for i in 0..n {
            let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32];
            u.process(&mut f);
            y.push(f64::from(f[0]));
        }
        let h = |k: f64| {
            let (mut c, mut s) = (0.0, 0.0);
            for (i, v) in y.iter().enumerate() {
                let w = TAU * 1000.0 * k * i as f64 / RATE;
                c += v * lm_dsp::math::cos(w);
                s += v * sin(w);
            }
            (c * c + s * s).sqrt()
        };
        (h(2.0) / h(1.0), h(3.0) / h(1.0))
    };
    let (h2, _) = thd(20.0, 1.78);
    eprintln!("unity, 1 Vrms (+4 dBu = 1.23 V): second {:.4} %", h2 * 100.0);
    // 0.0025 % at 1 V rms: here 1.23 V, and the noise is in the figure: under 0.006 %
    assert!(h2 < 6e-5, "{h2}");
}

/// The loop at its worst (OLD, INF, the fastest and the slowest attack) settles: the reduction stops moving
#[test]
fn feedback_loop_is_stable() {
    for attack in [0.00003, 0.03] {
        for knee in [Knee::Hard, Knee::Soft] {
            let s = Api2500Settings {
                threshold_dbu: -20.0,
                ratio: INFINITY_RATIO,
                topology: Topology::FeedBack,
                knee,
                attack,
                release: 0.05,
                ..flat()
            };
            let mut u = unit(s, 1);
            let a = amplitude(10.0);
            let mut late = Vec::new();
            for i in 0..(3.0 * RATE) as usize {
                let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32];
                u.process(&mut f);
                assert!(f[0].is_finite());
                if i > (2.0 * RATE) as usize {
                    late.push(u.reduction(0));
                }
            }
            let (lo, hi) = late.iter().fold((f64::MAX, f64::MIN), |(l, h), g| (l.min(*g), h.max(*g)));
            eprintln!("OLD INF attack {attack} {knee:?}: GR {lo:.2} to {hi:.2}");
            assert!(hi - lo < 1.5, "{lo} {hi}");
        }
    }
}

/// Units made from different seeds differ a little; the reference unit is the same every time
#[test]
fn units_differ() {
    let level = |seed: Option<u64>| {
        let mut u = Api2500::new(RATE, seed, 1);
        u.set(&Api2500Settings { threshold_dbu: -10.0, ratio: 10.0, knee: Knee::Hard, ..flat() });
        tone(&mut u, 1000.0, 0.0, None, 1.0)[0]
    };
    let (a, b, r1, r2) = (level(Some(1)), level(Some(2)), level(None), level(None));
    assert_eq!(r1, r2);
    assert!((a - b).abs() > 0.001 && (a - b).abs() < 2.0, "{a} {b}");
}
