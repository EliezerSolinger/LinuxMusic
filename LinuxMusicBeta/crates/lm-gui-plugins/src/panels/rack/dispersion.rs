//! Dispersion's rack face: a boutique studio box of today, 1U. Purple anodized plate, large white silk screen, round
//! skirted knobs on thin printed scales (amount, frequency, resonance, feedback), a push button with one green LED for
//! the DC offset removal. All its five controls are on the face. The unit has no live frame, so no meter; the LED is
//! the button's own.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "dispersion";

const PLATE: u32 = 0x4b2f78;
const INK: u32 = 0xf1ecf8;
const SOFT: u32 = 0xb9a6d8;
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 30, 0x17121f, 0xf1ecf8);
const KNOB_Y: f32 = 36.0;
/// Knobs: centre, legend, the words at the scale's two ends
const KNOBS: [(f32, &str, &str, &str); 4] = [
    (262.0, "AMOUNT", "0", "999"),
    (352.0, "FREQ", "20", "20K"),
    (442.0, "RESO", "0", "8"),
    (532.0, "FEEDBACK", "-", "+"),
];
const BUTTON: (f32, f32) = (620.0, 34.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker's name large, the model under it
    kit::text_bold(c, 20.0, 12.0, "VOSS", 20.0, INK, Align::Left);
    kit::text(c, 20.0, 40.0, "DISPERSER", 6.0, INK, Align::Left);
    kit::text(c, 20.0, 51.0, "ALL-PASS SMEARING UNIT", 3.8, SOFT, Align::Left);
    kit::rule(c, (20.0, 36.0), (150.0, 36.0), 0.8, SOFT);
    // a hairline between the maker and the controls
    kit::rule(c, (198.0, 12.0), (198.0, 58.0), 0.8, SOFT);
    for (x, name, lo, hi) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.5, 11, 2.2, SOFT);
        kit::text(c, x - 24.0, KNOB_Y + 11.0, lo, 3.6, SOFT, Align::Center);
        kit::text(c, x + 24.0, KNOB_Y + 11.0, hi, 3.6, SOFT, Align::Center);
        kit::text(c, x, KNOB_Y + 25.0, name, 4.6, INK, Align::Center);
    }
    // the chain's group name over its four knobs, centred on a line
    let half = kit::text_width("ALL-PASS CHAIN", 4.0) / 2.0 + 6.0;
    kit::rule(c, (236.0, 7.0), (397.0 - half, 7.0), 0.8, SOFT);
    kit::rule(c, (397.0 + half, 7.0), (558.0, 7.0), 0.8, SOFT);
    kit::text(c, 397.0, 4.5, "ALL-PASS CHAIN", 4.0, SOFT, Align::Center);
    kit::text(c, BUTTON.0, 61.0, "DC BLOCK", 4.6, INK, Align::Center);
    // the big model name at the right
    kit::text_bold(c, 744.0, 18.0, "DSP-9", 16.0, INK, Align::Right);
    kit::text(c, 744.0, 42.0, "SERIES II", 4.6, SOFT, Align::Right);
    kit::text(c, 744.0, 52.0, "NO. 0417", 3.6, SOFT, Align::Right);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::knob("amount", KNOBS[0].0, KNOB_Y, KNOB, 5.0, "Amount", ""),
        kit::knob("frequency", KNOBS[1].0, KNOB_Y, KNOB, 1.0, "Frequency", "Hz").log(),
        kit::knob("resonance", KNOBS[2].0, KNOB_Y, KNOB, 0.05, "Resonance", ""),
        kit::knob("feedback", KNOBS[3].0, KNOB_Y, KNOB, 0.02, "Feedback", ""),
        kit::switch("dcOffsetRemoval", BUTTON.0, BUTTON.1, SwitchKind::LedButton, 0x58e07a, "DC offset removal"),
    ],
    labels: vec![],
    file_drop: None,
});
