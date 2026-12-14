//! Fractional delay: a delay line with a modulation-safe Lagrange reader, the Lagrange and Thiran designs, and a
//! Thiran allpass (docs/lm-modeling-architecture.md 4.1).
//!
//! References: Laakso, Valimaki, Karjalainen, Laine, "Splitting the unit delay", IEEE SPM 13(1), 1996; Valimaki,
//! "Discrete-time modeling of acoustic tubes using fractional delay filters", Helsinki UT thesis, 1995.
//!
//! Which interpolator for what:
//! - [`FractionalDelay`] reads with a Lagrange polynomial (an FIR): stable and click-free whatever the delay does
//!   from one sample to the next, so it is the one to modulate (vibrato, pitch glides, flanging). It is not allpass:
//!   its gain falls towards Nyquist, more at a fraction of 0.5.
//! - [`ThiranAllpass`] has unit gain at every frequency and a maximally flat delay at DC. It is the one for a fixed
//!   tuning delay (a string's last fraction of a sample). Its coefficients are not to be swept at audio rate: the
//!   recursive state holds energy of the old delay (use Lagrange to move a delay).
//!
//! Everything is designed in `f64` (`libm`), the signal path is `f32`, no allocation after `new`.

use core::f64::consts::PI;

/// Highest Lagrange order of the readers and designs here.
pub const MAX_LAGRANGE_ORDER: usize = 5;
/// Highest Thiran allpass order.
pub const MAX_THIRAN_ORDER: usize = 4;

/// Lagrange interpolation weights for `N` nodes at `0, 1, .., N-1`, evaluated at `t` (`h[i]` multiplies the node
/// at `i`). Pure `f64`; the weights sum to 1.
pub fn lagrange_weights<const N: usize>(t: f64) -> [f64; N] {
    let mut h = [1.0f64; N];
    for i in 0..N {
        for j in 0..N {
            if j != i {
                h[i] *= (t - j as f64) / (i as f64 - j as f64);
            }
        }
    }
    h
}

/// The weights of a Lagrange *delay* of order `order` (`order + 1` taps `x[n], x[n-1], ..`) for a total delay of
/// `d` samples: the interpolation point is `d` among the nodes `0..=order`, so `d` should lie near `order / 2` and
/// is meant to be in `[0, order]`. Returns the weights in the first `order + 1` entries.
pub fn lagrange_delay_coeffs(order: usize, d: f64) -> [f64; MAX_LAGRANGE_ORDER + 1] {
    let mut out = [0.0; MAX_LAGRANGE_ORDER + 1];
    for i in 0..=order {
        let mut v = 1.0;
        for j in 0..=order {
            if j != i {
                v *= (d - j as f64) / (i as f64 - j as f64);
            }
        }
        out[i] = v;
    }
    out
}

/// Phase delay in samples of the FIR `h` (`h[i]` on `x[n-i]`) at the angular frequency `w` (rad/sample, `0 < w < pi`).
pub fn fir_phase_delay(h: &[f64], w: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &c) in h.iter().enumerate() {
        re += c * libm::cos(w * i as f64);
        im -= c * libm::sin(w * i as f64);
    }
    // The principal value is enough when the delay is below pi / w; add the whole turns of the linear part
    let center = 0.5 * (h.len() as f64 - 1.0);
    let ph = libm::atan2(im, re);
    let mut tau = -ph / w;
    let period = 2.0 * PI / w;
    while tau < center - 0.5 * period {
        tau += period;
    }
    while tau > center + 0.5 * period {
        tau -= period;
    }
    tau
}

/// Gain (magnitude) of the FIR `h` at `w`.
pub fn fir_gain(h: &[f64], w: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &c) in h.iter().enumerate() {
        re += c * libm::cos(w * i as f64);
        im -= c * libm::sin(w * i as f64);
    }
    libm::sqrt(re * re + im * im)
}

/// A delay line with a fractional read, power-of-two sized ring buffer.
///
/// `write` stores the newest sample; `read(d)` returns the sample written `d` writes before the last one
/// (`d = 0` is the last write). Reads need `order / 2 + 1 <= d` for the symmetric Lagrange window when `d` is
/// fractional; smaller delays are clamped to the window's start (the delay is not exact there).
#[derive(Clone, Debug)]
pub struct FractionalDelay {
    buf: Vec<f32>,
    mask: usize,
    /// Index of the most recent write.
    head: usize,
}

