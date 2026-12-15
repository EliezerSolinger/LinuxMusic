//! The shared dynamics of the two Juicy units (Juicy Limiter, Juicy Compressor): the behavioural model of the Fruity
//! Limiter and the Fruity Compressor, re-implemented under our own name from docs/juicy-research.md. Nothing here is
//! taken from the manufacturer's artwork, text or code.
//!
//! The pieces, each a section of the spec:
//! - [`Cascade`]: the CURVE law (section 3.1): `n` asymmetric one-pole stages on a gain reduction in dB, the attack
//!   and the release each with its own time constant, the dialled time being the 90 % settling time;
//! - [`Static`]: the static curve (section 4): quadratic soft knee, ratio (expansion below 1, the infinite stop as
//!   `s = 1`), and the Vintage easing of the ratio beyond 10 dB over the threshold;
//! - [`Window`]: a boxcar sum over a window whose length may move (a running sum, incremental, with a periodic exact
//!   re-summation against float drift); [`Extreme`]: a sliding minimum over a window whose length may move (a
//!   monotonic deque, O(1) amortised);
//! - [`Brick`]: the look-ahead limiter engine (section 3.3): the sliding minimum of the required gains, the moving
//!   average over the look-ahead that ramps the gain in exactly when the peak leaves the delay, the release, and the
//!   delayed audio. The compressor's fixed 0 dBFS limiter (section 3.4) is the same engine with other settings;
//! - [`TruePeak`]: the 4x intersample estimator (a 48-tap Kaiser-windowed sinc, section 2.2), read at the sample
//!   and the three points after it, against the sample peak of the same centre;
//! - [`Os4`]: the 4x oversampler of the saturator (section 5), a linear-phase FIR polyphase pair (257 taps, Kaiser
//!   beta 9.5: a stopband of about 95 dB from 24 kHz at 44.1 kHz), with an exact integer latency of 64 samples.
//!
//! Every time is in milliseconds and every window is recomputed from the sample rate, so the same program gives the
//! same behaviour at 44.1, 48, 96 and 192 kHz. Nothing here allocates on the audio path: the buffers are sized at
//! [`Brick::new`] and the other constructors, for the largest windows the rate allows.

use std::f64::consts::PI;

/// The 90 % settling quantiles of a cascade of `n` one-poles (n = 1..=8): a stage's time constant is the dialled
/// time over this (the 90 % quantile of a Gamma(n) distribution)
pub const Q90: [f64; 8] = [2.303, 3.890, 5.322, 6.681, 7.994, 9.275, 10.532, 11.771];

/// The most stages a CURVE cascade has
pub const MAX_CURVE: usize = 8;

/// The coefficient of a one-pole with time constant `tau` seconds (0: no smoothing, the coefficient is 0)
pub fn pole(tau: f64, rate: f64) -> f64 {
    if tau <= 0.0 { 0.0 } else { (-1.0 / (tau * rate)).exp() }
}

/// Bessel I0, for the Kaiser windows
pub fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0f64, 1.0f64, x * x / 4.0);
    for k in 1..80 {
        term *= q / (f64::from(k) * f64::from(k));
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
    }
    sum
}

/// A Kaiser window of half-width `half` at `t`
pub fn kaiser(t: f64, half: f64, beta: f64) -> f64 {
    let r = t / half;
    if r.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - r * r).sqrt()) / bessel_i0(beta) }
}

/// The normalised sinc
pub fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 { 1.0 } else { (PI * x).sin() / (PI * x) }
}

/// The CURVE law (section 3.1): `n` cascaded asymmetric one-poles on a gain reduction in dB. A stage's input rising
/// above its state takes the attack coefficient, falling below it the release coefficient; a coefficient of 0 is no
/// smoothing (instant). The state is kept in f64.
#[derive(Clone, Copy, Debug)]
pub struct Cascade {
    n: usize,
    att: [f64; MAX_CURVE],
    rel: [f64; MAX_CURVE],
    state: [f64; MAX_CURVE],
}

