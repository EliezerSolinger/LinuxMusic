//! The Fairchild 670 stereo limiter, its circuits solved at each sample: `spice/fairchild670.cir` (the INPUT
//! attenuator, T101, the push-pull of eight 6386 sections, T102 into the line) and `spice/fairchild670-sidechain.cir`
//! (T103, the AC and DC THRESHOLD, the 12AX7, 12BH7 and 6973 stages into T104, the bridge and the time constants);
//! the audio path at twice the rate, the sidechain at the rate. The sidechain reads the output (the 670 is a feedback
//! limiter) and its control line reaches the 6386s' grids one sample later.
//!
//! Two channels, independent (LEFT-RIGHT) or limiting the sum and the difference (LAT-VERT: the matrix in front and
//! the matrix behind, as the mode switch's).
//!
//! The economy mode: every part linearized at its operating point but the 6386s, the sidechain's 12AX7s and 6973s and
//! the bridge's diodes, at the rate.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

pub const AUDIO_NETLIST: &str = include_str!("../../spice/fairchild670.cir");
pub const SIDECHAIN_NETLIST: &str = include_str!("../../spice/fairchild670-sidechain.cir");

/// How much faster than the host the circuits run
const OVERSAMPLING: usize = 2;
/// Ohms: a pot's end; a switch closed and open
const POT_END: f64 = 1.0;
const CLOSED: f64 = 0.1;
const OPEN: f64 = 1e12;
/// The INPUT attenuator's impedance (a bridged "T"), and the pots' tracks
const INPUT_Z: f64 = 600.0;
const AC_POT: f64 = 100e3;
const DC_POT: f64 = 100e3;
/// The ZERO bias on the control line at rest
pub const ZERO_BIAS: f64 = -7.2;
/// The INPUT step for unity gain below the threshold (the manual: "approx. 10 db"), from 600 ohms; and the DC
/// THRESHOLD's factory setting: curve 3 of the manual's "INPUT VS. OUTPUT CURVES" (`tests/fairchild670.rs`)
pub const UNITY_INPUT_DB: f64 = 13.0;
pub const DC_FACTORY: f64 = 0.44;
/// The DC THRESHOLD's travel on the model's pot: the manual's curves 5 ("slightly CW from CCW": a limiter at
/// +10 dBm), 3 (the factory's) and 4 ("slightly CCW from CW": a compressor) fall on its first 45 % (further, the
/// 12AX7s leave class B for class A and the sidechain's gain pins the output; the bias network is Raffensperger's
/// figure's, R116 270 k from 240 V: the real one's span is narrower)
const DC_SPAN: f64 = 0.45;
/// Samples over which a switch of mode crosses from one engine to the other
const CROSSFADE: usize = 960;
/// The second channel's parts are drawn from the first's seed and this
const SECOND_CHANNEL: u64 = 0x0670_0670_6386;
/// The parts the economy mode keeps nonlinear: the 6386s, the 12AX7s (class B: their crossover is the threshold), the
/// 6973s (their saturation, the control line's limit) and the bridge
const KEPT_AUDIO: [&str; 2] = ["XA", "XB"];
const KEPT_SIDECHAIN: [&str; 8] = ["XV105a", "XV105b", "XV107", "XV108", "D1", "D2", "D3", "D4"];
/// The meter's envelopes' fall (s): a VU's needle after them
const METER_FALL: f64 = 0.3;
/// The plates' supply, and the BAL reading's averaging (per subsample)
const PLATE_SUPPLY: f64 = 240.0;
const PLATE_AVERAGE: f64 = 1e-4;
/// Ohms from the supply to a plate (R107 and half the primary's winding): its drop is the half's current
const PLATE_FEED: f64 = 32.5;

/// The mode switch
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Two independent limiters
    LeftRight,
    /// The sum (lateral) and the difference (vertical) limited, as a stereo disc's cutter needs
    LatVert,
}

