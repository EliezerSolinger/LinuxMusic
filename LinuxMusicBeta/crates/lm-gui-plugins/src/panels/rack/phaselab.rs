//! Phase Lab's rack face: "PARHELION Phase Lab, Model 4-S", a seventies phase shifter in a rack box, orange enamel
//! on the steel (the stomp-box colour of the era, at full width), black skirted knobs with a white line, a five-way
//! mode selector and a seven-way tempo lock, two LED bars for the output's level on each side (the plugin's live frame).
//! Every control of the unit is on the face: the mode, the sweep's common controls (depth, feedback, spread, mix), the
//! rates of the sine, fractal and LFO modes, the envelope's attack and decay, the LFO's stereo offset and tempo lock, and
//! the four frequencies and feedbacks of the four pole allpass. 4U.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "phaselab";

/// The enamel and its printing: a dark brown silk screen on the orange, white lines on the black knobs
const ENAMEL: u32 = 0xd8651f;
const INK: u32 = 0x2a1404;
const WHITE: u32 = 0xf6efdc;
const BLACK: u32 = 0x161616;
/// The cell of each control: a row of cells 82 px apart, the first's centre at 53
const CELL: f32 = 82.0;
const FIRST: f32 = 53.0;
const ROW_A: f32 = 112.0;
const ROW_B: f32 = 212.0;
const ROW_B_LOW: f32 = 252.0;

const BIG: RackKnob = RackKnob::new(KnobKind::Skirted, 40, BLACK, WHITE);
const SMALL: RackKnob = RackKnob::new(KnobKind::Skirted, 26, BLACK, WHITE);
const MODE: RackKnob = RackKnob::new(KnobKind::Stepped, 40, BLACK, WHITE).steps(5);
const LOCK: RackKnob = RackKnob::new(KnobKind::Stepped, 40, BLACK, WHITE).steps(7);

const MODES: [&str; 5] = ["sine", "fractal", "envelope", "fourPole", "lfo"];
const MODE_LEGENDS: [&str; 5] = ["SINE", "FRACT", "ENV", "4 POLE", "LFO"];
const SYNCS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];
const SYNC_LEGENDS: [&str; 7] = ["FREE", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];

/// The cell's centre x of the `i`th cell
fn cell(i: u32) -> f32 {
    FIRST + CELL * i as f32
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: ENAMEL, finish: Finish::Enamel });
    for (x, y) in [(8.0, 8.0), (752.0, 8.0), (8.0, 272.0), (752.0, 272.0)] {
        kit::screw(c, x, y, 2.6, 20.0 + 35.0 * (x / 760.0) + 40.0 * (y / 280.0));
    }
    // the maker, the name, the model
    kit::text_bold(c, 22.0, 12.0, "PARHELION", 13.0, INK, Align::Left);
    kit::rule(c, (22.0, 29.0), (150.0, 29.0), 1.0, INK);
    kit::text_bold(c, 22.0, 34.0, "PHASE LAB", 6.0, INK, Align::Left);
    kit::text(c, 80.0, 38.0, "MODEL 4-S  ALL-PASS PHASE SHIFTER", 3.4, INK, Align::Left);
    // the silk-screened group names, each over a rule
    group(c, 0, 1, "MODE AND LEVEL", 60.0);
    group(c, 2, 5, "SWEEP", 60.0);
    group(c, 6, 8, "RATE", 60.0);
    group(c, 0, 1, "ENVELOPE", 178.0);
    group(c, 2, 3, "LFO", 178.0);
    group(c, 4, 7, "FOUR POLE ALL-PASS", 178.0);
    // the mode selector's names
    for (k, name) in MODE_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 67.5 * k as f32;
        let p = kit::polar((cell(0), ROW_A), angle, 38.0);
        let align = if angle < -20.0 {
            Align::Right
        } else if angle > 20.0 {
            Align::Left
        } else {
            Align::Center
        };
        kit::text(
            c,
            p.0 + if angle < -20.0 {
                1.0
            } else if angle > 20.0 {
                -1.0
            } else {
                0.0
            },
            p.1 - 2.0,
            name,
            3.8,
            INK,
            align,
        );
    }
    // the tempo lock's names
    for (k, name) in SYNC_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 45.0 * k as f32;
        let p = kit::polar((cell(3), ROW_B), angle, 36.0);
        let align = if angle < -20.0 {
            Align::Right
        } else if angle > 20.0 {
            Align::Left
        } else {
            Align::Center
        };
        kit::text(c, p.0, p.1 - 2.0, name, 3.4, INK, align);
    }
    // the level meters' scale, under the bars
    kit::text(c, cell(1) - 12.0, 150.0, "L", 3.8, INK, Align::Center);
    kit::text(c, cell(1) + 12.0, 150.0, "R", 3.8, INK, Align::Center);
    // the unit lines under the knobs
    for (i, unit) in [(2, "%"), (3, "%"), (4, "0 TO 2"), (5, "%"), (6, "HZ"), (7, "HZ"), (8, "HZ")] {
        kit::text(c, cell(i), 144.0, unit, 3.6, INK, Align::Center);
    }
    kit::text(c, cell(2), 62.0, "DEPTH", 4.6, INK, Align::Center);
    kit::text(c, cell(3), 62.0, "FEEDBACK", 4.6, INK, Align::Center);
    kit::text(c, cell(4), 62.0, "SPREAD", 4.6, INK, Align::Center);
    kit::text(c, cell(5), 62.0, "MIX", 4.6, INK, Align::Center);
    kit::text(c, cell(6), 62.0, "SINE", 4.6, INK, Align::Center);
    kit::text(c, cell(7), 62.0, "FRACTAL", 4.6, INK, Align::Center);
    kit::text(c, cell(8), 62.0, "LFO", 4.6, INK, Align::Center);
    kit::text(c, cell(0) - 2.0, 62.0, "MODE", 4.6, INK, Align::Center);
    // the envelope and the LFO
    kit::text(c, cell(0), 178.0 + 0.0, "", 1.0, INK, Align::Center);
    kit::text(c, cell(0), 262.0, "ATTACK", 4.2, INK, Align::Center);
    kit::text(c, cell(1), 262.0, "DECAY", 4.2, INK, Align::Center);
    kit::text(c, cell(2), 262.0, "STEREO", 4.2, INK, Align::Center);
    kit::text(c, cell(3), 262.0, "TEMPO", 4.2, INK, Align::Center);
    // the four poles: frequency above, feedback below each
    for g in 0..4u32 {
        kit::text(c, cell(4 + g), 194.0, &format!("F{}", g + 1), 4.2, INK, Align::Center);
        kit::text(c, cell(4 + g) + 17.0, ROW_B_LOW + 4.0, "FB", 3.4, INK, Align::Left);
    }
    kit::text(c, cell(4) - 16.0, 232.0, "HZ", 3.4, INK, Align::Left);
    // the serial plate low in the last cell
    kit::round_rect(c, cell(8) - 30.0, 236.0, 60.0, 12.0, 1.5, Rgba::hex(0x1e1204));
    kit::text(c, cell(8), 239.0, "SER NO. 4471", 3.4, WHITE, Align::Center);
    kit::text(c, cell(8), 210.0, "", 1.0, INK, Align::Center);
    kit::text(c, cell(8) - 2.0, 186.0, "OUT", 3.6, INK, Align::Center);
}

