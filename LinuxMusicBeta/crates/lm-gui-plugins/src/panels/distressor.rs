//! Empirical Labs Distressor EL8-X (lm-plugins-analog `distressor`): the unit as it is, a 1U panel (the artwork:
//! `assets-src/distressor/faceplate.py`, its places in `places.py`, from its maker's front view): the four huge knobs
//! with their turning dials, the RATIO, DETECTOR and AUDIO buttons that step through their modes (their LEDs showing
//! which), BYPASS, the gain reduction bargraph and the THD lights, the EL8-X's two switches with their LEDs.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, button, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "distressor";

static FRONT: Asset = asset!("distressor/front.svg");
static BACK: Asset = asset!("distressor/back.svg");
static FLIP: Asset = asset!("distressor/flip.png");
static FLIP_LIT: Asset = asset!("distressor/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The knobs: parameter, x, name, label (their row at y 41.0)
const KNOBS: [(&str, f32, &str, &str); 4] = [
    ("input", 393.6, "Input", "Input:"),
    ("attack", 472.8, "Attack", "Attack:"),
    ("release", 552.8, "Release", "Release:"),
    ("output", 629.8, "Output", "Output:"),
];
const KNOB_Y: f32 = 41.0;

/// The gain reduction bargraph: its LEDs' x (26 dB ... 1 dB) and row
const GR_X: [f32; 16] =
    [87.0, 99.0, 111.1, 123.1, 135.2, 147.2, 159.2, 171.3, 183.3, 195.4, 207.4, 219.4, 231.5, 243.5, 255.6, 267.6];
const GR_DB: [f32; 16] = [26.0, 23.0, 20.0, 17.0, 14.0, 12.0, 10.0, 9.0, 8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0];
const GR_Y: f32 = 12.6;
/// The ratio LEDs' x (1:1 ... Nuke) and row
const RATIO_X: [f32; 8] = [105.6, 123.6, 141.6, 159.6, 177.6, 195.6, 213.6, 231.6];
const RATIO_Y: f32 = 58.2;
/// The LED columns (x; their rows): the THD lights (REDLINE, 1 %), the detector's, the audio's
const THD_X: f32 = 242.9;
const THD_Y: [f32; 2] = [24.4, 34.8];
const DETECTOR_X: f32 = 307.3;
const AUDIO_X: f32 = 347.1;
const COLUMN_Y: [f32; 3] = [13.6, 24.4, 34.8];
const BYPASS: (f32, f32) = (153.5, 36.0);
const BYPASS_LED: (f32, f32) = (187.0, 36.6);
/// The mode buttons: RATIO, DETECTOR, AUDIO
const BUTTONS: [(&str, (f32, f32), u32, &str); 3] = [
    ("ratio", (257.4, 50.3), 1, "Ratio"),
    ("detectorHp", (294.9, 50.3), 2, "Detector"),
    ("audioHp", (336.7, 50.3), 3, "Audio"),
];
const BUTTON: (f32, f32) = (22.0, 11.0);
/// The EL8-X's switches: parameter, x, name (their LED's row and the lever's)
const TOGGLES: [(&str, f32, &str); 2] = [("imageLink", 433.0, "Stereo image link"), ("british", 512.5, "British mode")];
const TOGGLE_LED_Y: f32 = 26.9;
const TOGGLE_Y: f32 = 48.5;

const RED: (u8, u8, u8) = (255, 52, 36);
const ORANGE: (u8, u8, u8) = (255, 120, 30);
const YELLOW: (u8, u8, u8) = (255, 214, 50);
const GREEN: (u8, u8, u8) = (110, 240, 60);
const BLUE: (u8, u8, u8) = (90, 200, 255);

fn value(frame: &[f32], i: usize) -> f32 {
    frame.get(i).copied().unwrap_or(0.0)
}

/// A round LED at (x, y)
fn led(c: &mut Canvas, x: f32, y: f32, rgb: (u8, u8, u8), lit: bool) {
    let (r, g, b) = rgb;
    c.fill_circle(x, y, 1.75, &Paint::Solid(Rgba::rgb(6, 6, 6)));
    if lit {
        c.fill_circle(x, y, 2.6, &Paint::Solid(Rgba::alpha(r, g, b, 50)));
    }
    let color = if lit { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 6 + 16, g / 6 + 16, b / 6 + 16) };
    c.fill_circle(x, y, 1.3, &Paint::Solid(color));
    c.fill_circle(x - 0.4, y - 0.45, 0.45, &Paint::Solid(Rgba::alpha(255, 255, 255, if lit { 150 } else { 40 })));
}