/// A channel's controls, and the unit's
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fairchild670Settings {
    /// INPUT GAIN: the attenuator's loss, 0 to 20 dB in 1 dB steps (each channel)
    pub input_db: [f64; 2],
    /// AC THRESHOLD, 0 (fully counterclockwise: no limiting) to 1
    pub ac_threshold: [f64; 2],
    /// DC THRESHOLD (inside, a screwdriver's), 0 (fully counterclockwise: the threshold highest) to 1; the factory's
    /// [`DC_FACTORY`]
    pub dc_threshold: [f64; 2],
    /// TIME CONSTANT, 1 to 6
    pub time_constant: [u8; 2],
    pub mode: Mode,
    pub economy: bool,
}

impl Default for Fairchild670Settings {
    /// The factory's: curve 3 (AC THRESHOLD fully clockwise, DC THRESHOLD where the factory leaves it), the manual's
    /// "unity gain" (its INPUT step, [`UNITY_INPUT_DB`]), time constant 3
    fn default() -> Self {
        Self {
            input_db: [UNITY_INPUT_DB; 2],
            ac_threshold: [1.0; 2],
            dc_threshold: [DC_FACTORY; 2],
            time_constant: [3; 2],
            mode: Mode::LeftRight,
            economy: false,
        }
    }
}

/// The attenuator's two arms (bridge, shunt) for a loss in dB: R1A R1B = 600 squared
fn input_arms(db: f64) -> (f64, f64) {
    let excess = crate::math::exp(db.clamp(0.0, 40.0) / 20.0 * core::f64::consts::LN_10) - 1.0;
    if excess <= 1e-9 {
        return (POT_END, OPEN);
    }
    ((INPUT_Z * excess).max(POT_END), (INPUT_Z / excess).min(OPEN))
}

/// The AC THRESHOLD pot's five resistors (end to wiper, end to centre, wiper to centre, centre to line, wiper to
/// line) at a rotation (0: the wiper at the centre line's end; 1: at the winding's end)
fn ac_pot(rotation: f64) -> [f64; 5] {
    let s = rotation.clamp(0.0, 1.0) * AC_POT;
    let half = AC_POT / 2.0;
    let r = |v: f64| v.max(POT_END);
    if s >= half { [r(AC_POT - s), OPEN, r(s - half), half, OPEN] } else { [OPEN, half, r(half - s), OPEN, r(s)] }
}

/// The time constant switch: (CT +2 uF, CT +4 uF, RT with 68 k, RT with 470 k, RU-CU, RV-CV) closed, by position
/// (Raffensperger's table 3)
fn time_switches(position: u8) -> [bool; 6] {
    match position.clamp(1, 6) {
        1 => [false, false, true, false, false, false],
        2 => [false, false, false, true, false, false],
        3 => [true, false, false, false, false, false],
        4 => [true, true, false, false, false, false],
        5 => [true, false, false, false, true, false],
        _ => [false, false, false, false, true, true],
    }
}

#[derive(Debug)]
struct ChannelIds {
    bridge: ResistorId,
    shunt: ResistorId,
    ac: [[ResistorId; 5]; 2],
    dc_line: ResistorId,
    dc_cathodes: ResistorId,
    switches: [ResistorId; 6],
}

/// One channel's circuits
#[derive(Debug)]
struct Channel {
    audio: Circuit,
    sidechain: Circuit,
    ids: ChannelIds,
    control: f64,
    output: f64,
    up: Upsampler<1>,
    down: Downsampler<1>,
    /// The meter's envelopes of the input and the output (peak, falling)
    envelope: [f64; 2],
    /// The two halves' plates, averaged (the BAL positions' reading)
    plates: [f64; 2],
}

