//! Stereo Image Tools' rack face: "ASTRAFON SM-70 STEREO IMAGE MATRIX", a broadcast mastering matrix of the seventies,
//! 3U full width. A brushed aluminium plate with black silk screen and black knurled knobs. Top left, the M/S matrix:
//! two console faders (mid, side, in dB) and the solo selector. Then the pan (pan, width, delay, a mono switch), and
//! the karaoke (the vocal gain of the centre, its bass keep switch and the split). Bottom: the spatial and decode
//! widths, and the mode selector that chooses the unit's five plugins. Red console caps mark the two matrix faders.
//! A neon lamp at the top right. The face has no live frame: the unit has no meters.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SliderCap, SliderSlot, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "stereoimage";

const PLATE: u32 = 0xbcc0c2;
const INK: u32 = 0x1a1a1a;
const RED: u32 = 0xc0392b;
const KNOB: u32 = 0x222222;
const MARK: u32 = 0xf2efe6;

/// The matrix faders: their centres, their box's width and top, and their height
const MID_X: f32 = 52.0;
const SIDE_X: f32 = 96.0;
const FADER_W: f32 = 28.0;
const FADER_TOP: f32 = 26.0;
const FADER_H: f32 = 94.0;

/// The top band's knobs, on one line (y 66), and their legends (y 112)
const TOP_Y: f32 = 66.0;
const LEGEND_Y: f32 = 112.0;
const SOLO_X: f32 = 160.0;
const PAN_X: f32 = 250.0;
const WIDTH_X: f32 = 308.0;
const TIME_X: f32 = 366.0;
const MONO_X: f32 = 408.0;
const VOCAL_X: f32 = 455.0;
const KEEP_X: f32 = 500.0;
const SPLIT_X: f32 = 546.0;

/// The bottom band: its rule, the spatial and decode widths, and the mode selector
const BOTTOM_RULE: f32 = 140.0;
const BOTTOM_Y: f32 = 180.0;
const BOTTOM_LEGEND_Y: f32 = 204.0;
const SPATIAL_X: f32 = 80.0;
const DECODE_X: f32 = 170.0;
const MODE_X: f32 = 400.0;
const MODE_Y: f32 = 182.0;

const KNOB_SMALL: RackKnob = RackKnob::new(KnobKind::Fluted, 34, KNOB, MARK);
const KNOB_LARGE: RackKnob = RackKnob::new(KnobKind::Fluted, 36, KNOB, MARK);
const SOLO_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, KNOB, INK).steps(3);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 40, KNOB, INK).steps(5);

const SOLO_LABELS: [&str; 3] = ["OFF", "MID", "SIDE"];
const MODE_LABELS: [&str; 5] = ["PAN", "KAR", "SPA", "ENC", "DEC"];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Brushed });
    for (x, y) in [(10.0, 10.0), (750.0, 10.0), (10.0, 200.0), (750.0, 200.0)] {
        kit::screw(c, x, y, 2.4, 40.0);
    }
    // the sections' headers, each over a rule that stops short of its name
    header(c, 107.0, "MATRIX", 14.0, 200.0, 9.0);
    header(c, 315.0, "PAN", 212.0, 418.0, 9.0);
    header(c, 505.0, "KARAOKE", 430.0, 580.0, 9.0);
    // the matrix's faders and the solo selector
    kit::text(c, MID_X, LEGEND_Y + 12.0, "MID dB", 3.6, INK, Align::Center);
    kit::text(c, SIDE_X, LEGEND_Y + 12.0, "SIDE dB", 3.6, INK, Align::Center);
    kit::text(c, SOLO_X, LEGEND_Y + 12.0, "SOLO", 3.6, INK, Align::Center);
    kit::scale_labels(c, (SOLO_X, TOP_Y), f32::from(SOLO_KNOB.d) / 2.0 + 9.0, &SOLO_LABELS, 3.0, INK);
    // the pan's legends
    kit::text(c, PAN_X, LEGEND_Y, "PAN", 3.6, INK, Align::Center);
    kit::text(c, WIDTH_X, LEGEND_Y, "WIDTH", 3.6, INK, Align::Center);
    kit::text(c, TIME_X, LEGEND_Y, "DELAY ms", 3.6, INK, Align::Center);
    kit::text(c, MONO_X, LEGEND_Y, "MONO", 3.6, INK, Align::Center);
    // the karaoke's legends
    kit::text(c, VOCAL_X, LEGEND_Y, "CENTRE dB", 3.6, INK, Align::Center);
    kit::text(c, KEEP_X, LEGEND_Y, "KEEP BASS", 3.6, INK, Align::Center);
    kit::text(c, SPLIT_X, LEGEND_Y, "SPLIT Hz", 3.6, INK, Align::Center);
    // the divisions between the sections, and the rule of the bottom band
    kit::rule(c, (206.0, 20.0), (206.0, 122.0), 0.8, INK);
    kit::rule(c, (424.0, 20.0), (424.0, 122.0), 0.8, INK);
    kit::rule(c, (588.0, 20.0), (588.0, 122.0), 0.8, INK);
    kit::rule(c, (14.0, BOTTOM_RULE), (746.0, BOTTOM_RULE), 0.8, INK);
    // the bottom band: the spatial and decode widths, and the mode
    header(c, 125.0, "SPATIAL AND DECODE", 14.0, 236.0, BOTTOM_RULE + 9.0);
    kit::text(c, SPATIAL_X, BOTTOM_LEGEND_Y, "SPATIAL", 3.6, INK, Align::Center);
    kit::text(c, DECODE_X, BOTTOM_LEGEND_Y, "DECODE", 3.6, INK, Align::Center);
    header(c, MODE_X, "MODE", 330.0, 470.0, BOTTOM_RULE + 9.0);
    kit::scale_labels(c, (MODE_X, MODE_Y), f32::from(MODE_KNOB.d) / 2.0 + 6.0, &MODE_LABELS, 3.0, INK);
    // the maker and the model, top right, and the unit's serial
    kit::text_bold(c, 606.0, 56.0, "ASTRAFON", 9.0, INK, Align::Left);
    kit::rule(c, (606.0, 66.0), (706.0, 66.0), 0.8, INK);
    kit::text(c, 606.0, 77.0, "SM-70 STEREO IMAGE MATRIX", 3.4, INK, Align::Left);
    kit::text(c, 746.0, 77.0 + 9.0, "NO. 0170", 3.2, INK, Align::Right);
    // the power: a neon lamp, lit while the rack is on
    kit::neon(c, 728.0, 26.0, 5.0, 1.0);
    kit::text(c, 728.0, 35.0, "POWER", 3.4, INK, Align::Center);
}

