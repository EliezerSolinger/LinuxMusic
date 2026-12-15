//! Pitch Shifter Family's rack face: the ZELTRA ZH-2 DUAL HARMONIST, a two-voice digital harmoniser of the nineties,
//! 2U full width. A dark green anodized plate with cream silkscreen, a fluorescent (VFD) window on the left with the
//! shift in seven-segment digits and the notes in and out, the mode as a four-detent knob with its names printed
//! round it, the key (root and scale) at the top, and two rows of small grey caps (the voice's interval, the granular
//! mode's dry and wet, the second voice's interval and level) with amber lamp buttons for the second voice, the snap
//! and the formant hold. Every parameter and both choice fields are on the face. The window reads the live frame: the
//! output's peak, the note the vocoder hears, the shift of the first voice (see the plugin's header).

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "pitchfamily";

const GREEN: u32 = 0x2b4636;
const CREAM: u32 = 0xe9e4cf;
const SOFT: u32 = 0xb8c2b0;
const AMBER: u32 = 0xe0a040;
const CAP: RackKnob = RackKnob::new(KnobKind::RackCap, 26, 0xc9ccc8, 0x1b1d1f);
const BIG: RackKnob = RackKnob::new(KnobKind::RackCap, 32, 0xc9ccc8, 0x1b1d1f);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 40, 0x1b1d1f, CREAM);
const SCALE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0x1b1d1f, CREAM);
/// The display's window
const WINDOW: (f32, f32, f32, f32) = (18.0, 46.0, 232.0, 80.0);
/// The knob centres: row A (the key and the first voice), row B (the grain, the second voice and the lamps)
const ROW_A: f32 = 54.0;
const ROW_B: f32 = 108.0;
const MODE_X: f32 = 300.0;
const ROOT_X: f32 = 356.0;
const SCALE_X: f32 = 410.0;
const VOICE1: [(f32, &str); 5] = [(480.0, "RATIO"), (530.0, "SEMI"), (580.0, "RATE %"), (630.0, "FREQ"), (680.0, "CENTS")];
const LOWER: [(f32, &str); 3] = [(300.0, "DRY"), (350.0, "WET"), (410.0, "BUFFER")];
const VOICE2: [(f32, &str); 2] = [(530.0, "SECOND"), (580.0, "LEVEL")];
const VOICE2_SW: f32 = 470.0;
const SNAP_SW: f32 = 630.0;
const FORMANT_SW: f32 = 680.0;
const MODE_NAMES: [&str; 4] = ["PHASE", "HQ", "GRAN", "AM"];
const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// A MIDI note's name ("A4")
fn note_name(midi: i32) -> String {
    format!("{}{}", NOTES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1)
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: GREEN, finish: Finish::Anodized });
    kit::text_bold(c, 30.0, 10.0, "ZELTRA", 13.0, CREAM, Align::Left);
    kit::text(c, 30.0, 28.0, "ZH-2 DUAL HARMONIST", 5.0, CREAM, Align::Left);
    kit::text(c, 30.0, 36.0, "TWO-VOICE DIGITAL HARMONIZER", 3.4, SOFT, Align::Left);
    // the group captions, each under a broken rule
    let group = |c: &mut Canvas, from: f32, to: f32, y: f32, name: &str| {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, y), (mid - half, y), 0.8, CREAM);
        kit::rule(c, (mid + half, y), (to, y), 0.8, CREAM);
        kit::text(c, mid, y - 2.5, name, 4.0, CREAM, Align::Center);
    };
    group(c, MODE_X - 20.0, SCALE_X + 20.0, 12.0, "KEY");
    group(c, VOICE1[0].0 - 20.0, VOICE1[4].0 + 20.0, 12.0, "VOICE 1");
    group(c, LOWER[0].0 - 20.0, LOWER[1].0 + 20.0, 88.0, "GRAIN");
    group(c, VOICE2_SW - 24.0, VOICE2[1].0 + 20.0, 88.0, "VOICE 2");
    group(c, SNAP_SW - 22.0, FORMANT_SW + 22.0, 88.0, "KEY LAMPS");
    // the mode's names round its four detents (positions at -135, -45, 45 and 135 degrees from the top)
    let r = 30.0f32;
    for (k, name) in MODE_NAMES.iter().enumerate() {
        let theta = (-135.0 + 90.0 * k as f32).to_radians();
        let (x, y) = (MODE_X + r * theta.sin(), ROW_A - r * theta.cos());
        kit::text(c, x, y - 2.0, name, 3.4, CREAM, Align::Center);
    }
    kit::text(c, ROOT_X, ROW_A + 22.0, "ROOT", 4.2, CREAM, Align::Center);
    kit::text(c, SCALE_X, ROW_A + 22.0, "SCALE", 4.2, CREAM, Align::Center);
    for (x, name) in VOICE1 {
        kit::text(c, x, ROW_A + 22.0, name, 4.2, CREAM, Align::Center);
    }
    for (x, name) in LOWER {
        kit::text(c, x, ROW_B + 19.0, name, 4.2, CREAM, Align::Center);
    }
    for (x, name) in VOICE2 {
        kit::text(c, x, ROW_B + 19.0, name, 4.2, CREAM, Align::Center);
    }
    kit::text(c, VOICE2_SW, ROW_B + 13.0, "ON", 3.6, SOFT, Align::Center);
    kit::text(c, SNAP_SW, ROW_B + 13.0, "SNAP", 3.6, SOFT, Align::Center);
    kit::text(c, FORMANT_SW, ROW_B + 13.0, "FORMANT", 3.6, SOFT, Align::Center);
    kit::screw(c, 744.0, 10.0, 1.6, 40.0);
    kit::screw(c, 744.0, 130.0, 1.6, 115.0);
    kit::vent(c, 730.0, 14.0, 22.0, 26.0, 6);
    kit::text(c, 741.0, 44.0, "SER 90-2108", 3.2, SOFT, Align::Center);
    kit::text(c, WINDOW.0 + WINDOW.2 / 2.0, WINDOW.1 + WINDOW.3 + 5.0, "SHIFT / NOTES", 3.6, SOFT, Align::Center);
}

