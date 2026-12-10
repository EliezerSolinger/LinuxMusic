//! Parametric EQ Family's rack face: a 70s console channel equaliser, 4U, full width. Grey brushed panel, cream
//! silk-screen, the bands in columns: the gain (cream caps), the frequency (brick caps) and the bandwidth or slope
//! (black caps) of each band, the shelves in slate. The mode selector (a stepped knob) sets out the layout of its
//! five EQs: one peak with its partner, a resonant filter with its partner, three bands with two shelves, eight
//! bands, or eight bands with their bandwidths. The partner (tilt and the two shelves, with the turnover switch in
//! the header) is there for the peak and the filter. Every parameter and field of the unit is on the face, one
//! layout at a time. The unit has no live frame, so no meter; the curve is not drawn.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "parameqfamily";

const W: f32 = 760.0;
const H: f32 = 280.0;
const INK: u32 = 0xf1ecdc;
const DIM: u32 = 0xa9a7a0;
const AMBER: u32 = 0xf0a33a;
const PLATE: u32 = 0x4b4e54;

/// The band columns: eight of them, the x of each centre
const COL: [f32; 8] = [47.5, 142.5, 237.5, 332.5, 427.5, 522.5, 617.5, 712.5];
/// The rows of the bands: gain, frequency, bandwidth or slope (their centres' y)
const ROW_A: f32 = 116.0;
const ROW_B: f32 = 176.0;
const ROW_C: f32 = 230.0;
/// The legends' row above the bands
const HEAD_Y: f32 = 74.0;

/// The header's selectors: the mode, the matrix, the filter type and the turnover (centres' x, the row's y)
const SEL_Y: f32 = 30.0;
const MODE_X: f32 = 384.0;
const MATRIX_X: f32 = 470.0;
const FILTER_X: f32 = 556.0;
const TURN_X: f32 = 642.0;
/// The choice readouts under the selectors: their top y and width
const READ_Y: f32 = 50.0;
const READ_W: f32 = 80.0;

const MODE_KEYS: [&str; 5] = ["single", "filter", "triple", "tap", "tapbw"];
const MATRIX_KEYS: [&str; 3] = ["linked", "mid", "side"];
const FILTER_KEYS: [&str; 3] = ["lp", "bp", "hp"];
const TURN_KEYS: [&str; 4] = ["t1", "t2", "t3", "t4"];

fn gain_cap() -> RackKnob {
    RackKnob::new(KnobKind::ConsoleCap, 32, 0xdcd3b5, 0x1b1b1b)
}

fn freq_cap() -> RackKnob {
    RackKnob::new(KnobKind::ConsoleCap, 28, 0xa8432c, 0xf3ead8)
}

fn bw_cap() -> RackKnob {
    RackKnob::new(KnobKind::ConsoleCap, 26, 0x26282c, 0xe8e4d6)
}

fn shelf_cap() -> RackKnob {
    RackKnob::new(KnobKind::ConsoleCap, 32, 0x3b4a58, 0xf3ead8)
}

fn selector(n: u8) -> RackKnob {
    RackKnob::new(KnobKind::Stepped, 26, 0x1c1c1e, 0xf2efe6).steps(n)
}

/// The name of each mode in the header window
fn mode_name(key: &str) -> &'static str {
    match key {
        "filter" => "FILTER",
        "triple" => "3 BAND + SHELVES",
        "tap" => "8 BAND",
        "tapbw" => "8 BAND WITH Q",
        _ => "PEAK",
    }
}

/// The printed value of a choice's key (the turnover's pairs in kHz)
fn choice_text(field: &str, key: &str) -> &'static str {
    match (field, key) {
        ("matrix", "mid") => "MID",
        ("matrix", "side") => "SIDE",
        ("matrix", _) => "LINKED",
        ("filterType", "bp") => "BAND PASS",
        ("filterType", "hp") => "HIGH PASS",
        ("filterType", _) => "LOW PASS",
        ("turnover", "t1") => "35 HZ / 6.5K",
        ("turnover", "t3") => "110 HZ / 12.5K",
        ("turnover", "t4") => "220 HZ / 16K",
        ("turnover", _) => "60 HZ / 10K",
        _ => "",
    }
}

