//! Fractal Doubler's rack face: an artificial double tracking box of a sixties studio, 3/4 width, 2U. Navy tolex over the
//! plate, ivory legends, a bakelite level knob for each side (the dry and the wet, printed 0 to 10) and a black
//! tube-skirt knob for each tracking (TIME and PITCH); beside them a placement window that draws, from the four
//! position parameters, where the left and the right inputs land on the stereo bar, for the dry and for the wet. The
//! brand and the model are invented ("HAVERSHAM ADT MODEL 60"). The unit has no meters: none is drawn.
//!
//! The face is the box's front; the plugin's parameters are its knobs: TIME and PITCH (the tracking), DRY and WET (the
//! levels in dB), and for each of the two sides the left and the right input's place (0 is the left end, 1 the right).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "doubler";

const PLATE: u32 = 0x23324a;
const INK: u32 = 0xefe7d2;
const DIM: u32 = 0x9aa6b8;
/// The placement window: the same rectangle the readout draws in
const WINDOW: (f32, f32, f32, f32) = (268.0, 16.0, 254.0, 56.0);
const AMBER: u32 = 0xffa41e;
const GREEN: u32 = 0x7fe38f;

const TRACK_KNOB: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 46, 0x111113, 0xf2f0e6);
const LEVEL_KNOB: RackKnob = RackKnob::new(KnobKind::Bakelite, 36, 0xe8dfc8, 0x202020);
const POS_KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 26, 0x1b1b1d, 0xe8e6dc);

const TIME_AT: (f32, f32) = (92.0, 84.0);
const PITCH_AT: (f32, f32) = (192.0, 84.0);
const DRY_LEVEL_AT: (f32, f32) = (300.0, 106.0);
const DRY_L_AT: (f32, f32) = (346.0, 106.0);
const DRY_R_AT: (f32, f32) = (380.0, 106.0);
const WET_LEVEL_AT: (f32, f32) = (432.0, 106.0);
const WET_L_AT: (f32, f32) = (478.0, 106.0);
const WET_R_AT: (f32, f32) = (512.0, 106.0);

/// The lamp of the box, lit while it is in the rack
const LAMP: (f32, f32, f32) = (542.0, 36.0, 5.0);

/// The two sides' rows of the placement window: the dry, then the wet, and the bar they run on
const ROWS: [(f32, &str, &str, &str); 2] = [(30.0, "DRY", "dryPosL", "dryPosR"), (50.0, "WET", "wetPosL", "wetPosR")];
const BAR_X: (f32, f32) = (324.0, 502.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Tolex });
    // the maker, the model, the box's kind
    kit::text_bold(c, 22.0, 14.0, "HAVERSHAM", 12.0, INK, Align::Left);
    kit::text(c, 22.0, 31.0, "ADT MODEL 60", 4.6, INK, Align::Left);
    kit::text(c, 22.0, 39.0, "ARTIFICIAL DOUBLE TRACKER", 3.6, DIM, Align::Left);
    // the tracking knobs' legends and scales
    kit::text(c, TIME_AT.0, 46.0, "TIME", 4.6, INK, Align::Center);
    kit::text(c, PITCH_AT.0, 46.0, "PITCH", 4.6, INK, Align::Center);
    kit::scale(c, TIME_AT, 28.0, 11, 2.4, INK);
    kit::scale(c, PITCH_AT, 28.0, 11, 2.4, INK);
    kit::scale_labels(c, TIME_AT, 36.0, &["0", "10"], 3.6, INK);
    kit::text(c, (TIME_AT.0 + PITCH_AT.0) / 2.0, 121.0, "TRACKING", 4.0, INK, Align::Center);
    // the divider and the window's caption
    kit::rule(c, (248.0, 14.0), (248.0, 124.0), 0.8, 0x4a5d78);
    kit::text(c, WINDOW.0, 9.0, "PLACEMENT OF THE INPUTS", 3.6, INK, Align::Left);
    kit::window(c, WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, 3.0, 0x070d0b);
    // the two sides' groups
    kit::text(c, (DRY_LEVEL_AT.0 + DRY_R_AT.0) / 2.0, 80.0, "DRY", 4.6, INK, Align::Center);
    kit::text(c, (WET_LEVEL_AT.0 + WET_R_AT.0) / 2.0, 80.0, "WET", 4.6, INK, Align::Center);
    for (at, legend) in [(DRY_LEVEL_AT, "LEVEL"), (WET_LEVEL_AT, "LEVEL")] {
        kit::text(c, at.0, 127.0, legend, 3.6, INK, Align::Center);
        kit::text(c, at.0, 133.0, "DB", 3.4, DIM, Align::Center);
    }
    for (at, legend) in [(DRY_L_AT, "L"), (DRY_R_AT, "R"), (WET_L_AT, "L"), (WET_R_AT, "R")] {
        kit::text(c, at.0, 127.0, legend, 4.0, INK, Align::Center);
    }
    // the lamp's legend and the serial plate
    kit::text(c, LAMP.0, 46.0, "POWER", 3.4, DIM, Align::Center);
    kit::neon(c, LAMP.0, LAMP.1, LAMP.2, 1.0);
    kit::text(c, 452.0, 7.0, "S/N 60117", 3.4, DIM, Align::Left);
    kit::screw(c, 9.0, 9.0, 3.0, 40.0);
    kit::screw(c, 561.0, 9.0, 3.0, 110.0);
    kit::screw(c, 9.0, 131.0, 3.0, 70.0);
    kit::screw(c, 561.0, 131.0, 3.0, 15.0);
}

