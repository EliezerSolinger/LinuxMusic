//! The API 550A (three bands) and 550B (four bands) reciprocal, proportional-Q equalizers: one engine, two units.
//!
//! The topology is API's published description: every band a switched LC branch round one inverting discrete op-amp
//! (the 2520 class), in parallel with the input resistor to boost and with the feedback resistor to cut. With the branch's
//! impedance `Zb` the gain is `1 + R/Zb` boosting and `1/(1 + R/Zb)` cutting: the same branch both ways, so a cut
//! undoes a boost (reciprocal), and the branch's series resistance, which the boost/cut step sets (`Rt = R/(G-1)`,
//! G the step's gain at the centre), is also what damps the resonance: the Q follows the gain (proportional Q: narrow at
//! large boost or cut, wide at small). The bands share the one amplifier, so they combine as
//! `(1 + sum of the boosts) / (1 + sum of the cuts)`, not as a cascade.
//!
//! [`Api550`], what plays: that ratio's sections by their equations (each branch's admittance `R/Zb` a biquad, the
//! amplifier's feedthrough solved in closed form), at four times the rate, then the amplifier's own rail
//! limiting. [`Api550Circuit`], the reference: the circuit (`spice/api550a.cir`, `api550b.cir`) solved per sample
//! (the amplifier a transconductance with its pole, diode clamps at the rails). Not for the audio thread.
//!
//! What is read and what is reconstructed (docs/analogicos.md): the topology, the frequency tables and the step gains are
//! API's / the manuals' (the 550A's gains from the UAD emulation manual, its frequencies from API's own page and photo of the
//! panel, seven positions a band; the 550B's from API's data sheet); API's drawing is not published readable, so the part values (R, L, C, inductor Q) are ours, chosen to give
//! the published behaviour (12 dB, Q narrowing with gain), and the shelves' corners are a deduction.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak.

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{Complex, cos, sin, tan};
use crate::oversampling::{Downsampler, Upsampler};

use super::noise::{Noise, SALT, white_sigma};

pub const NETLIST_A: &str = include_str!("../../spice/api550a.cir");
pub const NETLIST_B: &str = include_str!("../../spice/api550b.cir");

/// The branches' reference resistor (the input and the feedback resistor)
pub const R: f64 = 1000.0;
/// The boost/cut steps' gain at the centre, dB: off, then 2, 4, 6, 9, 12 (the UAD manual's table of the 550A; the
/// 550B's data sheet gives only the 12 dB)
pub const STEPS_DB: [f64; 6] = [0.0, 2.0, 4.0, 6.0, 9.0, 12.0];
/// The inductors' Q at their centre frequency
const INDUCTOR_Q: f64 = 40.0;

/// The 550A's three bands and the 550B's four
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    A,
    B,
}

/// What a band's switch does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    /// Peaking only
    None,
    /// The band can be a low shelf (its frequency the corner)
    Low,
    /// The band can be a high shelf
    High,
}

#[derive(Debug)]
pub struct BandSpec {
    pub name: &'static str,
    pub frequencies: &'static [f64],
    pub shelf: Shelf,
}

const BANDS_A: [BandSpec; 3] = [
    BandSpec { name: "low", frequencies: &[30.0, 40.0, 50.0, 100.0, 200.0, 300.0, 400.0], shelf: Shelf::Low },
    BandSpec { name: "mid", frequencies: &[200.0, 400.0, 600.0, 800.0, 1500.0, 3000.0, 5000.0], shelf: Shelf::None },
    BandSpec { name: "high", frequencies: &[2500.0, 5000.0, 7000.0, 10000.0, 12500.0, 15000.0, 20000.0], shelf: Shelf::High },
];
const BANDS_B: [BandSpec; 4] = [
    BandSpec { name: "low", frequencies: &[30.0, 40.0, 50.0, 100.0, 200.0, 300.0, 400.0], shelf: Shelf::Low },
    BandSpec { name: "lowMid", frequencies: &[75.0, 150.0, 180.0, 240.0, 500.0, 700.0, 1000.0], shelf: Shelf::None },
    BandSpec { name: "highMid", frequencies: &[800.0, 1500.0, 3000.0, 5000.0, 8000.0, 10000.0, 12500.0], shelf: Shelf::None },
    BandSpec { name: "high", frequencies: &[2500.0, 5000.0, 7000.0, 10000.0, 12500.0, 15000.0, 20000.0], shelf: Shelf::High },
];

