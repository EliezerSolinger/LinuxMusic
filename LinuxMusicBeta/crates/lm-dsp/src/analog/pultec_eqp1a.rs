//! The Pultec EQP-1A program equalizer.
//!
//! [`EqP1a`], what plays: equations. The passive network's own, from its parts' values at the controls' settings
//! (`network.rs`: its nodal equations, each reactive part its trapezoidal companion), the amplifier's gain and what
//! is left of the circuit's response once the network's is divided out (one section), and its headroom as a soft
//! clip: those three measured from the reference circuit (`pultec_eqp1a_fit.rs`, made by
//! `tests/pultec_eqp1a_fit.rs`). At four times the rate.
//!
//! [`EqP1aCircuit`], the reference: the circuit (`spice/pultec-eqp1a.cir`): the Western Electric passive network, the
//! interstage transformer, the push-pull 12AX7 and 12AU7 with the output transformer's feedback winding, at four times
//! the rate (the high boost's resonances up to 16 kHz keep their places). Not for the audio thread: for the fits and
//! the tests.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::pow;

use super::network::{Network, NetworkFilter, Part};
use super::pultec_eqp1a_fit as fit;
use crate::filters::Biquad;
use crate::oversampling::{Downsampler, Upsampler};

pub const NETLIST: &str = include_str!("../../spice/pultec-eqp1a.cir");

/// LOW FREQUENCY (CPS) and HIGH FREQUENCY (KCS, the boost), ATTEN SEL (KCS)
pub const LOW_FREQUENCIES: [f64; 4] = [20.0, 30.0, 60.0, 100.0];
pub const HIGH_FREQUENCIES: [f64; 7] = [3.0, 4.0, 5.0, 8.0, 10.0, 12.0, 16.0];
pub const ATTEN_SELECT: [f64; 3] = [5.0, 10.0, 20.0];

/// The switches' resistances: made, open
const MADE: f64 = 0.1;
const OPEN: f64 = 1e8;
/// The pots' ends (the wiper's least resistance)
const END: f64 = 1.0;

/// The front panel (the knobs 0 to 10, as engraved)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqP1aSettings {
    /// LOW FREQUENCY: an index of [`LOW_FREQUENCIES`]
    pub low_frequency: usize,
    pub low_boost: f64,
    pub low_atten: f64,
    /// HIGH FREQUENCY: an index of [`HIGH_FREQUENCIES`]
    pub high_frequency: usize,
    pub high_boost: f64,
    /// BANDWIDTH, 0 (sharp) to 10 (broad)
    pub bandwidth: f64,
    /// ATTEN SEL: an index of [`ATTEN_SELECT`]
    pub atten_select: usize,
    pub high_atten: f64,
    /// IN (the equalizer in) or OUT
    pub in_circuit: bool,
}

impl Default for EqP1aSettings {
    fn default() -> Self {
        Self {
            low_frequency: 2,
            low_boost: 0.0,
            low_atten: 0.0,
            high_frequency: 4,
            high_boost: 0.0,
            bandwidth: 5.0,
            atten_select: 2,
            high_atten: 0.0,
            in_circuit: true,
        }
    }
}

/// A pot's tapers: the share of its resistance between the wiper and its clockwise end... at @p x (0 to 1 of its
/// travel): audio (10 % at half), linear, reverse audio
fn audio(x: f64) -> f64 {
    (pow(81.0, x.clamp(0.0, 1.0)) - 1.0) / 80.0
}

fn reverse_audio(x: f64) -> f64 {
    1.0 - audio(1.0 - x)
}

/// The network's resistors and switches
#[derive(Clone, Copy, Debug)]
struct Ids {
    boost_hi: [ResistorId; 2],
    atten_hi: [ResistorId; 2],
    atten_lo: ResistorId,
    boost_lo: ResistorId,
    bandwidth: ResistorId,
    high_caps: [ResistorId; 4],
    taps: [ResistorId; 4],
    low_cut_caps: [ResistorId; 4],
    low_boost_caps: [ResistorId; 4],
    high_cut_caps: [ResistorId; 2],
    /// IN/OUT: the low cut shorted (M to Q: OUT keeps the flat network's loss), the high cut's return, P to ground,
    /// the high boost's branch
    out: [ResistorId; 4],
}