/// The LEDs (the tag: which group; the surface's origin at its first LED's left, its height their row's)
fn draw_leds(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let f = cx.frame;
    let on = |key: &str| (cx.param)(key) >= 0.5;
    match cx.tag {
        0 => {
            let gr = value(f, 0);
            for (k, (x, db)) in GR_X.iter().zip(GR_DB).enumerate() {
                let color = match k {
                    0 | 1 => RED,
                    2..=4 => ORANGE,
                    5..=9 => YELLOW,
                    _ => GREEN,
                };
                led(c, x - GR_X[0] + 3.0, cx.h / 2.0, color, gr >= db);
            }
        }
        1 => led(c, cx.w / 2.0, cx.h / 2.0, RED, on("bypass")),
        2 => {
            let ratio = (cx.param)("ratio").round() as usize;
            for (k, x) in RATIO_X.iter().enumerate() {
                let color = match k {
                    0 | 6 => RED,
                    5 => ORANGE,
                    7 => BLUE,
                    _ => YELLOW,
                };
                // (1:1's LED is also British Mode's "Brit")
                let lit = k == ratio || (k == 0 && on("british"));
                led(c, x - RATIO_X[0] + 3.0, cx.h / 2.0, color, lit);
            }
        }
        3 => {
            let thd = value(f, 1);
            led(c, cx.w / 2.0, 3.0, RED, thd >= 3.0);
            led(c, cx.w / 2.0, THD_Y[1] - THD_Y[0] + 3.0, YELLOW, thd >= 1.0);
        }
        4 => {
            for (k, (key, color)) in
                [("detectorHp", GREEN), ("bandEmphasis", YELLOW), ("link", RED)].into_iter().enumerate()
            {
                led(c, cx.w / 2.0, COLUMN_Y[k] - COLUMN_Y[0] + 3.0, color, on(key));
            }
        }
        _ => {
            let dist = (cx.param)("distortion").round() as i32;
            led(c, cx.w / 2.0, 3.0, GREEN, on("audioHp"));
            led(c, cx.w / 2.0, COLUMN_Y[1] - COLUMN_Y[0] + 3.0, YELLOW, dist == 1);
            led(c, cx.w / 2.0, COLUMN_Y[2] - COLUMN_Y[0] + 3.0, RED, dist == 2);
        }
    }
}

/// A black rectangular pushbutton
fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(4, 4, 4));
    c.fill_polygon(
        &[(1.0, 1.0), (cx.w - 1.0, 1.0), (cx.w - 1.0, cx.h - 1.0), (1.0, cx.h - 1.0)],
        &Paint::Radial {
            cx: cx.w * 0.3,
            cy: cx.h * 0.2,
            radius: cx.w,
            stops: vec![(0.0, Rgba::rgb(70, 70, 72)), (1.0, Rgba::rgb(26, 26, 28))],
        },
    );
    c.line((1.5, 1.4), (cx.w - 1.5, 1.4), 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 45)));
}

/// An EL8-X switch: its LED above, its bat lever (up: on)
fn draw_toggle(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let up = (cx.param)(cx.primary) >= 0.5;
    let x = cx.w / 2.0;
    led(c, x, 2.5, RED, up);
    let y = TOGGLE_Y - TOGGLE_LED_Y + 2.5;
    c.fill_circle(x, y, 3.0, &Paint::Solid(Rgba::rgb(20, 20, 20)));
    c.fill_circle(
        x,
        y,
        2.4,
        &Paint::Radial {
            cx: x - 1.0,
            cy: y - 1.0,
            radius: 4.0,
            stops: vec![(0.0, Rgba::rgb(230, 230, 232)), (1.0, Rgba::rgb(90, 92, 95))],
        },
    );
    let tip = (x, if up { y - 6.0 } else { y + 6.0 });
    c.line((x + 0.6, y + 0.8), (tip.0 + 0.8, tip.1 + 1.0), 1.6, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 80)));
    c.line((x, y), tip, 1.4, Cap::Round, &Paint::Solid(Rgba::rgb(200, 202, 205)));
    c.fill_circle(tip.0, tip.1, 1.0, &Paint::Solid(Rgba::rgb(225, 226, 228)));
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press: BYPASS and the switches toggle; RATIO, DETECTOR and AUDIO step through their modes
fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let base = |key: &str| (cx.base)(key);
    let on = |key: &str| if base(key) >= 0.5 { 1.0 } else { 0.0 };
    match cx.tag {
        1 => vec![("ratio", (base("ratio").round() + 1.0) % 8.0)],
        2 => {
            // Off, HP, band, HP and band, Link, Link and HP, Link and band, all three
            let state = (on("detectorHp") + 2.0 * on("bandEmphasis") + 4.0 * on("link") + 1.0) as u32 % 8;
            vec![
                ("detectorHp", f64::from(state & 1)),
                ("bandEmphasis", f64::from((state >> 1) & 1)),
                ("link", f64::from((state >> 2) & 1)),
            ]
        }
        3 => {
            // Norm, HP, Dist 2, Dist 2 and HP, Dist 3, Dist 3 and HP
            let state = (2.0 * base("distortion").round() + on("audioHp") + 1.0) as u32 % 6;
            vec![("audioHp", f64::from(state & 1)), ("distortion", f64::from(state / 2))]
        }
        _ => vec![(cx.primary, 1.0 - on(cx.primary))],
    }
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