impl FractionalDelay {
    /// A line able to delay by up to `max_delay` samples (reads up to `max_delay` are valid). Allocates.
    pub fn new(max_delay: usize) -> Self {
        let n = (max_delay + MAX_LAGRANGE_ORDER + 2).next_power_of_two().max(8);
        Self { buf: vec![0.0; n], mask: n - 1, head: 0 }
    }

    /// Longest valid read delay in samples.
    pub fn max_delay(&self) -> usize {
        self.buf.len() - MAX_LAGRANGE_ORDER - 2
    }

    /// Silence the line.
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    /// Store the next sample.
    #[inline]
    pub fn write(&mut self, x: f32) {
        self.head = (self.head + 1) & self.mask;
        self.buf[self.head] = x;
    }

    /// The sample written `n` writes ago (`n = 0` the last one).
    #[inline]
    pub fn tap(&self, n: usize) -> f32 {
        self.buf[self.head.wrapping_sub(n) & self.mask]
    }

    /// Add `x` to the slot written `d` writes ago, split linearly between the two nearest slots (the adjoint of
    /// [`read_linear`](Self::read_linear): a value injected at a point of a waveguide).
    #[inline]
    pub fn add_at(&mut self, d: f64, x: f32) {
        let d = d.max(0.0);
        let i = d as usize;
        let fr = (d - i as f64) as f32;
        let a = self.head.wrapping_sub(i) & self.mask;
        let b = self.head.wrapping_sub(i + 1) & self.mask;
        self.buf[a] += x * (1.0 - fr);
        self.buf[b] += x * fr;
    }

    /// Add `x` to the slot written `n` writes ago (the whole-sample case of [`add_at`](Self::add_at), without the
    /// fractional split: `add_at(n as f64, x)` and this give the same buffer).
    #[inline]
    pub fn add_tap(&mut self, n: usize, x: f32) {
        let a = self.head.wrapping_sub(n) & self.mask;
        self.buf[a] += x;
    }

    /// Linear interpolation read at a delay of `d >= 0` samples.
    #[inline]
    pub fn read_linear(&self, d: f64) -> f32 {
        let d = d.max(0.0);
        let i = d as usize;
        let fr = (d - i as f64) as f32;
        let a = self.tap(i);
        let b = self.tap(i + 1);
        a + (b - a) * fr
    }

    /// Third-order (4-point) Lagrange read at a delay of `d >= 1` samples (the window is the taps
    /// `floor(d) - 1 ..= floor(d) + 2`, the fractional part in `[0, 1)` at its centre).
    #[inline]
    pub fn read3(&self, d: f64) -> f32 {
        let d = d.max(1.0);
        let m = d as usize;
        let delta = d - m as f64;
        let h = lagrange_weights::<4>(1.0 + delta);
        // nodes 0..3 are the delays m-1 .. m+2
        let base = self.head.wrapping_sub(m - 1);
        let mut acc = 0.0f32;
        for (i, &c) in h.iter().enumerate() {
            acc += c as f32 * self.buf[base.wrapping_sub(i) & self.mask];
        }
        acc
    }

    /// Read with Lagrange weights given by the caller for the 4-point window of [`read3`](Self::read3): `m` is
    /// the integer part (`>= 1`), `h` the weights of the nodes at delays `m-1 ..= m+2` (computed once for a
    /// delay that stays fixed, then no per-sample trigonometry or divisions).
    #[inline]
    pub fn read3_with(&self, m: usize, h: &[f32; 4]) -> f32 {
        let base = self.head.wrapping_sub(m - 1);
        let mut acc = 0.0f32;
        for (i, &c) in h.iter().enumerate() {
            acc += c * self.buf[base.wrapping_sub(i) & self.mask];
        }
        acc
    }
}

/// The 4-point weights of a read at the delay `d` (see [`FractionalDelay::read3_with`]): `(m, weights)`.
pub fn read3_weights(d: f64) -> (usize, [f32; 4]) {
    let d = d.max(1.0);
    let m = d as usize;
    let h = lagrange_weights::<4>(1.0 + (d - m as f64));
    (m, [h[0] as f32, h[1] as f32, h[2] as f32, h[3] as f32])
}