/// The high boost's capacitor and inductor tap at each HIGH FREQUENCY (the schematic's table): 15, 10, 6.8, 3.3 nF;
/// 175, 100, 50, 22 mH
const HIGH_PAIRS: [(usize, usize); 7] = [(0, 0), (0, 1), (1, 1), (1, 2), (2, 2), (2, 3), (3, 3)];

struct Channel {
    circuit: Circuit,
    ids: Ids,
    up: Upsampler<2>,
    down: Downsampler<2>,
    up2: Upsampler<1>,
    down2: Downsampler<1>,
    linear: bool,
    out: [f64; 3],
}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channel").field("linear", &self.linear).finish_non_exhaustive()
    }
}

impl Channel {
    fn new(netlist: &Netlist, sample_rate: f64, linear: bool) -> Self {
        let factor = if linear { 2.0 } else { 4.0 };
        let mut circuit = Circuit::new(netlist, sample_rate * factor).expect("pultec-eqp1a.cir solves");
        let r = |n: &str| circuit.resistor(n).unwrap_or_else(|| panic!("{n}"));
        let ids = Ids {
            boost_hi: [r("RBHa"), r("RBHb")],
            atten_hi: [r("RCHa"), r("RCHb")],
            atten_lo: r("RCL"),
            boost_lo: r("RBL"),
            bandwidth: r("RQ"),
            high_caps: ["RSC15", "RSC10", "RSC68", "RSC33"].map(r),
            taps: ["RSL175", "RSL100", "RSL50", "RSL22"].map(r),
            low_cut_caps: ["RSCa", "RSCb", "RSCc", "RSCd"].map(r),
            low_boost_caps: ["RSBa", "RSBb", "RSBc", "RSBd"].map(r),
            high_cut_caps: [r("RSh10"), r("RSh5")],
            out: [r("RSWa"), r("RSWh"), r("RSWp"), r("RSWq")],
        };
        circuit.settle(&[0.0]).expect("the EQP-1A's operating point");
        if linear {
            circuit.linearize_except(&[]);
        }
        let rate = sample_rate as f32;
        Self {
            circuit,
            ids,
            up: Upsampler::new(rate),
            down: Downsampler::new(rate),
            up2: Upsampler::new(rate),
            down2: Downsampler::new(rate),
            linear,
            out: [0.0; 3],
        }
    }

