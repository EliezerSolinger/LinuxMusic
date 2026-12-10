//! Binaural Pan's rack face: a dummy-head binaural studio panner of the seventies, for the headphone mixes of a
//! recording studio. Half width, 2U. Charcoal tolex, ivory silk screen, a top view of a dummy head in a window on the
//! left, with a red lamp on the ring around it that shows where the source sits (the readout of the pan), an amber
//! dot-matrix display with the side and the angle, and one large console knob, orange cap with a white line, that is
//! the pan. The knob's steps are the head's: 5 degrees each, 36 to either side.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "binauralpan";

const PLATE: u32 = 0x2d2f33;
const INK: u32 = 0xe8e2d0;
const DIM: u32 = 0x9a9890;
const RED: u32 = 0xff3d2e;
const KNOB: RackKnob = RackKnob::new(KnobKind::ConsoleCap, 52, 0xd9782a, 0xf4f1e8);

/// The head window (plate coordinates) and the head's centre in the window's own coordinates
const WINDOW: (f32, f32, f32, f32) = (16.0, 12.0, 112.0, 116.0);
const HEAD: (f32, f32) = (56.0, 58.0);
/// The head's radius, and the ring the source moves on (the lamp's radius)
const HEAD_R: f32 = 24.0;
const RING_R: f32 = 40.0;
/// The display window (plate coordinates)
const DIAL: (f32, f32, f32, f32) = (146.0, 40.0, 110.0, 30.0);
/// The pan knob's centre (plate coordinates) and its scale's radius
const KNOB_AT: (f32, f32) = (318.0, 72.0);
const SCALE_R: f32 = 32.0;

/// The angle (degrees, 0 straight ahead, clockwise to the right) of a pan step: 5 degrees each
fn azimuth(step: f64) -> f32 {
    (step * 5.0) as f32
}

/// The point at `r` from `(cx, cy)` at `deg` (0 at the top, clockwise)
fn at(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Tolex });
    // the maker and the model, over the display
    kit::text_bold(c, 146.0, 8.0, "OSMERA", 12.0, INK, Align::Left);
    kit::rule(c, (146.0, 23.0), (256.0, 23.0), 0.8, DIM);
    kit::text(c, 146.0, 26.0, "BINAURAL PAN OS-36", 4.2, INK, Align::Left);
    kit::text(c, 146.0, 33.0, "DUMMY HEAD PANNER", 3.4, DIM, Align::Left);
    // the head's window, with the dummy head drawn in it from above
    let (wx, wy, ww, wh) = WINDOW;
    kit::round_rect(c, wx, wy, ww, wh, 6.0, Rgba::hex(0x1b1c1f));
    let (hx, hy) = (wx + HEAD.0, wy + HEAD.1);
    for k in 0..12 {
        let deg = 30.0 * k as f32;
        let (a, b) = (at(hx, hy, RING_R - 3.0, deg), at(hx, hy, RING_R, deg));
        c.line(a, b, 0.7, Cap::Flat, &Paint::Solid(Rgba::hex(DIM)));
    }
    c.fill_circle(hx, hy, HEAD_R, &Paint::Solid(Rgba::hex(0xc9c3b2)));
    c.fill_circle(hx, hy, HEAD_R - 2.0, &Paint::Solid(Rgba::hex(0xbab4a2)));
    for side in [-1.0f32, 1.0] {
        c.fill_circle(hx + side * HEAD_R, hy + 2.0, 6.0, &Paint::Solid(Rgba::hex(0x9d977f)));
        c.fill_circle(hx + side * HEAD_R, hy + 2.0, 2.4, &Paint::Solid(Rgba::hex(0x3c3a33)));
    }
    c.fill_polygon(
        &[(hx, hy - HEAD_R - 6.0), (hx - 4.0, hy - HEAD_R + 2.0), (hx + 4.0, hy - HEAD_R + 2.0)],
        &Paint::Solid(Rgba::hex(0xc9c3b2)),
    );
    kit::text(c, wx + ww / 2.0, wy + wh - 11.0, "DUMMY HEAD", 3.4, DIM, Align::Center);
    // the display's frame and the knob's legends
    kit::text(c, 201.0, 78.0, "AZIMUTH, 5 DEG A STEP", 3.4, DIM, Align::Center);
    kit::text(c, 201.0, 100.0, "FOR HEADPHONES", 3.8, INK, Align::Center);
    kit::text(c, 201.0, 106.0, "ONLY", 3.8, INK, Align::Center);
    kit::scale(c, KNOB_AT, SCALE_R, 7, 2.4, INK);
    kit::scale_labels(c, KNOB_AT, SCALE_R + 10.0, &["L 36", "0", "R 36"], 3.6, DIM);
    kit::text(c, KNOB_AT.0, 117.0, "PAN", 5.0, INK, Align::Center);
}

/// The lamp on the ring: where the source is, from the pan (redrawn when the pan moves)
fn draw_aim(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let step = (cx.param)("pan");
    let (x, y) = at(HEAD.0, HEAD.1, RING_R, azimuth(step));
    kit::led(c, x, y, 3.6, RED, 1.0);
}

/// The amber display: the side and the angle of the source
fn draw_dial(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let step = (cx.param)("pan").round() as i32;
    let deg = step * 5;
    let text = match deg.cmp(&0) {
        std::cmp::Ordering::Equal => "C 0".to_string(),
        std::cmp::Ordering::Less => format!("L {}", -deg),
        std::cmp::Ordering::Greater => format!("R {deg}"),
    };
    kit::dot_matrix(c, 14.0, 8.0, &text, 2.6, Glass::Amber);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (wx, wy, ww, wh) = WINDOW;
    let (dx, dy, dw, dh) = DIAL;
    let controls = vec![
        kit::backdrop(380.0, 140.0, draw_face),
        kit::readout("aim", wx, wy, ww, wh, &["pan"], draw_aim),
        kit::readout("dial", dx, dy, dw, dh, &["pan"], draw_dial),
        kit::knob("pan", KNOB_AT.0, KNOB_AT.1, KNOB, 1.0, "Pan", "st"),
    ];
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Half),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
