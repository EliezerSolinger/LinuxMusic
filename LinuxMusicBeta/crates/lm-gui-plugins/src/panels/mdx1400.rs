//! Behringer AUTOCOM PRO MDX1400 (lm-plugins-analog `mdx1400`): the unit as it is, a 1U panel (the artwork:
//! `assets-src/mdx1400/faceplate.py`, its places in `places.py`, from its maker's front view): both channels' knobs
//! and lit switches, COUPLE between them, the LEDs (the expander's - and +, the gain reduction, the input/output
//! level as I/O METER chooses); SC EXT and SC MON drawn but still (the plugin has no side chain).

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, button, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "mdx1400";

static FRONT: Asset = asset!("mdx1400/front.svg");
static BACK: Asset = asset!("mdx1400/back.svg");
static FLIP: Asset = asset!("mdx1400/flip.png");
static FLIP_LIT: Asset = asset!("mdx1400/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The knobs: parameter, x, step, name, label (their row at y 50.8)
const KNOBS: [(&str, f32, f64, &str, &str); 14] = [
    ("expThreshold1", 56.8, 0.5, "Expander threshold 1", "Threshold:"),
    ("threshold1", 124.0, 0.5, "Compressor threshold 1", "Threshold:"),
    ("ratio1", 165.0, 0.01, "Ratio 1", "Ratio:"),
    ("attack1", 206.2, 0.01, "Attack 1", "Attack:"),
    ("release1", 248.0, 0.01, "Release 1", "Release:"),
    ("output1", 291.6, 0.5, "Output 1", "Output:"),
    ("process1", 336.8, 0.05, "Enhancer process 1", "Process:"),
    ("expThreshold2", 386.6, 0.5, "Expander threshold 2", "Threshold:"),
    ("threshold2", 450.3, 0.5, "Compressor threshold 2", "Threshold:"),
    ("ratio2", 492.1, 0.01, "Ratio 2", "Ratio:"),
    ("attack2", 533.4, 0.01, "Attack 2", "Attack:"),
    ("release2", 576.2, 0.01, "Release 2", "Release:"),
    ("output2", 619.1, 0.5, "Output 2", "Output:"),
    ("process2", 666.6, 0.05, "Enhancer process 2", "Process:"),
];
const KNOB_Y: f32 = 50.8;
/// The lit switches: parameter, centre, light (1 green, 2 yellow, 3 grey), name
const BUTTONS: [(&str, (f32, f32), u32, &str); 13] = [
    ("expSlow1", (79.5, 58.6), 2, "Expander slow release 1"),
    ("interactive1", (144.8, 32.7), 1, "Interactive knee 1"),
    ("scFilter1", (144.8, 58.6), 2, "Side chain filter 1"),
    ("auto1", (228.3, 58.6), 2, "Auto attack and release 1"),
    ("ioMeter1", (312.5, 32.7), 1, "Meter shows output 1"),
    ("engaged1", (312.5, 58.6), 1, "In/out 1"),
    ("expSlow2", (408.2, 58.6), 2, "Expander slow release 2"),
    ("interactive2", (471.7, 32.7), 1, "Interactive knee 2"),
    ("scFilter2", (471.7, 58.6), 2, "Side chain filter 2"),
    ("auto2", (554.2, 58.6), 2, "Auto attack and release 2"),
    ("ioMeter2", (637.7, 32.7), 1, "Meter shows output 2"),
    ("engaged2", (637.7, 58.6), 1, "In/out 2"),
    ("couple", (361.6, 58.6), 3, "Couple"),
];
/// SC EXT and SC MON of both channels (still)
const STILL: [(f32, f32); 4] = [(102.7, 32.7), (102.7, 58.6), (429.9, 32.7), (429.9, 58.6)];
/// The LEDs' row, and the surface over it (logical x from, to)
const LED_Y: f32 = 15.3;
const LEDS: (f32, f32) = (52.3, 661.4);
/// Each channel's LEDs (logical x): the threshold's - and +, the gain reduction (30 ... 1 dB), the level (-30 ... +18)
const THRESHOLD: [[f32; 2]; 2] = [[56.3, 62.6], [384.3, 391.2]];
const REDUCTION: [[f32; 12]; 2] = [
    [127.0, 134.0, 141.1, 148.1, 155.2, 162.2, 169.3, 176.3, 183.4, 190.4, 197.4, 204.5],
    [454.5, 461.6, 468.6, 475.6, 482.7, 489.7, 496.8, 503.8, 510.9, 517.9, 525.0, 532.0],
];
const LEVEL: [[f32; 12]; 2] = [
    [252.9, 259.9, 266.8, 273.8, 280.7, 287.7, 294.6, 301.6, 308.5, 315.5, 322.4, 329.4],
    [580.4, 587.4, 594.4, 601.4, 608.4, 615.4, 622.4, 629.4, 636.4, 643.4, 650.4, 657.4],
];
const REDUCTION_DB: [f32; 12] = [30.0, 27.0, 24.0, 21.0, 18.0, 15.0, 12.0, 9.0, 6.0, 4.0, 2.0, 1.0];
const LEVEL_DB: [f32; 12] = [-30.0, -24.0, -18.0, -12.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0, 18.0];

const GREEN: (u8, u8, u8) = (120, 235, 60);
const YELLOW: (u8, u8, u8) = (250, 215, 50);
const RED: (u8, u8, u8) = (250, 50, 40);

fn value(frame: &[f32], i: usize) -> f32 {
    frame.get(i).copied().unwrap_or(0.0)
}

fn led(c: &mut Canvas, x: f32, y: f32, rgb: (u8, u8, u8), lit: bool) {
    let (r, g, b) = rgb;
    c.fill_rect(x - 2.4, y - 1.3, 4.8, 2.6, Rgba::rgb(8, 8, 8));
    let color = if lit { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 7 + 14, g / 7 + 14, b / 7 + 14) };
    c.fill_rect(x - 1.9, y - 0.9, 3.8, 1.8, color);
}

