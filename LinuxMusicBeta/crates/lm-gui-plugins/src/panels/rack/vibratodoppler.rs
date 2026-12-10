//! Vibrato and Doppler's rack face: "ORRINGTON RV-60, ROTARY VIBRATO DOPPLER BOX", a sixties stage box for organ and
//! guitar in the Leslie tradition: brown tolex over the cabinet, cream silk screen, cream tube-skirt knobs. 2U, three
//! quarters wide. The left section is the vibrato (rate, depth, dry and wet levels); the right one the reflector
//! (fragment length, dry and wet levels). The mode dial between them picks the section that sounds. No live frame:
//! the original publishes no measurement, so the face carries none. Every parameter and field of the plugin is on it.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "vibratodoppler";

/// The tolex's brown, the cream silk screen and its dimmer tone
const TOLEX: u32 = 0x4b3a2c;
const CREAM: u32 = 0xeadfc4;
const SOFT: u32 = 0xb9a98c;

/// The cream tube-skirt knobs: a cream cap with a dark pointer
const SKIRT: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 34, 0xe8e0c8, 0x2a1f18);
/// The reflector's fragment: the largest knob of the unit
const SKIRT_BIG: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 38, 0xe8e0c8, 0x2a1f18);
/// The mode dial: a black two-position stepped knob with a cream mark
const DIAL: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0x1d1b18, 0xf2ecd9).steps(2);

/// The knobs' centre line, and the legends' line under them
const KNOB_Y: f32 = 82.0;
const LEGEND_Y: f32 = 112.0;
const UNIT_Y: f32 = 122.0;
/// The columns: the mode dial, the four vibrato knobs, the three reflector knobs
const MODE_X: f32 = 46.0;
const VIB_X: [f32; 4] = [100.0, 160.0, 220.0, 280.0];
const REFL_X: [f32; 3] = [380.0, 450.0, 520.0];
/// The divider between the two sections
const DIVIDER_X: f32 = 318.0;
const WIDTH: f32 = 570.0;
const HEIGHT: f32 = 140.0;

const MODES: [&str; 2] = ["vibrato", "reflector"];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: TOLEX, finish: Finish::Tolex });

    // the maker and the model, top left
    kit::text_bold(c, 16.0, 9.0, "ORRINGTON", 12.0, CREAM, Align::Left);
    kit::rule(c, (16.0, 23.0), (104.0, 23.0), 0.9, CREAM);
    kit::text(c, 16.0, 27.0, "ROTARY VIBRATO DOPPLER BOX", 3.8, SOFT, Align::Left);
    kit::text_bold(c, 16.0, 34.0, "MODEL RV-60", 4.8, CREAM, Align::Left);
    kit::text(c, WIDTH - 16.0, 12.0, "STAGE SERIES", 3.6, SOFT, Align::Right);

    // the two sections, their names over a rule each, and the divider between them
    kit::text_bold(c, 46.0, 50.0, "MODE", 4.6, CREAM, Align::Center);
    kit::text_bold(c, 190.0, 50.0, "VIBRATO", 5.2, CREAM, Align::Center);
    kit::text_bold(c, 444.0, 50.0, "DOPPLER REFLECTOR", 5.2, CREAM, Align::Center);
    kit::rule(c, (84.0, 57.0), (300.0, 57.0), 0.6, SOFT);
    kit::rule(c, (338.0, 57.0), (552.0, 57.0), 0.6, SOFT);
    kit::rule(c, (DIVIDER_X, 44.0), (DIVIDER_X, 130.0), 0.8, SOFT);

    // the mode dial's two positions, at its ends
    kit::text(c, 24.0, LEGEND_Y, "VIB", 3.6, CREAM, Align::Center);
    kit::text(c, 68.0, LEGEND_Y, "REFL", 3.6, CREAM, Align::Center);

    // the vibrato's legends and units
    let vib_names = ["RATE", "DEPTH", "DRY", "WET"];
    let vib_units = ["HZ", "PCT", "DB", "DB"];
    for ((x, name), unit) in VIB_X.iter().zip(vib_names).zip(vib_units) {
        kit::text(c, *x, LEGEND_Y, name, 3.8, CREAM, Align::Center);
        kit::text(c, *x, UNIT_Y, unit, 3.2, SOFT, Align::Center);
    }
    // the reflector's
    let refl_names = ["FRAGMENT", "DRY", "WET"];
    let refl_units = ["MS", "DB", "DB"];
    for ((x, name), unit) in REFL_X.iter().zip(refl_names).zip(refl_units) {
        kit::text(c, *x, LEGEND_Y, name, 3.8, CREAM, Align::Center);
        kit::text(c, *x, UNIT_Y, unit, 3.2, SOFT, Align::Center);
    }

    // the scale ticks round each knob: the sweep of the knob, and its centre
    for x in VIB_X {
        kit::scale(c, (x, KNOB_Y), 21.0, 11, 3.0, CREAM);
    }
    for x in REFL_X {
        kit::scale(c, (x, KNOB_Y), 22.0, 11, 3.0, CREAM);
    }
    kit::scale(c, (MODE_X, KNOB_Y), 19.0, 2, 3.0, CREAM);

    // the corners' screws
    for (x, y) in [(8.0, 8.0), (WIDTH - 8.0, 8.0), (8.0, HEIGHT - 8.0), (WIDTH - 8.0, HEIGHT - 8.0)] {
        kit::screw(c, x, y, 2.6, 0.6);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(WIDTH, HEIGHT, draw_face)];
    controls.push(kit::knob("mode", MODE_X, KNOB_Y, DIAL, 1.0, "Mode", "").choices(&MODES));
    controls.push(kit::knob("vibFreq", VIB_X[0], KNOB_Y, SKIRT, 0.3, "Vibrato rate", "Hz"));
    controls.push(kit::knob("vibDepth", VIB_X[1], KNOB_Y, SKIRT, 0.2, "Vibrato depth", "%"));
    controls.push(kit::knob("vibDry", VIB_X[2], KNOB_Y, SKIRT, 1.0, "Vibrato dry level", "dB"));
    controls.push(kit::knob("vibWet", VIB_X[3], KNOB_Y, SKIRT, 1.0, "Vibrato wet level", "dB"));
    controls.push(kit::knob("reflFragment", REFL_X[0], KNOB_Y, SKIRT_BIG, 5.0, "Reflector fragment", "ms"));
    controls.push(kit::knob("reflDry", REFL_X[1], KNOB_Y, SKIRT, 1.0, "Reflector dry level", "dB"));
    controls.push(kit::knob("reflWet", REFL_X[2], KNOB_Y, SKIRT, 1.0, "Reflector wet level", "dB"));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::ThreeQuarter),
        background: None,
        view_backgrounds: &[],
        fill: TOLEX,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
