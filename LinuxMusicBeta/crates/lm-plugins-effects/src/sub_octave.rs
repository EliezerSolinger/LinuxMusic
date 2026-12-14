//! Sub-Octave Divider: the audio divider of the LADSPA sets (swh `divider_1186`, "Audio Divider (Suboctave
//! Generator)"), ported to Rust, with a dead band on its detector. Two knobs:
//! - `denominator` (1 to 8, whole, default 2): the input's period is divided by it, and the output is a square wave at
//!   the divided pitch (2 is one octave down, the sub-octave of a bass; 1 is the input's own pitch, a squarer);
//! - `deadBand` (-90 to -20 dB, default -20): the gate on the detector, relative to the input's level. The input's
//!   peak envelope (a 0.1 s release) times this gain is the threshold: a zero crossing counts only when the signal has
//!   gone past the threshold on the other side since the last one, as a real octave pedal's detector does, so the hiss
//!   or the harmonics near zero cannot make extra flips. At -90 dB the dead band is off: the detector is the original's,
//!   sign change by sign change.
//!
//! The unit (its rack face: "MERRIDEW ELECTRONICS, Sub-Divider Model SD-70", a seventies octave-divider pedal in a
//! rack case) is, per side of the channel (the input is mono; a stereo channel runs two copies, as the LADSPA plugin
//! does on each mono port):
//! - a zero-crossing counter (the original's, or the dead band's when it is on);
//! - the amplitude of the input summed since the last flip, and the number of samples since it;
//! - the flip-flop: with a denominator of 1, the output flips at every crossing; with N above 1, it flips after N
//!   crossings. Each flip takes the level the mean amplitude of the stretch just ended (its `amp / count`), so the
//!   square wave's level follows the input's and is zero until the first flip;
//! - the output is the flip-flop's state times that level. No latency.
//!
//! The live frame (the window's lamps): the peaks of the input and of the output since the last frame, 0 to 1 each.
//!
//! Departure from the original, the only one in the flip-flop: the original resets its crossing count at every flip and
//! tests `count % den == den - 1`, so the count can only reach `den - 1`: its denominator 2 flips at every crossing, the
//! square at the input's own pitch (the level is taken over one sample more than with denominator 1), and N divides
//! by N - 1 from 3 up. The port flips after N crossings for N above 1, so the knob is the divisor it says it is.
//! That is exactly the original with its denominator raised by one for N of 2 and up, bit for bit (proven in
//! `tests/sub_octave.rs`), and the denominator 1 is the original's, bit for bit too. The dead band is the port's own
//! addition: with it off (-90 dB) the detector is the original's. The dead band glides (its threshold ramps per sample,
//! as the other continuous controls do), and a non-finite input sample holds the last one (the original would carry a
//! NaN into the output until the next flip).
//!
//! Copyright line of the source: "Steve Harris <steve@plugin.org.uk>", GPL. Ported to Rust; distributed under the
//! program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, raise_peaks};

pub const ID: &str = "suboctave";

/// The knobs, in the order of the schema's params
const DENOMINATOR: usize = 0;
const DEAD_BAND: usize = 1;
const KEYS: [&str; 2] = ["denominator", "deadBand"];

/// The dead band at or below this many dB is off: the original's detector
const DEAD_BAND_OFF: f32 = -90.0;
/// The release of the input's peak envelope the dead band is measured on, in seconds
const ENVELOPE_RELEASE: f64 = 0.1;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.suboctave.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:suboctave", 2)
            .param(ParamSpec::new(KEYS[DENOMINATOR], 1.0, 8.0, 2.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[DEAD_BAND], -90.0, -20.0, -20.0).unit("dB")),
    ]
}

/// One side's memories (the original's instance data: `last`, `amp`, `lamp`, `count`, `zeroxs`, `out`), and the
/// dead band's: the peak envelope and the state of the gate (+1 after a positive excursion past the threshold, -1
/// after a negative one, 0 before any)
#[derive(Clone, Copy, Debug)]
struct Side {
    last: f32,
    amp: f32,
    lamp: f32,
    count: f32,
    zeroxs: i32,
    out: f32,
    envelope: f32,
    gate: i8,
}

impl Default for Side {
    fn default() -> Self {
        // the original's instantiation: out = 1, everything else 0
        Side { last: 0.0, amp: 0.0, lamp: 0.0, count: 0.0, zeroxs: 0, out: 1.0, envelope: 0.0, gate: 0 }
    }
}

/// How the detector finds a crossing: the original's sign change, or the dead band's threshold (the gain of the band
/// and the envelope's decay per sample)
#[derive(Clone, Copy, Debug)]
enum Detector {
    Original,
    DeadBand { gain: f32, decay: f32 },
}

