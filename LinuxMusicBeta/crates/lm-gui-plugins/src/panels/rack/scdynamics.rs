//! SC Series Dynamics' rack face: a late-eighties studio compressor and expander, 2U, in grey enamel with black rack caps
//! and a moving-coil VU for the gain reduction. Top row: ATTACK, RELEASE, THRESHOLD, RATIO, KNEE, MAKEUP, and at the
//! right the seven-step MODE switch (SC1, SC2, SC3, SC4, SC4M, SE4, DYSON) that picks the algorithm. Second row: the
//! controls of the modes that have their own (RMS/PEAK, CHAIN, ATTEN, PEAK LIM, DY REL, FAST, SLOW). The meter reads the
//! live frame's gain as decibels of reduction (0 VU for none), with a VU's movement. All thirteen parameters and the
//! mode are on the face.

use std::sync::LazyLock;

use crate::analogwidgets;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "scdynamics";

const PLATE: u32 = 0xb3b7bb;
const INK: u32 = 0x1a1c1f;
const DIM: u32 = 0x4a4f55;
const RED: u32 = 0xc8322b;
const CAP: RackKnob = RackKnob::new(KnobKind::RackCap, 34, 0x202327, 0xf0eee8);
const CAP_SMALL: RackKnob = RackKnob::new(KnobKind::RackCap, 26, 0x202327, 0xf0eee8);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x2b2e33, 0x1a1c1f).steps(7);
const ROW1: f32 = 50.0;
const ROW2: f32 = 113.0;
/// The VU's window: x, y, w, h
const VU: (f32, f32, f32, f32) = (18.0, 56.0, 150.0, 44.0);
/// The mode switch and the labels of its seven positions, clockwise from the lower left (the detents' order)
const MODE_AT: (f32, f32) = (690.0, ROW1);
const MODE_KEYS: [&str; 7] = ["sc1", "sc2", "sc3", "sc4", "sc4m", "se4", "dyson"];
const MODE_LABELS: [&str; 7] = ["SC1", "SC2", "SC3", "SC4", "SC4M", "SE4", "DYSON"];

/// A knob: centre, row, parameter, legend, the legends at its two ends, its knob, the wheel step, log, unit
type Knob = (f32, f32, &'static str, &'static str, &'static str, &'static str, RackKnob, f64, bool, &'static str);
const KNOBS: [Knob; 13] = [
    (236.0, ROW1, "attack", "ATTACK", "1.5", "400", CAP, 0.05, true, "ms"),
    (306.0, ROW1, "release", "RELEASE", "2", "800", CAP, 10.0, true, "ms"),
    (376.0, ROW1, "threshold", "THRESHOLD", "-30", "0", CAP, 0.5, false, "dB"),
    (446.0, ROW1, "ratio", "RATIO", "1", "20", CAP, 0.05, true, ""),
    (516.0, ROW1, "knee", "KNEE", "1", "10", CAP, 0.1, false, "dB"),
    (586.0, ROW1, "makeup", "MAKEUP", "0", "24", CAP, 0.25, false, "dB"),
    (236.0, ROW2, "rmsPeak", "RMS/PEAK", "RMS", "PEAK", CAP_SMALL, 0.01, false, ""),
    (316.0, ROW2, "chainBalance", "CHAIN", "IN", "KEY", CAP_SMALL, 0.01, false, ""),
    (396.0, ROW2, "attenuation", "ATTEN", "-24", "0", CAP_SMALL, 0.25, false, "dB"),
    (476.0, ROW2, "peakLimit", "PEAK LIM", "-30", "0", CAP_SMALL, 0.25, false, "dB"),
    (556.0, ROW2, "dysonRelease", "DY REL", "0", "1S", CAP_SMALL, 0.01, false, "s"),
    (636.0, ROW2, "fastRatio", "FAST", "0", "1", CAP_SMALL, 0.01, false, ""),
    (716.0, ROW2, "slowRatio", "SLOW", "0", "1", CAP_SMALL, 0.01, false, ""),
];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker and the model, on the left
    kit::text_bold(c, 18.0, 8.0, "HERRADON", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 26.0), (168.0, 26.0), 0.8, INK);
    kit::text(c, 18.0, 30.0, "STUDIO DYNAMICS", 4.4, INK, Align::Left);
    kit::text_bold(c, 18.0, 39.0, "MODEL HX-7", 5.4, RED, Align::Left);
    // the VU in its bezel, its legend and a serial plate under it
    let (x, y, w, h) = VU;
    kit::round_rect(c, x - 6.0, y - 6.0, w + 12.0, h + 12.0, 3.0, Rgba::hex(0x101112));
    kit::text(c, x + w / 2.0, y + h + 8.0, "GAIN REDUCTION  DB", 4.2, INK, Align::Center);
    kit::round_rect(c, 18.0, 122.0, 66.0, 10.0, 1.5, Rgba::hex(0xdcdfe2));
    kit::text(c, 51.0, 124.5, "SER 7-1183", 3.6, INK, Align::Center);
    // the group captions over the top row
    let groups: [(f32, f32, &str); 4] =
        [(236.0, 306.0, "TIME"), (376.0, 516.0, "CURVE"), (586.0, 586.0, "OUTPUT"), (690.0, 690.0, "MODE")];
    for (x0, x1, name) in groups {
        let (a, b) = ((x0 - 22.0).max(200.0), (x1 + 22.0).min(756.0));
        kit::rule(c, (a, 13.0), (b, 13.0), 0.6, DIM);
        kit::text(c, (x0 + x1) / 2.0, 6.0, name, 3.8, RED, Align::Center);
    }
    // the knobs' scales and legends
    for (x, y, _, name, low, high, knob, _, _, _) in KNOBS {
        let r = knob.size().0 / 2.0 + 4.5;
        kit::scale(c, (x, y), r, 11, 2.4, INK);
        kit::text(c, x, y - r - 9.0, name, 4.2, INK, Align::Center);
        // the two ends of the scale, at its lower corners
        let (ex, ey) = (r * 0.75, r * 0.75 + 4.0);
        kit::text(c, x - ex, y + ey, low, 3.6, DIM, Align::Center);
        kit::text(c, x + ex, y + ey, high, 3.6, DIM, Align::Center);
    }
    // the mode's scale: its seven positions around the switch
    let (mx, my) = MODE_AT;
    for (k, label) in MODE_LABELS.iter().enumerate() {
        let a = -135.0f32 + 45.0 * k as f32;
        let rad = a.to_radians();
        let (lx, ly) = (mx + 27.0 * rad.sin(), my - 27.0 * rad.cos());
        kit::text(c, lx, ly - 2.0, label, 3.6, INK, Align::Center);
    }
}

