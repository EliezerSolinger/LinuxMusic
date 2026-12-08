//! Oscilloscope's rack face: a bench oscilloscope of the late seventies, 3U. Grey wrinkle paint, a green phosphor
//! screen in a deep bezel with its graticule, bakelite dial knobs and lit push buttons.
//!
//! All five parameters are on the face: the window's length and where it ends (HORIZONTAL), the scale (VERTICAL),
//! and the stereo and pause buttons. The screen draws the plugin's live frame as the full panel does: columns of
//! minimum and maximum, one trace for the average, or two (left bright, right pale) in stereo, and the clipping
//! lines at the scale's full level. With an empty frame only the graticule shows. A small fluorescent window reads
//! the time per division and the gain from the parameters.

use std::sync::LazyLock;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "oscilloscope";

const PAINT: u32 = 0x7b7e7c;
const INK: u32 = 0x16181a;
const DIM: u32 = 0x2f3331;
const GREEN: u32 = 0x58ff9a;
/// The frame's columns (as `lm_plugins_effects::oscilloscope::COLS`)
const COLS: usize = 512;
/// The screen: 10 divisions by 5
const SCREEN: (f32, f32, f32, f32) = (28.0, 24.0, 340.0, 170.0);
const KNOB_Y: f32 = 92.0;
const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 44, 0x1a1a1b, 0xe8e4d6);
const DIAL_S: RackKnob = RackKnob::new(KnobKind::Dial, 34, 0x1a1a1b, 0xe8e4d6);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PAINT, finish: Finish::Wrinkle });
    // the bezel: a black moulded frame around the tube, with a cut-out ring of its own shadow
    let (sx, sy, sw, sh) = SCREEN;
    kit::round_rect(c, sx - 12.0, sy - 12.0, sw + 24.0, sh + 24.0, 9.0, Rgba::hex(0x0d0e0f));
    kit::round_rect(c, sx - 8.0, sy - 8.0, sw + 16.0, sh + 16.0, 6.0, Rgba::hex(0x1d1f21));
    kit::window(c, sx, sy, sw, sh, 3.0, 0x020503);
    for (x, y, a) in [(sx - 6.0, sy - 6.0, 30.0), (sx + sw + 6.0, sy - 6.0, 100.0), (sx - 6.0, sy + sh + 6.0, 75.0), (sx + sw + 6.0, sy + sh + 6.0, 150.0)] {
        kit::screw(c, x, y, 1.6, a);
    }
    // the maker
    let rx = 392.0;
    kit::text_bold(c, rx, 12.0, "CALDWYN", 12.0, INK, Align::Left);
    kit::text(c, rx + 82.0, 14.0, "INSTRUMENTS", 4.6, INK, Align::Left);
    kit::text_bold(c, 744.0, 12.0, "5200", 12.0, INK, Align::Right);
    kit::text(c, 744.0, 28.0, "BENCH OSCILLOSCOPE", 4.2, DIM, Align::Right);
    kit::rule(c, (rx, 36.0), (744.0, 36.0), 0.9, INK);
    // the groups, each under a line with its name
    for (from, to, name) in [(392.0, 560.0, "HORIZONTAL"), (606.0, 690.0, "VERTICAL"), (396.0, 560.0, "READ-OUT"), (606.0, 744.0, "DISPLAY")] {
        let y = if name == "VERTICAL" || name == "HORIZONTAL" { 46.0 } else { 147.0 };
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.4) / 2.0 + 5.0;
        kit::rule(c, (from, y + 2.5), (mid - half, y + 2.5), 0.8, INK);
        kit::rule(c, (mid + half, y + 2.5), (to, y + 2.5), 0.8, INK);
        kit::text(c, mid, y, name, 4.4, INK, Align::Center);
    }
    // the dials: a scale, the range's ends and the name
    for (x, d, ticks, lo, hi, name) in [
        (436.0, 44.0, 11, "1", "5000", "TIME WINDOW"),
        (528.0, 34.0, 11, "0", "1", "POSITION"),
        (648.0, 44.0, 11, "0", "1000", "AMPLITUDE"),
    ] {
        let r = d / 2.0 + 5.0;
        kit::scale(c, (x, KNOB_Y), r, ticks, 2.8, INK);
        kit::text(c, x - r * 0.72 - 2.0, KNOB_Y + r * 0.72 + 5.0, lo, 3.8, INK, Align::Center);
        kit::text(c, x + r * 0.72 + 2.0, KNOB_Y + r * 0.72 + 5.0, hi, 3.8, INK, Align::Center);
        kit::text(c, x, KNOB_Y + r + 9.0, name, 4.6, INK, Align::Center);
    }
    // the read-out's window
    kit::window(c, 396.0, 160.0, 164.0, 26.0, 2.5, 0x020503);
    // the buttons' legends
    for (x, name) in [(636.0, "STEREO"), (684.0, "PAUSE")] {
        kit::text(c, x, 178.0, name, 4.2, INK, Align::Center);
    }
    kit::vent(c, 396.0, 194.0, 164.0, 5.0, 14);
    // a serial plate
    kit::round_rect(c, 698.0, 190.0, 46.0, 14.0, 1.5, Rgba::hex(0xb9b7ae));
    kit::text(c, 721.0, 194.0, "SN 05512", 4.0, 0x1a1a1a, Align::Center);
    kit::screw(c, 703.0, 197.0, 1.2, 60.0);
    kit::screw(c, 739.0, 197.0, 1.2, 140.0);
}