fn draw_frame(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Brushed });
    // the maker's block at the left
    kit::text_bold(c, 18.0, 10.0, "KELDRIS", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 28.0), (118.0, 28.0), 0.8, AMBER);
    kit::text(c, 18.0, 34.0, "PARAMETRIC", 4.4, INK, Align::Left);
    kit::text(c, 18.0, 42.0, "CHANNEL EQUALISER", 3.8, DIM, Align::Left);
    kit::text(c, 18.0, 50.0, "MODEL 73-P", 3.8, DIM, Align::Left);
    // the rule that separates the header from the bands, and the screws
    kit::rule(c, (14.0, 70.0), (W - 14.0, 70.0), 0.6, 0x2a2c30);
    kit::screw(c, 6.0, 6.0, 1.4, 30.0);
    kit::screw(c, W - 6.0, 6.0, 1.4, 120.0);
    kit::screw(c, 6.0, H - 6.0, 1.4, 60.0);
    kit::screw(c, W - 6.0, H - 6.0, 1.4, 150.0);
    // the header's selectors' names (their values are the readouts under them)
    for (x, name) in [(MODE_X, "MODE"), (MATRIX_X, "MATRIX"), (FILTER_X, "FILTER"), (TURN_X, "TURNOVER")] {
        kit::text(c, x, 50.0, name, 3.6, DIM, Align::Center);
    }
}

/// The mode's name in the header window
fn draw_mode(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let key = (cx.field)("mode");
    let name = mode_name(key.as_text().unwrap_or("single"));
    kit::lcd_text(c, cx.w / 2.0, cx.h / 2.0 - 3.5, name, 7.0, Glass::Amber, Align::Center);
}

/// The value of a choice, printed in amber under its selector (a readout of the field `field`)
fn draw_choice(c: &mut Canvas, cx: &SurfaceCx<'_>, field: &str) {
    let key = (cx.field)(field);
    let text = choice_text(field, key.as_text().unwrap_or(""));
    kit::text(c, cx.w / 2.0, 6.0, text, 4.0, AMBER, Align::Center);
}

fn draw_matrix(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_choice(c, cx, "matrix");
}

/// Whether the mode is one of `modes` (the readouts of a selector show only in the modes that use it, as its knob does)
fn mode_is(cx: &SurfaceCx<'_>, modes: &[&str]) -> bool {
    let mode = (cx.field)("mode");
    mode.as_text().is_some_and(|m| modes.contains(&m))
}

/// The filter type's readout: the filter's mode only
fn draw_filter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    if mode_is(cx, &["filter"]) {
        draw_choice(c, cx, "filterType");
    }
}

/// The turnover's readout: the modes with a partner only
fn draw_turnover(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    if mode_is(cx, &["single", "filter"]) {
        draw_choice(c, cx, "turnover");
    }
}

/// A knob's ring: its ticks, and the legends at the given fractions of the sweep (the sweep runs from -135 to +135
/// degrees, clockwise from the top; a fraction is the knob's value on its own scale, 0 at the start)
fn ring(c: &mut Canvas, x: f32, y: f32, d: f32, legends: &[(f32, &str)]) {
    let r = d / 2.0 + 6.0;
    kit::scale(c, (x, y), r, 11, 2.2, INK);
    for (f, text) in legends {
        let angle = (-135.0 + 270.0 * f).to_radians();
        let (lx, ly) = (x + (r + 9.0) * angle.sin(), y - (r + 9.0) * angle.cos());
        kit::text(c, lx, ly - 2.0, text, 3.6, DIM, Align::Center);
    }
}

const GAIN_PEAK: [(f32, &str); 3] = [(0.0, "-70"), (0.7, "0"), (1.0, "+30")];
const GAIN_TAP: [(f32, &str); 3] = [(0.0, "-50"), (0.714, "0"), (1.0, "+20")];
const GAIN_SHELF: [(f32, &str); 3] = [(0.0, "-20"), (0.5, "0"), (1.0, "+20")];
const FREQ_BAND: [(f32, &str); 2] = [(0.0, "20"), (1.0, "20K")];
const BW_PEAK: [(f32, &str); 2] = [(0.0, "0"), (1.0, "4")];
const BW_TAP: [(f32, &str); 2] = [(0.0, "0.1"), (1.0, "5")];
const SLOPE: [(f32, &str); 2] = [(0.0, "0"), (1.0, "1")];

