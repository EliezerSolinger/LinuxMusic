//! Calf Equalizer 12 Band: a high-pass and a low-pass (12, 24 or 36 dB/oct), a low shelf, a high shelf and eight peaking
//! bands, each filter with a switch to work on both sides, the left, the right, or the mid or the side of the pair.
//! Ported from Calf's `equalizer12band` (`modules_filter.cpp`, the N-band module with its high- and low-pass; the
//! parameters of `metadata.cpp`); the algorithm is the generic core's (`equalizer.rs`), this file is the 12-band layout.
//!
//! The eleven filters are the high-pass, the low-pass, the low shelf, the high shelf and the eight peaks (`p1`...`p8`,
//! centred by default at 60, 120, 250, 500, 1000, 2000, 4000 and 8000 Hz). Every filter's switch is a choice field
//! (`hp_active`, `lp_active`, `ls_active`, `hs_active`, `p1_active`...`p8_active`: off, on, left, right, mid, side);
//! the slopes of the high- and low-pass are the choice fields `hp_mode` and `lp_mode`.
//! The parameters, with Calf's names, units and defaults: `level_in`, `level_out` (linear gains, 1/64 to 64, shown in
//! dB by the face), `hp_freq`, `hp_q`, `lp_freq`, `lp_q`, `ls_level`, `ls_freq`, `ls_q`, `hs_level`, `hs_freq`, `hs_q`,
//! and for each band `pN_level`, `pN_freq`, `pN_q`; then the display controls `individuals`, `zoom` and `analyzer`
//! (with the choice `analyzer_mode`), which the face's curve uses and which change no sample.
//!
//! Calf's Bypass is not ported (the rack bypasses). The live frame is eight little-endian `f32`s: the peaks of in L,
//! in R, out L and out R (linear), then their clip lights (0 or 1), in the same order. Calf's equalizer reports no
//! latency, and neither does this port.
//!
//! Calf's copyright (the source file, `modules_filter.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::equalizer::{ACTIVE_KEYS, Equalizer, ROLLOFF_KEYS, Switches, at};
use crate::effect::{EffectProcessor, Knobs, no_ports};

pub const ID: &str = "calf-equalizer12band";

/// Eight peaking bands and the high- and low-pass: the layout of [`at`] for this unit
const BANDS: usize = 8;
const LPHP: bool = true;
const N: usize = at::count(BANDS, LPHP);

/// The analyzer's modes (Calf's `eq_analyzer_mode_names`), in its order
const ANALYZER_KEYS: [&str; 3] = ["input", "output", "difference"];

/// The knobs, in the order of the layout of [`at`]: the shared parts, the `pN` bands and the high- and low-pass
const KEYS: [&str; N] = [
    "level_in",
    "level_out",
    "zoom",
    "individuals",
    "analyzer",
    "ls_level",
    "ls_freq",
    "ls_q",
    "hs_level",
    "hs_freq",
    "hs_q",
    "p1_level",
    "p1_freq",
    "p1_q",
    "p2_level",
    "p2_freq",
    "p2_q",
    "p3_level",
    "p3_freq",
    "p3_q",
    "p4_level",
    "p4_freq",
    "p4_q",
    "p5_level",
    "p5_freq",
    "p5_q",
    "p6_level",
    "p6_freq",
    "p6_q",
    "p7_level",
    "p7_freq",
    "p7_q",
    "p8_level",
    "p8_freq",
    "p8_q",
    "hp_freq",
    "hp_q",
    "lp_freq",
    "lp_q",
];