    fn set(&mut self, s: &EqP1aSettings) {
        let c = &mut self.circuit;
        let ids = self.ids;
        let knob = |x: f64| (x / 10.0).clamp(0.0, 1.0);
        // BOOST HI: the wiper from M (0) to the input (10)
        let share = audio(knob(s.high_boost));
        c.set_resistance(ids.boost_hi[0], (10e3 * (1.0 - share)).max(END));
        c.set_resistance(ids.boost_hi[1], (10e3 * share).max(END));
        // ATTEN HI: the wiper from P (0) to M (10)
        let share = reverse_audio(knob(s.high_atten));
        c.set_resistance(ids.atten_hi[0], (1e3 * (1.0 - share)).max(END));
        c.set_resistance(ids.atten_hi[1], (1e3 * share).max(END));
        c.set_resistance(ids.atten_lo, (100e3 * knob(s.low_atten)).max(END));
        c.set_resistance(ids.boost_lo, (10e3 * knob(s.low_boost)).max(END));
        // BANDWIDTH: sharp is the least resistance
        c.set_resistance(ids.bandwidth, (2.2e3 * audio(knob(s.bandwidth))).max(END));
        let (cap, tap) = HIGH_PAIRS[s.high_frequency.min(HIGH_PAIRS.len() - 1)];
        for (i, id) in ids.high_caps.iter().enumerate() {
            c.set_resistance(*id, if i == cap { MADE } else { OPEN });
        }
        for (i, id) in ids.taps.iter().enumerate() {
            c.set_resistance(*id, if i == tap { MADE } else { OPEN });
        }
        let low = s.low_frequency.min(3);
        for (i, (cut, boost)) in ids.low_cut_caps.iter().zip(ids.low_boost_caps).enumerate() {
            let v = if i == low { MADE } else { OPEN };
            c.set_resistance(*cut, v);
            c.set_resistance(boost, v);
        }
        // ATTEN SEL: 20 kc the one capacitor, 10 kc a second beside it, 5 kc the third too
        let sel = s.atten_select.min(2);
        c.set_resistance(ids.high_cut_caps[0], if sel <= 1 { MADE } else { OPEN });
        c.set_resistance(ids.high_cut_caps[1], if sel == 0 { MADE } else { OPEN });
        // IN/OUT
        let out = !s.in_circuit;
        c.set_resistance(ids.out[0], if out { MADE } else { OPEN });
        c.set_resistance(ids.out[1], if out { OPEN } else { MADE });
        c.set_resistance(ids.out[2], if out { MADE } else { OPEN });
        c.set_resistance(ids.out[3], if out { OPEN } else { MADE });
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

    fn reset(&mut self) {
        self.circuit.reset();
        let _ = self.circuit.settle(&[0.0]);
    }
}

/// The reference circuit: a Pultec EQP-1A (one channel, or a pair alike)
#[derive(Debug)]
pub struct EqP1aCircuit {
    channels: Vec<Channel>,
}

impl EqP1aCircuit {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates and solves
    /// operating points
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let channels = (0..channels.clamp(1, 2) as u64)
            .map(|i| {
                let n = Netlist::parse(NETLIST).expect("pultec-eqp1a.cir parses");
                let n = match unit {
                    Some(s) => n.toleranced(s ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
                    None => n,
                };
                Channel::new(&n, sample_rate, false)
            })
            .collect();
        let mut u = Self { channels };
        u.set(&EqP1aSettings::default());
        u
    }

    pub fn set(&mut self, s: &EqP1aSettings) {
        self.channels.iter_mut().for_each(|c| c.set(s));
    }

    pub fn reset(&mut self) {
        self.channels.iter_mut().for_each(Channel::reset);
    }

    /// One sample of each channel, in place
    pub fn process(&mut self, frame: &mut [f32]) {
        for (x, c) in frame.iter_mut().zip(self.channels.iter_mut()) {
            *x = c.step(*x);
        }
    }
}

/// The reference circuit's small-signal response (dB, output over input) at @p frequencies with the controls at
/// @p s: its impulse response, linearized at its operating point, 1 s at 96 kHz (for the fits and the tests)
pub fn measure(s: &EqP1aSettings, frequencies: &[f64]) -> Vec<f64> {
    let netlist = Netlist::parse(NETLIST).expect("pultec-eqp1a.cir parses");
    let mut c = Channel::new(&netlist, 48000.0, true);
    c.set(s);
    let rate = 96000.0;
    let n = 96000;
    let mut h = Vec::with_capacity(n);
    let mut out = [0.0; 3];
    for i in 0..n {
        c.circuit.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut out);
        h.push(out[0]);
    }
    frequencies
        .iter()
        .map(|f| {
            let w = 2.0 * core::f64::consts::PI * f / rate;
            let (mut re, mut im) = (0.0, 0.0);
            for (k, v) in h.iter().enumerate() {
                re += v * crate::math::cos(w * k as f64);
                im -= v * crate::math::sin(w * k as f64);
            }
            10.0 * crate::math::log10((re * re + im * im).max(1e-30))
        })
        .collect()
}

/// The amplifier's headroom: y = x / (1 + |x / V|^N)^(1/N) at the output (volts)
fn clip(y: f64) -> f64 {
    // (order 4: x / (1 + r^4)^(1/4) by two square roots)
    const _: () = assert!(fit::CLIP_ORDER == 4.0);
    let r = y / fit::CLIP_VOLTS;
    let r2 = r * r;
    y / (1.0 + r2 * r2).sqrt().sqrt()
}

