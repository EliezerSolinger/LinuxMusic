//! Phase Modulated Voice (`cmtphasemod`, the six-operator digital FM voice of the Computer Music Toolkit): an early-80s FM
//! keyboard face of an invented maker, Orbilux Digital, model OX-6 "Phasor". No artwork: a light silver panel with dark
//! legends, one column per operator (its wave, its modulation of the operator before it, its octave in semitones and its
//! envelope), white skirted knobs, and the voice mode of the instrument functions (poly, mono, legato) in the top strip.
//! Every parameter and field of the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{KnobKind, RackKnob};
use crate::spec::{Bind, ComboItem, Control, PanelSpec, StaticText, Text, combo, knob, led};
use crate::widgets::{KnobStyle, LedColor};

pub const ID: &str = "cmtphasemod";

/// The silver panel and its dark legends
const FILL: u32 = 0xc2c6cb;
const INK: u32 = 0x202225;
const OPS_FIELD: [&str; 6] = ["dco1Wave", "dco2Wave", "dco3Wave", "dco4Wave", "dco5Wave", "dco6Wave"];

/// The white encoder knobs of the operators (the kit's `Encoder`: a flat knob with a dot), diameter 26
fn encoder() -> KnobStyle {
    KnobStyle::Rack(RackKnob::new(KnobKind::Encoder, 26, 0xe9e9e6, 0x1d1d1d))
}

fn legend(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 10.0, text: Text::new(text), color: INK, view: None }
}

const WAVES: [(&str, &str); 6] = [
    ("sine", "Sine"),
    ("triangle", "Triangle"),
    ("square", "Square"),
    ("sawtooth", "Sawtooth"),
    ("rectified", "Rectified"),
    ("random", "Random"),
];

fn wave_items() -> Vec<ComboItem> {
    WAVES.iter().map(|(key, text)| ComboItem { key, text: Text::new(text), icon: None }).collect()
}

/// A knob at `x`, `y` with its legend under it
struct Knob {
    param: &'static str,
    step: f64,
    name: &'static str,
    unit: &'static str,
    legend: &'static str,
}

fn place(controls: &mut Vec<Control>, labels: &mut Vec<StaticText>, x: f32, y: f32, k: Knob) {
    controls.push(knob(k.param, x, y, encoder(), k.step, k.name, k.name, k.unit));
    labels.push(legend(x + 2.0, y + 38.0, k.legend));
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls: Vec<Control> = Vec::new();
    let mut labels = vec![
        StaticText { x: 16.0, y: 12.0, px: 16.0, text: Text::new("ORBILUX  OX-6"), color: INK, view: None },
        StaticText {
            x: 16.0,
            y: 34.0,
            px: 10.0,
            text: Text::new("SIX-OPERATOR DIGITAL FM VOICE"),
            color: INK,
            view: None,
        },
    ];
    for (i, (key, text)) in [("poly", "Poly"), ("mono", "Mono"), ("legato", "Legato")].into_iter().enumerate() {
        controls.push(led(
            Bind::Choice { field: "voiceMode", key },
            ["modePoly", "modeMono", "modeLegato"][i],
            380.0 + 62.0 * i as f32,
            14.0,
            LedColor::Red,
            text,
            "Voice mode",
        ));
    }

    // Operator k at its column: its wave, then its modulation and octave, its attack and decay, its sustain and release
    const OP_NAMES: [&str; 6] = ["dco1", "dco2", "dco3", "dco4", "dco5", "dco6"];
    for k in 0..6 {
        let x = 16.0 + 124.0 * k as f32;
        let op = OP_NAMES[k];
        let key = |kind: &str| -> &'static str { lm_port::intern(&format!("{op}{kind}")) };
        labels.push(StaticText {
            x,
            y: 62.0,
            px: 11.0,
            text: Text::new(["OP 1", "OP 2", "OP 3", "OP 4", "OP 5", "OP 6"][k]),
            color: INK,
            view: None,
        });
        controls.push(combo(
            OPS_FIELD[k],
            x,
            80.0,
            104.0,
            [
                "DCO 1 waveform",
                "DCO 2 waveform",
                "DCO 3 waveform",
                "DCO 4 waveform",
                "DCO 5 waveform",
                "DCO 6 waveform",
            ][k],
            wave_items(),
        ));
        let (r1, r2, r3) = (136.0, 196.0, 256.0);
        place(
            &mut controls,
            &mut labels,
            x,
            r1,
            Knob {
                param: key("Modulation"),
                step: 0.01,
                // Operator 1 has no operator before: its amount is a phase offset
                name: if k == 0 { "Phase offset" } else { "Modulation of the operator before" },
                unit: "",
                legend: if k == 0 { "PHS" } else { "MOD" },
            },
        );
        place(
            &mut controls,
            &mut labels,
            x + 52.0,
            r1,
            Knob { param: key("Octave"), step: 0.5, name: "Octave", unit: "st", legend: "OCT" },
        );
        place(
            &mut controls,
            &mut labels,
            x,
            r2,
            Knob { param: key("Attack"), step: 0.05, name: "Attack", unit: "s", legend: "A" },
        );
        place(
            &mut controls,
            &mut labels,
            x + 52.0,
            r2,
            Knob { param: key("Decay"), step: 0.05, name: "Decay", unit: "s", legend: "D" },
        );
        place(
            &mut controls,
            &mut labels,
            x,
            r3,
            Knob { param: key("Sustain"), step: 0.01, name: "Sustain", unit: "", legend: "S" },
        );
        place(
            &mut controls,
            &mut labels,
            x + 52.0,
            r3,
            Knob { param: key("Release"), step: 0.05, name: "Release", unit: "s", legend: "R" },
        );
    }

    PanelSpec {
        plugin: ID,
        size: (760.0, 300.0),
        background: None,
        view_backgrounds: &[],
        fill: FILL,
        controls,
        labels,
        file_drop: None,
    }
});
