//! Chorus family's rack face: "CORVANE CE-80, ENSEMBLE CHORUS UNIT", an eighties bucket-brigade chorus in a rack case,
//! 4U full width. A charcoal hammertone front with pale silk-screen and skirted black knobs, six sections in a row: the
//! CHORUS, the FRACTAL chorus, the STEREO chorus, the STEREO FRACTAL, the ENSEMBLE (multivoice) and the TAP FLANGER,
//! each with its own knobs. Below, the mode dial that selects the algorithm (the other sections stay on the face, as a
//! rack unit's do), and the output meter: two LED bars of the output's peaks from the live frame. Every parameter and
//! field of the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "chorusfamily";

/// The silk screen, pale on the charcoal
const INK: u32 = 0xe9e6dc;
const SOFT: u32 = 0x9d9a8f;
const PLATE: u32 = 0x2c2e33;

/// The skirted black knobs of the sections, with a pale line
const SKIRT: RackKnob = RackKnob::new(KnobKind::Skirted, 28, 0x1b1b1d, 0xf2efe4);
/// The voice count: a stepped knob of eight, pale
const STEP: RackKnob = RackKnob::new(KnobKind::Skirted, 28, 0xd8d4c6, 0x1b1b1d).steps(8);
/// The mode selector: a black dome dial with a pale mark
const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 36, 0x161618, 0xf2efe4);

/// The sections' left edges (each 124 px wide), the knobs' columns and rows inside them
const SECTION_X: [f32; 6] = [14.0, 138.0, 262.0, 386.0, 510.0, 634.0];
const COL_X: [f32; 3] = [26.0, 63.0, 100.0];
const ROW_Y: [f32; 3] = [88.0, 142.0, 196.0];
const SECTION_TITLES: [&str; 6] = ["CHORUS", "FRACTAL", "STEREO", "STEREO FRACTAL", "ENSEMBLE", "TAP FLANGER"];

/// The mode dial, and the names of its positions beside it
const DIAL_AT: (f32, f32) = (72.0, 252.0);
const MODE_NAMES: [&str; 6] = ["CHORUS", "FRACTAL", "STEREO", "STEREO FRACT", "ENSEMBLE", "TAP FLANGER"];
const MODES: [&str; 6] = ["chorus", "fractal", "stereo", "stereo_fractal", "multivoice", "tap"];

/// The output meter: left, top, width, height
const METER: (f32, f32, f32, f32) = (348.0, 236.0, 390.0, 40.0);

/// One knob of the face: its parameter, its place (section, column, row), its style, its drag step, the legend under it
/// and the unit
struct Knob {
    param: &'static str,
    section: usize,
    col: usize,
    row: usize,
    style: RackKnob,
    step: f64,
    legend: &'static str,
    name: &'static str,
    unit: &'static str,
}

const fn k(param: &'static str, section: usize, col: usize, row: usize, legend: &'static str, name: &'static str, unit: &'static str, step: f64) -> Knob {
    Knob { param, section, col, row, style: SKIRT, step, legend, name, unit }
}

/// Every knob of the face (the 38 parameters), by section
const KNOBS: [Knob; 38] = [
    // CHORUS
    k("monoDelay", 0, 0, 0, "DELAY", "Chorus delay", "ms", 0.1),
    k("monoWidth", 0, 1, 0, "WIDTH", "Chorus width", "ms", 0.1),
    k("monoRate", 0, 2, 0, "RATE", "Chorus rate", "Hz", 0.05),
    k("monoBlend", 0, 0, 1, "BLEND", "Chorus blend", "", 0.01),
    k("monoFeedforward", 0, 1, 1, "FDFWD", "Chorus feedforward", "", 0.01),
    k("monoFeedback", 0, 2, 1, "FDBK", "Chorus feedback", "", 0.01),
    // FRACTAL
    k("fracDelay", 1, 0, 0, "DELAY", "Fractal delay", "ms", 0.1),
    k("fracWidth", 1, 1, 0, "WIDTH", "Fractal width", "ms", 0.1),
    k("fracRate", 1, 2, 0, "RATE", "Fractal rate", "", 0.01),
    k("fracBlend", 1, 0, 1, "BLEND", "Fractal blend", "", 0.01),
    k("fracFeedforward", 1, 1, 1, "FDFWD", "Fractal feedforward", "", 0.01),
    k("fracFeedback", 1, 2, 1, "FDBK", "Fractal feedback", "", 0.01),
    // STEREO
    k("stereoDelay", 2, 0, 0, "DELAY", "Stereo delay", "ms", 0.1),
    k("stereoWidth", 2, 1, 0, "WIDTH", "Stereo width", "ms", 0.1),
    k("stereoRate", 2, 2, 0, "RATE", "Stereo rate", "Hz", 0.05),
    k("stereoPhase", 2, 0, 1, "PHASE", "Stereo phase", "", 0.01),
    k("stereoBlend", 2, 1, 1, "BLEND", "Stereo blend", "", 0.01),
    k("stereoFeedforward", 2, 2, 1, "FDFWD", "Stereo feedforward", "", 0.01),
    k("stereoFeedback", 2, 0, 2, "FDBK", "Stereo feedback", "", 0.01),
    // STEREO FRACTAL
    k("sfDelay", 3, 0, 0, "DELAY", "Stereo fractal delay", "ms", 0.1),
    k("sfWidth", 3, 1, 0, "WIDTH", "Stereo fractal width", "ms", 0.1),
    k("sfRate", 3, 2, 0, "RATE", "Stereo fractal rate", "", 0.01),
    k("sfBlend", 3, 0, 1, "BLEND", "Stereo fractal blend", "", 0.01),
    k("sfFeedforward", 3, 1, 1, "FDFWD", "Stereo fractal feedforward", "", 0.01),
    k("sfFeedback", 3, 2, 1, "FDBK", "Stereo fractal feedback", "", 0.01),
    // ENSEMBLE (multivoice)
    Knob { param: "voices", section: 4, col: 0, row: 0, style: STEP, step: 1.0, legend: "VOICES", name: "Voices", unit: "" },
    k("voiceDelayBase", 4, 1, 0, "DELAY", "Delay base", "ms", 0.3),
    k("voiceSpread", 4, 2, 0, "SPREAD", "Voice spread", "ms", 0.01),
    k("voiceDetune", 4, 0, 1, "DETUNE", "Detune", "%", 0.05),
    k("voiceLfoRate", 4, 1, 1, "LFO", "Ensemble LFO rate", "Hz", 0.1),
    k("voiceAttenuation", 4, 2, 1, "ATTEN", "Output attenuation", "dB", 0.1),
    // TAP FLANGER
    k("tapFrequency", 5, 0, 0, "FREQ", "Flanger frequency", "Hz", 0.02),
    k("tapPhase", 5, 1, 0, "PHASE", "Flanger phase", "deg", 0.5),
    k("tapDepth", 5, 2, 0, "DEPTH", "Flanger depth", "%", 0.5),
    k("tapDelay", 5, 0, 1, "DELAY", "Flanger delay", "ms", 0.3),
    k("tapContour", 5, 1, 1, "CONTOUR", "Flanger contour", "Hz", 10.0),
    k("tapDry", 5, 2, 1, "DRY", "Flanger dry level", "dB", 0.5),
    k("tapWet", 5, 0, 2, "WET", "Flanger wet level", "dB", 0.5),
];

