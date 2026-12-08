//! Vectorscope's rack face: a stereo phase monitor of the kind a television studio kept in its audio rack in the
//! late seventies, 2U: black wrinkle-paint plate, a round green phosphor screen in a square bezel, two chrome
//! levers and a correlation strip. Nothing else: a monitor has no knobs.
//!
//! The plugin has two switches only (the logarithmic scale and lines between the points: both on the face). The
//! screen draws the live frame as the plugin publishes it: the number of frames kept, then the last 1024 left and
//! right pairs, oldest first. The mono signal goes straight up, the left alone up and to the left, the right up and
//! to the right (out of phase goes sideways); the older the point, the dimmer. The strip below reads the same frames:
//! their correlation, from -1 (out of phase) through 0 to +1 (mono), with a held peak mark.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Plate, SwitchKind};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "vectorscope";

/// The frames of the plugin's live frame
const POINTS: usize = 1024;
const INK: u32 = 0xe4e6e2;
const SOFT: u32 = 0x9a9d98;
const PHOSPHOR: (f32, f32, f32) = (0.35, 1.0, 0.45);
/// The screen: centre and radius of its glass, in the face's pixels
const SCREEN: (f32, f32, f32) = (380.0, 70.0, 52.0);
const SWITCH_Y: f32 = 46.0;
const LEVERS: [(f32, &str, &str, &str); 2] = [(540.0, "SCALE", "LIN", "LOG"), (630.0, "TRACE", "DOTS", "LINES")];
const STRIP: (f32, f32, f32, f32) = (480.0, 106.0, 240.0, 14.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x1b1c1d, finish: Finish::Wrinkle });
    // the brand block on the left
    kit::text_bold(c, 24.0, 20.0, "ORVELL", 13.0, INK, Align::Left);
    kit::rule(c, (24.0, 40.0), (232.0, 40.0), 0.8, SOFT);
    kit::text(c, 24.0, 48.0, "STEREO PHASE MONITOR", 5.5, INK, Align::Left);
    kit::text_bold(c, 24.0, 62.0, "MODEL PM-2", 8.0, INK, Align::Left);
    kit::text(c, 24.0, 78.0, "VECTOR DISPLAY / CORRELATION", 4.0, SOFT, Align::Left);
    kit::vent(c, 24.0, 100.0, 120.0, 22.0, 18);
    kit::text(c, 232.0, 118.0, "SER 77-0382", 3.6, SOFT, Align::Right);
    // the screen: a square bezel, a collar around the glass
    let (sx, sy, r) = SCREEN;
    kit::round_rect(c, sx - r - 10.0, sy - r - 10.0, 2.0 * r + 20.0, 2.0 * r + 20.0, 5.0, Rgba::hex(0x0a0a0b));
    kit::round_rect(c, sx - r - 8.0, sy - r - 8.0, 2.0 * r + 16.0, 2.0 * r + 16.0, 4.0, Rgba::hex(0x2c2d2f));
    c.fill_circle(sx, sy, r + 5.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 200)));
    c.fill_circle(sx, sy, r + 3.0, &Paint::Solid(Rgba::hex(0x55585a)));
    c.fill_circle(sx, sy, r + 1.5, &Paint::Solid(Rgba::hex(0x151617)));
    kit::screw(c, sx - r - 5.0, sy - r - 5.0, 1.6, 20.0);
    kit::screw(c, sx + r + 5.0, sy + r + 5.0, 1.6, 100.0);
    // the legends of the right half
    kit::rule(c, (500.0, 16.0), (690.0, 16.0), 0.8, SOFT);
    kit::text(c, 595.0, 11.0, "DISPLAY", 4.5, INK, Align::Center);
    for (x, name, lo, hi) in LEVERS {
        kit::text(c, x - 24.0, SWITCH_Y + 10.0, lo, 3.8, SOFT, Align::Center);
        kit::text(c, x - 24.0, SWITCH_Y - 14.0, hi, 3.8, SOFT, Align::Center);
        kit::text(c, x, SWITCH_Y + 28.0, name, 5.0, INK, Align::Center);
    }
    // the correlation strip's window and its scale
    let (x, y, w, h) = STRIP;
    kit::window(c, x - 4.0, y - 3.0, w + 8.0, h + 6.0, 2.0, 0x050606);
    for (k, s) in ["-1", "0", "+1"].into_iter().enumerate() {
        let tx = x + w * k as f32 / 2.0;
        kit::text(c, tx, y - 11.0, s, 4.0, INK, Align::Center);
    }
    kit::text(c, x - 6.0, y + 3.0, "OUT", 3.6, SOFT, Align::Right);
    kit::text(c, x + w + 6.0, y + 3.0, "MONO", 3.6, SOFT, Align::Left);
    kit::text(c, 726.0, 128.0, "CORRELATION", 3.6, SOFT, Align::Right);
}

