//! CAPS tube amplifiers and preamps' rack face: a 60s tube guitar preamp head, "ALDERMOOR CH-60" (an invented maker and
//! model), 4U full width. Grey-silver tolex on the plate, black legends printed under each knob, black valve knobs with
//! a white pointer skirt (the TubeSkirt of the 50s and 60s amplifiers), a neon pilot lamp at the top right.
//!
//! The model is a stepped knob (`model`, seven positions in the original's order, their names on a ring around it), the
//! stack of the two tone-stack models a second stepped knob (`stack`). Row one is the channel the tube models share:
//! GAIN, TEMP (the temperature of the tube's operating point; PRE TEMP is the same control for PreampIII), DRIVE and the
//! four tone bands of AmpIV and PreampIV (BASS, MID, TREBLE, HI in dB). Row two is AmpV (its own gain, bass, tone,
//! drive, watts) and AmpVTS (its gain, drive, watts and the stack's bass, mid, treble). Row three is the stack on its
//! own (TS BASS, TS MID, TS TREBLE) with the stack selector. The controls a model does not use still turn, and do
//! nothing for it; the model's name is the legend the rack shows in the window's title.
//!
//! The live frame: the peak input and the peak output (linear, 1 = full scale), two bars on the right of row one: the
//! input bar and the output bar with a red clip zone above 0 dBFS (the output's bar reads its peak in dB, 40 dB of
//! scale). Both come from the frame, the bars fall when the signal does.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "capsamp";

/// The plate: a grey-silver tolex, the amplifier's own
const PLATE: u32 = 0xa9adb1;
const INK: u32 = 0x111113;

const KNOB: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 32, 0x111113, 0xf2f0e6);
const KNOB_SMALL: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 28, 0x111113, 0xf2f0e6);
const MODEL_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 40, 0x17181b, 0xf2f0e6).steps(7);
const STACK_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x17181b, 0xf2f0e6).steps(6);

/// Row centres (y) and the knobs' names under them
const ROW1: f32 = 92.0;
const ROW2: f32 = 168.0;
const ROW3: f32 = 238.0;

const MODEL_KEYS: [&str; 7] = ["preampIII", "preampIV", "ampIII", "ampIV", "ampV", "ampVTS", "toneStack"];
const MODEL_RING: [&str; 7] = ["PRE III", "PRE IV", "AMP III", "AMP IV", "AMP V", "VTS", "STACK"];
const STACK_KEYS: [&str; 6] = ["bassman59", "twin69", "princeton64", "jcm800", "lead2000", "ac30"];
const STACK_RING: [&str; 6] = ["59", "69", "64", "JCM", "2000", "AC30"];

/// A knob's legend, printed under it
fn legend(c: &mut Canvas, x: f32, y: f32, s: &str) {
    kit::text(c, x, y, s, 3.9, INK, Align::Center);
}

/// The black legend of a group, over a thin rule
fn group(c: &mut Canvas, x0: f32, x1: f32, y: f32, s: &str) {
    kit::text_bold(c, (x0 + x1) / 2.0, y, s, 4.4, INK, Align::Center);
    kit::rule(c, (x0 + 4.0, y + 7.2), (x1 - 4.0, y + 7.2), 0.6, INK);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Tolex });
    // the head's name, in a black strip across the top
    kit::rule(c, (14.0, 44.0), (746.0, 44.0), 0.6, INK);
    kit::text_bold(c, 22.0, 8.0, "ALDERMOOR", 12.0, INK, Align::Left);
    kit::text(c, 22.0, 26.0, "TUBE PREAMP HEAD", 4.2, INK, Align::Left);
    kit::text_bold(c, 738.0, 12.0, "CH-60", 9.0, INK, Align::Right);
    kit::text(c, 738.0, 26.0, "SEVEN-MODEL SET", 3.8, INK, Align::Right);
    kit::neon(c, 586.0, 24.0, 4.6, 1.0);
    kit::text(c, 572.0, 21.5, "POWER", 3.4, INK, Align::Right);

    // row one: the model, the input, the tube's operating point, the drive and the four bands
    kit::scale_labels(c, (64.0, ROW1), 35.0, &MODEL_RING, 3.1, INK);
    legend(c, 64.0, ROW1 + 31.0, "MODEL");
    group(c, 116.0, 292.0, 52.0, "INPUT");
    legend(c, 150.0, ROW1 + 22.0, "GAIN");
    legend(c, 208.0, ROW1 + 22.0, "TEMP");
    legend(c, 262.0, ROW1 + 22.0, "PRE TEMP");
    group(c, 300.0, 556.0, 52.0, "DRIVE AND TONE");
    legend(c, 336.0, ROW1 + 22.0, "DRIVE");
    legend(c, 390.0, ROW1 + 22.0, "BASS");
    legend(c, 448.0, ROW1 + 22.0, "MID");
    legend(c, 506.0, ROW1 + 22.0, "TREBLE");
    legend(c, 556.0, ROW1 + 22.0, "HI");
    // the meters: the input and output bars, under a group rule
    group(c, 588.0, 740.0, 52.0, "LEVEL");
    legend(c, 616.0, ROW1 + 22.0, "IN");
    legend(c, 690.0, ROW1 + 22.0, "OUT");

    // row two: AmpV, then AmpVTS
    group(c, 26.0, 342.0, ROW2 - 36.0, "AMP V");
    legend(c, 56.0, ROW2 + 22.0, "GAIN");
    legend(c, 116.0, ROW2 + 22.0, "BASS");
    legend(c, 176.0, ROW2 + 22.0, "TONE");
    legend(c, 236.0, ROW2 + 22.0, "DRIVE");
    legend(c, 296.0, ROW2 + 22.0, "WATTS");
    group(c, 360.0, 738.0, ROW2 - 36.0, "AMP VTS");
    legend(c, 380.0, ROW2 + 22.0, "GAIN");
    legend(c, 440.0, ROW2 + 22.0, "DRIVE");
    legend(c, 500.0, ROW2 + 22.0, "WATTS");
    legend(c, 560.0, ROW2 + 22.0, "BASS");
    legend(c, 620.0, ROW2 + 22.0, "MID");
    legend(c, 680.0, ROW2 + 22.0, "TREBLE");

    // row three: the stack on its own, with its selector
    kit::scale_labels(c, (64.0, ROW3), 31.0, &STACK_RING, 3.0, INK);
    legend(c, 64.0, ROW3 + 34.0, "STACK");
    group(c, 116.0, 292.0, ROW3 - 36.0, "TONE STACK");
    legend(c, 150.0, ROW3 + 22.0, "BASS");
    legend(c, 210.0, ROW3 + 22.0, "MID");
    legend(c, 270.0, ROW3 + 22.0, "TREBLE");
    kit::text(c, 690.0, ROW3 - 10.0, "AMP VTS STACK", 3.6, INK, Align::Center);
    kit::text(c, 690.0, ROW3 + 4.0, "SEE ROW TWO", 3.2, INK, Align::Center);
    kit::screw(c, 16.0, 14.0, 3.0, 40.0);
    kit::screw(c, 744.0, 14.0, 3.0, 110.0);
    kit::screw(c, 16.0, 262.0, 3.0, 70.0);
    kit::screw(c, 744.0, 262.0, 3.0, 20.0);
}

