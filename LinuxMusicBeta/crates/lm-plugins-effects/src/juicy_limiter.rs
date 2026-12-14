//! Juicy Limiter: a compressor, a look-ahead limiter, a noise gate and a saturator in one unit, the functionality of a
//! fruity limiter re-implemented under our own name (behaviour from docs/juicy-research.md, section 1.1 for the
//! controls and section 3 to 6 for the laws; no manufacturer code, text or artwork).
//!
//! Flow: `in -> COMP -> GAIN -> LIMIT (with the gate) -> SAT -> out`, stereo-linked everywhere. The compressor's
//! detector is a boxcar RMS over SUSTAIN (or the sample level at 0), taken from the sidechain when one is routed to
//! the unit (the limiter and the gate keep listening to the signal). THRESH at 0 dB bypasses the compressor. The
//! limiter is a look-ahead brickwall at CEIL: its look-ahead (LIMIT ATT) is the latency it reports, together with the
//! estimator's 24 samples and the saturator's 64 (the saturator's path is always there, so switching it does not
//! shift the sound; the reported latency is constant but for LIMIT ATT).
//!
//! Reset (THRESH 0, GAIN 0, CEIL 0, SAT off, GATE GAIN 100 %): the unit is a wire delayed by its latency.
//!
//! State, version 1: the controls of the spec in physical units (dB, ms, ratio, %), `compCurve`, `limitCurve` (1..8),
//! `safety` and `truePeak` (switches). The window's live frame: 36 little-endian `f32`s: the input peaks of each side
//! (linear, since the last frame), the output peaks, the RMS detector's level (dB, the last), the compressor's and the
//! limiter's largest gain reduction since the last frame (dB), the gate's lowest gain (dB), then the transfer curve's
//! parameters (THRESH, RATIO, the knee's width in dB, GAIN, CEIL, SAT in dB), and the gain reduction envelope: the
//! largest reduction of each of the last 16 short frames of 256 samples, oldest first.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, sidechain_ports};
use crate::juicy_core::{
    Brick, Cascade, Extreme, OS_DELAY, Os4, Static, TP_DELAY, TruePeak, Window, from_db, samples, to_db,
};

pub const ID: &str = "juicy-limiter";

const KEYS: [&str; 19] = [
    "compThresh",
    "compRatio",
    "compKnee",
    "compAttack",
    "compRelease",
    "compSustain",
    "compCurve",
    "gain",
    "ceil",
    "limitAttack",
    "limitRelease",
    "limitSustain",
    "limitCurve",
    "sat",
    "gateGain",
    "gateThresh",
    "gateRelease",
    "safety",
    "truePeak",
];
const TH: usize = 0;
const RATIO: usize = 1;
const KNEE: usize = 2;
const CATT: usize = 3;
const CREL: usize = 4;
const CSUS: usize = 5;
const CCURVE: usize = 6;
const GAIN: usize = 7;
const CEIL: usize = 8;
const LATT: usize = 9;
const LREL: usize = 10;
const LSUS: usize = 11;
const LCURVE: usize = 12;
const SAT: usize = 13;
const GGAIN: usize = 14;
const GTHR: usize = 15;
const GREL: usize = 16;
const SAFETY: usize = 17;
const TRUEPEAK: usize = 18;

