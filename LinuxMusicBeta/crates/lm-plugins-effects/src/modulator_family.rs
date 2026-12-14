//! Modulator Family: three modulators of one 60s musique-concrete lab, in one unit, the mode chosen by a field.
//!
//! The three forms it groups (one plugin each, each A/B'd against its own plugin in `tests/modulator_family.rs`):
//!
//! - `lfo` (mode "Ringmod with LFO"): the ring modulator of the swh set, `ringmod_1188.so` label `ringmod_1i1o1l`
//!   (`swh/ladspa/ringmod_1188.c`, Steve Harris). A built-in LFO carrier: a mix of four waves (sine, triangle, sawtooth,
//!   square, each at its level, normalised by the sum of the levels' sizes) at Frequency; the input times
//!   `depth * carrier + (1 - depth)`, with the depth 0 (none), 1 (AM, 0.5 carrier over 0.5 + 0.5 of the input) and 2 (RM,
//!   the carrier alone). Its waves are read from one period of tables made at the sample rate, the phase rounded to the
//!   table's sample (the original's `lrintf`), so the carrier is the original's bit for bit.
//! - `external` (mode "Ringmod with two inputs"): the same file's `ringmod_2i1o`: the input times
//!   `depth / 2 * modulator + (2 - depth)`, the modulator being the key (sidechain) input. The original takes its
//!   modulator from a second audio input; the key is that input here.
//! - `am` (mode "Amplitude Modulator"): Richard Furse's `am` of the Computer Music Toolkit (`cmt/cmt/src/am.cpp`),
//!   the input times the key, with no carrier of its own. The twist: CARRIER OFFSET adds a DC to the key before the
//!   product (at 0, the original's product; at 1, the key runs from 0 to 2 and the input is never inverted: an AM that
//!   keeps the carrier), and WET (0 to 100 %) is the mix of the product with the dry input (100 % = the original).
//!
//! Twists of the unit (not in the originals):
//! - TUNING (field "free" or "note"): in "note" the built-in carrier takes the frequency of the last note held on the
//!   track that plays into the channel (equal temperament, A4 = 440 Hz at key 69; the knob when no note is held). The
//!   "free" setting is the original's.
//! - FOLLOW: an envelope follower (attack 5 ms, release 100 ms, the louder side's peak) scales the carrier's amplitude
//!   by `(1 - follow) + follow * level`, the level being the envelope over 0.25 (about -12 dBFS), capped at 1: at 0 the
//!   unit is the original's; at 100 % a quiet input is passed with less modulation (the carrier falls with it).
//!
//! Departures from the originals (each needed for the unit to sound at its defaults in every mode, as the originals
//! read an unconnected port: undefined): when no key is routed to `external` or `am`, the carrier is the built-in LFO,
//! as in `lfo` with the same settings. The defaults are musical: the original's depth is 0 (silent), here 2 (RM, 440 Hz,
//! a sine carrier). The key's frames are read per side (the left side with the key's left, the right side with the
//! right); the built-in LFO is one carrier for both sides, as the two instances of the original are in step.
//!
//! Controls: every continuous control glides over the piece in which it changed (`Knobs::ramp`), where the originals
//! step them per block.
//!
//! Signal path, per sample: the input frame is read; the carrier is the built-in LFO's wave at its phase (or the key of
//! the side, when `external` or `am` has one), times the follower's amplitude; the mode's gain, or the product with the
//! carrier offset, is applied per side; the phase is advanced by the frequency. The meters (the live frame): the input's
//! peak, the output's peak, the carrier's peak (since the last frame), and the key lamp.
//!
//! Latency: none (the originals report none). Mono (a last odd channel): the sides are alike, nothing to set apart.
//!
//! Copyright lines of the sources ported: swh (`ringmod_1188.c`, `ringmod_1188.xml`): "Steve Harris <steve@plugin.org.uk>",
//! GPL. cmt (`am.cpp`): Copyright (C) 2000 Richard W.E. Furse, GPL-2.0-or-later. Both ported to Rust here; distributed
//! under the program's GPL-2.0-or-later.