/// How many pairs the frame holds at most (it may be short or empty)
fn pairs(cx: &SurfaceCx<'_>) -> usize {
    (cx.frame.len().saturating_sub(1) / 2).min(POINTS)
}

/// The frames the plugin says it kept, never more than the frame carries
fn frames_kept(cx: &SurfaceCx<'_>) -> usize {
    (cx.live(0, 0.0).max(0.0) as usize).min(pairs(cx))
}

fn phosphor(a: f32) -> Rgba {
    Rgba::alpha((PHOSPHOR.0 * 255.0) as u8, (PHOSPHOR.1 * 255.0) as u8, (PHOSPHOR.2 * 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// The screen: graticule under a trace made of the last frames, the newest brightest
fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let r = cx.w / 2.0;
    let (mx, my) = (r, cx.h / 2.0);
    c.fill_circle(mx, my, r, &Paint::Radial {
        cx: mx,
        cy: my,
        radius: r,
        stops: vec![(0.0, Rgba::rgb(6, 20, 10)), (0.8, Rgba::rgb(3, 11, 6)), (1.0, Rgba::rgb(1, 4, 2))],
    });
    // graticule: rings at half and full scale, the axes with ticks, the two diagonals of left and right
    let grid = Rgba::alpha(70, 150, 90, 120);
    let faint = Rgba::alpha(70, 150, 90, 70);
    c.arc(mx - r * 0.5, my - r * 0.5, r, 0.0, 360.0, 0.6, Cap::Round, faint);
    c.arc(mx - r + 1.0, my - r + 1.0, 2.0 * r - 2.0, 0.0, 360.0, 0.8, Cap::Round, grid);
    let line = |c: &mut Canvas, a: (f32, f32), b: (f32, f32), col: Rgba| c.line(a, b, 0.6, Cap::Flat, &Paint::Solid(col));
    line(c, (mx - r, my), (mx + r, my), faint);
    line(c, (mx, my - r), (mx, my + r), faint);
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    line(c, (mx - d, my - d), (mx + d, my + d), faint);
    line(c, (mx + d, my - d), (mx - d, my + d), faint);
    for k in -10..=10 {
        let t = r * k as f32 / 10.0;
        let len = if k % 5 == 0 { 3.0 } else { 1.6 };
        line(c, (mx + t, my - len), (mx + t, my + len), grid);
        line(c, (mx - len, my + t), (mx + len, my + t), grid);
    }
    kit::text(c, mx - d - 3.0, my - d + 1.0, "L", 4.5, 0x58b872, Align::Right);
    kit::text(c, mx + d + 3.0, my - d + 1.0, "R", 4.5, 0x58b872, Align::Left);
    kit::text(c, mx, 5.0, "+M", 3.6, 0x58b872, Align::Center);
    kit::text(c, mx, cx.h - 9.0, "-M", 3.6, 0x58b872, Align::Center);

    // the trace: a full-scale mono signal reaches the ring
    let log = (cx.param)("logarithmic") >= 0.5;
    let lines = (cx.param)("linesMode") >= 0.5;
    let count = frames_kept(cx);
    let first = pairs(cx) - count;
    let scale = r / 2.0f32.sqrt() / 1.0;
    let mut last: Option<(f32, f32)> = None;
    for i in 0..count {
        let (mut l, mut rr) = (cx.live(1 + 2 * (first + i), 0.0), cx.live(2 + 2 * (first + i), 0.0));
        if !l.is_finite() || !rr.is_finite() {
            continue;
        }
        if log {
            let dist = (l * l + rr * rr).sqrt();
            if dist > 0.0 {
                let f = (1.0 + 9.0 * dist).log10() / dist;
                l *= f;
                rr *= f;
            }
        }
        // left only goes up and left, right only up and right, in phase straight up
        let (mut x, mut y) = ((rr - l) * scale * 0.7071, -(l + rr) * scale * 0.7071);
        let dist = x.hypot(y);
        if dist > r - 2.0 {
            x *= (r - 2.0) / dist;
            y *= (r - 2.0) / dist;
        }
        let p = (mx + x, my + y);
        // the older, the dimmer, as a phosphor's decay
        let age = (count - 1 - i) as f32;
        let a = 0.14 + 0.86 * (-age / 260.0).exp();
        let paint = Paint::Solid(phosphor(a));
        match last {
            Some(q) if lines && q != p => c.line(q, p, 1.1, Cap::Round, &paint),
            _ => c.line(p, p, 1.4, Cap::Round, &paint),
        }
        last = Some(p);
    }
}

/// The correlation of the frames, with a mark held for a moment at its lowest and highest
fn draw_strip(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let count = frames_kept(cx);
    let first = pairs(cx) - count;
    let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..count {
        let (l, r) = (cx.live(1 + 2 * (first + i), 0.0) as f64, cx.live(2 + 2 * (first + i), 0.0) as f64);
        ll += l * l;
        rr += r * r;
        lr += l * r;
    }
    let corr = if ll * rr > 1e-12 { (lr / (ll * rr).sqrt()).clamp(-1.0, 1.0) as f32 } else { 0.0 };
    let active = ll * rr > 1e-12;
    let segments = 41;
    let seg = cx.w / segments as f32;
    let at = ((corr + 1.0) / 2.0 * (segments - 1) as f32).round() as i32;
    let mid = (segments - 1) / 2;
    for k in 0..segments {
        let lit = active && if at >= mid { k >= mid && k <= at } else { k <= mid && k >= at };
        let centre = k == mid;
        let danger = k < segments / 4;
        let (on, off) = if danger { (0xff4a30, 0x3a1410) } else if centre { (0xffd040, 0x3a3010) } else { (0x58f070, 0x103a18) };
        let col = Rgba::hex(if lit { on } else { off });
        kit::round_rect(c, k as f32 * seg + 0.5, 1.0, seg - 1.0, cx.h - 2.0, 0.6, col);
    }
    // the centre tick and the scale's ends are silk-screened; here only the lit segments move
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0x1b1c1d,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live(
            "screen",
            SCREEN.0 - SCREEN.2,
            SCREEN.1 - SCREEN.2,
            2.0 * SCREEN.2,
            2.0 * SCREEN.2,
            &["logarithmic", "linesMode"],
            draw_screen,
        ),
        kit::live("strip", STRIP.0, STRIP.1, STRIP.2, STRIP.3, &[], draw_strip),
        kit::switch("logarithmic", LEVERS[0].0, SWITCH_Y, SwitchKind::Lever, 0x58f070, "Logarithmic scale"),
        kit::switch("linesMode", LEVERS[1].0, SWITCH_Y, SwitchKind::Lever, 0x58f070, "Lines"),
    ],
    labels: vec![],
    file_drop: None,
});
