//! The body's mechanics as a discrete linear system (docs/lm-modeling-architecture.md 4.11, 4.14).
//!
//! A mass-damping-stiffness system `M z'' + R z' + K z = B u` with [`N_DOF`] coordinates is written as the state
//! `x = (z, z')` and discretised EXACTLY at the sample rate (zero-order hold on `u`): `x[n+1] = Ad x[n] + Bd u[n]`
//! with `Ad = exp(A T)` and `Bd` read from the augmented exponential. With `M` and `R` diagonal and positive, and
//! `K` symmetric positive semi-definite (the cavity term is `K_a g g^T`), the continuous system is passive, so the
//! discrete one is stable (every pole inside the unit circle) and the admittance from `u` to the velocity of the
//! bridge DOFs is positive-real: the body only absorbs the energy the strings put into it.
//!
//! All design maths is f64 on the stack (no allocation, so [`Discrete::new`] may run on `retune`); the state is
//! f64 too: 16 states cost about 300 multiply-adds per sample.

use crate::numeric::flush64;

/// Coordinates of the system (top plate modes, the air plug, back modes).
pub const N_DOF: usize = 8;
/// States: displacement and velocity of each coordinate.
pub const N_STATE: usize = 2 * N_DOF;
/// The augmented size of the exponential (states plus the input).
const AUG: usize = N_STATE + 1;

/// Mass, damping, stiffness and input of the mechanical system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mechanics {
    /// Diagonal of `M` (kg-equivalent, all positive).
    pub mass: [f64; N_DOF],
    /// Diagonal of `R` (N s/m-equivalent, all non-negative).
    pub damp: [f64; N_DOF],
    /// `K`, symmetric.
    pub stiff: [[f64; N_DOF]; N_DOF],
    /// `B`: how the input force enters each coordinate.
    pub force: [f64; N_DOF],
}

impl Default for Mechanics {
    fn default() -> Self {
        Self { mass: [1.0; N_DOF], damp: [0.0; N_DOF], stiff: [[0.0; N_DOF]; N_DOF], force: [0.0; N_DOF] }
    }
}

/// Matrix exponential by scaling and squaring with a Taylor series (f64, fixed size, no allocation).
fn expm(a: &[[f64; AUG]; AUG]) -> [[f64; AUG]; AUG] {
    let mut norm = 0.0f64;
    for row in a {
        norm = norm.max(row.iter().map(|v| v.abs()).sum::<f64>());
    }
    let mut s = 0u32;
    let mut scale = 1.0f64;
    while norm * scale > 0.5 {
        scale *= 0.5;
        s += 1;
    }
    let mut m = *a;
    for row in m.iter_mut() {
        for v in row.iter_mut() {
            *v *= scale;
        }
    }
    let mut result = identity();
    let mut term = identity();
    for k in 1..=20 {
        term = mul(&term, &m);
        let inv = 1.0 / k as f64;
        for (rr, tr) in result.iter_mut().zip(term.iter()) {
            for (r, t) in rr.iter_mut().zip(tr.iter()) {
                *r += t * inv;
            }
        }
    }
    for _ in 0..s {
        result = mul(&result, &result);
    }
    result
}

fn identity() -> [[f64; AUG]; AUG] {
    let mut i = [[0.0; AUG]; AUG];
    for (k, row) in i.iter_mut().enumerate() {
        row[k] = 1.0;
    }
    i
}

fn mul(a: &[[f64; AUG]; AUG], b: &[[f64; AUG]; AUG]) -> [[f64; AUG]; AUG] {
    let mut c = [[0.0; AUG]; AUG];
    for i in 0..AUG {
        for k in 0..AUG {
            let aik = a[i][k];
            if aik == 0.0 {
                continue;
            }
            for j in 0..AUG {
                c[i][j] += aik * b[k][j];
            }
        }
    }
    c
}

/// The exact discrete system and the pieces that read accelerations.
#[derive(Clone, Copy, Debug)]
pub struct Discrete {
    ad: [[f64; N_STATE]; N_STATE],
    bd: [f64; N_STATE],
    x: [f64; N_STATE],
    /// `B / M` (the direct feedthrough of the accelerations).
    acc_b: [f64; N_DOF],
    /// `M^-1 K`.
    acc_k: [[f64; N_DOF]; N_DOF],
    /// `M^-1 R` (diagonal).
    acc_r: [f64; N_DOF],
}

impl Discrete {
    /// Discretise `m` at `fs` Hz. Stack only.
    pub fn new(m: &Mechanics, fs: f64) -> Self {
        let mut ac = [[0.0f64; AUG]; AUG];
        let t = 1.0 / fs;
        for i in 0..N_DOF {
            ac[i][N_DOF + i] = t;
            let mi = m.mass[i].max(1e-30);
            for j in 0..N_DOF {
                ac[N_DOF + i][j] = -m.stiff[i][j] / mi * t;
            }
            ac[N_DOF + i][N_DOF + i] = -m.damp[i] / mi * t;
            ac[N_DOF + i][N_STATE] = m.force[i] / mi * t;
        }
        let e = expm(&ac);
        let mut ad = [[0.0; N_STATE]; N_STATE];
        let mut bd = [0.0; N_STATE];
        for i in 0..N_STATE {
            ad[i][..N_STATE].copy_from_slice(&e[i][..N_STATE]);
            bd[i] = e[i][N_STATE];
        }
        let mut acc_b = [0.0; N_DOF];
        let mut acc_k = [[0.0; N_DOF]; N_DOF];
        let mut acc_r = [0.0; N_DOF];
        for i in 0..N_DOF {
            let mi = m.mass[i].max(1e-30);
            acc_b[i] = m.force[i] / mi;
            acc_r[i] = m.damp[i] / mi;
            for j in 0..N_DOF {
                acc_k[i][j] = m.stiff[i][j] / mi;
            }
        }
        Self { ad, bd, x: [0.0; N_STATE], acc_b, acc_k, acc_r }
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        self.x = [0.0; N_STATE];
    }

    /// Displacement of coordinate `i`.
    pub fn displacement(&self, i: usize) -> f64 {
        self.x[i]
    }

    /// Velocity of coordinate `i`.
    pub fn velocity(&self, i: usize) -> f64 {
        self.x[N_DOF + i]
    }

    /// The accelerations `M^-1 (B u - K z - R z')` at the current state for input `u`.
    pub fn accelerations(&self, u: f64, out: &mut [f64; N_DOF]) {
        for i in 0..N_DOF {
            let mut s = self.acc_b[i] * u - self.acc_r[i] * self.x[N_DOF + i];
            for j in 0..N_DOF {
                s -= self.acc_k[i][j] * self.x[j];
            }
            out[i] = s;
        }
    }

    /// One sample with input `u`. A non-finite state resets to rest.
    pub fn step(&mut self, u: f64) {
        let mut nx = [0.0; N_STATE];
        for i in 0..N_STATE {
            let mut s = self.bd[i] * u;
            for j in 0..N_STATE {
                s += self.ad[i][j] * self.x[j];
            }
            nx[i] = flush64(s);
        }
        if nx.iter().all(|v| v.is_finite()) {
            self.x = nx;
        } else {
            self.x = [0.0; N_STATE];
        }
    }
}
