//! A small reverse-mode autodiff tape over dense 2-D f64 tensors (the "own tape" option of the 6.5 spike).
//!
//! Only the ops the differentiable string model and the multi-resolution STFT loss need. Every op records its
//! inputs; [`Tape::backward`] walks the tape once in reverse and accumulates the gradients. Nodes that depend on no
//! parameter are skipped in the backward pass.

#[derive(Clone, Debug)]
pub struct Tensor {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Tensor {
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Self {
        assert_eq!(rows * cols, data.len());
        Self { rows, cols, data }
    }
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self::new(rows, cols, vec![0.0; rows * cols])
    }
}

/// A node handle on a [`Tape`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Var(usize);

enum Op {
    Leaf,
    Add(Var, Var),
    Sub(Var, Var),
    Mul(Var, Var),
    /// `a` with every element combined with the 1x1 node `s`.
    MulScalar(Var, Var),
    AddScalar(Var, Var),
    AddConst(Var, f64),
    MulConst(Var, f64),
    Sin(Var),
    Exp(Var),
    Sqrt(Var),
    Ln(Var),
    MatMul(Var, Var),
    /// `x` (any shape, flat) cut into windowed frames: out[f][k] = x[f*hop+k] * win[k].
    Frames(Var, Vec<f64>, usize),
    Mean(Var),
}

pub struct Tape {
    vals: Vec<Tensor>,
    ops: Vec<Op>,
    needs: Vec<bool>,
}

impl Default for Tape {
    fn default() -> Self {
        Self::new()
    }
}

impl Tape {
    pub fn new() -> Self {
        Self { vals: Vec::new(), ops: Vec::new(), needs: Vec::new() }
    }

    fn push(&mut self, t: Tensor, op: Op, needs: bool) -> Var {
        self.vals.push(t);
        self.ops.push(op);
        self.needs.push(needs);
        Var(self.vals.len() - 1)
    }

    /// A constant (no gradient).
    pub fn constant(&mut self, t: Tensor) -> Var {
        self.push(t, Op::Leaf, false)
    }
    /// A parameter (gradient wanted).
    pub fn param(&mut self, t: Tensor) -> Var {
        self.push(t, Op::Leaf, true)
    }
    pub fn scalar_param(&mut self, v: f64) -> Var {
        self.param(Tensor::new(1, 1, vec![v]))
    }
    pub fn value(&self, v: Var) -> &Tensor {
        &self.vals[v.0]
    }
    pub fn item(&self, v: Var) -> f64 {
        self.vals[v.0].data[0]
    }
    fn n2(&self, a: Var, b: Var) -> bool {
        self.needs[a.0] || self.needs[b.0]
    }

    fn zip(&mut self, a: Var, b: Var, op: Op, f: impl Fn(f64, f64) -> f64) -> Var {
        let (x, y) = (&self.vals[a.0], &self.vals[b.0]);
        assert_eq!((x.rows, x.cols), (y.rows, y.cols));
        let d = x.data.iter().zip(&y.data).map(|(p, q)| f(*p, *q)).collect();
        let t = Tensor::new(x.rows, x.cols, d);
        let n = self.n2(a, b);
        self.push(t, op, n)
    }
    fn map(&mut self, a: Var, op: Op, f: impl Fn(f64) -> f64) -> Var {
        let x = &self.vals[a.0];
        let t = Tensor::new(x.rows, x.cols, x.data.iter().map(|v| f(*v)).collect());
        let n = self.needs[a.0];
        self.push(t, op, n)
    }

    pub fn add(&mut self, a: Var, b: Var) -> Var {
        self.zip(a, b, Op::Add(a, b), |p, q| p + q)
    }
    pub fn sub(&mut self, a: Var, b: Var) -> Var {
        self.zip(a, b, Op::Sub(a, b), |p, q| p - q)
    }
    pub fn mul(&mut self, a: Var, b: Var) -> Var {
        self.zip(a, b, Op::Mul(a, b), |p, q| p * q)
    }
    pub fn mul_scalar(&mut self, a: Var, s: Var) -> Var {
        let k = self.vals[s.0].data[0];
        let n = self.n2(a, s);
        let x = &self.vals[a.0];
        let t = Tensor::new(x.rows, x.cols, x.data.iter().map(|v| v * k).collect());
        self.push(t, Op::MulScalar(a, s), n)
    }
    pub fn add_scalar(&mut self, a: Var, s: Var) -> Var {
        let k = self.vals[s.0].data[0];
        let n = self.n2(a, s);
        let x = &self.vals[a.0];
        let t = Tensor::new(x.rows, x.cols, x.data.iter().map(|v| v + k).collect());
        self.push(t, Op::AddScalar(a, s), n)
    }
    pub fn add_const(&mut self, a: Var, c: f64) -> Var {
        self.map(a, Op::AddConst(a, c), |v| v + c)
    }
    pub fn mul_const(&mut self, a: Var, c: f64) -> Var {
        self.map(a, Op::MulConst(a, c), |v| v * c)
    }
    pub fn sin(&mut self, a: Var) -> Var {
        self.map(a, Op::Sin(a), f64::sin)
    }
    pub fn exp(&mut self, a: Var) -> Var {
        self.map(a, Op::Exp(a), f64::exp)
    }
    pub fn sqrt(&mut self, a: Var) -> Var {
        self.map(a, Op::Sqrt(a), f64::sqrt)
    }
    pub fn ln(&mut self, a: Var) -> Var {
        self.map(a, Op::Ln(a), f64::ln)
    }

