//! Modulated Filter Lab's rack face: "MORVANE MF-80 MODULAR FILTER LAB", an eighties analogue modular filter box made
//! an acid-bass and sweep unit, 4U full width. A black enamel front with off-white silk screen and orange accents:
//! soft-touch knobs with their scales, square lit buttons, and the stepped selectors that carry their choices round
//! the arc. The sections are the unit's modes: the AutoWah (its envelope, its tempo LFO and direction), the two sweeps
//! (the cutoff's depth and rate on the three axes of the fractal, the resonance's on the second) and the 303 (trigger,
//! cutoff, resonance, envelope, decay). A red LED readout shows the cutoff the filter is running at, and the meter strip
//! the envelope and the output's two peaks. The mode selector is top left. Every parameter and field of the plugin is
//! on the face. (The Hermes Filter is a unit of its own: its face is `hermesfilter`.)

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Rgba};
use crate::spec::{Control, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "filterlab";

const PLATE: u32 = 0x1f2124;
const INK: u32 = 0xe9e6dc;
const SOFT: u32 = 0x8f949b;
const ORANGE: u32 = 0xf07a2a;
const GRID: u32 = 0x3a3e44;

/// The main knobs: a dark soft-touch with an orange mark
const MAIN: RackKnob = RackKnob::new(KnobKind::SoftTouch, 30, 0x2b2e33, ORANGE);
/// The small knobs: a grey soft-touch with a white mark
const SMALL: RackKnob = RackKnob::new(KnobKind::SoftTouch, 26, 0x3c4046, 0xeeeae0);
/// The selectors: a stepped knob, light grey with a dark mark, one per number of choices
const SEL2: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0xa9adb3, 0x1f2124).steps(2);
const SEL4: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0xa9adb3, 0x1f2124).steps(4);
/// The mode selector at the top left: the larger stepped knob of the five modes
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0xd9d6cc, ORANGE).steps(4);

/// The columns (the knobs' centres x) and rows (y) of the face: a column is 56 px, the rows 84 px apart
const fn col(k: u8) -> f32 {
    44.0 + 56.0 * k as f32
}
const fn row(i: u8) -> f32 {
    152.0 + 84.0 * i as f32
}

const MODES: [&str; 4] = ["autowah", "sweep1", "sweep2", "vcf303"];
const SWEEP_OUT: [&str; 2] = ["lowpass", "bandpass"];
const DIRECTIONS: [&str; 2] = ["up", "down"];
const NOTES: [&str; 4] = ["whole", "half", "quarter", "eighth"];
/// The legends printed round the selectors (the keys above are what the plugin takes)
const NOTE_LEGENDS: [&str; 4] = ["WHOLE", "HALF", "1/4", "1/8"];
const DIRECTION_LEGENDS: [&str; 2] = ["UP", "DOWN"];
const SWEEP_OUT_LEGENDS: [&str; 2] = ["LP", "BP"];

/// What a control is: a knob, a lit switch (a 0/1 parameter), or a selector of a choice field with its choices' legends
#[derive(Clone, Copy)]
enum Part {
    Knob(RackKnob),
    Lit(SwitchKind, u32),
    /// A selector: its knob, the choices' keys, and the legends printed round it
    Choice(RackKnob, &'static [&'static str], &'static [&'static str]),
}

/// One control of the face: its key, its place, what it is, its legend, and its wheel step and unit
struct Item {
    key: &'static str,
    x: f32,
    y: f32,
    part: Part,
    label: &'static str,
    unit: &'static str,
    step: f64,
    log: bool,
}

const fn knob(
    key: &'static str,
    x: f32,
    y: f32,
    k: RackKnob,
    label: &'static str,
    unit: &'static str,
    step: f64,
) -> Item {
    Item { key, x, y, part: Part::Knob(k), label, unit, step, log: false }
}

const fn log_knob(
    key: &'static str,
    x: f32,
    y: f32,
    k: RackKnob,
    label: &'static str,
    unit: &'static str,
    step: f64,
) -> Item {
    Item { key, x, y, part: Part::Knob(k), label, unit, step, log: true }
}

const fn choice(
    key: &'static str,
    x: f32,
    y: f32,
    k: RackKnob,
    choices: &'static [&'static str],
    legends: &'static [&'static str],
    label: &'static str,
) -> Item {
    Item { key, x, y, part: Part::Choice(k, choices, legends), label, unit: "", step: 1.0, log: false }
}