/// The partner's legends: the tilt and the two shelves over columns 5 to 7, with their scales
fn partner(c: &mut Canvas) {
    kit::text(c, COL[5], HEAD_Y, "TILT", 4.0, AMBER, Align::Center);
    kit::text(c, COL[6], HEAD_Y, "LOW SHELF", 4.0, AMBER, Align::Center);
    kit::text(c, COL[7], HEAD_Y, "HIGH SHELF", 4.0, AMBER, Align::Center);
    ring(c, COL[5], ROW_A, 32.0, &[(0.0, "-12"), (0.5, "0"), (1.0, "+12")]);
    ring(c, COL[6], ROW_A, 32.0, &GAIN_SHELF);
    ring(c, COL[7], ROW_A, 32.0, &GAIN_SHELF);
}

/// The legends of the band layout of the mode (the rings, the column names): drawn on the whole face, in its own
/// coordinates
fn draw_bands(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let key = (cx.field)("mode");
    let header = |c: &mut Canvas, col: usize, text: &str| {
        kit::text(c, COL[col], HEAD_Y, text, 4.0, AMBER, Align::Center);
    };
    match key.as_text().unwrap_or("single") {
        "filter" => {
            header(c, 2, "FILTER");
            ring(c, COL[2], ROW_B, 28.0, &FREQ_BAND);
            ring(c, COL[2], ROW_C, 26.0, &SLOPE);
            partner(c);
        }
        "triple" => {
            header(c, 1, "LOW SHELF");
            header(c, 2, "BAND 1");
            header(c, 3, "BAND 2");
            header(c, 4, "BAND 3");
            header(c, 5, "HIGH SHELF");
            for col in [1, 5] {
                ring(c, COL[col], ROW_A, 32.0, &GAIN_SHELF);
                ring(c, COL[col], ROW_B, 28.0, &FREQ_BAND);
                ring(c, COL[col], ROW_C, 26.0, &SLOPE);
            }
            for col in 2..=4 {
                ring(c, COL[col], ROW_A, 32.0, &GAIN_PEAK);
                ring(c, COL[col], ROW_B, 28.0, &FREQ_BAND);
                ring(c, COL[col], ROW_C, 26.0, &BW_PEAK);
            }
        }
        "tap" | "tapbw" => {
            let with_q = key.as_text() == Some("tapbw");
            for col in 0..8 {
                header(c, col, &format!("{}", col + 1));
                ring(c, COL[col], ROW_A, 32.0, &GAIN_TAP);
                ring(c, COL[col], ROW_B, 28.0, &FREQ_BAND);
                if with_q {
                    ring(c, COL[col], ROW_C, 26.0, &BW_TAP);
                }
            }
            if !with_q {
                kit::text(c, 380.0, ROW_C - 4.0, "Q FIXED AT 1 OCTAVE", 4.0, DIM, Align::Center);
            }
        }
        _ => {
            header(c, 2, "PEAK");
            ring(c, COL[2], ROW_A, 32.0, &GAIN_PEAK);
            ring(c, COL[2], ROW_B, 28.0, &FREQ_BAND);
            ring(c, COL[2], ROW_C, 26.0, &BW_PEAK);
            partner(c);
        }
    }
}

/// Shown only while the mode is `mode`: a control of the band layout
fn on(control: Control, mode: &'static str) -> Control {
    control.only_while("mode", mode)
}