    pub fn matmul(&mut self, a: Var, b: Var) -> Var {
        let (x, y) = (&self.vals[a.0], &self.vals[b.0]);
        assert_eq!(x.cols, y.rows);
        let mut out = Tensor::zeros(x.rows, y.cols);
        mm_acc(&x.data, x.rows, x.cols, &y.data, y.cols, &mut out.data);
        let n = self.n2(a, b);
        self.push(out, Op::MatMul(a, b), n)
    }

    pub fn frames(&mut self, x: Var, win: Vec<f64>, hop: usize) -> Var {
        let src = &self.vals[x.0];
        let w = win.len();
        let nf = (src.data.len() - w) / hop + 1;
        let mut out = Tensor::zeros(nf, w);
        for f in 0..nf {
            for k in 0..w {
                out.data[f * w + k] = src.data[f * hop + k] * win[k];
            }
        }
        let n = self.needs[x.0];
        self.push(out, Op::Frames(x, win, hop), n)
    }

    pub fn mean(&mut self, a: Var) -> Var {
        let x = &self.vals[a.0];
        let m = x.data.iter().sum::<f64>() / x.data.len() as f64;
        let n = self.needs[a.0];
        self.push(Tensor::new(1, 1, vec![m]), Op::Mean(a), n)
    }

    /// Gradients of the 1x1 node `loss` with respect to every node (same indexing as [`Var`]); read them with
    /// [`Grads::get`].
    pub fn backward(&self, loss: Var) -> Grads {
        let n = self.vals.len();
        let mut g: Vec<Option<Vec<f64>>> = vec![None; n];
        g[loss.0] = Some(vec![1.0]);
        for i in (0..=loss.0).rev() {
            if !self.needs[i] {
                continue;
            }
            let Some(gi) = g[i].take() else { continue };
            let v = |a: Var| &self.vals[a.0];
            match &self.ops[i] {
                Op::Leaf => {
                    g[i] = Some(gi);
                }
                Op::Add(a, b) => {
                    acc(&mut g, self, *a, &gi);
                    acc(&mut g, self, *b, &gi);
                }
                Op::Sub(a, b) => {
                    acc(&mut g, self, *a, &gi);
                    let neg: Vec<f64> = gi.iter().map(|x| -x).collect();
                    acc(&mut g, self, *b, &neg);
                }
                Op::Mul(a, b) => {
                    if self.needs[a.0] {
                        let d: Vec<f64> = gi.iter().zip(&v(*b).data).map(|(g, y)| g * y).collect();
                        acc(&mut g, self, *a, &d);
                    }
                    if self.needs[b.0] {
                        let d: Vec<f64> = gi.iter().zip(&v(*a).data).map(|(g, x)| g * x).collect();
                        acc(&mut g, self, *b, &d);
                    }
                }
                Op::MulScalar(a, s) => {
                    let k = v(*s).data[0];
                    if self.needs[a.0] {
                        let d: Vec<f64> = gi.iter().map(|g| g * k).collect();
                        acc(&mut g, self, *a, &d);
                    }
                    if self.needs[s.0] {
                        let d: f64 = gi.iter().zip(&v(*a).data).map(|(g, x)| g * x).sum();
                        acc(&mut g, self, *s, &[d]);
                    }
                }
                Op::AddScalar(a, s) => {
                    acc(&mut g, self, *a, &gi);
                    if self.needs[s.0] {
                        acc(&mut g, self, *s, &[gi.iter().sum()]);
                    }
                }
                Op::AddConst(a, _) => acc(&mut g, self, *a, &gi),
                Op::MulConst(a, c) => {
                    let d: Vec<f64> = gi.iter().map(|g| g * c).collect();
                    acc(&mut g, self, *a, &d);
                }
                Op::Sin(a) => {
                    let d: Vec<f64> = gi.iter().zip(&v(*a).data).map(|(g, x)| g * x.cos()).collect();
                    acc(&mut g, self, *a, &d);
                }
                Op::Exp(a) => {
                    let d: Vec<f64> = gi.iter().zip(&self.vals[i].data).map(|(g, y)| g * y).collect();
                    acc(&mut g, self, *a, &d);
                }
                Op::Sqrt(a) => {
                    let d: Vec<f64> = gi.iter().zip(&self.vals[i].data).map(|(g, y)| g * 0.5 / y).collect();
                    acc(&mut g, self, *a, &d);
                }
                Op::Ln(a) => {
                    let d: Vec<f64> = gi.iter().zip(&v(*a).data).map(|(g, x)| g / x).collect();
                    acc(&mut g, self, *a, &d);
                }
                Op::MatMul(a, b) => {
                    let (x, y) = (v(*a), v(*b));
                    if self.needs[a.0] {
                        // dA = G * B^T
                        let bt = transpose(y);
                        let mut d = vec![0.0; x.data.len()];
                        mm_acc(&gi, x.rows, y.cols, &bt, y.rows, &mut d);
                        acc(&mut g, self, *a, &d);
                    }
                    if self.needs[b.0] {
                        // dB = A^T * G
                        let at = transpose(x);
                        let mut d = vec![0.0; y.data.len()];
                        mm_acc(&at, x.cols, x.rows, &gi, y.cols, &mut d);
                        acc(&mut g, self, *b, &d);
                    }
                }
                Op::Frames(x, win, hop) => {
                    let w = win.len();
                    let nf = gi.len() / w;
                    let mut d = vec![0.0; v(*x).data.len()];
                    for f in 0..nf {
                        for k in 0..w {
                            d[f * hop + k] += gi[f * w + k] * win[k];
                        }
                    }
                    acc(&mut g, self, *x, &d);
                }
                Op::Mean(a) => {
                    let n = v(*a).data.len();
                    let d = vec![gi[0] / n as f64; n];
                    acc(&mut g, self, *a, &d);
                }
            }
        }
        Grads(g)
    }
}

