//! The API 560 ten-band graphic equalizer.
//!
//! [`Api560`], what plays: equations. The unit is the 2520 as an inverting stage (R1 in, R2 feedback, both 10 k) with ten
//! sliders (10 k) from the input to the output, each wiper through a series resonator (L, its resistance, C and a loss
//! resistor) to the summing node (`spice/api560.cir`, whose header says what is read from API's description and what is a
//! reconstruction). With the 2520 ideal the circuit is solved in closed form: the arm of band k carries
//! `I_k = F_k (Ga_k Vin + Gb_k Vout)` with `F_k = 1 / (1 + G_k Z_k)` a band pass (`G_k = Ga_k + Gb_k` the wiper's two
//! conductances, `Z_k` the arm), and the summing node gives
//! `Vout = -(Gin Vin + sum I_k) / Gf`. Each `F_k` is one biquad (bilinear, pre-warped to its band's center, at four times the
//! rate behind half-band pairs); the ten feed one another only through `Vout` (the delay-free loop is solved
//! algebraically, each biquad's direct term in the sum), so the unit costs ten biquads and a division per sample. What
//! follows: the output transformer's low corner, the 2520's soft limit at +28 dBu (API's published clipping; THD
//! under 0.05 % at +20 dBu) by a table, and the unit's noise at API's published levels (-95 dBu with the equalizer out,
//! -90 dBu in). IN/OUT crossfades in 10 ms.
//!
//! [`measure`], the reference: `spice/api560.cir` (the 2520 as a 100 dB, 10 MHz stage, the transformer with its
//! magnetizing inductance and leakage) as a linearized circuit's small-signal response (for the tests).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{exp, log10, pow, tan};
use crate::oversampling::{Downsampler, Upsampler};

use super::noise::{self, Noise};

pub const NETLIST: &str = include_str!("../../spice/api560.cir");

