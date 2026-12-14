//! The Pultec MEQ-5 mid-range equalizer.
//!
//! [`Meq5`], what plays: equations. Its passive network's own, from its parts' values at the controls' settings
//! (`network.rs`: its nodal equations, each reactive part its trapezoidal companion), at four times the rate, its
//! level normalized to the equalizer at rest. The amplifier is not in it: the MEQ-5's is
//! a single ended class A stage (12AX7, 6AQ5; Pulse Techniques), whose schematic is not to be had.
//!
//! [`Meq5Circuit`], the reference: the passive sections as a circuit (`spice/pultec-meq5.cir`), into the EQP-1A's
//! amplifier as J. Erland's drawing proposes (not the MEQ-5's own: only its sections' responses are compared), at
//! four times the rate. Not for the audio thread: for the tests.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::pow;

use super::network::{Network, NetworkFilter, Part};
use crate::oversampling::{Downsampler, Upsampler};

pub const NETLIST: &str = include_str!("../../spice/pultec-meq5.cir");

/// LOW PEAK and HIGH PEAK (KCS), MID DIP (CPS, then KCS)
pub const LOW_FREQUENCIES: [f64; 5] = [200.0, 300.0, 500.0, 700.0, 1000.0];
pub const MID_FREQUENCIES: [f64; 11] =
    [200.0, 300.0, 500.0, 700.0, 1000.0, 1500.0, 2000.0, 3000.0, 4000.0, 5000.0, 7000.0];
pub const HIGH_FREQUENCIES: [f64; 5] = [1500.0, 2000.0, 3000.0, 4000.0, 5000.0];

/// Each frequency's inductor tap and capacitor (the netlist's numbering)
const LOW_PAIRS: [(usize, usize); 5] = [(3, 0), (3, 1), (3, 2), (1, 2), (0, 2)];
const MID_TAPS: [usize; 11] = [5, 4, 3, 3, 2, 1, 1, 0, 0, 0, 0];
const HIGH_PAIRS: [(usize, usize); 5] = [(1, 0), (1, 1), (1, 2), (0, 2), (0, 3)];

const MADE: f64 = 0.1;
const OPEN: f64 = 1e8;
const END: f64 = 1.0;

/// The front panel (the knobs 0 to 10)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meq5Settings {
    /// Indices of [`LOW_FREQUENCIES`], [`MID_FREQUENCIES`], [`HIGH_FREQUENCIES`]
    pub low_frequency: usize,
    pub low_peak: f64,
    pub mid_frequency: usize,
    pub mid_dip: f64,
    pub high_frequency: usize,
    pub high_peak: f64,
    pub in_circuit: bool,
}

impl Default for Meq5Settings {
    fn default() -> Self {
        Self {
            low_frequency: 1,
            low_peak: 0.0,
            mid_frequency: 4,
            mid_dip: 0.0,
            high_frequency: 2,
            high_peak: 0.0,
            in_circuit: true,
        }
    }
}

/// The pots' tapers (the schematic's: A linear, C negative log)
fn negative_log(x: f64) -> f64 {
    1.0 - (pow(81.0, (1.0 - x).clamp(0.0, 1.0)) - 1.0) / 80.0
}