/// Time per division and the gain, from the parameters
fn draw_readout(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Vfd);
    let per_div = (cx.param)("length") / 10.0;
    let time = if per_div >= 100.0 { format!("{:.0}", per_div) } else if per_div >= 10.0 { format!("{:.1}", per_div) } else { format!("{:.2}", per_div) };
    kit::lcd_text(c, 8.0, 4.0, &format!("{time} MS/DIV"), 6.0, Glass::Vfd, Align::Left);
    kit::lcd_text(c, cx.w - 8.0, 4.0, &format!("X{:.1}", (cx.param)("amp") / 100.0), 6.0, Glass::Vfd, Align::Right);
}

/// The graticule, then the traces of the live frame
fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (w, h) = (cx.w, cx.h);
    c.fill_rect(0.0, 0.0, w, h, Rgba::hex(0x03100a));
    // a faint glow towards the centre of the tube
    c.fill_circle(
        w / 2.0,
        h / 2.0,
        w * 0.6,
        &Paint::Radial {
            cx: w / 2.0,
            cy: h / 2.0,
            radius: w * 0.6,
            stops: vec![(0.0, Rgba::alpha(30, 90, 50, 90)), (1.0, Rgba::alpha(0, 0, 0, 0))],
        },
    );
    let grid = Paint::Solid(Rgba::alpha(88, 255, 154, 50));
    for k in 0..=10 {
        let x = (w * k as f32 / 10.0).clamp(0.5, w - 0.5);
        c.line((x, 0.0), (x, h), 0.6, Cap::Flat, &grid);
    }
    for k in 0..=5 {
        let y = (h * k as f32 / 5.0).clamp(0.5, h - 0.5);
        c.line((0.0, y), (w, y), 0.6, Cap::Flat, &grid);
    }
    // the centre axes with their fine ticks
    let axis = Paint::Solid(Rgba::alpha(88, 255, 154, 107));
    c.line((0.0, h / 2.0), (w, h / 2.0), 0.7, Cap::Flat, &axis);
    c.line((w / 2.0, 0.0), (w / 2.0, h), 0.7, Cap::Flat, &axis);
    for k in 0..50 {
        let x = w * k as f32 / 50.0;
        c.line((x, h / 2.0 - 1.6), (x, h / 2.0 + 1.6), 0.5, Cap::Flat, &axis);
    }
    for k in 0..25 {
        let y = h * k as f32 / 25.0;
        c.line((w / 2.0 - 1.6, y), (w / 2.0 + 1.6, y), 0.5, Cap::Flat, &axis);
    }
    let cols = (cx.live(0, 0.0).max(0.0) as usize).min(COLS);
    let win = cx.live(2, 0.0);
    let per_col = cx.live(3, 1.0);
    if cols == 0 || !(win > per_col) {
        return;
    }
    let amp = ((cx.param)("amp") * 0.01) as f32;
    // the clipping lines at the scale's full level, where they are on the screen
    for y in [h / 2.0 * (1.0 - amp), h / 2.0 * (1.0 + amp)] {
        if y > 1.0 && y < h - 1.0 {
            c.line((0.0, y), (w, y), 0.7, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 201, 118, 115)));
        }
    }
    let hq = cx.live(1, 0.0) >= 0.5;
    let xscale = w / (win - per_col);
    let end = if hq { 0.0 } else { per_col };
    let stereo = (cx.param)("stereo") >= 0.5;
    let sides: &[(usize, Rgba)] =
        if stereo { &[(0, Rgba::rgb(88, 255, 154)), (2, Rgba::rgb(170, 240, 255))] } else { &[(0, Rgba::rgb(88, 255, 154))] };
    let y_of = |v: f32| (h * (1.0 - v * amp) / 2.0).clamp(0.0, h);
    for &(slot, color) in sides {
        // a wide faint pass for the glow, a thin bright one for the beam
        for (width, alpha) in [(2.6, 0.18), (1.0, 0.9)] {
            let paint = Paint::Solid(Rgba { a: alpha, ..color });
            for col in 0..cols {
                let at = 4 + col * 4 + slot;
                let (lo, hi) = (cx.live(at, 0.0), cx.live(at + 1, 0.0));
                let x = (col as f32 * per_col * xscale).min(w);
                let x2 = (x + end * xscale).min(w);
                c.line((x, y_of(lo)), (x2, y_of(hi)), width, Cap::Flat, &paint);
            }
        }
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(3, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PAINT,
    controls: vec![
        kit::backdrop(760.0, 210.0, draw_face),
        kit::live("screen", SCREEN.0, SCREEN.1, SCREEN.2, SCREEN.3, &[], draw_screen),
        kit::readout("readout", 396.0, 160.0, 164.0, 26.0, &["length", "amp"], draw_readout),
        kit::knob("length", 436.0, KNOB_Y, DIAL, 0.02, "Time window", "ms").log(),
        kit::knob("phase", 528.0, KNOB_Y, DIAL_S, 0.01, "Position", ""),
        kit::knob("amp", 648.0, KNOB_Y, DIAL, 5.0, "Amplitude", "%"),
        kit::switch("stereo", 636.0, 164.0, SwitchKind::LitButton, GREEN, "Stereo"),
        kit::switch("pause", 684.0, 164.0, SwitchKind::LitButton, 0xffb020, "Pause"),
    ],
    labels: vec![],
    file_drop: None,
});