/// The bands' centers (Hz): octaves from 31.25 Hz
pub const FREQUENCIES: [f64; 10] = [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// The sliders' range (dB)
pub const RANGE_DB: f64 = 12.0;

/// R1, R2 and each slider (ohms)
const R_IN: f64 = 10e3;
/// The resonator's series resistance with the inductor's own (ohms), and its Q at its center: chosen (a deduction) so
/// that a band at full travel, the others at their middles, makes +12.5 dB over about one octave (half the boost in dB)
const R_ARM: f64 = 1300.0;
const Q_ARM: f64 = 2.4;
/// The slider's ends (ohms): a wiper never touches the end exactly
const END: f64 = 0.5;
/// The output transformer's magnetizing inductance (H) against the 2520's 40 ohms behind it
const T_HENRIES: f64 = 1.5;
const T_SOURCE: f64 = 40.0;
/// The unit's noise (dBu, 20 Hz to 20 kHz): API's, with the equalizer in and out
const NOISE_IN: f64 = -90.0;
const NOISE_OUT: f64 = -95.0;
const NOISE_BAND: f64 = 20e3;
/// The 2520's clipping, +28 dBu, in the equations' units
const CLIP_DBU: f64 = 28.0;
/// Where the soft limit starts to act (fraction of the clip level)
const KNEE: f64 = 0.25;
const TABLE: usize = 2048;
const TABLE_TOP: f64 = 3.0;

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Api560Settings {
    /// The sliders (dB, -12 to +12), 31 Hz to 16 kHz
    pub bands: [f64; 10],
    /// IN (the equalizer in the path); out is a bypass
    pub engaged: bool,
}

impl Default for Api560Settings {
    fn default() -> Self {
        Self { bands: [0.0; 10], engaged: true }
    }
}

/// A band's inductor (H), its resistance (ohms) and capacitor (F): the netlist's
fn arm_parts(f: f64) -> (f64, f64, f64) {
    let w0 = 2.0 * core::f64::consts::PI * f;
    let l = Q_ARM * R_ARM / w0;
    (l, 60.0 * l.sqrt(), 1.0 / (w0 * w0 * l))
}

/// A band's arm as a fraction of the input's conductance at @p f with the wiper's two conductances (normalized to R1)
/// summing to @p g: `F = 1 / (1 + G Z)`, as (re, im)
fn arm_response(k: usize, f: f64, g: f64) -> (f64, f64) {
    let (l, _, c) = arm_parts(FREQUENCIES[k]);
    let w = 2.0 * core::f64::consts::PI * f;
    let r = R_ARM;
    let (zr, zi) = (r / R_IN, (w * l - 1.0 / (w * c)) / R_IN);
    let (xr, xi) = (1.0 + g * zr, g * zi);
    let m = xr * xr + xi * xi;
    (xr / m, -xi / m)
}

/// The slider's position (0 bottom, 1 top) of band @p k whose peak is @p db with the other sliders at their middles:
/// their resonators load the summing node (`1 + S`, S the sum of their half-conductances through their arms at the
/// band's center), so the marks are what the whole network makes. The taper is the unit's: the slider's marks are the dB
pub fn position(db: f64, k: usize) -> f64 {
    let target = pow(10.0, db.clamp(-RANGE_DB, RANGE_DB) / 20.0);
    let f = FREQUENCIES[k];
    let (mut sr, mut si) = (1.0, 0.0);
    for n in (0..10).filter(|n| *n != k) {
        // (the middle: both conductances 2 R1's, their sum 4)
        let (fr, fi) = arm_response(n, f, 4.0);
        sr += 2.0 * fr;
        si += 2.0 * fi;
    }
    let gain = |p: f64| {
        let (ga, gb) = (1.0 / (1.0 - p), 1.0 / p);
        let (fr, fi) = arm_response(k, f, ga + gb);
        let (nr, ni) = (sr + ga * fr, si + ga * fi);
        let (dr, di) = (sr + gb * fr, si + gb * fi);
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    };
    let (mut lo, mut hi) = (END / R_IN, 1.0 - END / R_IN);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if gain(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// The wiper's two resistances (ohms) at position @p p
fn wiper(p: f64) -> (f64, f64) {
    ((R_IN * (1.0 - p)).max(END), (R_IN * p).max(END))
}

#[derive(Clone, Copy, Debug, Default)]
struct Band {
    /// The arm's inductor, its total series resistance and its capacitor (the unit's own)
    l: f64,
    r: f64,
    c: f64,
    /// The pre-warp constant `w0 / tan(w0 T / 2)` and `w0^2`
    warp: f64,
    w0sq: f64,
    /// The wiper's conductances, normalized to R1
    ga: f64,
    gb: f64,
    /// The biquad: direct term (b0 = -b2), a1, a2
    b0: f64,
    a1: f64,
    a2: f64,
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    z: [[f64; 2]; 10],
    hp_x: f64,
    hp_y: f64,
    noise: Noise,
}

/// A API 560 by its equations (one channel, or a pair alike)
pub struct Api560 {
    bands: [Band; 10],
    channels: Vec<Channel>,
    up: Vec<Upsampler<2>>,
    down: Vec<Downsampler<2>>,
    /// R1 and R2 against the nominal (the unit's own tolerance)
    gin: f64,
    gf: f64,
    /// `Vout = -(num Vin + sum z1) / den` for the settings
    num: f64,
    den: f64,
    hp: f64,
    /// 1 in the path, 0 bypassed, and the step of the crossfade per sample
    mix: f64,
    mix_target: f64,
    mix_step: f64,
    /// The noise, volts-per-unit scaled, with the equalizer in and out
    sigma_in: f64,
    sigma_out: f64,
    clip: f64,
    /// `u - limit(u)` for u from KNEE to TABLE_TOP
    table: Vec<f64>,
    settings: Option<Api560Settings>,
}

impl std::fmt::Debug for Api560 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api560").field("channels", &self.channels.len()).finish_non_exhaustive()
    }
}

/// The soft limit's unit curve, `u / (1 + u^6)^(1/6)`
fn limit(u: f64) -> f64 {
    u / pow(1.0 + pow(u, 6.0), 1.0 / 6.0)
}

impl Api560 {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the nominal unit). Allocates: never on the audio
    /// thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let draw = |seed: u64, k: u64| {
            let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let inner = 4.0 * sample_rate;
        let mut bands = [Band::default(); 10];
        for (k, (b, f)) in bands.iter_mut().zip(FREQUENCIES).enumerate() {
            let (l, dcr, c) = arm_parts(f);
            // Tolerances: the inductor and capacitor 2 % each, the loss resistor 1 % (nominal unit: none)
            let (tl, tc, tr) = match unit {
                Some(s) => (
                    1.0 + 0.02 * draw(s, 10 + k as u64),
                    1.0 + 0.02 * draw(s, 20 + k as u64),
                    1.0 + 0.01 * draw(s, 30 + k as u64),
                ),
                None => (1.0, 1.0, 1.0),
            };
            b.l = l * tl;
            b.c = c * tc;
            b.r = (R_ARM - dcr) * tr + dcr * tl;
            let w0 = 1.0 / (b.l * b.c).sqrt();
            b.w0sq = w0 * w0;
            b.warp = w0 / tan(w0 / (2.0 * inner));
        }
        let (gin, gf) = match unit {
            Some(s) => (1.0 + 0.01 * draw(s, 1), 1.0 + 0.01 * draw(s, 2)),
            None => (1.0, 1.0),
        };
        let clip = noise::dbu_to_volts(CLIP_DBU) * core::f64::consts::SQRT_2 / f64::from(VOLTS_PER_UNIT);
        let table = (0..=TABLE)
            .map(|i| {
                let u = KNEE + (TABLE_TOP - KNEE) * i as f64 / TABLE as f64;
                u - limit(u)
            })
            .collect();
        let sigma = |dbu: f64| noise::white_sigma(dbu, NOISE_BAND, sample_rate) / f64::from(VOLTS_PER_UNIT);
        let seed = unit.unwrap_or(0x560);
        let mut u = Self {
            bands,
            channels: (0..n)
                .map(|c| Channel {
                    z: [[0.0; 2]; 10],
                    hp_x: 0.0,
                    hp_y: 0.0,
                    noise: Noise::new(seed ^ noise::SALT ^ (c as u64).wrapping_mul(0x5851_f42d_4c95_7f2d)),
                })
                .collect(),
            up: (0..n).map(|_| Upsampler::with_passband(sample_rate as f32, 0.42 * sample_rate as f32)).collect(),
            down: (0..n).map(|_| Downsampler::with_passband(sample_rate as f32, 0.42 * sample_rate as f32)).collect(),
            gin,
            gf,
            num: 0.0,
            den: 1.0,
            hp: exp(-(T_SOURCE / T_HENRIES) / inner),
            mix: 1.0,
            mix_target: 1.0,
            mix_step: 1.0 / (0.010 * sample_rate),
            sigma_in: sigma(NOISE_IN),
            sigma_out: sigma(NOISE_OUT),
            clip,
            table,
            settings: None,
        };
        u.set(&Api560Settings::default());
        u.mix = u.mix_target;
        u
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    /// The equations' response (dB) at @p f with the controls at @p s: the continuous circuit's (for tests)
    pub fn response_db(&self, s: &Api560Settings, f: f64) -> f64 {
        if !s.engaged {
            return 0.0;
        }
        let w = 2.0 * core::f64::consts::PI * f;
        let (mut na, mut nb) = (self.gin, 0.0);
        let (mut da, mut db) = (self.gf, 0.0);
        for (k, (b, g)) in self.bands.iter().zip(s.bands).enumerate() {
            let (ra, rb) = wiper(position(g, k));
            let (ga, gb) = (R_IN / ra, R_IN / rb);
            // F = 1 / (1 + G Z), Z = r + j (w l - 1 / (w c)); G in R1's units: Z / R1
            let gt = ga + gb;
            let (zr, zi) = (b.r / R_IN, (w * b.l - 1.0 / (w * b.c)) / R_IN);
            let (xr, xi) = (1.0 + gt * zr, gt * zi);
            let m = xr * xr + xi * xi;
            let (fr, fi) = (xr / m, -xi / m);
            na += ga * fr;
            nb += ga * fi;
            da += gb * fr;
            db += gb * fi;
        }
        10.0 * log10((na * na + nb * nb) / (da * da + db * db))
    }

    pub fn set(&mut self, s: &Api560Settings) {
        if self.settings.as_ref() == Some(s) {
            return;
        }
        self.mix_target = if s.engaged { 1.0 } else { 0.0 };
        let (mut num, mut den) = (self.gin, self.gf);
        for (k, (b, g)) in self.bands.iter_mut().zip(s.bands).enumerate() {
            let (ra, rb) = wiper(position(g, k));
            b.ga = R_IN / ra;
            b.gb = R_IN / rb;
            // F = k s / (s^2 + a s + w0^2): k = 1 / (G L), a = (r + 1/G) / L, G the wiper's conductance in siemens
            let g_siemens = 1.0 / ra + 1.0 / rb;
            let k = 1.0 / (g_siemens * b.l);
            let a = (b.r + 1.0 / g_siemens) / b.l;
            let c = b.warp;
            let d = c * c + a * c + b.w0sq;
            b.b0 = k * c / d;
            b.a1 = 2.0 * (b.w0sq - c * c) / d;
            b.a2 = (c * c - a * c + b.w0sq) / d;
            num += b.b0 * b.ga;
            den += b.b0 * b.gb;
        }
        self.num = num;
        self.den = den;
        self.settings = Some(*s);
    }

    pub fn reset(&mut self) {
        for c in &mut self.channels {
            c.z = [[0.0; 2]; 10];
            c.hp_x = 0.0;
            c.hp_y = 0.0;
            c.noise.reset();
        }
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.mix = self.mix_target;
    }

    /// One inner step of the equalizer: the circuit's equations, the output transformer's corner, the soft limit
    #[inline]
    fn inner(&self, c: &mut Channel, vin: f64) -> f64 {
        let mut s = 0.0;
        for z in &c.z {
            s += z[0];
        }
        let vo = -(self.num * vin + s) / self.den;
        for (b, z) in self.bands.iter().zip(c.z.iter_mut()) {
            let u = b.ga * vin + b.gb * vo;
            let y = b.b0 * u + z[0];
            z[0] = z[1] - b.a1 * y;
            z[1] = -b.b0 * u - b.a2 * y;
        }
        // the transformer: a high pass at its magnetizing corner
        let out = self.hp * (c.hp_y + vo - c.hp_x);
        c.hp_x = vo;
        c.hp_y = out;
        self.soft(out)
    }

    #[inline]
    fn soft(&self, x: f64) -> f64 {
        let u = x.abs() / self.clip;
        if u < KNEE {
            return x;
        }
        let pos = ((u.min(TABLE_TOP) - KNEE) / (TABLE_TOP - KNEE)) * TABLE as f64;
        let i = (pos as usize).min(TABLE - 1);
        let frac = pos - i as f64;
        let d = self.table[i] + (self.table[i + 1] - self.table[i]) * frac;
        let limited = if u >= TABLE_TOP { 1.0 } else { u - d };
        self.clip * limited.copysign(x)
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.len().min(frame.len());
        for c in 0..n {
            let x = frame[c];
            if self.mix == 0.0 && self.mix_target == 0.0 {
                let noise = self.channels[c].noise.sample() * self.sigma_out;
                frame[c] = x + noise as f32;
                continue;
            }
            let mut buffer = [0.0f32; 8];
            self.up[c].process(&mut buffer, x);
            let mut ch = self.channels[c];
            for v in buffer.iter_mut().take(4) {
                *v = self.inner(&mut ch, f64::from(*v)) as f32;
            }
            let wet = f64::from(self.down[c].process(&mut buffer));
            let m = self.mix;
            let level = self.sigma_out + (self.sigma_in - self.sigma_out) * m;
            let noise = ch.noise.sample() * level;
            self.channels[c] = ch;
            frame[c] = (m * wet + (1.0 - m) * f64::from(x) + noise) as f32;
        }
        if self.mix < self.mix_target {
            self.mix = (self.mix + self.mix_step).min(self.mix_target);
        } else if self.mix > self.mix_target {
            self.mix = (self.mix - self.mix_step).max(self.mix_target);
        }
    }
}