/// The high boost's capacitor and inductor at each HIGH FREQUENCY (the netlist's)
const HIGH_PARTS: [(f64, f64); 7] =
    [(15e-9, 0.175), (15e-9, 0.1), (10e-9, 0.1), (10e-9, 0.05), (6.8e-9, 0.05), (6.8e-9, 0.022), (3.3e-9, 0.022)];
const LOW_CUT: [f64; 4] = [100e-9, 47e-9, 22e-9, 15e-9];
const LOW_BOOST: [f64; 4] = [2.2e-6, 1e-6, 470e-9, 330e-9];
const HIGH_CUT: [f64; 3] = [197e-9, 94e-9, 47e-9];

/// The passive network at @p s, from the input to the interstage's primary (the netlist's parts: T1's windings and
/// magnetizing inductance before it, T2's primary, magnetizing inductance and the grids' load reflected after it),
/// its reactive parts scaled by @p parts (the unit's own: the lows', the high boost's, the high cut's)
pub fn network(s: &EqP1aSettings, parts: [f64; 3], n: &mut Network) {
    const IN: usize = 1;
    const T1: usize = 2;
    const A: usize = 3;
    const BW: usize = 4;
    const M: usize = 5;
    const HL: usize = 6;
    const HR: usize = 7;
    const Q: usize = 8;
    const B: usize = 9;
    const HW: usize = 10;
    const H1: usize = 11;
    const P: usize = 12;
    const T2: usize = 13;
    const Z: usize = 14;
    const X1: usize = 15;
    const X2: usize = 16;
    n.clear();
    let knob = |x: f64| (x / 10.0).clamp(0.0, 1.0);
    let r = |ohms: f64| Part::R(ohms.max(END));
    n.add(IN, T1, Part::R(50.0 + 62.0));
    n.add(T1, 0, Part::L(20.0));
    n.add(T1, A, Part::R(62.0));
    n.add(A, 0, Part::R(570.0));
    let share = audio(knob(s.high_boost));
    n.add(A, BW, r(10e3 * (1.0 - share)));
    n.add(BW, M, r(10e3 * share));
    let on = s.in_circuit;
    if on {
        let (c, l) = HIGH_PARTS[s.high_frequency.min(6)];
        n.add(BW, HL, Part::C(c * parts[1]));
        n.add(HL, HR, Part::L(l * parts[1]));
        n.add(HR, B, r(40.0 + 2.2e3 * audio(knob(s.bandwidth))));
    }
    n.add(M, Q, if on { r(100e3 * knob(s.low_atten)) } else { Part::R(0.1) });
    if on {
        n.add(M, Q, Part::C(LOW_CUT[s.low_frequency.min(3)] * parts[0]));
    }
    n.add(Q, B, Part::R(1e3));
    n.add(M, B, Part::R(1e6));
    let share = reverse_audio(knob(s.high_atten));
    n.add(M, HW, r(1e3 * (1.0 - share)));
    n.add(HW, P, r(1e3 * share));
    if on {
        n.add(HW, H1, Part::R(75.0));
        n.add(H1, P, Part::C(HIGH_CUT[s.atten_select.min(2)] * parts[2]));
        n.add(P, 0, r(10e3 * knob(s.low_boost)));
        n.add(P, 0, Part::C(LOW_BOOST[s.low_frequency.min(3)] * parts[0]));
    } else {
        n.add(P, 0, Part::R(0.1));
    }
    n.add(B, P, Part::R(10e3));
    n.add(B, T2, Part::R(637.0));
    n.add(T2, 0, Part::L(100.0));
    n.add(T2, 0, Part::R(200e3));
    // (T2's leakage and the grids' Miller capacitance, far above the band, are the measured rest's: roots that far
    // would only cost the polynomials their precision)
    // The secondary reflected (1:2 grid to grid: impedances a quarter): its windings' resistances and leakages
    // (2 x 513 ohms, 2 x 5 mH damped by 2 x 10 k), the 15 k and 100 pF across the grids, the grids' own input
    // capacitance (Miller's: 1.6 pF + 1.7 pF times the stage's gain of 17, each, in series grid to grid)
    n.add(T2, X1, Part::R(256.5));
    n.add(X1, X2, Part::R(1e-3));
    n.add(X2, Z, Part::R(3750.0));
    n.add(Z, 0, Part::C(400e-12));
}