/// The detector for a dead band of `db` dB (at or below -90 the original's)
fn detector_at(db: f32, decay: f32) -> Detector {
    if db <= DEAD_BAND_OFF { Detector::Original } else { Detector::DeadBand { gain: 10f32.powf(db / 20.0), decay } }
}

impl Side {
    /// One sample through the divider, with the denominator `den` (the original's `den` is the integer of the knob)
    fn run(&mut self, den: i32, x: f32, detector: Detector) -> f32 {
        // A non-finite sample holds the last one: it would poison the amplitude sum until the next flip (a NaN on
        // the output), and a zero would make a crossing of its own
        let x = if x.is_finite() { x } else { self.last };
        self.count += 1.0;
        if self.crossing(x, detector) {
            self.zeroxs += 1;
            if den == 1 {
                self.flip();
            }
        }
        self.amp += x.abs();
        if den > 1 && self.zeroxs >= den {
            self.flip();
        }
        self.last = x;
        self.out * self.lamp
    }

    /// Whether this sample is a zero crossing for the detector
    fn crossing(&mut self, x: f32, detector: Detector) -> bool {
        match detector {
            Detector::Original => (x > 0.0 && self.last <= 0.0) || (x < 0.0 && self.last >= 0.0),
            Detector::DeadBand { gain, decay } => {
                self.envelope = x.abs().max(self.envelope * decay);
                let threshold = self.envelope * gain;
                if x > threshold && self.gate != 1 {
                    self.gate = 1;
                    true
                } else if x < -threshold && self.gate != -1 {
                    self.gate = -1;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// The flip-flop changes state; the level is the mean amplitude of the stretch just ended
    fn flip(&mut self) {
        self.out = if self.out > 0.0 { -1.0 } else { 1.0 };
        self.lamp = self.amp / self.count;
        self.zeroxs = 0;
        self.count = 0.0;
        self.amp = 0.0;
    }
}

/// The unit's algorithm: one copy per side, and the live frame's peaks
#[derive(Debug)]
pub struct SubOctave {
    knobs: Knobs<2>,
    sides: [Side; 2],
    peak_in: [f32; 2],
    peak_out: [f32; 2],
    /// The envelope's decay per sample at this rate
    decay: f32,
}

impl SubOctave {
    fn new(knobs: Knobs<2>, rate: u32) -> SubOctave {
        let decay = (-1.0 / (ENVELOPE_RELEASE * f64::from(rate))).exp() as f32;
        SubOctave { knobs, sides: [Side::default(); 2], peak_in: [0.0; 2], peak_out: [0.0; 2], decay }
    }
}

impl Effect for SubOctave {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // the original reads its denominator once a block, as an integer
        let den = self.knobs.get(DENOMINATOR) as i32;
        // the dead band glides from where the last piece ended to now (a flat one is computed once)
        let band = self.knobs.ramp(DEAD_BAND);
        let flat = band.from == band.to;
        let decay = self.decay;
        let len = frames.len();
        raise_peaks(&mut self.peak_in, frames);
        let mut detector = Detector::Original;
        for (f, frame) in frames.iter_mut().enumerate() {
            if !flat || f == 0 {
                detector = detector_at(band.at(f, len), decay);
            }
            for (s, side) in self.sides.iter_mut().enumerate() {
                frame[s] = side.run(den, frame[s], detector);
            }
        }
        raise_peaks(&mut self.peak_out, frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.sides = [Side::default(); 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.sides, &mut old.sides);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let level_in = self.peak_in[0].max(self.peak_in[1]);
        let level_out = self.peak_out[0].max(self.peak_out[1]);
        put_f32s(frame, &[level_in, level_out]);
        self.peak_in = [0.0; 2];
        self.peak_out = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(SubOctave::new(knobs, rate)))
}

#[cfg(test)]
mod non_finite_tests {
    use super::*;

    /// A NaN or an infinity in the input is silence to the divider: the output stays finite, at every denominator
    #[test]
    fn a_non_finite_input_sample_does_not_reach_the_output() {
        for den in [1.0, 2.0, 4.0] {
            let mut fx = SubOctave::new(Knobs::from_values([den, -90.0]), 48_000);
            let mut frames: Vec<[f32; 2]> = (0..4800)
                .map(|i| {
                    let x = (0.5 * (std::f32::consts::TAU * 110.0 * i as f32 / 48_000.0).sin()) as f32;
                    [x, x]
                })
                .collect();
            frames[1000] = [f32::NAN, f32::INFINITY];
            frames[2000] = [f32::NEG_INFINITY, f32::NAN];
            fx.process(&mut frames);
            assert!(frames.iter().all(|f| f[0].is_finite() && f[1].is_finite()), "denominator {den}: non-finite output");
        }
    }
}
