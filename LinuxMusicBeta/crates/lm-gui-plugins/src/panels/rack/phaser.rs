//! Phaser's rack face: a studio phase shifter of the seventies by an invented maker, KELVARD, model PS-12, 2U. A
//! teal wrinkle-finish plate with cream silk screen, eight machined aluminium fluted knobs on one row (RATE, DEPTH,
//! MANUAL and STEREO under SWEEP; STAGES (a choice field), FEEDBACK and DRIVE under NETWORK; MIX), the stages' choice (4, 6, 8, 12) a
//! black chicken-head selector, a jewel pilot lamp that follows the LFO and, over the knobs, an amber window of the
//! sweep: a frequency axis (40 Hz to 16 kHz, logarithmic) with the notches of each side as lit bars, left side above,
//! right side below.
//!
//! The window reads the plugin's live frame (the stages' frequency `f0` of each side in Hz, then the LFO's value of
//! each) and the STAGES knob: the notches stand at `f0 tan((2k+1) pi / 2N)`, the law the plugin's tests measure.
//! All eight parameters are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "phaser";

const PLATE: u32 = 0x1f5a63;
const INK: u32 = 0xf1efe2;
const DIM: u32 = 0xa8c7c4;
const ACCENT: u32 = 0xf08a2e;
const KNOB: RackKnob = RackKnob::new(KnobKind::Fluted, 32, 0xd2d5d4, 0x1c2024);
const SELECTOR: RackKnob = RackKnob::new(KnobKind::ChickenHead, 34, 0x16191b, 0xf1efe2);
const ROW: f32 = 106.0;
/// The knobs, in a row: parameter, name, the legends at the two ends of the scale
const KNOBS: [(&str, &str, [&str; 2]); 8] = [
    ("rate", "RATE", ["SLOW", "FAST"]),
    ("depth", "DEPTH", ["0", "10"]),
    ("manual", "MANUAL", ["80", "3.2K"]),
    ("stereo", "STEREO", ["0", "180"]),
    ("stages", "STAGES", ["", ""]),
    ("feedback", "FEEDBACK", ["-", "+"]),
    ("drive", "DRIVE", ["0", "18"]),
    ("mix", "MIX", ["DRY", "WET"]),
];
/// The stage counts the STAGES knob chooses among
const STAGES: [usize; 4] = [4, 6, 8, 12];
/// The keys of the field `stages`, in the same order
const STAGE_KEYS: [&str; 4] = ["4", "6", "8", "12"];
const FIRST: f32 = 224.0;
const PITCH: f32 = 70.0;
/// The sweep window and its axis (Hz)
const WINDOW: (f32, f32, f32, f32) = (206.0, 12.0, 534.0, 36.0);
const AXIS: (f32, f32) = (40.0, 16_000.0);
const LAMP: (f32, f32) = (34.0, 104.0);

fn x_of(i: usize) -> f32 {
    FIRST + PITCH * i as f32
}

/// Where `hz` falls on the window's axis, 0 to 1
fn along(hz: f32) -> f32 {
    (hz / AXIS.0).ln() / (AXIS.1 / AXIS.0).ln()
}

/// A group's name over a line that stops short of it, from `from` to `to`
fn group(c: &mut Canvas, from: f32, to: f32, name: &str) {
    let mid = (from + to) / 2.0;
    let half = kit::text_width(name, 4.2) / 2.0 + 5.0;
    kit::rule(c, (from, 66.0), (mid - half, 66.0), 0.7, DIM);
    kit::rule(c, (mid + half, 66.0), (to, 66.0), 0.7, DIM);
    kit::text(c, mid, 63.8, name, 4.2, DIM, Align::Center);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });
    // the maker's block, at the left
    kit::text_bold(c, 18.0, 12.0, "KELVARD", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (168.0, 31.0), 0.8, ACCENT);
    kit::text(c, 18.0, 36.0, "ELECTRONICS", 4.2, DIM, Align::Left);
    kit::text_bold(c, 18.0, 52.0, "PS-12", 12.0, INK, Align::Left);
    kit::text(c, 18.0, 70.0, "PHASE SHIFTER", 5.0, INK, Align::Left);
    kit::text(c, 18.0, 78.0, "4 TO 12 STAGE ALL-PASS NETWORK", 3.8, DIM, Align::Left);
    kit::rule(c, (186.0, 12.0), (186.0, 128.0), 0.6, DIM);
    // the lamp's legend
    kit::text(c, LAMP.0 + 16.0, LAMP.1 - 2.0, "LFO", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 119.0, "SERIAL NO. 7603-0412", 3.5, DIM, Align::Left);
    // the window: its frame and the axis under it
    let (x, y, w, h) = WINDOW;
    kit::window(c, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 2.5, 0x0a0604);
    for (hz, label) in [(100.0, "100"), (1000.0, "1K"), (10_000.0, "10K")] {
        kit::text(c, x + w * along(hz), y + h + 6.0, label, 3.6, DIM, Align::Center);
    }
    for hz in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
        let tx = x + w * along(hz);
        kit::rule(c, (tx, y + h + 1.5), (tx, y + h + 4.0), 0.6, DIM);
    }
    kit::text(c, x + w, y + h + 6.0, "HZ", 3.6, DIM, Align::Right);
    kit::text(c, x, y + h + 6.0, "NOTCH FREQUENCY", 3.6, DIM, Align::Left);
    // the groups
    group(c, x_of(0) - 26.0, x_of(3) + 26.0, "SWEEP");
    group(c, x_of(4) - 26.0, x_of(6) + 26.0, "NETWORK");
    group(c, x_of(7) - 26.0, x_of(7) + 26.0, "BLEND");
    // the knobs' legends and scales
    for (i, (key, name, ends)) in KNOBS.into_iter().enumerate() {
        let kx = x_of(i);
        kit::text(c, kx, 71.5, name, 4.6, INK, Align::Center);
        if key == "stages" {
            kit::scale(c, (kx, ROW), 22.0, 4, 2.6, INK);
            kit::scale_labels(c, (kx, ROW), 29.0, &["4", "6", "8", "12"], 3.8, INK);
            continue;
        }
        kit::scale(c, (kx, ROW), 20.5, 11, 2.4, INK);
        kit::text(c, kx - 25.0, ROW + 13.5, ends[0], 3.6, DIM, Align::Center);
        kit::text(c, kx + 25.0, ROW + 13.5, ends[1], 3.6, DIM, Align::Center);
    }
    kit::text(c, x_of(3), ROW + 19.0, "DEG", 3.5, DIM, Align::Center);
    kit::text(c, x_of(6), ROW + 19.0, "DB", 3.5, DIM, Align::Center);
    kit::text(c, x_of(2), ROW + 19.0, "HZ", 3.5, DIM, Align::Center);
    kit::text(c, x_of(0), ROW + 19.0, "HZ", 3.5, DIM, Align::Center);
    kit::screw(c, 744.0, 130.0, 2.6, 30.0);
    kit::screw(c, 18.0, 130.0, 2.6, 100.0);
}

