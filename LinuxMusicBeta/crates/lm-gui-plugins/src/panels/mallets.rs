//! Mallets (legado/plugins/Stk/Mallets/Mallets.cpp, `MalletsInstrumentView`): the 250×250 artwork, the instrument
//! selector at (140, 50) and the `Vintage32` knobs of the model the preset belongs to (the legacy swapped three
//! sub-panels: the struck bars, the tubular bells and the banded waveguides), plus the spread and randomness knobs that
//! every preset has. The knobs' labels are the knobs' own, under them.
//!
//! The legacy's "bowed" switch had no widget (its check box was commented out) and has none here.

use std::sync::LazyLock;

use crate::asset;
use crate::assets::Asset;
use crate::spec::{ComboItem, PanelSpec, Text, combo, knob};
use crate::widgets::KnobStyle;

pub const ID: &str = "mallets";

static ARTWORK: Asset = asset!("mallets/artwork.png");
pub static ASSETS: &[&Asset] = &[&ARTWORK];

/// The presets, in the legacy's order: key and name
const PRESETS: [(&str, &str); 14] = [
    ("marimba", "Marimba"),
    ("vibraphone", "Vibraphone"),
    ("agogo", "Agogo"),
    ("wood1", "Wood 1"),
    ("reso", "Reso"),
    ("wood2", "Wood 2"),
    ("beats", "Beats"),
    ("two-fixed", "Two fixed"),
    ("clump", "Clump"),
    ("tubular-bells", "Tubular bells"),
    ("uniform-bar", "Uniform bar"),
    ("tuned-bar", "Tuned bar"),
    ("glass", "Glass"),
    ("tibetan-bowl", "Tibetan bowl"),
];

/// A knob: its parameter, label, and place
type Knob = (&'static str, &'static str, f32, f32);

const BARS: [Knob; 5] = [
    ("hardness", "Hardness", 30.0, 90.0),
    ("position", "Position", 110.0, 90.0),
    ("stickMix", "Stick mix", 190.0, 90.0),
    ("vibratoGain", "Vibrato gain", 30.0, 140.0),
    ("vibratoFreq", "Vibrato frequency", 110.0, 140.0),
];
const BELLS: [Knob; 5] = [
    ("modulator", "Modulator", 30.0, 90.0),
    ("crossfade", "Crossfade", 110.0, 90.0),
    ("adsr", "ADSR", 190.0, 90.0),
    ("lfoSpeed", "LFO speed", 30.0, 140.0),
    ("lfoDepth", "LFO depth", 110.0, 140.0),
];
const BANDED: [Knob; 2] = [("pressure", "Pressure", 30.0, 90.0), ("speed", "Speed", 30.0, 140.0)];

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let items = PRESETS.iter().map(|(key, text)| ComboItem { key, text: Text::new(text), icon: None }).collect();
    let mut controls = vec![combo("preset", 140.0, 50.0, 99.0, "Instrument", items)];
    // (the controls of a model show only while the preset is one of its own: one copy for each preset)
    for (i, (key, _)) in PRESETS.iter().enumerate() {
        let set: &[Knob] = match i {
            0..=8 => &BARS,
            9 => &BELLS,
            _ => &BANDED,
        };
        for (param, label, x, y) in set {
            let id: &'static str = lm_port::intern(&format!("{param}-{key}"));
            let mut c = knob(param, *x, *y, KnobStyle::Vintage32, 0.1, label, label, "").label(label).only_while("preset", key);
            c.id = id;
            controls.push(c);
        }
    }
    controls.push(knob("spread", 190.0, 140.0, KnobStyle::Vintage32, 1.0, "Spread", "Spread", "").label("Spread"));
    controls.push(knob("randomness", 190.0, 190.0, KnobStyle::Vintage32, 0.01, "Randomness", "Random", "").label("Random"));
    PanelSpec {
        plugin: ID,
        size: (250.0, 250.0),
        background: Some(&ARTWORK),
        view_backgrounds: &[],
        fill: 0x000000,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
