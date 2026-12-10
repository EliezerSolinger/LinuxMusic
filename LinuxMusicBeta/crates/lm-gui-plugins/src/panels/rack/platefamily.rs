//! Plate and freeverb family's rack face: the ORRIN PR-72 "Plate & Freeverb", a 1970s budget rackmount reverb, 3U. A
//! dark oxblood wrinkle-finish panel with cream silk screen; the model selector at the left (four detents: the Dattorro
//! plate, its stereo version, the Freeverb and the steel plate) and the three groups of knobs of the models: the
//! Dattorro's (BANDWIDTH, TAIL, DAMPING, BLEND, PRE-DELAY, FREEZE, DUCK), the Freeverb's (FREEZE, ROOM, DAMPING, WET,
//! DRY, WIDTH, PRE-DELAY) and the steel plate's (TIME, DAMPING, WET). At the top right the duck's reduction as a row of
//! lit LEDs (the live frame), which stays dark for every model but the Dattorro.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "platefamily";

const PLATE: u32 = 0x4e2a24;
const INK: u32 = 0xeee3c8;
const DIM: u32 = 0xb8a68a;

/// The model's detents: the field `model`, in the plugin's order
const MODEL_KEYS: [&str; 4] = ["dattorro", "dattorroStereo", "freeverb", "steelPlate"];
const MODEL_LEGENDS: [&str; 4] = ["PLATE", "PLATE ST", "FREEVERB", "STEEL"];
/// The selector's knob: a stepped chrome dial with four detents
const MODEL_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x2a2624, 0xeee3c8).steps(4);
/// The Dattorro's knobs: brushed knurled aluminium (the plate's own knobs)
const DT_KNOB: RackKnob = RackKnob::new(KnobKind::Knurled, 30, 0xc3c8ce, 0x1c1c1c);
/// The Freeverb's knobs: black skirted, a cream line
const FV_KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 30, 0x1e1f22, 0xeee3c8);
/// The steel plate's: small capped knobs
const PL_KNOB: RackKnob = RackKnob::new(KnobKind::Capped, 28, 0x8e949c, 0x1b1b1b);

/// The rows: the knobs' centres' y, the groups' legends and rules
const ROW_A: f32 = 96.0;
const ROW_B: f32 = 176.0;
const LEGEND_A: f32 = 66.0;
const LEGEND_B: f32 = 136.0;
/// The columns of the two rows (the centres' x), seven to a row
const COLUMNS: [f32; 7] = [160.0, 218.0, 276.0, 334.0, 392.0, 450.0, 508.0];

/// Dattorro row: parameter, name, unit, wheel step; the switch is in the row's fifth place (freeze)
const DT_ROW: [(&str, &str, &str, f64); 7] = [
    ("dtBandwidth", "BANDWIDTH", "", 0.01),
    ("dtTail", "TAIL", "", 0.01),
    ("dtDamping", "DAMPING", "", 0.01),
    ("dtBlend", "BLEND", "", 0.01),
    ("dtPreDelay", "PRE-DELAY", "MS", 2.0),
    ("dtFreeze", "FREEZE", "", 1.0),
    ("dtDuck", "DUCK", "", 0.01),
];
/// Freeverb row
const FV_ROW: [(&str, &str, &str, f64); 7] = [
    ("fvFreeze", "FREEZE", "", 1.0),
    ("fvRoomSize", "ROOM", "", 0.01),
    ("fvDamping", "DAMPING", "", 0.01),
    ("fvWet", "WET", "", 0.01),
    ("fvDry", "DRY", "", 0.01),
    ("fvWidth", "WIDTH", "", 0.01),
    ("fvPreDelay", "PRE-DELAY", "MS", 2.0),
];
/// Steel plate's three, in the top band's right
const PL_ROW: [(&str, &str, &str, f64, f32); 3] =
    [("plTime", "TIME", "S", 0.1, 400.0), ("plDamping", "DAMPING", "", 0.01, 458.0), ("plWet", "WET", "", 0.01, 516.0)];