impl Cascade {
    /// `n` stages (1..=8) with the dialled attack and release times (seconds, the 90 % settling times). The release
    /// is stretched by `f = 1 + (n - 1) / 7` so that the longest CURVE lets go slowest
    pub fn curve(n: usize, attack: f64, release: f64, rate: f64) -> Self {
        let mut c = Self { n: n.clamp(1, MAX_CURVE), att: [0.0; MAX_CURVE], rel: [0.0; MAX_CURVE], state: [0.0; MAX_CURVE] };
        c.set_curve(n, attack, release, rate);
        c
    }

    /// Sets the dialled times of a CURVE cascade (see [`Cascade::curve`]) keeping the state
    pub fn set_curve(&mut self, n: usize, attack: f64, release: f64, rate: f64) {
        let n = n.clamp(1, MAX_CURVE);
        let q = Q90[n - 1];
        let f = 1.0 + (n as f64 - 1.0) / 7.0;
        self.n = n;
        for k in 0..n {
            self.att[k] = pole(attack / q, rate);
            self.rel[k] = pole(release * f / q, rate);
        }
    }

    /// A single stage with the time constants themselves (not the 90 % times): the TCR envelopes
    pub fn tau(attack_tau: f64, release_tau: f64, rate: f64) -> Self {
        let mut c = Self { n: 1, att: [0.0; MAX_CURVE], rel: [0.0; MAX_CURVE], state: [0.0; MAX_CURVE] };
        c.att[0] = pole(attack_tau, rate);
        c.rel[0] = pole(release_tau, rate);
        c
    }

    /// Sets the time constants of a single stage ([`Cascade::tau`]) keeping the state
    pub fn set_tau(&mut self, attack_tau: f64, release_tau: f64, rate: f64) {
        self.n = 1;
        self.att[0] = pole(attack_tau, rate);
        self.rel[0] = pole(release_tau, rate);
    }

    /// The same stage with the release only: an instant attack (the limiter's release law)
    pub fn release_only(n: usize, release: f64, rate: f64) -> Self {
        let mut c = Self::curve(n, 0.0, release, rate);
        c.att = [0.0; MAX_CURVE];
        c
    }

    /// Whether every stage is at rest (the output is 0 for an input of 0)
    pub fn idle(&self) -> bool {
        self.state[..self.n].iter().all(|v| *v == 0.0)
    }

    /// One sample: the gain reduction in dB, smoothed
    #[inline]
    pub fn step(&mut self, u: f64) -> f64 {
        let mut x = u;
        for k in 0..self.n {
            let a = if x > self.state[k] { self.att[k] } else { self.rel[k] };
            self.state[k] = a * self.state[k] + (1.0 - a) * x;
            x = self.state[k];
        }
        x
    }

    pub fn reset(&mut self) {
        self.state = [0.0; MAX_CURVE];
    }
}

/// The static curve (section 4) in dB: `thresh` the threshold, `s = 1 - 1/ratio` the slope share (1 for the infinite
/// stop, negative for an expander), `width` the knee's total width, `vintage` the Vintage easing above 10 dB
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Static {
    pub thresh: f64,
    pub s: f64,
    pub width: f64,
    pub vintage: bool,
}

impl Static {
    /// The gain reduction (dB, positive is a cut, negative a boost of an expander, at most 24 dB) for a level (dB)
    pub fn gr(&self, level: f64) -> f64 {
        let o = level - self.thresh;
        let w = self.width;
        let gr = if o <= -w / 2.0 {
            0.0
        } else if o < w / 2.0 {
            self.s * (o + w / 2.0).powi(2) / (2.0 * w)
        } else {
            let oe = if self.vintage && o > 10.0 { 10.0 + 10.0 * (1.0 - (-(o - 10.0) / 10.0).exp()) } else { o };
            self.s * oe
        };
        gr.clamp(-24.0, 240.0)
    }
}

