//! Flanger family's rack face: "MARROW MF-70 SWEEP FLANGER", a seventies stomp-box flanger made a rack unit, 4U full
//! width. A deep teal enamel with cream silk screen; the four flangers in four sections: the FLANGER (a big SWEEP knob,
//! the base delay, the rate, the feedback, a lit THRU ZERO switch), the DJ (period, depth, feedback, a mix, and the LFO
//! reset and the KILL switches), the RETRO (stall and frequency) and the GIANT (two delays with their LFOs, the feedback,
//! the wet level and the DOUBLE switch). On the left the mode dial (flanger, dj, retro, giant) and the tempo sync; a
//! meter strip shows the sweep and the two output peaks from the live frame. Every parameter and field is on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "flangerfamily";

const INK: u32 = 0xe9e2cc;
const SOFT: u32 = 0x9fb8ae;
const PLATE: u32 = 0x1f4d47;
const LAMP: u32 = 0xf2a33a;

/// The big sweep: a skirted pointer knob, cream
const SWEEP: RackKnob = RackKnob::new(KnobKind::Skirted, 48, 0x111a18, 0xf6efd6);
/// The secondary knobs: black pointer knobs with a cream mark
const POINT: RackKnob = RackKnob::new(KnobKind::Pointer, 30, 0x171f1d, 0xf6efd6);
const POINT_S: RackKnob = RackKnob::new(KnobKind::Pointer, 24, 0x171f1d, 0xf6efd6);
/// The mode and the sync: stepped dials, cream
const MODE_DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 40, 0x0d1412, 0xf6efd6);
const SYNC_DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 34, 0x0d1412, 0xf6efd6);

/// The column centres of the sections and their rows
const ROW_A: f32 = 118.0;
const ROW_B: f32 = 186.0;
const ROW_C: f32 = 236.0;
const FL_SWEEP: (f32, f32) = (206.0, ROW_A);
const FL_BASE: (f32, f32) = (272.0, ROW_A);
const FL_RATE: (f32, f32) = (206.0, ROW_B);
const FL_FDBK: (f32, f32) = (262.0, ROW_B);
const FL_ZERO: (f32, f32) = (312.0, ROW_B);
const DJ_PERIOD: (f32, f32) = (360.0, ROW_A);
const DJ_DEPTH: (f32, f32) = (420.0, ROW_A);
const DJ_FDBK: (f32, f32) = (474.0, ROW_A);
const DJ_MIX: (f32, f32) = (360.0, ROW_B);
const DJ_RESET: (f32, f32) = (420.0, ROW_B);
const DJ_KILL: (f32, f32) = (474.0, ROW_B);
const RT_STALL: (f32, f32) = (556.0, ROW_A);
const RT_FREQ: (f32, f32) = (556.0, ROW_B);
const GF_FREQ1: (f32, f32) = (624.0, ROW_A);
const GF_DELAY1: (f32, f32) = (670.0, ROW_A);
const GF_DOUBLE: (f32, f32) = (716.0, ROW_A);
const GF_FREQ2: (f32, f32) = (624.0, ROW_B);
const GF_DELAY2: (f32, f32) = (670.0, ROW_B);
const GF_WET: (f32, f32) = (716.0, ROW_B);
const GF_FDBK: (f32, f32) = (624.0, ROW_C);
const MODE_AT: (f32, f32) = (56.0, 112.0);
const SYNC_AT: (f32, f32) = (56.0, 186.0);
/// The meter strip: left, top, width, height
const METER: (f32, f32, f32, f32) = (14.0, 224.0, 94.0, 40.0);

const MODES: [&str; 4] = ["flanger", "dj", "retro", "giant"];
const SYNCS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];

/// Deep teal enamel: a gradient, darker at the foot
fn enamel(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    kit::gradient_rect(c, x, y, w, h, Rgba::rgb(38, 92, 84), Rgba::rgb(24, 66, 60));
}

