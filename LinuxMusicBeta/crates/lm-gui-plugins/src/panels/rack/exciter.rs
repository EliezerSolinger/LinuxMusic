//! Exciter's rack face: "ORLUMEN, Brilliance Exciter Model X-8", a studio harmonic enhancer of the early eighties,
//! 1U. Deep petrol-green anodized plate, orange silk screen, round orange skirted knobs in two groups (HIGH BAND:
//! TUNE, DRIVE, MIX; LOW END: TUNE, AMOUNT), three little LED ladders fed by the plugin's live frame (the high band
//! going into the generator, what the high section adds, what the low section adds: the peaks of the last block) and
//! two lit push buttons (SOLO, which takes the dry away to hear only what is added, and LINK, the two sides sharing
//! one push). All its seven controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "exciter";

const PLATE: u32 = 0x1f4046;
const INK: u32 = 0xf3a95c;
const DIM: u32 = 0x9dbab4;
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 32, 0xdc7a2e, 0xfff2dc);
const KNOB_Y: f32 = 39.0;
/// The knobs: centre, name, the legends at the two ends of the scale
const HIGH: [(f32, &str, &str, &str); 3] =
    [(232.0, "TUNE", "1K", "10K"), (306.0, "DRIVE", "MIN", "MAX"), (380.0, "MIX", "0", "100")];
const LOW: [(f32, &str, &str, &str); 2] = [(462.0, "TUNE", "30", "200"), (536.0, "AMOUNT", "0", "100")];
/// The three ladders: their window's left edge and width, and the top of each, the legends at their left
const LADDER_X: f32 = 596.0;
const LADDER_W: f32 = 70.0;
const LADDER_Y: [f32; 3] = [18.0, 31.0, 44.0];
const LADDER_H: f32 = 7.0;
const BUTTON_Y: f32 = 33.0;
const BUTTONS: [(f32, &str); 2] = [(702.0, "SOLO"), (736.0, "LINK")];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker, the model, an engraved plaque
    kit::text_bold(c, 18.0, 12.0, "ORLUMEN", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 33.0), (176.0, 33.0), 0.8, DIM);
    kit::text(c, 18.0, 38.0, "BRILLIANCE EXCITER", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 48.0, "MODEL X-8", 4.2, INK, Align::Left);
    kit::text(c, 18.0, 58.0, "HARMONIC ENHANCER", 3.6, DIM, Align::Left);
    kit::round_rect(c, 126.0, 46.0, 50.0, 15.0, 1.5, crate::raster::Rgba::alpha(0, 0, 0, 90));
    kit::text(c, 151.0, 49.0, "SER. 0418", 3.6, DIM, Align::Center);
    kit::text(c, 151.0, 55.0, "19 IN  1U", 3.5, DIM, Align::Center);
    // the groups
    for (group, first, last, name) in [(0, 196.0, 416.0, "HIGH BAND"), (1, 424.0, 574.0, "LOW END")] {
        let _ = group;
        kit::rule(c, (first, 66.0), (last, 66.0), 0.6, DIM);
        kit::text(c, (first + last) / 2.0, 62.0, name, 3.6, DIM, Align::Center);
    }
    for (x, name, low, high) in HIGH.iter().chain(LOW.iter()).copied() {
        kit::scale(c, (x, KNOB_Y), 20.5, 11, 2.4, INK);
        kit::text(c, x, 4.0, name, 4.6, INK, Align::Center);
        kit::text(c, x - 27.0, KNOB_Y + 14.0, low, 3.8, DIM, Align::Center);
        kit::text(c, x + 27.0, KNOB_Y + 14.0, high, 3.8, DIM, Align::Center);
    }
    // the ladders' window and their legends
    kit::window(
        c,
        LADDER_X - 4.0,
        LADDER_Y[0] - 4.0,
        LADDER_W + 8.0,
        LADDER_Y[2] + LADDER_H - LADDER_Y[0] + 8.0,
        2.0,
        0x07100f,
    );
    for (y, name) in LADDER_Y.iter().zip(["BAND", "ADD HI", "ADD LO"]) {
        kit::text(c, LADDER_X - 8.0, y + 1.0, name, 3.6, INK, Align::Right);
    }
    kit::text(c, LADDER_X + LADDER_W / 2.0, 62.0, "LEVEL  DB FS", 3.6, DIM, Align::Center);
    for (x, name) in BUTTONS {
        kit::text(c, x, 50.0, name, 3.8, INK, Align::Center);
    }
    kit::rule(c, (684.0, 66.0), (754.0, 66.0), 0.6, DIM);
    kit::text(c, 719.0, 62.0, "MONITOR", 3.6, DIM, Align::Center);
    kit::screw(c, 8.0, 6.0, 2.6, 20.0);
    kit::screw(c, 752.0, 6.0, 2.6, 130.0);
    kit::screw(c, 8.0, 64.0, 2.6, 75.0);
    kit::screw(c, 752.0, 64.0, 2.6, 40.0);
}

/// The three ladders: each the peak of its signal since the last frame, held a moment, over 48 dB
fn draw_ladders(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (i, y) in LADDER_Y.iter().enumerate() {
        let level = kit::meter_level(kit::held(cx, i, 1.2), 48.0);
        kit::led_bar(c, 0.0, y - LADDER_Y[0], cx.w, LADDER_H, 14, level, 0.72, 0.93);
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
        kit::live("ladders", LADDER_X, LADDER_Y[0], LADDER_W, LADDER_Y[2] + LADDER_H - LADDER_Y[0], &[], draw_ladders),
        kit::knob("tune", HIGH[0].0, KNOB_Y, KNOB, 50.0, "Tune", "Hz").log(),
        kit::knob("drive", HIGH[1].0, KNOB_Y, KNOB, 1.0, "Drive", "%"),
        kit::knob("mix", HIGH[2].0, KNOB_Y, KNOB, 1.0, "Mix", "%"),
        kit::knob("lowtune", LOW[0].0, KNOB_Y, KNOB, 2.0, "Low tune", "Hz").log(),
        kit::knob("low", LOW[1].0, KNOB_Y, KNOB, 1.0, "Low amount", "%"),
        kit::switch("solo", BUTTONS[0].0, BUTTON_Y, SwitchKind::LitButton, 0xffb020, "Solo"),
        kit::switch("link", BUTTONS[1].0, BUTTON_Y, SwitchKind::LitButton, 0x58d0a0, "Link"),
    ],
    labels: vec![],
    file_drop: None,
});
