//! Juicy Limiter: a compressor, a look-ahead limiter, a noise gate and a saturator in one unit, the functionality of a
//! fruity limiter re-implemented under our own name (behaviour from docs/juicy-research.md, section 1.1 for the
//! controls and section 3 to 6 for the laws; no manufacturer code, text or artwork).
//!
//! Flow: `in -> COMP -> GAIN -> LIMIT (with the gate) -> SAT -> out`, stereo-linked everywhere. The compressor's
//! detector is a boxcar RMS over SUSTAIN (or the sample level at 0), taken from the sidechain when one is routed to
//! the unit (the limiter and the gate keep listening to the signal). THRESH at 0 dB bypasses the compressor. The
//! limiter is a look-ahead brickwall at CEIL.
//!
//! Latency is `LIMIT ATT + (TRUE PEAK on ? 24 : 0) + (SAT on ? 64 : 0)`, reported to the host as it changes; with
//! ATT 0 and the two switches off the unit is a wire with zero latency. The look-ahead, the estimator and the
//! saturator's oversampler are one [`Chain`] per configuration (ATT is a knob of both). A switch that changes the
//! latency starts a crossfade: the new chain is built from the recent input (so it is warm when it starts), the
//! two chains run side by side for 10 ms, and the output is the blend. The latency is reported when the fade starts.
//!
//! State, version 1: the controls of the spec in physical units (dB, ms, ratio, %), `compCurve`, `limitCurve` (1..8),
//! `safety` and `truePeak` (switches). The window's live frame: 36 little-endian `f32`s: the input peaks of each side
//! (linear, since the last frame), the output peaks, the RMS detector's level (dB, the last one, while the compressor
//! works), the compressor's and the limiter's largest gain reduction since the last frame (dB), the gate's lowest gain
//! (dB), then the transfer curve's parameters (THRESH, RATIO, the knee's width in dB, GAIN, CEIL, SAT in dB), and the
//! gain reduction envelope: the largest reduction of each of the last 16 short frames of 256 samples, oldest first.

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
/// A switch that changes the latency crossfades over this long (ms)
const FADE_MS: f64 = 10.0;
/// What a new chain is primed with beyond its own latency (samples): the oversampler's and the estimator's
/// histories and the gate's, so its first output is a steady one
const PRIME_EXTRA: usize = OS_DELAY + TP_DELAY + 32;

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

/// Which estimator and which saturator a chain runs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Config {
    tp: bool,
    sat: bool,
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

/// The look-ahead, estimator, gate and saturator in one configuration. Its delay is its latency: the look-ahead, the
/// estimator's (when the true peak is on) and the oversampler's (when the saturator is on).
#[derive(Clone, Debug)]
struct Chain {
    cfg: Config,
    brick: Brick,
    tp: [TruePeak; 2],
    gate: Gate,
    gate_peak: Extreme,
    gate_hist: [f64; TP_DELAY + 1],
    gate_pos: usize,
    os: [Os4; 2],
}

/// What a chain gives for one sample
#[derive(Clone, Copy)]
struct Step {
    out: [f32; 2],
    lim_db: f64,
    gate_db: f64,
}

impl Chain {
    fn new(max_d: usize, max_h: usize, rate: f64) -> Self {
        let win = samples(GATE_HOLD_MS, rate).max(1);
        let mut gate_peak = Extreme::new(win);
        gate_peak.window = win as u64;
        Self {
            cfg: Config { tp: false, sat: false },
            brick: Brick::new(max_d, max_h, rate),
            tp: [TruePeak::new(), TruePeak::new()],
            gate: Gate::new(),
            gate_peak,
            gate_hist: [1.0; TP_DELAY + 1],
            gate_pos: 0,
            os: [Os4::new(), Os4::new()],
        }
    }

    /// Takes the configuration (the estimator's delay); the state is cleared by [`Chain::clear`]
    fn configure(&mut self, cfg: Config) {
        self.cfg = cfg;
        self.brick.set_estimator(if cfg.tp { TP_DELAY } else { 0 });
    }

    fn clear(&mut self) {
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
    }

    /// The settings of the piece (the look-ahead and the ceiling, which the estimator and the gate read)
    fn set(&mut self, set: &Set) {
        self.brick.set(set.d, set.h, set.lim_rel, set.lim_curve, set.ceil);
    }

    /// The latency the chain adds, samples
    fn latency(&self) -> usize {
        self.brick.latency() + if self.cfg.sat { OS_DELAY } else { 0 }
    }

    #[inline]
    fn process(&mut self, y: [f32; 2], set: &Set) -> Step {
        let peak = if self.cfg.tp {
            let mut p = 0.0f64;
            for ch in 0..2 {
                p = p.max(self.tp[ch].push(f64::from(y[ch]), false));
            }
            p
        } else {
            f64::from(y[0].abs().max(y[1].abs()))
        };
        let (delayed, lim) = self.brick.step(y, peak);
        let lim_db = if lim < 1.0 { -to_db(lim) } else { 0.0 };
        // the gate: its state from the held peak of the input, and the gain of a sample applied when the sample
        // leaves the limiter (the estimator's delay later)
        let held = -self.gate_peak.push_min(-f64::from(y[0].abs().max(y[1].abs())));
        let gg = if set.gate_on {
            self.gate.step(to_db(held), set.gate_thr, set.gate_floor, set.gate_rel, set.ramp)
        } else {
            1.0
        };
        let len = self.gate_hist.len();
        self.gate_hist[self.gate_pos] = gg;
        self.gate_pos = (self.gate_pos + 1) % len;
        let e = if self.cfg.tp { TP_DELAY } else { 0 };
        let gate_out = self.gate_hist[(self.gate_pos + len - 1 - e) % len];
        let gate_db = if set.gate_on { to_db(gate_out) } else { 0.0 };
        let g = (lim * gate_out) as f32;
        let c = set.ceil as f32;
        let out = [(delayed[0] * g).clamp(-c, c), (delayed[1] * g).clamp(-c, c)];
        // the saturator, when the configuration has it: its threshold is the knob's (a passthrough when the knob has
        // moved to 0 dB, so the latency stays the configuration's)
        let out = if self.cfg.sat {
            let t = set.sat.unwrap_or(1.0);
            [self.os[0].run(out[0], Some(t)), self.os[1].run(out[1], Some(t))]
        } else {
            out
        };
        Step { out, lim_db, gate_db }
    }
}

