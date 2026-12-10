//! Hermes Filter's rack face: "STRAVEN SM-3 MODULAR FILTER PATH", an eighties modular synthesiser's signal path made a rack
//! unit, 6U full width. A brushed aluminium panel with dark legends, the way a modular module's front was labelled: two
//! LFOs and two oscillators with their waves, three ring modulators, the input, and the crossover that splits the path
//! into three bands. Each band has its own strip, tinted: its drive and gain, its filter (type, cutoff, Q, resonance,
//! and the two LFO levels that move the cutoff) and its delay (length, feedback, wet). Black skirted knobs with white
//! lines; the selectors are stepped knobs that carry their choices round the arc. No live frame: the unit publishes none.
//! Every parameter and field of the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{Control, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "hermesfilter";

const PANEL: u32 = 0xbfc2c7;
const INK: u32 = 0x1d1f23;
const SOFT: u32 = 0x4b4f57;
const RED: u32 = 0xc2362e;

/// The knobs: black skirted knobs with a white line; the selectors: light stepped knobs with a dark mark
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 24, 0x1d1f23, 0xf4f1e8);
const SEL5: RackKnob = RackKnob::new(KnobKind::Stepped, 24, 0xe6e3da, 0x1d1f23).steps(5);
const SEL6: RackKnob = RackKnob::new(KnobKind::Stepped, 24, 0xe6e3da, 0x1d1f23).steps(6);

/// The columns (the centres' x) and rows (y) of the face
const fn col(k: u8) -> f32 {
    52.0 + 64.0 * k as f32
}
const fn row(i: u8) -> f32 {
    match i {
        0 => 112.0,
        1 => 176.0,
        2 => 240.0,
        3 => 308.0,
        _ => 376.0,
    }
}

const WAVES: [&str; 5] = ["sine", "triangle", "saw", "square", "sample_hold"];
const OSC_WAVES: [&str; 5] = ["sine", "triangle", "saw", "square", "noise"];
const FILTERS: [&str; 6] = ["none", "lowpass", "highpass", "bandpass", "notch", "allpass"];
const WAVE_LEGENDS: [&str; 5] = ["SINE", "TRI", "SAW", "SQR", "S&H"];
const OSC_WAVE_LEGENDS: [&str; 5] = ["SINE", "TRI", "SAW", "SQR", "NOISE"];
const FILTER_LEGENDS: [&str; 6] = ["NONE", "LP", "HP", "BP", "NCH", "AP"];

/// What a control is: a knob, or a selector of a choice field with its choices' keys and its legends
#[derive(Clone, Copy)]
enum Part {
    Knob,
    Choice(RackKnob, &'static [&'static str], &'static [&'static str]),
}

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

const fn knob(key: &'static str, x: f32, y: f32, label: &'static str, unit: &'static str, step: f64) -> Item {
    Item { key, x, y, part: Part::Knob, label, unit, step, log: false }
}

const fn log_knob(key: &'static str, x: f32, y: f32, label: &'static str, unit: &'static str, step: f64) -> Item {
    Item { key, x, y, part: Part::Knob, label, unit, step, log: true }
}

const fn choice(
    key: &'static str,
    x: f32,
    y: f32,
    k: RackKnob,
    keys: &'static [&'static str],
    legends: &'static [&'static str],
    label: &'static str,
) -> Item {
    Item { key, x, y, part: Part::Choice(k, keys, legends), label, unit: "", step: 1.0, log: false }
}