/// The choice fields' keys of the peaking bands' switches
const BAND_ACTIVE: [&str; BANDS] =
    ["p1_active", "p2_active", "p3_active", "p4_active", "p5_active", "p6_active", "p7_active", "p8_active"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-equalizer12band.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // The input and output gains (64 each) and the peaks and shelves (64 each, at most a few of them at once) with the
    // high Q of a dip or a peak: the sum of the gains in a band can be a few hundred times the input. The contract
    // suite's sweep stays well under this
    tests: TestHints { max_level: 64.0 * 64.0 * 64.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let gain = |key: &'static str, def: f64| ParamSpec::new(key, 0.015_625, 64.0, def).scale(Scale::Log);
    let freq = |key: &'static str, def: f64| ParamSpec::new(key, 10.0, 20_000.0, def).scale(Scale::Log).unit("Hz");
    let q = |key: &'static str, def: f64| ParamSpec::new(key, 0.1, 10.0, def).scale(Scale::Log);
    let band_q = |key: &'static str| ParamSpec::new(key, 0.1, 100.0, 1.0).scale(Scale::Log);
    let switch = |key: &'static str| ParamSpec::new(key, 0.0, 1.0, 0.0).scale(Scale::Stepped);
    let band_keys: [(&'static str, &'static str, &'static str, f64); BANDS] = [
        ("p1_level", "p1_freq", "p1_q", 60.0),
        ("p2_level", "p2_freq", "p2_q", 120.0),
        ("p3_level", "p3_freq", "p3_q", 250.0),
        ("p4_level", "p4_freq", "p4_q", 500.0),
        ("p5_level", "p5_freq", "p5_q", 1_000.0),
        ("p6_level", "p6_freq", "p6_q", 2_000.0),
        ("p7_level", "p7_freq", "p7_q", 4_000.0),
        ("p8_level", "p8_freq", "p8_q", 8_000.0),
    ];

    let mut schema = NodeSchema::new("plugin:calf-equalizer12band", 1)
        .param(gain(KEYS[at::LEVEL_IN], 1.0))
        .param(gain(KEYS[at::LEVEL_OUT], 1.0))
        .param(ParamSpec::new(KEYS[at::ZOOM], 0.0625, 1.0, 0.25).scale(Scale::Log))
        .param(ParamSpec::new(KEYS[at::INDIVIDUALS], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(switch(KEYS[at::ANALYZER]))
        .param(gain(KEYS[at::LS_LEVEL], 1.0))
        .param(freq(KEYS[at::LS_FREQ], 100.0))
        .param(q(KEYS[at::LS_Q], 0.707))
        .param(gain(KEYS[at::HS_LEVEL], 1.0))
        .param(freq(KEYS[at::HS_FREQ], 5_000.0))
        .param(q(KEYS[at::HS_Q], 0.707));
    for (level, f, bq, default) in band_keys {
        schema = schema.param(gain(level, 1.0)).param(freq(f, default)).param(band_q(bq));
    }
    let lp = at::lphp(BANDS);
    schema = schema
        .param(freq(KEYS[lp], 30.0))
        .param(q(KEYS[lp + 1], 0.707))
        .param(freq(KEYS[lp + 2], 18_000.0))
        .param(q(KEYS[lp + 3], 0.707));

    for key in ["hp_active", "lp_active", "ls_active", "hs_active"].into_iter().chain(BAND_ACTIVE) {
        schema = schema.field(FieldSpec::choice(key, &ACTIVE_KEYS, "off"));
    }
    schema = schema
        .field(FieldSpec::choice("hp_mode", &ROLLOFF_KEYS, "24db"))
        .field(FieldSpec::choice("lp_mode", &ROLLOFF_KEYS, "24db"))
        .field(FieldSpec::choice("analyzer_mode", &ANALYZER_KEYS, "output"));
    vec![schema]
}

fn active_from_key(key: &str) -> Option<usize> {
    ACTIVE_KEYS.iter().position(|k| *k == key)
}

fn rolloff_from_key(key: &str) -> Option<usize> {
    ROLLOFF_KEYS.iter().position(|k| *k == key)
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mut band_active = [0usize; BANDS];
    for (slot, key) in band_active.iter_mut().zip(BAND_ACTIVE) {
        *slot = view.choice(key, active_from_key)?;
    }
    let sw = Switches::<BANDS> {
        hp_active: view.choice("hp_active", active_from_key)?,
        lp_active: view.choice("lp_active", active_from_key)?,
        ls_active: view.choice("ls_active", active_from_key)?,
        hs_active: view.choice("hs_active", active_from_key)?,
        band_active,
        hp_mode: view.choice("hp_mode", rolloff_from_key)?,
        lp_mode: view.choice("lp_mode", rolloff_from_key)?,
    };
    let _analyzer_mode = view.choice("analyzer_mode", |k| ANALYZER_KEYS.iter().position(|x| *x == k))?;
    let rate = cx.spec.sample_rate;
    // The mono channel's copy is the last pair's (an odd channel count): its sides are one, see `on_mono`
    let channels = usize::from(cx.channels).max(1);
    let pairs = channels.div_ceil(2);
    let mut made = 0;
    EffectProcessor::build(cx, || {
        let mono = channels % 2 == 1 && made + 1 == pairs;
        made += 1;
        let switches = if mono { sw.on_mono() } else { sw };
        Ok(Equalizer::<N, BANDS, LPHP>::new(knobs, rate, switches))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys match the layout the core reads the knobs by
    #[test]
    fn the_keys_follow_the_layout() {
        assert_eq!(KEYS[at::LEVEL_IN], "level_in");
        assert_eq!(KEYS[at::LEVEL_OUT], "level_out");
        assert_eq!(KEYS[at::LS_LEVEL], "ls_level");
        assert_eq!(KEYS[at::LS_Q], "ls_q");
        assert_eq!(KEYS[at::HS_FREQ], "hs_freq");
        for b in 0..BANDS {
            assert_eq!(KEYS[at::band(b)], format!("p{}_level", b + 1));
            assert_eq!(KEYS[at::band(b) + 1], format!("p{}_freq", b + 1));
            assert_eq!(KEYS[at::band(b) + 2], format!("p{}_q", b + 1));
        }
        assert_eq!(KEYS[at::lphp(BANDS)], "hp_freq");
        assert_eq!(KEYS[at::lphp(BANDS) + 3], "lp_q");
    }
}