impl Channel {
    fn new(audio: &Netlist, sidechain: &Netlist, sample_rate: f64, linear: bool) -> Self {
        let rate = if linear { sample_rate } else { sample_rate * OVERSAMPLING as f64 };
        let mut audio = Circuit::new(audio, rate).expect("fairchild670.cir solves");
        // (the sidechain at the rate: its control line moves slowly, its attack is ten samples)
        let mut sidechain = Circuit::new(sidechain, sample_rate).expect("fairchild670-sidechain.cir solves");
        let r = |c: &Circuit, n: &str| c.resistor(n).unwrap_or_else(|| panic!("{n}"));
        let ids = ChannelIds {
            bridge: r(&audio, "R1A"),
            shunt: r(&audio, "R1B"),
            ac: [
                ["R1a", "R2a", "R3a", "R4a", "R5a"].map(|n| r(&sidechain, n)),
                ["R1b", "R2b", "R3b", "R4b", "R5b"].map(|n| r(&sidechain, n)),
            ],
            dc_line: r(&sidechain, "R117a"),
            dc_cathodes: r(&sidechain, "R117b"),
            switches: ["RSCT2", "RSCT4", "RSR68", "RSR470", "RSRU", "RSRV"].map(|n| r(&sidechain, n)),
        };
        audio.settle(&[0.0, ZERO_BIAS]).expect("the 670's operating point");
        sidechain.settle(&[0.0]).expect("the 670 sidechain's operating point");
        if linear {
            audio.linearize_except(&KEPT_AUDIO);
            sidechain.linearize_except(&KEPT_SIDECHAIN);
        }
        let rate32 = sample_rate as f32;
        Self {
            audio,
            sidechain,
            ids,
            control: ZERO_BIAS,
            output: 0.0,
            up: Upsampler::new(rate32),
            down: Downsampler::new(rate32),
            envelope: [0.0; 2],
            plates: [PLATE_SUPPLY; 2],
        }
    }

    fn set(&mut self, s: &Fairchild670Settings, c: usize) {
        let (bridge, shunt) = input_arms(s.input_db[c]);
        self.audio.set_resistance(self.ids.bridge, bridge);
        self.audio.set_resistance(self.ids.shunt, shunt);
        let pot = ac_pot(s.ac_threshold[c]);
        for half in &self.ids.ac {
            for (id, v) in half.iter().zip(pot) {
                self.sidechain.set_resistance(*id, v);
            }
        }
        // DC THRESHOLD: counterclockwise, its wiper toward the cathodes (the 12AX7s biased toward cutoff: the threshold
        // up; the manual's curve 5, "slightly CW from CCW", limits at +10 dBm)
        let d = 1.0 - DC_SPAN * s.dc_threshold[c].clamp(0.0, 1.0);
        self.sidechain.set_resistance(self.ids.dc_line, (d * DC_POT).max(POT_END));
        self.sidechain.set_resistance(self.ids.dc_cathodes, ((1.0 - d) * DC_POT).max(POT_END));
        for (id, on) in self.ids.switches.iter().zip(time_switches(s.time_constant[c])) {
            self.sidechain.set_resistance(*id, if on { CLOSED } else { OPEN });
        }
    }

    fn reset(&mut self) {
        self.audio.reset();
        self.sidechain.reset();
        self.up.reset();
        self.down.reset();
        self.control = ZERO_BIAS;
        self.output = 0.0;
        self.envelope = [0.0; 2];
        self.plates = [PLATE_SUPPLY; 2];
    }

    /// The meter's envelopes follow a sample's input and output (volts)
    #[inline]
    fn follow(&mut self, x: f64, y: f64, fall: f64) {
        for (e, v) in self.envelope.iter_mut().zip([x.abs(), y.abs()]) {
            *e = if v > *e { v } else { *e * fall };
        }
    }

    /// One subsample of the audio path: the input in volts, the output in volts
    #[inline]
    fn step(&mut self, x: f64, audio_out: &mut [f64; 3]) -> f64 {
        self.audio.step(&[x, self.control], audio_out);
        self.output = audio_out[0];
        for (avg, v) in self.plates.iter_mut().zip([audio_out[1], audio_out[2]]) {
            *avg += PLATE_AVERAGE * (v - *avg);
        }
        self.output
    }

    /// One sample of the sidechain, from the output's last subsample
    #[inline]
    fn side(&mut self, sidechain_out: &mut [f64; 4]) {
        self.sidechain.step(&[self.output], sidechain_out);
        self.control = sidechain_out[0];
    }
}

/// One engine: the two channels
#[derive(Debug)]
struct Engine {
    channels: Vec<Channel>,
    linear: bool,
    audio_out: [f64; 3],
    sidechain_out: [f64; 4],
    /// The meter's envelopes' fall per sample
    fall: f64,
}

