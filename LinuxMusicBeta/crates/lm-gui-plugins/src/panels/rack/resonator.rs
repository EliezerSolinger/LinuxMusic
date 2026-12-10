//! Resonator's rack face: a tuned feedback box of the seventies, lab instrument, 2U. Dark green enamel plate, cream silk
//! screen, a big amber knob for the note on a printed scale, collet knobs in blue (the detune and the spread) and red
//! (the comb's feedback and the lines' decay), a stepped mode knob, a lit FOLLOW button, and a nixie tube readout of
//! the frequency with a signal and a peak lamp (the plugin's live frame: the left side's Hz, the note followed, the two
//! sides' peaks). All its seven controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "resonator";

const PLATE: u32 = 0x25403a;
const INK: u32 = 0xe9e1c8;
const DIM: u32 = 0x9fb0a0;
const AMBER: u32 = 0xe0a040;

const NOTE_KNOB: RackKnob = RackKnob::new(KnobKind::ConsoleCap, 40, 0xc98a2a, 0xf6efd8);
const COLLET_BLUE: RackKnob = RackKnob::new(KnobKind::Collet, 26, 0x2f6fb0, 0xd8e4f0);
const COLLET_RED: RackKnob = RackKnob::new(KnobKind::Collet, 26, 0xb03a2c, 0xf4e0d8);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x1e1e1c, 0xe9e1c8).steps(7);

/// The modes, in the order of the plugin's choice (the knob's positions)
const MODES: [&str; 7] =
    ["combFilter", "combCubic", "combLinear", "combNoninterp", "allpassCubic", "allpassLinear", "allpassNoninterp"];

/// The knobs' centres: the note, the detunes and the feedbacks in the first row; the mode, the follow and the readout
/// below them
const NOTE: (f32, f32) = (88.0, 84.0);
const DETUNE: (f32, f32) = (170.0, 84.0);
const SPREAD: (f32, f32) = (226.0, 84.0);
const FB: (f32, f32) = (288.0, 84.0);
const DECAY: (f32, f32) = (346.0, 84.0);
const MODE: (f32, f32) = (416.0, 84.0);
const FOLLOW: (f32, f32) = (494.0, 84.0);