/// The window: the shift in seven-segment digits, the notes in and out, the second voice's interval, the level bar
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let g = Glass::Vfd;
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, g);
    let shift = cx.live(2, 0.0);
    let note = cx.live(1, -1.0);
    let peak = cx.live(0, 0.0);
    kit::lcd_text(c, 8.0, 6.0, "SHIFT", 4.2, g, Align::Left);
    kit::lcd_text(c, cx.w - 8.0, 6.0, "ST", 4.2, g, Align::Right);
    let shown = format!("{}{}", if shift < -0.05 { "-" } else { "+" }, kit::number(f64::from(shift.abs()), 1, 4));
    kit::seg7(c, cx.w - 18.0, 14.0, &shown, 22.0, g);
    let (input, output) = if note >= 0.0 {
        let m = note.round() as i32;
        (note_name(m), note_name((note + shift).round() as i32))
    } else {
        ("--".to_string(), "--".to_string())
    };
    kit::lcd_text(c, 8.0, 42.0, &format!("IN {input}"), 4.0, g, Align::Left);
    kit::lcd_text(c, cx.w - 8.0, 42.0, &format!("OUT {output}"), 4.0, g, Align::Right);
    let second = (cx.param)("second");
    let v2 = if (cx.param)("voice2") > 0.5 { format!("V2 {}{}", if second < 0.0 { "" } else { "+" }, second.round() as i32) } else { "V2 OFF".to_string() };
    kit::lcd_text(c, 8.0, 52.0, &v2, 3.6, g, Align::Left);
    // the output level, a bar along the bottom
    let (x0, x1, y) = (8.0, cx.w - 8.0, cx.h - 9.0);
    kit::rule(c, (x0, y), (x1, y), 1.0, 0x3a4a3e);
    kit::rule(c, (x0, y), (x0 + (x1 - x0) * peak.clamp(0.0, 1.0).sqrt(), y), 2.0, 0xd8ffd0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: GREEN,
    controls: [vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("display", WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, &[], draw_display),
        kit::knob("mode", MODE_X, ROW_A, MODE_KNOB.steps(4), 1.0, "Mode", "").choices(&["phase", "hq", "granular", "am"]),
        kit::knob("root", ROOT_X, ROW_A, CAP, 1.0, "Root", ""),
        kit::knob("scale", SCALE_X, ROW_A, SCALE_KNOB.steps(2), 1.0, "Scale", "").choices(&["major", "minor"]),
        kit::knob("ratio", VOICE1[0].0, ROW_A, BIG, 0.01, "Ratio", "x"),
        kit::knob("semitone", VOICE1[1].0, ROW_A, CAP, 1.0, "Semitone", "st"),
        kit::knob("rate", VOICE1[2].0, ROW_A, CAP, 1.0, "Rate", "%"),
        kit::knob("frequency", VOICE1[3].0, ROW_A, CAP, 0.01, "Frequency", "x").log(),
        kit::knob("cents", VOICE1[4].0, ROW_A, CAP, 1.0, "Cents", "ct"),
        kit::knob("dry", LOWER[0].0, ROW_B, CAP, 0.5, "Dry level", "dB"),
        kit::knob("wet", LOWER[1].0, ROW_B, CAP, 0.5, "Wet level", "dB"),
        kit::knob("buffer", LOWER[2].0, ROW_B, CAP, 1.0, "Buffer size", ""),
        kit::switch("voice2", VOICE2_SW, ROW_B - 6.0, SwitchKind::LedButton, AMBER, "Second voice"),
        kit::knob("second", VOICE2[0].0, ROW_B, CAP, 1.0, "Second voice interval", "st"),
        kit::knob("level2", VOICE2[1].0, ROW_B, CAP, 0.5, "Second voice level", "dB"),
        kit::switch("snap", SNAP_SW, ROW_B - 6.0, SwitchKind::LedButton, AMBER, "Scale snap"),
        kit::switch("formant", FORMANT_SW, ROW_B - 6.0, SwitchKind::LedButton, AMBER, "Formant hold"),
    ], kit::low_latency(736.0, 104.0, kit::SwitchKind::MiniToggle, CREAM, true)].concat(),
    labels: vec![],
    file_drop: None,
});