impl Engine {
    fn new(netlists: &[(Netlist, Netlist)], sample_rate: f64, linear: bool) -> Self {
        Self {
            channels: netlists.iter().map(|(a, s)| Channel::new(a, s, sample_rate, linear)).collect(),
            linear,
            audio_out: [0.0; 3],
            sidechain_out: [0.0; 4],
            fall: crate::math::exp(-1.0 / (METER_FALL * sample_rate)),
        }
    }

    fn set(&mut self, s: &Fairchild670Settings) {
        for (c, channel) in self.channels.iter_mut().enumerate() {
            channel.set(s, c);
        }
    }

    fn reset(&mut self) {
        self.channels.iter_mut().for_each(Channel::reset);
    }

    /// The two channels' inputs (after the mode's matrix) to their outputs, in place
    fn play(&mut self, frame: &mut [f32]) {
        let n = self.channels.len().min(frame.len());
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let channel = &mut self.channels[c];
            let input = f64::from(*x);
            if self.linear {
                let y = channel.step(f64::from(*x) * f64::from(VOLTS_PER_UNIT), &mut self.audio_out);
                *x = (y / f64::from(VOLTS_PER_UNIT)) as f32;
            } else {
                let mut buffer = [0.0f32; 8];
                channel.up.process(&mut buffer, *x);
                for sample in buffer.iter_mut().take(OVERSAMPLING) {
                    let y = channel.step(f64::from(*sample) * f64::from(VOLTS_PER_UNIT), &mut self.audio_out);
                    *sample = (y / f64::from(VOLTS_PER_UNIT)) as f32;
                }
                *x = channel.down.process(&mut buffer);
            }
            channel.side(&mut self.sidechain_out);
            channel.follow(input, f64::from(*x), self.fall);
        }
    }
}

/// A Fairchild 670 (one channel, or both)
#[derive(Debug)]
pub struct Fairchild670 {
    circuit: Engine,
    economy: Engine,
    economic: bool,
    crossing: usize,
    /// The stage's gain at rest (the meter's zero)
    rest_gain: f64,
    settings: Fairchild670Settings,
}