/// A section's frame: a fine rule over the title and a shallow box round its knobs
fn section(c: &mut Canvas, x0: f32, x1: f32, title: &str) {
    kit::rule(c, (x0, 40.0), (x1, 40.0), 0.8, SOFT);
    kit::text_bold(c, (x0 + x1) / 2.0, 30.0, title, 5.0, INK, Align::Center);
    kit::window(c, x0, 46.0, x1 - x0, 206.0, 4.0, 0x0f2a26);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    enamel(c, 0.0, 0.0, cx.w, cx.h);
    kit::text_bold(c, 16.0, 10.0, "MARROW", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 25.0), (120.0, 25.0), 0.9, INK);
    kit::text(c, 16.0, 29.0, "MF-70 SWEEP FLANGER", 3.8, SOFT, Align::Left);
    kit::text(c, 744.0, 12.0, "FLANGER  /  DJ  /  RETRO  /  GIANT", 4.4, INK, Align::Right);
    kit::text(c, 744.0, 19.0, "TAPE-FREE SWEEP UNIT", 3.4, SOFT, Align::Right);

    // the mode and the sync
    kit::text_bold(c, 56.0, 72.0, "MODE", 4.6, INK, Align::Center);
    kit::text(c, 56.0, 150.0, "TEMPO SYNC", 3.6, INK, Align::Center);

    // the four sections
    section(c, 116.0, 330.0, "FLANGER");
    section(c, 340.0, 514.0, "DJ");
    section(c, 524.0, 590.0, "RETRO");
    section(c, 600.0, 746.0, "GIANT");

    // flanger legends
    kit::text_bold(c, 206.0, 80.0, "SWEEP", 4.6, INK, Align::Center);
    kit::text(c, 272.0, 96.0, "BASE MS", 3.4, SOFT, Align::Center);
    kit::text(c, 206.0, 160.0, "RATE HZ", 3.4, SOFT, Align::Center);
    kit::text(c, 262.0, 160.0, "FDBK", 3.4, SOFT, Align::Center);
    kit::text(c, 312.0, 160.0, "THRU ZERO", 3.4, SOFT, Align::Center);

    // dj legends
    kit::text(c, 360.0, 96.0, "PERIOD S", 3.4, SOFT, Align::Center);
    kit::text(c, 420.0, 96.0, "DEPTH MS", 3.4, SOFT, Align::Center);
    kit::text(c, 474.0, 96.0, "FDBK %", 3.4, SOFT, Align::Center);
    kit::text(c, 360.0, 160.0, "MIX %", 3.4, SOFT, Align::Center);
    kit::text(c, 420.0, 160.0, "LFO RESET", 3.4, SOFT, Align::Center);
    kit::text(c, 474.0, 160.0, "KILL", 3.4, SOFT, Align::Center);

    // retro legends
    kit::text(c, 556.0, 96.0, "STALL MS", 3.4, SOFT, Align::Center);
    kit::text(c, 556.0, 160.0, "FREQ HZ", 3.4, SOFT, Align::Center);

    // giant legends
    kit::text(c, 624.0, 96.0, "FREQ 1", 3.4, SOFT, Align::Center);
    kit::text(c, 670.0, 96.0, "DELAY 1", 3.4, SOFT, Align::Center);
    kit::text(c, 716.0, 96.0, "DOUBLE", 3.4, SOFT, Align::Center);
    kit::text(c, 624.0, 164.0, "FREQ 2", 3.4, SOFT, Align::Center);
    kit::text(c, 670.0, 164.0, "DELAY 2", 3.4, SOFT, Align::Center);
    kit::text(c, 716.0, 164.0, "WET", 3.4, SOFT, Align::Center);
    kit::text(c, 624.0, 212.0, "FDBK %", 3.4, SOFT, Align::Center);
}

