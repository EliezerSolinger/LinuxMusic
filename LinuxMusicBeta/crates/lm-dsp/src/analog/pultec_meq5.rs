//! The Pultec MEQ-5 mid-range equalizer as a circuit (`spice/pultec-meq5.cir`): its three passive sections (LOW PEAK,
//! MID DIP, HIGH PEAK) and the EQP-1A's amplifier. Its controls set the sections' pots and switches.
//!
//! The circuit runs at four times the rate; the economy mode runs it linearized at its operating point (the tubes
//! too), at twice the rate.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::pow;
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
const CROSSFADE: usize = 960;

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
    pub economy: bool,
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
            economy: false,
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

/// A Pultec MEQ-5 (one channel, or a pair alike)
#[derive(Debug)]
pub struct Meq5 {
    circuit: Vec<Channel>,
    economy: Vec<Channel>,
    settings: Meq5Settings,
    crossing: usize,
}

impl Meq5 {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates and solves
    /// operating points: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let netlists: Vec<Netlist> = (0..channels.clamp(1, 2) as u64)
            .map(|i| {
                let n = Netlist::parse(NETLIST).expect("pultec-meq5.cir parses");
                match unit {
                    Some(s) => n.toleranced(s ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
                    None => n,
                }
            })
            .collect();
        let mut u = Self {
            circuit: netlists.iter().map(|n| Channel::new(n, sample_rate, false)).collect(),
            economy: netlists.iter().map(|n| Channel::new(n, sample_rate, true)).collect(),
            settings: Meq5Settings { low_peak: -1.0, ..Default::default() },
            crossing: CROSSFADE,
        };
        u.set(&Meq5Settings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.circuit.len()
    }

    pub fn set(&mut self, s: &Meq5Settings) {
        if s == &self.settings {
            return;
        }
        if s.economy != self.settings.economy {
            self.crossing = 0;
        }
        for c in self.circuit.iter_mut().chain(self.economy.iter_mut()) {
            c.set(s);
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.circuit.iter_mut().chain(self.economy.iter_mut()).for_each(Channel::reset);
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels().min(frame.len());
        let (playing, other) = if self.settings.economy {
            (&mut self.economy, &mut self.circuit)
        } else {
            (&mut self.circuit, &mut self.economy)
        };
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let y = playing[c].step(*x);
            if self.crossing < CROSSFADE {
                let fade = self.crossing as f32 / CROSSFADE as f32;
                let z = other[c].step(*x);
                *x = y * fade + z * (1.0 - fade);
            } else {
                *x = y;
            }
        }
        if self.crossing < CROSSFADE {
            self.crossing += 1;
        }
    }
}