/// The placement window: for each side, a bar from the left end to the right, with the left input's and the right
/// input's places on it (0 the left end, 1 the right) in amber and green
fn draw_placement(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (x0, x1) = (BAR_X.0 - WINDOW.0, BAR_X.1 - WINDOW.0);
    for (y, label, left, right) in ROWS {
        let y = y - WINDOW.1;
        kit::text(c, 10.0, y - 2.5, label, 4.0, 0xefe7d2, Align::Left);
        kit::rule(c, (x0, y), (x1, y), 0.8, 0x2a3a34);
        for k in [0.0, 0.5, 1.0] {
            let x = x0 + (x1 - x0) * k;
            c.line((x, y - 2.0), (x, y + 2.0), 0.6, Cap::Flat, &Paint::Solid(Rgba::hex(0x3d5a4e)));
        }
        let pl = cx.unit(left) as f32;
        let pr = cx.unit(right) as f32;
        let (xl, xr) = (x0 + (x1 - x0) * pl, x0 + (x1 - x0) * pr);
        c.fill_circle(xl, y, 3.2, &Paint::Solid(Rgba::hex(AMBER)));
        c.fill_circle(xr, y, 3.2, &Paint::Solid(Rgba::hex(GREEN)));
        kit::text(c, xl, y - 7.5, "L", 4.2, AMBER, Align::Center);
        kit::text(c, xr, y - 7.5, "R", 4.2, GREEN, Align::Center);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let controls = vec![
        kit::backdrop(570.0, 140.0, draw_face),
        kit::readout(
            "placement",
            WINDOW.0,
            WINDOW.1,
            WINDOW.2,
            WINDOW.3,
            &["dryPosL", "dryPosR", "wetPosL", "wetPosR"],
            draw_placement,
        ),
        kit::knob("time", TIME_AT.0, TIME_AT.1, TRACK_KNOB, 0.01, "Time", ""),
        kit::knob("pitch", PITCH_AT.0, PITCH_AT.1, TRACK_KNOB, 0.01, "Pitch", ""),
        kit::knob("dryLevel", DRY_LEVEL_AT.0, DRY_LEVEL_AT.1, LEVEL_KNOB, 0.5, "Dry level", "dB"),
        kit::knob("dryPosL", DRY_L_AT.0, DRY_L_AT.1, POS_KNOB, 0.01, "Dry left", ""),
        kit::knob("dryPosR", DRY_R_AT.0, DRY_R_AT.1, POS_KNOB, 0.01, "Dry right", ""),
        kit::knob("wetLevel", WET_LEVEL_AT.0, WET_LEVEL_AT.1, LEVEL_KNOB, 0.5, "Wet level", "dB"),
        kit::knob("wetPosL", WET_L_AT.0, WET_L_AT.1, POS_KNOB, 0.01, "Wet left", ""),
        kit::knob("wetPosR", WET_R_AT.0, WET_R_AT.1, POS_KNOB, 0.01, "Wet right", ""),
    ];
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