fn draw_meters(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let peak_in = cx.live(0, 0.0);
    let peak_out = cx.live(1, 0.0);
    let (x, y, w, h) = (606.0, 70.0, 10.0, 40.0);
    kit::led_bar(c, x, y, w, h, 14, kit::meter_level(peak_in, 40.0), 0.75, 0.95);
    let (x, y) = (680.0, 70.0);
    kit::led_bar(c, x, y, w, h, 14, kit::meter_level(peak_out, 40.0), 0.75, 0.95);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let controls = vec![
        kit::backdrop(760.0, 280.0, draw_face),
        kit::live("meters", 600.0, 66.0, 96.0, 48.0, &[], draw_meters),
        kit::knob("model", 64.0, ROW1, MODEL_KNOB, 1.0, "Model", "").choices(&MODEL_KEYS),
        kit::knob("gain", 150.0, ROW1, KNOB, 0.1, "Gain", ""),
        kit::knob("temperature", 208.0, ROW1, KNOB_SMALL, 0.01, "Temperature", ""),
        kit::knob("preTemperature", 262.0, ROW1, KNOB_SMALL, 0.01, "Pre temperature", ""),
        kit::knob("drive", 336.0, ROW1, KNOB_SMALL, 0.01, "Drive", ""),
        kit::knob("bass", 390.0, ROW1, KNOB_SMALL, 0.5, "Bass", "dB"),
        kit::knob("mid", 448.0, ROW1, KNOB_SMALL, 0.5, "Mid", "dB"),
        kit::knob("treble", 506.0, ROW1, KNOB_SMALL, 0.5, "Treble", "dB"),
        kit::knob("hi", 556.0, ROW1, KNOB_SMALL, 0.5, "Hi", "dB"),
        kit::knob("vGain", 56.0, ROW2, KNOB_SMALL, 0.03, "Gain", ""),
        kit::knob("vBass", 116.0, ROW2, KNOB_SMALL, 0.2, "Bass", "dB"),
        kit::knob("tone", 176.0, ROW2, KNOB_SMALL, 0.01, "Tone", ""),
        kit::knob("vDrive", 236.0, ROW2, KNOB_SMALL, 0.01, "Drive", ""),
        kit::knob("watts", 296.0, ROW2, KNOB_SMALL, 1.5, "Watts", "W"),
        kit::knob("vtsGain", 380.0, ROW2, KNOB_SMALL, 0.03, "Gain", ""),
        kit::knob("vtsDrive", 440.0, ROW2, KNOB_SMALL, 0.01, "Drive", ""),
        kit::knob("vtsWatts", 500.0, ROW2, KNOB_SMALL, 0.01, "Watts", ""),
        kit::knob("vtsBass", 560.0, ROW2, KNOB_SMALL, 0.01, "Bass", ""),
        kit::knob("vtsMid", 620.0, ROW2, KNOB_SMALL, 0.01, "Mid", ""),
        kit::knob("vtsTreble", 680.0, ROW2, KNOB_SMALL, 0.01, "Treble", ""),
        kit::knob("stack", 64.0, ROW3, STACK_KNOB, 1.0, "Stack", "").choices(&STACK_KEYS),
        kit::knob("tsBass", 150.0, ROW3, KNOB_SMALL, 0.01, "Bass", ""),
        kit::knob("tsMid", 210.0, ROW3, KNOB_SMALL, 0.01, "Mid", ""),
        kit::knob("tsTreble", 270.0, ROW3, KNOB_SMALL, 0.01, "Treble", ""),
    ];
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
