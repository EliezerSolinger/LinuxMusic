//! The CLAP parameters: every field of the channel strip's settings (`StripSettings`), with the ranges and defaults
//! the mixer's own panel uses (`crates/lm-gui/src/pages/mixing/ssl.rs`) and the DSP's defaults (`Default` impls).
//! Choices (drive, compressor model, speed, gate mode, EQ series) are stepped parameters whose index follows the
//! DSP's `DISPLAY_ORDER`. Booleans are 0 or 1.

use lm_dsp::channel_strip::StripSettings;
use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, GateMode, GateSettings};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::ssl_eq::{EqSettings, Series};

/// Every parameter of the strip, in the order of their ids
pub const PARAM_COUNT: usize = 40;

/// Ids (= indices into [`PARAMS`])
pub mod id {
    // strip (12)
    pub const GAIN: usize = 0;
    pub const DRIVE: usize = 1;
    pub const PAD: usize = 2;
    pub const REALISTIC: usize = 3;
    pub const HIGH_PASS: usize = 4;
    pub const HIGH_PASS_IN: usize = 5;
    pub const LOW_PASS: usize = 6;
    pub const LOW_PASS_IN: usize = 7;
    pub const MONO_BASS: usize = 8;
    pub const MONO_BASS_FREQUENCY: usize = 9;
    pub const PRE_EQ: usize = 10;
    pub const SPLIT: usize = 11;
    // compressor (6)
    pub const COMP_MODEL: usize = 12;
    pub const COMP_AMOUNT: usize = 13;
    pub const COMP_RATIO: usize = 14;
    pub const COMP_SPEED: usize = 15;
    pub const COMP_RELEASE: usize = 16;
    pub const COMP_FAST: usize = 17;
    // gate (6)
    pub const GATE_THRESHOLD: usize = 18;
    pub const GATE_RANGE: usize = 19;
    pub const GATE_MODE: usize = 20;
    pub const GATE_RELEASE: usize = 21;
    pub const GATE_FAST: usize = 22;
    pub const GATE_EXPANDER: usize = 23;
    // eq (16)
    pub const EQ_ON: usize = 24;
    pub const EQ_SERIES: usize = 25;
    pub const HF_GAIN: usize = 26;
    pub const HF_FREQUENCY: usize = 27;
    pub const HF_BELL: usize = 28;
    pub const HMF_GAIN: usize = 29;
    pub const HMF_FREQUENCY: usize = 30;
    pub const HMF_Q: usize = 31;
    pub const HMF_X3: usize = 32;
    pub const LMF_GAIN: usize = 33;
    pub const LMF_FREQUENCY: usize = 34;
    pub const LMF_Q: usize = 35;
    pub const LMF_DIV3: usize = 36;
    pub const LF_GAIN: usize = 37;
    pub const LF_FREQUENCY: usize = 38;
    pub const LF_BELL: usize = 39;
}

/// What a parameter holds
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Float,
    Bool,
    /// Stepped: the index into these names
    Choice(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    pub name: &'static str,
    pub module: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: &'static str,
    pub kind: Kind,
}

/// The drive models, in `GainModel::DISPLAY_ORDER`
pub const DRIVE_NAMES: [&str; 9] = [
    "Flat",
    "4558 op-amp",
    "TL072 op-amp",
    "5534 op-amp",
    "12AX7 tube",
    "12AX7 vintage tube",
    "12AX7 hot tube",
    "12AT7 tube",
    "12AU7 tube",
];
/// The compressor models, in `CompressorModel::DISPLAY_ORDER`
pub const COMP_MODEL_NAMES: [&str; 9] = [
    "SSL",
    "API 2500",
    "dbx 160",
    "UREI 1176",
    "LA-2A",
    "Fairchild 670",
    "Gates Sta-Level",
    "Altec 436",
    "RCA BA-6A",
];
pub const SPEED_NAMES: [&str; 3] = ["Fast", "Norm", "Slow"];
/// The gate modes, in `GateMode::DISPLAY_ORDER`
pub const GATE_MODE_NAMES: [&str; 9] = ["Std", "Kick", "Snare", "Toms", "Vox", "Guitar", "Bass", "Noise", "Expander"];
pub const SERIES_NAMES: [&str; 2] = ["G", "E"];