/// The model selector's centre and its legends' radius
const MODEL_AT: (f32, f32) = (66.0, 116.0);
/// The duck's window (its legend in it) and the LED bar in the window
const DUCK_WINDOW: (f32, f32, f32, f32) = (566.0, 38.0, 172.0, 66.0);
const DUCK_BAR: (f32, f32, f32, f32) = (582.0, 64.0, 140.0, 12.0);
const DUCK_SEGMENTS: u32 = 12;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });
    // the maker and the model, in the silk screen of the upper left
    kit::text_bold(c, 18.0, 9.0, "ORRIN", 14.0, INK, Align::Left);
    kit::rule(c, (18.0, 27.0), (120.0, 27.0), 0.8, DIM);
    kit::text(c, 18.0, 31.0, "PR-72 PLATE & FREEVERB", 4.2, INK, Align::Left);
    kit::text(c, 18.0, 39.0, "STEREO REVERBERATION UNIT", 3.4, DIM, Align::Left);
    // the model selector's legends round its dial
    kit::text(c, MODEL_AT.0, 62.0, "MODEL", 3.8, INK, Align::Center);
    for (k, label) in MODEL_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 90.0 * k as f32;
        let p = kit::polar(MODEL_AT, angle, 34.0);
        kit::text(c, p.0, p.1 - 1.8, label, 3.0, if k == 0 { INK } else { DIM }, Align::Center);
    }
    // the group legends and rules
    kit::text(c, 140.0, LEGEND_A - 9.0, "DATTORRO PLATE", 4.4, INK, Align::Left);
    kit::rule(c, (140.0, LEGEND_A + 3.0), (540.0, LEGEND_A + 3.0), 0.6, DIM);
    kit::text(c, 140.0, LEGEND_B - 9.0, "FREEVERB", 4.4, INK, Align::Left);
    kit::rule(c, (140.0, LEGEND_B + 3.0), (540.0, LEGEND_B + 3.0), 0.6, DIM);
    kit::text(c, 441.0, 4.0, "STEEL PLATE", 4.4, INK, Align::Center);
    kit::rule(c, (352.0, 13.0), (530.0, 13.0), 0.6, DIM);
    let (wx, wy, ww, wh) = DUCK_WINDOW;
    kit::window(c, wx, wy, ww, wh, 3.0, 0x231a16);
    kit::text(c, wx + ww / 2.0, wy + 6.0, "DUCK REDUCTION", 4.0, INK, Align::Center);
    // the names under the knobs
    for (x, (_, name, _, _)) in COLUMNS.iter().zip(DT_ROW) {
        kit::text(c, *x, ROW_A + 19.0, name, 3.6, INK, Align::Center);
    }
    for (x, (_, name, _, _)) in COLUMNS.iter().zip(FV_ROW) {
        kit::text(c, *x, ROW_B + 19.0, name, 3.6, INK, Align::Center);
    }
    for (_, name, _, _, x) in PL_ROW {
        kit::text(c, x, 50.0, name, 3.6, INK, Align::Center);
    }
    // the duck's scale under its bar
    kit::text(c, DUCK_BAR.0, DUCK_BAR.1 + DUCK_BAR.3 + 5.0, "0", 3.4, DIM, Align::Left);
    kit::text(c, DUCK_BAR.0 + DUCK_BAR.2, DUCK_BAR.1 + DUCK_BAR.3 + 5.0, "FULL", 3.4, DIM, Align::Right);
    // the plaque, the screws
    kit::round_rect(c, 596.0, 186.0, 128.0, 9.0, 1.5, Rgba::rgb(196, 186, 160));
    kit::text(c, 660.0, 188.0, "SER. NO. 4471-07", 3.0, 0x3a2a20, Align::Center);
    kit::screw(c, 22.0, 186.0, 1.4, 40.0);
    kit::screw(c, 738.0, 186.0, 1.4, 130.0);
}

/// The duck's reduction (the live frame's value 0 to 1) as a row of LEDs
fn draw_duck(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    // (the surface's own origin is its top left: the bar sits at the margin it was given)
    let (_, _, w, h) = DUCK_BAR;
    kit::led_bar(c, 2.0, 2.0, w, h, DUCK_SEGMENTS, cx.live(0, 0.0).clamp(0.0, 1.0), 0.75, 0.95);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (x, y, w, h) = DUCK_BAR;
    let mut controls = vec![
        kit::backdrop(760.0, 210.0, draw_face),
        kit::live("duck", x - 2.0, y - 2.0, w + 4.0, h + 4.0, &[], draw_duck),
    ];
    controls.push(kit::knob("model", MODEL_AT.0, MODEL_AT.1, MODEL_KNOB, 1.0, "Model", "").choices(&MODEL_KEYS));
    for (x, (key, name, unit, step)) in COLUMNS.iter().zip(DT_ROW) {
        let control = if key == "dtFreeze" {
            kit::switch(key, *x, ROW_A, SwitchKind::Lever, 0xeee3c8, name)
        } else {
            kit::knob(key, *x, ROW_A, DT_KNOB, step, name, unit)
        };
        controls.push(control);
    }
    for (x, (key, name, unit, step)) in COLUMNS.iter().zip(FV_ROW) {
        let control = if key == "fvFreeze" {
            kit::switch(key, *x, ROW_B, SwitchKind::Lever, 0xeee3c8, name)
        } else {
            kit::knob(key, *x, ROW_B, FV_KNOB, step, name, unit)
        };
        controls.push(control);
    }
    for (key, name, unit, step, x) in PL_ROW {
        controls.push(kit::knob(key, x, 34.0, PL_KNOB, step, name, unit));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
