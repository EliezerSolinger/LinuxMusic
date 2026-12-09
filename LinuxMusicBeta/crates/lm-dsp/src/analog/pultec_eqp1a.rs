//! The Pultec EQP-1A program equalizer as a circuit (`spice/pultec-eqp1a.cir`): the Western Electric passive network,
//! the interstage transformer, the push-pull 12AX7 and 12AU7 with the output transformer's feedback winding. Its
//! controls set the network's pots and switches.
//!
//! The circuit runs at four times the rate (the high boost's resonances up to 16 kHz keep their places: at the rate
//! itself the bilinear transform would move 16 kHz to 12); the economy mode runs it linearized at its operating point
//! (the tubes too), at twice the rate.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::pow;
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
const CROSSFADE: usize = 960;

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
    pub economy: bool,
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
            economy: false,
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

/// A Pultec EQP-1A (one channel, or a pair alike)
#[derive(Debug)]
pub struct EqP1a {
    circuit: Vec<Channel>,
    economy: Vec<Channel>,
    settings: EqP1aSettings,
    crossing: usize,
}

impl EqP1a {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates and solves
    /// operating points: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let netlists: Vec<Netlist> = (0..channels.clamp(1, 2) as u64)
            .map(|i| {
                let n = Netlist::parse(NETLIST).expect("pultec-eqp1a.cir parses");
                match unit {
                    Some(s) => n.toleranced(s ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
                    None => n,
                }
            })
            .collect();
        let mut u = Self {
            circuit: netlists.iter().map(|n| Channel::new(n, sample_rate, false)).collect(),
            economy: netlists.iter().map(|n| Channel::new(n, sample_rate, true)).collect(),
            settings: EqP1aSettings { low_boost: -1.0, ..Default::default() },
            crossing: CROSSFADE,
        };
        u.set(&EqP1aSettings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.circuit.len()
    }

    pub fn set(&mut self, s: &EqP1aSettings) {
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
