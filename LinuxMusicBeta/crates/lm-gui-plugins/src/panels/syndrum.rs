//! Syn Drum (`lm-plugins-instruments::syndrum`): a faceplate of an invented maker's late-70s electronic drum module, a
//! dark grey plate with cream legends, two black knobs with silver rings (the era's pot caps), and the legends printed
//! under them. There is no artwork: the plate is drawn by the panel's fill and its texts, the knobs by the kit's
//! styled knob. Its face has the two knobs of the voice (the decay of the strike and the sweep of the pitch); the
//! note's pitch and force come from the keyboard, and the instrument functions have their own controls.

use std::sync::LazyLock;

use crate::raster::Rgba;
use crate::spec::{PanelSpec, StaticText, knob, label};
use crate::widgets::{KnobStyle, Styled};

pub const ID: &str = "syndrum";

/// A black pot with a silver ring, 36×36
fn pot() -> KnobStyle {
    KnobStyle::Styled(Styled {
        w: 36.0,
        h: 36.0,
        color: Rgba::hex(0x141414),
        outer: Some(Rgba::hex(0xc8c8c8)),
        inner_radius: 2.0,
        outer_radius: 15.0,
        center: (18.0, 18.0),
        line_width: 3.0,
    })
}

const CREAM: u32 = 0xe9d9a6;
const LEGEND: u32 = 0xc9b98a;

/// A printed text of the plate in `color`
fn print(x: f32, y: f32, text: &'static str, color: u32) -> StaticText {
    StaticText { color, ..label(x, y, text) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: (250.0, 160.0),
    background: None,
    fill: 0x2d2a26,
    controls: vec![
        knob("decay", 34.0, 70.0, pot(), 0.01, "Decay", "Decay:", "s"),
        knob("ratio", 150.0, 70.0, pot(), 0.05, "Sweep", "Frequency ratio:", ""),
    ],
    labels: vec![
        print(14.0, 14.0, "HALVORSEN HPE-79", CREAM),
        print(14.0, 26.0, "PAD VOICE", LEGEND),
        print(30.0, 118.0, "DECAY", LEGEND),
        print(146.0, 118.0, "SWEEP", LEGEND),
        print(14.0, 142.0, "NOTE SETS PITCH, KEY FORCE SETS STRIKE", LEGEND),
    ],
    view_backgrounds: &[],
    file_drop: None,
});
