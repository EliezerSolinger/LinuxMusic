//! The Fairchild 670 stereo limiter, its circuits solved at each sample: `spice/fairchild670.cir` (the INPUT
//! attenuator, T101, the push-pull of eight 6386 sections, T102 into the line) and `spice/fairchild670-sidechain.cir`
//! (T103, the AC and DC THRESHOLD, the 12AX7, 12BH7 and 6973 stages into T104, the bridge and the time constants);
//! the audio path at twice the rate, the sidechain at the rate. The sidechain reads the output (the 670 is a feedback
//! limiter) and its control line reaches the 6386s' grids one sample later.
//!
//! Two channels, independent (LEFT-RIGHT) or limiting the sum and the difference (LAT-VERT: the matrix in front and
//! the matrix behind, as the mode switch's).
//!
//! The circuits are the reference: what plays is [`Fairchild670`], their equations, fitted to what the circuits measure
//! ([`reference`], `fairchild670_fit.rs`); [`Fairchild670Circuit`] runs the circuits themselves, for the tests and the
//! fits.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::circuit::{Circuit, Netlist, ResistorId};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::oversampling::{Downsampler, Upsampler};

use super::fairchild670_fit as fit;

pub const AUDIO_NETLIST: &str = include_str!("../../spice/fairchild670.cir");
pub const SIDECHAIN_NETLIST: &str = include_str!("../../spice/fairchild670-sidechain.cir");

/// How much faster than the host the circuits run, and the equations (the push-pull near its cutoff is a sharp
/// nonlinearity: its harmonics must not fold back)
const OVERSAMPLING: usize = 2;
const EQUATIONS_OVERSAMPLING: usize = 4;
/// The low-latency mode's oversampling
const EQUATIONS_OVERSAMPLING_LOW: usize = 2;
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
/// The second channel's parts are drawn from the first's seed and this
const SECOND_CHANNEL: u64 = 0x0670_0670_6386;
/// The meter's envelopes' fall (s): a VU's needle after them
const METER_FALL: f64 = 0.3;
/// The plates' supply, and the BAL reading's averaging (per subsample)
const PLATE_SUPPLY: f64 = 240.0;
const PLATE_AVERAGE: f64 = 1e-4;
/// Ohms from the supply to a plate (R107 and half the primary's winding): its drop is the half's current
const PLATE_FEED: f64 = 32.5;
/// The audio path's probes (the netlist's: out, pa, pb, grid, cathodes) and the sidechain's (control, s7, pa3, pa1, grid,
/// plates)
const AUDIO_OUTPUTS: usize = 5;
const SIDECHAIN_OUTPUTS: usize = 6;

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
    fn new(audio: &Netlist, sidechain: &Netlist, sample_rate: f64) -> Self {
        let rate = sample_rate * OVERSAMPLING as f64;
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
    fn step(&mut self, x: f64, audio_out: &mut [f64; AUDIO_OUTPUTS]) -> f64 {
        self.audio.step(&[x, self.control], audio_out);
        self.output = audio_out[0];
        for (avg, v) in self.plates.iter_mut().zip([audio_out[1], audio_out[2]]) {
            *avg += PLATE_AVERAGE * (v - *avg);
        }
        self.output
    }

    /// One sample of the sidechain, from the output's last subsample
    #[inline]
    fn side(&mut self, sidechain_out: &mut [f64; SIDECHAIN_OUTPUTS]) {
        self.sidechain.step(&[self.output], sidechain_out);
        self.control = sidechain_out[0];
    }
}

/// One engine: the two channels
#[derive(Debug)]
struct Engine {
    channels: Vec<Channel>,
    audio_out: [f64; AUDIO_OUTPUTS],
    sidechain_out: [f64; SIDECHAIN_OUTPUTS],
    /// The meter's envelopes' fall per sample
    fall: f64,
}

impl Engine {
    fn new(netlists: &[(Netlist, Netlist)], sample_rate: f64) -> Self {
        Self {
            channels: netlists.iter().map(|(a, s)| Channel::new(a, s, sample_rate)).collect(),
            audio_out: [0.0; AUDIO_OUTPUTS],
            sidechain_out: [0.0; SIDECHAIN_OUTPUTS],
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
            let mut buffer = [0.0f32; 8];
            channel.up.process(&mut buffer, *x);
            for sample in buffer.iter_mut().take(OVERSAMPLING) {
                let y = channel.step(f64::from(*sample) * f64::from(VOLTS_PER_UNIT), &mut self.audio_out);
                *sample = (y / f64::from(VOLTS_PER_UNIT)) as f32;
            }
            *x = channel.down.process(&mut buffer);
            channel.side(&mut self.sidechain_out);
            channel.follow(input, f64::from(*x), self.fall);
        }
    }
}

/// A Fairchild 670 (one channel, or both), its circuits solved at each sample: the reference
#[derive(Debug)]
pub struct Fairchild670Circuit {
    circuit: Engine,
    /// The stage's gain at rest (the meter's zero)
    rest_gain: f64,
    settings: Fairchild670Settings,
}

impl Fairchild670Circuit {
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
            circuit: Engine::new(&netlists, sample_rate),
            rest_gain,
            settings: Fairchild670Settings { input_db: [-1.0; 2], ..Default::default() },
        };
        f.set(&Fairchild670Settings::default());
        f
    }

    pub fn channels(&self) -> usize {
        self.circuit.channels.len()
    }

    /// The controls; pots and switches move at once
    pub fn set(&mut self, settings: &Fairchild670Settings) {
        if *settings == self.settings {
            return;
        }
        self.circuit.set(settings);
        self.settings = *settings;
    }

    pub fn reset(&mut self) {
        self.circuit.reset();
    }

    /// Channel @p c's control line (V)
    pub fn control(&self, c: usize) -> f64 {
        let e = &self.circuit;
        e.channels[c.min(e.channels.len() - 1)].control
    }

    /// The gain reduction channel @p c's meter reads (dB, positive): as [`Fairchild670::reduction`]
    pub fn reduction(&self, c: usize) -> f64 {
        let e = &self.circuit;
        let c = c.min(e.channels.len() - 1);
        meter(self.rest_gain, self.settings.input_db[c], e.channels[c].envelope)
    }

    /// The two halves' plate currents (mA) of channel @p c, averaged: the METERING switch's BAL positions
    pub fn plate_currents(&self, c: usize) -> [f64; 2] {
        let e = &self.circuit;
        let p = e.channels[c.min(e.channels.len() - 1)].plates;
        p.map(|v| (PLATE_SUPPLY - v) / PLATE_FEED * 1e3)
    }

    /// The sidechain's probes at its last sample (the last channel's: control, s7, pa3, pa1, grid, plates), for the fits
    #[doc(hidden)]
    pub fn probes(&self) -> [f64; SIDECHAIN_OUTPUTS] {
        self.circuit.sidechain_out
    }

    /// Newton's iterations of channel @p c's last (sub)sample (audio, sidechain), for benchmarks
    pub fn iterations(&self, c: usize) -> [usize; 2] {
        let e = &self.circuit;
        [e.channels[c].audio.iterations, e.channels[c].sidechain.iterations]
    }

    /// Samples each circuit of channel @p c had to solve by continuation (audio, sidechain), for tests
    pub fn restarts(&self, c: usize) -> [u64; 2] {
        let e = &self.circuit;
        [e.channels[c].audio.restarts, e.channels[c].sidechain.restarts]
    }

    /// One sample of each channel, in place (`frame`: one per channel)
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels().min(frame.len());
        let frame = &mut frame[..n];
        let matrix = n == 2 && self.settings.mode == Mode::LatVert;
        matrix_in(frame, matrix);
        self.circuit.play(frame);
        matrix_out(frame, matrix);
    }
}

