//! Noise gate: a studio frequency-conscious gate of the eighties, a VCA gate with a key filter. It takes the
//! noise, the spill of the next drum and the hum between the notes down by a fixed amount (RANGE, to a full gate),
//! and opens when the key is over the threshold. Or, switched to DUCK, it does the opposite: the key takes the
//! signal down (a voice-over lowering the music).
//!
//! The unit (its rack face: "KORVEN, Frequency Conscious Gate Model G-8", a 2U studio dynamics box of the eighties)
//! is built as such gates were (docs/rack-sound.md):
//! - an op-amp input stage, clipping 20 dB over 0 VU (`Colour::OpAmp`, at twice the rate); a non-finite input
//!   sample is a silent one;
//! - the key, taken after it: the signal itself, or, when a send is routed to the unit's KEY input (the effect's
//!   `sidechain` port, a stereo one), that signal through a stage of its own (the same op-amp input, so the key is
//!   as late as the signal is and a non-finite sample is a silent one); the gate then opens on the key and not on
//!   the program, which it only gates. The key goes through KEY HP (20 Hz to 2 kHz) and KEY LP (500 Hz to
//!   20 kHz), a Butterworth of two poles each (12 dB/octave), so that a hat can open the gate with a kick's rumble
//!   under it (the high-pass at 200 Hz and the low-pass up) or the bleed of the cymbals cannot (the low-pass down);
//!   KEY LISTEN gives the filtered key at the output, to set them by ear (5 ms crossfade);
//! - the detector, peak: full-wave, 10 us up, 5 ms down, one for each side; the two sides are linked (the louder one
//!   is the key of both, so a stereo image stays still). THRESHOLD is in dB re the peak of a 0 VU sine (-60 to +6);
//! - the logic: the gate opens when the key is over THRESHOLD and closes when it has been under THRESHOLD minus
//!   HYSTERESIS (0 to 12 dB) for HOLD (1 ms to 2 s): the key's ripple (a low note's peaks are far apart) and a
//!   decaying tone at the threshold open it once, not a hundred times;
//! - the gain cell, a VCA: the gain moves in dB, as the control voltage of such a cell does, as a one-pole
//!   (ATTACK, 20 us to 100 ms, when the gate opens; RELEASE, 5 ms to 4 s, when it closes; each is the time the gain
//!   takes to go the whole RANGE, to within 1 dB: the time constant is the time over `ln(RANGE)`, the range taken
//!   between 3 and 60 dB for that). The target lies 1 dB beyond the end, so that the gain gets there and stops (open:
//!   exactly 1; closed: exactly RANGE down) and a gate open is a wire. RANGE (0 to 90 dB) glides in 10 ms
//!   so a turned knob does not click; at 90 the gate is full: a gain of exactly 0. At the fastest ATTACK the gain is
//!   a step of one sample, as in the real gate (a click that the key's moment gives it: the look-ahead is what
//!   takes it away);
//! - LOOK-AHEAD (a switch): the signal is delayed 2 ms behind the key, so the gate has opened by the time a note
//!   begins and its attack is not cut. It costs 2 ms of latency, reported (and asked again when the switch moves);
//!   the switch crossfades in 10 ms;
//! - GATE / DUCK (a switch): in DUCK the key closes the cell and its absence opens it; the times are the same
//!   (ATTACK is how fast the key takes it down). The state is turned over in the same instant, so the gain does not
//!   jump;
//! - the output: an op-amp stage clipping 22 dB over 0 VU (the cell's own limit), and the box's floor, a hiss at
//!   -92 dBFS: a closed gate is quiet, not dead.
//!
//! Measured (tests/noise_gate.rs): RANGE is exact to 0.6 dB from 10 to 60 dB (a note 30 dB under 0 VU, the threshold
//! at -20, comes out RANGE down), and a full gate leaves the floor, -92.0 dBFS (the same floor with the gate open);
//! flat to 0.2 dB from 30 Hz to 15 kHz; second and third harmonic 0.00007 % and 0.00017 % at 0 VU, under 0.00002 %
//! and 0.00004 % at +14 dB. Times (40 dB of range): ATTACK 1, 5 and 20 ms open it to within 1 dB in 0.56, 3.8 and
//! 16.0 ms; RELEASE 40, 100 and 400 ms shut it in 40.5, 90.9 and 329.5 ms; the gain begins to fall 7.9 ms after the
//! HOLD (100 and 500 ms) has run, 5 ms of it the detector's. KEY HP at its corner hears the key 3.0 dB down and an
//! octave under it 12.3 dB. The decaying 80 Hz tone through the threshold opens it once with HOLD 50 ms and
//! HYSTERESIS 4 dB, once with HYSTERESIS 12 dB alone, and 9 times with neither. The opening on a 60 Hz note at 0 VU:
//! the highs (second difference over 6 ms) of the fastest attack are -34.5 dB against -34.1 for a step of the gain
//! at the same sample, 1 ms of attack -58.1 dB, and with the look-ahead -56.9 dB, which is the note's own onset
//! passed through. Delay 7.5 samples (reported 8), plus 96 (2 ms) with the look-ahead.
//!
//! State, version 1: parameters `threshold` (-60 to +6 dB, -20), `range` (0 to 90 dB, 40), `attack` (0.02 to
//! 100 ms, 0.5), `hold` (1 to 2000 ms, 50), `release` (5 to 4000 ms, 200), `keyhp` (20 to 2000 Hz, 20), `keylp`
//! (500 to 20000 Hz, 20000), `hysteresis` (0 to 12 dB, 4), and the switches `lookahead`, `listen`, `duck` (all off).
//! A mono channel is one channel (both sides are the one signal: no parameter sets the sides apart). The window's
//! live frame: the gate's state since the last frame (0 closed, 1 hold, 2 open: for DUCK, open means the signal
//! passes), the lowest gain since the last frame (linear) and the highest key level since then (dBFS), three
//! little-endian `f32`.