/// An LED group's surface: key, x, y, w, h, the parameters it reads, its tag
type Leds = (&'static str, f32, f32, f32, f32, &'static [&'static str], u32);

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::Distressor.size();
    for (key, x, name, label) in KNOBS {
        controls.push(
            knob(key, x - w / 2.0, KNOB_Y - h / 2.0, KnobStyle::Analog(AnalogKnob::Distressor), 0.05, name, label, "")
                .in_view_n(0),
        );
    }
    const MODES: &[&str] = &["ratio", "detectorHp", "bandEmphasis", "link", "audioHp", "distortion"];
    for (key, (x, y), tag, name) in BUTTONS {
        controls.push(
            surface(
                spec(BUTTON.0, BUTTON.1, key, MODES, draw_button, false, tag, true),
                key,
                x - BUTTON.0 / 2.0,
                y - BUTTON.1 / 2.0,
                name,
            )
            .in_view_n(0),
        );
    }
    controls.push(
        surface(
            spec(BUTTON.0, BUTTON.1, "bypass", &["bypass"], draw_button, false, 0, true),
            "bypassButton",
            BYPASS.0 - BUTTON.0 / 2.0,
            BYPASS.1 - BUTTON.1 / 2.0,
            "Bypass",
        )
        .in_view_n(0),
    );
    for (key, x, name) in TOGGLES {
        let reads: &'static [&'static str] = if key == "british" { &["british"] } else { &["imageLink"] };
        controls.push(
            surface(
                spec(8.0, TOGGLE_Y - TOGGLE_LED_Y + 10.0, key, reads, draw_toggle, false, 0, true),
                key,
                x - 4.0,
                TOGGLE_LED_Y - 2.5,
                name,
            )
            .in_view_n(0),
        );
    }
    // The LEDs: the bargraph, BYPASS's, the ratio row, the THD lights, the detector's and the audio's columns
    let leds: [Leds; 6] = [
        ("grLeds", GR_X[0] - 3.0, GR_Y - 3.0, GR_X[15] - GR_X[0] + 6.0, 6.0, &[], 0),
        ("bypassLed", BYPASS_LED.0 - 3.0, BYPASS_LED.1 - 3.0, 6.0, 6.0, &["bypass"], 1),
        ("ratioLeds", RATIO_X[0] - 3.0, RATIO_Y - 3.0, RATIO_X[7] - RATIO_X[0] + 6.0, 6.0, &["ratio", "british"], 2),
        ("thdLeds", THD_X - 3.0, THD_Y[0] - 3.0, 6.0, THD_Y[1] - THD_Y[0] + 6.0, &[], 3),
        (
            "detectorLeds",
            DETECTOR_X - 3.0,
            COLUMN_Y[0] - 3.0,
            6.0,
            COLUMN_Y[2] - COLUMN_Y[0] + 6.0,
            &["detectorHp", "bandEmphasis", "link"],
            4,
        ),
        (
            "audioLeds",
            AUDIO_X - 3.0,
            COLUMN_Y[0] - 3.0,
            6.0,
            COLUMN_Y[2] - COLUMN_Y[0] + 6.0,
            &["audioHp", "distortion"],
            5,
        ),
    ];
    for (key, x, y, w, h, reads, tag) in leds {
        let live = matches!(tag, 0 | 3);
        controls
            .push(surface(spec(w, h, "bypass", reads, draw_leds, live, tag, false), key, x, y, "Meters").in_view_n(0));
    }
    controls.push(button(Bind::View(1), "rear", 712.0, 58.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 712.0, 58.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x161616,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