/// The nixie window (the frequency), below the mode, and the two lamps (signal, peak) above it
const WINDOW: (f32, f32, f32, f32) = (404.0, 108.0, 112.0, 26.0);
const LAMPS: (f32, f32) = (540.0, 84.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    kit::text_bold(c, 16.0, 12.0, "ORRERY", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 28.0), (150.0, 28.0), 0.8, DIM);
    kit::text(c, 16.0, 33.0, "TR-70 TUNED RESONATOR", 4.4, INK, Align::Left);
    kit::text(c, 16.0, 41.0, "COMB AND ALLPASS LINES", 3.6, DIM, Align::Left);

    // the scales and legends above the knobs (the row's labels sit at the top of each knob's box)
    kit::scale(c, NOTE, 26.0, 12, 2.4, INK);
    kit::text(c, NOTE.0, NOTE.1 - 36.0, "NOTE", 4.6, INK, Align::Center);
    kit::text(c, NOTE.0 - 28.0, NOTE.1 + 22.0, "C0", 3.6, DIM, Align::Center);
    kit::text(c, NOTE.0 + 28.0, NOTE.1 + 22.0, "D#5", 3.6, DIM, Align::Center);
    kit::text(c, DETUNE.0, DETUNE.1 - 22.0, "DETUNE", 4.4, INK, Align::Center);
    kit::text(c, DETUNE.0, DETUNE.1 + 18.0, "CENTS", 3.5, DIM, Align::Center);
    kit::text(c, SPREAD.0, SPREAD.1 - 22.0, "SPREAD", 4.4, INK, Align::Center);
    kit::text(c, SPREAD.0, SPREAD.1 + 18.0, "R SIDE", 3.5, DIM, Align::Center);
    kit::text(c, FB.0, FB.1 - 22.0, "FB COMB", 4.4, INK, Align::Center);
    kit::text(c, FB.0, FB.1 + 18.0, "COMB ONLY", 3.5, DIM, Align::Center);
    kit::text(c, DECAY.0, DECAY.1 - 22.0, "DECAY", 4.4, INK, Align::Center);
    kit::text(c, DECAY.0, DECAY.1 + 18.0, "LINES ONLY", 3.5, DIM, Align::Center);
    kit::text(c, MODE.0, MODE.1 - 28.0, "MODE", 4.4, INK, Align::Center);
    kit::text(c, FOLLOW.0, FOLLOW.1 - 22.0, "FOLLOW", 4.4, INK, Align::Center);

    // the printed key of the mode knob's seven positions
    kit::text(c, 16.0, 118.0, "1 COMB FILTER   2 COMB CUBIC   3 COMB LINEAR   4 COMB NONE", 3.6, INK, Align::Left);
    kit::text(c, 16.0, 127.0, "5 ALLPASS CUBIC   6 ALLPASS LINEAR   7 ALLPASS NONE", 3.6, INK, Align::Left);

    // the readout's window and the lamps' legends
    kit::window(c, WINDOW.0 - 6.0, WINDOW.1 - 6.0, WINDOW.2 + 12.0, WINDOW.3 + 12.0, 3.0, 0x0b0f0d);
    kit::text(c, WINDOW.0 + WINDOW.2 + 10.0, WINDOW.1 + 12.0, "HZ", 4.4, INK, Align::Left);
    kit::text(c, LAMPS.0 - 8.0, LAMPS.1 + 8.0, "SIG", 3.4, DIM, Align::Center);
    kit::text(c, LAMPS.0 + 8.0, LAMPS.1 + 8.0, "PK", 3.4, DIM, Align::Center);
}

/// The frequency of the left side, in nixie tubes (the note in Hz). The surface draws in its own corner.
fn draw_readout(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let hz = cx.live(0, 220.0).max(0.0);
    // whole hertz: the nixie's decimal point is a dot too small to read (220.0 reads as 2200)
    let text = format!("{:>4.0}", hz);
    kit::nixie(c, 8.0, 2.0, 22.0, &text);
}

/// The signal lamp (the sides carry something) and the peak lamp (an output past full scale)
fn draw_lamps(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let peak = cx.live(2, 0.0).max(cx.live(3, 0.0));
    let signal = (peak > 0.002) as u8 as f32;
    // the surface's own corner: its centre is half its width in and half its height down
    kit::peak_pair(c, cx.w / 2.0, cx.h / 2.0, 3.5, signal, (peak > 1.0) as u8 as f32);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::ThreeQuarter),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(570.0, 140.0, draw_face),
        kit::live("readout", WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, &[], draw_readout),
        kit::live("lamps", LAMPS.0 - 12.0, LAMPS.1 - 6.0, 24.0, 12.0, &[], draw_lamps),
        kit::knob("note", NOTE.0, NOTE.1, NOTE_KNOB, 1.0, "Note", ""),
        kit::knob("detune", DETUNE.0, DETUNE.1, COLLET_BLUE, 1.0, "Detune", "cents"),
        kit::knob("spread", SPREAD.0, SPREAD.1, COLLET_BLUE, 1.0, "Spread", "cents"),
        kit::knob("fb", FB.0, FB.1, COLLET_RED, 0.01, "Feedback", ""),
        kit::knob("decay", DECAY.0, DECAY.1, COLLET_RED, 0.1, "Decay", "s"),
        kit::knob("mode", MODE.0, MODE.1, MODE_KNOB, 1.0, "Mode", "").choices(&MODES),
        kit::switch("follow", FOLLOW.0, FOLLOW.1, SwitchKind::LitButton, AMBER, "Follow"),
    ],
    labels: vec![],
    file_drop: None,
});