#[derive(Clone, Copy, Debug)]
struct Ids {
    low: [ResistorId; 2],
    mid: [ResistorId; 2],
    high: [ResistorId; 2],
    low_taps: [ResistorId; 4],
    low_caps: [ResistorId; 3],
    mid_taps: [ResistorId; 6],
    mid_caps: [ResistorId; 11],
    high_taps: [ResistorId; 2],
    high_caps: [ResistorId; 4],
    /// IN/OUT: the three sections' branches
    branches: [ResistorId; 3],
}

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
        let mut circuit = Circuit::new(netlist, sample_rate * factor).expect("pultec-meq5.cir solves");
        let r = |n: &str| circuit.resistor(n).unwrap_or_else(|| panic!("{n}"));
        let rs = |p: &str, n: usize| (0..n).map(|k| r(&format!("{p}{k}"))).collect::<Vec<_>>();
        let ids = Ids {
            low: [r("RLBa"), r("RLBb")],
            mid: [r("RMCa"), r("RMCb")],
            high: [r("RHBa"), r("RHBb")],
            low_taps: rs("RSLt", 4).try_into().expect("4"),
            low_caps: rs("RSLc", 3).try_into().expect("3"),
            mid_taps: rs("RSMt", 6).try_into().expect("6"),
            mid_caps: rs("RSMc", 11).try_into().expect("11"),
            high_taps: rs("RSHt", 2).try_into().expect("2"),
            high_caps: rs("RSHc", 4).try_into().expect("4"),
            branches: [r("RSWl"), r("RSWm"), r("RSWh")],
        };
        circuit.settle(&[0.0]).expect("the MEQ-5's operating point");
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

    fn set(&mut self, s: &Meq5Settings) {
        let c = &mut self.circuit;
        let ids = self.ids;
        let knob = |x: f64| (x / 10.0).clamp(0.0, 1.0);
        let pot = |c: &mut Circuit, ids: [ResistorId; 2], ohms: f64, share: f64| {
            c.set_resistance(ids[0], (ohms * (1.0 - share)).max(END));
            c.set_resistance(ids[1], (ohms * share).max(END));
        };
        // LOW PEAK and HIGH PEAK: the wiper from the line after the pot (0) to before it (10); MID DIP: from ground (0)
        // to the line (10)
        pot(c, ids.low, 2.5e3, knob(s.low_peak));
        pot(c, ids.mid, 2.5e3, negative_log(knob(s.mid_dip)));
        pot(c, ids.high, 10e3, knob(s.high_peak));
        let select = |c: &mut Circuit, all: &[ResistorId], chosen: usize| {
            for (i, id) in all.iter().enumerate() {
                c.set_resistance(*id, if i == chosen { MADE } else { OPEN });
            }
        };
        let (tap, cap) = LOW_PAIRS[s.low_frequency.min(4)];
        select(c, &ids.low_taps, tap);
        select(c, &ids.low_caps, cap);
        let mid = s.mid_frequency.min(10);
        select(c, &ids.mid_taps, MID_TAPS[mid]);
        select(c, &ids.mid_caps, mid);
        let (tap, cap) = HIGH_PAIRS[s.high_frequency.min(4)];
        select(c, &ids.high_taps, tap);
        select(c, &ids.high_caps, cap);
        for id in ids.branches {
            c.set_resistance(id, if s.in_circuit { MADE } else { OPEN });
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

    fn reset(&mut self) {
        self.circuit.reset();
        let _ = self.circuit.settle(&[0.0]);
    }
}

/// The reference circuit: a Pultec MEQ-5's sections (one channel, or a pair alike)
#[derive(Debug)]
pub struct Meq5Circuit {
    channels: Vec<Channel>,
}

impl Meq5Circuit {
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let n = Netlist::parse(NETLIST).expect("pultec-meq5.cir parses");
        let mut u =
            Self { channels: (0..channels.clamp(1, 2)).map(|_| Channel::new(&n, sample_rate, false)).collect() };
        u.set(&Meq5Settings::default());
        u
    }

    pub fn set(&mut self, s: &Meq5Settings) {
        self.channels.iter_mut().for_each(|c| c.set(s));
    }

    pub fn reset(&mut self) {
        self.channels.iter_mut().for_each(Channel::reset);
    }

    pub fn process(&mut self, frame: &mut [f32]) {
        for (x, c) in frame.iter_mut().zip(self.channels.iter_mut()) {
            *x = c.step(*x);
        }
    }
}