/// The network's nodes, its input and its output (the grids' voltage, as the primary's)
pub const NETWORK_SHAPE: (usize, usize, usize) = (17, 1, 16);

/// A Pultec EQP-1A by its equations (one channel, or a pair alike)
#[derive(Debug)]
pub struct EqP1a {
    network: Network,
    filters: Vec<NetworkFilter>,
    base: Biquad,
    base_state: Vec<[f64; 2]>,
    up: Vec<Upsampler<2>>,
    down: Vec<Downsampler<2>>,
    /// The unit's own parts: its sections' capacitors and inductors a little off (factors), drawn from its seed
    parts: [f64; 3],
    settings: Option<EqP1aSettings>,
}

/// The rate the equations run at, times the host's (the high boost's 16 kHz stays near 16 kHz)
const FACTOR: f64 = 4.0;

impl EqP1a {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates: never on the
    /// audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let parts = match unit {
            Some(seed) => {
                let draw = |k: u64| {
                    let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                };
                // (the capacitors' and inductors' 5 %)
                [1.0 + 0.05 * draw(1), 1.0 + 0.05 * draw(2), 1.0 + 0.05 * draw(3)]
            }
            None => [1.0; 3],
        };
        let rate = FACTOR * sample_rate;
        let (nodes, input, output) = NETWORK_SHAPE;
        let mut u = Self {
            network: Network::new(nodes, input, output),
            filters: (0..n).map(|_| NetworkFilter::new(rate)).collect(),
            base: fit::BASE.biquad(rate),
            base_state: vec![[0.0; 2]; n],
            up: (0..n).map(|_| Upsampler::new(sample_rate as f32)).collect(),
            down: (0..n).map(|_| Downsampler::new(sample_rate as f32)).collect(),
            parts,
            settings: None,
        };
        u.set(&EqP1aSettings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.filters.len()
    }

    /// The response (dB) at @p f with the controls at @p s, as it plays (the unit's own parts in; for tests)
    pub fn response_db(&self, s: &EqP1aSettings, f: f64) -> f64 {
        let mut n = self.network.clone();
        network(s, self.parts, &mut n);
        let mut filter = self.filters[0].clone();
        filter.set(&n);
        let rate = filter.rate();
        20.0 * crate::math::log10(filter.magnitude(f) * fit::AMP_GAIN * self.base.magnitude(f, rate))
    }

    pub fn set(&mut self, s: &EqP1aSettings) {
        if self.settings.as_ref() == Some(s) {
            return;
        }
        network(s, self.parts, &mut self.network);
        for filter in &mut self.filters {
            filter.set(&self.network);
        }
        self.settings = Some(*s);
    }

    pub fn reset(&mut self) {
        self.filters.iter_mut().for_each(NetworkFilter::reset);
        self.base_state.iter_mut().for_each(|s| *s = [0.0; 2]);
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let volts = f64::from(VOLTS_PER_UNIT);
        let b = self.base;
        for (c, x) in frame.iter_mut().enumerate().take(self.filters.len()) {
            let mut buffer = [0.0f32; 8];
            self.up[c].process(&mut buffer, *x);
            for v in buffer.iter_mut().take(4) {
                let y = self.filters[c].process_sized(f64::from(*v) * volts) * fit::AMP_GAIN;
                let st = &mut self.base_state[c];
                let z = b.b0 * y + st[0];
                st[0] = b.b1 * y - b.a1 * z + st[1];
                st[1] = b.b2 * y - b.a2 * z;
                *v = (clip(z) / volts) as f32;
            }
            *x = self.down[c].process(&mut buffer);
        }
    }
}
