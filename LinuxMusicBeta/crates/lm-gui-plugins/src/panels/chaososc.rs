//! Chaos oscillator (`lm_plugins_instruments::chaos_osc`): a faceplate of a laboratory analogue computer of the 1970s,
//! invented maker and model (VEYRA LABORATORIUM, VL-74 ATTRAKTOR): a dark olive-grey panel, cream legends, a brass dial and black knobs,
//! two mode plates (LORENZ and RÖSSLER), a drone lamp, and a green phosphor screen that draws the orbit's phase portrait
//! from the live frame (the last points of the sounding notes' attractors, oldest first, two floats each).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, KnobKind, RackKnob};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, StaticText, SurfaceCx, SurfaceSpec, Text, led, surface, toggle};
use crate::widgets::LedColor;

pub const ID: &str = "chaososc";

/// The points of the trail (`lm_plugins_instruments::chaos_osc::VIEW_POINTS`)
const VIEW_POINTS: usize = 256;

const PANEL_FILL: u32 = 0x2a2820;
const LEGEND: u32 = 0xe8dcc0;
const SCREEN_W: f32 = 176.0;
const SCREEN_H: f32 = 150.0;

/// The speed: a broadcast dial of the fifties, brass
fn speed_knob() -> RackKnob {
    RackKnob::new(KnobKind::Dial, 34, 0xb08d3c, 0xf2ead2)
}

/// The levels and the gains: skirted knobs of the console classic, black with a cream mark
fn small_knob() -> RackKnob {
    RackKnob::new(KnobKind::Skirted, 26, 0x2b2722, 0xf2ead2)
}

/// The screen's trail: the orbit's points, the newest brightest; a point never written (NaN) is not drawn
fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::hex(0x06100a));
    let grid = Paint::Solid(Rgba::hex(0x123019));
    c.line((0.0, cx.h / 2.0), (cx.w, cx.h / 2.0), 1.0, Cap::Flat, &grid);
    c.line((cx.w / 2.0, 0.0), (cx.w / 2.0, cx.h), 1.0, Cap::Flat, &grid);
    let to_screen = |p: (f32, f32)| {
        let (u, v) = (p.0.clamp(-1.2, 1.2), p.1.clamp(-1.2, 1.2));
        (cx.w / 2.0 + u * (cx.w / 2.0 - 4.0) / 1.2, cx.h / 2.0 - v * (cx.h / 2.0 - 4.0) / 1.2)
    };
    let point = |k: usize| (cx.live(2 * k, f32::NAN), cx.live(2 * k + 1, f32::NAN));
    for k in 1..VIEW_POINTS {
        let (a, b) = (point(k - 1), point(k));
        if [a.0, a.1, b.0, b.1].iter().any(|v| v.is_nan()) {
            continue;
        }
        // the trail brightens towards its newest point
        let t = k as f32 / VIEW_POINTS as f32;
        let green = (90.0 + 165.0 * t) as u8;
        let paint = Paint::Solid(Rgba::rgb(60, green, 90));
        c.line(to_screen(a), to_screen(b), 1.0, Cap::Flat, &paint);
    }
}

/// A mode plate: lit when selected
fn draw_plate(c: &mut Canvas, on: bool) {
    let fill = if on { Rgba::hex(0x6b5a2e) } else { Rgba::hex(0x1e1b16) };
    c.fill_rect(0.0, 0.0, c.width as f32, c.height as f32, fill);
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut labels = Vec::new();
    let mut text = |x: f32, y: f32, px: f32, s: &'static str| {
        labels.push(StaticText { x, y, px, text: Text::new(s), color: LEGEND, view: None });
    };
    text(12.0, 8.0, 9.0, "VEYRA LABORATORIUM");
    text(170.0, 8.0, 9.0, "VL-74 ATTRAKTOR");
    text(26.0, 186.0, 8.0, "X");
    text(72.0, 186.0, 8.0, "Y");
    text(118.0, 186.0, 8.0, "Z");
    text(204.0, 16.0, 8.0, "SPEED");
    text(208.0, 84.0, 8.0, "LEVEL");
    text(206.0, 162.0, 8.0, "DRONE");
    text(160.0, 184.0, 8.0, "MODE");

    let mut c = vec![
        surface(
            SurfaceSpec {
                w: SCREEN_W,
                h: SCREEN_H,
                primary: "speed",
                reads: &[],
                field_reads: &[],
                draw: draw_screen,
                texts: None,
                handles: None,
                drag: None,
                grab: 0.0,
                set_on_press: false,
                live: true,
                wheel: false,
                wheel_edit: None,
                wheel_at: None,
                peaks: None,
                tag: 0,
                markers: None,
                field_drag: None,
            },
            "screen",
            12.0,
            24.0,
            "Phase portrait",
        ),
        kit::knob("speed", 224.0, 50.0, speed_knob(), 0.01, "Speed", ""),
        kit::knob("volume", 224.0, 112.0, small_knob(), 0.01, "Level", ""),
        led(Bind::Switch { param: "drone" }, "drone", 224.0, 150.0, LedColor::Green, "", "Drone"),
        kit::knob("x", 32.0, 218.0, small_knob(), 0.01, "X", ""),
        kit::knob("y", 78.0, 218.0, small_knob(), 0.01, "Y", ""),
        kit::knob("z", 124.0, 218.0, small_knob(), 0.01, "Z", ""),
    ];
    c.push(toggle(
        Bind::Choice { field: "mode", key: "lorenz" },
        "mode-lorenz",
        158.0,
        196.0,
        76.0,
        16.0,
        draw_plate,
        "Lorenz",
    ));
    c.push(toggle(
        Bind::Choice { field: "mode", key: "rossler" },
        "mode-rossler",
        158.0,
        216.0,
        76.0,
        16.0,
        draw_plate,
        "Rössler",
    ));
    labels.push(StaticText { x: 162.0, y: 200.0, px: 8.0, text: Text::new("LORENZ"), color: LEGEND, view: None });
    labels.push(StaticText { x: 162.0, y: 220.0, px: 8.0, text: Text::new("RÖSSLER"), color: LEGEND, view: None });

    PanelSpec {
        plugin: ID,
        size: (250.0, 250.0),
        background: None,
        view_backgrounds: &[],
        fill: PANEL_FILL,
        controls: c,
        labels,
        file_drop: None,
    }
});