/// LAT-VERT: the sum and the difference in
#[inline]
fn matrix_in(frame: &mut [f32], on: bool) {
    if on {
        let (l, r) = (frame[0], frame[1]);
        frame[0] = 0.5 * (l + r);
        frame[1] = 0.5 * (l - r);
    }
}

/// LAT-VERT: and back out
#[inline]
fn matrix_out(frame: &mut [f32], on: bool) {
    if on {
        let (lat, vert) = (frame[0], frame[1]);
        frame[0] = lat + vert;
        frame[1] = lat - vert;
    }
}

/// The meter's gain reduction (dB, positive): the output's envelope against the input's at the stage's gain at rest
/// (@p rest_gain; the meter is the 6386s' plate current, which the control sets: zeroed at rest, its scale the gain
/// reduction), the INPUT step's loss (@p input_db) taken off
fn meter(rest_gain: f64, input_db: f64, [x, y]: [f64; 2]) -> f64 {
    if x < 1e-6 {
        return 0.0;
    }
    let input = crate::math::exp(-input_db / 20.0 * core::f64::consts::LN_10);
    (20.0 * crate::math::log10(rest_gain * input * x / y.max(1e-12))).max(0.0)
}

/// The stage's small-signal gain at rest (output over input, 1 kHz, the INPUT attenuator as built: 0 dB), for the
/// meter's zero (`reduction` takes the INPUT step's loss off it)
fn rest_gain(audio: &Netlist, sample_rate: f64) -> f64 {
    let mut c = Circuit::new(audio, sample_rate).expect("fairchild670.cir solves");
    c.settle(&[0.0, ZERO_BIAS]).expect("the 670's operating point");
    c.linearize_except(&[]);
    let mut out = [0.0; AUDIO_OUTPUTS];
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

/// The control's excursions (V below the ZERO bias) at which the push-pull is measured, and the grids' differential
/// voltages (0 to the span: the push-pull is odd)
pub const CONTROL_STEP: f64 = 2.0;
pub const CONTROL_POINTS: usize = 51;
pub const PUSH_PULL_SPAN: f64 = 320.0;
pub const PUSH_PULL_POINTS: usize = 161;
/// The AC and DC THRESHOLD's settings at which the 12AX7s' transfer is measured (AC's: its grids' source), and the
/// grids' differential voltages (0 to the span: the pair is odd)
pub const AC_ROWS: usize = 11;
pub const DC_POINTS: usize = 21;
pub const TRANSFER_SPAN: f64 = 60.0;
pub const TRANSFER_POINTS: usize = 61;
/// The linear responses are measured at this many times 48 kHz (and fitted there)
pub const FINE: f64 = 8.0;
/// The AC THRESHOLD's rotations at which the front's gain is measured
pub const AC_POINTS: usize = 21;

/// What the reference circuits measure, for the equations' fit
#[derive(Clone, Debug)]
pub struct Reference {
    /// The audio path (INPUT at 0 dB, linearized at rest, at FINE times 48 kHz): the input to the 6386s' grids (their
    /// differential), and to the line; complex
    pub grids: Vec<(f64, f64)>,
    pub audio: Vec<(f64, f64)>,
    /// The cathodes' differential (the 6386s' grid to cathode voltage is the grids' less it), complex
    pub cathodes: Vec<(f64, f64)>,
    /// The line's volts per ampere of the two halves' differential current (at 1 kHz: T102 and its loads; signed)
    pub line_per_amp: f64,
    /// The push-pull: the line's voltage (signed: T102 inverts) for the grids' differential to the cathodes'
    /// 0..PUSH_PULL_SPAN, by control (k·CONTROL_STEP V below the ZERO bias)
    pub push_pull: Vec<Vec<f64>>,
    /// A half's plate current (mA) at rest at each control
    pub plates: Vec<f64>,
    /// The line over the grids' swing to the cathodes at each control (linearized there, at FINE times 48 kHz), at
    /// [`LOWS`] and 1 kHz: T102's lows, which the tubes' plate resistance holds up
    pub lows: Vec<Vec<f64>>,
    /// The sidechain's front (the output to the 12AX7s' grids, AC THRESHOLD fully clockwise, at FINE times 48 kHz), complex
    pub front: Vec<(f64, f64)>,
    /// The front's gain at 1 kHz by AC THRESHOLD's rotation (k / (AC_POINTS - 1)), against fully clockwise
    pub ac: Vec<f64>,
    /// The back (the 12AX7s' plates' differential to the bridge's input, linearized, at FINE times 48 kHz), complex
    pub back: Vec<(f64, f64)>,
    /// The 12AX7s' transfer: their plates' differential (V) at the peak of a tone whose grids' unloaded differential
    /// reaches 0..TRANSFER_SPAN, by AC THRESHOLD (k / (AC_ROWS - 1)) and DC THRESHOLD (k / (DC_POINTS - 1))
    pub transfer: Vec<Vec<Vec<f64>>>,
    /// The audio path's gain at rest (1 kHz, the meter's zero)
    pub rest_gain: f64,
}

/// One channel of the reference circuits at @p s, settled there (at @p rate, the audio at twice it)
fn settled_channel(s: &Fairchild670Settings, rate: f64, control: f64) -> Channel {
    let audio = Netlist::parse(AUDIO_NETLIST).expect("the 670's netlists parse");
    let sidechain = Netlist::parse(SIDECHAIN_NETLIST).expect("the 670's netlists parse");
    let mut c = Channel::new(&audio, &sidechain, rate);
    c.set(s, 0);
    c.audio.settle(&[0.0, control]).expect("the 670's operating point");
    c.sidechain.settle(&[0.0]).expect("the 670 sidechain's operating point");
    c
}

/// An impulse response's DFT at @p f (Hz) at @p rate
fn dft(h: &[f64], f: f64, rate: f64) -> (f64, f64) {
    let w = 2.0 * core::f64::consts::PI * f / rate;
    let (mut re, mut im) = (0.0, 0.0);
    for (k, v) in h.iter().enumerate() {
        re += v * crate::math::cos(w * k as f64);
        im -= v * crate::math::sin(w * k as f64);
    }
    (re, im)
}

/// A memoryless odd stage's map, by tones: @p step runs the circuit a sample (its input to the stage's output and
/// the stage's own input, measured); a 997 Hz tone at rising amplitudes (@p per_reach of the input per volt of the
/// stage's), each sample's output against the stage's input @p lag samples before (the way out's phase), averaged by
/// bins of 0..@p span (@p points); each bin from the smallest tone that reaches it (the larger ones bend the operating
/// point more)
fn pair_map(
    span: f64,
    points: usize,
    per_reach: f64,
    lag: f64,
    rate: f64,
    mut step: impl FnMut(f64) -> (f64, f64),
) -> Vec<f64> {
    let tone = 997.0;
    let width = span / (points - 1) as f64;
    let mut map = vec![0.0; points];
    let mut done = vec![false; points];
    done[0] = true;
    let mut t = 0usize;
    let mut ring = [0.0f64; 256];
    let (whole, part) = (lag.max(0.0).floor() as usize, lag.max(0.0).fract());
    for share in [0.05, 0.2, 0.5, 1.0] {
        let a = span * share * 1.02 * per_reach;
        let (mut sum, mut count) = (vec![0.0; points], vec![0usize; points]);
        let (settle, record) = ((0.08 * rate) as usize, (0.2 * rate) as usize);
        let mut reach = 0.0f64;
        for i in 0..settle + record {
            let w = 2.0 * core::f64::consts::PI * tone * t as f64 / rate;
            let (y, e) = step(a * crate::math::sin(w));
            ring[t % 256] = e;
            t += 1;
            if i >= settle {
                let at = |k: usize| ring[(t - 1 - k.min(255)) % 256];
                let u = at(whole) * (1.0 - part) + at(whole + 1) * part;
                reach = reach.max(u.abs());
                let j = (u.abs() / width + 0.5).floor() as usize;
                if j < points && !done[j] {
                    sum[j] += y * u.signum();
                    count[j] += 1;
                }
            }
        }
        for j in 0..points {
            if !done[j] && count[j] > 0 && (j as f64) * width <= reach * 0.995 {
                map[j] = sum[j] / count[j] as f64;
                done[j] = true;
            }
        }
    }
    // (a bin no sample fell in: its neighbours')
    for j in 1..points {
        if !done[j] {
            let r = (j + 1..points).find(|&i| done[i]);
            map[j] = match r {
                Some(r) => map[j - 1] + (map[r] - map[j - 1]) / (r - j + 1) as f64,
                None => map[j - 1],
            };
            done[j] = true;
        }
    }
    map
}

/// A stage's map at its tones' peaks, as a peak rectifier after it sees the stage: @p step runs the circuit a sample;
/// 997 Hz tones at rising amplitudes (the stage's unloaded input, @p response at the tone, reaching each point of
/// 0..@p span in turn), each settled and its output averaged where the input is within 2 % of its peak (the sign the
/// input's)
fn peak_map(span: f64, points: usize, response: (f64, f64), rate: f64, mut step: impl FnMut(f64) -> f64) -> Vec<f64> {
    let tone = 997.0;
    let gain = (response.0 * response.0 + response.1 * response.1).sqrt();
    let phase = crate::math::atan2(response.1, response.0);
    let mut map = vec![0.0; points];
    let mut t = 0usize;
    for (j, m) in map.iter_mut().enumerate().skip(1) {
        let reach = span * j as f64 / (points - 1) as f64;
        let a = reach / gain;
        let (settle, record) = ((0.05 * rate) as usize, (0.05 * rate) as usize);
        let (mut sum, mut count) = (0.0, 0usize);
        for i in 0..settle + record {
            let w = 2.0 * core::f64::consts::PI * tone * t as f64 / rate;
            t += 1;
            let y = step(a * crate::math::sin(w));
            let u = reach * crate::math::sin(w + phase);
            if i >= settle && u.abs() >= 0.98 * reach {
                sum += y * u.signum();
                count += 1;
            }
        }
        *m = sum / count.max(1) as f64;
    }
    map
}

/// The 670's reference circuits measured at @p frequencies (rounded to the 1 s records' bins), linearized at their
/// operating points, and their nonlinear stages by tones (the push-pull by control, the 12AX7s' by DC THRESHOLD)
pub fn reference(frequencies: &[f64]) -> Reference {
    let rate = 48000.0;
    let n = 48000usize;
    let frequencies: Vec<f64> = frequencies.iter().map(|f| f.round().max(1.0)).collect();
    let s = Fairchild670Settings { input_db: [0.0; 2], ..Default::default() };
    let magnitude = |c: (f64, f64)| (c.0 * c.0 + c.1 * c.1).sqrt();
    // The audio path at rest, linearized, at FINE times 48 kHz (its integration's warping out of the band: the fits
    // are the analog responses, whatever rate they play at)
    let fine = FINE * rate;
    let mut c = settled_channel(&s, fine / 2.0, ZERO_BIAS);
    c.audio.linearize();
    let mut out = [0.0; AUDIO_OUTPUTS];
    let m = FINE as usize * n;
    let (mut ho, mut hg, mut hk) = (Vec::with_capacity(m), Vec::with_capacity(m), Vec::with_capacity(m));
    for i in 0..m {
        c.audio.step(&[if i == 0 { 1.0 } else { 0.0 }, ZERO_BIAS], &mut out);
        ho.push(out[0]);
        hg.push(out[3]);
        hk.push(out[4]);
    }
    let cathodes: Vec<(f64, f64)> = frequencies.iter().map(|f| dft(&hk, *f, fine)).collect();
    // (the differential current: the cathodes' voltage over their network's impedance, 705 ohms each side with C101
    // across)
    let line_per_amp = {
        let (l, k) = (dft(&ho, 1000.0, fine), dft(&hk, 1000.0, fine));
        let (zr, zi) = cathode_impedance(1000.0);
        // i = k / z; line / i = line * z / k
        let (nr, ni) = (l.0 * zr - l.1 * zi, l.0 * zi + l.1 * zr);
        let d = k.0 * k.0 + k.1 * k.1;
        let (r, im) = ((nr * k.0 + ni * k.1) / d, (ni * k.0 - nr * k.1) / d);
        (r * r + im * im).sqrt() * r.signum()
    };
    let audio: Vec<(f64, f64)> = frequencies.iter().map(|f| dft(&ho, *f, fine)).collect();
    let grids: Vec<(f64, f64)> = frequencies.iter().map(|f| dft(&hg, *f, fine)).collect();
    let rest_gain = magnitude(dft(&ho, 1000.0, fine));
    // The push-pull by control: the line against the grids' swing to the cathodes (each sample's, delayed by T102's
    // phase at the tone)
    let to_line = dft(&ho, 997.0, fine);
    let to_e = {
        let (g, k) = (dft(&hg, 997.0, fine), dft(&hk, 997.0, fine));
        (g.0 - k.0, g.1 - k.1)
    };
    // (T102 inverts: the line's sign kept, the lag only its phase's rest)
    let wrap = |d: f64| (d + core::f64::consts::PI).rem_euclid(2.0 * core::f64::consts::PI) - core::f64::consts::PI;
    let (sign, lag) = {
        let d = wrap(crate::math::atan2(to_e.1, to_e.0) - crate::math::atan2(to_line.1, to_line.0));
        let (sign, d) =
            if d.abs() > core::f64::consts::FRAC_PI_2 { (-1.0, wrap(d - core::f64::consts::PI)) } else { (1.0, d) };
        (sign, d / (2.0 * core::f64::consts::PI * 997.0) * 2.0 * rate)
    };
    let per_reach = 1.0 / magnitude(to_e);
    let rows: Vec<(Vec<f64>, f64, Vec<f64>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..CONTROL_POINTS)
            .map(|k| {
                scope.spawn(move || {
                    let v = ZERO_BIAS - CONTROL_STEP * k as f64;
                    let lows = {
                        let mut c = settled_channel(&s, fine / 2.0, v);
                        c.audio.linearize();
                        let mut out = [0.0; AUDIO_OUTPUTS];
                        let (mut l, mut e) = (Vec::with_capacity(m), Vec::with_capacity(m));
                        for i in 0..m {
                            c.audio.step(&[if i == 0 { 1.0 } else { 0.0 }, v], &mut out);
                            l.push(out[0]);
                            e.push(out[3] - out[4]);
                        }
                        LOWS.iter()
                            .map(|f| magnitude(dft(&l, *f, fine)) / magnitude(dft(&e, *f, fine)).max(1e-30))
                            .collect::<Vec<f64>>()
                    };
                    let mut c = settled_channel(&s, rate, v);
                    let mut out = [0.0; AUDIO_OUTPUTS];
                    c.audio.step(&[0.0, v], &mut out);
                    let plate = (PLATE_SUPPLY - out[1]) / PLATE_FEED * 1e3;
                    let map = pair_map(PUSH_PULL_SPAN, PUSH_PULL_POINTS, per_reach, lag, 2.0 * rate, |x| {
                        c.audio.step(&[x, v], &mut out);
                        (sign * out[0], out[3] - out[4])
                    });
                    let map: Vec<f64> = map.iter().map(|y| sign * y).collect();
                    (map, plate, lows)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("a control")).collect()
    });
    let plates: Vec<f64> = rows.iter().map(|r| r.1).collect();
    let lows: Vec<Vec<f64>> = rows.iter().map(|r| r.2.clone()).collect();
    let push_pull: Vec<Vec<f64>> = rows.into_iter().map(|r| r.0).collect();
    // The sidechain's front, at the AC THRESHOLD's rotations; and the back, the 12AX7s in class A (DC THRESHOLD past
    // its travel: they conduct at rest), the plates' differential to the bridge's input
    // (at FINE times 48 kHz, as the audio path)
    let side = |s: &Fairchild670Settings, probe: usize| -> Vec<f64> {
        let mut c = settled_channel(s, fine, ZERO_BIAS);
        c.sidechain.linearize();
        let mut out = [0.0; SIDECHAIN_OUTPUTS];
        (0..m)
            .map(|i| {
                c.sidechain.step(&[if i == 0 { 1.0 } else { 0.0 }], &mut out);
                out[probe]
            })
            .collect()
    };
    let h = side(&s, 4);
    let front: Vec<(f64, f64)> = frequencies.iter().map(|f| dft(&h, *f, fine)).collect();
    let full = magnitude(dft(&h, 1000.0, fine));
    let ac: Vec<f64> = (0..AC_POINTS)
        .map(|k| {
            let r = k as f64 / (AC_POINTS - 1) as f64;
            magnitude(dft(&side(&Fairchild670Settings { ac_threshold: [r; 2], ..s }, 4), 1000.0, fine)) / full
        })
        .collect();
    let class_a = Fairchild670Settings { dc_threshold: [1.0 / DC_SPAN; 2], ..s };
    let (p, d) = (side(&class_a, 5), side(&class_a, 1));
    let back: Vec<(f64, f64)> = frequencies
        .iter()
        .map(|f| {
            let (a, b) = (dft(&p, *f, fine), dft(&d, *f, fine));
            let m = a.0 * a.0 + a.1 * a.1;
            ((b.0 * a.0 + b.1 * a.1) / m, (b.1 * a.0 - b.0 * a.1) / m)
        })
        .collect();
    // The 12AX7s' transfer by AC THRESHOLD (its wiper is the grids' source) and DC THRESHOLD
    let transfer: Vec<Vec<Vec<f64>>> = (0..AC_ROWS)
        .map(|r| {
            let rotation = r as f64 / (AC_ROWS - 1) as f64;
            let at = Fairchild670Settings { ac_threshold: [rotation; 2], ..s };
            let response = dft(&side(&at, 4), 997.0, fine);
            if magnitude(response) < 1e-6 {
                return vec![vec![0.0; TRANSFER_POINTS]; DC_POINTS];
            }
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..DC_POINTS)
                    .map(|k| {
                        scope.spawn(move || {
                            let s = Fairchild670Settings { dc_threshold: [k as f64 / (DC_POINTS - 1) as f64; 2], ..at };
                            let mut c = settled_channel(&s, rate, ZERO_BIAS);
                            let mut out = [0.0; SIDECHAIN_OUTPUTS];
                            peak_map(TRANSFER_SPAN, TRANSFER_POINTS, response, rate, |x| {
                                c.sidechain.step(&[x], &mut out);
                                out[5]
                            })
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().expect("a transfer")).collect()
            })
        })
        .collect();
    Reference { grids, audio, cathodes, line_per_amp, push_pull, plates, lows, front, ac, back, transfer, rest_gain }
}

/// The unit's own noise: the manual's 70 dB below +4 dBm (-66 dBu), over the audio band (20 kHz taken)
pub const NOISE_DBU: f64 = -66.0;
const NOISE_BAND: f64 = 20000.0;

/// The sidechain's band (Hz): a fourth order Butterworth lowpass at its input, so that what it hears is the same at
/// every rate (T103 already falls there; above it the fits know nothing)
pub const SIDE_BAND: f64 = 20000.0;
/// The band's two sections' Qs
pub const SIDE_BAND_Q: [f64; 2] = [0.541_196_1, 1.306_563];

/// The band's lowpass at @p rate
pub fn side_band(rate: f64) -> [crate::filters::Biquad; 2] {
    SIDE_BAND_Q.map(|q| crate::filters::Biquad::low_pass(SIDE_BAND, q, rate))
}

/// T101's turns, primary to the whole secondary (5.18 to each half)
pub const T101_TURNS: f64 = 10.36;

/// The INPUT attenuator (its bridged T at @p db) from the 50 ohm source into T101: its termination, its primary's
/// resistance and leakage, its magnetizing inductance and core loss, its secondary's resistance and leakages (each
/// half's lossy) referred to the primary, and the capacitance across the 6386s' grids (the netlist's 100 pF and the
/// tubes', fitted: [`fit::GRIDS_FARADS`]): the netlist's, as a passive network's equations. Its output, times
/// [`T101_TURNS`], is the grids' differential
pub fn input_network(db: f64) -> super::network::Network {
    input_network_with(db, fit::GRIDS_FARADS)
}

/// [`input_network`] with @p farads across the grids
pub fn input_network_with(db: f64, farads: f64) -> super::network::Network {
    use super::network::{Network, Part};
    let (bridge, shunt) = input_arms(db);
    let n2 = T101_TURNS * T101_TURNS;
    let mut n = Network::new(9, 1, 8);
    n.add(1, 2, Part::R(50.0));
    n.add(2, 3, Part::R(620.0));
    n.add(3, 4, Part::R(620.0));
    n.add(2, 4, Part::R(bridge));
    n.add(3, 0, Part::R(shunt));
    n.add(4, 0, Part::R(600.0));
    n.add(4, 5, Part::R(10.0));
    n.add(5, 6, Part::L(1e-3));
    n.add(6, 0, Part::L(35.7));
    n.add(6, 0, Part::R(10e3));
    // the secondary, referred: its resistance, its two leakages each with its loss (in series: twice one), the grids
    n.add(6, 7, Part::R(50.0 / n2));
    n.add(7, 8, Part::L(1e-3 / n2));
    n.add(7, 8, Part::R(2e3 / n2));
    n.add(8, 0, Part::C(farads * n2));
    n
}

/// T102 on its line's side (the netlist's): the magnetizing inductance, and the loads with its core's loss (the line's
/// 600 ohms, the sidechain's 979, the core's 10 k)
pub const T102_HENRIES: f64 = 0.44;
pub const T102_LOAD: f64 = 1.0 / 600.0 + 1.0 / 979.0 + 1.0 / 10e3;

/// The frequencies (Hz) at which T102's lows are measured by control
pub const LOWS: [f64; 8] = [15.0, 20.0, 30.0, 45.0, 70.0, 100.0, 150.0, 1000.0];

/// The 12BH7s' grids' coupling (C103, C104), their leaks (R122, R123) and a grid's resistance when it conducts
const C103: f64 = 50e-9;
const R_GRID_LEAK: f64 = 1e6;
const R_GRID: f64 = 1e3;

/// The 6386s' cathodes: each on R103/R104 (705 ohms, with half the BALANCE pot) to the balance voltage, C101 between
/// them
const R_CATHODE: f64 = 705.0;
const C101: f64 = 8e-6;

/// The cathodes' differential voltage per ampere of the halves' differential current at @p f (Hz): R_CATHODE with
/// twice C101 across, complex
fn cathode_impedance(f: f64) -> (f64, f64) {
    let (g, b) = (1.0 / R_CATHODE, 2.0 * core::f64::consts::PI * f * 2.0 * C101);
    let d = g * g + b * b;
    (g / d, -b / d)
}

/// The time constants' parts (S102's): C109 and CT always, CT2, CT4; R137 always, R141, R138; RU with CU, RV with CV
const C109_CT: f64 = 2.1e-6;
const CT2: f64 = 2e-6;
const CT4: f64 = 4e-6;
const R137: f64 = 220e3;
const R141: f64 = 68e3;
const R138: f64 = 470e3;
const RU: f64 = 100e3;
const CU: f64 = 8e-6;
const RV: f64 = 100e3;
const CV: f64 = 20e-6;
/// The bridge's germanium diodes (the netlist's DGE), two in series on each half wave
const DIODE_IS: f64 = 1e-6;
const DIODE_N: f64 = 1.5;
const THERMAL: f64 = 0.025_85;

/// The current (A) through two diodes in series and @p ohms with @p volts across: Newton on the current
#[inline]
fn bridge_current(volts: f64, ohms: f64) -> f64 {
    if volts <= 0.0 {
        return 0.0;
    }
    let nv = 2.0 * DIODE_N * THERMAL;
    // (from the resistance's current, less the diodes' drop at it)
    let mut i = (volts / ohms).max(1e-12);
    for _ in 0..30 {
        let f = ohms * i + nv * crate::math::log(1.0 + i / DIODE_IS) - volts;
        let d = ohms + nv / (DIODE_IS + i);
        let next = (i - f / d).max(i * 0.1);
        if (next - i).abs() <= 1e-12 + 1e-9 * i {
            return next;
        }
        i = next;
    }
    i
}

/// The bridge's current as a table of the voltage across it (the diodes' equation through the bridge's resistance is
/// explicit the other way round: the slope is, so a cubic Hermite interpolation serves, error under 5e-9 of the current or of a microampere): uniform
/// nodes a thirty-second of the diodes' thermal voltage apart where the current rises exponentially, then a geometric
/// grid (64 to the octave, found from the float's bits) out to [`BridgeTable::TOP`] volts, past which the current is
/// solved the long way. One per time constant (the resistance is the capacitors' companion model's)
#[derive(Debug)]
struct BridgeTable {
    ohms: f64,
    /// (i, di/dv) at the uniform nodes, 0 to [`BridgeTable::KNEE`] volts, and at the geometric ones from there
    uniform: Vec<[f64; 2]>,
    geometric: Vec<[f64; 2]>,
}

impl BridgeTable {
    /// The uniform grid's end and the geometric one's start (a power of two)
    const KNEE: f64 = 2.0;
    const UNIFORM: usize = 826;
    const SUB: u32 = 6;
    const OCTAVES: usize = 6;
    const TOP: f64 = Self::KNEE * (1 << Self::OCTAVES) as f64;

    fn node(ohms: f64, v: f64) -> [f64; 2] {
        let nv = 2.0 * DIODE_N * THERMAL;
        let mut i = bridge_current(v, ohms);
        if i > 0.0 {
            // (polished: the solver stops at 1e-12 A, a node must not)
            for _ in 0..3 {
                i -= (ohms * i + nv * crate::math::log(1.0 + i / DIODE_IS) - v) / (ohms + nv / (DIODE_IS + i));
            }
        }
        [i, 1.0 / (ohms + 2.0 * DIODE_N * THERMAL / (DIODE_IS + i))]
    }

    fn new(ohms: f64) -> Self {
        let h = Self::KNEE / Self::UNIFORM as f64;
        let uniform = (0..=Self::UNIFORM).map(|k| Self::node(ohms, h * k as f64)).collect();
        let first = (1023 + 1) << Self::SUB;
        let geometric = (0..=(Self::OCTAVES << Self::SUB))
            .map(|k| Self::node(ohms, f64::from_bits(((first + k) as u64) << (52 - Self::SUB))))
            .collect();
        Self { ohms, uniform, geometric }
    }

    /// The current (A) with @p v volts across the diodes and the resistance
    #[inline]
    fn current(&self, v: f64) -> f64 {
        if v <= 0.0 {
            return 0.0;
        }
        let (nodes, k, h, t) = if v < Self::KNEE {
            let x = v * (Self::UNIFORM as f64 / Self::KNEE);
            let k = x as usize;
            (&self.uniform, k, Self::KNEE / Self::UNIFORM as f64, x - k as f64)
        } else if v < Self::TOP {
            let bits = v.to_bits();
            let k = (bits >> (52 - Self::SUB)) as usize - ((1023 + 1) << Self::SUB);
            let node = f64::from_bits(bits & !((1u64 << (52 - Self::SUB)) - 1));
            let octave = f64::from_bits(bits & (0x7ffu64 << 52));
            // (the octave's power of two, exactly, and its inverse)
            let inverse = f64::from_bits((2046u64 << 52).wrapping_sub(bits & (0x7ffu64 << 52)) & (0x7ffu64 << 52));
            (
                &self.geometric,
                k,
                octave * (1.0 / (1u32 << Self::SUB) as f64),
                (v - node) * inverse * (1u32 << Self::SUB) as f64,
            )
        } else {
            return bridge_current(v, self.ohms);
        };
        let (a, b) = (nodes[k], nodes[k + 1]);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * a[0]
            + (t3 - 2.0 * t2 + t) * h * a[1]
            + (-2.0 * t3 + 3.0 * t2) * b[0]
            + (t3 - t2) * h * b[1]
    }
}

/// The time constants' companion model at @p rate for a switch position: (the capacitors' and RU-CU's and RV-CV's
/// steps, the conductances of the two branches, the capacitance's, the whole), the last being what the bridge's output
/// sees in series with its source resistance
#[derive(Clone, Copy, Debug)]
struct Companion {
    au: f64,
    av: f64,
    gu: f64,
    gv: f64,
    cap: f64,
    a: f64,
}

impl Companion {
    fn new(rate: f64, capacitance: f64, conductance: f64, [bu, bv]: [bool; 2]) -> Self {
        let dt = 1.0 / rate;
        let (au, av) = (dt / (RU * CU), dt / (RV * CV));
        let (gu, gv) = (if bu { 1.0 / (RU * (1.0 + au)) } else { 0.0 }, if bv { 1.0 / (RV * (1.0 + av)) } else { 0.0 });
        let cap = capacitance / dt;
        Self { au, av, gu, gv, cap, a: cap + conductance + gu + gv }
    }

    /// For a time constant position (1 to 6)
    fn at(rate: f64, position: u8) -> Self {
        let (capacitance, conductance, branches) = time_parts(position);
        Self::new(rate, capacitance, conductance, branches)
    }
}

/// A time constant position's capacitance and conductance across the bridge, and its RU-CU and RV-CV branches
fn time_parts(position: u8) -> (f64, f64, [bool; 2]) {
    let [ct2, ct4, r68, r470, u, v] = time_switches(position);
    (
        C109_CT + if ct2 { CT2 } else { 0.0 } + if ct4 { CT4 } else { 0.0 },
        1.0 / R137 + if r68 { 1.0 / R141 } else { 0.0 } + if r470 { 1.0 / R138 } else { 0.0 },
        [u, v],
    )
}

/// The bridge's tables for the six time constants at @p rate and the bridge's source resistance @p source
fn bridge_tables(rate: f64, source: f64) -> Vec<BridgeTable> {
    (1..=6).map(|p| BridgeTable::new(source + 1.0 / Companion::at(rate, p).a)).collect()
}

/// A biquad's state
#[derive(Clone, Copy, Debug, Default)]
struct State([f64; 2]);

impl State {
    #[inline]
    fn run(&mut self, b: &crate::filters::Biquad, x: f64) -> f64 {
        let y = b.b0 * x + self.0[0];
        self.0[0] = b.b1 * x - b.a1 * y + self.0[1];
        self.0[1] = b.b2 * x - b.a2 * y;
        y
    }
}

/// Runs a chain of sections
#[inline]
fn chain(b: &[crate::filters::Biquad], s: &mut [State], mut x: f64) -> f64 {
    for (b, s) in b.iter().zip(s.iter_mut()) {
        x = s.run(b, x);
    }
    x
}

/// A table's value at a fractional index (linear between its points, held past its ends)
#[inline]
fn lerp(t: &[f64], x: f64) -> f64 {
    let x = x.clamp(0.0, (t.len() - 1) as f64);
    let i = (x as usize).min(t.len() - 2);
    let f = x - i as f64;
    t[i] + f * (t[i + 1] - t[i])
}

/// A soft clip: x / (1 + |x / v|^n)^(1/n) (what [`DriveClip`] tabulates: the test's reference)
#[cfg(test)]
fn clip(x: f64, v: f64, n: f64) -> f64 {
    x * crate::math::exp(-crate::math::log(1.0 + crate::math::pow((x / v).abs(), n)) / n)
}

/// [`clip`] of order 4: x / (1 + (x / v)^4)^(1/4), by multiplications and square roots
#[inline]
fn clip4(x: f64, v: f64) -> f64 {
    let r = x / v;
    let r2 = r * r;
    x / (1.0 + r2 * r2).sqrt().sqrt()
}

/// The drive's soft clip as a table: v x / (1 + |x / v|^n)^(1/n) is v phi(x / v), phi(s) = s (1 + s^n)^(-1/n), odd,
/// with its slope (1 + s^n)^(-1/n - 1) explicit: a cubic Hermite interpolation on a grid that is geometric (64 nodes
/// to the octave, found from the float's own bits: no search, no logarithm, no power), 2^-16 to 2^16 (below, phi is s
/// to 1e-12; above, 1 to 1e-12). The relative error is under 2e-9
#[derive(Debug)]
struct DriveClip {
    /// (phi, phi') at the nodes
    nodes: Vec<[f64; 2]>,
}

impl DriveClip {
    const SUB: u32 = 6;
    const OCTAVES: i32 = 16;

    fn new(order: f64) -> Self {
        let per = 1usize << Self::SUB;
        let count = 2 * Self::OCTAVES as usize * per + 1;
        let first = ((1023 - Self::OCTAVES) as u64) << Self::SUB;
        let nodes = (0..count)
            .map(|k| {
                let s = f64::from_bits((first + k as u64) << (52 - Self::SUB));
                let t = crate::math::pow(s, order);
                [s * crate::math::pow(1.0 + t, -1.0 / order), crate::math::pow(1.0 + t, -1.0 / order - 1.0)]
            })
            .collect();
        Self { nodes }
    }

    /// v phi(x / v)
    #[inline]
    fn clip(&self, x: f64, v: f64) -> f64 {
        let s = (x / v).abs();
        let low = f64::from_bits(((1023 - Self::OCTAVES) as u64) << 52);
        let high = f64::from_bits(((1023 + Self::OCTAVES) as u64) << 52);
        if s < low || s.is_nan() {
            return x;
        }
        if s >= high {
            return v.copysign(x);
        }
        let bits = s.to_bits();
        let k = (bits >> (52 - Self::SUB)) as usize - (((1023 - Self::OCTAVES) as usize) << Self::SUB);
        let node = f64::from_bits(bits & !((1u64 << (52 - Self::SUB)) - 1));
        let octave = f64::from_bits(bits & (0x7ffu64 << 52));
        // (the octave's power of two, exactly, and its inverse)
        let inverse = f64::from_bits(((2046 << 52) - (bits & (0x7ffu64 << 52))) & (0x7ffu64 << 52));
        let h = octave * (1.0 / (1u32 << Self::SUB) as f64);
        let t = (s - node) * inverse * (1u32 << Self::SUB) as f64;
        let (a, b) = (self.nodes[k], self.nodes[k + 1]);
        let (t2, t3) = (t * t, t * t * t);
        let phi = (2.0 * t3 - 3.0 * t2 + 1.0) * a[0]
            + (t3 - 2.0 * t2 + t) * h * a[1]
            + (-2.0 * t3 + 3.0 * t2) * b[0]
            + (t3 - t2) * h * b[1];
        v.copysign(x) * phi
    }
}

/// An odd map's value (its table from 0 to its span) between two of its rows, @p row fractional
#[inline]
fn odd(rows: &[&[f64]], row: f64, span: f64, u: f64) -> f64 {
    let r = row.clamp(0.0, (rows.len() - 1) as f64);
    let i = (r as usize).min(rows.len() - 2);
    let f = r - i as f64;
    let x = u.abs() / span * (rows[i].len() - 1) as f64;
    let v = lerp(rows[i], x) * (1.0 - f) + lerp(rows[i + 1], x) * f;
    if u < 0.0 { -v } else { v }
}

/// One channel's equations' state
#[derive(Clone, Debug)]
struct Lane {
    input: super::network::NetworkFilter,
    line: [State; 3],
    band: [State; 2],
    front: [State; 3],
    back: [State; 3],
    /// The 6386s' cathodes' differential voltage (C101's)
    cathodes: f64,
    /// T102's magnetizing current (A, on the line's side)
    magnetizing: f64,
    /// C103's and C104's voltages (the 12BH7s' grids' coupling)
    coupling: [f64; 2],
    /// The time constants: the capacitors' voltage across the bridge's output (V, the control's excursion), RU-CU's
    /// and RV-CV's capacitors'
    held: f64,
    u: f64,
    v: f64,
    /// The meter's envelopes of the input and the output (peak, falling)
    envelope: [f64; 2],
}

impl Lane {
    fn new(rate: f64) -> Self {
        Self {
            input: super::network::NetworkFilter::new(rate),
            line: [State::default(); 3],
            band: [State::default(); 2],
            front: [State::default(); 3],
            back: [State::default(); 3],
            cathodes: 0.0,
            magnetizing: 0.0,
            coupling: [0.0; 2],
            held: 0.0,
            u: 0.0,
            v: 0.0,
            envelope: [0.0; 2],
        }
    }
}

/// A Fairchild 670 (one channel, or both) by its equations: what plays
#[derive(Debug)]
pub struct Fairchild670 {
    rate: f64,
    lanes: [Lane; 2],
    channels: usize,
    line: [crate::filters::Biquad; 3],
    band: [crate::filters::Biquad; 2],
    front: [crate::filters::Biquad; 3],
    back: [crate::filters::Biquad; 3],
    /// Each channel's settings' derived: AC THRESHOLD's gain, DC THRESHOLD's row in the transfer, the time constants
    /// (the capacitance and conductance across the bridge, RU-CU and RV-CV switched in)
    ac: [f64; 2],
    ac_row: [f64; 2],
    dc: [f64; 2],
    /// DC THRESHOLD's calibrated gain on the sidechain (between the fit's points)
    dc_gain: [f64; 2],
    capacitance: [f64; 2],
    conductance: [f64; 2],
    branches: [[bool; 2]; 2],
    /// Each unit's parts: its gain, its sidechain's gain, its control's offset (V)
    parts: [(f64, f64, f64); 2],
    /// The calibration (the fit's): the sidechain's gain, the bridge's source resistance, the drive's swing and order
    /// (the 6973s' and T104's, loaded by the bridge), the 12BH7s' grids' conduction (V: their cathodes'), the current
    /// the 6973s can give the bridge (A, on its side)
    calibration: [f64; 6],
    /// The drive's clip, tabulated at the calibration's order
    drive: DriveClip,
    /// The bridge's current by the time constant position (1 to 6), and each channel's position
    bridge: Vec<BridgeTable>,
    position: [u8; 2],
    /// (for the fit generator: DC THRESHOLD's gain held)
    dc_override: Option<f64>,
    /// Each channel's own noise, and its sigma (volts, at the equations' rate)
    noise: [super::noise::Noise; 2],
    noise_sigma: f64,
    /// The meter's envelopes' fall per sample
    fall: f64,
    up: [Upsampler<2>; 2],
    down: [Downsampler<2>; 2],
    /// The low-latency mode's pair, one stage (2x)
    up_low: [Upsampler<1>; 2],
    down_low: [Downsampler<1>; 2],
    /// 4 normally, 2 in the low-latency mode
    os: usize,
    settings: Fairchild670Settings,
}

impl Fairchild670 {
    /// @p channels channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates: never on the audio
    /// thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        Self::with_low_latency(sample_rate, unit, channels, false)
    }

    /// The low-latency mode runs the line and the sidechain at 2x instead of 4x: one half-band stage in place of two (a
    /// shorter delay through the unit), half the solves of the line, the sidechain and the bridge; the sidechain's
    /// diodes' and the drive's nonlinearities alias more
    pub fn with_low_latency(sample_rate: f64, unit: Option<u64>, channels: usize, low_latency: bool) -> Self {
        let channels = channels.clamp(1, 2);
        let os = if low_latency { EQUATIONS_OVERSAMPLING_LOW } else { EQUATIONS_OVERSAMPLING };
        let draw = |seed: u64, k: u64| {
            let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let seed =
            |i: usize| unit.map(|s| if i == 0 { s } else { s ^ SECOND_CHANNEL.wrapping_mul(0x9e37_79b9_7f4a_7c15) });
        // (a unit's gain 2 % off, its sidechain's 3 %, its 6386s' cutoff half a volt)
        let parts = |i: usize| match seed(i) {
            Some(s) => (1.0 + 0.02 * draw(s, 1), 1.0 + 0.03 * draw(s, 2), 0.5 * draw(s, 3)),
            None => (1.0, 1.0, 0.0),
        };
        let rate = sample_rate * os as f64;
        let rate32 = sample_rate as f32;
        let b3 = |s: &[super::sections::Section]| [s[0].biquad(rate), s[1].biquad(rate), s[2].biquad(rate)];
        let mut f = Self {
            rate,
            lanes: [Lane::new(rate), Lane::new(rate)],
            channels,
            line: b3(&fit::LINE),
            band: side_band(rate),
            front: b3(&fit::FRONT),
            back: b3(&fit::BACK),
            ac: [1.0; 2],
            ac_row: [0.0; 2],
            dc: [0.0; 2],
            dc_gain: [1.0; 2],
            capacitance: [C109_CT; 2],
            conductance: [1.0 / R137; 2],
            branches: [[false; 2]; 2],
            parts: [parts(0), parts(channels - 1)],
            calibration: [
                fit::SIDECHAIN_GAIN,
                fit::BRIDGE_OHMS,
                fit::DRIVE_SWING,
                fit::DRIVE_ORDER,
                fit::GRID_VOLTS,
                fit::BRIDGE_AMPS,
            ],
            dc_override: None,
            drive: DriveClip::new(fit::DRIVE_ORDER),
            bridge: bridge_tables(rate, fit::BRIDGE_OHMS),
            position: [3; 2],
            noise: [
                super::noise::Noise::new(unit.unwrap_or(0x670) ^ super::noise::SALT),
                super::noise::Noise::new(unit.unwrap_or(0x670) ^ super::noise::SALT ^ SECOND_CHANNEL),
            ],
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, rate),
            fall: crate::math::exp(-1.0 / (METER_FALL * sample_rate)),
            up: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down: [Downsampler::new(rate32), Downsampler::new(rate32)],
            up_low: [Upsampler::new(rate32), Upsampler::new(rate32)],
            down_low: [Downsampler::new(rate32), Downsampler::new(rate32)],
            os,
            settings: Fairchild670Settings { input_db: [-1.0; 2], ..Default::default() },
        };
        f.set(&Fairchild670Settings::default());
        f
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The delay (samples) of the half-band filters of the oversampling
    pub fn latency(&self) -> u32 {
        crate::oversampling::round_trip_latency(if self.os == EQUATIONS_OVERSAMPLING_LOW { 1 } else { 2 })
    }

    /// (for the fit generator: DC THRESHOLD's gain, held at @p gain)
    #[doc(hidden)]
    pub fn calibrate_dc(&mut self, gain: f64) {
        self.dc_override = Some(gain);
        let s = self.settings;
        self.settings.input_db = [-1.0; 2];
        self.set(&s);
    }

    /// (for the fit generator: the calibration other than the fit's)
    #[doc(hidden)]
    pub fn calibrate(&mut self, calibration: [f64; 6]) {
        self.calibration = calibration;
        self.drive = DriveClip::new(calibration[3]);
        self.bridge = bridge_tables(self.rate, calibration[1]);
    }

    /// The controls; pots and switches move at once (call at block rate with smoothed values)
    pub fn set(&mut self, s: &Fairchild670Settings) {
        if *s == self.settings {
            return;
        }
        for c in 0..2 {
            if s.input_db[c] != self.settings.input_db[c] {
                self.lanes[c].input.set(&input_network(s.input_db[c]));
            }
            self.ac[c] = lerp(&fit::AC, s.ac_threshold[c].clamp(0.0, 1.0) * (AC_POINTS - 1) as f64);
            self.ac_row[c] = s.ac_threshold[c].clamp(0.0, 1.0) * (AC_ROWS - 1) as f64;
            self.dc[c] = s.dc_threshold[c].clamp(0.0, 1.0) * (DC_POINTS - 1) as f64;
            self.dc_gain[c] = match self.dc_override {
                Some(g) => g,
                None => lerp(&fit::DC_GAIN, s.dc_threshold[c].clamp(0.0, 1.0) * (fit::DC_GAIN.len() - 1) as f64),
            };
            let (capacitance, conductance, branches) = time_parts(s.time_constant[c]);
            self.capacitance[c] = capacitance;
            self.conductance[c] = conductance;
            self.branches[c] = branches;
            self.position[c] = s.time_constant[c].clamp(1, 6);
        }
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        for lane in &mut self.lanes {
            let input = lane.input.clone();
            *lane = Lane { input, ..Lane::new(self.rate) };
            lane.input.reset();
        }
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.up_low.iter_mut().for_each(Upsampler::reset);
        self.down_low.iter_mut().for_each(Downsampler::reset);
    }

    /// Channel @p c's control line (V)
    pub fn control(&self, c: usize) -> f64 {
        let c = c.min(self.channels - 1);
        ZERO_BIAS - self.lanes[c].held + self.parts[c].2
    }

    /// The gain reduction channel @p c's meter reads (dB, positive): the output's envelope against the input's at the
    /// stage's gain at rest (the meter is the 6386s' plate current, which the control sets: zeroed at rest, its scale
    /// the gain reduction)
    pub fn reduction(&self, c: usize) -> f64 {
        let c = c.min(self.channels - 1);
        meter(fit::REST_GAIN, self.settings.input_db[c], self.lanes[c].envelope)
    }

    /// The two halves' plate currents (mA) of channel @p c at its control: the METERING switch's BAL positions (the
    /// BALANCE adjustment makes them equal)
    pub fn plate_currents(&self, c: usize) -> [f64; 2] {
        let i = lerp(&fit::PLATES, (ZERO_BIAS - self.control(c)) / CONTROL_STEP);
        [i; 2]
    }

    /// One sample of each channel, in place (`frame`: one per channel)
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.min(frame.len());
        let frame = &mut frame[..n];
        let matrix = n == 2 && self.settings.mode == Mode::LatVert;
        matrix_in(frame, matrix);
        let volts = f64::from(VOLTS_PER_UNIT);
        for c in 0..n {
            let input = f64::from(frame[c]);
            let mut buffer = [0.0f32; 8];
            if self.os == EQUATIONS_OVERSAMPLING_LOW {
                self.up_low[c].process(&mut buffer, frame[c]);
            } else {
                self.up[c].process(&mut buffer, frame[c]);
            }
            let (gain, side, offset) = self.parts[c];
            let lane = &mut self.lanes[c];
            let dt = 1.0 / self.rate;
            let [bu, bv] = self.branches[c];
            let Companion { au, av, gu, gv, cap, a } =
                Companion::new(self.rate, self.capacitance[c], self.conductance[c], self.branches[c]);
            let bridge = &self.bridge[usize::from(self.position[c]) - 1];
            let k_c = dt / (2.0 * C101);
            let k_g = dt / C103;
            let side_gain = self.ac[c] * side * self.calibration[0] * self.dc_gain[c];
            for sample in buffer.iter_mut().take(self.os) {
                // The 6386s at the control (the sidechain's last), the line
                let row = (lane.held - offset) / CONTROL_STEP;
                let g = lane.input.process(f64::from(*sample) * volts) * T101_TURNS;
                let p = push_pull(row, g - lane.cathodes);
                // the halves' differential current through the cathodes' network (C101 implicitly with its resistors)
                let i = p / fit::LINE_PER_AMP;
                lane.cathodes = (lane.cathodes + k_c * i) / (1.0 + k_c / R_CATHODE);
                // T102's magnetizing inductance across the line, its loads and the halves' plates' conductance (each at
                // its own grid's voltage: the conducting half holds the lows up), the line then through T102's highs
                let half = 0.5 * (g - lane.cathodes) / CONTROL_STEP;
                let plates = 0.5 * (lerp(&fit::CONDUCTANCE, row - half) + lerp(&fit::CONDUCTANCE, row + half));
                let v = p - lane.magnetizing / (T102_LOAD + plates);
                lane.magnetizing += dt * v / T102_HENRIES;
                let y = chain(&self.line, &mut lane.line, v) * gain;
                // (the noise at the output, after what the sidechain reads)
                *sample = ((y + self.noise[c].sample() * self.noise_sigma) / volts) as f32;
                // The sidechain from the line: its band, the front, AC THRESHOLD, the 12AX7s' pair at AC and DC THRESHOLD,
                // the 12BH7s and 6973s into T104 (their swing), the bridge into the time constants (its diodes' current
                // from the last voltage, the capacitors implicitly)
                let u = chain(&self.front, &mut lane.front, chain(&self.band, &mut lane.band, y)) * side_gain;
                let p = transfer(self.ac_row[c], self.dc[c], u);
                // each half's plate through C103/C104 into its 12BH7's grid, which conducts over its cathode's voltage
                // (the coupling charges: the level's memory)
                let mut grids = [0.0; 2];
                for (k, half) in [0.5 * p, -0.5 * p].into_iter().enumerate() {
                    let q = lane.coupling[k];
                    let open = q / (1.0 + k_g / R_GRID_LEAK);
                    let q = if half - open > self.calibration[4] {
                        (q + k_g * (half - self.calibration[4]) / R_GRID) / (1.0 + k_g / R_GRID + k_g / R_GRID_LEAK)
                    } else {
                        open
                    };
                    lane.coupling[k] = q;
                    grids[k] = half - q;
                }
                let p = grids[0] - grids[1];
                let d = self.drive.clip(chain(&self.back, &mut lane.back, p), self.calibration[2]);
                // (implicit: with the capacitors' companions, A·held = B + i; the diodes' current at the new voltage is
                // the diodes' equation through R + 1/A from |d| - B/A)
                let b = cap * lane.held + gu * lane.u + gv * lane.v;
                // (the 6973s give so much: a narrow peak asks more of them than they have)
                let i = clip4(bridge.current(d.abs() - b / a), self.calibration[5]);
                let held = (b + i) / a;
                lane.held = held;
                lane.u = if bu { (lane.u + au * held) / (1.0 + au) } else { lane.u };
                lane.v = if bv { (lane.v + av * held) / (1.0 + av) } else { lane.v };
            }
            frame[c] = if self.os == EQUATIONS_OVERSAMPLING_LOW {
                self.down_low[c].process(&mut buffer)
            } else {
                self.down[c].process(&mut buffer)
            };
            for (e, v) in lane.envelope.iter_mut().zip([input.abs(), f64::from(frame[c]).abs()]) {
                *e = if v > *e { v } else { *e * self.fall };
            }
        }
        matrix_out(frame, matrix);
    }
}

/// The push-pull's map (the line's volts) at control row @p row for the grids' differential @p g
#[inline]
fn push_pull(row: f64, g: f64) -> f64 {
    let r = row.clamp(0.0, (CONTROL_POINTS - 1) as f64);
    let i = (r as usize).min(CONTROL_POINTS - 2);
    odd(&[&fit::PUSH_PULL[i][..], &fit::PUSH_PULL[i + 1][..]], r - i as f64, PUSH_PULL_SPAN, g)
}

/// The 12AX7s' transfer (their plates' differential) at AC THRESHOLD's row @p ac and DC THRESHOLD's @p dc for the
/// grids' unloaded differential @p u
#[inline]
fn transfer(ac: f64, dc: f64, u: f64) -> f64 {
    let a = ac.clamp(0.0, (AC_ROWS - 1) as f64);
    let i = (a as usize).min(AC_ROWS - 2);
    let r = dc.clamp(0.0, (DC_POINTS - 1) as f64);
    let j = (r as usize).min(DC_POINTS - 2);
    let at = |i: usize| odd(&[&fit::TRANSFER[i][j][..], &fit::TRANSFER[i][j + 1][..]], r - j as f64, TRANSFER_SPAN, u);
    let f = a - i as f64;
    at(i) * (1.0 - f) + at(i + 1) * f
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drive's clip table against the formula, over every decade of its argument and both signs
    #[test]
    fn drive_clip_table_matches_the_formula() {
        let order = fit::DRIVE_ORDER;
        let table = DriveClip::new(order);
        let v = fit::DRIVE_SWING;
        let mut worst = 0.0f64;
        let mut x = 1e-9;
        while x < 1e9 {
            for sign in [1.0, -1.0] {
                let exact = clip(sign * x, v, order);
                let got = table.clip(sign * x, v);
                worst = worst.max(((got - exact) / exact).abs());
            }
            x *= 1.003_7;
        }
        assert!(worst < 2e-9, "worst relative error {worst:e}");
        assert!(table.clip(f64::NAN, v).is_nan());
        assert_eq!(table.clip(0.0, v), 0.0);
    }

    /// The bridge's current table against the diodes' equation solved, for every time constant, across the volts the
    /// bridge sees
    #[test]
    fn bridge_table_matches_the_equation() {
        for rate in [44_100.0 * 4.0, 192_000.0 * 4.0] {
            for table in bridge_tables(rate, fit::BRIDGE_OHMS) {
                let mut worst = 0.0f64;
                let mut at = 0.0;
                let mut v = 1e-7;
                while v < BridgeTable::TOP * 1.2 {
                    // (the diodes' equation solved to the last bit, by Newton in the current's logarithm's neighbourhood)
                    let nv = 2.0 * DIODE_N * THERMAL;
                    let mut exact = bridge_current(v, table.ohms);
                    for _ in 0..8 {
                        let f = table.ohms * exact + nv * crate::math::log(1.0 + exact / DIODE_IS) - v;
                        exact -= f / (table.ohms + nv / (DIODE_IS + exact));
                    }
                    // (relative to the current, or to a microampere where it is smaller: below the solver's own 1e-12 A)
                    let e = (table.current(v) - exact).abs() / (exact + 1e-6);
                    if e > worst {
                        worst = e;
                        at = v;
                    }
                    v *= 1.000_9;
                }
                assert!(worst < 5e-9, "worst error {worst:e} at {at} V, {rate} Hz, {} ohms", table.ohms);
                assert_eq!(table.current(-1.0), 0.0);
            }
        }
    }
}
