//! Makes `src/analog/fairchild670_fit.rs` from the reference circuits (not a test: `LM_FIT=1 cargo test --release
//! --test fairchild670_fit -- --ignored --nocapture`): the responses (the input to the 6386s' grids, their plates to
//! the line, the sidechain's front and back) fitted as sections, the push-pull's map by control, the 12AX7s' transfer
//! by DC THRESHOLD, AC THRESHOLD's gain; then (`LM_FIT=2`) the sidechain's gain, the bridge's source resistance and
//! the drive's swing calibrated in the loop against the circuit, and (`LM_FIT=4`) DC THRESHOLD's gain.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::fairchild670::{
    CONTROL_POINTS, DC_FACTORY, DC_POINTS, FINE, Fairchild670, Fairchild670Circuit, Fairchild670Settings, LOWS,
    PUSH_PULL_POINTS, T101_TURNS, T102_HENRIES, T102_LOAD, TRANSFER_POINTS, input_network_with, reference, side_band,
};
use lm_dsp::analog::fairchild670_fit as current;
use lm_dsp::analog::network::NetworkFilter;
use lm_dsp::analog::sections::{Bounds, Section, fit_bounded};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{exp, log, log10, pow, sin};

/// The fits' rate: the references' (FINE times 48 kHz: the analog responses in the band)
const FIT_RATE: f64 = FINE * 48000.0;

/// 20 Hz to 40 kHz (T101's network is fitted over all the equations play at twice the rate; the sections over the
/// audio band)
fn frequencies() -> Vec<f64> {
    (0..56).map(|k| 20.0 * pow(2000.0, k as f64 / 55.0)).collect()
}

fn db(c: &(f64, f64)) -> f64 {
    10.0 * log10(c.0 * c.0 + c.1 * c.1)
}

/// Sections whose roots all stay in the band (frequencies to 18 kHz, Qs from 0.5): the same response at every rate
fn fit_n(f: &[f64], target: &[f64], n: usize, rate: f64) -> (Vec<Section>, f64) {
    let level = target.iter().sum::<f64>() / target.len() as f64;
    let mut guesses = vec![Section::FLAT; n];
    guesses[0].gain_db = level;
    fit_bounded(f, target, &guesses, rate, Bounds { highest: 18000.0, lowest_q: 0.5 })
}

fn amplitude(dbu: f64) -> f64 {
    0.7746 * std::f64::consts::SQRT_2 * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * log10(peak.max(1e-9) * f64::from(VOLTS_PER_UNIT) / std::f64::consts::SQRT_2 / 0.7746)
}

/// Either engine, alike
trait Unit {
    fn process(&mut self, frame: &mut [f32]);
}

impl Unit for Fairchild670 {
    fn process(&mut self, frame: &mut [f32]) {
        Fairchild670::process(self, frame);
    }
}

impl Unit for Fairchild670Circuit {
    fn process(&mut self, frame: &mut [f32]) {
        Fairchild670Circuit::process(self, frame);
    }
}

fn unit(circuit: bool, s: &Fairchild670Settings, cal: Option<[f64; 6]>) -> Box<dyn Unit> {
    unit_with(circuit, s, cal, None)
}

fn unit_with(circuit: bool, s: &Fairchild670Settings, cal: Option<[f64; 6]>, dc: Option<f64>) -> Box<dyn Unit> {
    let mut u: Box<dyn Unit> = if circuit {
        let mut u = Fairchild670Circuit::new(48000.0, None, 1);
        u.set(s);
        Box::new(u)
    } else {
        let mut u = Fairchild670::new(48000.0, None, 1);
        u.set(s);
        if let Some(c) = cal {
            u.calibrate(c);
        }
        if let Some(g) = dc {
            u.calibrate_dc(g);
        }
        Box::new(u)
    };
    // (the circuit's operating point after its settings)
    for i in 0..24000 {
        let mut x = [(amplitude(-40.0) * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0)) as f32];
        u.process(&mut x);
    }
    u
}

