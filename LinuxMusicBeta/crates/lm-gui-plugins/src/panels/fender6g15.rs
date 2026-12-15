//! Fender Reverb, the 6G15 (lm-plugins-analog `fender6g15`): its face (the artwork: `assets-src/fender6g15/faceplate.py`,
//! from a photograph of Dick Dale's unit): the brown control plate with DWELL, MIXER and TONE over the oxblood grille.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::spec::{Bind, PanelSpec, button, knob};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "fender6g15";

static FRONT: Asset = asset!("fender6g15/front.svg");
static BACK: Asset = asset!("fender6g15/back.svg");
static FLIP: Asset = asset!("fender6g15/flip.png");
static FLIP_LIT: Asset = asset!("fender6g15/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places (faceplate.py's)
const KNOBS: [(&str, f32, &str, &str); 3] =
    [("dwell", 330.0, "Dwell", "Dwell:"), ("mixer", 430.0, "Mixer", "Mixer:"), ("tone", 530.0, "Tone", "Tone:")];
const KNOB_Y: f32 = 50.0;

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::FenderBrown.size();
    for (key, x, name, label) in KNOBS {
        controls.push(
            knob(key, x - w / 2.0, KNOB_Y - h / 2.0, KnobStyle::Analog(AnalogKnob::FenderBrown), 0.01, name, label, "")
                .in_view_n(0),
        );
    }
    // LOW LAT: the unit's low-latency mode, on the front
    controls.extend(
        crate::rackkit::low_latency(230.0, 40.0, crate::rackkit::SwitchKind::MiniToggle, 0xe6d8b8, false)
            .into_iter()
            .map(|c| c.in_view_n(0)),
    );
    controls.push(button(Bind::View(1), "rear", 728.0, 190.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 190.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0xd4c294,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