/// Phase delay in samples of the 4-point read at `d` at the angular frequency `w` (rad/sample).
pub fn read3_phase_delay(d: f64, w: f64) -> f64 {
    let d = d.max(1.0);
    let m = d as usize;
    let h = lagrange_weights::<4>(1.0 + (d - m as f64));
    // taps at delays m-1 ..= m+2: an FIR starting at m-1
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &c) in h.iter().enumerate() {
        let k = (m - 1 + i) as f64;
        re += c * libm::cos(w * k);
        im -= c * libm::sin(w * k);
    }
    let tau = -libm::atan2(im, re) / w;
    let period = 2.0 * PI / w;
    let center = d;
    let mut t = tau;
    while t < center - 0.5 * period {
        t += period;
    }
    while t > center + 0.5 * period {
        t -= period;
    }
    t
}

/// Gain of the 4-point read at `d` at `w`.
pub fn read3_gain(d: f64, w: f64) -> f64 {
    let d = d.max(1.0);
    let m = d as usize;
    let h = lagrange_weights::<4>(1.0 + (d - m as f64));
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &c) in h.iter().enumerate() {
        let k = (m - 1 + i) as f64;
        re += c * libm::cos(w * k);
        im -= c * libm::sin(w * k);
    }
    libm::sqrt(re * re + im * im)
}

/// The delay `d` of a 4-point read whose phase delay at `w` is exactly `target` (Lagrange's own delay is only
/// exact at DC): a fixed-point iteration, a few steps. `target` should be at least 1.
pub fn read3_delay_for_phase_delay(target: f64, w: f64) -> f64 {
    let mut d = target.max(1.0);
    for _ in 0..6 {
        let t = read3_phase_delay(d, w);
        let err = target - t;
        d += err;
        if err.abs() < 1e-12 {
            break;
        }
    }
    d.max(1.0)
}

/// Thiran allpass denominator coefficients `a[1..=order]` (`a[0] = 1`) for a delay of `d` samples (DC-flat group
/// delay, unit gain, stable for `d > order - 1`; best for `d` close to `order`). Laakso et al. eq. (45).
pub fn thiran_coeffs(order: usize, d: f64) -> [f64; MAX_THIRAN_ORDER + 1] {
    let mut a = [0.0; MAX_THIRAN_ORDER + 1];
    a[0] = 1.0;
    let n = order as f64;
    for k in 1..=order {
        // a_k = (-1)^k C(N,k) prod_{i=0..N} (D - N + i) / (D - N + k + i)
        let mut c = 1.0;
        // binomial
        for i in 0..k {
            c *= (n - i as f64) / (i as f64 + 1.0);
        }
        let mut prod = 1.0;
        for i in 0..=order {
            prod *= (d - n + i as f64) / (d - n + k as f64 + i as f64);
        }
        a[k] = if k % 2 == 0 { c * prod } else { -c * prod };
    }
    a
}

/// First-order allpass `(a + z^-1) / (1 + a z^-1)` whose phase delay at the angular frequency `w` is exactly `d`
/// samples (tuning exact at one frequency, the fundamental, instead of at DC). Needs `0 < w * d < pi`.
pub fn allpass1_coeff_at(w: f64, d: f64) -> f64 {
    let t0 = libm::tan(0.5 * w);
    let t1 = libm::tan(0.5 * w * d);
    (t0 - t1) / (t0 + t1)
}

/// Phase delay in samples of the first-order allpass `(a + z^-1) / (1 + a z^-1)` at `w`.
pub fn allpass1_phase_delay(a: f64, w: f64) -> f64 {
    2.0 / w * libm::atan2((1.0 - a) * libm::sin(0.5 * w), (1.0 + a) * libm::cos(0.5 * w))
}

/// Group delay in samples of the first-order allpass `(a + z^-1) / (1 + a z^-1)` at `w`.
pub fn allpass1_group_delay(a: f64, w: f64) -> f64 {
    (1.0 - a * a) / (1.0 + a * a + 2.0 * a * libm::cos(w))
}