/// The output's level (dBu) every 20 ms along @p levels (dBu, each @p seconds)
fn course(u: &mut dyn Unit, levels: &[f64], seconds: f64) -> Vec<f64> {
    course_at(u, levels, seconds, 1000.0)
}

/// [`course`] with a tone at @p hz (negative: the plugins' test material at -@p hz, a sawtooth with a sine on its
/// third harmonic, its peak about the level's)
fn course_at(u: &mut dyn Unit, levels: &[f64], seconds: f64, hz: f64) -> Vec<f64> {
    let wave = |t: f64| -> f64 {
        if hz > 0.0 {
            sin(2.0 * std::f64::consts::PI * hz * t)
        } else {
            let f = -hz;
            0.6 * (2.0 * (t * f).fract() - 1.0) + 0.4 * sin(2.0 * std::f64::consts::PI * 3.0 * f * t)
        }
    };
    let mut out = Vec::new();
    let mut peak = 0.0f32;
    let mut t = 0usize;
    for l in levels {
        let a = amplitude(*l);
        for _ in 0..(seconds * 48000.0) as usize {
            let mut x = [(a * wave(t as f64 / 48000.0)) as f32];
            t += 1;
            u.process(&mut x);
            peak = peak.max(x[0].abs());
            if t.is_multiple_of(960) {
                out.push(dbu(f64::from(peak)));
                peak = 0.0;
            }
        }
    }
    out
}

/// The cases the calibration compares: upward sweeps at DC THRESHOLDs (time constant 1, the fastest release) and AC
/// THRESHOLD half way, a burst with its release at the factory's (time constant 2), sweeps of a bass tone, and a sawtooth's
fn cases() -> Vec<(Fairchild670Settings, Vec<f64>, f64, f64)> {
    let mut v = Vec::new();
    for dc in [0.1, DC_FACTORY, 0.7, 0.9] {
        let s = Fairchild670Settings { dc_threshold: [dc; 2], time_constant: [1; 2], ..Default::default() };
        v.push((s, vec![-10.0, -5.0, 0.0, 5.0, 10.0, 15.0, 20.0, 25.0], 0.4, 1000.0));
    }
    let s = Fairchild670Settings {
        ac_threshold: [0.5; 2],
        input_db: [6.0; 2],
        time_constant: [1; 2],
        ..Default::default()
    };
    v.push((s, vec![-10.0, -5.0, 0.0, 5.0, 10.0, 15.0, 20.0, 25.0], 0.4, 1000.0));
    let s = Fairchild670Settings { time_constant: [2; 2], ..Default::default() };
    v.push((s, vec![-10.0, 17.0, 17.0, -13.0, -13.0, -13.0], 0.25, 1000.0));
    // the bass: the attack works inside each cycle (the factory's, and DC THRESHOLD 0.1 at the fastest release)
    for (dc, time) in [(DC_FACTORY, 3), (0.1, 1)] {
        let s = Fairchild670Settings { dc_threshold: [dc; 2], time_constant: [time; 2], ..Default::default() };
        v.push((s, vec![-10.0, 0.0, 5.0, 10.0, 15.0, 20.0], 0.4, 110.0));
    }
    // the strip's hottest drive: INPUT at 0 dB, the 12 dB over the factory's, up to +22 dBu
    let s = Fairchild670Settings { input_db: [0.0; 2], dc_threshold: [0.34; 2], time_constant: [3; 2], ..Default::default() };
    v.push((s, vec![-6.0, 0.0, 4.0, 10.0, 16.0, 19.0, 22.0], 0.5, 1000.0));
    // the plugins' test material (its edges: narrow peaks for the bridge), at the factory's
    v.push((Fairchild670Settings::default(), vec![7.0, 13.0, 16.0], 0.5, -110.0));
    v
}

