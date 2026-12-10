//! Modulator Family's rack face: a 60s musique-concrete lab ring modulator, 2U, the full rack width. Slate enamel plate,
//! black and ivory bakelite knobs, a stepped mode selector (LFO, EXT, AM) and a tuning selector (FREE, NOTE), a needle
//! meter on the output (the plugin's live frame) and a neon lamp that lights when a key is in use. All its nine knobs
//! and its two fields are on the face. The invented maker is ORRELL, the model RM-60.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "modulatorfamily";

const PLATE: u32 = 0x4d5a63;
const INK: u32 = 0xf2efe6;
const DIM: u32 = 0xb9c4cc;
const IVORY: u32 = 0xd9d3bf;
const BLACK: u32 = 0x1c1a18;
const MARK: u32 = 0x2a2e33;

const KNOB_Y: f32 = 86.0;
/// The mode selector (three steps), the tuning selector (two), the carrier (depth, frequency), the wave levels, the
/// key offset and the mix (carrier offset, wet, follow)
const MODE_X: f32 = 50.0;
const TUNING: f32 = 108.0;
const DEPTH: f32 = 176.0;
const FREQ: f32 = 242.0;
const WAVES: [(f32, &str); 4] = [(312.0, "SINE"), (364.0, "TRI"), (416.0, "SAW"), (468.0, "SQUARE")];
const OFFSET: f32 = 530.0;
const WET: f32 = 586.0;
const FOLLOW: f32 = 642.0;
/// The meter (its surface, 44 px square) and the key lamp (a 20 px square) at the right
const METER: (f32, f32, f32) = (684.0, 44.0, 44.0);
const KEY_LAMP: (f32, f32, f32) = (696.0, 98.0, 20.0);
/// The output meter's full scale: dB below full scale at the far end of the needle
const RANGE: f32 = 36.0;

const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, IVORY, MARK).steps(3);
const TUNING_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 26, IVORY, MARK).steps(2);
const BIG: RackKnob = RackKnob::new(KnobKind::Bakelite, 40, BLACK, INK);
const WAVE_KNOB: RackKnob = RackKnob::new(KnobKind::Knurled, 26, 0xc9ccd0, MARK);
const AM_KNOB: RackKnob = RackKnob::new(KnobKind::Bakelite, 30, IVORY, MARK);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    kit::text_bold(c, 18.0, 13.0, "ORRELL", 13.0, INK, Align::Left);
    kit::text(c, 18.0, 39.0, "RING MODULATOR", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 50.0, "MODEL RM-60  MUSIQUE CONCRETE LAB", 3.6, DIM, Align::Left);

    // the names over the knobs
    kit::text(c, MODE_X, 30.0, "MODE", 4.2, INK, Align::Center);
    kit::text(c, TUNING, 30.0, "TUNING", 4.2, INK, Align::Center);
    kit::text(c, DEPTH, 30.0, "DEPTH", 4.2, INK, Align::Center);
    kit::text(c, FREQ, 30.0, "FREQ HZ", 4.2, INK, Align::Center);
    for (x, name) in WAVES {
        kit::text(c, x, 30.0, name, 3.8, INK, Align::Center);
    }
    kit::text(c, OFFSET, 30.0, "OFFSET", 4.2, INK, Align::Center);
    kit::text(c, WET, 30.0, "WET", 4.2, INK, Align::Center);
    kit::text(c, FOLLOW, 30.0, "FOLLOW", 4.2, INK, Align::Center);

    // the scales: the mode's and the tuning's steps, the depth's ends, the levels' ends
    kit::scale_labels(c, (MODE_X, KNOB_Y), 23.0, &["LFO", "EXT", "AM"], 3.2, DIM);
    kit::scale_labels(c, (TUNING, KNOB_Y), 22.0, &["FREE", "NOTE"], 3.2, DIM);
    kit::scale(c, (DEPTH, KNOB_Y), 24.0, 11, 2.2, INK);
    kit::scale_labels(c, (DEPTH, KNOB_Y), 30.0, &["0", "1", "2"], 3.4, DIM);
    kit::scale(c, (FREQ, KNOB_Y), 24.0, 11, 2.2, INK);
    for (x, _) in WAVES {
        kit::text(c, x, KNOB_Y + 20.0, "-1", 3.2, DIM, Align::Center);
        kit::text(c, x + 14.0, KNOB_Y + 20.0, "+1", 3.2, DIM, Align::Center);
    }
    kit::text(c, FREQ, KNOB_Y + 26.0, "1 - 1000", 3.4, DIM, Align::Center);
    kit::text(c, OFFSET, KNOB_Y + 22.0, "-1 / +1", 3.2, DIM, Align::Center);
    kit::text(c, WET, KNOB_Y + 22.0, "DRY / WET", 3.2, DIM, Align::Center);
    kit::text(c, FOLLOW, KNOB_Y + 22.0, "OFF / ON", 3.2, DIM, Align::Center);

    // the groups, over their knobs at the foot of the plate
    for (x0, x1, name) in [
        (MODE_X - 26.0, TUNING + 26.0, "SELECT"),
        (DEPTH - 26.0, FREQ + 26.0, "CARRIER"),
        (WAVES[0].0 - 20.0, WAVES[3].0 + 20.0, "WAVE LEVELS"),
        (OFFSET - 22.0, FOLLOW + 22.0, "KEY AND MIX"),
    ] {
        kit::rule(c, (x0, 118.0), (x1, 118.0), 0.6, DIM);
        kit::text(c, (x0 + x1) / 2.0, 122.0, name, 3.8, INK, Align::Center);
    }

    // the output meter's window, and its legend
    let (mx, my, size) = (METER.0, METER.1, METER.2);
    kit::window(c, mx - 4.0, my - 4.0, size + 8.0, size + 8.0, 2.0, 0x0a0c0e);
    kit::text(c, mx + size / 2.0, 14.0, "OUT DB", 3.8, INK, Align::Center);
    kit::text(c, KEY_LAMP.0 + KEY_LAMP.2 / 2.0, 122.0, "KEY", 3.6, INK, Align::Center);
}