const fn float(name: &'static str, module: &'static str, min: f64, max: f64, default: f64, unit: &'static str) -> ParamDef {
    ParamDef { name, module, min, max, default, unit, kind: Kind::Float }
}
const fn boolean(name: &'static str, module: &'static str, default: f64) -> ParamDef {
    ParamDef { name, module, min: 0.0, max: 1.0, default, unit: "", kind: Kind::Bool }
}
const fn choice(name: &'static str, module: &'static str, names: &'static [&'static str], default: f64) -> ParamDef {
    ParamDef { name, module, min: 0.0, max: (names.len() - 1) as f64, default, unit: "", kind: Kind::Choice(names) }
}

const INPUT: &str = "Strip/Input";
const FILTERS: &str = "Strip/Filters";
const ROUTING: &str = "Strip/Routing";
const COMP: &str = "Strip/Compressor";
const GATE: &str = "Strip/Gate";
const EQ: &str = "Strip/EQ";
// the EQ's gain range: the G series' (the E's is +-15 dB, the DSP clamps it)
const EQ_DB: f64 = 18.0;

/// The parameters, by id. Ranges and defaults are the mixer panel's and the DSP's
pub const PARAMS: [ParamDef; PARAM_COUNT] = [
    float("GAIN", INPUT, 0.0, 1.0, 0.25, ""),
    choice("DRIVE", INPUT, &DRIVE_NAMES, 1.0),
    boolean("PAD -20 dB", INPUT, 0.0),
    boolean("REALISTIC", INPUT, 0.0),
    float("HPF", FILTERS, 16.0, 350.0, 16.0, "Hz"),
    boolean("HPF IN", FILTERS, 0.0),
    float("LPF", FILTERS, 3000.0, 22000.0, 22000.0, "Hz"),
    boolean("LPF IN", FILTERS, 0.0),
    float("MONO BASS", FILTERS, 0.0, 100.0, 0.0, "%"),
    float("MONO BASS FREQ", FILTERS, 20.0, 500.0, 120.0, "Hz"),
    boolean("PRE EQ", ROUTING, 0.0),
    boolean("SPLIT", ROUTING, 0.0),
    choice("COMP MODEL", COMP, &COMP_MODEL_NAMES, 0.0),
    float("COMP THRESHOLD", COMP, 0.0, 1.0, 0.0, ""),
    float("COMP RATIO", COMP, 0.0, 1.0, 0.0, ""),
    choice("COMP SPEED", COMP, &SPEED_NAMES, 1.0),
    float("COMP RELEASE", COMP, 0.0, 1.0, 0.5, ""),
    boolean("COMP FAST ATT", COMP, 0.0),
    float("GATE THRESHOLD", GATE, -30.0, 10.0, -10.0, "dB"),
    float("GATE RANGE", GATE, 0.0, 40.0, 0.0, "dB"),
    choice("GATE MODE", GATE, &GATE_MODE_NAMES, 0.0),
    float("GATE RELEASE", GATE, 0.1, 4.0, 0.3, "s"),
    boolean("GATE FAST ATT", GATE, 0.0),
    boolean("GATE EXPANDER", GATE, 0.0),
    boolean("EQ IN", EQ, 1.0),
    choice("EQ SERIES", EQ, &SERIES_NAMES, 0.0),
    float("HF GAIN", EQ, -EQ_DB, EQ_DB, 0.0, "dB"),
    float("HF FREQ", EQ, 1500.0, 16000.0, 8000.0, "Hz"),
    boolean("HF BELL", EQ, 0.0),
    float("HMF GAIN", EQ, -EQ_DB, EQ_DB, 0.0, "dB"),
    float("HMF FREQ", EQ, 600.0, 7000.0, 3000.0, "Hz"),
    float("HMF Q", EQ, 0.5, 2.5, 1.0, ""),
    boolean("HMF X3", EQ, 0.0),
    float("LMF GAIN", EQ, -EQ_DB, EQ_DB, 0.0, "dB"),
    float("LMF FREQ", EQ, 200.0, 2500.0, 1000.0, "Hz"),
    float("LMF Q", EQ, 0.5, 2.5, 1.0, ""),
    boolean("LMF /3", EQ, 0.0),
    float("LF GAIN", EQ, -EQ_DB, EQ_DB, 0.0, "dB"),
    float("LF FREQ", EQ, 30.0, 450.0, 100.0, "Hz"),
    boolean("LF BELL", EQ, 0.0),
];