fn run_cases(circuit: bool, cal: Option<[f64; 6]>) -> Vec<Vec<f64>> {
    std::thread::scope(|scope| {
        let h: Vec<_> = cases()
            .into_iter()
            .map(|(s, levels, seconds, hz)| {
                scope.spawn(move || course_at(&mut *unit(circuit, &s, cal), &levels, seconds, hz))
            })
            .collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[test]
#[ignore]
fn make() {
    if std::env::var("LM_FIT").as_deref() != Ok("1") {
        return;
    }
    let f = frequencies();
    let r = reference(&f);
    let band = f.iter().filter(|hz| **hz <= 20000.0).count();
    let k = f.iter().position(|hz| (*hz - 1000.0).abs() < 100.0).unwrap_or(f.len() / 2);
    // The capacitance across the grids: T101's resonance where the circuit's (its own 100 pF and the 6386s')
    let measured: Vec<f64> = r.grids.iter().map(db).collect();
    let error = |farads: f64| -> f64 {
        let mut nf = NetworkFilter::new(FIT_RATE);
        nf.set(&input_network_with(0.0, farads));
        f.iter()
            .zip(&measured)
            .map(|(hz, m)| {
                let d = 20.0 * log10(nf.magnitude(*hz) * T101_TURNS) - m;
                d * d
            })
            .sum::<f64>()
            / f.len() as f64
    };
    let (mut a, mut b) = (log(50e-12), log(1e-9));
    let phi = 0.618_034;
    for _ in 0..40 {
        let (c, d) = (b - phi * (b - a), a + phi * (b - a));
        if error(exp(c)) < error(exp(d)) { b = d } else { a = c }
    }
    let farads = exp(0.5 * (a + b));
    let e1 = error(farads).sqrt();
    eprintln!("grids: {:.1} pF across, rms {e1:.3} dB", farads * 1e12);
    // T102's lows by control: a first order corner at rest (the plates' low resistance holds them up), and at each
    // control the corner that the rest's response times (s + rest) / (s + corner) best follows
    let norm = |row: &[f64]| -> Vec<f64> { row.iter().map(|v| v / row[LOWS.len() - 1]).collect() };
    let hp = |f: f64, c: f64| f / (f * f + c * c).sqrt() * (1000.0f64 * 1000.0 + c * c).sqrt() / 1000.0;
    let rest = norm(&r.lows[0]);
    let search = |err: &dyn Fn(f64) -> f64| -> f64 {
        let (mut a, mut b) = (log(0.5), log(2000.0));
        for _ in 0..60 {
            let (c, d) = (b - 0.618_034 * (b - a), a + 0.618_034 * (b - a));
            if err(exp(c)) < err(exp(d)) { b = d } else { a = c }
        }
        exp(0.5 * (a + b))
    };
    let lows_n = LOWS.len() - 1;
    let rest_corner = search(&|c: f64| {
        (0..lows_n)
            .map(|i| {
                let d = 20.0 * log10(hp(LOWS[i], c) / rest[i]);
                d * d
            })
            .sum::<f64>()
    });
    let corners: Vec<f64> = r
        .lows
        .iter()
        .map(|row| {
            let n = norm(row);
            search(&|c: f64| {
                (0..lows_n)
                    .map(|i| {
                        let shelf = hp(LOWS[i], c) / hp(LOWS[i], rest_corner);
                        {
                            let d = 20.0 * log10(rest[i] * shelf / n[i]);
                            d * d
                        }
                    })
                    .sum::<f64>()
            })
        })
        .collect();
    // The halves' plates' conductance (on the line's side) by control: what the corner asks beyond the loads (past
    // the cutoff, where the linearized tubes carry nothing, none)
    let conductance: Vec<f64> = corners
        .iter()
        .zip(&r.lows)
        .map(|(c, row)| {
            if row[lows_n] < 0.01 * r.lows[0][lows_n] {
                0.0
            } else {
                (1.0 / (2.0 * std::f64::consts::PI * c * T102_HENRIES) - T102_LOAD).max(0.0)
            }
        })
        .collect();
    eprintln!(
        "T102's lows: rest corner {rest_corner:.1} Hz; by control {:.1?}; the plates' conductance up to {:.2e} S",
        corners.iter().step_by(5).collect::<Vec<_>>(),
        conductance.iter().step_by(5).fold(0.0f64, |a, b| a.max(*b))
    );
    // (the line's shape: its level is the push-pull's map's, at 1 kHz)
    // (the line over the grids' swing to the cathodes: the cathodes' loop plays as its own equations)
    let line: Vec<f64> =
        r.audio.iter().zip(&r.grids).zip(&r.cathodes).map(|((a, g), k)| db(a) - db(&(g.0 - k.0, g.1 - k.1))).collect();
    // (T102's lows at rest divided out: they play as its inductance with the plates' conductance)
    let line: Vec<f64> = line.iter().zip(&f).map(|(l, hz)| l - 20.0 * log10(hp(*hz, rest_corner))).collect();
    let at = line[k];
    // (the audio band: above it the sections must not invent; the front's band's lowpass divided out)
    let (line, e2) = fit_n(&f[..band], &line[..band].iter().map(|l| l - at).collect::<Vec<_>>(), 3, FIT_RATE);
    let lowpass = side_band(FIT_RATE);
    let band_db = |hz: f64| -> f64 { lowpass.iter().map(|b| 20.0 * log10(b.magnitude(hz, FIT_RATE))).sum() };
    let front: Vec<f64> = r.front[..band].iter().zip(&f).map(|(c, hz)| db(c) - band_db(*hz)).collect();
    let (front, e3) = fit_n(&f[..band], &front, 3, FIT_RATE);
    let back: Vec<f64> = r.back[..band].iter().map(db).collect();
    let (back, e4) = fit_n(&f[..band], &back, 3, FIT_RATE);
    eprintln!("fits rms: line {e2:.3}, front {e3:.3}, back {e4:.3} dB");
    // The transfer, its magnitude made monotonic
    let transfer: Vec<Vec<Vec<f64>>> = r
        .transfer
        .iter()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    let mut m = 0.0f64;
                    row.iter()
                        .map(|v| {
                            m = m.max(-v);
                            -m
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let write = |s: &Section| {
        format!(
            "Section {{ gain_db: {:.5}, fz: {:.4}, qz: {:.6}, fp: {:.4}, qp: {:.6} }}",
            s.gain_db, s.fz, s.qz, s.fp, s.qp
        )
    };
    let list = |v: &[Section]| format!("[{}]", v.iter().map(write).collect::<Vec<_>>().join(", "));
    let table = |rows: &[Vec<f64>]| -> String {
        rows.iter()
            .map(|row| {
                format!(
                    "    [\n{}    ],\n",
                    row.chunks(10)
                        .map(|c| format!(
                            "        {},\n",
                            c.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(", ")
                        ))
                        .collect::<String>()
                )
            })
            .collect()
    };
    let cal = [
        current::SIDECHAIN_GAIN,
        current::BRIDGE_OHMS,
        current::DRIVE_SWING,
        current::DRIVE_ORDER,
        current::GRID_VOLTS,
        current::BRIDGE_AMPS,
    ];
    let mut text = String::new();
    text += "//! The Fairchild 670's equations' measured parts, from its reference circuits (made by `tests/fairchild670_fit.rs`\n";
    text += "//! with `LM_FIT=1`, calibrated with `LM_FIT=2`: do not edit).\n#![allow(clippy::unreadable_literal, clippy::approx_constant)]\n\n";
    text += "use super::fairchild670::{AC_POINTS, AC_ROWS, CONTROL_POINTS, DC_POINTS, PUSH_PULL_POINTS, TRANSFER_POINTS};\nuse super::sections::Section;\n\n";
    text += &format!(
        "/// The capacitance across the 6386s' grids (F): the netlist's 100 pF and the tubes', where T101's resonance falls\npub const GRIDS_FARADS: f64 = {farads:.6e};\n"
    );
    text += &format!(
        "/// The plates to the line (T102), its shape (its level the push-pull's)\npub static LINE: [Section; 3] = {};\n",
        list(&line)
    );
    text += &format!(
        "/// The sidechain's front: the output to the 12AX7s' grids, AC THRESHOLD fully clockwise, at twice 48 kHz\npub static FRONT: [Section; 3] = {};\n",
        list(&front)
    );
    text += &format!(
        "/// The back: the 12AX7s' plates to the bridge's input (12BH7s, 6973s, T104), at twice 48 kHz\npub static BACK: [Section; 3] = {};\n",
        list(&back)
    );
    text += &format!(
        "/// The push-pull's map: the line's volts for the grids' differential (0 to `PUSH_PULL_SPAN`), by control (0 to\n/// `CONTROL_POINTS` steps below the ZERO bias)\npub static PUSH_PULL: [[f64; PUSH_PULL_POINTS]; CONTROL_POINTS] = [\n{}];\n",
        table(&r.push_pull)
    );
    text += &format!(
        "/// A half's plate current (mA) at each control\npub static PLATES: [f64; CONTROL_POINTS] = [{}];\n",
        r.plates.iter().map(|x| format!("{x:.4}")).collect::<Vec<_>>().join(", ")
    );
    text += &format!(
        "/// AC THRESHOLD's gain by rotation\npub static AC: [f64; AC_POINTS] = [{}];\n",
        r.ac.iter().map(|x| format!("{x:.5}")).collect::<Vec<_>>().join(", ")
    );
    text += &format!(
        "/// The 12AX7s' transfer: their plates' differential at a tone's peak for the grids' unloaded differential (0 to\n/// `TRANSFER_SPAN`), by AC THRESHOLD and DC THRESHOLD\npub static TRANSFER: [[[f64; TRANSFER_POINTS]; DC_POINTS]; AC_ROWS] = [\n{}];\n",
        transfer.iter().map(|rows| format!("[\n{}],\n", table(rows))).collect::<String>()
    );
    text += &format!(
        "/// The 6386s' halves' plates' conductance (S, on T102's line side) by control: it holds T102's lows up\npub static CONDUCTANCE: [f64; CONTROL_POINTS] = [{}];\n",
        conductance.iter().map(|x| format!("{x:.6e}")).collect::<Vec<_>>().join(", ")
    );
    text += &format!(
        "/// The line's volts per ampere of the 6386s' halves' differential current (T102 and its loads, at 1 kHz)\npub const LINE_PER_AMP: f64 = {:.3};\n",
        r.line_per_amp
    );
    text += &format!(
        "/// The audio path's gain at rest (1 kHz, INPUT at 0 dB): the meter's zero\npub const REST_GAIN: f64 = {:.6};\n",
        r.rest_gain
    );
    text += &format!(
        "/// Calibrated in the loop against the circuit: the sidechain's gain, the bridge's source resistance, the drive's\n/// swing and order (the 6973s' and T104's, loaded by the bridge), the 12BH7s' grids' conduction (V), the current the\n/// 6973s can give the bridge (A)\npub const SIDECHAIN_GAIN: f64 = {:.5};\npub const BRIDGE_OHMS: f64 = {:.2};\npub const DRIVE_SWING: f64 = {:.3};\npub const DRIVE_ORDER: f64 = {:.3};\npub const GRID_VOLTS: f64 = {:.4};\npub const BRIDGE_AMPS: f64 = {:.5};\n",
        cal[0], cal[1], cal[2], cal[3], cal[4], cal[5]
    );
    text += &format!(
        "/// DC THRESHOLD's gain on the sidechain every twentieth of its travel, calibrated settled against the circuit\npub static DC_GAIN: [f64; 21] = [{}];\n",
        current::DC_GAIN.iter().map(|x| format!("{x:.5}")).collect::<Vec<_>>().join(", ")
    );
    let _ = (CONTROL_POINTS, DC_POINTS, PUSH_PULL_POINTS, TRANSFER_POINTS);
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/fairchild670_fit.rs"), text).unwrap();
    eprintln!("written");
}

/// The loop's calibration (`LM_FIT=2`, after `make`): the sidechain's gain, the bridge's source resistance and the
/// drive's swing and order against the circuit's output along the cases
#[test]
#[ignore]
fn calibrate() {
    if std::env::var("LM_FIT").as_deref() != Ok("2") {
        return;
    }
    let reference = run_cases(true, None);
    for r in &reference {
        eprintln!("circuit: {:.1?}", r.iter().step_by(5).collect::<Vec<_>>());
    }
    let decode = |v: &[f64; 6]| {
        [
            exp(v[0]),
            exp(v[1]),
            exp(v[2]),
            v[3].clamp(1.0, 12.0),
            exp(v[4]).clamp(0.1, 200.0),
            exp(v[5]).clamp(1e-4, 1.0),
        ]
    };
    let error = |v: &[f64; 6]| -> f64 {
        let got = run_cases(false, Some(decode(v)));
        let mut e = 0.0;
        let mut n = 0;
        for (g, r) in got.iter().zip(&reference) {
            for (a, b) in g.iter().zip(r).skip(1) {
                e += (a - b) * (a - b);
                n += 1;
            }
        }
        e / f64::from(n)
    };
    let start = [
        log(current::SIDECHAIN_GAIN),
        log(current::BRIDGE_OHMS),
        log(current::DRIVE_SWING),
        current::DRIVE_ORDER,
        log(current::GRID_VOLTS),
        log(current::BRIDGE_AMPS),
    ];
    let steps = [0.2, 0.5, 0.3, 1.5, 0.5, 0.7];
    let mut simplex: Vec<([f64; 6], f64)> = (0..7)
        .map(|i| {
            let mut v = start;
            if i > 0 {
                v[i - 1] += steps[i - 1];
            }
            let e = error(&v);
            (v, e)
        })
        .collect();
    for it in 0..160 {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        if it % 20 == 0 {
            eprintln!("{it}: rms {:.3} dB at {:.4?}", simplex[0].1.sqrt(), decode(&simplex[0].0));
        }
        let mut c = [0.0; 6];
        for (v, _) in &simplex[..6] {
            for k in 0..6 {
                c[k] += v[k] / 6.0;
            }
        }
        let w = simplex[6].0;
        let at = |t: f64| -> [f64; 6] { core::array::from_fn(|k| c[k] + t * (w[k] - c[k])) };
        let r = at(-1.0);
        let fr = error(&r);
        if fr < simplex[0].1 {
            let e = at(-2.0);
            let fe = error(&e);
            simplex[6] = if fe < fr { (e, fe) } else { (r, fr) };
        } else if fr < simplex[5].1 {
            simplex[6] = (r, fr);
        } else {
            let k = at(0.5);
            let fk = error(&k);
            if fk < simplex[6].1 {
                simplex[6] = (k, fk);
            } else {
                let b = simplex[0].0;
                for (v, f) in simplex.iter_mut().skip(1) {
                    for j in 0..6 {
                        v[j] = b[j] + 0.5 * (v[j] - b[j]);
                    }
                    *f = error(v);
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    let cal = decode(&simplex[0].0);
    let got = run_cases(false, Some(cal));
    for (g, r) in got.iter().zip(&reference) {
        let worst = g.iter().zip(r).skip(1).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        eprintln!("equations: {:.1?} (worst {worst:.2} dB)", g.iter().step_by(5).collect::<Vec<_>>());
    }
    eprintln!("calibration {cal:.4?}, rms {:.3} dB", simplex[0].1.sqrt());
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/fairchild670_fit.rs");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = String::new();
    for line in text.lines() {
        let line = if line.starts_with("pub const SIDECHAIN_GAIN") {
            format!("pub const SIDECHAIN_GAIN: f64 = {:.5};", cal[0])
        } else if line.starts_with("pub const BRIDGE_OHMS") {
            format!("pub const BRIDGE_OHMS: f64 = {:.2};", cal[1])
        } else if line.starts_with("pub const DRIVE_SWING") {
            format!("pub const DRIVE_SWING: f64 = {:.3};", cal[2])
        } else if line.starts_with("pub const DRIVE_ORDER") {
            format!("pub const DRIVE_ORDER: f64 = {:.3};", cal[3])
        } else if line.starts_with("pub const GRID_VOLTS") {
            format!("pub const GRID_VOLTS: f64 = {:.4};", cal[4])
        } else if line.starts_with("pub const BRIDGE_AMPS") {
            format!("pub const BRIDGE_AMPS: f64 = {:.5};", cal[5])
        } else {
            line.to_string()
        };
        out += &line;
        out += "\n";
    }
    std::fs::write(path, out).unwrap();
}

/// Prints the cases, both engines (`LM_FIT=3`)
#[test]
#[ignore]
fn compare() {
    if std::env::var("LM_FIT").as_deref() != Ok("3") {
        return;
    }
    let a = run_cases(true, None);
    let b = run_cases(false, None);
    for (a, b) in a.iter().zip(&b) {
        eprintln!("circuit   {:.1?}", a.iter().step_by(5).collect::<Vec<_>>());
        eprintln!("equations {:.1?}", b.iter().step_by(5).collect::<Vec<_>>());
    }
}

/// DC THRESHOLD's gains (`LM_FIT=4`, after `calibrate`): at each twentieth of its travel, the settled levels of an upward
/// sweep (time constant 1) against the circuit's, the rest of the calibration held
#[test]
#[ignore]
fn thresholds() {
    if std::env::var("LM_FIT").as_deref() != Ok("4") {
        return;
    }
    let levels = vec![-10.0, -5.0, 0.0, 5.0, 10.0, 15.0, 20.0, 25.0];
    let gains: Vec<f64> = std::thread::scope(|scope| {
        let h: Vec<_> = (0..21)
            .map(|k| {
                let levels = levels.clone();
                scope.spawn(move || {
                    let s = Fairchild670Settings {
                        dc_threshold: [k as f64 / 20.0; 2],
                        time_constant: [1; 2],
                        ..Default::default()
                    };
                    // (the settled windows: each level's last four)
                    let settled = |c: &[f64]| -> Vec<f64> { c.chunks(20).flat_map(|w| w[16..].to_vec()).collect() };
                    let target = settled(&course(&mut *unit(true, &s, None), &levels, 0.4));
                    let error = |g: f64| -> f64 {
                        let got = settled(&course(&mut *unit_with(false, &s, None, Some(g)), &levels, 0.4));
                        got.iter().zip(&target).map(|(a, b)| (a - b) * (a - b)).sum::<f64>() / got.len() as f64
                    };
                    let (mut a, mut b) = (-0.7f64, 0.7f64);
                    let phi = 0.618_034;
                    for _ in 0..22 {
                        let (c, d) = (b - phi * (b - a), a + phi * (b - a));
                        if error(exp(c)) < error(exp(d)) { b = d } else { a = c }
                    }
                    let g = exp(0.5 * (a + b));
                    eprintln!("DC THRESHOLD {}: gain {g:.4}, rms {:.3} dB", k as f64 / 20.0, error(g).sqrt());
                    g
                })
            })
            .collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/fairchild670_fit.rs");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with("pub static DC_GAIN") {
            out += &format!(
                "pub static DC_GAIN: [f64; 21] = [{}];\n",
                gains.iter().map(|g| format!("{g:.5}")).collect::<Vec<_>>().join(", ")
            );
        } else {
            out += line;
            out += "\n";
        }
    }
    std::fs::write(path, out).unwrap();
}