/// A display drawn from the parameters in `reads` (it is drawn again when one of them changes)
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(W, H, draw_frame),
        reading(kit::readout("mode_name", 168.0, 8.0, 180.0, 30.0, &[], draw_mode), &["mode"]),
        reading(
            kit::readout("matrix_value", MATRIX_X - READ_W / 2.0, READ_Y, READ_W, 12.0, &[], draw_matrix),
            &["matrix"],
        ),
        reading(
            kit::readout("filter_value", FILTER_X - READ_W / 2.0, READ_Y, READ_W, 12.0, &[], draw_filter),
            &["filterType"],
        ),
        reading(
            kit::readout("turnover_value", TURN_X - READ_W / 2.0, READ_Y, READ_W, 12.0, &[], draw_turnover),
            &["turnover"],
        ),
        reading(kit::readout("bands", 0.0, 0.0, W, H, &[], draw_bands), &["mode"]),
    ];
    // the header's selectors
    controls.push(kit::knob("mode", MODE_X, SEL_Y, selector(5), 1.0, "Mode", "").choices(&MODE_KEYS));
    controls.push(kit::knob("matrix", MATRIX_X, SEL_Y, selector(3), 1.0, "Matrix", "").choices(&MATRIX_KEYS));
    controls.push(on(
        kit::knob("filterType", FILTER_X, SEL_Y, selector(3), 1.0, "Filter type", "").choices(&FILTER_KEYS),
        "filter",
    ));
    for mode in ["single", "filter"] {
        controls
            .push(on(kit::knob("turnover", TURN_X, SEL_Y, selector(4), 1.0, "Turnover", "").choices(&TURN_KEYS), mode));
    }

    // the peak (single) and the filter (filter)
    controls.push(on(kit::knob("peakGain", COL[2], ROW_A, gain_cap(), 0.5, "Gain", "dB"), "single"));
    controls.push(on(kit::knob("peakFreq", COL[2], ROW_B, freq_cap(), 10.0, "Frequency", "Hz").log(), "single"));
    controls.push(on(kit::knob("peakBw", COL[2], ROW_C, bw_cap(), 0.05, "Bandwidth", "oct"), "single"));
    controls.push(on(kit::knob("filterCutoff", COL[2], ROW_B, freq_cap(), 10.0, "Cutoff", "Hz").log(), "filter"));
    controls.push(on(kit::knob("filterResonance", COL[2], ROW_C, bw_cap(), 0.01, "Resonance", ""), "filter"));

    // the partner, with the peak and with the filter
    for mode in ["single", "filter"] {
        controls.push(on(kit::knob("tilt", COL[5], ROW_A, shelf_cap(), 0.5, "Tilt", "dB"), mode));
        controls.push(on(kit::knob("lowShelf", COL[6], ROW_A, shelf_cap(), 0.5, "Low shelf", "dB"), mode));
        controls.push(on(kit::knob("highShelf", COL[7], ROW_A, shelf_cap(), 0.5, "High shelf", "dB"), mode));
    }

    // the triple: the shelves in columns 1 and 5, the three bands in 2 to 4
    let triple = [
        ("trLowGain", "trLowFreq", "trLowSlope", 1, "Low shelf", true),
        ("tr1Gain", "tr1Freq", "tr1Bw", 2, "Band 1", false),
        ("tr2Gain", "tr2Freq", "tr2Bw", 3, "Band 2", false),
        ("tr3Gain", "tr3Freq", "tr3Bw", 4, "Band 3", false),
        ("trHighGain", "trHighFreq", "trHighSlope", 5, "High shelf", true),
    ];
    for (gain, freq, bw, col, name, shelf) in triple {
        let (g, b) = if shelf { (shelf_cap(), "Slope") } else { (gain_cap(), "Bandwidth") };
        controls.push(on(kit::knob(gain, COL[col], ROW_A, g, 0.5, name, "dB"), "triple"));
        controls.push(on(kit::knob(freq, COL[col], ROW_B, freq_cap(), 10.0, name, "Hz").log(), "triple"));
        controls.push(on(kit::knob(bw, COL[col], ROW_C, bw_cap(), 0.01, name, b), "triple"));
    }

    // the eight TAP bands: gain and frequency in both TAP modes, the bandwidth in the second only
    let taps: [(&str, &str, &str); 8] = [
        ("t1Gain", "t1Freq", "t1Bw"),
        ("t2Gain", "t2Freq", "t2Bw"),
        ("t3Gain", "t3Freq", "t3Bw"),
        ("t4Gain", "t4Freq", "t4Bw"),
        ("t5Gain", "t5Freq", "t5Bw"),
        ("t6Gain", "t6Freq", "t6Bw"),
        ("t7Gain", "t7Freq", "t7Bw"),
        ("t8Gain", "t8Freq", "t8Bw"),
    ];
    for (col, (gain, freq, bw)) in taps.into_iter().enumerate() {
        for mode in ["tap", "tapbw"] {
            controls.push(on(kit::knob(gain, COL[col], ROW_A, gain_cap(), 0.5, "Gain", "dB"), mode));
            controls.push(on(kit::knob(freq, COL[col], ROW_B, freq_cap(), 10.0, "Frequency", "Hz"), mode));
        }
        controls.push(on(kit::knob(bw, COL[col], ROW_C, bw_cap(), 0.05, "Bandwidth", "oct"), "tapbw"));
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
