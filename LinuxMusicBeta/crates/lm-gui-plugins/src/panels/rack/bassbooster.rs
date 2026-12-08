//! Bass Booster's rack face: an analog unit of the fifties' broadcast kind, 1U. Cream enamel, brown silk screen,
//! bakelite pointer knobs on numbered scales, a red jewel pilot lamp. All its three controls are on the face.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "bassbooster";

const INK: u32 = 0x3a2a1a;
const KNOB: RackKnob = RackKnob::new(KnobKind::Pointer, 30, 0x1a1a1c, 0xf0ead8);
/// The knobs' centres
const KNOBS: [(f32, &str); 3] = [(330.0, "FREQUENCY"), (470.0, "BOOST"), (610.0, "RATIO")];
const KNOB_Y: f32 = 40.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xd8d0b4, finish: Finish::Enamel });
    // the maker's plate at the left: a framed name, the model under it
    kit::rule(c, (24.0, 14.0), (196.0, 14.0), 1.0, INK);
    kit::rule(c, (24.0, 56.0), (196.0, 56.0), 1.0, INK);
    kit::text_bold(c, 110.0, 21.0, "LOW END", 13.0, INK, Align::Center);
    kit::text(c, 110.0, 43.0, "BASS BOOSTER  MODEL 3-B", 5.0, INK, Align::Center);
    kit::jewel(c, 232.0, 35.0, 5.5, 0xff2a1a, 1.0);
    kit::text(c, 232.0, 50.0, "POWER", 4.0, INK, Align::Center);
    for (x, name) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.0, 11, 2.6, INK);
        kit::text(c, x - 34.0, KNOB_Y + 14.0, "0", 4.5, INK, Align::Center);
        kit::text(c, x + 34.0, KNOB_Y + 14.0, "10", 4.5, INK, Align::Center);
        kit::text(c, x, 5.0, name, 5.0, INK, Align::Center);
    }
    // a serial plate at the right
    kit::round_rect(c, 668.0, 24.0, 70.0, 24.0, 2.0, crate::raster::Rgba::hex(0x2a2a2c));
    kit::text(c, 703.0, 29.0, "SERIAL", 3.5, 0xc8c2a8, Align::Center);
    kit::text(c, 703.0, 37.0, "No 00417", 5.0, 0xc8c2a8, Align::Center);
    kit::screw(c, 673.0, 29.0, 1.6, 20.0);
    kit::screw(c, 733.0, 43.0, 1.6, 100.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0xd8d0b4,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::knob("frequency", KNOBS[0].0, KNOB_Y, KNOB, 1.0, "Frequency", "Hz"),
        kit::knob("gain", KNOBS[1].0, KNOB_Y, KNOB, 0.05, "Gain", ""),
        kit::knob("ratio", KNOBS[2].0, KNOB_Y, KNOB, 0.1, "Ratio", ""),
    ],
    labels: vec![],
    file_drop: None,
});
