//! Juicy Compressor: a compressor with a fixed look-ahead limiter at 0 dBFS, the functionality of a fruity compressor
//! re-implemented under our own name (behaviour from docs/juicy-research.md, section 1.2 and 2.3 to 4, 3.4, 3.5; no
//! manufacturer code, text or artwork).
//!
//! Flow: `in -> compressor -> GAIN -> fixed limiter -> out`, stereo-linked. The detector is the linked peak of the
//! sidechain when one is routed to the unit, else of the signal. Eight types: Hard, Medium (6 dB knee), Vintage (7 dB
//! knee, the ratio eases beyond 10 dB over the threshold) and Soft (15 dB knee), each with a `r` variant that holds
//! the release by the TCR law (two envelopes, the larger reduction). The limiter always clamps to 0 dBFS with a
//! look-ahead of 1.45 ms (the latency reported), 50 ms release.
//!
//! The fixed limiter's `truePeak` switch (field, `off` or `on`; off by default): off, the sample peak is clamped at 0
//! dBFS (section 3.4 of the spec); on, the 4x true peak is held at 0 dBTP, and the unit reports the estimator's 24
//! samples of latency too.
//!
//! State, version 2: `thresh` (-60..0 dB, 0), `ratio` (0.4..30, 4), `attack` (0..400 ms, 5), `release` (1..4000 ms,
//! 200), `gain` (-30..30 dB, 0), field `type` (`hard`, `hardr`, `medium`, `mediumr`, `vintage`, `vintager`, `soft`,
//! `softr`; `hard`), field `truePeak` (`off`; version 1 had no switch and is upgraded to `off`). The window's live frame: 16 little-endian `f32`s: the input peaks of each side (linear, since the
//! last frame), the output peaks, the compressor's and the limiter's largest gain reduction since the last frame
//! (dB), the threshold, the ratio, the knee's width (dB), the gain (dB), and the type's index.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, sidechain_ports};
use crate::juicy_core::{Brick, Cascade, Q90, Static, TP_DELAY, TruePeak, from_db, samples, to_db};

pub const ID: &str = "juicy-compressor";

const KEYS: [&str; 5] = ["thresh", "ratio", "attack", "release", "gain"];
const TH: usize = 0;
const RATIO: usize = 1;
const ATT: usize = 2;
const REL: usize = 3;
const GAIN: usize = 4;

/// The window's live frame: 16 floats
const VALUES: usize = 16;
pub const DISPLAY_BYTES: usize = VALUES * 4;

/// The fixed limiter: its look-ahead in ms, its release in seconds
const LIMIT_MS: f64 = 1.45;
const LIMIT_RELEASE: f64 = 0.050;

/// The types, in the choice's order
const TRUE_PEAK_KEYS: [&str; 2] = ["off", "on"];

const TYPES: [&str; 8] = ["hard", "hardr", "medium", "mediumr", "vintage", "vintager", "soft", "softr"];

/// The knee width of a type (dB), whether it is the Vintage curve, and its TCR law
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tcr {
    /// The plain envelope: one attack, one release
    Off,
    /// The normal TCR: a fast release of a quarter of the release, a slow charge of 300 ms, the slow release twice
    Normal,
    /// The Vintage TCR: a fast release of half the release, a slow charge of 100 ms, the slow release four times
    Vintage,
}

#[derive(Clone, Copy, Debug)]
struct Kind {
    width: f64,
    vintage: bool,
    tcr: Tcr,
}

fn kind(index: usize) -> Kind {
    let t = TYPES[index.min(TYPES.len() - 1)];
    let base = t.trim_end_matches('r');
    let (width, vintage) = match base {
        "medium" => (6.0, false),
        "vintage" => (7.0, true),
        "soft" => (15.0, false),
        _ => (0.0, false),
    };
    let tcr = match (t.ends_with('r'), vintage) {
        (false, _) => Tcr::Off,
        (true, true) => Tcr::Vintage,
        (true, false) => Tcr::Normal,
    };
    Kind { width, vintage, tcr }
}