/// Every control of the face (the legends come from this table too)
const ITEMS: &[Item] = &[
    // row 0: the AutoWah's six, the sweeps' seven
    log_knob("wahFreq", col(0), row(0), MAIN, "FREQ", "Hz", 1.0),
    knob("wahQ", col(1), row(0), SMALL, "Q", "", 0.01),
    knob("wahDepth", col(2), row(0), SMALL, "DEPTH", "", 0.01),
    knob("wahLfoDepth", col(3), row(0), SMALL, "LFO", "", 0.01),
    choice("wahLfoNote", col(4), row(0), SEL4, &NOTES, &NOTE_LEGENDS, "NOTE"),
    choice("wahDirection", col(5), row(0), SEL2, &DIRECTIONS, &DIRECTION_LEGENDS, "DIR"),
    log_knob("sweepFreq", col(6), row(0), MAIN, "FREQ", "Hz", 1.0),
    knob("sweepQ", col(7), row(0), SMALL, "Q", "", 0.01),
    knob("sweepDepthX", col(8), row(0), SMALL, "X", "", 0.01),
    knob("sweepDepthY", col(9), row(0), SMALL, "Y", "", 0.01),
    knob("sweepDepthZ", col(10), row(0), SMALL, "Z", "", 0.01),
    knob("sweepRate", col(11), row(0), SMALL, "RATE", "", 0.01),
    choice("sweepOut", col(12), row(0), SEL2, &SWEEP_OUT, &SWEEP_OUT_LEGENDS, "OUT"),
    // row 1: the second sweep's Q, the 303
    knob("sweepQDepthX", col(0), row(1), SMALL, "Q X", "", 0.01),
    knob("sweepQDepthY", col(1), row(1), SMALL, "Q Y", "", 0.01),
    knob("sweepQDepthZ", col(2), row(1), SMALL, "Q Z", "", 0.01),
    knob("sweepQRate", col(3), row(1), SMALL, "Q RATE", "", 0.01),
    Item {
        key: "vcfTrigger",
        x: col(4),
        y: row(1),
        part: Part::Lit(SwitchKind::SquareButton, ORANGE),
        label: "TRIG",
        unit: "",
        step: 1.0,
        log: false,
    },
    knob("vcfCutoff", col(5), row(1), MAIN, "CUTOFF", "", 0.01),
    knob("vcfResonance", col(6), row(1), SMALL, "RES", "", 0.01),
    knob("vcfEnvMod", col(7), row(1), SMALL, "ENV", "", 0.01),
    knob("vcfDecay", col(8), row(1), SMALL, "DECAY", "", 0.01),
];

/// The silk-screened titles of the groups, with the column they start at and their row
const GROUPS: &[(&str, u8, u8)] =
    &[("AUTOWAH", 0, 0), ("SWEEP I / II", 6, 0), ("SWEEP II  Q", 0, 1), ("VCF 303", 4, 1)];

/// The rules between the groups of a row: a vertical line at the left edge of each group after the first
const DIVIDERS: &[(u8, u8)] = &[(6, 0), (4, 1)];