use lm_base::Result;
use lm_dsp::character::{Colour, Hiss, NOMINAL, Stage, db};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use lm_plugin::instrument::GRID;

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "noisegate";
const KEYS: [&str; 11] =
    ["threshold", "range", "attack", "hold", "release", "keyhp", "keylp", "hysteresis", "lookahead", "listen", "duck"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.noisegate.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:noisegate", 1)
            .param(ParamSpec::new("threshold", -60.0, 6.0, -20.0).unit("dB"))
            .param(ParamSpec::new("range", 0.0, MAX_RANGE, 40.0).unit("dB"))
            .param(ParamSpec::new("attack", 0.02, 100.0, 0.5).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("hold", 1.0, 2000.0, 50.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("release", 5.0, 4000.0, 200.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("keyhp", 20.0, 2000.0, 20.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("keylp", 500.0, 20_000.0, 20_000.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("hysteresis", 0.0, 12.0, 4.0).unit("dB"))
            .param(ParamSpec::new("lookahead", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("listen", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("duck", 0.0, 1.0, 0.0).scale(Scale::Stepped)),
    ]
}

/// RANGE at its top: a full gate (dB)
pub const MAX_RANGE: f64 = 90.0;
/// The look-ahead's delay (ms)
pub const LOOKAHEAD_MS: f32 = 2.0;
const HISS: f32 = -92.0;
/// The delay of the two stages at the defaults, in samples (measured)
const STAGES: u32 = 8;

/// A two-pole Butterworth section, one side: a low-pass or a high-pass
#[derive(Clone, Copy, Default)]
struct Section {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Section {
    fn tune(&mut self, hz: f32, rate: f32, high: bool) {
        let w = std::f32::consts::TAU * (hz / rate).clamp(1e-4, 0.45);
        let alpha = w.sin() / std::f32::consts::SQRT_2;
        let c = w.cos();
        let a0 = 1.0 + alpha;
        self.b = if high {
            [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0]
        } else {
            [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0]
        };
        self.a = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = flush(self.b[1] * x - self.a[0] * y + self.z[1]);
        self.z[1] = flush(self.b[2] * x - self.a[1] * y);
        y
    }
}

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// What the gate's logic is doing
#[derive(Clone, Copy, PartialEq, Eq)]
enum Logic {
    /// Key under the threshold, gate shut (or shutting)
    Idle,
    /// Key over the closing level: open
    Open,
    /// Key under the closing level, the hold running
    Hold,
}

struct Gate {
    knobs: Knobs<11>,
    rate: f32,
    input: Stage,
    /// The input stage of the external key
    key_in: Stage,
    /// Whether the last piece had an external key
    keyed: bool,
    /// The external key of a piece, through its stage
    key_buf: Vec<[f32; 2]>,
    output: Stage,
    hp: [Section; 2],
    lp: [Section; 2],
    tuned: [f32; 2],
    envelope: [f32; 2],
    logic: Logic,
    hold_left: u32,
    /// The gain in dB, 0 (unity) down to minus the range
    depth: f32,
    /// The range as the gain sees it (dB), gliding
    range: f32,
    duck: bool,
    /// Samples left of the slow times after a thrown DUCK switch
    settle: u32,
    ring: Vec<[f32; 2]>,
    write: usize,
    /// 0 (no look-ahead) to 1 (the look-ahead's delay), gliding
    ahead: f32,
    /// 0 (the signal) to 1 (the key), gliding
    heard: f32,
    hiss: Hiss,
    seen_state: f32,
    seen_gain: f32,
    seen_key: f32,
}

impl Gate {
    fn new(knobs: Knobs<11>, rate: f32, seed: u64) -> Self {
        let n = (LOOKAHEAD_MS * 0.001 * rate).ceil() as usize + 2;
        Self {
            knobs,
            rate,
            input: Stage::new(Colour::OpAmp, 20.0, rate),
            key_in: Stage::new(Colour::OpAmp, 20.0, rate),
            keyed: false,
            key_buf: vec![[0.0; 2]; GRID],
            output: Stage::new(Colour::OpAmp, 22.0, rate),
            hp: [Section::default(); 2],
            lp: [Section::default(); 2],
            tuned: [0.0; 2],
            envelope: [0.0; 2],
            logic: Logic::Idle,
            hold_left: 0,
            depth: if knobs.on(10) { 0.0 } else { -knobs.get(1) },
            range: knobs.get(1),
            duck: knobs.on(10),
            settle: 0,
            ring: vec![[0.0; 2]; n],
            write: 0,
            ahead: if knobs.on(8) { 1.0 } else { 0.0 },
            heard: 0.0,
            hiss: Hiss::new(seed),
            seen_state: 0.0,
            seen_gain: 1.0,
            seen_key: -120.0,
        }
    }

    /// The look-ahead's delay in samples
    fn lookahead(&self) -> usize {
        (LOOKAHEAD_MS * 0.001 * self.rate).round() as usize
    }

    fn coefficient(&self, seconds: f32) -> f32 {
        1.0 - (-1.0 / (seconds * self.rate)).exp()
    }
}

impl Effect for Gate {
    /// The two stages' delay, and the look-ahead's when it is on
    fn latency(&self) -> u32 {
        STAGES + if self.knobs.on(8) { self.lookahead() as u32 } else { 0 }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    const SIDECHAIN: bool = true;

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key_in: Option<&[[f32; 2]]>) {
        // (whole pieces only: the key's stage works in the buffer of a grid piece)
        if frames.len() > GRID {
            for (i, chunk) in frames.chunks_mut(GRID).enumerate() {
                let at = i * GRID;
                self.process_keyed(chunk, key_in.map(|k| &k[at..at + chunk.len()]));
            }
            return;
        }
        let external = key_in.is_some();
        if let Some(k) = key_in {
            if !self.keyed {
                self.key_in.reset();
            }
            let buf = &mut self.key_buf[..k.len()];
            for (b, x) in buf.iter_mut().zip(k) {
                *b = [if x[0].is_finite() { x[0] } else { 0.0 }, if x[1].is_finite() { x[1] } else { 0.0 }];
            }
            self.key_in.process(buf, 1.0);
        }
        self.keyed = external;
        let k = self.knobs;
        let rate = self.rate;
        let open_at = NOMINAL * db(k.get(0).clamp(-60.0, 6.0));
        let close_at = open_at * db(-k.get(7).clamp(0.0, 12.0));
        let range_set = k.get(1).clamp(0.0, MAX_RANGE as f32);
        let full = range_set >= MAX_RANGE as f32 - 0.5;
        let hold = ((k.get(3).clamp(1.0, 2000.0) * 0.001 * rate) as u32).max(1);
        let duck = k.on(10);
        let (ahead_to, heard_to) = (if k.on(8) { 1.0 } else { 0.0 }, if k.on(9) { 1.0 } else { 0.0 });
        let delay = self.lookahead();
        for (s, (hz, high)) in
            [(k.get(5).clamp(20.0, 2000.0), true), (k.get(6).clamp(500.0, 20_000.0), false)].into_iter().enumerate()
        {
            if hz != self.tuned[s] {
                self.tuned[s] = hz;
                for ch in 0..2 {
                    if high {
                        self.hp[ch].tune(hz, rate, true);
                    } else {
                        self.lp[ch].tune(hz, rate, false);
                    }
                }
            }
        }
        // a turned DUCK switch turns the target over: the gain goes there as it was, no jump, and for 40 ms no
        // faster than 20 ms (a fast attack would be a click here: the note was not the key's)
        if duck != self.duck {
            self.duck = duck;
            self.settle = (0.04 * rate) as u32;
        }
        let steady = self.coefficient(0.020 / self.range.clamp(3.0, 60.0).ln());
        let over = self.range.clamp(3.0, 60.0).ln();
        let attack = self.coefficient(k.get(2).clamp(0.02, 100.0) * 0.001 / over);
        let release = self.coefficient(k.get(4).clamp(5.0, 4000.0) * 0.001 / over);
        let (up, down) = (self.coefficient(10e-6), self.coefficient(5e-3));
        let glide = self.coefficient(0.010);
        let fade = self.coefficient(0.005);

        for x in frames.iter_mut() {
            for v in x.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        self.input.process(frames, 1.0);
        let n = self.ring.len();
        for (i, frame) in frames.iter_mut().enumerate() {
            // the key: the routed one or the signal, filtered, then the peak detector of each side, linked
            let heard_key = if external { self.key_buf[i] } else { *frame };
            let mut key = [0.0f32; 2];
            let mut level = 0.0f32;
            for ch in 0..2 {
                key[ch] = self.lp[ch].run(self.hp[ch].run(heard_key[ch]));
                let env = &mut self.envelope[ch];
                let x = key[ch].abs();
                *env += (x - *env) * if x > *env { up } else { down };
                *env = flush(*env);
                level = level.max(*env);
            }
            // the logic. The key's level is "over" the threshold when the gate is shut, and over the closing level
            // when it is open
            let active = match self.logic {
                Logic::Idle => {
                    if level > open_at {
                        self.logic = Logic::Open;
                        self.hold_left = hold;
                        true
                    } else {
                        false
                    }
                }
                _ => {
                    if level > close_at {
                        self.logic = Logic::Open;
                        self.hold_left = hold;
                    } else if self.hold_left > 0 {
                        self.logic = Logic::Hold;
                        self.hold_left -= 1;
                    } else {
                        self.logic = Logic::Idle;
                    }
                    self.logic != Logic::Idle
                }
            };
            // the cell: the depth moves in dB, a one-pole to a target a dB beyond its end
            self.range += (range_set - self.range) * glide;
            let floor = if full { -100.0 } else { -self.range };
            let pass = active != duck;
            let target = if pass { 1.0 } else { floor - 1.0 };
            let mut c = if active { attack } else { release };
            if self.settle > 0 {
                self.settle -= 1;
                c = c.min(steady);
            }
            self.depth += (target - self.depth) * c;
            self.depth = self.depth.clamp(floor, 0.0);
            let gain = {
                let g = (self.depth * 0.115_129_25).exp();
                if full { (g - 1e-5).max(0.0) } else { g }
            };
            // the signal, with or without the look-ahead
            self.ring[self.write] = *frame;
            let late = self.ring[(self.write + n - delay) % n];
            self.write = (self.write + 1) % n;
            self.ahead += (ahead_to - self.ahead) * fade;
            self.heard += (heard_to - self.heard) * fade;
            for ch in 0..2 {
                let audio = frame[ch] + (late[ch] - frame[ch]) * self.ahead;
                frame[ch] = audio * gain * (1.0 - self.heard) + key[ch] * self.heard;
            }
            let code = match (self.logic, duck) {
                (Logic::Hold, _) => 1.0,
                (Logic::Open, false) | (Logic::Idle, true) => 2.0,
                _ => 0.0,
            };
            self.seen_state = self.seen_state.max(code);
            self.seen_gain = self.seen_gain.min(gain);
            self.seen_key = self.seen_key.max(20.0 * level.max(1e-6).log10());
        }
        self.output.process(frames, 1.0);
        self.hiss.add(frames, HISS);
    }

    fn reset(&mut self) {
        self.input.reset();
        self.key_in.reset();
        self.output.reset();
        for s in self.hp.iter_mut().chain(self.lp.iter_mut()) {
            s.z = [0.0; 2];
        }
        self.envelope = [0.0; 2];
        self.logic = Logic::Idle;
        self.hold_left = 0;
        self.depth = if self.knobs.on(10) { 0.0 } else { -self.range };
        self.ring.fill([0.0; 2]);
        self.write = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.input, &mut old.input);
        std::mem::swap(&mut self.key_in, &mut old.key_in);
        self.keyed = old.keyed;
        std::mem::swap(&mut self.output, &mut old.output);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        self.hp = old.hp;
        self.lp = old.lp;
        self.envelope = old.envelope;
        self.logic = old.logic;
        self.hold_left = old.hold_left;
        self.depth = old.depth;
        self.range = old.range;
        self.duck = old.duck;
        self.settle = old.settle;
        self.ahead = old.ahead;
        self.heard = old.heard;
        if self.ring.len() == old.ring.len() {
            std::mem::swap(&mut self.ring, &mut old.ring);
            self.write = old.write;
        }
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.seen_state, self.seen_gain, self.seen_key]);
        self.seen_state = 0.0;
        self.seen_gain = 1.0;
        self.seen_key = -120.0;
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x9a7e_0801u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Gate::new(knobs, rate, seed))
    })
}
