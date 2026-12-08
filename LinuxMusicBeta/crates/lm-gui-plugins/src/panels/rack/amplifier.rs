//! Amplifier's rack face: a sixties military line amplifier, half width, 1U. Grey wrinkle paint, black bakelite
//! dial knobs on printed scales, an engraved maker's plate with its screws. All four controls are on the face: the
//! big one is the output level, the three small ones are the pan and the gain of each side.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "amplifier";

const PLATE: u32 = 0x8c9088;
const INK: u32 = 0x0e1010;
const BIG: RackKnob = RackKnob::new(KnobKind::Dial, 36, 0x1c1c1e, 0xe8e4d0);
const SMALL: RackKnob = RackKnob::new(KnobKind::Dial, 28, 0x1c1c1e, 0xe8e4d0);
const Y: f32 = 41.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });
    // the engraved maker's plate: black anodized, white letters, four slotted screws
    kit::round_rect(c, 12.0, 10.0, 96.0, 50.0, 2.0, crate::raster::Rgba::hex(0x151719));
    kit::rule(c, (16.0, 14.0), (104.0, 14.0), 0.6, 0xc8c8c0);
    kit::rule(c, (16.0, 56.0), (104.0, 56.0), 0.6, 0xc8c8c0);
    kit::text_bold(c, 60.0, 19.0, "KESTREL", 9.0, 0xe8e8e0, Align::Center);
    kit::text(c, 60.0, 31.0, "LINE AMPLIFIER", 4.0, 0xe8e8e0, Align::Center);
    kit::text(c, 60.0, 39.0, "TYPE LA-60", 4.0, 0xe8e8e0, Align::Center);
    kit::text(c, 60.0, 47.0, "SER 0213", 3.5, 0xa8a8a0, Align::Center);
    for (x, y, a) in [(18.0, 16.0, 30.0), (102.0, 16.0, 110.0), (18.0, 54.0, 80.0), (102.0, 54.0, 160.0)] {
        kit::screw(c, x, y, 1.4, a);
    }
    // the output level
    kit::text(c, 150.0, 3.5, "OUTPUT", 4.5, INK, Align::Center);
    kit::scale(c, (150.0, Y), 23.0, 11, 2.8, INK);
    kit::text(c, 150.0 - 20.0, Y + 20.0, "0", 4.0, INK, Align::Center);
    kit::text(c, 150.0 + 20.0, Y + 20.0, "200", 4.0, INK, Align::Center);
    // the three small ones, under a group line
    kit::rule(c, (200.0, 7.0), (214.0, 7.0), 0.6, INK);
    kit::rule(c, (342.0, 7.0), (356.0, 7.0), 0.6, INK);
    kit::text(c, 278.0, 4.5, "CHANNEL BALANCE", 4.0, INK, Align::Center);
    for (x, name, lo, hi) in [(226.0, "PAN", "L", "R"), (278.0, "LEFT", "0", "200"), (330.0, "RIGHT", "0", "200")] {
        kit::text(c, x, 15.0, name, 4.5, INK, Align::Center);
        kit::scale(c, (x, Y + 2.0), 19.0, 9, 2.4, INK);
        kit::text(c, x - 15.0, Y + 22.0, lo, 4.0, INK, Align::Center);
        kit::text(c, x + 15.0, Y + 22.0, hi, 4.0, INK, Align::Center);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Half),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(380.0, 70.0, draw_face),
        kit::knob("volume", 150.0, Y, BIG, 1.0, "Volume", "%"),
        kit::knob("panning", 226.0, Y + 2.0, SMALL, 1.0, "Pan", ""),
        kit::knob("leftGain", 278.0, Y + 2.0, SMALL, 1.0, "Left", "%"),
        kit::knob("rightGain", 330.0, Y + 2.0, SMALL, 1.0, "Right", "%"),
    ],
    labels: vec![],
    file_drop: None,
});