struct Reference {
    circuit: Circuit,
    pots: [[ResistorId; 2]; 10],
}

impl Reference {
    fn new(sample_rate: f64) -> Self {
        let netlist = Netlist::parse(NETLIST).expect("api560.cir parses");
        let mut circuit = Circuit::new(&netlist, sample_rate).expect("api560.cir solves");
        let mut pot = |k: usize| {
            [
                circuit.resistor(&format!("RA{}", k + 1)).expect("RA"),
                circuit.resistor(&format!("RB{}", k + 1)).expect("RB"),
            ]
        };
        let pots: [[ResistorId; 2]; 10] = core::array::from_fn(&mut pot);
        circuit.settle(&[0.0]).expect("the 560's operating point");
        circuit.linearize_except(&[]);
        Self { circuit, pots }
    }

    fn set(&mut self, s: &Api560Settings) {
        for (k, (ids, g)) in self.pots.iter().zip(s.bands).enumerate() {
            let (ra, rb) = wiper(position(g, k));
            self.circuit.set_resistance(ids[0], ra);
            self.circuit.set_resistance(ids[1], rb);
        }
    }
}

/// The reference circuit's small-signal response (dB) at @p frequencies with the sliders at @p s: its impulse
/// response, linearized, 1 s at 384 kHz, divided by nothing (the level is the circuit's own: the transformer's and the
/// bridging load's loss included; compare shapes against the flat setting)
pub fn measure(s: &Api560Settings, frequencies: &[f64]) -> Vec<f64> {
    let rate = 384000.0;
    let n = 384000;
    let mut r = Reference::new(rate);
    r.set(s);
    let mut out = [0.0; 3];
    let h: Vec<f64> = (0..n)
        .map(|i| {
            r.circuit.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut out);
            out[0]
        })
        .collect();
    frequencies
        .iter()
        .map(|f| {
            let w = 2.0 * core::f64::consts::PI * f / rate;
            let (mut re, mut im) = (0.0, 0.0);
            for (k, v) in h.iter().enumerate() {
                re += v * crate::math::cos(w * k as f64);
                im -= v * crate::math::sin(w * k as f64);
            }
            10.0 * log10((re * re + im * im).max(1e-30))
        })
        .collect()
}
