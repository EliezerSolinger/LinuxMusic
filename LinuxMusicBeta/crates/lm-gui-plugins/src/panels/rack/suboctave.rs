//! Sub-Octave Divider's rack face: a seventies octave-divider pedal put in a rack case, 1/2 wide and 1U. Teal enamel
//! plate, cream silk screen. Three groups: the DIVIDE knob, a black stepped knob with its eight detents printed round
//! it (1 to 8, the octave divider's switch); the GATE knob, a small knurled aluminium knob for the dead band on the
//! detector (off to -20 dB); and the IN and OUT lamps, lit from the plugin's live frame (the peak of the input and of
//! the output since the last frame, on a decibel scale).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "suboctave";

const INK: u32 = 0xf0e6c8;
const DIM: u32 = 0xb9d2c6;
const LAMP_IN: u32 = 0x9ef0a0;
const LAMP_OUT: u32 = 0xffb040;
const DIVIDE: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x1d1d1f, 0xf0e6c8).steps(8);
const GATE: RackKnob = RackKnob::new(KnobKind::Knurled, 26, 0xc9ccd0, 0x202020);
const DIVIDE_X: f32 = 135.0;
const GATE_X: f32 = 290.0;
const KNOB_Y: f32 = 34.0;
/// The lamps: their column, and the row of each under its caption
const LAMP_X: f32 = 26.0;
const LAMP_Y: [f32; 2] = [20.0, 44.0];
const LAMP_R: f32 = 4.2;
/// The lamps' level from the frame, dB under full scale that reads as dark
const DARK_DB: f32 = 60.0;

/// The detents' numbers, round the knob from the left-most one (1) to the right-most (8)
const NUMBERS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];
/// The gate's scale, from off (the left) to -20 dB (the right); the dead band runs -90 to -20 dB
const GATE_LABELS: [&str; 3] = ["OFF", "-55", "-20"];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x2a7470, finish: Finish::Enamel });
    kit::text(c, 372.0, 5.0, "MERRIDEW  SD-70", 3.6, INK, Align::Right);
    // the numbers, on the arc of the divide's detents (the handle's sweep is -135 to +135 degrees)
    let radius = 28.0;
    for (i, number) in NUMBERS.iter().enumerate() {
        let a = (-135.0 + 270.0 * i as f32 / 7.0).to_radians();
        let x = DIVIDE_X + radius * a.sin();
        let y = KNOB_Y - radius * a.cos();
        kit::text(c, x, y - 2.0, number, 3.6, INK, Align::Center);
    }
    kit::text(c, DIVIDE_X, 63.0, "DIVIDE", 4.0, INK, Align::Center);
    // the gate's scale, round its knob
    kit::scale(c, (GATE_X, KNOB_Y), 19.0, 11, 2.4, INK);
    kit::scale_labels(c, (GATE_X, KNOB_Y), 26.0, &GATE_LABELS, 3.4, INK);
    kit::text(c, GATE_X, 63.0, "GATE", 4.0, INK, Align::Center);
    for (y, name) in LAMP_Y.iter().zip(["IN", "OUT"]) {
        kit::text(c, LAMP_X + 9.0, y - 2.0, name, 3.8, DIM, Align::Left);
    }
}

/// The level of a peak on the lamps' scale: 0 at -60 dB and under, 1 at full scale
fn lamp_level(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    (1.0 + 20.0 * peak.log10() / DARK_DB).clamp(0.0, 1.0)
}

/// The IN and OUT lamps, lit by the frame's peaks
fn draw_lamps(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::led(c, LAMP_X, LAMP_Y[0], LAMP_R, LAMP_IN, lamp_level(cx.live(0, 0.0)));
    kit::led(c, LAMP_X, LAMP_Y[1], LAMP_R, LAMP_OUT, lamp_level(cx.live(1, 0.0)));
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Half),
    background: None,
    view_backgrounds: &[],
    fill: 0x2a7470,
    controls: vec![
        kit::backdrop(380.0, 70.0, draw_face),
        kit::live("levels", 0.0, 0.0, 380.0, 70.0, &[], draw_lamps),
        kit::knob("denominator", DIVIDE_X, KNOB_Y, DIVIDE, 1.0, "Divide", ""),
        kit::knob("deadBand", GATE_X, KNOB_Y, GATE, 1.0, "Gate", "dB"),
    ],
    labels: vec![],
    file_drop: None,
});