impl Model {
    pub fn bands(self) -> &'static [BandSpec] {
        match self {
            Model::A => &BANDS_A,
            Model::B => &BANDS_B,
        }
    }
    pub fn netlist(self) -> &'static str {
        match self {
            Model::A => NETLIST_A,
            Model::B => NETLIST_B,
        }
    }
    /// The noise (dBu over 20 Hz to 20 kHz, unweighted): the 550B's data sheet says "< -98 dBu"; the 550A's the same
    const NOISE_DBU: f64 = -98.0;
}

/// One band's panel: the frequency's index, the gain step (-5 to +5: the cut's or the boost's [`STEPS_DB`] entry, 0
/// off) and the shelf switch
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct BandSettings {
    pub frequency: usize,
    pub step: i8,
    pub shelf: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Api550Settings {
    pub bands: [BandSettings; 4],
    /// The 550A's band-pass filter switch (50 Hz to 15 kHz); the 550B has none
    pub band_pass: bool,
    pub in_circuit: bool,
}

impl Default for Api550Settings {
    fn default() -> Self {
        Self { bands: [BandSettings::default(); 4], band_pass: false, in_circuit: true }
    }
}

impl BandSettings {
    fn gain_db(self) -> f64 {
        let k = (self.step.unsigned_abs() as usize).min(5);
        STEPS_DB[k] * f64::from(self.step.signum())
    }
}

/// The kind of a band's branch
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Peak,
    LowShelf,
    HighShelf,
}

fn kind_of(spec: &BandSpec, s: BandSettings) -> Kind {
    match (spec.shelf, s.shelf) {
        (Shelf::Low, true) => Kind::LowShelf,
        (Shelf::High, true) => Kind::HighShelf,
        _ => Kind::Peak,
    }
}

/// A branch's parts: `(L, C)` (henries and farads; 0 where the kind has none) at @p f
pub fn branch_parts(kind: Kind, f: f64) -> (f64, f64) {
    let w = 2.0 * core::f64::consts::PI * f;
    match kind {
        Kind::Peak => (3.0 * R / w, 1.0 / (3.0 * R * w)),
        Kind::LowShelf => (0.8 * R / w, 0.0),
        Kind::HighShelf => (0.0, 1.0 / (0.667 * R * w)),
    }
}

/// The inductor's resistance at @p f for its parts (the netlist's: Q 40 at the centre)
fn inductor_resistance(kind: Kind, f: f64) -> f64 {
    let (l, _) = branch_parts(kind, f);
    2.0 * core::f64::consts::PI * f * l / INDUCTOR_Q
}

/// The series gain resistor (ohms) that makes the branch give @p db at its centre: the total series resistance is
/// `R/(G-1)`, the inductor's part of it included
fn gain_resistor(kind: Kind, f: f64, db: f64) -> f64 {
    let g = crate::math::pow(10.0, db.abs() / 20.0);
    (R / (g - 1.0) - inductor_resistance(kind, f)).max(0.1)
}

/// A branch's admittance times R, `(n0 + n1 s) / (1 + d1 s + d2 s^2)`
#[derive(Clone, Copy, Debug, Default)]
struct Analog {
    n0: f64,
    n1: f64,
    d1: f64,
    d2: f64,
}

fn analog(kind: Kind, f: f64, db: f64, parts: f64) -> Analog {
    let (l, c) = branch_parts(kind, f);
    let (l, c) = (l * parts, c * parts);
    let g = crate::math::pow(10.0, db.abs() / 20.0);
    let rt = R / (g - 1.0);
    match kind {
        Kind::Peak => Analog { n0: 0.0, n1: c * R, d1: c * rt, d2: l * c },
        Kind::LowShelf => Analog { n0: R / rt, n1: 0.0, d1: l / rt, d2: 0.0 },
        Kind::HighShelf => Analog { n0: 0.0, n1: R * c, d1: c * rt, d2: 0.0 },
    }
}

/// A biquad of the oversampled rate (transposed direct form II)
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    s1: f64,
    s2: f64,
}