/// A boxcar sum over the last `len` values, the length moving between pushes. The sum is kept incrementally: a
/// push adds the new value and takes away the one that leaves; a change of length adds or takes away the values
/// between the old and the new. Every 2^16 pushes it is summed again exactly, so float drift cannot grow.
#[derive(Clone, Debug)]
pub struct Window {
    ring: Vec<f64>,
    pos: usize,
    len: usize,
    sum: f64,
    pushes: u32,
}

impl Window {
    /// Room for a length up to `max_len`, every value `fill` until pushed
    pub fn new(max_len: usize, fill: f64) -> Self {
        Self { ring: vec![fill; max_len + 2], pos: 0, len: 0, sum: 0.0, pushes: 0 }
    }

    /// The value `age` pushes ago (0: the newest)
    #[inline]
    fn at(&self, age: usize) -> f64 {
        let cap = self.ring.len();
        self.ring[(self.pos + cap - 1 - age % cap) % cap]
    }

    /// The window's length from now on (clamped to what the buffer holds)
    pub fn set_len(&mut self, n: usize) {
        let n = n.min(self.ring.len() - 2);
        while self.len < n {
            self.sum += self.at(self.len);
            self.len += 1;
        }
        while self.len > n {
            self.len -= 1;
            self.sum -= self.at(self.len);
        }
    }

    #[inline]
    pub fn push(&mut self, v: f64) {
        if self.len > 0 {
            self.sum += v - self.at(self.len - 1);
        }
        let cap = self.ring.len();
        self.ring[self.pos] = v;
        self.pos = (self.pos + 1) % cap;
        self.pushes = self.pushes.wrapping_add(1);
        if self.pushes % 65_536 == 0 {
            self.sum = (0..self.len).map(|a| self.at(a)).sum();
        }
    }

    /// The sum of the window
    pub fn sum(&self) -> f64 {
        self.sum
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// The mean of the window (0 for an empty window)
    pub fn mean(&self) -> f64 {
        if self.len == 0 { 0.0 } else { self.sum / self.len as f64 }
    }

    pub fn clear(&mut self, fill: f64) {
        self.ring.fill(fill);
        self.pos = 0;
        self.len = 0;
        self.sum = 0.0;
        self.pushes = 0;
    }
}

/// A sliding minimum over the last `window + 1` values (the indices `t - window ..= t`), the window's length moving
/// between pushes. A monotonic deque: O(1) amortised, the deque never holds more than the window's values.
#[derive(Clone, Debug)]
pub struct Extreme {
    index: Vec<u64>,
    value: Vec<f64>,
    head: usize,
    count: usize,
    t: u64,
    /// The window's length, the frames back the minimum reaches (at most `max`)
    pub window: u64,
    max: u64,
}

impl Extreme {
    /// Room for a window up to `max_window`
    pub fn new(max_window: usize) -> Self {
        let cap = max_window + 2;
        Self { index: vec![0; cap], value: vec![0.0; cap], head: 0, count: 0, t: 0, window: 0, max: max_window as u64 }
    }

    /// Pushes `v` and returns the minimum over the window ending at it
    #[inline]
    pub fn push_min(&mut self, v: f64) -> f64 {
        let cap = self.index.len();
        while self.count > 0 {
            let back = (self.head + self.count - 1) % cap;
            if self.value[back] >= v {
                self.count -= 1;
            } else {
                break;
            }
        }
        let back = (self.head + self.count) % cap;
        self.index[back] = self.t;
        self.value[back] = v;
        self.count += 1;
        while self.count > 1 && self.index[self.head] + self.window < self.t {
            self.head = (self.head + 1) % cap;
            self.count -= 1;
        }
        self.t += 1;
        self.value[self.head]
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
        self.t = 0;
    }
}

/// The true-peak estimator (section 2.2): the centre sample and the three points after it, at 4 times the rate (with a parabolic refinement of the peak), from
/// a 48-tap Kaiser-windowed sinc (beta 6). The estimate is of the sample [`TP_DELAY`] samples old, so the estimator
/// is the look-ahead's whole reading: its delay is a fixed, reported latency.
#[derive(Clone, Debug)]
pub struct TruePeak {
    kernels: [[f64; TP_TAPS]; 4],
    hist: [f64; 2 * TP_TAPS],
    p: usize,
}

/// The estimator's taps, and its delay (a half of the taps) in samples
pub const TP_TAPS: usize = 48;
pub const TP_DELAY: usize = TP_TAPS / 2;

impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}

