//! The RCA BA-6A against what RCA published (the 54 dB of the figure's caption, the 0.6 ms attack of SINGLE and the two
//! seconds of DUAL's recovery on sustained peaks) and what the circuit does where RCA says nothing, and the
//! equations (what plays) against the netlist (`spice/rca-ba6a.cir`). Levels in dBu (dBm in 600 ohms).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::rca_ba6a::{Mode, RcaBa6a, RcaBa6aCircuit, RcaBa6aSettings};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * 10f64.powf(dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * (peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746).log10()
}

enum Unit {
    Eq(RcaBa6a),
    Circuit(RcaBa6aCircuit),
}

impl Unit {
    fn new(circuit: bool, s: RcaBa6aSettings) -> Self {
        if circuit {
            let mut u = RcaBa6aCircuit::new(RATE, 1);
            u.set(&s);
            Self::Circuit(u)
        } else {
            let mut u = RcaBa6a::new(RATE, 1);
            u.set(&s);
            Self::Eq(u)
        }
    }

    fn process(&mut self, x: &mut [f32]) {
        match self {
            Self::Eq(u) => u.process(x),
            Self::Circuit(u) => u.process(x),
        }
    }

    fn reduction(&self) -> f64 {
        match self {
            Self::Eq(u) => u.reduction(0),
            Self::Circuit(u) => u.reduction(0),
        }
    }
}

fn settings(input: f64, mode: Mode, bias: f64) -> RcaBa6aSettings {
    RcaBa6aSettings { input, output: 1.0, mode, bias }
}