impl Biquad {
    /// The bilinear transform of @p a at @p rate, prewarped at @p f
    fn from_analog(a: Analog, f: f64, rate: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * f;
        let k = w / tan(w / (2.0 * rate));
        let a0 = 1.0 + a.d1 * k + a.d2 * k * k;
        Self {
            b0: (a.n0 + a.n1 * k) / a0,
            b1: 2.0 * a.n0 / a0,
            b2: (a.n0 - a.n1 * k) / a0,
            a1: (2.0 - 2.0 * a.d2 * k * k) / a0,
            a2: (1.0 - a.d1 * k + a.d2 * k * k) / a0,
            s1: 0.0,
            s2: 0.0,
        }
    }

    fn response(&self, w: f64) -> Complex {
        let z1 = Complex::polar(1.0, -w);
        let z2 = Complex::polar(1.0, -2.0 * w);
        (Complex::new(self.b0, 0.0) + self.b1 * z1 + self.b2 * z2) / (Complex::ONE + self.a1 * z1 + self.a2 * z2)
    }

    #[inline]
    fn out(&self, x: f64) -> f64 {
        self.b0 * x + self.s1
    }

    #[inline]
    fn update(&mut self, x: f64, y: f64) {
        self.s1 = self.b1 * x - self.a1 * y + self.s2;
        self.s2 = self.b2 * x - self.a2 * y;
    }
}

/// The amplifier's output limiting, fitted to the circuit (`explore_nonlinear` in tests/api550.rs: its transfer at 1 kHz
/// from 1 V to 30 V in, the closed loop's compression as the diodes in the first stage take the loop gain away): the
/// volts out for the volts in, `v / (1 + (|v|/V0)^8)^(1/8)`, a clean line to a quarter of V0, then compression at
/// the eighth power, the rail at V0. Three roots and a division, only where the signal is large
const V0: f64 = 16.0;

#[inline]
fn limit(v: f64) -> f64 {
    let u = v.abs() * (1.0 / V0);
    if u < 0.25 {
        return v;
    }
    let u2 = u * u;
    let u4 = u2 * u2;
    let w = 1.0 + u4 * u4;
    v / w.sqrt().sqrt().sqrt()
}

/// The 550A's band-pass filter: a high-pass at 50 Hz and a low-pass at 15 kHz, 12 dB per octave each (the data
/// sheet gives the range, not the order: a deduction)
const BAND_PASS: [(f64, bool); 2] = [(50.0, true), (15000.0, false)];

fn butterworth(f: f64, high: bool, rate: f64) -> Biquad {
    let k = tan(core::f64::consts::PI * f / rate);
    let q = core::f64::consts::FRAC_1_SQRT_2;
    let n = 1.0 / (1.0 + k / q + k * k);
    let (b0, b1) = if high { (n, -2.0 * n) } else { (k * k * n, 2.0 * k * k * n) };
    Biquad { b0, b1, b2: b0, a1: 2.0 * (k * k - 1.0) * n, a2: (1.0 - k / q + k * k) * n, s1: 0.0, s2: 0.0 }
}

#[derive(Clone, Copy, Debug)]
struct Section {
    biquad: Biquad,
    /// Boosting (its input the amplifier's) or cutting (the output's)
    boost: bool,
    active: bool,
}

#[derive(Clone, Debug)]
struct Chain {
    sections: [Section; 4],
    band_pass: [Biquad; 2],
}

/// An API 550A or 550B by its equations (one channel, or a pair alike)
#[derive(Debug)]
pub struct Api550 {
    model: Model,
    rate: f64,
    chains: Vec<Chain>,
    up: Vec<Upsampler<2>>,
    down: Vec<Downsampler<2>>,
    noise: Vec<Noise>,
    sigma: f64,
    parts: [f64; 4],
    settings: Option<Api550Settings>,
    in_circuit: bool,
    band_pass: bool,
}

