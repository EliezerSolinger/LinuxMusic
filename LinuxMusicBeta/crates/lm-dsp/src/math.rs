//! The math the DSP uses: the pure `libm` crate, so that a render gives the same samples on every distribution
//! (interfaces.md, V2), and the level conversions.

pub use core::f32::consts as f32c;
pub use core::f64::consts as f64c;

// Single precision
#[inline]
pub fn expf(x: f32) -> f32 {
    libm::expf(x)
}
#[inline]
pub fn logf(x: f32) -> f32 {
    libm::logf(x)
}
#[inline]
pub fn log10f(x: f32) -> f32 {
    libm::log10f(x)
}
#[inline]
pub fn log1pf(x: f32) -> f32 {
    libm::log1pf(x)
}
#[inline]
pub fn log2f(x: f32) -> f32 {
    libm::log2f(x)
}
#[inline]
pub fn exp2f(x: f32) -> f32 {
    libm::exp2f(x)
}
#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}
#[inline]
pub fn tanhf(x: f32) -> f32 {
    libm::tanhf(x)
}
#[inline]
pub fn sinf(x: f32) -> f32 {
    libm::sinf(x)
}
#[inline]
pub fn cosf(x: f32) -> f32 {
    libm::cosf(x)
}
#[inline]
pub fn tanf(x: f32) -> f32 {
    libm::tanf(x)
}

// Double precision
#[inline]
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}
#[inline]
pub fn exp2(x: f64) -> f64 {
    libm::exp2(x)
}
#[inline]
pub fn log2(x: f64) -> f64 {
    libm::log2(x)
}
#[inline]
pub fn hypotf(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}
#[inline]
pub fn log(x: f64) -> f64 {
    libm::log(x)
}
#[inline]
pub fn log1p(x: f64) -> f64 {
    libm::log1p(x)
}
#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}
#[inline]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}
#[inline]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}
#[inline]
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}
#[inline]
pub fn cosh(x: f64) -> f64 {
    libm::cosh(x)
}
#[inline]
pub fn tanh(x: f64) -> f64 {
    libm::tanh(x)
}
#[inline]
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
#[inline]
pub fn log10(x: f64) -> f64 {
    libm::log10(x)
}
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}

/// Linear amplitude to dBFS, 1.0 being 0 dBFS (the legacy `ampToDbfs`: `ln(x) / ln 10 * 20` in single precision)
#[inline]
pub fn amp_to_dbfs(amplitude: f32) -> f32 {
    logf(amplitude) * (1.0 / f64c::LN_10) as f32 * 20.0
}

/// dBFS to linear amplitude (the legacy `dbfsToAmp`: `e^(ln 10 * dB / 20)` in single precision)
#[inline]
pub fn dbfs_to_amp(dbfs: f32) -> f32 {
    expf(f32c::LN_10 * (dbfs * 0.05))
}

/// The one-pole smoothing coefficient for a time constant of @p seconds at @p rate: `1 - e^(-1 / (s rate))`, or 1
/// (no smoothing) for no time
#[inline]
pub fn one_pole(seconds: f32, rate: f32) -> f32 {
    if seconds > 0.0 { 1.0 - expf(-1.0 / (seconds * rate)) } else { 1.0 }
}

/// A complex number, enough for evaluating filter responses
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const ONE: Complex = Complex { re: 1.0, im: 0.0 };

    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    /// `e^(i angle)` times @p magnitude
    pub fn polar(magnitude: f64, angle: f64) -> Self {
        Self { re: magnitude * cos(angle), im: magnitude * sin(angle) }
    }
    pub fn abs(self) -> f64 {
        hypot(self.re, self.im)
    }
}

impl core::ops::Add for Complex {
    type Output = Complex;
    fn add(self, o: Complex) -> Complex {
        Complex::new(self.re + o.re, self.im + o.im)
    }
}
impl core::ops::Add<f64> for Complex {
    type Output = Complex;
    fn add(self, o: f64) -> Complex {
        Complex::new(self.re + o, self.im)
    }
}
impl core::ops::Sub<f64> for Complex {
    type Output = Complex;
    fn sub(self, o: f64) -> Complex {
        Complex::new(self.re - o, self.im)
    }
}
impl core::ops::AddAssign for Complex {
    fn add_assign(&mut self, o: Complex) {
        *self = *self + o;
    }
}
impl core::ops::Mul for Complex {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}
impl core::ops::Mul<Complex> for f64 {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex::new(self * o.re, self * o.im)
    }
}
impl core::ops::Div for Complex {
    type Output = Complex;
    fn div(self, o: Complex) -> Complex {
        let d = o.re * o.re + o.im * o.im;
        Complex::new((self.re * o.re + self.im * o.im) / d, (self.im * o.re - self.re * o.im) / d)
    }
}