/// Every LED of the panel (one surface over their row)
fn draw_leds(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let f = cx.frame;
    let y = cx.h / 2.0;
    for ch in 0..2 {
        let at = |x: f32| x - LEDS.0;
        let base = 5 * ch;
        led(c, at(THRESHOLD[ch][0]), y, GREEN, value(f, base) >= 0.5);
        led(c, at(THRESHOLD[ch][1]), y, GREEN, value(f, base + 1) >= 0.5);
        for (x, db) in REDUCTION[ch].iter().zip(REDUCTION_DB) {
            led(c, at(*x), y, RED, value(f, base + 2) >= db);
        }
        // (I/O METER: the output's level when lit; no frame yet: silent)
        let output = (cx.param)(if ch == 0 { "ioMeter1" } else { "ioMeter2" }) >= 0.5;
        let level = if f.is_empty() { -100.0 } else { value(f, base + if output { 4 } else { 3 }) };
        for (x, db) in LEVEL[ch].iter().zip(LEVEL_DB) {
            led(c, at(*x), y, if db > 0.0 { YELLOW } else { GREEN }, level >= db);
        }
    }
}

/// A lit switch (the tag: its light's colour)
fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)(cx.primary) >= 0.5;
    let (r, g, b) = match cx.tag {
        1 => GREEN,
        2 => YELLOW,
        _ => (200, 202, 204),
    };
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(12, 12, 12));
    let face = if on { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 4 + 30, g / 4 + 30, b / 4 + 30) };
    c.fill_rect(0.8, 0.8, cx.w - 1.6, cx.h - 1.6, face);
    c.fill_rect(0.8, 0.8, cx.w - 1.6, 0.7, Rgba::alpha(255, 255, 255, if on { 120 } else { 40 }));
}

fn draw_still(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(12, 12, 12));
    c.fill_rect(0.8, 0.8, cx.w - 1.6, cx.h - 1.6, Rgba::rgb(110, 30, 24));
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![(cx.primary, if (cx.base)(cx.primary) >= 0.5 { 0.0 } else { 1.0 })]
}

#[allow(clippy::too_many_arguments)]
fn spec(
    w: f32,
    h: f32,
    primary: &'static str,
    reads: &'static [&'static str],
    draw: fn(&mut Canvas, &SurfaceCx<'_>),
    live: bool,
    tag: u32,
    pressable: bool,
) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary,
        reads,
        field_reads: &[],
        draw,
        texts: None,
        handles: if pressable { Some(handles) } else { None },
        drag: if pressable { Some(press) } else { None },
        grab: if pressable { f32::INFINITY } else { 0.0 },
        set_on_press: pressable,
        live,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        field_drag: None,
        tag,
    }
}

const BUTTON: (f32, f32) = (11.0, 6.0);

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::DbxXl.size();
    for (key, x, step, name, label) in KNOBS {
        controls.push(
            knob(key, x - w / 2.0, KNOB_Y - h / 2.0, KnobStyle::Analog(AnalogKnob::DbxXl), step, name, label, "")
                .in_view_n(0),
        );
    }
    for (key, (x, y), tag, name) in BUTTONS {
        let reads: &'static [&'static str] = match key {
            "expSlow1" => &["expSlow1"],
            "interactive1" => &["interactive1"],
            "scFilter1" => &["scFilter1"],
            "auto1" => &["auto1"],
            "ioMeter1" => &["ioMeter1"],
            "engaged1" => &["engaged1"],
            "expSlow2" => &["expSlow2"],
            "interactive2" => &["interactive2"],
            "scFilter2" => &["scFilter2"],
            "auto2" => &["auto2"],
            "ioMeter2" => &["ioMeter2"],
            "engaged2" => &["engaged2"],
            "couple" => &["couple"],
            _ => &[],
        };
        controls.push(
            surface(
                spec(BUTTON.0, BUTTON.1, key, reads, draw_button, false, tag, true),
                key,
                x - BUTTON.0 / 2.0,
                y - BUTTON.1 / 2.0,
                name,
            )
            .in_view_n(0),
        );
    }
    for (i, (x, y)) in STILL.into_iter().enumerate() {
        let key = ["scExt1", "scMon1", "scExt2", "scMon2"][i];
        controls.push(
            surface(
                spec(BUTTON.0, BUTTON.1, "couple", &[], draw_still, false, 0, false),
                key,
                x - BUTTON.0 / 2.0,
                y - BUTTON.1 / 2.0,
                "Side chain",
            )
            .in_view_n(0),
        );
    }
    controls.push(
        surface(
            spec(LEDS.1 - LEDS.0, 4.0, "ioMeter1", &["ioMeter1", "ioMeter2"], draw_leds, true, 0, false),
            "leds",
            LEDS.0,
            LED_Y - 2.0,
            "Meters",
        )
        .in_view_n(0),
    );
    controls.push(button(Bind::View(1), "rear", 713.0, 58.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 713.0, 58.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0xc8cacc,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