/// The shade of the enamel: a pale top, a dark foot
fn enamel(c: &mut Canvas, w: f32, h: f32) {
    kit::gradient_rect(c, 0.0, 0.0, w, h, Rgba::rgb(38, 41, 45), Rgba::rgb(24, 26, 29));
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    enamel(c, cx.w, cx.h);
    // the maker and the model, top left
    kit::text_bold(c, 16.0, 12.0, "MORVANE", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 27.0), (112.0, 27.0), 0.9, ORANGE);
    kit::text(c, 16.0, 31.0, "MF-80 MODULAR FILTER LAB", 3.8, SOFT, Align::Left);
    kit::text(c, 744.0, 12.0, "ANALOGUE MODULAR  /  SWEEP  /  ACID", 4.2, INK, Align::Right);
    kit::text(c, 744.0, 19.0, "FIVE MODES, ONE BOX", 3.4, SOFT, Align::Right);

    // the mode selector and its legends, the readout and the meters of the header
    kit::text_bold(c, 44.0, 54.0, "MODE", 4.6, INK, Align::Center);
    kit::text(c, 84.0, 64.0, "AUTOWAH", 3.4, INK, Align::Left);
    kit::text(c, 84.0, 72.0, "SWEEP I", 3.4, INK, Align::Left);
    kit::text(c, 84.0, 80.0, "SWEEP II", 3.4, INK, Align::Left);
    kit::text(c, 84.0, 88.0, "VCF 303", 3.4, INK, Align::Left);
    kit::text_bold(c, 250.0, 14.0, "FILTER", 3.6, SOFT, Align::Left);
    kit::rule(c, (0.0, 106.0), (cx.w, 106.0), 0.8, GRID);

    // the groups' titles and rules
    for (title, k, i) in GROUPS {
        kit::text_bold(c, col(*k) - 22.0, row(*i) - 40.0, title, 4.4, INK, Align::Left);
    }
    for (k, i) in DIVIDERS {
        let x = col(*k) - 28.0;
        kit::rule(c, (x, row(*i) - 46.0), (x, row(*i) + 34.0), 0.7, GRID);
    }

    // the legends under each control, and the choices round the selectors
    for item in ITEMS {
        match item.part {
            Part::Knob(k) => {
                kit::scale(c, (item.x, item.y), f32::from(k.d) / 2.0 + 5.0, 11, 2.5, SOFT);
                kit::text(c, item.x, item.y + f32::from(k.d) / 2.0 + 8.0, item.label, 3.4, INK, Align::Center);
            }
            Part::Lit(_, _) => {
                kit::text(c, item.x, item.y + 14.0, item.label, 3.4, INK, Align::Center);
            }
            Part::Choice(k, _, legends) => {
                kit::scale_labels(c, (item.x, item.y), f32::from(k.d) / 2.0 + 9.0, legends, 3.0, SOFT);
                kit::text(c, item.x, item.y + f32::from(k.d) / 2.0 + 16.0, item.label, 3.4, INK, Align::Center);
            }
        }
    }
}

/// The LED readout of the cutoff (in Hz, from the live frame) with its lamp
fn draw_readout(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (x, y, w, h) = (0.0, 0.0, 170.0, 58.0);
    kit::window(c, x, y, w, h, 3.0, 0x0d0d0e);
    let hz = cx.live(0, 0.0).max(0.0);
    kit::seg7(c, x + w - 14.0, y + 14.0, &kit::number(f64::from(hz), 0, 5), 30.0, Glass::LedRed);
    kit::text(c, x + 8.0, y + 48.0, "HZ", 3.4, SOFT, Align::Left);
}

/// The envelope's bar and the output's two peaks, each a row of LEDs (yellow, then red at the top)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (x, y, w, h) = (0.0, 0.0, 240.0, 58.0);
    kit::window(c, x, y, w, h, 3.0, 0x0d0d0e);
    let rows = [("ENV", cx.live(1, 0.0)), ("OUT L", cx.live(2, 0.0)), ("OUT R", cx.live(3, 0.0))];
    for (k, (name, level)) in rows.into_iter().enumerate() {
        let ry = y + 8.0 + 16.0 * k as f32;
        kit::text(c, x + 8.0, ry + 3.0, name, 3.4, SOFT, Align::Left);
        kit::led_bar(c, x + 48.0, ry, w - 60.0, 8.0, 40, level.clamp(0.0, 1.0), 0.7, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls: Vec<Control> = vec![
        kit::backdrop(760.0, 280.0, draw_face),
        kit::live("readout", 250.0, 20.0, 170.0, 58.0, &[], draw_readout),
        kit::live("meter", 420.0, 20.0, 240.0, 58.0, &[], draw_meter),
        kit::knob("mode", 44.0, 80.0, MODE_KNOB, 1.0, "Mode", "").choices(&MODES),
    ];
    for item in ITEMS {
        let control = match item.part {
            Part::Knob(k) => {
                let c = kit::knob(item.key, item.x, item.y, k, item.step, item.label, item.unit);
                if item.log { c.log() } else { c }
            }
            Part::Lit(kind, color) => kit::switch(item.key, item.x, item.y, kind, color, item.label),
            Part::Choice(k, choices, _) => kit::knob(item.key, item.x, item.y, k, 1.0, item.label, "").choices(choices),
        };
        controls.push(control);
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
