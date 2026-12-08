//! Stereo Matrix's rack face: a broadcast channel matrix of the kind that sat in a TV station's audio chain, 1U,
//! half width. Green hammertone plate, cream silk screen, four small skirted knobs in two groups (what feeds the left
//! output, what feeds the right one) and a lamp that lights while the matrix is straight through (L to L, R to R).
//! All its four controls are on the face. The unit has no live frame, so no meter.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "stereomatrix";

const INK: u32 = 0xeee6d0;
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 26, 0x1c1e1e, 0xf2f0e6);
const KNOB_Y: f32 = 35.0;
/// Knobs: centre, parameter, the input it takes
const KNOBS: [(f32, &str, &str); 4] = [
    (150.0, "leftToLeft", "FROM L"),
    (208.0, "rightToLeft", "FROM R"),
    (282.0, "leftToRight", "FROM L"),
    (340.0, "rightToRight", "FROM R"),
];
const LAMP: (f32, f32) = (108.0, 24.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x2f5a46, finish: Finish::Hammertone });
    // the maker's name and the model, at the left
    kit::text_bold(c, 16.0, 13.0, "TELEMARK", 11.0, INK, Align::Left);
    kit::rule(c, (16.0, 28.0), (92.0, 28.0), 0.8, INK);
    kit::text(c, 16.0, 33.0, "STEREO MATRIX", 4.6, INK, Align::Left);
    kit::text(c, 16.0, 43.0, "TYPE SM-4", 4.0, INK, Align::Left);
    kit::text(c, 16.0, 52.0, "BROADCAST LINE", 3.6, 0xb8c8b0, Align::Left);
    // the straight-through lamp's own legend
    kit::text(c, LAMP.0, 36.0, "STRAIGHT", 3.6, INK, Align::Center);
    // the two groups, each under a line with its name
    for (from, to, name) in [(132.0, 226.0, "LEFT OUT"), (264.0, 358.0, "RIGHT OUT")] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.2) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
        kit::text(c, mid, 4.8, name, 4.2, INK, Align::Center);
    }
    for (x, _, name) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 17.0, 11, 2.4, INK);
        kit::text(c, x - 19.0, KNOB_Y + 11.0, "-", 4.0, INK, Align::Center);
        kit::text(c, x + 19.0, KNOB_Y + 11.0, "+", 4.0, INK, Align::Center);
        kit::text(c, x, KNOB_Y + 22.0, name, 3.8, INK, Align::Center);
    }
    kit::screw(c, 120.0, 58.0, 1.4, 70.0);
}

/// The lamp: lit while each side only takes its own input at full level (the matrix does nothing)
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let p = |k: &str| (cx.param)(k);
    let straight = (p("leftToLeft") - 1.0).abs() < 0.005
        && (p("rightToRight") - 1.0).abs() < 0.005
        && p("leftToRight").abs() < 0.005
        && p("rightToLeft").abs() < 0.005;
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 5.0, 0x3ce06a, if straight { 1.0 } else { 0.0 });
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Half),
    background: None,
    view_backgrounds: &[],
    fill: 0x2f5a46,
    controls: vec![
        kit::backdrop(380.0, 70.0, draw_face),
        kit::readout("lamp", LAMP.0 - 12.0, LAMP.1 - 12.0, 24.0, 24.0, &["leftToLeft", "leftToRight", "rightToLeft", "rightToRight"], draw_lamp),
        kit::knob("leftToLeft", KNOBS[0].0, KNOB_Y, KNOB, 0.02, "Left to left", ""),
        kit::knob("rightToLeft", KNOBS[1].0, KNOB_Y, KNOB, 0.02, "Right to left", ""),
        kit::knob("leftToRight", KNOBS[2].0, KNOB_Y, KNOB, 0.02, "Left to right", ""),
        kit::knob("rightToRight", KNOBS[3].0, KNOB_Y, KNOB, 0.02, "Right to right", ""),
    ],
    labels: vec![],
    file_drop: None,
});