pub struct Grads(Vec<Option<Vec<f64>>>);

impl Grads {
    /// The gradient of a leaf (zeros of the right length are not materialised: `None` means no path to the loss).
    pub fn get(&self, v: Var) -> Option<&[f64]> {
        self.0[v.0].as_deref()
    }
    pub fn scalar(&self, v: Var) -> f64 {
        self.get(v).map_or(0.0, |s| s[0])
    }
}

fn acc(g: &mut [Option<Vec<f64>>], t: &Tape, a: Var, d: &[f64]) {
    if !t.needs[a.0] {
        return;
    }
    match &mut g[a.0] {
        Some(e) => e.iter_mut().zip(d).for_each(|(x, y)| *x += y),
        None => g[a.0] = Some(d.to_vec()),
    }
}

fn transpose(t: &Tensor) -> Vec<f64> {
    let mut o = vec![0.0; t.data.len()];
    for r in 0..t.rows {
        for c in 0..t.cols {
            o[c * t.rows + r] = t.data[r * t.cols + c];
        }
    }
    o
}

/// out (m x n) += a (m x k) * b (k x n), row-major, ikj order.
fn mm_acc(a: &[f64], m: usize, k: usize, b: &[f64], n: usize, out: &mut [f64]) {
    for i in 0..m {
        let orow = &mut out[i * n..(i + 1) * n];
        for p in 0..k {
            let av = a[i * k + p];
            if av == 0.0 {
                continue;
            }
            let brow = &b[p * n..(p + 1) * n];
            for (o, bv) in orow.iter_mut().zip(brow) {
                *o += av * bv;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finite-difference check of a small graph touching every op.
    #[test]
    fn gradients_match_finite_differences() {
        let build = |p: &[f64]| -> (Tape, Var, Vec<Var>) {
            let mut t = Tape::new();
            let a = t.scalar_param(p[0]);
            let b = t.scalar_param(p[1]);
            let col = t.constant(Tensor::new(3, 1, vec![1.0, 2.0, 3.0]));
            let row = t.constant(Tensor::new(1, 4, vec![0.1, 0.2, 0.3, 0.4]));
            let c1 = t.mul_scalar(col, a);
            let c2 = t.add_scalar(c1, b);
            let c3 = t.sin(c2);
            let c4 = t.exp(c3);
            let c5 = t.add_const(c4, 1.0);
            let c6 = t.sqrt(c5);
            let c7 = t.ln(c6);
            let m = t.matmul(c7, row);
            let fr = t.frames(m, vec![0.5, 1.0, 0.5], 2);
            let d = t.sub(fr, fr);
            let e = t.mul(fr, fr);
            let e = t.add(e, d);
            let e = t.mul_const(e, 0.7);
            let l = t.mean(e);
            (t, l, vec![a, b])
        };
        let p0 = [0.7, -0.3];
        let (t, l, vs) = build(&p0);
        let g = t.backward(l);
        for (i, v) in vs.iter().enumerate() {
            let h = 1e-6;
            let mut pp = p0;
            pp[i] += h;
            let (t1, l1, _) = build(&pp);
            pp[i] -= 2.0 * h;
            let (t2, l2, _) = build(&pp);
            let fd = (t1.item(l1) - t2.item(l2)) / (2.0 * h);
            let an = g.scalar(*v);
            assert!((fd - an).abs() < 1e-6 * (1.0 + fd.abs()), "param {i}: fd {fd} an {an}");
        }
    }
}
