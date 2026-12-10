//! The differentiable string model and multi-resolution STFT loss written on the own tape (`tape.rs`), and the
//! Adam fit loop over it.

use super::string_model::*;
use super::tape::{Tape, Tensor, Var};

/// The target's log-power spectra and the DFT constants, built once.
pub struct TapeProblem {
    dft: Vec<(Tensor, Tensor)>,
    target: Vec<Tensor>,
}

/// The differentiable renderer: returns the 1 x LEN signal node.
pub fn render_tape(t: &mut Tape, th: &[Var; N_PARAMS]) -> Var {
    let pi = std::f64::consts::PI;
    let col = |f: &dyn Fn(f64) -> f64| Tensor::new(N_PART, 1, (1..=N_PART).map(|n| f(n as f64)).collect());
    let n_col = t.constant(col(&|n| n));
    let n2_col = t.constant(col(&|n| n * n));
    let time = t.constant(Tensor::new(1, LEN, (0..LEN).map(|i| i as f64 / SR).collect()));
    let n_pi_row = t.constant(Tensor::new(1, N_PART, (1..=N_PART).map(|n| n as f64 * pi).collect()));
    let inv_n2_row = t.constant(Tensor::new(1, N_PART, (1..=N_PART).map(|n| 1.0 / (n * n) as f64).collect()));

    let f0 = t.exp(th[0]);
    let b = t.exp(th[1]);
    let r_lo = t.exp(th[2]);
    let r_hi = t.exp(th[3]);
    let p = th[4];

    // f_n = n f0 sqrt(1 + B n^2)
    let bn2 = t.mul_scalar(n2_col, b);
    let one_bn2 = t.add_const(bn2, 1.0);
    let stiff = t.sqrt(one_bn2);
    let hn = t.mul(stiff, n_col);
    let fn_ = t.mul_scalar(hn, f0);
    // r_n = r_lo + r_hi (f_n/1000)^2
    let fk = t.mul_const(fn_, 1e-3);
    let fk2 = t.mul(fk, fk);
    let rh = t.mul_scalar(fk2, r_hi);
    let rate = t.add_scalar(rh, r_lo);
    // a_n = sin(n pi p) / n^2
    let np = t.mul_scalar(n_pi_row, p);
    let sn = t.sin(np);
    let amp = t.mul(sn, inv_n2_row);
    // partials [N x LEN]
    let w = t.mul_const(fn_, 2.0 * pi);
    let phase = t.matmul(w, time);
    let osc = t.sin(phase);
    let nrate = t.mul_const(rate, -1.0);
    let expo = t.matmul(nrate, time);
    let env = t.exp(expo);
    let parts = t.mul(osc, env);
    t.matmul(amp, parts)
}

/// ln(|STFT|^2 + eps) per resolution, as tape nodes.
fn log_spectra(t: &mut Tape, x: Var, dft: &[(Tensor, Tensor)]) -> Vec<Var> {
    WINDOWS
        .iter()
        .zip(dft)
        .map(|(&w, (c, s))| {
            let fr = t.frames(x, hann_window(w), w / 4);
            let cc = t.constant(c.clone());
            let ss = t.constant(s.clone());
            let re = t.matmul(fr, cc);
            let im = t.matmul(fr, ss);
            let re2 = t.mul(re, re);
            let im2 = t.mul(im, im);
            let pw = t.add(re2, im2);
            let pe = t.add_const(pw, EPS);
            t.ln(pe)
        })
        .collect()
}

impl TapeProblem {
    pub fn new(target: &[f64]) -> Self {
        let dft: Vec<(Tensor, Tensor)> = WINDOWS
            .iter()
            .map(|&w| {
                let (c, s) = dft_matrices(w);
                let k = w / 2 + 1;
                (Tensor::new(w, k, c), Tensor::new(w, k, s))
            })
            .collect();
        let mut t = Tape::new();
        let x = t.constant(Tensor::new(1, target.len(), target.to_vec()));
        let ls = log_spectra(&mut t, x, &dft);
        let target = ls.iter().map(|v| t.value(*v).clone()).collect();
        Self { dft, target }
    }

    fn graph(&self, theta: &[f64]) -> (Tape, Var, Vec<Var>) {
        let mut t = Tape::new();
        let th: [Var; N_PARAMS] = std::array::from_fn(|i| t.scalar_param(theta[i]));
        let x = render_tape(&mut t, &th);
        let ls = log_spectra(&mut t, x, &self.dft);
        let mut total: Option<Var> = None;
        for (l, tg) in ls.iter().zip(&self.target) {
            let tv = t.constant(tg.clone());
            let d = t.sub(*l, tv);
            let d2 = t.mul(d, d);
            let m = t.mean(d2);
            total = Some(match total {
                Some(a) => t.add(a, m),
                None => m,
            });
        }
        let loss = t.mul_const(total.unwrap(), 1.0 / WINDOWS.len() as f64);
        (t, loss, th.to_vec())
    }

    /// Loss only.
    pub fn loss(&self, theta: &[f64]) -> f64 {
        let (t, l, _) = self.graph(theta);
        t.item(l)
    }

    /// Loss and its gradient with respect to `theta`.
    pub fn loss_grad(&self, theta: &[f64]) -> (f64, [f64; N_PARAMS]) {
        let (t, l, th) = self.graph(theta);
        let g = t.backward(l);
        (t.item(l), std::array::from_fn(|i| g.scalar(th[i])))
    }
}

/// Adam on the tape's gradient for `iters` iterations; returns the final parameters and the loss history.
pub fn fit_adam(problem: &TapeProblem, start: &StringParams, iters: usize) -> (StringParams, Vec<f64>) {
    let mut theta = start.to_theta();
    let mut adam = Adam::new(&ADAM_LR);
    let mut hist = Vec::with_capacity(iters);
    for _ in 0..iters {
        let (l, g) = problem.loss_grad(&theta);
        hist.push(l);
        adam.step(&mut theta, &g);
    }
    (StringParams::from_theta(&theta), hist)
}