/// The live meter: the sweep's position and the output's two peaks, each a bar of LEDs
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (x, y, w, h) = (0.0, 0.0, METER.2, METER.3);
    kit::window(c, x, y, w, h, 2.0, 0x0a1715);
    let rows = [("SWEEP", cx.live(0, 0.0)), ("OUT L", cx.live(1, 0.0)), ("OUT R", cx.live(2, 0.0))];
    for (k, (name, level)) in rows.into_iter().enumerate() {
        let ry = y + 3.0 + 12.0 * k as f32;
        kit::text(c, x + 4.0, ry + 3.0, name, 3.2, SOFT, Align::Left);
        kit::led_bar(c, x + 40.0, ry + 1.0, w - 46.0, 6.0, 30, level.clamp(0.0, 1.0), 0.7, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let controls = vec![
        kit::backdrop(760.0, 280.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("mode", MODE_AT.0, MODE_AT.1, MODE_DIAL, 1.0, "Mode", "").choices(&MODES),
        kit::knob("sync", SYNC_AT.0, SYNC_AT.1, SYNC_DIAL, 1.0, "Tempo sync", "").choices(&SYNCS),
        // the flanger
        kit::knob("flSweep", FL_SWEEP.0, FL_SWEEP.1, SWEEP, 0.1, "Sweep (max slowdown)", "ms"),
        kit::knob("flBase", FL_BASE.0, FL_BASE.1, POINT, 0.1, "Base delay", "ms"),
        kit::knob("flRate", FL_RATE.0, FL_RATE.1, POINT, 0.01, "LFO rate", "Hz").log(),
        kit::knob("flFeedback", FL_FDBK.0, FL_FDBK.1, POINT_S, 0.01, "Feedback", ""),
        kit::switch("flZero", FL_ZERO.0, FL_ZERO.1, SwitchKind::LitButton, LAMP, "Through zero"),
        // the dj
        kit::knob("djPeriod", DJ_PERIOD.0, DJ_PERIOD.1, POINT, 0.1, "LFO period", "s"),
        kit::knob("djDepth", DJ_DEPTH.0, DJ_DEPTH.1, POINT, 0.1, "LFO depth", "ms"),
        kit::knob("djFeedback", DJ_FDBK.0, DJ_FDBK.1, POINT_S, 1.0, "Feedback", "%"),
        kit::knob("djMix", DJ_MIX.0, DJ_MIX.1, POINT, 1.0, "Crossfader", "%"),
        kit::switch("djReset", DJ_RESET.0, DJ_RESET.1, SwitchKind::LitButton, LAMP, "LFO reset"),
        kit::switch("djKill", DJ_KILL.0, DJ_KILL.1, SwitchKind::LitButton, LAMP, "Kill"),
        // the retro
        kit::knob("rtStall", RT_STALL.0, RT_STALL.1, POINT, 0.1, "Stall", "ms"),
        kit::knob("rtFreq", RT_FREQ.0, RT_FREQ.1, POINT, 0.05, "Flange frequency", "Hz"),
        // the giant
        kit::knob("gfFreq1", GF_FREQ1.0, GF_FREQ1.1, POINT_S, 0.1, "LFO frequency 1", "Hz"),
        kit::knob("gfDelay1", GF_DELAY1.0, GF_DELAY1.1, POINT_S, 0.05, "Delay 1 range", "s"),
        kit::switch("gfDouble", GF_DOUBLE.0, GF_DOUBLE.1, SwitchKind::LitButton, LAMP, "Double delay"),
        kit::knob("gfFreq2", GF_FREQ2.0, GF_FREQ2.1, POINT_S, 0.1, "LFO frequency 2", "Hz"),
        kit::knob("gfDelay2", GF_DELAY2.0, GF_DELAY2.1, POINT_S, 0.05, "Delay 2 range", "s"),
        kit::knob("gfWet", GF_WET.0, GF_WET.1, POINT_S, 0.01, "Dry/wet", ""),
        kit::knob("gfFeedback", GF_FDBK.0, GF_FDBK.1, POINT_S, 1.0, "Feedback", "%"),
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