/// The needle: 0 VU with no reduction, to the left as the gain goes down (20 dB at the scale's start), with a VU's
/// movement over the live frames
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    // the frame holds the level and the gain in dB: the gain's reduction is its negative
    let deflection = |frame: &[f32]| {
        let gain_db = frame.get(1).copied().filter(|g| g.is_finite()).unwrap_or(0.0);
        let reduction = (-gain_db).clamp(0.0, 20.0);
        0.71 * (1.0 - reduction / 20.0)
    };
    let history: Vec<(f32, f32)> =
        cx.history.iter().map(|(age, frame)| (*age, deflection(frame))).chain([(0.0, deflection(cx.frame))]).collect();
    let at = if cx.history.is_empty() { deflection(cx.frame) } else { analogwidgets::vu_ballistics(&history) };
    kit::vu(c, 0.0, 0.0, cx.w, cx.h, at, 0xe9dfb6, "dB", 1.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (x, y, w, h) = VU;
    let mut controls = vec![kit::backdrop(760.0, 140.0, draw_face), kit::live("meter", x, y, w, h, &[], draw_meter)];
    for (x, y, key, name, _, _, knob, step, log, unit) in KNOBS {
        let k = kit::knob(key, x, y, knob, step, plain(name), unit);
        controls.push(if log { k.log() } else { k });
    }
    controls.push(kit::knob("mode", MODE_AT.0, MODE_AT.1, MODE_KNOB, 1.0, "Mode", "").choices(&MODE_KEYS));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});

/// The name a knob shows when it is turned (the legend in plain case)
fn plain(legend: &'static str) -> &'static str {
    match legend {
        "ATTACK" => "Attack",
        "RELEASE" => "Release",
        "THRESHOLD" => "Threshold",
        "RATIO" => "Ratio",
        "KNEE" => "Knee",
        "MAKEUP" => "Makeup",
        "RMS/PEAK" => "RMS/peak",
        "CHAIN" => "Chain balance",
        "ATTEN" => "Attenuation",
        "PEAK LIM" => "Peak limit",
        "DY REL" => "Dyson release",
        "FAST" => "Fast ratio",
        _ => "Slow ratio",
    }
}
