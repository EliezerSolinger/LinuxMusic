//! The EMT 140 plate reverberator, by its plate's own equations: modal synthesis of a thin steel plate.
//!
//! The plate: 2 m by 1 m of steel 0.5 mm thick (EMT's), its edges held (simply supported, as the frame's springs
//! and clamps hold it closely enough). Its bending modes: f(m, n) = (pi / 2) sqrt(D / (rho h)) ((m / Lx)^2 + (n /
//! Ly)^2), D = E h^3 / (12 (1 - nu^2)); about 0.2 of them to each hertz (a plate's modal density does not grow with
//! the frequency, a room's does): (S / 2) sqrt(rho h / D), 1.3 to each hertz, some 20 000 from 20 Hz to 16 kHz. All
//! of them would cost most of a core; over 600 Hz, where they lie closer than the ear parts them, a share of them
//! rings in place of all (600 / f of them, chosen by a hash of (m, n) so that the choice has no pattern), each louder
//! by the root of the share's inverse so that the energy stays: some 3400 modes. Each mode a decaying resonance; the driver's place
//! weights how much the input sets each one ringing, each pickup's (two: the 140 ST's stereo) how much of it is heard:
//! sin(m pi x / Lx) sin(n pi y / Ly) at each. The places are estimates of EMT's (the driver off centre, the pickups
//! near opposite corners).
//!
//! The decay: the damping plate (the porous pad the remote's motor moves toward the plate) sets the reverberation time
//! at 500 Hz from 1 to 5 s (EMT's range); the plate's own losses (the air's and the steel's) shorten the highs,
//! T60(f) = T / sqrt(1 + (f / 4 kHz)^2), and the damper's felt the lows a little more (T60 times 0.85 under 100 Hz):
//! estimates, as no measured curve of the 140 was at hand.
//!
//! The driver amplifier and the pickups' preamplifier: a high-pass at 50 Hz and a low-pass at 12 kHz (estimates of
//! the moving-coil driver's and the pickups' bands).

use crate::math::{cos, exp, pow, sin};

/// The plate (SI units)
const LX: f64 = 2.0;
const LY: f64 = 1.0;
const THICKNESS: f64 = 0.0005;
const YOUNG: f64 = 2.0e11;
const POISSON: f64 = 0.3;
const DENSITY: f64 = 7850.0;
/// The driver's and the pickups' places (fractions of the plate's sides)
const DRIVER: (f64, f64) = (0.43, 0.39);
const PICKUPS: [(f64, f64); 2] = [(0.16, 0.22), (0.83, 0.74)];
/// The modes kept: from 20 Hz to this (or 0.45 of the rate)
const TOP: f64 = 16_000.0;
/// Over this, a share of the modes (see the module's notes)
const THIN: f64 = 600.0;
/// The low-latency mode's thinning: over this many Hz a share of 1 / f of the modes rings (a third of the modes the
/// full plate keeps over 600 Hz, each louder by the root of the share's inverse so that the energy stays)
pub const THIN_LOW: f64 = 200.0;
/// The reverberation time's range at 500 Hz (s): the damper closest, farthest
pub const DECAY: (f64, f64) = (1.0, 5.0);
/// The highs' and lows' shortening
const HIGH_CORNER: f64 = 4000.0;
const LOW_FACTOR: f64 = 0.85;

/// The bending stiffness's speed term: (pi / 2) sqrt(D / (rho h))
fn plate_constant() -> f64 {
    let d = YOUNG * THICKNESS * THICKNESS * THICKNESS / (12.0 * (1.0 - POISSON * POISSON));
    0.5 * core::f64::consts::PI * (d / (DENSITY * THICKNESS)).sqrt()
}

/// The mode (m, n)'s frequency (Hz)
pub fn mode_frequency(m: usize, n: usize) -> f64 {
    let (m, n) = (m as f64, n as f64);
    plate_constant() * (m * m / (LX * LX) + n * n / (LY * LY))
}

/// The reverberation time (s) at @p f with the damper set for @p t at 500 Hz
pub fn t60(t: f64, f: f64) -> f64 {
    let low = if f < 100.0 { LOW_FACTOR + (1.0 - LOW_FACTOR) * (f / 100.0) } else { 1.0 };
    let at = |f: f64| (1.0 + (f / HIGH_CORNER) * (f / HIGH_CORNER)).sqrt();
    t * at(500.0) / at(f) * low
}

/// A first-order filter (the bands)
#[derive(Clone, Copy, Debug, Default)]
struct OnePole {
    a: f64,
    high: bool,
    y: f64,
    x: f64,
}

impl OnePole {
    fn new(f: f64, rate: f64, high: bool) -> Self {
        Self { a: exp(-2.0 * core::f64::consts::PI * f / rate), high, ..Default::default() }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        if self.high {
            // y = a (y + x - x')
            self.y = self.a * (self.y + x - self.x);
            self.x = x;
        } else {
            self.y = x + self.a * (self.y - x);
        }
        self.y
    }
}

/// The modes processed together
const LANES: usize = 32;

/// A plate
#[derive(Debug)]
pub struct Emt140 {
    rate: f64,
    /// The modes, struct of arrays: their frequencies (rad per sample), the driver's weight, the pickups' weights,
    /// their poles (radius and the rotation's cosine and sine), their states
    omega: Vec<f64>,
    drive: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    radius: Vec<f32>,
    /// The poles' real and imaginary parts (radius times cosine and sine), padded to a multiple of LANES
    pre: Vec<f32>,
    pim: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    decay: f64,
    gain: f64,
    bands: [OnePole; 3],
}