impl TruePeak {
    pub fn new() -> Self {
        let mut kernels = [[0.0f64; TP_TAPS]; 4];
        let half = TP_DELAY as f64;
        for (phase, k) in kernels.iter_mut().enumerate() {
            // phases 0..2 are the points 1/4, 2/4, 3/4 after the centre; phase 3 is the one 1/4 before it
            let f = if phase == 3 { -0.25 } else { (phase + 1) as f64 / 4.0 };
            // slice index i holds the sample `i - (TP_DELAY - 1)` from the centre
            let mut sum = 0.0;
            for (i, tap) in k.iter_mut().enumerate() {
                let d = i as f64 - (TP_DELAY as f64 - 1.0);
                let t = d - f;
                *tap = sinc(t) * kaiser(t, half, 6.0);
                sum += *tap;
            }
            for tap in k.iter_mut() {
                *tap /= sum;
            }
        }
        Self { kernels, hist: [0.0; 2 * TP_TAPS], p: 0 }
    }

    /// Pushes the newest sample and returns the estimate of the sample [`TP_DELAY`] older: its sample peak
    /// (`sample_only`) or the largest of the 4x grid from the sample to the next, refined at each local maximum
    #[inline]
    pub fn push(&mut self, x: f64, sample_only: bool) -> f64 {
        self.p = (self.p + 1) % TP_TAPS;
        self.hist[self.p] = x;
        self.hist[self.p + TP_TAPS] = x;
        // the window, oldest first: slice index TP_TAPS - 1 is the newest, the centre is TP_DELAY - 1 back from it
        let win = &self.hist[self.p + 1..self.p + 1 + TP_TAPS];
        let centre = win[TP_TAPS - 1 - TP_DELAY].abs();
        if sample_only {
            return centre;
        }
        // the points of the 4x grid around the centre sample: -1/4, 0, 1/4, 2/4, 3/4 and the next sample (+1)
        let c = TP_TAPS - 1 - TP_DELAY;
        let mut v = [0.0f64; 6];
        v[1] = win[c];
        v[5] = win[c + 1];
        for (slot, k) in [(2usize, 0usize), (3, 1), (4, 2), (0, 3)] {
            v[slot] = win.iter().zip(self.kernels[k].iter()).map(|(a, b)| a * b).sum();
        }
        // the grid's largest magnitude, refined: a 4x grid misses a peak between its points by up to 0.17 dB, so each
        // local maximum of the magnitude is replaced by the vertex of the parabola through it and its neighbours
        let mut peak = centre;
        for i in 1..5 {
            let m = v[i].abs();
            peak = peak.max(m);
            if m >= v[i - 1].abs() && m >= v[i + 1].abs() && v[i - 1] * v[i] > 0.0 && v[i + 1] * v[i] > 0.0 {
                let (a, b, d) = (v[i - 1].abs(), m, v[i + 1].abs());
                let den = a - 2.0 * b + d;
                if den < -1e-12 {
                    peak = peak.max(b - (a - d) * (a - d) / (8.0 * den));
                }
            }
        }
        peak
    }

    pub fn clear(&mut self) {
        self.hist = [0.0; 2 * TP_TAPS];
        self.p = 0;
    }
}