/// A group name over a rule, from cell `from` to cell `to` at height `y`
fn group(c: &mut Canvas, from: u32, to: u32, name: &str, y: f32) {
    let (a, b) = (cell(from) - CELL / 2.0 + 6.0, cell(to) + CELL / 2.0 - 6.0);
    kit::rule(c, (a, y - 4.0), (b, y - 4.0), 0.7, INK);
    kit::text(c, (a + b) / 2.0, y - 12.0, name, 4.2, INK, Align::Center);
}

/// The two LED bars of the output's level (the live frame: the peak of each side)
fn meters(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for side in 0..2 {
        let peak = cx.live(side, 0.0);
        let level = kit::meter_level(peak, 40.0);
        let x = cell(1) - 10.0 + 20.0 * side as f32;
        kit::led_bar(c, x - 4.0, 70.0, 8.0, 76.0, 14, level, 0.7, 0.92);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 280.0, draw_face),
        kit::live("meters", cell(1) - 16.0, 68.0, 32.0, 80.0, &[], meters),
        kit::knob("mode", cell(0), ROW_A, MODE, 1.0, "Mode", "").choices(&MODES),
        kit::knob("depth", cell(2), ROW_A, BIG, 1.0, "Depth", "%"),
        kit::knob("feedback", cell(3), ROW_A, BIG, 0.01, "Feedback", ""),
        kit::knob("spread", cell(4), ROW_A, BIG, 0.02, "Spread", ""),
        kit::knob("mix", cell(5), ROW_A, BIG, 1.0, "Mix", "%"),
        kit::knob("rate", cell(6), ROW_A, BIG, 0.05, "Rate", "Hz"),
        kit::knob("fractalRate", cell(7), ROW_A, BIG, 0.01, "Fractal rate", ""),
        kit::knob("lfoRate", cell(8), ROW_A, BIG, 0.5, "LFO rate", "Hz"),
        kit::knob("attack", cell(0), ROW_B, BIG, 0.01, "Attack", "s"),
        kit::knob("decay", cell(1), ROW_B, BIG, 0.01, "Decay", "s"),
        kit::knob("stereo", cell(2), ROW_B, BIG, 1.0, "Stereo", "°"),
        kit::knob("sync", cell(3), ROW_B, LOCK, 1.0, "Tempo lock", "").choices(&SYNCS),
    ];
    for g in 0..4usize {
        let x = cell(4 + g as u32);
        let freq = ["freq1", "freq2", "freq3", "freq4"][g];
        let fb = ["fb1", "fb2", "fb3", "fb4"][g];
        controls.push(kit::knob(freq, x, ROW_B, SMALL, 50.0, "Frequency", "Hz").log());
        controls.push(kit::knob(fb, x, ROW_B_LOW, SMALL, 0.01, "Feedback", ""));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: ENAMEL,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
