//! Stereo Enhancer's rack face: a half-width unit, 1U, of the small utility boxes kind. Wine red enamel, one
//! machined aluminium knob, and a little picture of the image that opens with the width. Its one control is on the
//! face.

use std::sync::LazyLock;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "stereoenhancer";

const INK: u32 = 0xf4e8d8;
const KNOB: RackKnob = RackKnob::new(KnobKind::Fluted, 34, 0xb8bcc0, 0x1a1a1c);
const KNOB_AT: (f32, f32) = (190.0, 38.0);
const PICTURE: (f32, f32, f32, f32) = (262.0, 14.0, 96.0, 42.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x6e1c22, finish: Finish::Enamel });
    kit::text_bold(c, 16.0, 16.0, "WIDE", 14.0, INK, Align::Left);
    kit::text(c, 16.0, 40.0, "STEREO ENHANCER", 4.5, INK, Align::Left);
    kit::text(c, 16.0, 51.0, "TYPE SE-1", 4.0, 0xd0a8a0, Align::Left);
    kit::scale(c, KNOB_AT, 21.0, 13, 2.6, INK);
    kit::text(c, KNOB_AT.0 - 34.0, KNOB_AT.1 + 15.0, "MONO", 3.6, INK, Align::Center);
    kit::text(c, KNOB_AT.0 + 34.0, KNOB_AT.1 + 15.0, "WIDE", 3.6, INK, Align::Center);
    kit::text(c, KNOB_AT.0, 3.5, "WIDTH", 4.5, INK, Align::Center);
    kit::window(c, PICTURE.0, PICTURE.1, PICTURE.2, PICTURE.3, 3.0, 0x100608);
}

/// The image: two rays from the listener, opening with the width, and the arc between them lit amber
fn draw_picture(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let open = cx.unit("width") as f32;
    let at = (cx.w / 2.0, cx.h - 5.0);
    let half = 8.0 + 62.0 * open;
    let amber = Rgba::hex(0xffa41e);
    let r = cx.h - 12.0;
    for k in 0..=12 {
        let a = -half + 2.0 * half * k as f32 / 12.0;
        let dim = if k == 0 || k == 12 { 1.0 } else { 0.28 };
        c.line(at, kit::polar(at, a, r), 0.9, Cap::Round, &Paint::Solid(Rgba { a: dim, ..amber }));
    }
    c.arc(at.0 - r, at.1 - r, 2.0 * r, 90.0 + half, -2.0 * half, 1.6, Cap::Round, amber);
    c.fill_circle(at.0, at.1, 2.2, &Paint::Solid(amber));
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Half),
    background: None,
    view_backgrounds: &[],
    fill: 0x6e1c22,
    controls: vec![
        kit::backdrop(380.0, 70.0, draw_face),
        kit::readout("picture", PICTURE.0, PICTURE.1, PICTURE.2, PICTURE.3, &["width"], draw_picture),
        kit::knob("width", KNOB_AT.0, KNOB_AT.1, KNOB, 1.0, "Width", "°"),
    ],
    labels: vec![],
    file_drop: None,
});