/// Everything the unit keeps between samples (swapped as a whole when it adopts the sound of its predecessor)
#[derive(Clone, Debug)]
struct State {
    rms: [Window; 2],
    comp: Cascade,
    chains: [Chain; 2],
    /// The chain that makes the sound, and the one a fade is taking over to (while one runs)
    active: usize,
    fade: Option<usize>,
    fade_pos: usize,
    fade_len: usize,
    /// The recent input, a ring: what a new chain is primed with
    hist: Vec<[f32; 2]>,
    hp: usize,
    /// The latency reported (the fade's target, from its start)
    lat_now: usize,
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
    /// The settings in force, for the display
    shown: [f32; 6],
}

impl State {
    fn new(rate: f64) -> Self {
        let max_d = samples(MAX_ATT_MS, rate);
        let max_h = samples(MAX_SUS_MS, rate);
        let max_rms = max_h.max(1);
        let hist_len = max_d + TP_DELAY + OS_DELAY + PRIME_EXTRA + 1;
        Self {
            rms: [Window::new(max_rms, 0.0), Window::new(max_rms, 0.0)],
            comp: Cascade::curve(1, 0.0, 0.0, rate),
            chains: [Chain::new(max_d, max_h, rate), Chain::new(max_d, max_h, rate)],
            active: 0,
            fade: None,
            fade_pos: 0,
            fade_len: samples(FADE_MS, rate).max(1),
            hist: vec![[0.0; 2]; hist_len],
            hp: 0,
            lat_now: 0,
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
        for c in &mut self.chains {
            c.clear();
        }
        self.fade = None;
        self.fade_pos = 0;
        self.hist.fill([0.0; 2]);
        self.hp = 0;
        self.env = [0.0; ENVELOPE];
        self.env_pos = 0;
        self.env_acc = 0.0;
        self.env_n = 0;
    }
}

impl Limiter {
    fn new(knobs: Knobs<19>, rate: f64) -> Self {
        let mut l = Self { knobs, rate, st: State::new(rate), shown: [0.0; 6] };
        // the first configuration is the knobs': no fade at the start
        let set = l.settings();
        let cfg = Config { tp: set.tp, sat: set.sat.is_some() };
        let c = &mut l.st.chains[0];
        c.configure(cfg);
        c.clear();
        c.set(&set);
        l.st.lat_now = l.st.chains[0].latency();
        l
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
        let target = Config { tp: set.tp, sat: set.sat.is_some() };
        let hl = self.st.hist.len();
        for w in &mut self.st.rms {
            w.set_len(set.comp_win);
        }
        self.st.comp.set_curve(set.comp_curve, set.comp_att, set.comp_rel, rate);
        self.st.chains[0].set(&set);
        self.st.chains[1].set(&set);
        // a switch that changes the chain starts a fade: the other chain takes the new configuration, primed with the
        // recent input so that it is steady when the fade reaches it
        if self.st.fade.is_none() && target != self.st.chains[self.st.active].cfg {
            let next = 1 - self.st.active;
            let c = &mut self.st.chains[next];
            c.configure(target);
            c.clear();
            c.set(&set);
            let k = c.latency() + PRIME_EXTRA;
            for j in 0..k {
                let idx = (self.st.hp + hl - k + j) % hl;
                let v = self.st.hist[idx];
                self.st.chains[next].process(v, &set);
            }
            self.st.fade = Some(next);
            self.st.fade_pos = 0;
        }
        self.st.lat_now = match self.st.fade {
            Some(next) => self.st.chains[next].latency(),
            None => self.st.chains[self.st.active].latency(),
        };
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
            self.st.hist[self.st.hp] = y;
            self.st.hp = (self.st.hp + 1) % hl;
            let a = self.st.chains[self.st.active].process(y, &set);
            let out = match self.st.fade {
                None => a.out,
                Some(next) => {
                    let b = self.st.chains[next].process(y, &set);
                    let w = 0.5
                        - 0.5 * (std::f64::consts::PI * self.st.fade_pos as f64 / self.st.fade_len as f64).cos();
                    let w = w as f32;
                    self.st.fade_pos += 1;
                    if self.st.fade_pos >= self.st.fade_len {
                        self.st.active = next;
                        self.st.fade = None;
                        self.st.fade_pos = 0;
                    }
                    [(1.0 - w) * a.out[0] + w * b.out[0], (1.0 - w) * a.out[1] + w * b.out[1]]
                }
            };
            self.st.lim_gr = self.st.lim_gr.max(a.lim_db);
            if set.gate_on {
                self.st.gate_min = self.st.gate_min.min(a.gate_db);
            }
            for ch in 0..2 {
                self.st.out_peak[ch] = self.st.out_peak[ch].max(out[ch].abs());
            }
            *frame = out;
            // the gain reduction envelope: the largest total reduction of the short frame
            let total = (gr_now + a.lim_db.max(0.0)) as f32;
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
        self.st.lat_now as u32
    }

    fn reset(&mut self) {
        self.st.clear();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.rate != self.rate {
            return false;
        }
        std::mem::swap(&mut self.st, &mut old.st);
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