/// 4-point Hermite interpolation between @p x1 and @p x2 (the legacy `hermiteInterpolate`)
#[inline]
pub fn hermite(x0: f32, x1: f32, x2: f32, x3: f32, frac: f32) -> f32 {
    let frsq = frac * frac;
    let frsq2 = 2.0 * frsq;
    ((x2 - x0) * 0.5) * (frac * (frsq + 1.0) - frsq2)
        + (frsq2 * frac - 3.0 * frsq) * (x1 - x2)
        + frsq2 * (frac - 1.0) * ((x3 - x1) * 0.25)
        + x1
}

/// The legacy program's `fastRand` generator (its linear congruence, a per-thread state there): for the ports whose
/// randomness the A/B follows draw for draw, seeded by their host
#[derive(Clone, Copy, Debug)]
pub struct LegacyRand(u64);

impl LegacyRand {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// 0 to 32767
    #[inline]
    pub fn draw(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((self.0 / 65_536) % 32_768) as i32
    }

    /// [0, @p upper) (`fastRand(float)`)
    #[inline]
    pub fn below(&mut self, upper: f32) -> f32 {
        self.draw() as f32 * upper * (1.0f64 / 32_768.0) as f32
    }

    /// [0, @p upper) (`fastRand(int)`)
    #[inline]
    pub fn below_int(&mut self, upper: i32) -> i32 {
        (self.draw() as f32 * upper as f32 * (1.0f32 / 32_768.0)) as i32
    }

    /// [0, @p upper] (`fastRandInc(float)`)
    #[inline]
    pub fn inclusive(&mut self, upper: f32) -> f32 {
        self.draw() as f32 * upper * (1.0f64 / 32_767.0) as f32
    }
}

/// `tanh` by a cubic Hermite table (the slope is 1 - y^2) of 512 uniform nodes up to 9, where f32 has already rounded
/// it to 1: the error is under 1e-8 (below f32's own rounding), and no exponential is evaluated per sample
#[derive(Debug)]
pub struct TanhTable {
    /// Each segment's y0, c1, c2, c3 for y = y0 + t (c1 + t (c2 + t c3)), t the fraction of the segment
    nodes: Vec<[f32; 4]>,
    /// The same for `ln(1 + exp(-2 a))` (its slope is `tanh(a) - 1`)
    softplus: Vec<[f32; 4]>,
}

const TANH_NODES: usize = 512;
const TANH_MAX: f32 = 9.0;

impl TanhTable {
    fn new() -> Self {
        let h = TANH_MAX as f64 / TANH_NODES as f64;
        let node = |k: usize| {
            let y = tanh(h * k as f64);
            (y, 1.0 - y * y)
        };
        let nodes = (0..=TANH_NODES)
            .map(|k| {
                let ((y0, d0), (y1, d1)) = (node(k), node(k + 1));
                let dy = y1 - y0;
                [y0, h * d0, 3.0 * dy - h * (2.0 * d0 + d1), h * (d0 + d1) - 2.0 * dy].map(|v| v as f32)
            })
            .collect();
        let sp_node = |k: usize| {
            let a = h * k as f64;
            ((-2.0 * a).exp().ln_1p(), tanh(a) - 1.0)
        };
        let softplus = (0..=TANH_NODES)
            .map(|k| {
                let ((y0, d0), (y1, d1)) = (sp_node(k), sp_node(k + 1));
                let dy = y1 - y0;
                [y0, h * d0, 3.0 * dy - h * (2.0 * d0 + d1), h * (d0 + d1) - 2.0 * dy].map(|v| v as f32)
            })
            .collect();
        Self { nodes, softplus }
    }

    /// `ln(1 + exp(-2 a))` for `a` of 0 or more, within 1e-8 (past 9 it is under 2e-8 and reads 0)
    #[inline]
    pub fn softplus2(&self, a: f32) -> f32 {
        if !(a < TANH_MAX) {
            return 0.0;
        }
        let u = a * (TANH_NODES as f32 / TANH_MAX);
        let k = u as usize;
        let t = u - k as f32;
        let [y0, c1, c2, c3] = self.softplus[k];
        y0 + t * (c1 + t * (c2 + t * c3))
    }

    /// The shared table, built on first use
    #[inline]
    pub fn get() -> &'static TanhTable {
        static TABLE: std::sync::OnceLock<TanhTable> = std::sync::OnceLock::new();
        TABLE.get_or_init(TanhTable::new)
    }

    /// tanh(x), within 1e-8 of the exact value (NaN gives NaN)
    #[inline]
    pub fn tanh(&self, x: f32) -> f32 {
        let a = x.abs();
        if !(a < TANH_MAX) {
            return if a.is_nan() { a } else { 1.0f32.copysign(x) };
        }
        let u = a * (TANH_NODES as f32 / TANH_MAX);
        let k = u as usize;
        let t = u - k as f32;
        let [y0, c1, c2, c3] = self.nodes[k];
        (y0 + t * (c1 + t * (c2 + t * c3))).copysign(x)
    }
}

