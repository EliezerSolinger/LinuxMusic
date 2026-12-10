//! Rotary Cabinet's rack face: "KELLSWORTH RC-60, ROTARY SPEAKER CABINET", a sixties organ rotating-horn cabinet: charcoal
//! wrinkle finish, black skirted knobs with a cream line, a flat chrome lever for the speed. 2U, three quarters wide.
//! The horn and the drum each have a slow and a fast speed (their knobs in Hz), the lever picks the speed, the mic
//! distance and the horn/drum balance sit on the right. The two needles at the top right are the live frame: the horn's
//! and the drum's speed now, as they spin up and down under the lever (their inertia). Every parameter of the plugin is
//! on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "rotarycab";

/// The wrinkle finish's charcoal, the silk screen's cream and its dimmer tone, the needles' paper
const PLATE: u32 = 0x2e2c28;
const CREAM: u32 = 0xeee7cf;
const SOFT: u32 = 0xa9a291;
const PAPER: u32 = 0xe9dfb6;

/// The black skirted knobs with a cream line (their skirt is plain: the speed scales are in Hz, not 0 to 10)
const BAKE: RackKnob = RackKnob::new(KnobKind::Skirted, 34, 0x1c1b19, 0xf0e6c8);
const BAKE_SMALL: RackKnob = RackKnob::new(KnobKind::Skirted, 30, 0x1c1b19, 0xf0e6c8);

/// The knobs' centre line, and the legends' line under them
const KNOB_Y: f32 = 88.0;
const LEGEND_Y: f32 = 113.0;
const UNIT_Y: f32 = 122.0;
/// The columns: the lever, the horn's two knobs, the drum's two, the mic and the balance
const LEVER_X: f32 = 50.0;
const HORN_X: [f32; 2] = [150.0, 212.0];
const DRUM_X: [f32; 2] = [302.0, 364.0];
const MIC_X: f32 = 440.0;
const BALANCE_X: f32 = 512.0;
/// The needles' centres, top right, and their radius
const NEEDLE_Y: f32 = 27.0;
const HORN_NEEDLE_X: f32 = 462.0;
const DRUM_NEEDLE_X: f32 = 522.0;
const NEEDLE_R: f32 = 17.0;
/// The fastest speed the needles show, in Hz (the scale's end)
const SCALE_TOP_HZ: f32 = 8.0;
const WIDTH: f32 = 570.0;
const HEIGHT: f32 = 140.0;