/// The reference circuit's small-signal response (dB) at @p frequencies with the controls at @p s: its impulse
/// response, linearized, 1 s at 96 kHz (for the tests)
pub fn measure(s: &Meq5Settings, frequencies: &[f64]) -> Vec<f64> {
    let netlist = Netlist::parse(NETLIST).expect("pultec-meq5.cir parses");
    let mut c = Channel::new(&netlist, 48000.0, true);
    c.set(s);
    let (rate, n) = (96000.0, 96000);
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
                re += v * crate::math::cos(w * k as f64);
                im -= v * crate::math::sin(w * k as f64);
            }
            10.0 * crate::math::log10((re * re + im * im).max(1e-30))
        })
        .collect()
}

/// Each frequency's inductor and capacitor (the netlist's)
const LOW_L: [f64; 4] = [0.12, 0.28, 0.42, 0.52];
const LOW_C: [f64; 3] = [1e-6, 470e-9, 200e-9];
const MID_L: [f64; 6] = [0.034, 0.061, 0.108, 0.145, 0.277, 0.42];
const MID_C: [f64; 11] =
    [1.508e-6, 1.016e-6, 6.988e-7, 3.565e-7, 2.345e-7, 1.846e-7, 1.038e-7, 8.278e-8, 4.656e-8, 2.98e-8, 1.52e-8];
const HIGH_L: [f64; 2] = [0.477, 0.625];
const HIGH_C: [f64; 4] = [16e-9, 8.2e-9, 3.9e-9, 2e-9];

/// An inductor's resistance (the netlist's: 60 ohms times the root of its henries)
fn dcr(henries: f64) -> f64 {
    60.0 * henries.sqrt()
}

/// The passive network at @p s, from the input to the interstage's grids (as the netlist: T1 before it, the
/// interstage's primary and its secondary reflected after it), its reactive parts scaled by @p parts (the unit's own:
/// the low's, the mid's, the high's)
pub fn network(s: &Meq5Settings, parts: [f64; 3], n: &mut Network) {
    const IN: usize = 1;
    const T1: usize = 2;
    const A: usize = 3;
    const LW: usize = 4;
    const LX: usize = 5;
    const LC: usize = 6;
    const N1: usize = 7;
    const N2: usize = 8;
    const MW: usize = 9;
    const MQ: usize = 10;
    const MX: usize = 11;
    const MC: usize = 12;
    const HW: usize = 13;
    const HX: usize = 14;
    const HC: usize = 15;
    const B: usize = 16;
    const T2: usize = 17;
    const X1: usize = 18;
    const X2: usize = 19;
    const Z: usize = 20;
    n.clear();
    let knob = |x: f64| (x / 10.0).clamp(0.0, 1.0);
    let r = |ohms: f64| Part::R(ohms.max(END));
    let on = s.in_circuit;
    n.add(IN, T1, Part::R(50.0 + 62.0));
    n.add(T1, 0, Part::L(20.0));
    n.add(T1, A, Part::R(62.0));
    n.add(A, 0, Part::R(620.0));
    // LOW PEAK
    let share = knob(s.low_peak);
    n.add(A, LW, r(2.5e3 * (1.0 - share)));
    n.add(LW, N1, r(2.5e3 * share));
    if on {
        let (tap, cap) = LOW_PAIRS[s.low_frequency.min(4)];
        n.add(LW, LX, Part::L(LOW_L[tap] * parts[0]));
        n.add(LX, LC, Part::R(dcr(LOW_L[tap])));
        n.add(LC, N1, Part::C(LOW_C[cap] * parts[0]));
    }
    n.add(N1, 0, Part::R(1e3));
    // MID DIP
    n.add(N1, N2, Part::R(510.0));
    let share = negative_log(knob(s.mid_dip));
    n.add(N2, MW, r(2.5e3 * (1.0 - share)));
    n.add(MW, 0, r(2.5e3 * share));
    if on {
        let mid = s.mid_frequency.min(10);
        let l = MID_L[MID_TAPS[mid]];
        n.add(MW, MQ, Part::R(270.0));
        n.add(MQ, MX, Part::L(l * parts[1]));
        n.add(MX, MC, Part::R(dcr(l)));
        n.add(MC, 0, Part::C(MID_C[mid] * parts[1]));
    }
    // HIGH PEAK
    let share = knob(s.high_peak);
    n.add(N2, HW, r(10e3 * (1.0 - share)));
    n.add(HW, B, r(10e3 * share));
    if on {
        let (tap, cap) = HIGH_PAIRS[s.high_frequency.min(4)];
        n.add(HW, HX, Part::L(HIGH_L[tap] * parts[2]));
        n.add(HX, HC, Part::R(dcr(HIGH_L[tap])));
        n.add(HC, B, Part::C(HIGH_C[cap] * parts[2]));
    }
    n.add(B, 0, Part::R(5.1e3));
    // The interstage, as the EQP-1A's (pultec_eqp1a.rs)
    n.add(B, T2, Part::R(637.0));
    n.add(T2, 0, Part::L(100.0));
    n.add(T2, 0, Part::R(200e3));
    // (T2's leakage and the grids' Miller capacitance, far above the band, are the measured rest's: roots that far
    // would only cost the polynomials their precision)
    n.add(T2, X1, Part::R(256.5));
    n.add(X1, X2, Part::R(1e-3));
    n.add(X2, Z, Part::R(3750.0));
    n.add(Z, 0, Part::C(400e-12));
}

