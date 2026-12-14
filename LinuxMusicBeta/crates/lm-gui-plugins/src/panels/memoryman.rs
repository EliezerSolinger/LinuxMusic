//! Electro-Harmonix Deluxe Memory Man (lm-plugins-analog `memoryman`): the pedal's face (the artwork:
//! `assets-src/memoryman/faceplate.py`, from a photograph), the size of a half-width 4U panel: LEVEL, BLEND, FEEDBACK,
//! DELAY, CHORUS-VIBRATO, the CHORUS-VIBRATO slide switch at the top, the footswitch, OVERLOAD and the power LED.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, button, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "memoryman";

static FRONT: Asset = asset!("memoryman/front.svg");
static BACK: Asset = asset!("memoryman/back.svg");
static FLIP: Asset = asset!("memoryman/flip.png");
static FLIP_LIT: Asset = asset!("memoryman/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places (faceplate.py's)
const KNOBS: [(&str, (f32, f32), &str, &str); 5] = [
    ("level", (240.0, 66.0), "Level", "Level:"),
    ("blend", (330.0, 64.0), "Blend", "Blend:"),
    ("feedback", (327.0, 142.0), "Feedback", "Feedback:"),
    ("delay", (327.0, 216.0), "Delay", "Delay:"),
    ("depth", (236.0, 216.0), "Chorus-Vibrato depth", "Depth:"),
];
const OVERLOAD: (f32, f32) = (238.0, 119.0);
const POWER: (f32, f32) = (63.0, 32.0);
const SWITCH: (f32, f32) = (330.0, 26.0);
const FOOT: (f32, f32) = (62.0, 214.0);

fn led(c: &mut Canvas, x: f32, y: f32, lit: bool) {
    c.fill_circle(x, y, 5.0, &Paint::Solid(Rgba::rgb(20, 14, 12)));
    let color = if lit { Rgba::rgb(255, 40, 30) } else { Rgba::rgb(90, 14, 10) };
    c.fill_circle(x, y, 3.6, &Paint::Solid(color));
    if lit {
        c.fill_circle(x - 1.0, y - 1.0, 1.2, &Paint::Solid(Rgba::alpha(255, 220, 210, 200)));
    }
}

/// OVERLOAD from the live frame; the power LED lit while the footswitch has the effect in (the tag: 0 and 1)
fn draw_led(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let lit = if cx.tag == 0 { cx.frame.first().copied().unwrap_or(0.0) >= 0.5 } else { (cx.param)("engaged") >= 0.5 };
    led(c, cx.w / 2.0, cx.h / 2.0, lit);
}

/// The slide switch: its knob left (chorus) or right (vibrato); the footswitch: a chrome button
fn draw_switch(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    if cx.tag == 0 {
        let right = (cx.param)("vibrato") >= 0.5;
        c.fill_rect(0.0, 3.0, cx.w, cx.h - 6.0, Rgba::rgb(30, 30, 32));
        let x = if right { cx.w - 9.0 } else { 1.0 };
        c.fill_rect(x, 0.0, 8.0, cx.h, Rgba::rgb(18, 18, 20));
        c.fill_rect(x + 1.0, 1.0, 6.0, 2.0, Rgba::alpha(255, 255, 255, 50));
    } else {
        let (x, y) = (cx.w / 2.0, cx.h / 2.0);
        c.fill_circle(x, y, 15.0, &Paint::Solid(Rgba::rgb(140, 142, 144)));
        c.fill_circle(
            x,
            y,
            12.0,
            &Paint::Radial {
                cx: x - 4.0,
                cy: y - 5.0,
                radius: 18.0,
                stops: vec![
                    (0.0, Rgba::rgb(245, 246, 247)),
                    (0.6, Rgba::rgb(170, 172, 175)),
                    (1.0, Rgba::rgb(110, 112, 115)),
                ],
            },
        );
    }
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![(cx.primary, if (cx.base)(cx.primary) >= 0.5 { 0.0 } else { 1.0 })]
}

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

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::EhxDark.size();
    for (key, (x, y), name, label) in KNOBS {
        controls.push(
            knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(AnalogKnob::EhxDark), 0.01, name, label, "")
                .in_view_n(0),
        );
    }
    controls.push(
        surface(
            spec(12.0, 12.0, "engaged", &[], draw_led, true, 0, false),
            "overload",
            OVERLOAD.0 - 6.0,
            OVERLOAD.1 - 6.0,
            "Overload",
        )
        .in_view_n(0),
    );
    controls.push(
        surface(
            spec(12.0, 12.0, "engaged", &["engaged"], draw_led, false, 1, false),
            "power",
            POWER.0 - 6.0,
            POWER.1 - 6.0,
            "Power",
        )
        .in_view_n(0),
    );
    controls.push(
        surface(
            spec(26.0, 10.0, "vibrato", &["vibrato"], draw_switch, false, 0, true),
            "vibrato",
            SWITCH.0 - 13.0,
            SWITCH.1 - 5.0,
            "Chorus-Vibrato switch",
        )
        .in_view_n(0),
    );
    controls.push(
        surface(
            spec(32.0, 32.0, "engaged", &["engaged"], draw_switch, false, 1, true),
            "engaged",
            FOOT.0 - 16.0,
            FOOT.1 - 16.0,
            "Footswitch",
        )
        .in_view_n(0),
    );
    controls.push(button(Bind::View(1), "rear", 350.0, 262.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 350.0, 262.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Half),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0xc6bfab,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