fn knob_at(knob: &Knob) -> (f32, f32) {
    (SECTION_X[knob.section] + COL_X[knob.col], ROW_Y[knob.row])
}

/// Hammertone: a dark grey plate with a faint texture, lit from the upper left
fn hammertone(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Hammertone });
    // the maker and the model, top left; the unit's name, top right
    kit::text_bold(c, 16.0, 10.0, "CORVANE", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 25.0), (104.0, 25.0), 0.9, INK);
    kit::text(c, 16.0, 29.0, "CE-80 ENSEMBLE CHORUS UNIT", 3.8, SOFT, Align::Left);
    kit::text(c, 744.0, 12.0, "BBD CHORUS  /  FLANGER", 4.4, INK, Align::Right);
    kit::text(c, 744.0, 19.0, "STEREO  OUTPUT", 3.4, SOFT, Align::Right);

    // the sections: titles, and the rules between them, and the rule above the mode band
    for (k, x) in SECTION_X.iter().enumerate() {
        kit::text_bold(c, x + 62.0, 42.0, SECTION_TITLES[k], 4.6, INK, Align::Center);
        if k > 0 {
            kit::rule(c, (*x, 34.0), (*x, 226.0), 0.8, SOFT);
        }
    }
    kit::rule(c, (14.0, 228.0), (746.0, 228.0), 0.8, SOFT);

    // the legend of each knob, under it
    for knob in &KNOBS {
        let (x, y) = knob_at(knob);
        kit::text(c, x, y + 16.0, knob.legend, 3.2, SOFT, Align::Center);
    }

    // the mode band: the dial's name and the positions beside it, the meter's legend
    kit::text_bold(c, 22.0, 236.0, "MODE", 3.8, INK, Align::Left);
    for (k, name) in MODE_NAMES.iter().enumerate() {
        kit::text(c, 100.0, 238.0 + 6.0 * k as f32, name, 3.2, INK, Align::Left);
    }
    kit::text(c, 348.0, 232.0, "OUTPUT", 3.6, SOFT, Align::Left);
}

/// The live meter: the output's peak of each side, a bar of LEDs (yellow, then red at the top)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    // (a live surface draws in its own corner: the strip starts at 0, 0)
    let (x, y, w, h) = (0.0, 0.0, METER.2, METER.3);
    kit::window(c, x, y, w, h, 2.0, 0x141416);
    let rows = [("OUT L", cx.live(0, 0.0)), ("OUT R", cx.live(1, 0.0))];
    for (k, (name, peak)) in rows.into_iter().enumerate() {
        let ry = y + 6.0 + 14.0 * k as f32;
        kit::text(c, x + 8.0, ry + 2.0, name, 3.4, 0xcfcabb, Align::Left);
        let level = kit::meter_level(peak, 40.0);
        kit::led_bar(c, x + 54.0, ry, w - 66.0, 7.0, 40, level, 0.7, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 280.0, hammertone),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("mode", DIAL_AT.0, DIAL_AT.1, DIAL, 1.0, "Mode", "").choices(&MODES),
    ];
    for knob in &KNOBS {
        let (x, y) = knob_at(knob);
        let control = kit::knob(knob.param, x, y, knob.style, knob.step, knob.name, knob.unit);
        controls.push(match knob.param {
            "tapContour" | "monoDelay" | "fracDelay" | "sfDelay" => control.log(),
            _ => control,
        });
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