/// The network's nodes, its input and its output
pub const NETWORK_SHAPE: (usize, usize, usize) = (21, 1, 19);

/// A Pultec MEQ-5 by its equations (one channel, or a pair alike)
#[derive(Debug)]
pub struct Meq5 {
    network: Network,
    /// The network's gain at rest at 1 kHz, divided out
    rest: f64,
    filters: Vec<NetworkFilter>,
    up: Vec<Upsampler<2>>,
    down: Vec<Downsampler<2>>,
    parts: [f64; 3],
    settings: Option<Meq5Settings>,
}

impl Meq5 {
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
                [1.0 + 0.05 * draw(1), 1.0 + 0.05 * draw(2), 1.0 + 0.05 * draw(3)]
            }
            None => [1.0; 3],
        };
        let (nodes, input, output) = NETWORK_SHAPE;
        let mut network = Network::new(nodes, input, output);
        self::network(&Meq5Settings::default(), parts, &mut network);
        let (re, im) = network.response(1000.0);
        let rate = 4.0 * sample_rate;
        let mut u = Self {
            network,
            rest: (re * re + im * im).sqrt(),
            filters: (0..n).map(|_| NetworkFilter::new(rate)).collect(),
            up: (0..n).map(|_| Upsampler::new(sample_rate as f32)).collect(),
            down: (0..n).map(|_| Downsampler::new(sample_rate as f32)).collect(),
            parts,
            settings: None,
        };
        u.set(&Meq5Settings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.filters.len()
    }

    /// The response (dB) at @p f with the controls at @p s, as it plays (for tests)
    pub fn response_db(&self, s: &Meq5Settings, f: f64) -> f64 {
        let mut n = self.network.clone();
        network(s, self.parts, &mut n);
        let mut filter = self.filters[0].clone();
        filter.set(&n);
        20.0 * crate::math::log10(filter.magnitude(f) / self.rest)
    }

    pub fn set(&mut self, s: &Meq5Settings) {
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
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let g = 1.0 / self.rest;
        for (c, x) in frame.iter_mut().enumerate().take(self.filters.len()) {
            let mut buffer = [0.0f32; 8];
            self.up[c].process(&mut buffer, *x);
            for v in buffer.iter_mut().take(4) {
                *v = (self.filters[c].process_sized(f64::from(*v)) * g) as f32;
            }
            *x = self.down[c].process(&mut buffer);
        }
    }
}