/// Phase delay in samples of an allpass with denominator `a[0..=order]` (`a[0] = 1`, numerator the reverse) at `w`.
pub fn allpass_phase_delay(a: &[f64], w: f64) -> f64 {
    // phase of A(e^{-jw}) is -atan(...) ; the allpass phase is -N w + 2 * arg(conj(A))... computed as
    // phi = -N w - 2 arg A(e^{-jw}), then delay = -phi / w (A = sum a_k e^{-jwk})
    let n = a.len() - 1;
    let (mut re, mut im) = (0.0, 0.0);
    for (k, &c) in a.iter().enumerate() {
        re += c * libm::cos(w * k as f64);
        im -= c * libm::sin(w * k as f64);
    }
    let arg = libm::atan2(im, re);
    (n as f64 * w + 2.0 * arg) / w
}

/// A Thiran allpass of order 1..=4 for a fixed fractional delay (transposed direct form II, `f32` state, the
/// coefficients designed in `f64`).
#[derive(Clone, Copy, Debug)]
pub struct ThiranAllpass {
    order: usize,
    a: [f32; MAX_THIRAN_ORDER + 1],
    s: [f32; MAX_THIRAN_ORDER],
}

impl ThiranAllpass {
    /// An allpass of `order` (1..=4, clamped) for a delay of `d` samples; `d` is raised to `order - 0.5` if it
    /// would make the filter unstable (`d <= order - 1`).
    pub fn new(order: usize, d: f64) -> Self {
        let order = order.clamp(1, MAX_THIRAN_ORDER);
        let mut f = Self { order, a: [0.0; MAX_THIRAN_ORDER + 1], s: [0.0; MAX_THIRAN_ORDER] };
        f.set_delay(d);
        f
    }

    /// Design for the delay `d` again, keeping the state. Not for audio-rate modulation.
    pub fn set_delay(&mut self, d: f64) {
        let d = d.max(self.order as f64 - 0.5);
        let a = thiran_coeffs(self.order, d);
        for k in 0..=self.order {
            self.a[k] = a[k] as f32;
        }
    }

    /// Silence the state.
    pub fn reset(&mut self) {
        self.s = [0.0; MAX_THIRAN_ORDER];
    }

    /// One sample.
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let n = self.order;
        // numerator is the reverse of the denominator: n_k = a_{N-k}
        let y = self.a[n] * x + self.s[0];
        for i in 0..n - 1 {
            self.s[i] = self.a[n - 1 - i] * x + self.s[i + 1] - self.a[i + 1] * y;
        }
        self.s[n - 1] = self.a[0] * x - self.a[n] * y;
        if y.abs() < 1e-20 { 0.0 } else { y }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lagrange_weights_sum_to_one_and_hit_nodes() {
        let h = lagrange_weights::<4>(1.37);
        assert!((h.iter().sum::<f64>() - 1.0).abs() < 1e-14);
        let h = lagrange_weights::<4>(2.0);
        assert!((h[2] - 1.0).abs() < 1e-14 && h[0].abs() < 1e-14);
    }

    #[test]
    fn lagrange_delay_phase_delay_is_flat_near_dc() {
        for &d in &[1.5, 1.8, 2.2] {
            let h = lagrange_delay_coeffs(3, d);
            let tau = fir_phase_delay(&h[..4], 0.01);
            assert!((tau - d).abs() < 1e-4, "{tau} vs {d}");
        }
    }