fn true_peak_from_key(key: &str) -> Option<bool> {
    match key {
        "off" => Some(false),
        "on" => Some(true),
        _ => None,
    }
}

fn upgrade_1(state: Value) -> Result<Value> {
    if state.get("truePeak").is_none() {
        return Ok(state.with("truePeak", Value::text("off")));
    }
    Ok(state)
}

fn type_from_key(key: &str) -> Option<usize> {
    TYPES.iter().position(|t| *t == key)
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.juicy-compressor.name",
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
        NodeSchema::new("plugin:juicy-compressor", 2)
            .param(ParamSpec::new(KEYS[TH], -60.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[RATIO], 0.4, 30.0, 4.0).scale(Scale::Log).unit(":1"))
            .param(ParamSpec::new(KEYS[ATT], 0.0, 400.0, 5.0).unit("ms"))
            .param(ParamSpec::new(KEYS[REL], 1.0, 4000.0, 200.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new(KEYS[GAIN], -30.0, 30.0, 0.0).unit("dB"))
            .field(FieldSpec::choice("type", &TYPES, "hard"))
            .field(FieldSpec::choice("truePeak", &TRUE_PEAK_KEYS, "off"))
            .upgrade(1, upgrade_1),
    ]
}

/// Everything the unit keeps between samples
#[derive(Clone, Debug)]
struct State {
    /// The true-peak estimator of the fixed limiter (used while the switch is on)
    tp: [TruePeak; 2],
    /// The compressor's envelope: one stage (plain), or the fast and the slow of a TCR type
    plain: Cascade,
    fast: Cascade,
    slow: Cascade,
    limit: Brick,
    // the meters since the last frame
    in_peak: [f32; 2],
    out_peak: [f32; 2],
    comp_gr: f64,
    lim_gr: f64,
}

struct Compressor {
    knobs: Knobs<5>,
    /// The type's index in [`TYPES`], and what it means
    index: usize,
    kind: Kind,
    rate: f64,
    st: State,
    /// The latency of the fixed limiter (samples)
    latency: usize,
    /// The threshold, ratio, knee and gain in force (the display's)
    shown: [f32; 4],
    /// Whether the fixed limiter holds the true peak (a build-time choice: a change rebuilds the unit)
    true_peak: bool,
}

impl State {
    fn new(rate: f64, true_peak: bool) -> Self {
        let d = samples(LIMIT_MS, rate).max(1);
        let mut limit = Brick::new(d, 0, rate);
        limit.set_estimator(if true_peak { TP_DELAY } else { 0 });
        limit.set(d, 0, LIMIT_RELEASE, 1, 1.0);
        Self {
            tp: [TruePeak::new(), TruePeak::new()],
            plain: Cascade::curve(1, 0.0, 0.0, rate),
            fast: Cascade::tau(0.0, 0.0, rate),
            slow: Cascade::tau(0.0, 0.0, rate),
            limit,
            in_peak: [0.0; 2],
            out_peak: [0.0; 2],
            comp_gr: 0.0,
            lim_gr: 0.0,
        }
    }

    fn clear(&mut self) {
        self.tp.iter_mut().for_each(TruePeak::clear);
        self.plain.reset();
        self.fast.reset();
        self.slow.reset();
        self.limit.clear();
    }
}

impl Compressor {
    fn new(knobs: Knobs<5>, index: usize, rate: f64, true_peak: bool) -> Self {
        let st = State::new(rate, true_peak);
        let latency = st.limit.latency();
        Self { knobs, index, kind: kind(index), rate, st, latency, shown: [0.0; 4], true_peak }
    }

