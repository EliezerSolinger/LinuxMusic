//! The fit loop (6.3): cost functions, Nelder-Mead, CMA-ES, DDSP gradient fitting. Writes generated Rust only
//! through the lab's commands with `LM_FIT=1`.
//!
//! The one-day spike of 6.5 (burn vs an own tape) is decided: the gradient stage runs on the own reverse-mode tape
//! ([`tape`]); `burn_spike.rs.txt` keeps the burn 0.22 version of the same problem (not compiled; it needs a scratch
//! crate with `burn = { features = ["std", "ndarray", "autodiff"] }`) for the comparison. The spike problem is a damped inharmonic
//! string ([`string_model`]) fitted by a multi-resolution log-STFT loss ([`tape_fit`]), preceded by the
//! derivative-free stage ([`nelder_mead`]).

pub mod nelder_mead;
pub mod string_model;
pub mod tape;
pub mod tape_fit;

use string_model::*;
use tape_fit::TapeProblem;

/// Result of the two-stage fit.
pub struct FitReport {
    pub params: StringParams,
    pub after_nelder_mead: StringParams,
    pub loss_start: f64,
    pub loss_nm: f64,
    pub loss_final: f64,
    pub nm_evals: usize,
    pub nm_secs: f64,
    pub adam_secs: f64,
}

/// Derivative-free stage (Nelder-Mead on the multi-resolution loss), then Adam on the tape gradient.
pub fn fit_two_stage(target: &[f64], start: &StringParams, nm_evals: usize, adam_iters: usize) -> FitReport {
    let problem = TapeProblem::new(target);
    let loss_start = problem.loss(&start.to_theta());
    let t0 = std::time::Instant::now();
    let nm = nelder_mead::nelder_mead(
        |th| problem.loss(th),
        &start.to_theta(),
        &[0.01, 0.5, 0.5, 0.5, 0.05],
        1e-4,
        nm_evals,
    );
    let nm_secs = t0.elapsed().as_secs_f64();
    let after_nelder_mead = StringParams::from_theta(&nm.x);
    let t1 = std::time::Instant::now();
    let (params, _history) = tape_fit::fit_adam(&problem, &after_nelder_mead, adam_iters);
    FitReport {
        params,
        after_nelder_mead,
        loss_start,
        loss_nm: nm.f,
        loss_final: problem.loss(&params.to_theta()),
        nm_evals: nm.evals,
        nm_secs,
        adam_secs: t1.elapsed().as_secs_f64(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn tape_render_matches_plain_render() {
        let p = rough_start();
        let mut t = tape::Tape::new();
        let th: [tape::Var; N_PARAMS] = std::array::from_fn(|i| t.scalar_param(p.to_theta()[i]));
        let x = tape_fit::render_tape(&mut t, &th);
        let plain = render(&p);
        let d = t.value(x).data.iter().zip(&plain).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(d < 1e-9, "max diff {d}");
    }

    #[test]
    fn tape_gradient_matches_finite_differences() {
        let target = render(&truth());
        let prob = TapeProblem::new(&target);
        let th = rough_start().to_theta();
        let (_, g) = prob.loss_grad(&th);
        for i in 0..N_PARAMS {
            let h = 1e-6;
            let (mut a, mut b) = (th, th);
            a[i] += h;
            b[i] -= h;
            let fd = (prob.loss(&a) - prob.loss(&b)) / (2.0 * h);
            assert!((fd - g[i]).abs() < 1e-5 * (1.0 + fd.abs()), "param {i}: fd {fd} grad {}", g[i]);
        }
    }

    #[test]
    fn plain_loss_agrees_with_tape_loss() {
        let target = render(&truth());
        let prob = TapeProblem::new(&target);
        let s = rough_start();
        let l = plain_loss(&render(&s), &target);
        assert!((l - prob.loss(&s.to_theta())).abs() < 1e-6 * l.abs());
    }

    /// The fit recovers the known parameters: Nelder-Mead from a rough start, then Adam on the tape gradient.
    #[test]
    fn two_stage_fit_recovers_known_parameters() {
        let truth = truth();
        let target = render(&truth);
        let t0 = Instant::now();
        let r = fit_two_stage(&target, &rough_start(), 300, 200);
        eprintln!(
            "fit: {:?} (nm {:.1}s/{} evals, adam {:.1}s) loss {:.4} -> nm {:.4} -> {:.6}; nm {:?}; final {:?}; max rel err {:.2e}; max T60 err {:.2e}",
            t0.elapsed(),
            r.nm_secs,
            r.nm_evals,
            r.adam_secs,
            r.loss_start,
            r.loss_nm,
            r.loss_final,
            r.after_nelder_mead,
            r.params,
            r.params.max_rel_error(&truth),
            r.params.max_t60_error(&truth, 20)
        );
        assert!(r.loss_final < r.loss_nm.min(r.loss_start));
        let cents = 1200.0 * (r.params.f0 / truth.f0).log2().abs();
        assert!(cents < 0.5, "f0 off by {cents} cents");
        assert!(r.params.max_rel_error(&truth) < 0.05, "{:?}", r.params);
        assert!(r.params.max_t60_error(&truth, 20) < 0.05);
    }
}
