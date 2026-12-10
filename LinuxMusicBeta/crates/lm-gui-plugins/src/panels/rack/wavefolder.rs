//! Wave Folder and Fracture's rack face: "RELVEK FF-80 FOLD / FRACTURE UNIT", an 80s industrial waveshaper in a studio
//! rack, 3U full width. A charcoal wrinkle-paint front with white silk screen, soft-touch black knobs with white marks
//! and a few orange lit legends. The nine modes sit in two rows of sections, each under its own legend (FOLDOVER,
//! SINUS, CROSSOVER, DIODE, POINTER on the top row; SHAPER, DISINTEGRATOR, SINEFOLD, CLIP below), the mode dial and the
//! oversampling dial on the left, the printed list of the modes beside the mode dial. The live meter (top right) shows
//! the input's and the output's peaks and how often the mode is engaged (the clipper over its ceiling, the
//! disintegrator dropping or multiplying a half wave). Every parameter and field of the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "wavefolder";

const INK: u32 = 0xe9e6dc;
const SOFT: u32 = 0x9d9a90;
const ORANGE: u32 = 0xe8763a;

const PLATE: u32 = 0x3b3d41;

/// The mode dial: a black dial with an orange mark
const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 44, 0x1d1e20, 0xe8763a);
/// The oversampling dial, a smaller one
const DIAL_SMALL: RackKnob = RackKnob::new(KnobKind::Dial, 26, 0x1d1e20, 0xe8763a);
/// The soft-touch knobs of the 80s: rubber, a white point
const RUBBER: RackKnob = RackKnob::new(KnobKind::SoftTouch, 30, 0x2a2b2e, 0xf2efe6);
/// The stepped knob of the sine folds (eight positions)
const STEP: RackKnob = RackKnob::new(KnobKind::Stepped, 28, 0xd9d6cc, 0x2a2b2e).steps(8);

/// Knob rows (centres) and the columns
const ROW1: f32 = 100.0;
const ROW2: f32 = 172.0;
const TITLE1: f32 = 52.0;
const TITLE2: f32 = 134.0;
const MODE_X: f32 = 46.0;
const OVER_X: f32 = 46.0;
const OVER_Y: f32 = 172.0;
/// The meter: left, top, width, height
const METER: (f32, f32, f32, f32) = (608.0, 80.0, 136.0, 46.0);

const MODES: [&str; 9] =
    ["foldover", "sinus", "crossover", "diode", "pointer", "shaper", "disintegrator", "sinefold", "clip"];
const OVERS: [&str; 2] = ["off", "x2"];

/// The mode names, in the order of the dial, printed beside it
const MODE_NAMES: [&str; 9] =
    ["FOLDOVER", "SINUS", "CROSSOVER", "DIODE", "POINTER", "SHAPER", "DISINTEGRATOR", "SINEFOLD", "CLIP"];

/// The rubber panel's silk screen: the maker, the model, the unit's name, the mode list, and the section legends
fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });
    // the maker and the model, top left; the unit's name, top right
    kit::text_bold(c, 16.0, 10.0, "RELVEK", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 25.0), (100.0, 25.0), 0.9, INK);
    kit::text(c, 16.0, 29.0, "FF-80 FOLD / FRACTURE UNIT", 3.8, SOFT, Align::Left);
    kit::text(c, 744.0, 12.0, "WAVE FOLDER AND FRACTURE", 4.4, INK, Align::Right);
    kit::text(c, 744.0, 19.0, "NINE WAVESHAPERS  /  ONE CHASSIS", 3.4, SOFT, Align::Right);

    // the mode dial and its list, the oversampling dial
    kit::text_bold(c, MODE_X, 74.0, "MODE", 4.2, INK, Align::Center);
    for (k, name) in MODE_NAMES.iter().enumerate() {
        kit::text(c, 84.0, 66.0 + 8.0 * k as f32, name, 3.4, if k == 8 { ORANGE } else { INK }, Align::Left);
    }
    kit::text_bold(c, OVER_X, OVER_Y - 24.0, "OVERSAMPLE", 3.8, INK, Align::Center);
    kit::text(c, OVER_X, OVER_Y + 20.0, "OFF / X2", 3.2, SOFT, Align::Center);

    // the sections of the top row: the foldover, the sine, the crossover, the diode, the pointer
    section(c, 198.0, TITLE1, "FOLDOVER", 62.0);
    section(c, 284.0, TITLE1, "SINUS", 0.0);
    section(c, 368.0, TITLE1, "CROSSOVER", 60.0);
    section(c, 452.0, TITLE1, "DIODE", 0.0);
    section(c, 536.0, TITLE1, "POINTER", 60.0);
    // the second row: the shaper, the disintegrator, the sine fold, the clipper
    section(c, 198.0, TITLE2, "SHAPER", 50.0);
    section(c, 312.0, TITLE2, "DISINTEGRATOR", 50.0);
    section(c, 452.0, TITLE2, "SINEFOLD", 60.0);
    section(c, 592.0, TITLE2, "CLIP", 90.0);

    // the legend under each knob (the knob's own name is the plugin's; these are the silk screen's)
    for (x, name) in [
        (170.0, "DRIVE"),
        (226.0, "SKEW"),
        (284.0, "WRAP"),
        (340.0, "AMOUNT"),
        (396.0, "SMOOTH"),
        (452.0, "CURVE"),
        (508.0, "CUTOFF"),
        (564.0, "MIX"),
    ] {
        kit::text(c, x, ROW1 + 22.0, name, 3.6, INK, Align::Center);
    }
    for (x, name) in [
        (170.0, "AMOUNT"),
        (226.0, "MORPH"),
        (284.0, "PROB"),
        (340.0, "MULT"),
        (424.0, "LIMIT"),
        (480.0, "FOLDS"),
        (536.0, "GAIN"),
        (592.0, "CEILING"),
        (648.0, "KNEE"),
    ] {
        kit::text(c, x, ROW2 + 22.0, name, 3.6, INK, Align::Center);
    }
    // the meter's title
    kit::text(c, METER.0 + METER.2 / 2.0, 70.0, "LEVEL AND ENGAGED", 3.6, SOFT, Align::Center);
}

