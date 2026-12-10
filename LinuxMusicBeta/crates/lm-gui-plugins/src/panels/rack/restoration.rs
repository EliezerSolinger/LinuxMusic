//! Restoration's rack face: a 1U half-width box of the seventies broadcast gear, the restoration unit of "NORDVOX
//! BROADCAST" (an invented maker), model RB-70. A plain light-grey enamel panel with black silk-screened legends, a
//! dark stepped selector for the two repairs (DECLIP, DC OFFSET), a red pilot lamp and a block of vents: nothing on it
//! that is not a function of the unit.
//!
//! The selector is the `mode` field (declip, dc); its two positions fall at the ends of the knob's travel. The unit
//! has no meter and no live frame, so the face shows none: the lamp is the power, lit while the unit is in the rack.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "restoration";

const PLATE: u32 = 0xc8cac2;
const INK: u32 = 0x161616;
const LAMP_RED: u32 = 0xe2402a;
/// The selector and its knob, and the lamp
const SELECTOR: (f32, f32) = (190.0, 31.0);
const SELECTOR_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0x1b1b1c, 0xe9e7df).steps(2);
const MODES: [&str; 2] = ["declip", "dc"];
const LAMP: (f32, f32) = (338.0, 24.0);

/// The silk-screened legends and the box's detail: the maker's block on the left, the selector's legends under its
/// two ends, the vents and the lamp's label on the right
fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    for (x, y) in [(9.0, 9.0), (371.0, 9.0), (9.0, 61.0), (371.0, 61.0)] {
        kit::screw(c, x, y, 2.6, 35.0);
    }
    // the maker and the model, on the left
    kit::text_bold(c, 18.0, 9.0, "NORDVOX", 8.5, INK, Align::Left);
    kit::text_bold(c, 18.0, 20.5, "BROADCAST", 3.8, INK, Align::Left);
    kit::rule(c, (18.0, 28.0), (112.0, 28.0), 0.6, INK);
    kit::text(c, 18.0, 31.0, "RESTORATION BOX", 4.4, INK, Align::Left);
    kit::text(c, 18.0, 39.0, "MODEL RB-70", 3.6, INK, Align::Left);
    // the selector's legend, and its two positions under the knob's ends
    kit::text(c, SELECTOR.0, 3.0, "MODE", 3.8, INK, Align::Center);
    kit::text(c, SELECTOR.0 - 34.0, 52.0, "DECLIP", 4.2, INK, Align::Center);
    kit::text(c, SELECTOR.0 + 34.0, 52.0, "DC OFFSET", 4.2, INK, Align::Center);
    // the vents, on the right of the selector
    kit::vent(c, 250.0, 17.0, 60.0, 26.0, 9);
    kit::text(c, 280.0, 49.0, "CLIP  /  DC", 3.6, INK, Align::Center);
    // the pilot lamp (lit while the unit is in the rack) and its label
    kit::jewel(c, LAMP.0, LAMP.1, 4.6, LAMP_RED, 1.0);
    kit::text(c, LAMP.0, 39.0, "POWER", 3.8, INK, Align::Center);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Half),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(380.0, 70.0, draw_face),
        kit::knob("mode", SELECTOR.0, SELECTOR.1, SELECTOR_KNOB, 1.0, "Mode", "").choices(&MODES),
    ],
    labels: vec![],
    file_drop: None,
});