/// The output's needle, from the live frame's output peak (the second value)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let peak = cx.live(1, 0.0);
    let deflection = kit::meter_level(peak, RANGE);
    kit::needle_meter(c, cx.w / 2.0, cx.h / 2.0, cx.w.min(cx.h) / 2.0 - 2.0, deflection, 0xf4efe0, "OUT", 0.8);
}

/// The key lamp: lit while the key (the modulator, or the am key) is in use (the frame's fourth value)
fn draw_key(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let lit = cx.live(3, 0.0).clamp(0.0, 1.0);
    kit::neon(c, cx.w / 2.0, cx.h / 2.0, cx.w.min(cx.h) / 2.0 - 1.0, lit);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.2, &[], draw_meter),
        kit::live("key", KEY_LAMP.0, KEY_LAMP.1, KEY_LAMP.2, KEY_LAMP.2, &[], draw_key),
        kit::knob("mode", MODE_X, KNOB_Y, MODE_KNOB, 1.0, "Mode", "").choices(&["lfo", "external", "am"]),
        kit::knob("tuning", TUNING, KNOB_Y, TUNING_KNOB, 1.0, "Tuning", "").choices(&["free", "note"]),
        kit::knob("depth", DEPTH, KNOB_Y, BIG, 0.02, "Depth", ""),
        kit::knob("freq", FREQ, KNOB_Y, BIG, 1.0, "Frequency", "Hz").log(),
        kit::knob("sineLevel", WAVES[0].0, KNOB_Y, WAVE_KNOB, 0.02, "Sine", ""),
        kit::knob("triLevel", WAVES[1].0, KNOB_Y, WAVE_KNOB, 0.02, "Triangle", ""),
        kit::knob("sawLevel", WAVES[2].0, KNOB_Y, WAVE_KNOB, 0.02, "Sawtooth", ""),
        kit::knob("squareLevel", WAVES[3].0, KNOB_Y, WAVE_KNOB, 0.02, "Square", ""),
        kit::knob("carrierOffset", OFFSET, KNOB_Y, AM_KNOB, 0.02, "Carrier offset", ""),
        kit::knob("wet", WET, KNOB_Y, AM_KNOB, 1.0, "Wet", "%"),
        kit::knob("follow", FOLLOW, KNOB_Y, AM_KNOB, 1.0, "Follow", "%"),
    ],
    labels: vec![],
    file_drop: None,
});
