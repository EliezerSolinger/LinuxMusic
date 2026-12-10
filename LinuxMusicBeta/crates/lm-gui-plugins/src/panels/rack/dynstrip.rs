//! Dynamics Strip's rack face: a late-eighties modular studio strip, 3U full width, in slate anodizing with cream
//! silkscreen, soft-touch black knobs and amber square buttons. Its maker is an invented one (TERRANOVA, model TM-45).
//! Top row, the curve: THRESHOLD, RATIO, KNEE, MAKEUP; then the envelope: ATTACK, RELEASE, HOLD; then the GATE's RANGE.
//! Bottom row: the gate's KEY LF and KEY HF shelves, the KEY LISTEN and DUCK buttons, the six-step MODE switch (GATE,
//! COMP, EXP, LIMIT, H-GATE, CAPS) and the TRACKING switch (PEAK, RMS). At the left the live frame: a needle for the
//! gain reduction and a LED bar for the detector's level. Every parameter and every choice is on the face; the knobs a
//! mode does not use stay where they are, as in the unit's other faces.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "dynstrip";

const PLATE: u32 = 0x2e3b4a;
const INK: u32 = 0xe8e2cc;
const DIM: u32 = 0x9aa3ad;
const AMBER: u32 = 0xe0a030;
const KNOB: RackKnob = RackKnob::new(KnobKind::SoftTouch, 34, 0x1c1e22, 0xf2f0ea);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x2a2f36, 0xf2f0ea).steps(6);
const TRACK_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0x2a2f36, 0xf2f0ea).steps(2);
const ROW1: f32 = 78.0;
const ROW2: f32 = 164.0;
/// The meters' surface: x, y, w, h (the needle over the bar, in its own coordinates)
const METERS: (f32, f32, f32, f32) = (18.0, 30.0, 182.0, 170.0);
const MODE_AT: (f32, f32) = (560.0, ROW2);
const MODE_KEYS: [&str; 6] = ["gate", "compress", "expand", "limit", "hard_gate", "caps_compress"];
const MODE_LABELS: [&str; 6] = ["GATE", "COMP", "EXP", "LIMIT", "H-GATE", "CAPS"];
const TRACK_AT: (f32, f32) = (660.0, ROW2);
const TRACKING_KEYS: [&str; 2] = ["peak", "rms"];