/// The notch bars of each side on the amber window: the stage count from STAGES, the frequency from the live frame
/// (at rest, from MANUAL)
fn draw_window(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let dim = Rgba::alpha(255, 164, 30, 44);
    for hz in [100.0, 1000.0, 10_000.0] {
        let x = cx.w * along(hz);
        c.line((x, 1.0), (x, cx.h - 1.0), 0.5, Cap::Flat, &Paint::Solid(dim));
    }
    // (the bench gives no fields: six stages then, the default)
    let key = (cx.field)("stages");
    let stages = STAGE_KEYS.iter().position(|k| Some(*k) == key.as_text()).map_or(6, |i| STAGES[i]);
    let manual = (cx.param)("manual") as f32;
    let row_h = cx.h / 2.0 - 3.0;
    for side in 0..2 {
        let top = 2.0 + side as f32 * (row_h + 2.0);
        c.line((1.0, top + row_h + 1.0), (cx.w - 1.0, top + row_h + 1.0), 0.5, Cap::Flat, &Paint::Solid(dim));
        kit::text(c, 4.0, top + row_h / 2.0 - 1.8, if side == 0 { "L" } else { "R" }, 3.6, 0xffa41e, Align::Left);
        let f0 = cx.live(side, manual);
        if !f0.is_finite() || f0 <= 0.0 {
            continue;
        }
        for k in 0..stages / 2 {
            let hz = f0 * ((2 * k + 1) as f32 * std::f32::consts::PI / (2 * stages) as f32).tan();
            let t = along(hz);
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let x = cx.w * t;
            c.line((x, top), (x, top + row_h), 4.0, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 150, 20, 46)));
            c.line((x, top), (x, top + row_h), 1.6, Cap::Flat, &Paint::Solid(Rgba::rgb(255, 214, 120)));
        }
    }
}

/// The pilot lamp: bright at the LFO's top, dim at its bottom
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let lfo = cx.live(2, 0.0).clamp(-1.0, 1.0);
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 5.5, 0xff7a24, 0.2 + 0.8 * (lfo + 1.0) / 2.0);
}

/// A readout that also redraws when the choice field changes
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (wx, wy, ww, wh) = WINDOW;
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        reading(kit::live("window", wx, wy, ww, wh, &["manual"], draw_window), &["stages"]),
        kit::live("lamp", LAMP.0 - 12.0, LAMP.1 - 12.0, 24.0, 24.0, &[], draw_lamp),
    ];
    let steps = [
        ("rate", 0.1),
        ("depth", 1.0),
        ("manual", 20.0),
        ("stereo", 1.0),
        ("stages", 1.0),
        ("feedback", 1.0),
        ("drive", 0.2),
        ("mix", 1.0),
    ];
    let units = ["Hz", "%", "Hz", "°", "", "%", "dB", "%"];
    let names = ["Rate", "Depth", "Manual", "Stereo", "Stages", "Feedback", "Drive", "Mix"];
    for (i, (key, step)) in steps.into_iter().enumerate() {
        let knob = if key == "stages" { SELECTOR } else { KNOB };
        let control = kit::knob(key, x_of(i), ROW, knob, step, names[i], units[i]);
        controls.push(match key {
            "rate" | "manual" => control.log(),
            "stages" => control.choices(&STAGE_KEYS),
            _ => control,
        });
    }
    controls.extend(kit::low_latency(150.0, 100.0, kit::SwitchKind::MiniToggle, INK, false));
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