use std::f64::consts::PI;
use std::sync::{Arc, Mutex};

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Port, Ports, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_dsp::small_effects::Ramp;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s};

pub const ID: &str = "modulatorfamily";

/// The knobs, in the order of the schema's params
const DEPTH: usize = 0;
const FREQ: usize = 1;
const SINE: usize = 2;
const TRI: usize = 3;
const SAW: usize = 4;
const SQU: usize = 5;
const OFFSET: usize = 6;
const WET: usize = 7;
const FOLLOW: usize = 8;
const KEYS: [&str; 9] =
    ["depth", "freq", "sineLevel", "triLevel", "sawLevel", "squareLevel", "carrierOffset", "wet", "follow"];

/// The mode choices, in the order of the face's selector: the three forms
const MODE_KEYS: [&str; 3] = ["lfo", "external", "am"];
/// The tuning of the built-in carrier: its own frequency, or the last note held
const TUNING_KEYS: [&str; 2] = ["free", "note"];

/// The live frame: four `f32`s (the input's peak, the output's peak, the carrier's peak, the key lamp)
pub const FRAME_BYTES: usize = 4 * 4;

/// The envelope follower's attack and release (ms), and the level it reads as full (linear, about -12 dBFS)
const FOLLOW_ATTACK_MS: f32 = 5.0;
const FOLLOW_RELEASE_MS: f32 = 100.0;
const FOLLOW_FULL: f32 = 0.25;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.modulatorfamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:modulatorfamily", 2)
            .param(ParamSpec::new(KEYS[DEPTH], 0.0, 2.0, 2.0))
            .param(ParamSpec::new(KEYS[FREQ], 1.0, 1000.0, 440.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new(KEYS[SINE], -1.0, 1.0, 1.0))
            .param(ParamSpec::new(KEYS[TRI], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SAW], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[SQU], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[OFFSET], -1.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[WET], 0.0, 100.0, 100.0).unit("%"))
            .param(ParamSpec::new(KEYS[FOLLOW], 0.0, 100.0, 0.0).unit("%"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "lfo"))
            .field(FieldSpec::choice("tuning", &TUNING_KEYS, "free")),
    ]
}

/// The modes: the ring modulator with its LFO, the two-input ring modulator, the amplitude modulator
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Lfo,
    External,
    Am,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tuning {
    Free,
    Note,
}

fn mode_from_key(key: &str) -> Option<Mode> {
    match key {
        "lfo" => Some(Mode::Lfo),
        "external" => Some(Mode::External),
        "am" => Some(Mode::Am),
        _ => None,
    }
}

fn tuning_from_key(key: &str) -> Option<Tuning> {
    match key {
        "free" => Some(Tuning::Free),
        "note" => Some(Tuning::Note),
        _ => None,
    }
}

/// The key input (sidechain) and the notes (MIDI): the two ports of the unit
fn ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: vec![Port::new("sidechain", 2), Port::midi("notes")] }
}

/// The four wave tables of one sample rate, one period each. Made as the originals make them (the sine, the triangle
/// as the acos of the cosine, the square, the sawtooth), in double and stored in float, the table's size being the rate
struct Tables {
    rate: u32,
    sin: Vec<f32>,
    tri: Vec<f32>,
    saw: Vec<f32>,
    squ: Vec<f32>,
}

impl Tables {
    fn new(rate: u32) -> Self {
        let n = rate as usize;
        let half = (rate / 2) as usize;
        let r = f64::from(rate);
        let rate_f = f64::from(rate as f32);
        let mut t = Tables {
            rate,
            sin: Vec::with_capacity(n),
            tri: Vec::with_capacity(n),
            saw: Vec::with_capacity(n),
            squ: Vec::with_capacity(n),
        };
        for i in 0..n {
            let angle = (2 * i) as f64 * PI / r;
            t.sin.push(angle.sin() as f32);
            t.tri.push((angle.cos().acos() / PI * 2.0 - 1.0) as f32);
            t.squ.push(if i < half { 1.0 } else { -1.0 });
            t.saw.push((((2.0 * i as f64) - rate_f) / rate_f) as f32);
        }
        t
    }
}

