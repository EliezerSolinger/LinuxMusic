//! Makes `src/analog/bd2_fit.rs` from the reference circuit's engine (not a test: `LM_FIT=1 cargo test --release --test
//! bd2_fit -- --ignored --nocapture`): the PNP's static currents against its emitter-base voltage along each
//! amplifier's collector load line (the transistor of `spice/bd2.cir`, Q3 and Q6, driven by a source and loaded by the
//! stage's audio-band load around the bias point), the base current and the collector current with their slopes, as
//! the nodes of a cubic Hermite table. The loads are the fitted numbers of the experimental model (see `bd2.rs`)
#![allow(clippy::print_stderr)]

use lm_dsp::circuit::{Circuit, Netlist};

const VCC: f64 = 9.0;
const REST_X0: f64 = 9.0 - 8.325_77;
const V_OUT: f64 = 4.771_30;
const LO: f64 = 0.25;
const STEP: f64 = 0.0025;
const NODES: usize = 321;
const DENSE: usize = 4;

fn bench(load: f64, v0: f64) -> Circuit {
    let text = format!(
        "Vcc vcc 0 DC 9\nVbias vo0 0 DC {v0:.9}\nVIN vb 0 0\nRs vb b 10\nQ3 o b vcc P3906\nRL o vo0 {load:.6}\n\
         .model P3906 PNP(IS=1e-14 BF=200 BR=4 VAF=100)\n*@ output b b 0\n*@ output o o 0\n"
    );
    Circuit::new(&Netlist::parse(&text).unwrap(), 96000.0).expect("builds")
}

/// (base current, collector current) at the emitter-base voltage @p x0, into the nodes
fn at(c: &mut Circuit, load: f64, v0: f64, x0: f64) -> (f64, f64) {
    let vb = VCC - x0;
    // (the base node is a sense resistor away from the source: the base current's drop moves it a little)
    c.settle(&[vb]).expect("operating point");
    let mut p = [0.0; 2];
    c.step(&[vb], &mut p);
    let (b, o) = (p[0], p[1]);
    ((b - vb) / 10.0, (o - v0) / load)
}

/// One load's table: [ib, ic, dib/dx0, dic/dx0] at each node
fn sweep(load: f64) -> Vec<[f64; 4]> {
    // the bias source that puts the collector at the amplifier's rest voltage at the rest base voltage
    let mut v0 = V_OUT - load * 2.17e-3;
    for _ in 0..6 {
        let mut c = bench(load, v0);
        let (_, ic) = at(&mut c, load, v0, REST_X0);
        v0 = V_OUT - load * ic;
    }
    let mut c = bench(load, v0);
    let h = STEP / DENSE as f64;
    let n = (NODES - 1) * DENSE + 1;
    // two extra points each end for the differences
    let mut d: Vec<(f64, f64)> = Vec::with_capacity(n + 4);
    for k in 0..n + 4 {
        let x0 = LO + (k as f64 - 2.0) * h;
        d.push(at(&mut c, load, v0, x0));
    }
    (0..NODES)
        .map(|j| {
            let k = j * DENSE + 2;
            let slope = |f: &dyn Fn(usize) -> f64| (-f(k + 2) + 8.0 * f(k + 1) - 8.0 * f(k - 1) + f(k - 2)) / (12.0 * h);
            [d[k].0, d[k].1, slope(&|i| d[i].0), slope(&|i| d[i].1)]
        })
        .collect()
}

fn table(name: &str, doc: &str, t: &[[f64; 4]]) -> String {
    let mut s = format!("/// {doc}\npub static {name}: [[f64; 4]; {}] = [\n", t.len());
    for r in t {
        s += &format!("    [{:.9e}, {:.9e}, {:.9e}, {:.9e}],\n", r[0], r[1], r[2], r[3]);
    }
    s + "];\n"
}

/// The loads (ohms) of the first and the second amplifier's collector, the audio-band impedances the model is fitted with
pub const LOAD_A: f64 = 2000.0;
pub const LOAD_B: f64 = 1800.0;

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let a = sweep(LOAD_A);
    let b = sweep(LOAD_B);
    let mut text = String::from(
        "//! The BD-2's PNPs' measured static curves, from the reference circuit's engine (made by `tests/bd2_fit.rs` with\n\
         //! `LM_FIT=1`: do not edit).\n\n",
    );
    text += &format!("/// The emitter-base voltage of the first node and the spacing of the nodes (V)\npub const X0_LO: f64 = {LO};\npub const X0_STEP: f64 = {STEP};\n");
    text += &format!("/// The collector loads the curves were measured with (ohms)\npub const LOAD_A: f64 = {LOAD_A:?};\npub const LOAD_B: f64 = {LOAD_B:?};\n");
    text += "/// Base current, collector current (A, into the nodes) and their slopes by the emitter-base voltage, at each node\n";
    text += &table("CURVE_A", "The first amplifier's PNP along its collector load line", &a);
    text += &table("CURVE_B", "The second amplifier's PNP along its collector load line", &b);
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/bd2_fit.rs"), text).unwrap();
}