/// A tone's result after @p seconds: output level (dBu), THD (%), the meter (dB)
fn tone(u: &mut Unit, hz: f64, level: f64, seconds: f64) -> (f64, f64, f64) {
    let a = amplitude(level);
    let n = (seconds * RATE) as usize;
    let window = ((0.2 * RATE) as usize).max((RATE / hz * (hz * 0.05).ceil()) as usize).min(n / 2);
    let mut y = Vec::with_capacity(window);
    for i in 0..n {
        let mut f = [(a * (TAU * hz * i as f64 / RATE).sin()) as f32];
        u.process(&mut f);
        if i >= n - window {
            y.push((i, f64::from(f[0])));
        }
    }
    let component = |h: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for &(i, v) in &y {
            let ph = TAU * hz * h * i as f64 / RATE;
            s += v * ph.sin();
            c += v * ph.cos();
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let fund = component(1.0);
    let harmonics: f64 = (2..=6).filter(|h| hz * f64::from(*h) < 20000.0).map(|h| component(f64::from(h)).powi(2)).sum();
    (dbu(fund), 100.0 * harmonics.sqrt() / fund, u.reduction())
}

#[test]
fn maximum_gain_is_the_figure_s_54_db() {
    for circuit in [false, true] {
        let mut u = Unit::new(circuit, settings(1.0, Mode::Single, 0.17));
        let (out, ..) = tone(&mut u, 1000.0, -60.0, 1.0);
        let gain = out + 60.0;
        eprintln!("rca-ba6a gain (circuit {circuit}): {gain:.2} dB");
        assert!((52.5..55.5).contains(&gain), "{gain}");
    }
}

#[test]
fn response_is_flat_in_the_band() {
    let mut u = Unit::new(false, settings(1.0, Mode::Single, 0.17));
    let (reference, ..) = tone(&mut u, 1000.0, -60.0, 1.0);
    for hz in [50.0, 100.0, 5000.0, 10000.0, 15000.0] {
        let mut u = Unit::new(false, settings(1.0, Mode::Single, 0.17));
        let (out, ..) = tone(&mut u, hz, -60.0, 1.0);
        eprintln!("rca-ba6a {hz} Hz: {:+.2} dB", out - reference);
        assert!((out - reference).abs() < 2.0, "{hz}: {}", out - reference);
    }
}

/// The output level against the input's, both units
fn curve(bias: f64, level: f64) -> [(f64, f64); 2] {
    [false, true].map(|circuit| {
        let mut u = Unit::new(circuit, settings(1.0, Mode::Single, bias));
        let (out, _, gr) = tone(&mut u, 1000.0, level, 1.0);
        (out, gr)
    })
}

#[test]
fn it_limits() {
    for k in 0..2 {
        // well past the knee, 10 dB more input gives at most a few dB more output (a limiter: the program's research
        // says about 10:1; the circuit's remote cutoff gives what it gives)
        let a = curve(0.17, -30.0)[k];
        let b = curve(0.17, -20.0)[k];
        eprintln!("rca-ba6a (circuit {k}): {:.1} dBu out at -30, {:.1} at -20 (GR {:.1} and {:.1})", a.0, b.0, a.1, b.1);
        assert!(b.0 - a.0 < 3.0, "{} {}", a.0, b.0);
        assert!(b.1 > a.1 + 5.0);
        // below the knee it is linear
        let low = curve(0.17, -70.0)[k];
        assert!(low.1 < 0.3, "{low:?}");
    }
}

/// A burst for @p burst seconds, then quiet: (the seconds to 63 % of the reduction, the seconds after the burst to fall
/// to 37 % of it)
fn attack_release(mode: Mode, burst: f64) -> (f64, f64, f64) {
    let mut u = RcaBa6a::new(RATE, 1);
    u.set(&settings(1.0, mode, 0.17));
    let total = ((burst + 6.0) * RATE) as usize;
    let mut gr = Vec::with_capacity(total);
    for i in 0..total {
        let t = i as f64 / RATE;
        let level = if t < burst { -20.0 } else { -70.0 };
        let mut x = [(amplitude(level) * (TAU * 1000.0 * t).sin()) as f32];
        u.process(&mut x);
        gr.push(u.reduction(0));
    }
    let at = (burst * RATE) as usize - 1;
    let full = gr[at];
    let attack = gr.iter().position(|g| *g >= 0.63 * full).unwrap() as f64 / RATE;
    let fall = gr[at..].iter().position(|g| *g <= 0.37 * full).unwrap() as f64 / RATE;
    (full, attack, fall)
}

#[test]
fn attack_and_recovery() {
    // RCA: SINGLE's attack 0.6 ms; DUAL lengthens the recovery to about two seconds on sustained peaks
    let (full, attack, single) = attack_release(Mode::Single, 1.0);
    let (_, _, dual) = attack_release(Mode::Dual, 5.0);
    eprintln!("rca-ba6a: {full:.1} dB, attack {:.2} ms, recovery SINGLE {single:.2} s, DUAL {dual:.2} s", attack * 1e3);
    assert!(attack < 0.002, "{attack}");
    assert!((0.15..0.7).contains(&single), "{single}");
    assert!((1.0..3.5).contains(&dual), "{dual}");
    assert!(dual > 3.0 * single);
}

#[test]
fn distortion_stays_low() {
    for hz in [100.0, 1000.0, 5000.0] {
        let mut u = Unit::new(false, settings(1.0, Mode::Single, 0.17));
        let (out, thd, gr) = tone(&mut u, hz, -35.0, 1.5);
        eprintln!("rca-ba6a: {hz} Hz out {out:+.1} dBu, {gr:.1} dB, THD {thd:.3} %");
        assert!(thd < 2.0, "{hz}: {thd}");
    }
}

#[test]
fn equations_match_the_circuit() {
    let mut worst: f64 = 0.0;
    for (input, bias, mode) in [(1.0, 0.17, Mode::Single), (0.9, 0.17, Mode::Dual), (1.0, 0.3, Mode::Single)] {
        for level in [-60.0, -40.0, -30.0, -20.0] {
            let mut r = [(0.0, 0.0, 0.0); 2];
            for (k, circuit) in [false, true].into_iter().enumerate() {
                let mut u = Unit::new(circuit, settings(input, mode, bias));
                r[k] = tone(&mut u, 1000.0, level, 1.0);
            }
            let d = r[0].0 - r[1].0;
            eprintln!(
                "rca-ba6a A/B input {input} bias {bias} {mode:?} in {level:+.0}: eq {:+.2} dBu GR {:.1} THD {:.2} | circuit {:+.2} GR {:.1} THD {:.2} | {d:+.2} dB",
                r[0].0, r[0].2, r[0].1, r[1].0, r[1].2, r[1].1
            );
            worst = worst.max(d.abs());
        }
    }
    eprintln!("rca-ba6a A/B: level within {worst:.2} dB");
    assert!(worst < 3.0, "{worst}");
}