/// The look-ahead limiter engine (section 3.3), stereo-linked: the required gain of each sample, the sliding minimum
/// over the look-ahead `d` and the hold `h` (the reduction reaches `h` samples past a peak), the moving average over
/// `d` (the ramp that reaches the target as the peak leaves the delay), the release (from the dB of that gain, the
/// CURVE release, never an attack: the ramp did it), and the audio delayed by `d + e` samples, `e` being the
/// estimator's own delay (the audio is read at `d + e` behind the input, the peak `d` ahead of it).
#[derive(Clone, Debug)]
pub struct Brick {
    rate: f64,
    /// The estimator's delay in use (0, or [`TP_DELAY`] for the true-peak estimate)
    e: usize,
    ring: Vec<[f32; 2]>,
    pos: usize,
    mins: Extreme,
    avg: Window,
    rel: Cascade,
    d: usize,
    ceiling: f64,
}

impl Brick {
    /// Room for a look-ahead up to `max_d` samples and a hold up to `max_h`; the estimator's delay is 0 until
    /// [`Brick::set_estimator`]
    pub fn new(max_d: usize, max_h: usize, rate: f64) -> Self {
        Self {
            rate,
            e: 0,
            ring: vec![[0.0; 2]; max_d + TP_DELAY + 2],
            pos: 0,
            mins: Extreme::new(max_d + max_h),
            avg: Window::new(max_d, 1.0),
            rel: Cascade::release_only(1, 0.0, rate),
            d: 0,
            ceiling: 1.0,
        }
    }

    /// The estimator's delay: 0 for the sample peak, [`TP_DELAY`] for the true-peak estimate (the caller must feed the
    /// peak of the sample that far back). Changing it changes the latency; the caller keeps the state apart
    pub fn set_estimator(&mut self, e: usize) {
        self.e = e.min(TP_DELAY);
    }

    /// The settings of a piece: look-ahead and hold in samples, the release in seconds with its CURVE, the ceiling
    /// as a linear level
    pub fn set(&mut self, d: usize, h: usize, release: f64, curve: usize, ceiling: f64) {
        let d = d.min(self.ring.len() - TP_DELAY - 2);
        self.d = d;
        self.mins.window = ((d + h) as u64).min(self.mins.max);
        self.avg.set_len(d);
        self.rel.set_curve(curve, 0.0, release, self.rate);
        self.ceiling = ceiling;
    }

    /// The latency this engine adds, samples
    pub fn latency(&self) -> usize {
        self.d + self.e
    }

    /// One sample in, the delayed sample and the limiter's gain out. `peak` is the linked estimate of the sample
    /// `e` back (the input's peak for `e` = 0, [`TruePeak`] otherwise)
    #[inline]
    pub fn step(&mut self, x: [f32; 2], peak: f64) -> ([f32; 2], f64) {
        let cap = self.ring.len();
        self.ring[self.pos] = x;
        let read = (self.pos + cap - self.latency()) % cap;
        let out = self.ring[read];
        self.pos = (self.pos + 1) % cap;
        let c = self.ceiling;
        let req = if peak > c { c / peak } else { 1.0 };
        let g1 = self.mins.push_min(req);
        let g2 = if self.d == 0 {
            g1
        } else {
            self.avg.push(g1);
            self.avg.mean()
        };
        // (at unity with the release at rest, the gain is unity: no transcendental call on the common path)
        if g2 >= 1.0 && self.rel.idle() {
            return (out, 1.0f64.min(g2));
        }
        let gr = -20.0 * g2.max(1e-12).log10();
        let s = self.rel.step(gr);
        let gain = 10f64.powf(-s / 20.0).min(g2);
        (out, gain)
    }

    pub fn clear(&mut self) {
        self.ring.fill([0.0; 2]);
        self.pos = 0;
        self.mins.clear();
        self.avg.clear(1.0);
        self.avg.set_len(self.d);
        self.rel.reset();
    }
}