/// Clamps a value into its parameter's range; booleans and choices become whole numbers
pub fn normalize(id: usize, value: f64) -> f64 {
    let def = &PARAMS[id];
    match def.kind {
        Kind::Float => value.clamp(def.min, def.max),
        Kind::Bool => {
            if value >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        Kind::Choice(_) => value.round().clamp(def.min, def.max),
    }
}

/// The settings the parameter values mean (all values already normalized)
pub fn settings(v: &[f64; PARAM_COUNT]) -> StripSettings {
    let f = |i: usize| v[i] as f32;
    let b = |i: usize| v[i] >= 0.5;
    let k = |i: usize, n: usize| (v[i].round().max(0.0) as usize).min(n - 1);
    StripSettings {
        gain: f(id::GAIN),
        drive: GainModel::DISPLAY_ORDER[k(id::DRIVE, 9)],
        pad: b(id::PAD),
        realistic: b(id::REALISTIC),
        high_pass: f(id::HIGH_PASS),
        high_pass_in: b(id::HIGH_PASS_IN),
        low_pass: f(id::LOW_PASS),
        low_pass_in: b(id::LOW_PASS_IN),
        mono_bass: f(id::MONO_BASS),
        mono_bass_frequency: f(id::MONO_BASS_FREQUENCY),
        pre_eq: b(id::PRE_EQ),
        split: b(id::SPLIT),
        compressor: CompressorSettings {
            model: CompressorModel::DISPLAY_ORDER[k(id::COMP_MODEL, 9)],
            amount: f(id::COMP_AMOUNT),
            ratio: f(id::COMP_RATIO),
            speed: [CompressorSpeed::Fast, CompressorSpeed::Norm, CompressorSpeed::Slow][k(id::COMP_SPEED, 3)],
            release: f(id::COMP_RELEASE),
            fast: b(id::COMP_FAST),
        },
        gate: GateSettings {
            threshold: f(id::GATE_THRESHOLD),
            range: f(id::GATE_RANGE),
            mode: GateMode::DISPLAY_ORDER[k(id::GATE_MODE, 9)],
            release: f(id::GATE_RELEASE),
            fast: b(id::GATE_FAST),
            expander: b(id::GATE_EXPANDER),
        },
        eq: EqSettings {
            on: b(id::EQ_ON),
            series: if k(id::EQ_SERIES, 2) == 0 { Series::G } else { Series::E },
            hf: (f(id::HF_GAIN), f(id::HF_FREQUENCY), b(id::HF_BELL)),
            hmf: (f(id::HMF_GAIN), f(id::HMF_FREQUENCY), f(id::HMF_Q), b(id::HMF_X3)),
            lmf: (f(id::LMF_GAIN), f(id::LMF_FREQUENCY), f(id::LMF_Q), b(id::LMF_DIV3)),
            lf: (f(id::LF_GAIN), f(id::LF_FREQUENCY), b(id::LF_BELL)),
        },
    }
}

/// The default values of every parameter
pub fn defaults() -> [f64; PARAM_COUNT] {
    std::array::from_fn(|i| PARAMS[i].default)
}

/// The text a value shows in the host
pub fn value_text(id: usize, value: f64) -> String {
    let def = &PARAMS[id];
    match def.kind {
        Kind::Float => {
            let digits = if def.unit == "Hz" { 0 } else { 2 };
            format!("{value:.digits$}{}", def.unit)
        }
        Kind::Bool => (if value >= 0.5 { "on" } else { "off" }).to_string(),
        Kind::Choice(names) => names[(value.round().max(0.0) as usize).min(names.len() - 1)].to_string(),
    }
}

/// The value a text means (the host's typing): a number with or without its unit, or a choice's or a bool's name
pub fn text_value(id: usize, text: &str) -> Option<f64> {
    let def = &PARAMS[id];
    let t = text.trim();
    match def.kind {
        Kind::Float => {
            let t = t.strip_suffix(def.unit).unwrap_or(t).trim();
            t.parse::<f64>().ok().map(|v| normalize(id, v))
        }
        Kind::Bool => match t.to_ascii_lowercase().as_str() {
            "on" | "1" | "true" => Some(1.0),
            "off" | "0" | "false" => Some(0.0),
            _ => None,
        },
        Kind::Choice(names) => {
            if let Some(i) = names.iter().position(|n| n.eq_ignore_ascii_case(t)) {
                return Some(i as f64);
            }
            t.parse::<f64>().ok().map(|v| normalize(id, v))
        }
    }
}