/// A section's header at height `y` (its rule at `y`, its name just above), over a rule that stops short of the name,
/// between `left` and `right`
fn header(c: &mut Canvas, x: f32, name: &str, left: f32, right: f32, y: f32) {
    let half = kit::text_width(name, 4.0) / 2.0 + 4.0;
    kit::rule(c, (left, y), (x - half, y), 0.8, INK);
    kit::rule(c, (x + half, y), (right, y), 0.8, INK);
    kit::text(c, x, y - 3.5, name, 4.0, INK, Align::Center);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 210.0, draw_face)];
    controls.push(kit::slider_styled(
        "midGain",
        MID_X - FADER_W / 2.0,
        FADER_TOP,
        FADER_W,
        FADER_H,
        SliderCap::Console,
        SliderSlot::Scaled,
        RED,
        "Mid gain",
    ));
    controls.push(kit::slider_styled(
        "sideGain",
        SIDE_X - FADER_W / 2.0,
        FADER_TOP,
        FADER_W,
        FADER_H,
        SliderCap::Console,
        SliderSlot::Scaled,
        RED,
        "Side gain",
    ));
    controls.push(kit::knob("solo", SOLO_X, TOP_Y, SOLO_KNOB, 1.0, "Solo", "").choices(&["off", "mid", "side"]));
    controls.push(kit::knob("pan", PAN_X, TOP_Y, KNOB_SMALL, 0.02, "Pan", ""));
    controls.push(kit::knob("panWidth", WIDTH_X, TOP_Y, KNOB_SMALL, 0.02, "Width", ""));
    controls.push(kit::knob("panTime", TIME_X, TOP_Y, KNOB_SMALL, 0.4, "Delay", "ms"));
    controls.push(kit::switch("panMono", MONO_X, TOP_Y, SwitchKind::BatToggle, RED, "Mono"));
    controls.push(kit::knob("vocal", VOCAL_X, TOP_Y, KNOB_SMALL, 1.0, "Centre", "dB"));
    controls.push(kit::switch("bassKeep", KEEP_X, TOP_Y, SwitchKind::BatToggle, RED, "Keep bass"));
    controls.push(kit::knob("bassSplit", SPLIT_X, TOP_Y, KNOB_SMALL, 4.0, "Split", "Hz"));
    controls.push(kit::knob("spatialWidth", SPATIAL_X, BOTTOM_Y, KNOB_LARGE, 8.0, "Spatial width", ""));
    controls.push(kit::knob("decodeWidth", DECODE_X, BOTTOM_Y, KNOB_LARGE, 0.02, "Decode width", ""));
    controls.push(kit::knob("mode", MODE_X, MODE_Y, MODE_KNOB, 1.0, "Mode", "").choices(&[
        "pan",
        "karaoke",
        "spatialiser",
        "encode",
        "decode",
    ]));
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