/// The 4x oversampler of the saturator (section 5): the base-rate input is interpolated by a 257-tap linear-phase
/// FIR (a polyphase set, Kaiser beta 9.5, the cutoff at the base Nyquist), shaped at 4 times the rate, and decimated
/// by the same filter. The delay is 64 base samples, exact. The taps are kept in the order of the histories they meet,
/// so each product is one dot product over a slice of the history: nothing is allocated.
#[derive(Clone, Debug)]
pub struct Os4 {
    /// The interpolator's polyphase taps, reversed: `phase[p][m]` multiplies the input of age `OS_PHASE_TAPS - 1 - m`
    phase: [[f32; OS_PHASE_TAPS]; 4],
    /// The decimator's taps (the prototype over 4: unit gain at DC), reversed: `down[m]` multiplies the 4x sample of
    /// index `start + m` of the history
    down: Vec<f32>,
    /// The base input, doubled ring
    xh: [f32; 2 * OS_PHASE_TAPS],
    xp: usize,
    /// The 4x samples, doubled ring
    v: Vec<f32>,
    vp: usize,
}

/// The FIR length and the delay of the oversampler, base samples
pub const OS_TAPS: usize = 257;
pub const OS_PHASE_TAPS: usize = 65;
pub const OS_DELAY: usize = 64;

impl Default for Os4 {
    fn default() -> Self {
        Self::new()
    }
}

impl Os4 {
    pub fn new() -> Self {
        let half = (OS_TAPS - 1) / 2;
        let wc = PI / 4.0;
        let mut h: Vec<f64> = (0..OS_TAPS)
            .map(|n| {
                let t = n as f64 - half as f64;
                (wc / PI) * sinc(wc * t / PI) * kaiser(t, half as f64 + 1.0, 9.5)
            })
            .collect();
        let sum: f64 = h.iter().sum();
        for v in &mut h {
            *v *= 4.0 / sum;
        }
        let mut phase = [[0.0f32; OS_PHASE_TAPS]; 4];
        for (p, row) in phase.iter_mut().enumerate() {
            for k in 0..OS_PHASE_TAPS {
                let i = p + 4 * k;
                // the tap for the input k samples back, stored at m = OS_PHASE_TAPS - 1 - k
                if i < OS_TAPS {
                    row[OS_PHASE_TAPS - 1 - k] = h[i] as f32;
                }
            }
        }
        let down = h.iter().rev().map(|v| (*v / 4.0) as f32).collect();
        Self { phase, down, xh: [0.0; 2 * OS_PHASE_TAPS], xp: 0, v: vec![0.0; 2 * (OS_TAPS + 4)], vp: 0 }
    }

    pub fn clear(&mut self) {
        self.xh = [0.0; 2 * OS_PHASE_TAPS];
        self.xp = 0;
        self.v.fill(0.0);
        self.vp = 0;
    }

    /// One base sample in, one out. `threshold` (the saturator's, linear) shapes the four samples of the oversampled
    /// rate; `None` passes them
    #[inline]
    pub fn run(&mut self, x: f32, threshold: Option<f32>) -> f32 {
        let n = OS_PHASE_TAPS;
        self.xp = (self.xp + 1) % n;
        self.xh[self.xp] = x;
        self.xh[self.xp + n] = x;
        // the last `n` inputs, oldest first: the newest is the last element
        let base = self.xp + n;
        let window = &self.xh[base + 1 - n..=base];
        let phases = [0, 1, 2, 3].map(|p| dot_lanes(&self.phase[p], window));
        for u in phases {
            let u = match threshold {
                Some(t) => shape(u, t),
                None => u,
            };
            self.push_v(u);
        }
        // the decimator: the base sample's 4x sample of age `3 + j` for the tap j (the newest 4x sample is age 0)
        let len = self.v.len() / 2;
        let end = self.vp + len - 2;
        let start = end - self.down.len();
        dot_lanes(&self.down, &self.v[start..end])
    }

    #[inline]
    fn push_v(&mut self, u: f32) {
        let len = self.v.len() / 2;
        self.vp = (self.vp + 1) % len;
        self.v[self.vp] = u;
        self.v[self.vp + len] = u;
    }
}

