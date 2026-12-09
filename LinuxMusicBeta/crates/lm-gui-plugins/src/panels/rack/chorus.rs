//! Chorus's rack face: a stereo ensemble box of the early eighties, 1U. Teal enamel plate, cream silk screen, black
//! ribbed knobs on printed scales in three groups (sweep, stereo, output), a chicken-head knob for the mode
//! (chorus, ensemble, vibrato), and a window with three amber lamps that follow the lines' sweeps (the plugin's live
//! frame: where each line's delay is in its sweep, -1 for a line not heard). All its six controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "chorus";

const PLATE: u32 = 0x3d7a73;
const INK: u32 = 0xf3ecd6;
const DIM: u32 = 0xc3d4c6;
const KNOB: RackKnob = RackKnob::new(KnobKind::Ribbed, 30, 0x16191a, 0xf3ecd6);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::ChickenHead, 30, 0xf0e6c8, 0x1a1c1c);
const KNOB_Y: f32 = 38.0;
/// The mode field's choices, in the order of the knob's travel
const MODES: [&str; 3] = ["chorus", "ensemble", "vibrato"];
/// Knobs: centre, legend, the words at the scale's two ends
const KNOBS: [(f32, &str, &str, &str); 5] = [
    (314.0, "RATE", "SLOW", "FAST"),
    (380.0, "DEPTH", "0", "MAX"),
    (446.0, "MANUAL", "2", "10 MS"),
    (632.0, "SPREAD", "MONO", "WIDE"),
    (704.0, "LEVEL", "0", "MAX"),
];
const MODE: (f32, f32) = (542.0, 40.0);
/// The lamps' window and the lamps' centres in it
const WINDOW: (f32, f32, f32, f32) = (206.0, 25.0, 60.0, 24.0);
const LAMPS: [f32; 3] = [12.0, 30.0, 48.0];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker's name and the model, at the left
    kit::text_bold(c, 18.0, 11.0, "VESPERINE", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (172.0, 31.0), 0.8, INK);
    kit::text(c, 18.0, 36.0, "STEREO ENSEMBLE", 5.0, INK, Align::Left);
    kit::text(c, 18.0, 46.0, "MODEL ST-80", 4.0, INK, Align::Left);
    kit::text(c, 18.0, 55.0, "BBD ANALOG CHORUS", 3.6, DIM, Align::Left);
    // the lamps' window: three lines
    kit::window(c, WINDOW.0 - 4.0, WINDOW.1 - 4.0, WINDOW.2 + 8.0, WINDOW.3 + 8.0, 3.0, 0x0c1110);
    for (k, x) in LAMPS.iter().enumerate() {
        kit::text(c, WINDOW.0 + x, 55.0, &(k + 1).to_string(), 4.0, INK, Align::Center);
    }
    kit::text(c, WINDOW.0 + WINDOW.2 / 2.0, 12.0, "LINES", 4.4, INK, Align::Center);
    // the groups, each under a line with its name
    for (from, to, name) in [(282.0, 478.0, "SWEEP"), (606.0, 730.0, "STEREO")] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
        kit::text(c, mid, 4.5, name, 4.0, INK, Align::Center);
    }
    for (x, name, lo, hi) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.0, 11, 2.4, INK);
        kit::text(c, x - 25.0, KNOB_Y + 12.0, lo, 3.6, INK, Align::Center);
        kit::text(c, x + 25.0, KNOB_Y + 12.0, hi, 3.6, INK, Align::Center);
        kit::text(c, x, KNOB_Y + 24.0, name, 4.4, INK, Align::Center);
    }
    // the mode: three stops of the chicken head, named
    kit::scale(c, MODE, 20.0, 3, 3.0, INK);
    kit::text(c, MODE.0 - 24.0, MODE.1 - 16.0, "CHORUS", 3.8, INK, Align::Right);
    kit::text(c, MODE.0, 11.0, "ENSEMBLE", 3.8, INK, Align::Center);
    kit::text(c, MODE.0 + 24.0, MODE.1 - 16.0, "VIBRATO", 3.8, INK, Align::Left);
    kit::text(c, MODE.0, KNOB_Y + 24.0, "MODE", 4.4, INK, Align::Center);
    // vibrato has no dry signal: LEVEL does nothing there
    kit::text(c, MODE.0 + 24.0, MODE.1 - 10.0, "WET ONLY", 3.5, DIM, Align::Left);
}

/// Where each of the three lines is in its sweep, on a lamp each: dark for a line not heard now, brighter the longer
/// its delay
fn draw_lamps(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (k, x) in LAMPS.iter().enumerate() {
        let position = cx.live(k, -1.0);
        let level = if position < 0.0 { 0.0 } else { 0.2 + 0.8 * position.clamp(0.0, 1.0) };
        kit::led(c, *x, cx.h / 2.0, 5.0, 0xffa41e, level);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::live("lamps", WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, &[], draw_lamps),
        kit::knob("rate", KNOBS[0].0, KNOB_Y, KNOB, 0.05, "Rate", "Hz").log(),
        kit::knob("depth", KNOBS[1].0, KNOB_Y, KNOB, 1.0, "Depth", "%"),
        kit::knob("manual", KNOBS[2].0, KNOB_Y, KNOB, 0.1, "Manual", "ms"),
        kit::knob("mode", MODE.0, MODE.1, MODE_KNOB, 1.0, "Mode", "").choices(&MODES),
        kit::knob("spread", KNOBS[3].0, KNOB_Y, KNOB, 1.0, "Spread", "%"),
        kit::knob("level", KNOBS[4].0, KNOB_Y, KNOB, 1.0, "Level", "%"),
    ],
    labels: vec![],
    file_drop: None,
});