    fn run(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let k = &self.knobs;
        let rate = self.rate;
        let kind = self.kind;
        let thresh = f64::from(k.get(TH)).clamp(-60.0, 0.0);
        let r = f64::from(k.get(RATIO)).clamp(0.4, 30.0);
        let s = 1.0 - 1.0 / r;
        let stat = Static { thresh, s, width: kind.width, vintage: kind.vintage };
        let attack = f64::from(k.get(ATT)).clamp(0.0, 400.0) * 0.001;
        let q1 = Q90[0];
        let release = f64::from(k.get(REL)).clamp(1.0, 4000.0) * 0.001;
        let gain = from_db(f64::from(k.get(GAIN)).clamp(-30.0, 30.0)) as f32;
        match kind.tcr {
            Tcr::Off => self.st.plain.set_curve(1, attack, release, rate),
            // (the TCR releases are dialled as 90 % settling times, as the CURVE's are: a time constant is that over
            // the first quantile; the charges are time constants of 300 ms and 100 ms)
            Tcr::Normal => {
                self.st.fast.set_tau(attack / q1, release / 4.0 / q1, rate);
                self.st.slow.set_tau(0.300, release * 2.0 / q1, rate);
            }
            Tcr::Vintage => {
                self.st.fast.set_tau(attack / q1, release / 2.0 / q1, rate);
                self.st.slow.set_tau(0.100, release * 4.0 / q1, rate);
            }
        }
        self.shown = [thresh as f32, r as f32, kind.width as f32, to_db(f64::from(gain)) as f32];
        for (i, frame) in frames.iter_mut().enumerate() {
            let x = *frame;
            let kf = key.map_or(x, |kk| kk[i]);
            let level = to_db(f64::from(kf[0].abs().max(kf[1].abs())));
            let target = stat.gr(level);
            let gr = match kind.tcr {
                Tcr::Off => self.st.plain.step(target),
                _ => self.st.fast.step(target).max(self.st.slow.step(target)),
            };
            self.st.comp_gr = self.st.comp_gr.max(gr);
            let g = (from_db(-gr) as f32) * gain;
            let y = [x[0] * g, x[1] * g];
            for ch in 0..2 {
                self.st.in_peak[ch] = self.st.in_peak[ch].max(x[ch].abs());
            }
            let peak = if self.true_peak {
                let mut p = 0.0f64;
                for ch in 0..2 {
                    p = p.max(self.st.tp[ch].push(f64::from(y[ch]), false));
                }
                p
            } else {
                f64::from(y[0].abs().max(y[1].abs()))
            };
            let (delayed, lim) = self.st.limit.step(y, peak);
            self.st.lim_gr = self.st.lim_gr.max(-to_db(lim));
            let out = [(delayed[0] * lim as f32).clamp(-1.0, 1.0), (delayed[1] * lim as f32).clamp(-1.0, 1.0)];
            for ch in 0..2 {
                self.st.out_peak[ch] = self.st.out_peak[ch].max(out[ch].abs());
            }
            *frame = out;
        }
    }
}

impl Effect for Compressor {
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
        self.latency as u32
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
        let s = &mut self.st;
        let mut v = [0.0f32; VALUES];
        v[0] = s.in_peak[0];
        v[1] = s.in_peak[1];
        v[2] = s.out_peak[0];
        v[3] = s.out_peak[1];
        v[4] = s.comp_gr as f32;
        v[5] = s.lim_gr as f32;
        v[6..10].copy_from_slice(&self.shown);
        v[10] = self.index as f32;
        s.in_peak = [0.0; 2];
        s.out_peak = [0.0; 2];
        s.comp_gr = 0.0;
        s.lim_gr = 0.0;
        frame.fill(0);
        for (chunk, x) in frame.chunks_exact_mut(4).zip(v) {
            chunk.copy_from_slice(&x.to_le_bytes());
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let index = StateView::new(state).choice("type", type_from_key)?;
    let true_peak = StateView::new(state).choice("truePeak", true_peak_from_key)?;
    let rate = f64::from(cx.spec.sample_rate);
    EffectProcessor::build(cx, || Ok(Compressor::new(knobs, index, rate, true_peak)))
}