/// The tables of the last rate asked for: the instances of one rate share them (built at the build, never in `process`)
static TABLES: Mutex<Option<Arc<Tables>>> = Mutex::new(None);

fn tables(rate: u32) -> Arc<Tables> {
    let mut slot = TABLES.lock().unwrap_or_else(|e| e.into_inner());
    match slot.as_ref() {
        Some(t) if t.rate == rate => Arc::clone(t),
        _ => {
            let t = Arc::new(Tables::new(rate));
            *slot = Some(Arc::clone(&t));
            t
        }
    }
}

/// The 440 Hz equal-tempered frequency of a key (A4 = key 69)
fn key_hz(key: u8) -> f32 {
    (440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0)) as f32
}

struct Modulator {
    knobs: Knobs<9>,
    mode: Mode,
    tuning: Tuning,
    rate: u32,
    tables: Arc<Tables>,
    /// The built-in carrier's phase, in samples of its table (the original's `offset`)
    offset: f32,
    /// The last note held on the track (the tuning by note)
    note: Option<u8>,
    /// The envelope follower's level, and its attack and release coefficients
    envelope: f32,
    attack: f32,
    release: f32,
    /// Since the last frame: the input's peak, the output's peak, the carrier's peak
    peaks: [f32; 3],
    /// Whether the last piece had a key in use
    keyed: bool,
}

impl Modulator {
    fn new(knobs: Knobs<9>, mode: Mode, tuning: Tuning, rate: u32, tables: Arc<Tables>) -> Self {
        let rate_f = rate as f32;
        Self {
            knobs,
            mode,
            tuning,
            rate,
            tables,
            offset: 0.0,
            note: None,
            envelope: 0.0,
            attack: 1.0 - (-1.0 / (FOLLOW_ATTACK_MS * 0.001 * rate_f)).exp(),
            release: 1.0 - (-1.0 / (FOLLOW_RELEASE_MS * 0.001 * rate_f)).exp(),
            peaks: [0.0; 3],
            keyed: false,
        }
    }

    /// The built-in carrier's frequency: the knob's (at this frame), or the last note held when the tuning is by note
    fn frequency(&self, knob: f32) -> f32 {
        match (self.tuning, self.note) {
            (Tuning::Note, Some(key)) => key_hz(key).clamp(1.0, self.rate as f32 - 1.0),
            _ => knob,
        }
    }
}

impl Effect for Modulator {
    /// The key input (the modulator of `external`, the key of `am`) and the notes (the tuning by note)
    const SIDECHAIN: bool = true;
    const MIDI: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        // Every control glides over the piece in which it changed: a turned knob never steps
        let ramps: [Ramp; 9] = std::array::from_fn(|j| self.knobs.ramp(j));
        let n = frames.len();
        let rate_f = self.rate as f32;
        let size = self.rate as i64;
        let to_table = size as f32 / rate_f;
        // The key only feeds the two modes that take one; with none routed, the built-in carrier
        let use_key = key.filter(|_| self.mode != Mode::Lfo);
        self.keyed = use_key.is_some();
        let t = Arc::clone(&self.tables);
        let (mut in_peak, mut out_peak, mut carrier_peak) = (self.peaks[0], self.peaks[1], self.peaks[2]);