/// A knob: centre, row, parameter, legend, the legends at its two ends, its knob, the wheel step, log, unit
type Knob = (f32, f32, &'static str, &'static str, &'static str, &'static str, RackKnob, f64, bool, &'static str);
const KNOBS: [Knob; 10] = [
    (236.0, ROW1, "threshold", "THRESHOLD", "-70", "20", KNOB, 0.5, false, "dB"),
    (298.0, ROW1, "ratio", "RATIO", "1", "20", KNOB, 0.05, true, ""),
    (360.0, ROW1, "knee", "KNEE", "1", "10", KNOB, 0.1, false, "dB"),
    (422.0, ROW1, "makeup", "MAKEUP", "0", "24", KNOB, 0.25, false, "dB"),
    (500.0, ROW1, "attack", "ATTACK", "0.01", "1S", KNOB, 0.05, true, "ms"),
    (562.0, ROW1, "release", "RELEASE", "2", "4S", KNOB, 10.0, true, "ms"),
    (624.0, ROW1, "hold", "HOLD", "2", "2S", KNOB, 5.0, true, "ms"),
    (704.0, ROW1, "range", "RANGE", "-90", "0", KNOB, 0.5, false, "dB"),
    (236.0, ROW2, "lfFc", "KEY LF", "34", "4.8K", KNOB, 1.0, true, "Hz"),
    (298.0, ROW2, "hfFc", "KEY HF", "240", "23K", KNOB, 100.0, true, "Hz"),
];

fn plain(legend: &'static str) -> &'static str {
    match legend {
        "THRESHOLD" => "Threshold",
        "RATIO" => "Ratio",
        "KNEE" => "Knee",
        "MAKEUP" => "Makeup",
        "ATTACK" => "Attack",
        "RELEASE" => "Release",
        "HOLD" => "Hold",
        "RANGE" => "Range",
        "KEY LF" => "Key low filter",
        _ => "Key high filter",
    }
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker and the model, top left, over the meters
    kit::text_bold(c, 18.0, 8.0, "TERRANOVA", 12.0, INK, Align::Left);
    kit::rule(c, (18.0, 24.0), (168.0, 24.0), 0.8, INK);
    kit::text(c, 18.0, 28.0, "DYNAMICS STRIP", 4.2, INK, Align::Left);
    kit::text_bold(c, 18.0, 36.0, "TM-45", 5.0, AMBER, Align::Left);
    // the group captions over the rows, with a fine rule under each
    let groups: [(f32, f32, &str); 5] = [
        (236.0, 422.0, "CURVE"),
        (500.0, 624.0, "ENVELOPE"),
        (704.0, 704.0, "GATE"),
        (560.0, 560.0, "MODE"),
        (660.0, 660.0, "TRACKING"),
    ];
    for (x0, x1, name) in groups {
        let (a, b) = ((x0 - 22.0).max(200.0), (x1 + 22.0).min(744.0));
        let y = if name == "MODE" || name == "TRACKING" { ROW2 - 48.0 } else { 12.0 };
        kit::rule(c, (a, y + 7.0), (b, y + 7.0), 0.6, DIM);
        kit::text(c, (x0 + x1) / 2.0, y, name, 3.8, INK, Align::Center);
    }
    // the detector's switches, their legends over them
    kit::text(c, 380.0, ROW2 - 40.0, "KEY", 3.8, INK, Align::Center);
    kit::rule(c, (352.0, ROW2 - 33.0), (408.0, ROW2 - 33.0), 0.6, DIM);
    // the knobs' scales and legends
    for (x, y, _, name, low, high, knob, _, _, _) in KNOBS {
        let r = knob.size().0 / 2.0 + 4.5;
        kit::scale(c, (x, y), r, 11, 2.4, INK);
        kit::text(c, x, y - r - 9.0, name, 4.2, INK, Align::Center);
        let (ex, ey) = (r * 0.75, r * 0.75 + 4.0);
        kit::text(c, x - ex, y + ey, low, 3.6, DIM, Align::Center);
        kit::text(c, x + ex, y + ey, high, 3.6, DIM, Align::Center);
    }
    // the mode's scale: six positions over 270 degrees, clockwise from the lower left
    let (mx, my) = MODE_AT;
    for (k, label) in MODE_LABELS.iter().enumerate() {
        let a = -135.0f32 + 54.0 * k as f32;
        let rad = a.to_radians();
        let (lx, ly) = (mx + 34.0 * rad.sin(), my - 34.0 * rad.cos());
        kit::text(c, lx, ly - 2.0, label, 3.4, INK, Align::Center);
    }
    // the tracking's two ends
    let (tx, ty) = TRACK_AT;
    kit::text(c, tx - 20.0, ty + 14.0, "PEAK", 3.4, DIM, Align::Center);
    kit::text(c, tx + 20.0, ty + 14.0, "RMS", 3.4, DIM, Align::Center);
    // the switches' legends under them
    kit::text(c, 380.0, ROW2 + 24.0, "LISTEN", 3.6, DIM, Align::Center);
    kit::text(c, 440.0, ROW2 + 24.0, "DUCK", 3.6, DIM, Align::Center);
    // the meters' bezel and legends, on the plate
    let (x, y, w, h) = METERS;
    kit::round_rect(c, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 3.0, Rgba::hex(0x101820));
}

/// The live frame: the needle at the gain reduction (no reduction at the left, 20 dB at the right), and the LED bar of
/// the detector's level (-60 dB at the left, 0 dB at the right). The frame holds the level and the gain in dB
fn draw_meters(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let level_db = cx.frame.first().copied().filter(|v| v.is_finite()).unwrap_or(-120.0);
    let gain_db = cx.frame.get(1).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    let reduction = (-gain_db).clamp(0.0, 20.0);
    kit::needle_meter(c, cx.w / 2.0, 66.0, 40.0, reduction / 20.0, 0xe9dfb6, "GAIN RED DB", 0.8);
    kit::text(c, cx.w / 2.0, 118.0, "GAIN REDUCTION", 3.8, INK, Align::Center);
    kit::text(c, 10.0, 132.0, "LEVEL", 3.8, INK, Align::Left);
    let level = ((level_db + 60.0) / 60.0).clamp(0.0, 1.0);
    kit::led_bar(c, 10.0, 140.0, cx.w - 20.0, 9.0, 16, level, 0.7, 0.9);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (x, y, w, h) = METERS;
    let mut controls = vec![kit::backdrop(760.0, 210.0, draw_face), kit::live("meters", x, y, w, h, &[], draw_meters)];
    for (x, y, key, name, _, _, knob, step, log, unit) in KNOBS {
        let k = kit::knob(key, x, y, knob, step, plain(name), unit);
        controls.push(if log { k.log() } else { k });
    }
    controls.push(kit::switch("keyListen", 380.0, ROW2, SwitchKind::SquareButton, AMBER, "Key listen"));
    controls.push(kit::switch("duck", 440.0, ROW2, SwitchKind::SquareButton, AMBER, "Duck"));
    controls.push(kit::knob("mode", MODE_AT.0, MODE_AT.1, MODE_KNOB, 1.0, "Mode", "").choices(&MODE_KEYS));
    controls
        .push(kit::knob("tracking", TRACK_AT.0, TRACK_AT.1, TRACK_KNOB, 1.0, "Tracking", "").choices(&TRACKING_KEYS));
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