impl Emt140 {
    /// Allocates and lays out the modes: never on the audio thread
    pub fn new(sample_rate: f64) -> Self {
        Self::with_low_latency(sample_rate, false)
    }

    /// The low-latency mode keeps a lighter share of the modes over [`THIN_LOW`] Hz (a nested subset of the full
    /// plate's: the same hash picks them, the same decay law rings them): about a third of the modes, a third of the cost
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        Self::thinned(sample_rate, if low_latency { THIN_LOW } else { THIN })
    }

    /// A plate thinned over @p thin Hz
    pub fn thinned(sample_rate: f64, thin: f64) -> Self {
        let top = TOP.min(0.45 * sample_rate);
        let mut modes = Vec::new();
        let k = plate_constant();
        let m_max = (LX * (top / k).sqrt()) as usize + 1;
        let n_max = (LY * (top / k).sqrt()) as usize + 1;
        for m in 1..=m_max {
            for n in 1..=n_max {
                let f = mode_frequency(m, n);
                // (the thinning: kept with probability 600 / f over 600 Hz, by a hash of the mode)
                let keep = (thin / f).min(1.0);
                let mut z = (m as u64) << 32 | n as u64;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                let draw = ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
                if (20.0..top).contains(&f) && draw < keep {
                    let louder = 1.0 / keep.sqrt();
                    let shape = |(x, y): (f64, f64)| {
                        sin(m as f64 * core::f64::consts::PI * x) * sin(n as f64 * core::f64::consts::PI * y)
                    };
                    modes.push((f, louder * shape(DRIVER), shape(PICKUPS[0]), shape(PICKUPS[1])));
                }
            }
        }
        modes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let count = modes.len();
        let padded = count.div_ceil(LANES) * LANES;
        let pad = |mut v: Vec<f32>| {
            v.resize(padded, 0.0);
            v
        };
        let w = |f: f64| 2.0 * core::f64::consts::PI * f / sample_rate;
        let mut u = Self {
            rate: sample_rate,
            omega: modes.iter().map(|m| w(m.0)).collect(),
            drive: pad(modes.iter().map(|m| m.1 as f32).collect()),
            left: pad(modes.iter().map(|m| m.2 as f32).collect()),
            right: pad(modes.iter().map(|m| m.3 as f32).collect()),
            radius: vec![0.0; count],
            pre: vec![0.0; padded],
            pim: vec![0.0; padded],
            re: vec![0.0; padded],
            im: vec![0.0; padded],
            decay: 0.0,
            // (calibrated: a steady noise comes out at its own level with the damper at 2.5 s, a longer decay louder as
            // on the plate; a resonator gathers in proportion to the rate: 48 kHz the reference)
            gain: 6.65e-4 * 48_000.0 / sample_rate,
            bands: [
                OnePole::new(50.0, sample_rate, true),
                OnePole::new(12_000.0, sample_rate, false),
                OnePole::default(),
            ],
        };
        u.bands[2] = u.bands[1];
        u.set_decay(2.5);
        u
    }

    /// How many modes ring
    pub fn modes(&self) -> usize {
        self.omega.len()
    }

    /// The damper: the reverberation time at 500 Hz (s), within [`DECAY`]
    pub fn set_decay(&mut self, t: f64) {
        let t = t.clamp(DECAY.0, DECAY.1);
        if t == self.decay {
            return;
        }
        for (i, (r, w)) in self.radius.iter_mut().zip(&self.omega).enumerate() {
            let f = w * self.rate / (2.0 * core::f64::consts::PI);
            // -60 dB over T60: r^(T60 rate) = 10^-3
            let k = pow(10.0, -3.0 / (t60(t, f) * self.rate));
            *r = k as f32;
            self.pre[i] = (k * cos(*w)) as f32;
            self.pim[i] = (k * sin(*w)) as f32;
        }
        self.decay = t;
    }

    pub fn reset(&mut self) {
        self.re.iter_mut().for_each(|v| *v = 0.0);
        self.im.iter_mut().for_each(|v| *v = 0.0);
        self.bands.iter_mut().for_each(|b| {
            b.x = 0.0;
            b.y = 0.0;
        });
    }

    /// One sample in (the driver), the two pickups' out
    #[inline]
    pub fn process(&mut self, input: f64) -> (f64, f64) {
        // (a tiny constant keeps the decayed states out of the denormals, 1e-20 being 400 dB under the signal)
        let x = self.bands[0].run(input) as f32 + 1e-20;
        let (mut l, mut r) = ([0.0f32; LANES], [0.0f32; LANES]);
        // (first the states: elementwise, so the compiler vectorizes it; then the pickups, LANES partial sums each)
        for ((((re, im), pr), pi), dr) in
            self.re.iter_mut().zip(self.im.iter_mut()).zip(&self.pre).zip(&self.pim).zip(&self.drive)
        {
            let (a, b) = (*re, *im);
            *re = pr * a - pi * b + dr * x;
            *im = pi * a + pr * b;
        }
        for ((im, lf), rt) in
            self.im.chunks_exact(LANES).zip(self.left.chunks_exact(LANES)).zip(self.right.chunks_exact(LANES))
        {
            for j in 0..LANES {
                l[j] += lf[j] * im[j];
                r[j] += rt[j] * im[j];
            }
        }
        let (l, r) = (l.iter().sum::<f32>(), r.iter().sum::<f32>());
        let g = self.gain;
        (self.bands[1].run(f64::from(l) * g), self.bands[2].run(f64::from(r) * g))
    }
}
