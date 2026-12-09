//! Pultec HLF-3C (lm-plugins-analog `pultec-hlf3c`): the unit as it is, a 2U rack panel (the artwork:
//! `assets-src/pultec-hlf3c/faceplate.py`). LOW CUT-OFF and HIGH CUT-OFF FREQUENCY. Its back, the button at the lower right turning
//! it around: the reference unit.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::spec::{Bind, PanelSpec, StaticText, Text, button, knob, led};
use crate::widgets::{KnobStyle, LedColor};
use crate::{RackWidth, rack_size};

pub const ID: &str = "pultec-hlf3c";

static FRONT: Asset = asset!("pultec-hlf3c/front.svg");
static BACK: Asset = asset!("pultec-hlf3c/back.svg");
static FLIP: Asset = asset!("pultec-hlf3c/flip.png");
static FLIP_LIT: Asset = asset!("pultec-hlf3c/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's): parameter, centre, style, step, name, label
/// A knob: its parameter, centre, style, step, name, label
type KnobAt = (&'static str, (f32, f32), AnalogKnob, f64, &'static str, &'static str);
const KNOBS: [KnobAt; 2] = [
    ("lowCut", (300.0, 72.0), AnalogKnob::PultecBar, 1.0, "Low cut-off frequency", "Low cut:"),
    ("highCut", (500.0, 72.0), AnalogKnob::PultecBar, 1.0, "High cut-off frequency", "High cut:"),
];

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (key, (x, y), style, step, name, label) in KNOBS {
        let (w, h) = style.size();
        controls
            .push(knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(style), step, name, label, "").in_view_n(0));
    }
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 300.0, 60.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 728.0, 122.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 122.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x56708b,
        controls,
        labels: vec![back_label(320.0, 59.0, "Reference unit (every part at its value)")],
        file_drop: None,
    }
});