impl Api550 {
    /// @p channels (1 or 2) channels whose tolerances are @p unit's (`None`: the reference unit). Allocates: never on
    /// the audio thread
    pub fn new(model: Model, sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let parts = match unit {
            Some(seed) => {
                let draw = |k: u64| {
                    let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                };
                [1.0 + 0.05 * draw(1), 1.0 + 0.05 * draw(2), 1.0 + 0.05 * draw(3), 1.0 + 0.05 * draw(4)]
            }
            None => [1.0; 4],
        };
        let silent = Section { biquad: Biquad::default(), boost: true, active: false };
        let chain = Chain { sections: [silent; 4], band_pass: [Biquad::default(); 2] };
        let mut u = Self {
            model,
            rate: 4.0 * sample_rate,
            chains: vec![chain; n],
            up: (0..n).map(|_| Upsampler::new(sample_rate as f32)).collect(),
            down: (0..n).map(|_| Downsampler::new(sample_rate as f32)).collect(),
            noise: (0..n)
                .map(|i| Noise::new(unit.unwrap_or(0x550) ^ SALT ^ (i as u64).wrapping_mul(0x9e37_79b9)))
                .collect(),
            sigma: white_sigma(Model::NOISE_DBU, 20e3, sample_rate) / f64::from(VOLTS_PER_UNIT),
            parts,
            settings: None,
            in_circuit: true,
            band_pass: false,
        };
        u.set(&Api550Settings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.chains.len()
    }

    /// The section of band @p b at @p s, if it does anything
    fn section(&self, b: usize, s: &Api550Settings) -> Section {
        let spec = &self.model.bands()[b];
        let bs = s.bands[b];
        let db = bs.gain_db();
        if db == 0.0 {
            return Section { biquad: Biquad::default(), boost: true, active: false };
        }
        let f = spec.frequencies[bs.frequency.min(spec.frequencies.len() - 1)];
        let kind = kind_of(spec, bs);
        let a = analog(kind, f, db, self.parts[b]);
        // the corner the transform keeps exact: the peak's centre; a shelf's geometric mean of zero and pole
        let at = match kind {
            Kind::Peak => f / self.parts[b].sqrt(),
            _ => f,
        };
        Section { biquad: Biquad::from_analog(a, at, self.rate), boost: db > 0.0, active: true }
    }

    /// Never allocates; leaves each section's state alone, so that turning a knob does not click
    pub fn set(&mut self, s: &Api550Settings) {
        if self.settings.as_ref() == Some(s) {
            return;
        }
        let bands = self.model.bands().len();
        for b in 0..4 {
            let mut section = if b < bands {
                self.section(b, s)
            } else {
                Section { biquad: Biquad::default(), boost: true, active: false }
            };
            for chain in &mut self.chains {
                let old = chain.sections[b].biquad;
                section.biquad.s1 = old.s1;
                section.biquad.s2 = old.s2;
                chain.sections[b] = section;
            }
        }
        self.in_circuit = s.in_circuit;
        self.band_pass = s.band_pass && self.model == Model::A;
        for chain in &mut self.chains {
            for (i, (f, high)) in BAND_PASS.iter().enumerate() {
                let old = chain.band_pass[i];
                chain.band_pass[i] = butterworth(*f, *high, self.rate);
                chain.band_pass[i].s1 = old.s1;
                chain.band_pass[i].s2 = old.s2;
            }
        }
        self.settings = Some(*s);
    }

    pub fn reset(&mut self) {
        for c in &mut self.chains {
            for s in &mut c.sections {
                s.biquad.s1 = 0.0;
                s.biquad.s2 = 0.0;
            }
            for b in &mut c.band_pass {
                b.s1 = 0.0;
                b.s2 = 0.0;
            }
        }
        self.noise.iter_mut().for_each(Noise::reset);
    }

    /// The response (dB) at @p f at the controls @p s as it plays, small signal (for tests)
    pub fn response_db(&self, s: &Api550Settings, f: f64) -> f64 {
        if !s.in_circuit {
            return 0.0;
        }
        let w = 2.0 * core::f64::consts::PI * f / self.rate;
        let (mut num, mut den) = (Complex::ONE, Complex::ONE);
        for b in 0..self.model.bands().len() {
            let sec = self.section(b, s);
            if sec.active {
                let y = sec.biquad.response(w);
                if sec.boost {
                    num += y;
                } else {
                    den += y;
                }
            }
        }
        let mut h = num / den;
        if s.band_pass && self.model == Model::A {
            for (f0, high) in BAND_PASS {
                h = h * butterworth(f0, high, self.rate).response(w);
            }
        }
        20.0 * crate::math::log10(h.abs())
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let volts = f64::from(VOLTS_PER_UNIT);
        for (c, x) in frame.iter_mut().enumerate().take(self.chains.len()) {
            if !self.in_circuit {
                continue;
            }
            let chain = &mut self.chains[c];
            let mut buffer = [0.0f32; 8];
            self.up[c].process(&mut buffer, *x);
            for v in buffer.iter_mut().take(4) {
                let input = f64::from(*v);
                // y (1 + sum of the cuts' feedthroughs) = x (1 + sum of the boosts') + states
                let (mut num, mut den) = (input, 1.0);
                for s in &chain.sections {
                    if s.active {
                        if s.boost {
                            num += s.biquad.out(input);
                        } else {
                            num -= s.biquad.s1;
                            den += s.biquad.b0;
                        }
                    }
                }
                let y = num / den;
                for s in &mut chain.sections {
                    if s.active {
                        let drive = if s.boost { input } else { y };
                        let out = s.biquad.out(drive);
                        s.biquad.update(drive, out);
                    }
                }
                let mut y = limit(y * volts) / volts;
                if self.band_pass {
                    for b in &mut chain.band_pass {
                        let out = b.out(y);
                        b.update(y, out);
                        y = out;
                    }
                }
                *v = y as f32;
            }
            let out = self.down[c].process(&mut buffer);
            *x = out + (self.noise[c].sample() * self.sigma) as f32;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The reference circuit

struct BandIds {
    boost_in: [ResistorId; 2],
    cut: [ResistorId; 2],
    gain: ResistorId,
    peak_l: Vec<ResistorId>,
    shelf_l: Vec<ResistorId>,
    peak_c: Vec<ResistorId>,
    shelf_c: Vec<ResistorId>,
    /// The short of the unused element: the low shelf's capacitor, the high shelf's inductor
    short: Option<ResistorId>,
}

/// One channel of the circuit
pub struct CircuitChannel {
    circuit: Circuit,
    ids: Vec<BandIds>,
    model: Model,
    up: Upsampler<2>,
    down: Downsampler<2>,
    up2: Upsampler<1>,
    down2: Downsampler<1>,
    linear: bool,
    out: [f64; 3],
}

impl std::fmt::Debug for CircuitChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CircuitChannel").field("linear", &self.linear).finish_non_exhaustive()
    }
}

const MADE: f64 = 0.1;
const OPEN: f64 = 1e8;

impl CircuitChannel {
    fn new(model: Model, netlist: &Netlist, sample_rate: f64, linear: bool) -> Self {
        let factor = if linear { 2.0 } else { 4.0 };
        let circuit = Circuit::new(netlist, sample_rate * factor).expect("api550 netlist solves");
        let mut ids = Vec::new();
        for (b, spec) in model.bands().iter().enumerate() {
            let r = |n: String| circuit.resistor(&n).unwrap_or_else(|| panic!("{n}"));
            let n = spec.frequencies.len();
            ids.push(BandIds {
                boost_in: [r(format!("RBa{b}")), r(format!("RBm{b}"))],
                cut: [r(format!("RCm{b}")), r(format!("RCo{b}"))],
                gain: r(format!("RG{b}")),
                peak_l: (0..n).map(|k| r(format!("RSLp{b}_{k}"))).collect(),
                shelf_l: if spec.shelf == Shelf::Low { (0..n).map(|k| r(format!("RSLs{b}_{k}"))).collect() } else { vec![] },
                peak_c: (0..n).map(|k| r(format!("RSCp{b}_{k}"))).collect(),
                shelf_c: if spec.shelf == Shelf::High { (0..n).map(|k| r(format!("RSCs{b}_{k}"))).collect() } else { vec![] },
                short: match spec.shelf {
                    Shelf::Low => Some(r(format!("RCS{b}"))),
                    Shelf::High => Some(r(format!("RLS{b}"))),
                    Shelf::None => None,
                },
            });
        }
        let rate = sample_rate as f32;
        let mut s = Self {
            circuit,
            ids,
            model,
            up: Upsampler::new(rate),
            down: Downsampler::new(rate),
            up2: Upsampler::new(rate),
            down2: Downsampler::new(rate),
            linear,
            out: [0.0; 3],
        };
        s.set(&Api550Settings::default());
        s.circuit.settle(&[0.0]).expect("the 550's operating point");
        if linear {
            s.circuit.linearize_except(&[]);
        }
        s
    }

    fn set(&mut self, s: &Api550Settings) {
        let model = self.model;
        for (b, spec) in model.bands().iter().enumerate() {
            let ids = &self.ids[b];
            let bs = s.bands[b];
            let db = bs.gain_db();
            let f = spec.frequencies[bs.frequency.min(spec.frequencies.len() - 1)];
            let kind = kind_of(spec, bs);
            let c = &mut self.circuit;
            let set = |c: &mut Circuit, id: ResistorId, on: bool| c.set_resistance(id, if on { MADE } else { OPEN });
            set(c, ids.boost_in[0], db > 0.0);
            set(c, ids.boost_in[1], db > 0.0);
            set(c, ids.cut[0], db < 0.0);
            set(c, ids.cut[1], db < 0.0);
            if db != 0.0 {
                c.set_resistance(ids.gain, gain_resistor(kind, f, db));
            }
            let k = bs.frequency.min(spec.frequencies.len() - 1);
            for (i, id) in ids.peak_l.iter().enumerate() {
                set(c, *id, kind == Kind::Peak && i == k);
            }
            for (i, id) in ids.shelf_l.iter().enumerate() {
                set(c, *id, kind == Kind::LowShelf && i == k);
            }
            for (i, id) in ids.peak_c.iter().enumerate() {
                set(c, *id, kind == Kind::Peak && i == k);
            }
            for (i, id) in ids.shelf_c.iter().enumerate() {
                set(c, *id, kind == Kind::HighShelf && i == k);
            }
            if let Some(id) = ids.short {
                set(c, id, kind != Kind::Peak);
            }
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let volts = f64::from(VOLTS_PER_UNIT);
        let mut buffer = [0.0f32; 8];
        if self.linear {
            self.up2.process(&mut buffer, x);
            for s in buffer.iter_mut().take(2) {
                self.circuit.step(&[f64::from(*s) * volts], &mut self.out);
                *s = (self.out[0] / volts) as f32;
            }
            self.down2.process(&mut buffer)
        } else {
            self.up.process(&mut buffer, x);
            for s in buffer.iter_mut().take(4) {
                self.circuit.step(&[f64::from(*s) * volts], &mut self.out);
                *s = (self.out[0] / volts) as f32;
            }
            self.down.process(&mut buffer)
        }
    }
}

/// The reference circuit (one channel, or a pair alike). Not for the audio thread: for the tests
#[derive(Debug)]
pub struct Api550Circuit {
    channels: Vec<CircuitChannel>,
}

impl Api550Circuit {
    pub fn new(model: Model, sample_rate: f64, channels: usize) -> Self {
        let n = Netlist::parse(model.netlist()).expect("api550 netlist parses");
        Self { channels: (0..channels.clamp(1, 2)).map(|_| CircuitChannel::new(model, &n, sample_rate, false)).collect() }
    }

    /// The controls; the circuit comes to rest at them (a unit is not switched while it plays)
    pub fn set(&mut self, s: &Api550Settings) {
        for c in &mut self.channels {
            c.set(s);
            if let Err(e) = c.circuit.settle(&[0.0]) {
                eprintln!("settle: {e:?}");
            }
        }
    }

    pub fn process(&mut self, frame: &mut [f32]) {
        for (x, c) in frame.iter_mut().zip(self.channels.iter_mut()) {
            *x = c.step(*x);
        }
    }
}

/// The reference circuit's small-signal response (dB) at @p frequencies: its impulse response, linearized, 0.5 s at
/// 384 kHz (a rate at which the trapezoidal rule leaves the 20 kHz resonance where it is) (for the tests)
pub fn measure(model: Model, s: &Api550Settings, frequencies: &[f64]) -> Vec<f64> {
    let netlist = Netlist::parse(model.netlist()).expect("api550 netlist parses");
    let mut c = CircuitChannel::new(model, &netlist, 192000.0, true);
    c.set(s);
    let (rate, n) = (384000.0, 192000);
    let mut out = [0.0; 3];
    let h: Vec<f64> = (0..n)
        .map(|i| {
            c.circuit.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut out);
            out[0]
        })
        .collect();
    frequencies
        .iter()
        .map(|f| {
            let w = 2.0 * core::f64::consts::PI * f / rate;
            let (mut re, mut im) = (0.0, 0.0);
            for (k, v) in h.iter().enumerate() {
                re += v * cos(w * k as f64);
                im -= v * sin(w * k as f64);
            }
            10.0 * crate::math::log10((re * re + im * im).max(1e-30))
        })
        .collect()
}