/// Builds the shared tables ([`TanhTable`], [`SinTable`]) now: a plugin calls it where it is built, so that the audio
/// thread never meets the first use (the build allocates)
pub fn warm_tables() {
    TanhTable::get();
    SinTable::get();
}

/// `tanhf` by the shared table ([`TanhTable`]); where it is called in a loop, hold `TanhTable::get()` outside it
#[inline]
pub fn fast_tanhf(x: f32) -> f32 {
    TanhTable::get().tanh(x)
}

/// A dot product of `a` and the first `N` of `b` (`N` a multiple of 8) in eight independent partial sums, so that it
/// vectorizes (the sum differs from a serial one by f32 rounding)
#[inline]
pub fn dot8<const N: usize>(a: &[f32; N], b: &[f32]) -> f32 {
    const { assert!(N % 8 == 0) };
    let mut acc = [0.0f32; 8];
    for (ca, cb) in a.chunks_exact(8).zip(b[..N].chunks_exact(8)) {
        for l in 0..8 {
            acc[l] += ca[l] * cb[l];
        }
    }
    ((acc[0] + acc[4]) + (acc[1] + acc[5])) + ((acc[2] + acc[6]) + (acc[3] + acc[7]))
}

/// One turn of the sine by a cubic Hermite table (the slope is the cosine) of 512 nodes: the error is under 1e-9, f32
/// rounding being the larger, and no `sin` is evaluated per sample
#[derive(Debug)]
pub struct SinTable {
    /// Each segment's y0, c1, c2, c3 for y = y0 + t (c1 + t (c2 + t c3)), t the fraction of the segment
    nodes: Vec<[f32; 4]>,
}

const SIN_NODES: usize = 512;

impl SinTable {
    fn new() -> Self {
        let h = std::f64::consts::TAU / SIN_NODES as f64;
        let node = |k: usize| ((h * k as f64).sin(), (h * k as f64).cos());
        let nodes = (0..SIN_NODES)
            .map(|k| {
                let ((y0, c0), (y1, c1)) = (node(k), node(k + 1));
                let dy = y1 - y0;
                [y0, h * c0, 3.0 * dy - h * (2.0 * c0 + c1), h * (c0 + c1) - 2.0 * dy].map(|v| v as f32)
            })
            .collect();
        Self { nodes }
    }

    /// The shared table, built on first use
    #[inline]
    pub fn get() -> &'static SinTable {
        static TABLE: std::sync::OnceLock<SinTable> = std::sync::OnceLock::new();
        TABLE.get_or_init(SinTable::new)
    }

    /// sin(2 pi turns), for any finite `turns` (reduced to its fraction)
    #[inline]
    pub fn sin_turns(&self, turns: f32) -> f32 {
        let f = turns - turns.floor();
        let u = f * SIN_NODES as f32;
        let k = (u as usize).min(SIN_NODES - 1);
        let t = u - k as f32;
        let [y0, c1, c2, c3] = self.nodes[k];
        y0 + t * (c1 + t * (c2 + t * c3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_round_trip() {
        for db in [-60.0f32, -18.0, -6.0, 0.0, 6.0, 24.0] {
            assert!((amp_to_dbfs(dbfs_to_amp(db)) - db).abs() < 1e-4);
        }
        assert!((dbfs_to_amp(-6.0) - 0.501_187).abs() < 1e-5);
    }

    #[test]
    fn tanh_table_matches_libm() {
        let mut worst = 0.0f32;
        let mut x = -12.0f32;
        while x < 12.0 {
            worst = worst.max((fast_tanhf(x) - tanhf(x)).abs());
            x += 0.000_731;
        }
        assert!(worst < 1.5e-7, "tanh table off by {worst}");
        assert!(fast_tanhf(f32::NAN).is_nan());
        let tab = TanhTable::get();
        let mut worst = 0.0f32;
        let mut a = 0.0f32;
        while a < 12.0 {
            worst = worst.max((tab.softplus2(a) - (-2.0 * a).exp().ln_1p()).abs());
            a += 0.000_913;
        }
        assert!(worst < 1.5e-7, "softplus table off by {worst}");
    }

    #[test]
    fn sin_table_matches_libm() {
        let tab = SinTable::get();
        let mut worst = 0.0f32;
        let mut p = -2.0f32;
        while p < 2.0 {
            worst = worst.max((tab.sin_turns(p) - sinf(std::f32::consts::TAU * p)).abs());
            p += 0.000_137;
        }
        assert!(worst < 1.5e-6, "sin table off by {worst}");
    }
}