    #[test]
    fn read3_returns_exact_delay_of_a_sine() {
        let mut dl = FractionalDelay::new(64);
        let w = 0.05f64;
        let d = 20.37;
        let mut worst = 0.0f64;
        for n in 0..2000 {
            dl.write(libm::sin(w * n as f64) as f32);
            if n > 40 {
                let want = libm::sin(w * (n as f64 - d));
                worst = worst.max((dl.read3(d) as f64 - want).abs());
            }
        }
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn read3_with_matches_read3_and_integer_delay_is_exact() {
        let mut dl = FractionalDelay::new(64);
        for n in 0..100 {
            dl.write((n as f32 * 0.37).sin());
        }
        let (m, h) = read3_weights(12.3);
        assert!((dl.read3_with(m, &h) - dl.read3(12.3)).abs() < 1e-7);
        assert_eq!(dl.read3(7.0), dl.tap(7));
    }

    #[test]
    fn delay_for_phase_delay_is_exact_at_the_frequency() {
        for &(target, w) in &[(40.4, 0.05), (100.25, 0.0131), (9.7, 0.9)] {
            let d = read3_delay_for_phase_delay(target, w);
            assert!((read3_phase_delay(d, w) - target).abs() < 1e-9);
        }
    }

    #[test]
    fn modulating_the_delay_is_bounded_and_clickless() {
        // a sine through a swept delay: the output never exceeds the input amplitude by more than the
        // interpolation overshoot, and has no jumps larger than the slope bound
        let mut dl = FractionalDelay::new(256);
        let mut prev = 0.0f32;
        let mut worst_jump = 0.0f32;
        let w = 0.1f64;
        for n in 0..20000 {
            dl.write(libm::sin(w * n as f64) as f32);
            let d = 100.0 + 30.0 * libm::sin(0.0007 * n as f64);
            let y = dl.read3(d);
            assert!(y.abs() < 1.05);
            if n > 300 {
                worst_jump = worst_jump.max((y - prev).abs());
            }
            prev = y;
        }
        assert!(worst_jump < 0.2, "{worst_jump}");
    }

    #[test]
    fn thiran_first_order_matches_closed_form() {
        let a = thiran_coeffs(1, 0.7);
        assert!((a[1] - (1.0 - 0.7) / (1.0 + 0.7)).abs() < 1e-14);
    }

    #[test]
    fn thiran_delay_is_flat_at_dc_for_every_order() {
        for order in 1..=4usize {
            let d = order as f64 + 0.3;
            let a = thiran_coeffs(order, d);
            let tau = allpass_phase_delay(&a[..=order], 1e-3);
            assert!((tau - d).abs() < 1e-5, "order {order}: {tau} vs {d}");
        }
    }

    #[test]
    fn thiran_is_unit_gain_and_stable() {
        for order in 1..=4usize {
            let mut f = ThiranAllpass::new(order, order as f64 + 0.4);
            // impulse response energy equals 1 (allpass) and decays
            let mut e = 0.0f64;
            let mut last = 0.0f32;
            for n in 0..4000 {
                let y = f.tick(if n == 0 { 1.0 } else { 0.0 });
                e += f64::from(y) * f64::from(y);
                last = y;
            }
            assert!((e - 1.0).abs() < 1e-4, "order {order}: energy {e}");
            assert!(last.abs() < 1e-6);
        }
    }

    #[test]
    fn thiran_filter_delays_a_low_sine_by_d() {
        let mut f = ThiranAllpass::new(2, 2.35);
        let w = 0.02f64;
        let mut worst = 0.0f64;
        for n in 0..3000 {
            let y = f.tick(libm::sin(w * n as f64) as f32);
            if n > 200 {
                worst = worst.max((f64::from(y) - libm::sin(w * (n as f64 - 2.35))).abs());
            }
        }
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn allpass1_exact_at_the_design_frequency() {
        for &(w, d) in &[(0.05, 0.6), (0.3, 1.2), (1.0, 0.9)] {
            let a = allpass1_coeff_at(w, d);
            assert!((allpass1_phase_delay(a, w) - d).abs() < 1e-12);
        }
    }

    #[test]
    fn allpass1_group_delay_is_the_phase_derivative() {
        let (a, w, h) = (0.3, 0.7, 1e-6);
        let ph = |w: f64| allpass1_phase_delay(a, w) * w;
        let num = (ph(w + h) - ph(w - h)) / (2.0 * h);
        assert!((num - allpass1_group_delay(a, w)).abs() < 1e-6);
    }

    #[test]
    fn add_at_and_read_linear_are_adjoint() {
        let mut dl = FractionalDelay::new(32);
        dl.write(0.0);
        dl.add_at(3.25, 1.0);
        dl.write(0.0);
        let total: f32 = (0..8).map(|n| dl.tap(n)).sum();
        assert!((total - 1.0).abs() < 1e-6);
    }

    #[test]
    fn silence_stays_silent() {
        let mut f = ThiranAllpass::new(3, 3.2);
        for _ in 0..100 {
            assert_eq!(f.tick(0.0), 0.0);
        }
    }
}