impl Fairchild670 {
    /// @p channels channels (1 or 2) whose seed is @p unit (each part off its value as a built unit's are; `None`:
    /// the reference unit). Allocates and solves operating points: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let channels = channels.clamp(1, 2);
        let seed =
            |i: usize| unit.map(|s| if i == 0 { s } else { s ^ SECOND_CHANNEL.wrapping_mul(0x9e37_79b9_7f4a_7c15) });
        let netlist = |text: &str, i: usize| {
            let n = Netlist::parse(text).expect("the 670's netlists parse");
            match seed(i) {
                Some(s) => n.toleranced(s),
                None => n,
            }
        };
        let netlists: Vec<(Netlist, Netlist)> =
            (0..channels).map(|i| (netlist(AUDIO_NETLIST, i), netlist(SIDECHAIN_NETLIST, i))).collect();
        let rest_gain = rest_gain(&netlists[0].0, sample_rate);
        let mut f = Self {
            circuit: Engine::new(&netlists, sample_rate, false),
            economy: Engine::new(&netlists, sample_rate, true),
            economic: false,
            crossing: CROSSFADE,
            rest_gain,
            settings: Fairchild670Settings { input_db: [-1.0; 2], ..Default::default() },
        };
        f.set(&Fairchild670Settings::default());
        f
    }

    pub fn channels(&self) -> usize {
        self.circuit.channels.len()
    }

    /// The controls; pots and switches move at once (call at block rate with smoothed values)
    pub fn set(&mut self, settings: &Fairchild670Settings) {
        if *settings == self.settings {
            return;
        }
        self.circuit.set(settings);
        self.economy.set(settings);
        if settings.economy != self.economic {
            if settings.economy {
                self.economy.reset();
            } else {
                self.circuit.reset();
            }
            self.economic = settings.economy;
            self.crossing = 0;
        }
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.circuit.reset();
        self.economy.reset();
        self.crossing = CROSSFADE;
    }

    fn playing(&self) -> &Engine {
        if self.economic { &self.economy } else { &self.circuit }
    }

    /// Channel @p c's control line (V)
    pub fn control(&self, c: usize) -> f64 {
        let e = self.playing();
        e.channels[c.min(e.channels.len() - 1)].control
    }

    /// The gain reduction channel @p c's meter reads (dB, positive): the output's envelope against the input's at the
    /// stage's gain at rest (the meter is the 6386s' plate current, which the control sets: zeroed at rest, its scale
    /// the gain reduction)
    pub fn reduction(&self, c: usize) -> f64 {
        let e = self.playing();
        let c = c.min(e.channels.len() - 1);
        let [x, y] = e.channels[c].envelope;
        if x < 1e-6 {
            return 0.0;
        }
        let input = crate::math::exp(-self.settings.input_db[c] / 20.0 * core::f64::consts::LN_10);
        (20.0 * crate::math::log10(self.rest_gain * input * x / y.max(1e-12))).max(0.0)
    }

    /// The two halves' plate currents (mA) of channel @p c, averaged: the METERING switch's BAL positions (the
    /// BALANCE adjustment makes them equal)
    pub fn plate_currents(&self, c: usize) -> [f64; 2] {
        let e = self.playing();
        let p = e.channels[c.min(e.channels.len() - 1)].plates;
        p.map(|v| (PLATE_SUPPLY - v) / PLATE_FEED * 1e3)
    }

    /// Newton's iterations of channel @p c's last (sub)sample (audio, sidechain), for benchmarks
    pub fn iterations(&self, c: usize) -> [usize; 2] {
        let e = self.playing();
        [e.channels[c].audio.iterations, e.channels[c].sidechain.iterations]
    }

    /// Samples each circuit of channel @p c had to solve by continuation (audio, sidechain), for tests
    pub fn restarts(&self, c: usize) -> [u64; 2] {
        let e = self.playing();
        [e.channels[c].audio.restarts, e.channels[c].sidechain.restarts]
    }

    /// One sample of each channel, in place (`frame`: one per channel)
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels().min(frame.len());
        let frame = &mut frame[..n];
        // LAT-VERT: the sum and the difference in, and back out
        let matrix = n == 2 && self.settings.mode == Mode::LatVert;
        if matrix {
            let (l, r) = (frame[0], frame[1]);
            frame[0] = 0.5 * (l + r);
            frame[1] = 0.5 * (l - r);
        }
        let (playing, other) =
            if self.economic { (&mut self.economy, &mut self.circuit) } else { (&mut self.circuit, &mut self.economy) };
        if self.crossing >= CROSSFADE {
            playing.play(frame);
        } else {
            let fade = self.crossing as f32 / CROSSFADE as f32;
            self.crossing += 1;
            let mut out = [0.0f32; 2];
            out[..n].copy_from_slice(frame);
            other.play(&mut out[..n]);
            playing.play(frame);
            for (x, o) in frame.iter_mut().zip(out) {
                *x = *x * fade + o * (1.0 - fade);
            }
        }
        if matrix {
            let (lat, vert) = (frame[0], frame[1]);
            frame[0] = lat + vert;
            frame[1] = lat - vert;
        }
    }
}

/// The stage's small-signal gain at rest (output over input, 1 kHz, the INPUT attenuator as built: 0 dB), for the
/// meter's zero (`reduction` takes the INPUT step's loss off it)
fn rest_gain(audio: &Netlist, sample_rate: f64) -> f64 {
    let mut c = Circuit::new(audio, sample_rate).expect("fairchild670.cir solves");
    c.settle(&[0.0, ZERO_BIAS]).expect("the 670's operating point");
    c.linearize_except(&[]);
    let mut out = [0.0; 3];
    let n = (0.05 * sample_rate) as usize;
    let (mut s, mut cc) = (0.0, 0.0);
    for i in 0..2 * n {
        let ph = 2.0 * core::f64::consts::PI * 1000.0 * i as f64 / sample_rate;
        c.step(&[0.01 * crate::math::sin(ph), ZERO_BIAS], &mut out);
        if i >= n {
            s += out[0] * crate::math::sin(ph);
            cc += out[0] * crate::math::cos(ph);
        }
    }
    2.0 * (s * s + cc * cc).sqrt() / n as f64 / 0.01
}