fn draw_tach(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let horn = cx.live(0, 0.0);
    let drum = cx.live(1, 0.0);
    kit::needle_meter(c, HORN_NEEDLE_X, NEEDLE_Y, NEEDLE_R, (horn / SCALE_TOP_HZ).clamp(0.0, 1.0), PAPER, "HORN", 0.8);
    kit::needle_meter(c, DRUM_NEEDLE_X, NEEDLE_Y, NEEDLE_R, (drum / SCALE_TOP_HZ).clamp(0.0, 1.0), PAPER, "DRUM", 0.8);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });

    // the maker and the model, top left
    kit::text_bold(c, 16.0, 9.0, "KELLSWORTH", 12.0, CREAM, Align::Left);
    kit::rule(c, (16.0, 23.0), (120.0, 23.0), 0.9, CREAM);
    kit::text(c, 16.0, 27.0, "ROTARY SPEAKER CABINET", 3.8, SOFT, Align::Left);
    kit::text_bold(c, 16.0, 34.0, "MODEL RC-60", 4.8, CREAM, Align::Left);
    kit::text(c, 370.0, 12.0, "HORN AND DRUM", 3.6, SOFT, Align::Left);
    kit::text(c, 370.0, 18.0, "2 SPEED", 3.6, SOFT, Align::Left);

    // the group captions over their rows, with a fine rule under each
    kit::text_bold(c, 50.0, 52.0, "SPEED", 4.8, CREAM, Align::Center);
    kit::text_bold(c, 181.0, 52.0, "HORN", 5.2, CREAM, Align::Center);
    kit::text_bold(c, 333.0, 52.0, "DRUM", 5.2, CREAM, Align::Center);
    kit::text_bold(c, 476.0, 52.0, "MIC AND BALANCE", 4.8, CREAM, Align::Center);
    kit::rule(c, (126.0, 59.0), (238.0, 59.0), 0.6, SOFT);
    kit::rule(c, (278.0, 59.0), (390.0, 59.0), 0.6, SOFT);
    kit::rule(c, (420.0, 59.0), (546.0, 59.0), 0.6, SOFT);
    kit::rule(c, (24.0, 59.0), (76.0, 59.0), 0.6, SOFT);

    // the lever's two positions, beside it
    kit::text(c, 70.0, 80.0, "FAST", 3.6, CREAM, Align::Left);
    kit::text(c, 70.0, 98.0, "SLOW", 3.6, CREAM, Align::Left);

    // the speed knobs' legends and units
    for (x, name) in [(HORN_X[0], "SLOW"), (HORN_X[1], "FAST"), (DRUM_X[0], "SLOW"), (DRUM_X[1], "FAST")] {
        kit::text(c, x, LEGEND_Y, name, 3.8, CREAM, Align::Center);
        kit::text(c, x, UNIT_Y, "HZ", 3.2, SOFT, Align::Center);
    }
    // the mic distance's, and the balance's ends
    kit::text(c, MIC_X, LEGEND_Y, "MIC DISTANCE", 3.8, CREAM, Align::Center);
    kit::text(c, MIC_X, UNIT_Y, "PCT", 3.2, SOFT, Align::Center);
    kit::text(c, BALANCE_X - 17.0, LEGEND_Y, "DRUM", 3.6, CREAM, Align::Center);
    kit::text(c, BALANCE_X + 17.0, LEGEND_Y, "HORN", 3.6, CREAM, Align::Center);
    kit::text(c, BALANCE_X, UNIT_Y, "BALANCE", 3.2, SOFT, Align::Center);

    // the scale ticks round each knob
    for x in HORN_X.iter().chain(DRUM_X.iter()) {
        kit::scale(c, (*x, KNOB_Y), 21.0, 11, 3.0, CREAM);
    }
    kit::scale(c, (MIC_X, KNOB_Y), 22.0, 11, 3.0, CREAM);
    kit::scale(c, (BALANCE_X, KNOB_Y), 22.0, 11, 3.0, CREAM);

    // the corners' screws
    for (x, y) in [(8.0, 8.0), (WIDTH - 8.0, 8.0), (8.0, HEIGHT - 8.0), (WIDTH - 8.0, HEIGHT - 8.0)] {
        kit::screw(c, x, y, 2.6, 0.6);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(WIDTH, HEIGHT, draw_face)];
    controls.push(kit::live("tach", 0.0, 0.0, WIDTH, HEIGHT, &[], draw_tach));
    controls.push(kit::switch("fast", LEVER_X, KNOB_Y, SwitchKind::Lever, CREAM, "Speed"));
    controls.push(kit::knob("hornSlow", HORN_X[0], KNOB_Y, BAKE, 0.3, "Horn slow", "Hz"));
    controls.push(kit::knob("hornFast", HORN_X[1], KNOB_Y, BAKE, 0.3, "Horn fast", "Hz"));
    controls.push(kit::knob("rotorSlow", DRUM_X[0], KNOB_Y, BAKE, 0.3, "Drum slow", "Hz"));
    controls.push(kit::knob("rotorFast", DRUM_X[1], KNOB_Y, BAKE, 0.3, "Drum fast", "Hz"));
    controls.push(kit::knob("micDistance", MIC_X, KNOB_Y, BAKE_SMALL, 1.0, "Mic distance", "%"));
    controls.push(kit::knob("hornBalance", BALANCE_X, KNOB_Y, BAKE_SMALL, 0.01, "Horn and drum balance", ""));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::ThreeQuarter),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
