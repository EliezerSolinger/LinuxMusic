//! De-esser's rack face: a studio dynamics box of the eighties, 1U. Dark brown anodized plate, gold silk screen,
//! cream-capped knobs, a row of red LEDs for the gain reduction (the plugin's live frame: the gain on the upper
//! band of each side) and three lit push buttons. All its six controls are on the face.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "deesser";

const INK: u32 = 0xe2c684;
const DIM: u32 = 0xa08a5c;
const KNOB: RackKnob = RackKnob::new(KnobKind::Capped, 30, 0xe6dcc2, 0x2a1c14);
const KNOB_Y: f32 = 39.0;
/// The knobs: centre, name, the legends at the two ends of the scale
const KNOBS: [(f32, &str, &str, &str); 3] =
    [(262.0, "SENSE", "MIN", "MAX"), (352.0, "DEPTH", "0", "24"), (442.0, "TUNE", "2K", "12K")];
const METER: (f32, f32, f32, f32) = (506.0, 30.0, 104.0, 10.0);
const BUTTON_Y: f32 = 33.0;
const BUTTONS: [(f32, &str); 3] = [(652.0, "LISTEN"), (692.0, "SOFT"), (732.0, "STEREO")];
/// The meter's full length (dB)
const RANGE: f32 = 24.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x3a2a22, finish: Finish::Anodized });
    kit::text_bold(c, 18.0, 13.0, "SIBILEX", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 34.0), (176.0, 34.0), 0.8, DIM);
    kit::text(c, 18.0, 39.0, "DE-ESSER  MODEL S-3", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 50.0, "SIBILANCE CONTROLLER", 3.8, DIM, Align::Left);
    for (x, name, low, high) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.5, 11, 2.4, INK);
        kit::text(c, x, 4.0, name, 4.6, INK, Align::Center);
        kit::text(c, x - 30.0, KNOB_Y + 14.0, low, 3.8, DIM, Align::Center);
        kit::text(c, x + 30.0, KNOB_Y + 14.0, high, 3.8, DIM, Align::Center);
    }
    kit::text(c, KNOBS[1].0 + 30.0, KNOB_Y + 20.0, "DB", 3.5, DIM, Align::Center);
    kit::text(c, KNOBS[2].0, 61.0, "HZ", 3.5, DIM, Align::Center);
    // the meter: its window, the decibels over it
    kit::window(c, METER.0 - 4.0, METER.1 - 4.0, METER.2 + 8.0, METER.3 + 8.0, 2.0, 0x0a0706);
    for (k, label) in ["0", "6", "12", "18", "24"].into_iter().enumerate() {
        let x = METER.0 + METER.2 * k as f32 / 4.0;
        kit::text(c, x, 16.0, label, 3.6, DIM, Align::Center);
    }
    kit::text(c, METER.0 + METER.2 / 2.0, 50.0, "GAIN REDUCTION  DB", 4.0, INK, Align::Center);
    for (x, name) in BUTTONS {
        kit::text(c, x, 50.0, name, 3.8, INK, Align::Center);
    }
    kit::rule(c, (634.0, 61.0), (750.0, 61.0), 0.6, DIM);
    kit::text(c, 692.0, 63.0, "MODE", 3.5, DIM, Align::Center);
}

/// How far the upper band is turned down now (the side turned down more), on a row of red LEDs
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let gain = cx.live(0, 1.0).min(cx.live(1, 1.0)).clamp(1e-4, 1.0);
    let down = -20.0 * gain.log10();
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 16, (down / RANGE).clamp(0.0, 1.0), 0.0, 0.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0x3a2a22,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("sense", KNOBS[0].0, KNOB_Y, KNOB, 1.0, "Sense", "%"),
        kit::knob("depth", KNOBS[1].0, KNOB_Y, KNOB, 1.0, "Depth", "%"),
        kit::knob("tune", KNOBS[2].0, KNOB_Y, KNOB, 100.0, "Tune", "Hz").log(),
        kit::switch("listen", BUTTONS[0].0, BUTTON_Y, SwitchKind::LitButton, 0xffb020, "Listen"),
        kit::switch("soft", BUTTONS[1].0, BUTTON_Y, SwitchKind::LitButton, 0x40d060, "Soft"),
        kit::switch("stereo", BUTTONS[2].0, BUTTON_Y, SwitchKind::LitButton, 0x40a0ff, "Stereo"),
    ],
    labels: vec![],
    file_drop: None,
});