/// The controls by row: the sources, the mixing, and the three bands
const ITEMS: &[Item] = &[
    // the sources: two LFOs, two oscillators, the input
    knob("lfo1Freq", col(0), row(0), "RATE", "Hz", 0.1),
    choice("lfo1Wave", col(1), row(0), SEL5, &WAVES, &WAVE_LEGENDS, "WAVE"),
    knob("lfo2Freq", col(2), row(0), "RATE", "Hz", 0.1),
    choice("lfo2Wave", col(3), row(0), SEL5, &WAVES, &WAVE_LEGENDS, "WAVE"),
    log_knob("osc1Freq", col(4), row(0), "FREQ", "Hz", 1.0),
    choice("osc1Wave", col(5), row(0), SEL5, &OSC_WAVES, &OSC_WAVE_LEGENDS, "WAVE"),
    knob("osc1Gain", col(6), row(0), "LEVEL", "dB", 0.5),
    log_knob("osc2Freq", col(7), row(0), "FREQ", "Hz", 1.0),
    choice("osc2Wave", col(8), row(0), SEL5, &OSC_WAVES, &OSC_WAVE_LEGENDS, "WAVE"),
    knob("osc2Gain", col(9), row(0), "LEVEL", "dB", 0.5),
    knob("inGain", col(10), row(0), "INPUT", "dB", 0.5),
    // the mixing: three ring modulators and the crossover
    knob("rm1Depth", col(0), row(1), "DEPTH 1", "", 0.01),
    knob("rm1Gain", col(1), row(1), "LEVEL 1", "dB", 0.5),
    knob("rm2Depth", col(2), row(1), "DEPTH 2", "", 0.01),
    knob("rm2Gain", col(3), row(1), "LEVEL 2", "dB", 0.5),
    knob("rm3Depth", col(4), row(1), "DEPTH 3", "", 0.01),
    knob("rm3Gain", col(5), row(1), "LEVEL 3", "dB", 0.5),
    log_knob("xoverLow", col(6), row(1), "LOW", "Hz", 10.0),
    log_knob("xoverHigh", col(7), row(1), "HIGH", "Hz", 10.0),
    // band 1 (the top band, above the high crossover)
    knob("drive1", col(0), row(2), "DRIVE", "", 0.01),
    knob("band1Gain", col(1), row(2), "GAIN", "dB", 0.5),
    choice("filt1Type", col(2), row(2), SEL6, &FILTERS, &FILTER_LEGENDS, "TYPE"),
    log_knob("filt1Freq", col(3), row(2), "FREQ", "Hz", 1.0),
    knob("filt1Q", col(4), row(2), "Q", "", 0.01),
    knob("filt1Res", col(5), row(2), "RES", "", 0.01),
    knob("filt1Lfo1", col(6), row(2), "LFO 1", "Hz", 1.0),
    knob("filt1Lfo2", col(7), row(2), "LFO 2", "Hz", 1.0),
    knob("delay1Length", col(8), row(2), "TIME", "s", 0.01),
    knob("delay1Feedback", col(9), row(2), "FDBK", "", 0.01),
    knob("delay1Wet", col(10), row(2), "WET", "", 0.01),
    // band 2 (the middle band)
    knob("drive2", col(0), row(3), "DRIVE", "", 0.01),
    knob("band2Gain", col(1), row(3), "GAIN", "dB", 0.5),
    choice("filt2Type", col(2), row(3), SEL6, &FILTERS, &FILTER_LEGENDS, "TYPE"),
    log_knob("filt2Freq", col(3), row(3), "FREQ", "Hz", 1.0),
    knob("filt2Q", col(4), row(3), "Q", "", 0.01),
    knob("filt2Res", col(5), row(3), "RES", "", 0.01),
    knob("filt2Lfo1", col(6), row(3), "LFO 1", "Hz", 1.0),
    knob("filt2Lfo2", col(7), row(3), "LFO 2", "Hz", 1.0),
    knob("delay2Length", col(8), row(3), "TIME", "s", 0.01),
    knob("delay2Feedback", col(9), row(3), "FDBK", "", 0.01),
    knob("delay2Wet", col(10), row(3), "WET", "", 0.01),
    // band 3 (the bottom band, below the low crossover)
    knob("drive3", col(0), row(4), "DRIVE", "", 0.01),
    knob("band3Gain", col(1), row(4), "GAIN", "dB", 0.5),
    choice("filt3Type", col(2), row(4), SEL6, &FILTERS, &FILTER_LEGENDS, "TYPE"),
    log_knob("filt3Freq", col(3), row(4), "FREQ", "Hz", 1.0),
    knob("filt3Q", col(4), row(4), "Q", "", 0.01),
    knob("filt3Res", col(5), row(4), "RES", "", 0.01),
    knob("filt3Lfo1", col(6), row(4), "LFO 1", "Hz", 1.0),
    knob("filt3Lfo2", col(7), row(4), "LFO 2", "Hz", 1.0),
    knob("delay3Length", col(8), row(4), "TIME", "s", 0.01),
    knob("delay3Feedback", col(9), row(4), "FDBK", "", 0.01),
    knob("delay3Wet", col(10), row(4), "WET", "", 0.01),
];

