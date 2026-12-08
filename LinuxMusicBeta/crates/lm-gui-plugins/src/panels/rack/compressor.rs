//! Compressor's rack face: a studio compressor/limiter of the seventies, 2U, a hybrid of its time: a moving-coil
//! meter for the gain reduction and lit push buttons beside skirted knobs. Blue-grey hammertone paint.
//!
//! The quick controls only (the compressor has 27 parameters: its whole panel opens from the rack): threshold,
//! ratio, attack, release, output and mix; the limiter, peak detection, automatic make-up gain and lookahead
//! switches. The meter reads the live frame's gain (the lower of the two sides) as decibels of reduction, 0 VU being
//! none, with a VU's movement; two LED columns show the input's and the output's peaks.

use std::sync::LazyLock;

use crate::analogwidgets;
use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "compressor";

const INK: u32 = 0xe6e8ea;
const BIG: RackKnob = RackKnob::new(KnobKind::Skirted, 44, 0x18191b, 0xf2f2ee);
const SMALL: RackKnob = RackKnob::new(KnobKind::Skirted, 30, 0x18191b, 0xf2f2ee);
const BIG_Y: f32 = 78.0;
const SMALL_Y: f32 = 50.0;
const VU: (f32, f32, f32, f32) = (300.0, 26.0, 150.0, 84.0);
const BARS: (f32, f32) = (478.0, 30.0);
const BUTTON_Y: f32 = 110.0;
const BUTTONS: [(f32, &str); 4] = [(545.0, "LIMIT"), (600.0, "PEAK"), (655.0, "AUTO"), (710.0, "LOOK")];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x4c5a66, finish: Finish::Hammertone });
    // the name plate: engraved aluminium, held by two screws
    kit::round_rect(c, 20.0, 10.0, 250.0, 22.0, 1.5, crate::raster::Rgba::hex(0xc9ccce));
    kit::text_bold(c, 145.0, 15.0, "MODEL 27 LIMITING AMPLIFIER", 6.0, 0x1c1e20, Align::Center);
    kit::screw(c, 26.0, 21.0, 1.8, 35.0);
    kit::screw(c, 264.0, 21.0, 1.8, 120.0);
    for (x, name, lo, hi) in [(80.0, "THRESHOLD", "-60", "0"), (210.0, "RATIO", "1", "20")] {
        kit::scale(c, (x, BIG_Y), 27.0, 11, 3.2, INK);
        kit::text(c, x - 40.0, BIG_Y + 22.0, lo, 5.0, INK, Align::Center);
        kit::text(c, x + 40.0, BIG_Y + 22.0, hi, 5.0, INK, Align::Center);
        kit::text(c, x, 124.0, name, 5.5, INK, Align::Center);
    }
    // the meter in its bezel
    kit::round_rect(c, VU.0 - 8.0, VU.1 - 8.0, VU.2 + 16.0, VU.3 + 16.0, 4.0, crate::raster::Rgba::hex(0x101112));
    kit::window(c, VU.0, VU.1, VU.2, VU.3, 2.0, 0x000000);
    kit::text(c, VU.0 + VU.2 / 2.0, 124.0, "GAIN REDUCTION", 5.0, INK, Align::Center);
    kit::window(c, BARS.0 - 4.0, BARS.1 - 4.0, 30.0, 84.0, 2.0, 0x08090a);
    kit::text(c, BARS.0 + 4.0, 124.0, "IN", 4.5, INK, Align::Center);
    kit::text(c, BARS.0 + 18.0, 124.0, "OUT", 4.5, INK, Align::Center);
    for (x, name) in [(545.0, "ATTACK"), (600.0, "RELEASE"), (655.0, "OUTPUT"), (710.0, "MIX")] {
        kit::scale(c, (x, SMALL_Y), 19.0, 9, 2.4, INK);
        kit::text(c, x, 14.0, name, 4.5, INK, Align::Center);
    }
    kit::rule(c, (522.0, 86.0), (734.0, 86.0), 0.8, 0xaab2b8);
    for (x, name) in BUTTONS {
        kit::text(c, x, 90.0, name, 4.0, INK, Align::Center);
    }
}

/// The needle: 0 VU with no reduction, to the left as the gain goes down (20 dB at the scale's start)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let deflection = |frame: &[f32]| {
        let gain = |i: usize| frame.get(i).copied().filter(|g| g.is_finite() && *g > 0.0).unwrap_or(1.0);
        let reduction = -20.0 * gain(4).min(gain(5)).log10();
        0.71 * (1.0 - (reduction / 20.0).clamp(0.0, 1.0))
    };
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, deflection(frame)))
        .chain([(0.0, deflection(cx.frame))])
        .collect();
    let at = if cx.history.is_empty() { deflection(cx.frame) } else { analogwidgets::vu_ballistics(&history) };
    kit::vu(c, 0.0, 0.0, cx.w, cx.h, at, 0xe9dfb6, "dB", 1.0);
}

/// The input's and the output's peaks (the higher of the two sides), 48 dB of LEDs each
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (k, first) in [0usize, 2].into_iter().enumerate() {
        let peak = kit::held(cx, first, 1.2).max(kit::held(cx, first + 1, 1.2));
        kit::led_bar(c, k as f32 * 14.0, 0.0, 8.0, cx.h, 16, kit::meter_level(peak, 48.0), 0.7, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0x4c5a66,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("meter", VU.0, VU.1, VU.2, VU.3, &[], draw_meter),
        kit::live("bars", BARS.0, BARS.1, 22.0, 76.0, &[], draw_bars),
        kit::knob("threshold", 80.0, BIG_Y, BIG, 0.5, "Threshold", "dBFS"),
        kit::knob("ratio", 210.0, BIG_Y, BIG, 0.1, "Ratio", ""),
        kit::knob("attack", 545.0, SMALL_Y, SMALL, 0.5, "Attack", "ms"),
        kit::knob("release", 600.0, SMALL_Y, SMALL, 5.0, "Release", "ms"),
        kit::knob("outputGain", 655.0, SMALL_Y, SMALL, 0.5, "Output gain", "dB"),
        kit::knob("mix", 710.0, SMALL_Y, SMALL, 1.0, "Mix", "%"),
        kit::switch("limiter", BUTTONS[0].0, BUTTON_Y, SwitchKind::LitButton, 0xff4030, "Limiter"),
        kit::switch("peakMode", BUTTONS[1].0, BUTTON_Y, SwitchKind::LitButton, 0xffb020, "Peak mode"),
        kit::switch("autoMakeupGain", BUTTONS[2].0, BUTTON_Y, SwitchKind::LitButton, 0x40d060, "Auto make-up gain"),
        kit::switch("lookahead", BUTTONS[3].0, BUTTON_Y, SwitchKind::LitButton, 0x40a0ff, "Lookahead"),
    ],
    labels: vec![],
    file_drop: None,
});