/// A section's legend over its knobs, with a rule under it spanning `span` (to each side of the title's centre)
fn section(c: &mut Canvas, x: f32, y: f32, title: &str, span: f32) {
    kit::text_bold(c, x, y, title, 4.4, INK, Align::Center);
    if span > 0.0 {
        kit::rule(c, (x - span, y + 7.0), (x + span, y + 7.0), 0.6, SOFT);
    }
}

/// The live meter: the input's and the output's peaks as bars of LEDs, and the engaged share as a third
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (x, y, w, h) = (0.0, 0.0, METER.2, METER.3);
    kit::window(c, x, y, w, h, 2.0, 0x17181a);
    let rows = [("IN", cx.live(0, 0.0)), ("OUT", cx.live(1, 0.0)), ("ENG", cx.live(2, 0.0))];
    for (k, (name, level)) in rows.into_iter().enumerate() {
        let ry = y + 5.0 + 12.0 * k as f32;
        kit::text(c, x + 6.0, ry + 2.0, name, 3.4, INK, Align::Left);
        kit::led_bar(c, x + 34.0, ry, w - 44.0, 6.0, 30, level.clamp(0.0, 1.0), 0.7, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 210.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("mode", MODE_X, ROW1, DIAL, 1.0, "Mode", "").choices(&MODES),
        kit::knob("oversample", OVER_X, OVER_Y, DIAL_SMALL, 1.0, "Oversampling", "").choices(&OVERS),
        // the foldover, the sine, the crossover, the diode, the pointer
        kit::knob("foldDrive", 170.0, ROW1, RUBBER, 0.01, "Fold drive", ""),
        kit::knob("foldSkew", 226.0, ROW1, RUBBER, 0.01, "Fold skew", ""),
        kit::knob("sinWrap", 284.0, ROW1, RUBBER, 0.1, "Sine wrap", ""),
        kit::knob("xoverAmp", 340.0, ROW1, RUBBER, 0.001, "Crossover amplitude", ""),
        kit::knob("xoverSmooth", 396.0, ROW1, RUBBER, 0.01, "Crossover smoothing", ""),
        kit::knob("diodeMode", 452.0, ROW1, RUBBER, 0.05, "Diode mode", ""),
        kit::knob("pointCutoff", 508.0, ROW1, RUBBER, 1.0, "Pointer cutoff", "Hz").log(),
        kit::knob("pointWet", 564.0, ROW1, RUBBER, 0.01, "Pointer mix", ""),
        // the shaper, the disintegrator, the sine fold, the clipper
        kit::knob("shapeAmount", 170.0, ROW2, RUBBER, 0.1, "Shaper amount", ""),
        kit::knob("shapeMorph", 226.0, ROW2, RUBBER, 1.0, "Shaper morph", "%"),
        kit::knob("disProb", 284.0, ROW2, RUBBER, 0.01, "Disintegrator probability", ""),
        kit::knob("disMult", 340.0, ROW2, RUBBER, 0.01, "Disintegrator multiplier", ""),
        kit::knob("sineLimit", 424.0, ROW2, RUBBER, 0.01, "Sine limit", "").log(),
        kit::knob("sineFolds", 480.0, ROW2, STEP, 1.0, "Sine folds", "x"),
        kit::knob("clipGain", 536.0, ROW2, RUBBER, 0.5, "Clip gain", "dB"),
        kit::knob("clipCeiling", 592.0, ROW2, RUBBER, 0.1, "Clip ceiling", "dB"),
        kit::knob("clipKnee", 648.0, ROW2, RUBBER, 1.0, "Clip knee", "%"),
    ];
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls: std::mem::take(&mut controls),
        labels: vec![],
        file_drop: None,
    }
});