/// The group titles: the column and row each starts at
const TITLES: &[(&str, u8, u8)] = &[
    ("LFO 1", 0, 0),
    ("LFO 2", 2, 0),
    ("OSCILLATORS", 4, 0),
    ("OSCILLATOR 2", 7, 0),
    ("INPUT", 10, 0),
    ("RING MODULATORS", 0, 1),
    ("CROSSOVER", 6, 1),
];

/// The band strips: the tint of each, and the title of each
const BANDS: &[(u8, u32, &str)] = &[
    (2, 0xd8cdbd, "BAND 1  HIGH  -  DRIVE, GAIN, FILTER, DELAY"),
    (3, 0xc8d3c6, "BAND 2  MID  -  DRIVE, GAIN, FILTER, DELAY"),
    (4, 0xc6cfdb, "BAND 3  LOW  -  DRIVE, GAIN, FILTER, DELAY"),
];

/// A quiet darker rule between the groups of a row: the column it starts at, and the row
const DIVIDERS: &[(u8, u8)] = &[(2, 0), (4, 0), (7, 0), (10, 0), (6, 1)];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PANEL, finish: Finish::Brushed });
    // the maker and the model, top left, with the red stripe of the module range
    kit::text_bold(c, 16.0, 14.0, "STRAVEN", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 29.0), (112.0, 29.0), 1.2, RED);
    kit::text(c, 16.0, 34.0, "SM-3 MODULAR FILTER PATH", 3.8, SOFT, Align::Left);
    kit::text(c, 744.0, 14.0, "SIGNAL PATH  /  THREE BANDS", 4.2, INK, Align::Right);
    kit::text(c, 744.0, 22.0, "PATCH WITH THE SOURCES, THEN MIX", 3.4, SOFT, Align::Right);
    kit::rule(c, (0.0, 48.0), (cx.w, 48.0), 0.7, SOFT);

    // the group titles and the dividers of the first two rows
    for (title, k, i) in TITLES {
        kit::text_bold(c, col(*k) - 24.0, row(*i) - 34.0, title, 4.4, INK, Align::Left);
    }
    for (k, i) in DIVIDERS {
        let x = col(*k) - 32.0;
        kit::rule(c, (x, row(*i) - 42.0), (x, row(*i) + 26.0), 0.7, SOFT);
    }

    // the band strips: a tinted window behind each band's row, its title above
    for (i, tint, title) in BANDS {
        let y = row(*i) - 36.0;
        kit::round_rect(c, 14.0, y, cx.w - 28.0, 66.0, 4.0, Rgba::rgb(tint_r(*tint), tint_g(*tint), tint_b(*tint)));
        kit::text_bold(c, col(0) - 24.0, y + 5.0, title, 4.4, INK, Align::Left);
    }

    // the legends under each control
    for item in ITEMS {
        match item.part {
            Part::Knob => {
                kit::scale(c, (item.x, item.y), 17.0, 11, 2.0, SOFT);
                kit::text(c, item.x, item.y + 17.0, item.label, 3.4, INK, Align::Center);
            }
            Part::Choice(_, _, legends) => {
                kit::scale_labels(c, (item.x, item.y), 21.0, legends, 3.0, SOFT);
                kit::text(c, item.x, item.y + 27.0, item.label, 3.4, INK, Align::Center);
            }
        }
    }
}

fn tint_r(c: u32) -> u8 {
    (c >> 16) as u8
}

fn tint_g(c: u32) -> u8 {
    (c >> 8) as u8
}

fn tint_b(c: u32) -> u8 {
    c as u8
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls: Vec<Control> = vec![kit::backdrop(760.0, 420.0, draw_face)];
    for item in ITEMS {
        let control = match item.part {
            Part::Knob => {
                let c = kit::knob(item.key, item.x, item.y, KNOB, item.step, item.label, item.unit);
                if item.log { c.log() } else { c }
            }
            Part::Choice(k, keys, _) => kit::knob(item.key, item.x, item.y, k, 1.0, item.label, "").choices(keys),
        };
        controls.push(control);
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(6, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PANEL,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