/// The dot product of two equal-length slices, in eight lanes (the reduction the compiler can keep in registers)
#[inline]
pub fn dot_lanes(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut acc = [0.0f32; 8];
    let ca = a.chunks_exact(8);
    let cb = b.chunks_exact(8);
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..8 {
            acc[l] += x[l] * y[l];
        }
    }
    let mut sum: f32 = acc.iter().sum();
    for (x, y) in ra.iter().zip(rb) {
        sum += x * y;
    }
    sum
}

/// The saturator's curve (section 5): the signal passes under the threshold `t` (linear); above it the excess bends
/// toward 1 (0 dBFS) with a tanh knee
#[inline]
pub fn shape(x: f32, t: f32) -> f32 {
    let a = x.abs();
    if a <= t {
        x
    } else {
        let knee = (1.0 - t).max(1e-6);
        let s = t + knee * ((a - t) / knee).tanh();
        s.copysign(x)
    }
}

/// dB of a linear level, floored
#[inline]
pub fn to_db(x: f64) -> f64 {
    20.0 * (x.max(1e-30)).log10()
}

/// Linear from dB
#[inline]
pub fn from_db(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Samples of a time in milliseconds at `rate`
pub fn samples(ms: f64, rate: f64) -> usize {
    (ms * 0.001 * rate).round().max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cascade_settles_at_its_dialled_time() {
        for n in 1..=8 {
            let rate = 48_000.0;
            let mut c = Cascade::curve(n, 0.010, 0.010, rate);
            let mut t90 = None;
            for i in 0..(0.2 * rate) as usize {
                let v = c.step(10.0);
                if v >= 9.0 && t90.is_none() {
                    t90 = Some(i as f64 / rate);
                }
            }
            let t = t90.expect("settles");
            assert!((t - 0.010).abs() < 0.010 * 0.02, "CURVE {n}: 90 % at {t}");
        }
    }

    #[test]
    fn the_window_sum_matches_the_direct_sum() {
        let mut w = Window::new(100, 0.0);
        let mut xs = Vec::new();
        for i in 0..1000u32 {
            let len = (i as usize * 7) % 90;
            w.set_len(len);
            let v = f64::from(i % 13);
            w.push(v);
            xs.push(v);
            let len = w.len();
            let direct: f64 = xs.iter().rev().take(len).sum();
            assert!((w.sum() - direct).abs() < 1e-9, "at {i}");
        }
    }

    #[test]
    fn the_sliding_minimum_covers_the_window() {
        let mut m = Extreme::new(20);
        m.window = 5;
        let xs = [5.0, 3.0, 8.0, 9.0, 7.0, 6.0, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0];
        let mut out = Vec::new();
        for x in xs {
            out.push(m.push_min(x));
        }
        // the minimum of the last six values
        for (i, o) in out.iter().enumerate() {
            let lo = i.saturating_sub(5);
            let want = xs[lo..=i].iter().cloned().fold(f64::INFINITY, f64::min);
            assert_eq!(*o, want, "at {i}");
        }
    }

    #[test]
    fn the_static_curve_is_continuous_at_the_knee_edges() {
        let s = Static { thresh: -20.0, s: 0.75, width: 6.0, vintage: false };
        assert!(s.gr(-23.0).abs() < 1e-12);
        assert!((s.gr(-17.0) - 0.75 * 3.0).abs() < 1e-9);
        assert!((s.gr(-10.0) - 0.75 * 10.0).abs() < 1e-9);
    }

    #[test]
    fn the_oversampler_is_a_delay_of_64_samples() {
        let mut os = Os4::new();
        let mut out = Vec::new();
        for n in 0..400 {
            let x = if n == 100 { 1.0 } else { 0.0 };
            out.push(os.run(x, None));
        }
        let peak = out.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
        assert_eq!(peak, 100 + OS_DELAY);
    }
}