/// The window's live frame: 36 floats
const VALUES: usize = 36;
pub const DISPLAY_BYTES: usize = VALUES * 4;
/// The short frames of the gain reduction envelope: their length in samples, and how many are kept
const SHORT: usize = 256;
const ENVELOPE: usize = 16;
/// The largest look-ahead, hold and RMS window the schema allows (ms)
const MAX_ATT_MS: f64 = 100.0;
const MAX_SUS_MS: f64 = 1000.0;
/// The compressor's knee: 0..100 % is 0..24 dB
const KNEE_DB: f64 = 24.0;
/// The gate closes 2 dB under its threshold, opens with a ramp of 1 ms (at least 0.1 ms)
const GATE_HYST_DB: f64 = 2.0;
const RAMP_MS: f64 = 1.0;
const RAMP_MIN_MS: f64 = 0.1;
/// The safety option lowers the compressor and the ceiling by this
const SAFETY_DB: f64 = 0.2;
/// The gate's detector holds the linked peak over this long (a per-sample peak would open and close on every
/// zero crossing of a tone)
const GATE_HOLD_MS: f64 = 1.0;
/// The gate's floor at 0 % is this far down
const GATE_FLOOR_DB: f64 = -80.0;
/// A ratio at or above this is the infinite stop
const INFINITE: f64 = 30.5;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.juicy-limiter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: DISPLAY_BYTES }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:juicy-limiter", 1)
            .param(ParamSpec::new(KEYS[TH], -60.0, 0.0, 0.0).unit("dB"))
            // (the top of the range, 31, is the infinite stop: a ratio of 30.5 and over is ∞:1)
            .param(ParamSpec::new(KEYS[RATIO], 0.4, 31.0, 4.0).scale(Scale::Log).unit(":1"))
            .param(ParamSpec::new(KEYS[KNEE], 0.0, 100.0, 25.0).unit("%"))
            .param(ParamSpec::new(KEYS[CATT], 0.0, 1000.0, 5.0).unit("ms"))
            .param(ParamSpec::new(KEYS[CREL], 0.0, 1000.0, 100.0).unit("ms"))
            .param(ParamSpec::new(KEYS[CSUS], 0.0, 1000.0, 1.0).unit("ms"))
            .param(ParamSpec::new(KEYS[CCURVE], 1.0, 8.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[GAIN], -24.0, 24.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[CEIL], -24.0, 12.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[LATT], 0.0, MAX_ATT_MS, 2.0).unit("ms"))
            .param(ParamSpec::new(KEYS[LREL], 0.0, 1000.0, 100.0).unit("ms"))
            .param(ParamSpec::new(KEYS[LSUS], 0.0, MAX_SUS_MS, 1.0).unit("ms"))
            .param(ParamSpec::new(KEYS[LCURVE], 1.0, 8.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[SAT], -24.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[GGAIN], 0.0, 100.0, 100.0).unit("%"))
            .param(ParamSpec::new(KEYS[GTHR], -80.0, 0.0, -80.0).unit("dB"))
            .param(ParamSpec::new(KEYS[GREL], 1.0, 1000.0, 100.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[SAFETY], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TRUEPEAK], 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// The settings of a piece, worked out from the knobs
#[derive(Clone, Copy)]
struct Set {
    comp_on: bool,
    stat: Static,
    comp_curve: usize,
    comp_att: f64,
    comp_rel: f64,
    comp_win: usize,
    comp_safety: f64,
    gain: f64,
    ceil: f64,
    d: usize,
    h: usize,
    lim_rel: f64,
    lim_curve: usize,
    sat: Option<f32>,
    gate_on: bool,
    gate_floor: f64,
    gate_thr: f64,
    gate_rel: f64,
    ramp: usize,
    tp: bool,
}

/// The gate's state machine (section 6): opens at its threshold with a raised-cosine ramp, closes at 2 dB under it
/// with a linear fall in dB to its floor over the release
#[derive(Clone, Copy, Debug)]
struct Gate {
    open: bool,
    db: f64,
    k: usize,
    from: f64,
}

impl Gate {
    fn new() -> Self {
        Self { open: false, db: -200.0, k: 0, from: 0.0 }
    }

    /// The gain of the sample (linear) for the detector's level (dB)
    fn step(&mut self, level: f64, thr: f64, floor: f64, rel: f64, ramp: usize) -> f64 {
        if !self.open && level >= thr {
            self.open = true;
            self.from = from_db(self.db);
            self.k = 0;
        } else if self.open && level < thr - GATE_HYST_DB {
            self.open = false;
        }
        if self.open {
            let g = if self.k < ramp {
                self.k += 1;
                let r = 0.5 - 0.5 * (std::f64::consts::PI * self.k as f64 / ramp as f64).cos();
                self.from + (1.0 - self.from) * r
            } else {
                1.0
            };
            self.db = to_db(g);
        } else {
            let slope = floor / rel.max(1.0);
            self.db = (self.db + slope).max(floor);
        }
        from_db(self.db)
    }
}

/// Everything the unit keeps between samples (swapped as a whole when it adopts the sound of its predecessor)
#[derive(Clone, Debug)]
struct State {
    rms: [Window; 2],
    comp: Cascade,
    brick: Brick,
    tp: [TruePeak; 2],
    gate: Gate,
    gate_peak: Extreme,
    gate_hist: [f64; TP_DELAY + 1],
    gate_pos: usize,
    os: [Os4; 2],
    bypass: [[f32; 2]; OS_DELAY],
    bypass_pos: usize,
    /// Whether the saturator's oversampled path is running (it is primed from the bypass when it starts)
    sat_on: bool,
    // the meters since the last frame
    in_peak: [f32; 2],
    out_peak: [f32; 2],
    comp_gr: f64,
    lim_gr: f64,
    gate_min: f64,
    rms_db: f64,
    env: [f32; ENVELOPE],
    env_pos: usize,
    env_acc: f32,
    env_n: usize,
}

struct Limiter {
    knobs: Knobs<19>,
    rate: f64,
    st: State,
    /// The look-ahead of the settings in force (the latency's part)
    d_now: usize,
    /// The settings in force, for the display
    shown: [f32; 6],
}

impl State {
    fn new(rate: f64) -> Self {
        let max_d = samples(MAX_ATT_MS, rate);
        let max_rms = samples(MAX_SUS_MS, rate).max(1);
        Self {
            rms: [Window::new(max_rms, 0.0), Window::new(max_rms, 0.0)],
            comp: Cascade::curve(1, 0.0, 0.0, rate),
            brick: Brick::new(max_d, samples(MAX_SUS_MS, rate), TP_DELAY, rate),
            tp: [TruePeak::new(), TruePeak::new()],
            gate: Gate::new(),
            gate_peak: {
                let mut e = Extreme::new(samples(GATE_HOLD_MS, rate).max(1));
                e.window = samples(GATE_HOLD_MS, rate).max(1) as u64;
                e
            },
            gate_hist: [1.0; TP_DELAY + 1],
            gate_pos: 0,
            os: [Os4::new(), Os4::new()],
            bypass: [[0.0; 2]; OS_DELAY],
            bypass_pos: 0,
            sat_on: false,
            in_peak: [0.0; 2],
            out_peak: [0.0; 2],
            comp_gr: 0.0,
            lim_gr: 0.0,
            gate_min: 0.0,
            rms_db: -200.0,
            env: [0.0; ENVELOPE],
            env_pos: 0,
            env_acc: 0.0,
            env_n: 0,
        }
    }

    fn clear(&mut self) {
        for w in &mut self.rms {
            w.clear(0.0);
        }
        self.comp.reset();
        self.brick.clear();
        for t in &mut self.tp {
            t.clear();
        }
        self.gate = Gate::new();
        self.gate_peak.clear();
        self.gate_hist = [1.0; TP_DELAY + 1];
        self.gate_pos = 0;
        for o in &mut self.os {
            o.clear();
        }
        self.bypass = [[0.0; 2]; OS_DELAY];
        self.bypass_pos = 0;
        self.sat_on = false;
        self.env = [0.0; ENVELOPE];
        self.env_pos = 0;
        self.env_acc = 0.0;
        self.env_n = 0;
    }
}

impl Limiter {
    fn new(knobs: Knobs<19>, rate: f64) -> Self {
        Self { knobs, rate, st: State::new(rate), d_now: samples(2.0, rate), shown: [0.0; 6] }
    }

    /// The settings of the piece, from the knobs' glides
    fn settings(&self) -> Set {
        let k = &self.knobs;
        let thresh = f64::from(k.get(TH)).clamp(-60.0, 0.0);
        let r = f64::from(k.get(RATIO)).clamp(0.4, 31.0);
        let s = if r >= INFINITE { 1.0 } else { 1.0 - 1.0 / r };
        let safety = k.get(SAFETY) >= 0.5;
        let sat = f64::from(k.get(SAT)).clamp(-24.0, 0.0);
        let gg = f64::from(k.get(GGAIN)).clamp(0.0, 100.0);
        let d = samples(f64::from(k.get(LATT)).clamp(0.0, MAX_ATT_MS), self.rate);
        let ramp_min = samples(RAMP_MIN_MS, self.rate).max(1);
        let ramp_max = samples(RAMP_MS, self.rate).max(ramp_min);
        let safety_db = if safety { SAFETY_DB } else { 0.0 };
        Set {
            comp_on: thresh < 0.0,
            stat: Static {
                thresh,
                s,
                width: f64::from(k.get(KNEE)).clamp(0.0, 100.0) / 100.0 * KNEE_DB,
                vintage: false,
            },
            comp_curve: k.get(CCURVE).round().clamp(1.0, 8.0) as usize,
            comp_att: f64::from(k.get(CATT)).clamp(0.0, 1000.0) * 0.001,
            comp_rel: f64::from(k.get(CREL)).clamp(0.0, 1000.0) * 0.001,
            comp_win: samples(f64::from(k.get(CSUS)).clamp(0.0, MAX_SUS_MS), self.rate),
            comp_safety: from_db(-safety_db),
            gain: from_db(f64::from(k.get(GAIN)).clamp(-24.0, 24.0)),
            ceil: from_db(f64::from(k.get(CEIL)).clamp(-24.0, 12.0) - safety_db),
            d,
            h: samples(f64::from(k.get(LSUS)).clamp(0.0, MAX_SUS_MS), self.rate),
            lim_rel: f64::from(k.get(LREL)).clamp(0.0, 1000.0) * 0.001,
            lim_curve: k.get(LCURVE).round().clamp(1.0, 8.0) as usize,
            sat: (sat < 0.0).then(|| from_db(sat) as f32),
            gate_on: gg < 100.0,
            gate_floor: GATE_FLOOR_DB * (1.0 - gg / 100.0),
            gate_thr: f64::from(k.get(GTHR)).clamp(-80.0, 0.0),
            gate_rel: samples(f64::from(k.get(GREL)).clamp(1.0, 1000.0), self.rate).max(1) as f64,
            ramp: d.clamp(ramp_min, ramp_max),
            tp: k.get(TRUEPEAK) >= 0.5,
        }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let set = self.settings();
        let rate = self.rate;
        // (the unit's sample rate is fixed at its build: every window below is in its samples)
        self.d_now = set.d;
        self.st.brick.set(set.d, set.h, set.lim_rel, set.lim_curve, set.ceil);
        for w in &mut self.st.rms {
            w.set_len(set.comp_win);
        }
        self.st.comp.set_curve(set.comp_curve, set.comp_att, set.comp_rel, rate);
        // the saturator starts and stops here: a start primes its oversampler with the last samples of the bypass
        let on = set.sat.is_some();
        if on && !self.st.sat_on {
            for j in 0..OS_DELAY {
                let e = self.st.bypass[(self.st.bypass_pos + j) % OS_DELAY];
                self.st.os[0].run(e[0], None);
                self.st.os[1].run(e[1], None);
            }
        }
        self.st.sat_on = on;
        self.shown = [
            self.knobs.get(TH),
            self.knobs.get(RATIO),
            (f64::from(self.knobs.get(KNEE)) / 100.0 * KNEE_DB) as f32,
            self.knobs.get(GAIN),
            self.knobs.get(CEIL),
            self.knobs.get(SAT),
        ];
        for (i, frame) in frames.iter_mut().enumerate() {
            let x = *frame;
            let kf = key.map_or(x, |k| k[i]);
            // the compressor's detector: the RMS (or the sample) per side, the larger of the two
            // (the level is worked out while the compressor works on it: its windows run regardless)
            let mut level = f64::NEG_INFINITY;
            for ch in 0..2 {
                let v = f64::from(kf[ch]);
                if set.comp_win == 0 {
                    if set.comp_on {
                        level = level.max(to_db(v.abs()));
                    }
                } else {
                    self.st.rms[ch].push(v * v);
                    if set.comp_on {
                        level = level.max(10.0 * (self.st.rms[ch].mean().max(0.0) + 1e-30).log10());
                    }
                }
            }
            if set.comp_on {
                self.st.rms_db = level;
            }
            let mut comp_gain = 1.0;
            let mut gr_now = 0.0f64;
            if set.comp_on {
                let gr = self.st.comp.step(set.stat.gr(level));
                self.st.comp_gr = self.st.comp_gr.max(gr);
                gr_now = gr.max(0.0);
                comp_gain = from_db(-gr) * set.comp_safety;
            } else {
                self.st.comp.reset();
            }
            let g = (comp_gain * set.gain) as f32;
            let y = [x[0] * g, x[1] * g];
            for ch in 0..2 {
                self.st.in_peak[ch] = self.st.in_peak[ch].max(x[ch].abs());
            }
            // the estimator reads the sample TP_DELAY back, the limiter's peak of the same sample
            let mut peak = 0.0f64;
            for ch in 0..2 {
                peak = peak.max(self.st.tp[ch].push(f64::from(y[ch]), !set.tp));
            }
            let (delayed, lim) = self.st.brick.step(y, peak);
            let lim_db = if lim < 1.0 { -to_db(lim) } else { 0.0 };
            self.st.lim_gr = self.st.lim_gr.max(lim_db);
            // the gate: its state from the held peak of the input, and the gain of a sample applied when the sample
            // leaves the limiter (E samples later)
            let held = -self.st.gate_peak.push_min(-f64::from(y[0].abs().max(y[1].abs())));
            let gg = if set.gate_on {
                self.st.gate.step(to_db(held), set.gate_thr, set.gate_floor, set.gate_rel, set.ramp)
            } else {
                1.0
            };
            let len = self.st.gate_hist.len();
            self.st.gate_hist[self.st.gate_pos] = gg;
            self.st.gate_pos = (self.st.gate_pos + 1) % len;
            let gate_out = self.st.gate_hist[self.st.gate_pos];
            if set.gate_on {
                self.st.gate_min = self.st.gate_min.min(to_db(gate_out));
            }
            let gain_out = (lim * gate_out) as f32;
            let c = set.ceil as f32;
            let out = [(delayed[0] * gain_out).clamp(-c, c), (delayed[1] * gain_out).clamp(-c, c)];
            // the saturator: off, the bypass delay of the same length gives the sound and nothing else runs; on, the
            // oversampled path (primed from the bypass when it starts, so it starts in step with it)
            let pos = self.st.bypass_pos;
            let bypassed = self.st.bypass[pos];
            self.st.bypass[pos] = out;
            self.st.bypass_pos = (pos + 1) % OS_DELAY;
            let fin = match set.sat {
                Some(t) => [self.st.os[0].run(out[0], Some(t)), self.st.os[1].run(out[1], Some(t))],
                None => bypassed,
            };
            for ch in 0..2 {
                self.st.out_peak[ch] = self.st.out_peak[ch].max(fin[ch].abs());
            }
            *frame = fin;
            // the gain reduction envelope: the largest total reduction of the short frame
            let total = (gr_now + lim_db.max(0.0)) as f32;
            self.st.env_acc = self.st.env_acc.max(total);
            self.st.env_n += 1;
            if self.st.env_n == SHORT {
                self.st.env[self.st.env_pos] = self.st.env_acc;
                self.st.env_pos = (self.st.env_pos + 1) % ENVELOPE;
                self.st.env_acc = 0.0;
                self.st.env_n = 0;
            }
        }
    }

    fn display_values(&mut self) -> [f32; VALUES] {
        let s = &mut self.st;
        let mut v = [0.0f32; VALUES];
        v[0] = s.in_peak[0];
        v[1] = s.in_peak[1];
        v[2] = s.out_peak[0];
        v[3] = s.out_peak[1];
        v[4] = s.rms_db as f32;
        v[5] = s.comp_gr as f32;
        v[6] = s.lim_gr as f32;
        v[7] = s.gate_min as f32;
        v[8..14].copy_from_slice(&self.shown);
        for i in 0..ENVELOPE {
            v[14 + i] = s.env[(s.env_pos + i) % ENVELOPE];
        }
        s.in_peak = [0.0; 2];
        s.out_peak = [0.0; 2];
        s.comp_gr = 0.0;
        s.lim_gr = 0.0;
        s.gate_min = 0.0;
        v
    }
}

impl Effect for Limiter {
    const SIDECHAIN: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.run(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        self.run(frames, key);
    }

    fn latency(&self) -> u32 {
        (self.d_now + TP_DELAY + OS_DELAY) as u32
    }

    fn reset(&mut self) {
        self.st.clear();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.st, &mut old.st);
        self.d_now = old.d_now;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let values = self.display_values();
        frame.fill(0);
        for (chunk, v) in frame.chunks_exact_mut(4).zip(values) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = f64::from(cx.spec.sample_rate);
    EffectProcessor::build(cx, || Ok(Limiter::new(knobs, rate)))
}