        for (i, frame) in frames.iter_mut().enumerate() {
            let at = |j: usize| ramps[j].at(i, n);
            // The built-in carrier's wave: the levels over the sum of their sizes (1 for none), as the original's
            let (sine, tri, saw, squ) = (at(SINE), at(TRI), at(SAW), at(SQU));
            let scale = {
                let s = sine.abs() + tri.abs() + saw.abs() + squ.abs();
                if s == 0.0 { 1.0 } else { s }
            };
            let (ns, nt, nw, nq) = (sine / scale, tri / scale, saw / scale, squ / scale);
            // ringmod_1i1o1l: depth = depthp / 2 (the wave's share); ringmod_2i1o: depth / 2 and 2 - depth
            let depth_p = at(DEPTH);
            let depth = depth_p * 0.5;
            let (tmpa, tmpb) = (depth_p * 0.5, 2.0 - depth_p);
            let (offset_p, wet, follow) = (at(OFFSET), at(WET) / 100.0, (at(FOLLOW) / 100.0).clamp(0.0, 1.0));
            let freq = self.frequency(at(FREQ));
            let (l_in, r_in) = (frame[0], frame[1]);
            // the built-in wave at the phase: the table's sample is the phase rounded (lrintf, ties to the even one)
            let mut o = (self.offset * to_table).round_ties_even() as i64;
            if o >= size {
                o -= size;
            }
            let o = o as usize;
            let wave = ns * t.sin[o] + nt * t.tri[o] + nw * t.saw[o] + nq * t.squ[o];
            self.offset += freq;
            if self.offset >= rate_f {
                self.offset -= rate_f;
            }
            if !(self.offset >= 0.0 && self.offset < rate_f) {
                self.offset %= rate_f;
                if self.offset < 0.0 {
                    self.offset += rate_f;
                }
                if !(self.offset >= 0.0 && self.offset < rate_f) {
                    self.offset = 0.0;
                }
            }

            // the envelope follower: the louder side's peak, as a share of full level
            let level = l_in.abs().max(r_in.abs());
            let coefficient = if level > self.envelope { self.attack } else { self.release };
            self.envelope += (level - self.envelope) * coefficient;
            let full = (self.envelope / FOLLOW_FULL).min(1.0);
            let amplitude = (1.0 - follow) + follow * full;

            let mut out = [0.0f32; 2];
            for side in 0..2 {
                let x = frame[side];
                let carrier = use_key.map_or(wave, |kf| kf[i][side]) * amplitude;
                let gain = match self.mode {
                    Mode::Lfo => depth * carrier + (1.0 - depth),
                    Mode::External => tmpa * carrier + tmpb,
                    Mode::Am => (1.0 - wet) + wet * (offset_p + carrier),
                };
                out[side] = x * gain;
                carrier_peak = carrier_peak.max(carrier.abs());
            }
            in_peak = in_peak.max(level);
            out_peak = out_peak.max(out[0].abs()).max(out[1].abs());
            frame[0] = out[0];
            frame[1] = out[1];
        }
        self.peaks = [in_peak, out_peak, carrier_peak];
        self.knobs.settle();
    }

    fn note_on(&mut self, _channel: u8, key: u8, _velocity: f32) {
        self.note = Some(key);
    }

    fn note_off(&mut self, _channel: u8, key: u8, _velocity: f32) {
        if self.note == Some(key) {
            self.note = None;
        }
    }

    fn notes_released(&mut self) {
        self.note = None;
    }

    /// The phase, the follower and the notes start again
    fn reset(&mut self) {
        self.offset = 0.0;
        self.envelope = 0.0;
        self.note = None;
        self.peaks = [0.0; 3];
        self.keyed = false;
    }

    /// The phase, the follower, the notes and the meters go on where they were
    fn adopt(&mut self, old: &mut Self) -> bool {
        self.knobs.adopt(&old.knobs);
        self.offset = old.offset;
        self.envelope = old.envelope;
        self.note = old.note;
        self.peaks = old.peaks;
        self.keyed = old.keyed;
        true
    }

    /// The live frame: the input's peak, the output's peak, the carrier's peak (since the last frame), the key lamp
    fn display(&mut self, frame: &mut [u8]) {
        let lamp = if self.keyed { 1.0 } else { 0.0 };
        put_f32s(frame, &[self.peaks[0], self.peaks[1], self.peaks[2], lamp]);
        self.peaks = [0.0; 3];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", mode_from_key)?;
    let tuning = view.choice("tuning", tuning_from_key)?;
    let rate = cx.spec.sample_rate;
    let tables = tables(rate);
    EffectProcessor::build(cx, || Ok(Modulator::new(knobs, mode, tuning, rate, Arc::clone(&tables))))
}
