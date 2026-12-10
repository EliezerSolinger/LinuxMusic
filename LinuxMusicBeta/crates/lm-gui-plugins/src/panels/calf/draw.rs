//! How Calf's widgets draw (`ctl_*.cpp`, `drawingutils.cpp`), in Calf's pixels multiplied by the face's scale `k`:
//! the knob's picture with its ring and pin, the toggle's picture, the LED, the VU meter's bar of LEDs, the slider's
//! picture in parts, the LCD screen, the frame, the notebook, the plate and the ears. Texts are not drawn here (the
//! CPU painter has none): the surfaces return them as [`SurfText`]s for the panel to paint with the program's font.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use image::RgbaImage;
use image::imageops::{FilterType, resize};

use super::images;
use super::layout::{self, TAB_H, line_h, text_w};
use super::params::{Param, amp_to_db};
use super::reg::{self, Backdrop, GraphKind, ScreenKind, Wd, Wk};
use crate::assets;
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{SurfText, SurfaceCx, SurfaceHandle};

// ---- pictures at the face's scale ---------------------------------------------------------------------------------

type Cache = Mutex<HashMap<(&'static str, u32, u32, u32, u32), Arc<RgbaImage>>>;
static CACHE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The style's picture `name`, or its part `(sx, sy, sw, sh)` (in the picture's pixels), at scale `k`
pub fn picture(name: &'static str, part: Option<(u32, u32, u32, u32)>, k: f32) -> Option<Arc<RgbaImage>> {
    let a = images::image(name)?;
    let key =
        (name, k.to_bits(), part.map_or(0, |p| p.1 ^ (p.0 << 12)), part.map_or(0, |p| p.2), part.map_or(0, |p| p.3));
    if let Some(i) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Some(Arc::clone(i));
    }
    let src = assets::image(a);
    let (sx, sy, sw, sh) = part.unwrap_or((0, 0, src.width(), src.height()));
    let cropped = image::imageops::crop_imm(src, sx, sy, sw, sh).to_image();
    let (dw, dh) = (((sw as f32 * k).round() as u32).max(1), ((sh as f32 * k).round() as u32).max(1));
    let out = Arc::new(if (k - 1.0).abs() < 1e-3 { cropped } else { resize(&cropped, dw, dh, FilterType::Lanczos3) });
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(key, Arc::clone(&out));
    Some(out)
}

/// A picture's own size
pub fn size_of(name: &str) -> (u32, u32) {
    images::image(name).map_or((0, 0), |a| {
        let i = assets::image(a);
        (i.width(), i.height())
    })
}

// ---- a pen in Calf's pixels ---------------------------------------------------------------------------------------

struct Pen<'a> {
    c: &'a mut Canvas,
    k: f32,
}

fn col(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba { r, g, b, a }
}

impl Pen<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        self.c.fill_rect(x * self.k, y * self.k, w * self.k, h * self.k, color);
    }

    fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, paint: &Paint) {
        self.c.fill_rrect(x * self.k, y * self.k, w * self.k, h * self.k, r * self.k, paint);
    }

    fn solid(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        self.rrect(x, y, w, h, r, &Paint::Solid(color));
    }

    fn lin(&self, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, Rgba)]) -> Paint {
        let k = self.k;
        Paint::Linear { x0: x0 * k, y0: y0 * k, x1: x1 * k, y1: y1 * k, stops: stops.to_vec() }
    }

    fn img(&mut self, name: &'static str, part: Option<(u32, u32, u32, u32)>, x: f32, y: f32) {
        if let Some(i) = picture(name, part, self.k) {
            self.c.pixmap(&i, (x * self.k).round(), (y * self.k).round(), false);
        }
    }

    /// `draw_bevel`: a light top and a dark bottom over a rounded rectangle
    fn bevel(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, bevel: f32) {
        if bevel == 0.0 {
            return;
        }
        let b = bevel.abs();
        let (top, bottom) = if bevel > 0.0 { (0.0, 1.0) } else { (1.0, 0.0) };
        let paint = self.lin(
            x,
            y + h * top,
            x,
            y + h * bottom,
            &[(0.0, col(1.0, 1.0, 1.0, b / 2.0 * 0.6)), (1.0, col(0.0, 0.0, 0.0, b * 0.7))],
        );
        self.rrect(x, y, w, h, r, &paint);
    }
}

// ---- colours of the theme -----------------------------------------------------------------------------------------

/// The dark case of the displays and meters
const CASE: Rgba = Rgba { r: 0.07, g: 0.08, b: 0.09, a: 1.0 };
/// The LCD (`base[NORMAL]` of `calf-display`)
const LCD: Rgba = Rgba { r: 0.89, g: 1.0, b: 0.45, a: 1.0 };
/// The knob ring's lit colour, and its unlit one (`fg` with `alpha-normal`)
const RING_LIT: Rgba = Rgba { r: 0.27, g: 0.88, b: 0.87, a: 1.0 };
const RING_UNLIT: Rgba = Rgba { r: 0.0, g: 0.1, b: 0.1, a: 0.3 };
const PIN: Rgba = Rgba { r: 0.0, g: 0.1, b: 0.1, a: 1.0 };

fn rgb(c: Rgba) -> u32 {
    ((c.r * 255.0) as u32) << 16 | ((c.g * 255.0) as u32) << 8 | (c.b * 255.0) as u32
}

// ---- the backdrop: plate, ears, frames, notebooks' bodies, screens, scales --------------------------------------------

fn draw_backdrop(c: &mut Canvas, bd: &Backdrop, k: f32, w: f32, h: f32) {
    let mut p = Pen { c, k };
    // the plate, tiled from the window's corner
    if let Some(plate) = picture("background_plugin", None, k) {
        let (tw, th) = (plate.width() as f32, plate.height() as f32);
        let mut y = bd.dy % th - th;
        while y < h {
            let mut x = 0.0;
            while x < w {
                p.c.pixmap(&plate, x, y, false);
                x += tw;
            }
            y += th;
        }
    }
    // the ears: the side picture tiled, the corner pieces on it
    for (side, top, bottom, x) in
        [("side_w", "side_nw", "side_sw", 0.0), ("side_e", "side_ne", "side_se", w - bd.ear * k)]
    {
        if let Some(tile) = picture(side, None, k) {
            let mut y = 0.0;
            while y < h {
                p.c.pixmap(&tile, x, y, false);
                y += tile.height() as f32;
            }
        }
        if let Some(t) = picture(top, None, k) {
            p.c.pixmap(&t, x, 0.0, false);
        }
        if let Some(b) = picture(bottom, None, k) {
            p.c.pixmap(&b, x, h - b.height() as f32, false);
        }
    }
    let dy = bd.dy / k;
    for (x, y, w, h, label) in &bd.frames {
        frame(&mut p, *x, y + dy, *w, *h, label);
    }
    for (x, y, w, h) in &bd.notebooks {
        notebook_body(&mut p, *x, y + dy, *w, *h);
    }
    for (x, y, w, h, kind) in &bd.screens {
        screen(&mut p, *x, y + dy, *w, *h, *kind);
    }
    for (x, y, w, h, markers, dots, position) in &bd.scales {
        let _ = (h, position);
        meter_scale_dots(&mut p, *x, y + dy, *w, markers, *dots);
    }
    for (x, y, w, h, name, on) in &bd.fixed {
        if let Some(n) = static_name(name) {
            toggle_at(&mut p, n, *x, y + dy, *w, *h, *on);
        }
    }
}

/// The names of the style's pictures as `&'static str` (a toggle's icon comes from the XML)
fn static_name(name: &str) -> Option<&'static str> {
    NAMES.iter().copied().find(|n| *n == name)
}

const NAMES: &[&str] = &[
    "toggle_2",
    "toggle_2_block",
    "toggle_2_bypass",
    "toggle_2_bypass2",
    "toggle_2_connect",
    "toggle_2_fast",
    "toggle_2_gui",
    "toggle_2_listen",
    "toggle_2_logarithmic",
    "toggle_2_magnetical",
    "toggle_2_mono",
    "toggle_2_muffle",
    "toggle_2_mute",
    "toggle_2_pauseplay",
    "toggle_2_phase",
    "toggle_2_sc_comp",
    "toggle_2_sc_filter",
    "toggle_2_softclip",
    "toggle_2_solo",
    "toggle_2_sync",
    "toggle_2_void",
    "toggle_0",
    "toggle_1",
];

/// `calf_frame_expose`: a thin rounded line, broken at the top for the title
fn frame(p: &mut Pen, x: f32, y: f32, w: f32, h: f32, label: &str) {
    let (rad, pad, m) = (6.0f32, 6.0f32, 0.5f32);
    let lw = if label.is_empty() { 0.0 } else { text_w(label, 10.0) / 1.12 + 8.0 };
    let color = col(1.0, 1.0, 1.0, 0.75);
    let paint = Paint::Solid(color);
    let k = p.k;
    let (x0, x1, y0, y1) = (x + m, x + w - m, y + pad + m, y + h - m);
    let line = |p: &mut Pen, a: (f32, f32), b: (f32, f32)| {
        p.c.line((a.0 * k, a.1 * k), (b.0 * k, b.1 * k), 1.0, Cap::Flat, &paint)
    };
    // the corners, as arcs of the circle in each (Qt's angles: counter-clockwise from the east)
    let d = 2.0 * rad * k;
    p.c.arc(x0 * k, y0 * k, d, 90.0, 90.0, 1.0, Cap::Flat, color);
    p.c.arc((x1 - 2.0 * rad) * k, y0 * k, d, 0.0, 90.0, 1.0, Cap::Flat, color);
    p.c.arc((x1 - 2.0 * rad) * k, (y1 - 2.0 * rad) * k, d, 270.0, 90.0, 1.0, Cap::Flat, color);
    p.c.arc(x0 * k, (y1 - 2.0 * rad) * k, d, 180.0, 90.0, 1.0, Cap::Flat, color);
    line(p, (x0 + rad + lw, y0), (x1 - rad, y0));
    line(p, (x1, y0 + rad), (x1, y1 - rad));
    line(p, (x1 - rad, y1), (x0 + rad, y1));
    line(p, (x0, y1 - rad), (x0, y0 + rad));
}

/// `calf_notebook_expose`'s body: a dark translucent field with its frame and the four screws
fn notebook_body(p: &mut Pen, x: f32, y: f32, w: f32, h: f32) {
    let add = TAB_H + 2.0 * layout::NOTEBOOK_Y;
    let (by, bh) = (y + add, h - add);
    p.rect(x, by, w, bh, col(0.0, 0.0, 0.0, 0.5));
    let paint = p.lin(
        x,
        by,
        x,
        by + bh,
        &[(0.0, col(0.0, 0.0, 0.0, 0.3)), (0.5, col(0.5, 0.5, 0.5, 0.0)), (1.0, col(1.0, 1.0, 1.0, 0.2))],
    );
    let k = p.k;
    p.c.stroke_rrect((x + 0.5) * k, (by + 0.5) * k, (w - 1.0) * k, (bh - 1.0) * k, 0.0, 1.0, &paint);
    for (sx, sy) in [(x, by), (x + w - 20.0, by), (x, by + bh - 20.0), (x + w - 20.0, by + bh - 20.0)] {
        p.img("notebook_screw", None, sx, sy);
    }
}

// ---- the LCD screen ------------------------------------------------------------------------------------------------

/// `display_background`: the case, the screen with its light, the shadows at the top and the sides
fn screen(p: &mut Pen, x: f32, y: f32, w: f32, h: f32, kind: ScreenKind) {
    let k = p.k;
    p.solid(x, y, w, h, 0.0, CASE);
    let (ox, oy) = (1.0, 1.0);
    let (sx, sy, sw, sh) = (x + ox, y + oy, w - 2.0 * ox, h - 2.0 * oy);
    let paint = p.lin(sx, sy, sx, sy + sh, &[(0.0, col(LCD.r * 0.9, LCD.g * 0.9, LCD.b * 0.9, 1.0)), (1.0, LCD)]);
    p.rrect(sx, sy, sw, sh, 0.0, &paint);
    // the shadow at the top and on the sides
    let top = p.lin(sx, sy, sx, sy + 4.0, &[(0.0, col(0.0, 0.0, 0.0, 0.6)), (1.0, col(0.0, 0.0, 0.0, 0.0))]);
    p.rrect(sx, sy, sw, 4.0, 0.0, &top);
    let left = p.lin(sx, sy, sx + 2.8, sy, &[(0.0, col(0.0, 0.0, 0.0, 0.3)), (1.0, col(0.0, 0.0, 0.0, 0.0))]);
    p.rrect(sx, sy, 2.8, sh, 0.0, &left);
    let right =
        p.lin(sx + sw - 2.8, sy, sx + sw, sy, &[(0.0, col(0.0, 0.0, 0.0, 0.0)), (1.0, col(0.0, 0.0, 0.0, 0.3))]);
    p.rrect(sx + sw - 2.8, sy, 2.8, sh, 0.0, &right);
    // the dull edges
    let dull = p.lin(
        sx,
        sy,
        sx + sw,
        sy,
        &[(0.0, col(0.0, 0.0, 0.0, 0.25)), (0.5, col(0.0, 0.0, 0.0, 0.0)), (1.0, col(0.0, 0.0, 0.0, 0.25))],
    );
    p.rrect(sx, sy, sw, sh, 0.0, &dull);
    // the grid
    let grid = Paint::Solid(col(0.15, 0.2, 0.0, 0.5));
    match kind {
        ScreenKind::Plain => {}
        ScreenKind::Frequency | ScreenKind::Level => {
            // level lines every 12 dB from +24 to -60 (the legends are the surface's texts)
            for i in 0..8 {
                let ly = sy + super::graphs::level_y(sh, 24.0 - 12.0 * i as f32);
                p.c.line((sx * k, ly * k), ((sx + sw) * k, ly * k), 1.0, Cap::Flat, &grid);
            }
            if kind == ScreenKind::Frequency {
                // the frequency lines: 20 Hz to 20 kHz, each step of 1..9 in the decade
                for i in 0..28 {
                    let dec = (i / 9) as f32;
                    let m = (i % 9 + 1) as f32 + 1.0;
                    let f = m * 10f32.powf(dec + 1.0);
                    let pos = ((f / 20.0).log10() / 3.0).clamp(0.0, 1.0);
                    let lx = sx + sw * pos;
                    let major = [100.0f32, 1000.0, 10000.0].iter().any(|v| (f - v).abs() < 0.5);
                    let grid = Paint::Solid(Rgba { a: if major { 0.5 } else { 0.18 }, ..col(0.15, 0.2, 0.0, 1.0) });
                    p.c.line((lx * k, sy * k), (lx * k, (sy + sh) * k), 1.0, Cap::Flat, &grid);
                }
            }
        }
    }
}

/// Dots of a meter scale (`calf_meter_scale_expose`; the numbers are the surface's texts)
fn meter_scale_dots(p: &mut Pen, x: f32, y: f32, w: f32, markers: &[f64], dots: i32) {
    let (xthick, text_m, text_w) = (5.0, 3.0, 29.0);
    let (bar_x, bar_w) = (x + xthick, w - text_w - 2.0 * xthick - 2.0 * text_m);
    let paint = Paint::Solid(col(1.0, 1.0, 1.0, 1.0));
    let k = p.k;
    for m in markers {
        let v = (1.0 + m * 9.0).log10() as f32;
        let cx = bar_x + bar_w * v;
        let cy = match dots {
            1 => y + 1.0,
            2 | 3 => y + 11.0,
            _ => continue,
        };
        p.c.fill_circle(cx * k, cy * k, 1.0 * k, &paint);
        if dots == 3 {
            p.c.fill_circle(cx * k, (y + 1.0) * k, 1.0 * k, &paint);
        }
    }
}

// ---- knob -------------------------------------------------------------------------------------------------------------

/// (ring margin, ring width, tick margin, tick width, tick length) of `calf-knob1..5`
fn knob_style(size: i32) -> (f32, f32, f32, f32, f32) {
    match size {
        1 => (2.2, 2.2, 6.0, 3.0, 3.0),
        3 => (4.0, 3.8, 9.2, 1.0, 5.5),
        4 => (6.2, 4.2, 12.0, 1.0, 14.0),
        5 => (8.5, 4.5, 16.5, 1.0, 17.0),
        _ => (5.5, 3.5, 12.0, 1.0, 8.0),
    }
}

const KNOB_NAMES: [&str; 5] = ["knob_1", "knob_2", "knob_3", "knob_4", "knob_5"];
const KNOB_PX: [f32; 5] = [25.0, 50.0, 62.0, 84.0, 120.0];

fn knob(p: &mut Pen, w: f32, h: f32, param: &Param, size: i32, ty: i32, ticks: &[f64], value: f64) {
    let si = (size.clamp(1, 5) - 1) as usize;
    let iw = KNOB_PX[si];
    let (ox, oy) = (((w - iw) / 2.0).floor(), ((h - iw) / 2.0).floor());
    p.img(KNOB_NAMES[si], None, ox, oy);
    let (rm, rw, tm, tw, tl) = knob_style(size);
    let rad = iw / 2.0;
    let (xc, yc) = (ox + rad, oy + rad);
    let u = param.to_01(value);
    let (start, end, base) = (135.0f32, 405.0f32, 270.0f32);
    let phase = start + base * u as f32;
    let r = rad - rm;
    let k = p.k;
    // the ring: an arc by pieces, broken around the ticks
    let perim = (r * 2.0 * std::f32::consts::PI).max(1.0);
    let tick_deg = 2.0 / perim * 360.0;
    let arc = |p: &mut Pen, a: f32, b: f32, lit: bool, width: f32| {
        if b <= a {
            return;
        }
        let color = if lit { RING_LIT } else { RING_UNLIT };
        // cairo's angles run clockwise from the east; the painter's run counter-clockwise
        p.c.arc((xc - r) * k, (yc - r) * k, 2.0 * r * k, -b, b - a, width * k, Cap::Flat, color);
    };
    let lit_at = |deg: f32| match ty {
        1 => (deg > 270.0 && deg <= phase && phase > 270.0) || (deg <= 270.0 && deg > phase && phase < 270.0),
        2 => deg > phase || (phase - start).abs() < 1e-3,
        _ => deg <= phase && (phase - start).abs() > 1e-3,
    };
    // the pieces between the ticks: cut at the phase, at the zero (270 for the centred type) and at every tick
    let mut cuts: Vec<f32> = vec![start, end, phase];
    if ty == 1 {
        cuts.push(270.0);
    }
    let tick_degs: Vec<f32> = ticks.iter().map(|t| start + base * t.clamp(0.0, 1.0) as f32).collect();
    for t in &tick_degs {
        cuts.push(t - 1.5 * tick_deg);
        cuts.push(t + 1.5 * tick_deg);
    }
    cuts.retain(|c| (start..=end).contains(c));
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let mid = (a + b) / 2.0;
        // a gap around a tick: nothing
        if tick_degs.iter().any(|t| (mid - t).abs() < 1.5 * tick_deg) {
            continue;
        }
        arc(p, a, b, lit_at(mid), rw);
    }
    for t in &tick_degs {
        arc(p, t - tick_deg / 2.0, t + tick_deg / 2.0, lit_at(*t), rw);
    }
    // the pin
    let a = phase.to_radians();
    let (p1, p2) = (rad - tm, rad - tl - tm);
    p.c.line(
        ((xc + p1 * a.cos()) * k, (yc + p1 * a.sin()) * k),
        ((xc + p2 * a.cos()) * k, (yc + p2 * a.sin()) * k),
        tw * k,
        Cap::Flat,
        &Paint::Solid(PIN),
    );
}

// ---- toggle, tap, button ------------------------------------------------------------------------------------------

fn toggle_at(p: &mut Pen, name: &'static str, x: f32, y: f32, w: f32, h: f32, on: bool) {
    let (iw, ih) = size_of(name);
    let half = ih / 2;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    p.img(
        name,
        Some((0, if on { half } else { 0 }, iw, half)),
        (cx - iw as f32 / 2.0).floor(),
        (cy - half as f32 / 2.0).floor(),
    );
}

// ---- LED -----------------------------------------------------------------------------------------------------------------

fn led(p: &mut Pen, w: f32, h: f32, mode: i32, value: f32) {
    let (ox, oy) = (4.0, 3.0);
    p.solid(0.0, 0.0, w, h, 3.0, CASE);
    p.bevel(0.0, 0.0, w, h, 3.0, 0.2);
    let (sx, sy) = (w - 2.0 * ox, h - 2.0 * oy);
    p.solid(ox, oy, sx, sy, 0.0, col(0.0, 0.0, 0.0, 1.0));
    let on = value > 0.0;
    let v = value.min(1.0);
    let (c0, c1, c2) = match mode {
        1 => {
            if on {
                ((1.0, 0.5, 0.2), (0.8, 0.2, 0.1), (0.65, 0.1, 0.0))
            } else {
                ((0.35, 0.0, 0.0), (0.2, 0.0, 0.0), (0.1, 0.0, 0.0))
            }
        }
        2 | 4 => (
            (v * 0.2, v * 0.75 + 0.25, v * 0.65 + 0.35),
            (v * 0.1, v * 0.45 + 0.15, v * 0.55 + 0.2),
            (0.0, v * 0.2 + 0.1, v * 0.4 + 0.1),
        ),
        3 | 5 => {
            ((v * 0.65 + 0.35, v * 0.5, v * 0.2), (v * 0.6 + 0.2, v * 0.2, v * 0.1), (v * 0.66 + 0.1, v * 0.1, 0.0))
        }
        _ => {
            if on {
                ((0.2, 1.0, 1.0), (0.1, 0.6, 0.75), (0.0, 0.3, 0.5))
            } else {
                ((0.0, 0.25, 0.35), (0.0, 0.15, 0.2), (0.0, 0.1, 0.1))
            }
        }
    };
    let k = p.k;
    let (xc, yc) = (w / 2.0, h / 2.0);
    let rad = (if sx > sy { sx } else { sy }) / 2.0;
    let paint = Paint::Radial {
        cx: xc * k,
        cy: yc * k,
        radius: rad * k,
        stops: vec![
            (0.0, col(c0.0, c0.1, c0.2, 1.0)),
            (0.5, col(c1.0, c1.1, c1.2, 1.0)),
            (1.0, col(c2.0, c2.1, c2.2, 1.0)),
        ],
    };
    p.rrect(ox + 1.0, oy + 1.0, sx - 2.0, sy - 2.0, 0.0, &paint);
    let glass = p.lin(
        ox,
        oy,
        ox,
        oy + sy,
        &[
            (0.0, col(1.0, 1.0, 1.0, 0.4)),
            (0.4, col(1.0, 1.0, 1.0, 0.1)),
            (0.401, col(0.0, 0.0, 0.0, 0.0)),
            (1.0, col(0.0, 0.0, 0.0, 0.2)),
        ],
    );
    p.rrect(ox + 1.0, oy + 1.0, sx - 2.0, sy - 2.0, 0.0, &glass);
}

// ---- VU meter ---------------------------------------------------------------------------------------------------------

const VU_TEXT_W: f32 = 29.0;

/// The LED colours along the bar (`ts` 0..1) for a mode
fn vu_color(mode: i32, ts: f32) -> (f32, f32, f32) {
    match mode {
        1 => {
            // centred
            if ts < 0.25 {
                (1.0, ts / 0.25, 0.0)
            } else if ts > 0.75 {
                (1.0, 1.0 - (ts - 0.75) / 0.25, 0.0)
            } else if ts > 0.5 {
                ((ts - 0.5) / 0.25, 0.5 + (ts - 0.5) * 2.0, 1.0 - (ts - 0.5) / 0.25)
            } else {
                (1.0 - (ts - 0.25) / 0.25, 1.0 - (ts * 2.0 - 0.5), (ts - 0.25) / 0.25)
            }
        }
        2..=4 => (0.0, 170.0 / 255.0, 1.0),
        _ => {
            if ts < 0.75 {
                (ts / 0.75, 0.5 + ts * 0.66, 1.0 - ts / 0.75)
            } else {
                (1.0, 1.0 - (ts - 0.75) / 0.25, 0.0)
            }
        }
    }
}

fn vumeter(p: &mut Pen, w: f32, h: f32, mode: i32, position: i32, value: f32, hold_value: f32) {
    let (bx, by) = (4.0f32, 3.0f32);
    p.solid(0.0, 0.0, w, h, 3.0, CASE);
    p.bevel(0.0, 0.0, w, h, 3.0, 0.2);
    let (led_s, led_m) = (3.0f32, 1.0f32);
    let (mut led_x, led_y) = (bx, by);
    let mut led_w = w - 2.0 * led_x + led_m;
    let led_h = h - 2.0 * led_y;
    if position == 2 {
        led_w -= led_x + VU_TEXT_W;
    } else if position == 4 {
        led_x += led_x + VU_TEXT_W;
        led_w -= led_x + VU_TEXT_W;
    }
    led_w -= led_w % led_s + led_m;
    p.rect(led_x, led_y, led_w, led_h, col(0.0, 0.0, 0.0, 1.0));
    let (lx, ly, lw, lh) = (led_x + 1.0, led_y + 1.0, led_w - 2.0, led_h - 2.0);
    let draw = (1.0 + value.clamp(0.0, 1.0) * 9.0).log10();
    let draw_hold = (1.0 + hold_value.clamp(0.0, 1.0) * 9.0).log10();
    // the lit LEDs: the bar and the held peak (each LED is 2 wide in 3)
    let reach = |v: f32| {
        let x = (v * (lw + led_m)).round();
        x - x % led_s
    };
    let (lit_to, hold_at) = (reach(draw), reach(draw_hold));
    let mut x = 0.0;
    while x + 2.0 <= lw {
        let ts = x / lw;
        let (r, g, b) = vu_color(mode, ts);
        let on = x < lit_to || (x >= hold_at - led_s && x < hold_at && hold_value > 0.0);
        let f = if on { 1.0 } else { 0.22 };
        p.rect(lx + x, ly, 1.0, lh, col(r * f, g * f, b * f, 1.0));
        p.rect(lx + x + 1.0, ly, 1.0, lh, col(r * 0.7 * f, g * 0.7 * f, b * 0.7 * f, 1.0));
        x += led_s;
    }
    let glass = p.lin(
        lx,
        ly,
        lx,
        ly + lh,
        &[(0.0, col(1.0, 1.0, 1.0, 0.25)), (0.5, col(0.5, 0.5, 0.5, 0.0)), (1.0, col(0.0, 0.0, 0.0, 0.25))],
    );
    p.rrect(lx, ly, lw, lh, 0.0, &glass);
}

// ---- slider -------------------------------------------------------------------------------------------------------------

fn slider_length(size: i32) -> f32 {
    if size >= 2 { 46.0 } else { 38.0 }
}

fn slider_name(size: i32, horiz: bool) -> &'static str {
    match (size >= 2, horiz) {
        (true, true) => "slider_2_horiz",
        (false, true) => "slider_1_horiz",
        (true, false) => "slider_2_vert",
        (false, false) => "slider_1_vert",
    }
}

/// The trough's rectangle and the slider's travel: (x, y, w, h)
fn slider_trough(w: f32, h: f32, horiz: bool, size: i32) -> (f32, f32, f32, f32) {
    let sw = if size >= 2 { 36.0 } else { 25.0 };
    if horiz { (0.0, h - sw, w, sw) } else { ((w - sw) / 2.0, 0.0, sw, h) }
}

/// The slider handle's offset along the trough for a value
fn slider_pos(param: &Param, value: f64, inverted: bool, len: f32, slen: f32) -> f32 {
    let mut u = param.to_01(value) as f32;
    if inverted {
        u = 1.0 - u;
    }
    (u * (len - slen)).floor()
}

fn slider(p: &mut Pen, w: f32, h: f32, param: &Param, horiz: bool, size: i32, inverted: bool, value: f64) {
    let name = slider_name(size, horiz);
    let (iw, ih) = size_of(name);
    let slen = slider_length(size);
    let (tx, ty, tw, th) = slider_trough(w, h, horiz, size);
    let (iw, ih) = (iw as f32, ih as f32);
    let slen_u = slen as u32;
    if horiz {
        // [screw][slit][screw][slider (hover)][slider]
        p.img(name, Some((0, 0, slen_u, ih as u32)), tx, ty);
        p.img(name, Some((iw as u32 - 3 * slen_u, 0, slen_u, ih as u32)), tx + tw - slen, ty);
        let slit = iw - 4.0 * slen;
        let mut x = tx + slen;
        while x < tx + tw - slen {
            let part = slit.min(tx + tw - slen - x);
            p.img(name, Some((slen_u, 0, part as u32, ih as u32)), x, ty);
            x += slit;
        }
        let vp = slider_pos(param, value, inverted, tw, slen);
        p.img(name, Some((iw as u32 - slen_u, 0, slen_u, ih as u32)), tx + vp, ty);
    } else {
        p.img(name, Some((0, 0, iw as u32, slen_u)), tx, ty);
        p.img(name, Some((0, ih as u32 - 3 * slen_u, iw as u32, slen_u)), tx, ty + th - slen);
        let slit = ih - 4.0 * slen;
        let mut y = ty + slen;
        while y < ty + th - slen {
            let part = slit.min(ty + th - slen - y);
            p.img(name, Some((0, slen_u, iw as u32, part as u32)), tx, y);
            y += slit;
        }
        let vp = slider_pos(param, value, inverted, th, slen);
        p.img(name, Some((0, ih as u32 - slen_u, iw as u32, slen_u)), tx, ty + vp);
    }
}

// ---- tabs ----------------------------------------------------------------------------------------------------------------

/// The x of each tab and its width, from the notebook's left edge: the label's width and the style's thickness
pub fn tab_spans(labels: &[String]) -> Vec<(f32, f32)> {
    let mut x = 0.0;
    labels
        .iter()
        .map(|l| {
            let w = text_w(l, layout::TEXT_PX) + 2.0 * layout::NOTEBOOK_X;
            let at = x;
            x += w;
            (at, w)
        })
        .collect()
}

fn tabs(p: &mut Pen, labels: &[String], current: usize) {
    let tx = layout::NOTEBOOK_X;
    let bh = TAB_H + 2.0 * layout::NOTEBOOK_Y;
    for (i, (x, w)) in tab_spans(labels).into_iter().enumerate() {
        let alpha = if i == current { 0.5 } else { 0.25 };
        p.rect(x, 0.0, w, bh, col(0.0, 0.0, 0.0, alpha));
        if i == current {
            p.rect(x + 2.0, 2.0, w - 4.0, 2.0, col(1.0, 1.0, 1.0, 1.0));
            p.rect(x + 2.0, 1.0, w - 4.0, 1.0, col(0.0, 0.0, 0.0, 0.5));
            p.rect(x + 2.0, 4.0, w - 4.0, 1.0, col(1.0, 1.0, 1.0, 0.3));
        }
        let _ = tx;
    }
}

// ---- the surfaces' entry points -------------------------------------------------------------------------------------

/// The live value of a meter or a light: the frame's number, else the parameter
fn live(cx: &SurfaceCx<'_>, idx: Option<usize>) -> f32 {
    idx.map_or(0.0, |i| cx.live(i, 0.0))
}

/// The widget a surface stands for
fn wd(cx: &SurfaceCx<'_>) -> &'static Wd {
    reg::get(cx.tag)
}

pub fn draw(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let d = wd(cx);
    let mut p = Pen { c, k: d.k };
    let (w, h) = (d.w, d.h);
    match &d.kind {
        Wk::Backdrop(bd) => {
            let (cw, ch) = (cx.w, cx.h);
            draw_backdrop(p.c, bd, d.k, cw, ch);
        }
        Wk::Knob { param, size, ty, ticks } => knob(&mut p, w, h, param, *size, *ty, ticks, (cx.param)(&param.key)),
        Wk::Value { .. } | Wk::Texts(_) => {}
        Wk::Toggle { param, icon, size } => {
            let name = toggle_name(*size, icon.as_deref());
            toggle_at(&mut p, name, 0.0, 0.0, w, h, (cx.param)(&param.key) >= 0.5);
        }
        Wk::ChoiceToggle { field, keys, icon, size } => {
            let name = toggle_name(*size, icon.as_deref());
            let v = (cx.field)(field);
            toggle_at(&mut p, name, 0.0, 0.0, w, h, keys.get(1).is_some_and(|k| v.as_text() == Some(*k)));
        }
        Wk::FlagToggle { field, icon, size } => {
            let name = toggle_name(*size, icon.as_deref());
            toggle_at(&mut p, name, 0.0, 0.0, w, h, (cx.field)(field).as_bool().unwrap_or(false));
        }
        Wk::Led { idx, mode } => led(&mut p, w, h, *mode, live(cx, *idx)),
        Wk::Vu { idx, mode, position, hold, .. } => {
            let value = live(cx, *idx);
            let held = idx.map_or(0.0, |i| held(cx, i, *hold));
            vumeter(&mut p, w, h, *mode, *position, value, held);
        }
        Wk::Slider { param, horiz, size, inverted } => {
            slider(&mut p, w, h, param, *horiz, *size, *inverted, (cx.param)(&param.key));
        }
        Wk::Tabs { field, labels, keys } => {
            let current = field.map_or(0, |f| {
                let v = (cx.field)(f);
                keys.iter().position(|k| v.as_text() == Some(*k)).unwrap_or(0)
            });
            tabs(&mut p, labels, current);
        }
        Wk::Tap => p.img("tap_inactive", None, ((w - 77.0) / 2.0).floor(), ((h - 77.0) / 2.0).floor()),
        Wk::Button { .. } => button(&mut p, w, h),
        Wk::Combo => combo(&mut p, w, h),
        Wk::Screen { kind, graph } => {
            screen(&mut p, 0.0, 0.0, w, h, *kind);
            if let Some(g) = graph {
                super::graphs::draw(p.c, cx, *g, d);
            }
        }
    }
}

/// The highest value of the frame's index over the last `hold` seconds, as the meter's peak hold keeps it
fn held(cx: &SurfaceCx<'_>, i: usize, hold: f32) -> f32 {
    if hold <= 0.0 {
        return 0.0;
    }
    cx.history
        .iter()
        .filter(|(age, _)| *age <= hold * 1000.0)
        .map(|(_, f)| f.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0))
        .fold(cx.live(i, 0.0), f32::max)
}

/// The name of a toggle's picture: `toggle_<size>_<icon>` if the style has it, else `toggle_<size>`
pub fn toggle_name(size: i32, icon: Option<&str>) -> &'static str {
    if let Some(i) = icon
        && let Some(n) = static_name(&format!("toggle_{size}_{i}"))
    {
        return n;
    }
    match size {
        0 => "toggle_0",
        1 => "toggle_1",
        _ => "toggle_2",
    }
}

/// `calf_button_expose`: an inset, a black space, the light button with its bevel
fn button(p: &mut Pen, w: f32, h: f32) {
    p.solid(0.0, 0.0, w, h, 8.0, col(0.0, 0.0, 0.0, 0.6));
    p.solid(5.0, 4.0, w - 10.0, h - 8.0, 4.0, Paint::Solid(col(0.85, 0.85, 0.85, 1.0)).into_solid());
    p.bevel(5.0, 4.0, w - 10.0, h - 8.0, 4.0, 0.2);
}

/// The combo's face: `display_background` of the style, then the arrow
fn combo(p: &mut Pen, w: f32, h: f32) {
    let (padx, pady) = (4.0, 3.0);
    p.solid(0.0, 0.0, w, h, 3.0, CASE);
    p.bevel(0.0, 0.0, w, h, 3.0, 0.2);
    let (sx, sy, sw, sh) = (padx, pady, w - 2.0 * padx, h - 2.0 * pady);
    let paint = p.lin(sx, sy, sx, sy + sh, &[(0.0, col(LCD.r * 0.93, LCD.g * 0.93, LCD.b * 0.93, 1.0)), (1.0, LCD)]);
    p.rrect(sx, sy, sw, sh, 0.0, &paint);
    let top = p.lin(sx, sy, sx, sy + 4.0, &[(0.0, col(0.0, 0.0, 0.0, 0.6)), (1.0, col(0.0, 0.0, 0.0, 0.0))]);
    p.rrect(sx, sy, sw, 4.0, 0.0, &top);
    let dull = p.lin(
        sx,
        sy,
        sx + sw,
        sy,
        &[(0.0, col(0.0, 0.0, 0.0, 0.25)), (0.5, col(0.0, 0.0, 0.0, 0.0)), (1.0, col(0.0, 0.0, 0.0, 0.25))],
    );
    p.rrect(sx, sy, sw, sh, 0.0, &dull);
    p.img("combo_arrow", None, w - padx - 16.0, ((h - 13.0) / 2.0).floor());
}

impl Paint {
    fn into_solid(self) -> Rgba {
        match self {
            Paint::Solid(c) => c,
            _ => Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 },
        }
    }
}

// ---- texts ----------------------------------------------------------------------------------------------------------

fn t(x: f32, y: f32, px: f32, text: String, color: u32, centered: bool) -> SurfText {
    SurfText { x, y, px, text, color, centered }
}

pub fn texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    let d = wd(cx);
    let k = d.k;
    match &d.kind {
        Wk::Backdrop(Backdrop { texts, .. }) | Wk::Texts(texts) => {
            texts.iter().map(|x| t(x.x, x.y, x.px, x.text.clone(), x.color, x.centered)).collect()
        }
        Wk::Value { param, idx } => {
            let px = layout::LABEL_PX * k;
            let v = if idx.is_some() { f64::from(live(cx, *idx)) } else { (cx.param)(&param.key) };
            vec![t(cx.w / 2.0, cx.h / 2.0 + 0.34 * px, px, param.to_string(v), 0xffffff, true)]
        }
        Wk::Vu { idx, mode, position, .. } => {
            if *position == 0 {
                return Vec::new();
            }
            let v = live(cx, *idx);
            let text = if v < 1.0 / 32768.0 { "-inf".to_owned() } else { format!("{:.2}", amp_to_db(f64::from(v))) };
            let red = v > 1.0 && *mode != 2;
            let tx = if *position == 4 { 4.0 + 4.0 + VU_TEXT_W / 2.0 } else { d.w - 4.0 - 4.0 - VU_TEXT_W / 2.0 };
            let px = 8.0 * k;
            vec![t(tx * k, cx.h / 2.0 + 0.34 * px, px, text, if red { 0xff3322 } else { 0xffffff }, true)]
        }
        Wk::Slider { param, horiz: true, size, inverted } => {
            let (tx, _, tw, _) = slider_trough(d.w, d.h, true, *size);
            let slen = slider_length(*size);
            let vp = slider_pos(param, (cx.param)(&param.key), *inverted, tw, slen);
            let px = layout::LABEL_PX * k;
            vec![t((tx + vp + slen / 2.0) * k, 11.0 * k, px, param.to_string((cx.param)(&param.key)), 0xffffff, true)]
        }
        Wk::Tabs { labels, .. } => {
            let px = layout::TEXT_PX * k;
            tab_spans(labels)
                .into_iter()
                .zip(labels)
                .map(|((x, w), l)| {
                    t(
                        (x + w / 2.0) * k,
                        (layout::NOTEBOOK_Y + TAB_H / 2.0) * k + 0.34 * px,
                        px,
                        l.clone(),
                        0xffffff,
                        true,
                    )
                })
                .collect()
        }
        Wk::Button { label } => {
            let px = layout::TEXT_PX * k;
            vec![t(cx.w / 2.0, cx.h / 2.0 + 0.34 * px, px, label.clone(), 0x001a1a, true)]
        }
        Wk::Screen { kind, .. } => super::graphs::texts(cx, *kind, d),
        _ => Vec::new(),
    }
}

/// The text of the combo (drawn by the panel over [`combo`]): its x and baseline in the combo's own pixels
pub fn combo_text(w: f32, h: f32, k: f32) -> (f32, f32, f32) {
    let _ = w;
    let px = layout::TEXT_PX * k;
    ((4.0 + 4.0) * k, h / 2.0 + 0.34 * px, px)
}

// ---- interaction ------------------------------------------------------------------------------------------------------

pub fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let d = wd(cx);
    match &d.kind {
        Wk::Slider { param, horiz, size, inverted } => {
            let (tx, ty, tw, th) = slider_trough(d.w, d.h, *horiz, *size);
            let slen = slider_length(*size);
            let k = d.k;
            let len = if *horiz { tw } else { th };
            let vp = slider_pos(param, (cx.param)(&param.key), *inverted, len, slen);
            if *horiz {
                vec![SurfaceHandle { x: (tx + vp + slen / 2.0) * k, y: (ty + th / 2.0) * k }]
            } else {
                vec![SurfaceHandle { x: (tx + tw / 2.0) * k, y: (ty + vp + slen / 2.0) * k }]
            }
        }
        _ => vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }],
    }
}

/// A drag: a knob moves by the pointer's vertical travel from where it was pressed, a toggle flips once, a slider
/// follows the pointer
pub fn drag(cx: &SurfaceCx<'_>, _handle: usize, x: f32, y: f32) -> Vec<(&'static str, f64)> {
    let d = wd(cx);
    match &d.kind {
        Wk::Knob { param, .. } => {
            let key = param.key.as_str();
            let key = key_static(d, key);
            let base = param.to_01((cx.base)(key));
            // 250 Calf pixels are the whole travel
            let u = base + f64::from((cx.press.1 - y) / (250.0 * d.k));
            vec![(key, snap(param, param.from_01(u)))]
        }
        Wk::Toggle { param, .. } => {
            let key = key_static(d, param.key.as_str());
            vec![(key, if (cx.base)(key) >= 0.5 { 0.0 } else { 1.0 })]
        }
        Wk::Slider { param, horiz, size, inverted } => {
            let key = key_static(d, param.key.as_str());
            let (tx, ty, tw, th) = slider_trough(d.w, d.h, *horiz, *size);
            let slen = slider_length(*size);
            let k = d.k;
            let (pos, len, origin) = if *horiz { (x / k, tw, tx) } else { (y / k, th, ty) };
            let mut u = f64::from(((pos - origin - slen / 2.0) / (len - slen)).clamp(0.0, 1.0));
            if *inverted {
                u = 1.0 - u;
            }
            vec![(key, snap(param, param.from_01(u)))]
        }
        _ => Vec::new(),
    }
}

/// The wheel over a knob or a slider: one step of the parameter's own increment each notch
pub fn wheel_at(cx: &SurfaceCx<'_>, _x: f32, notches: f64, ctrl: bool) -> Vec<(&'static str, f64)> {
    let d = wd(cx);
    let param = match &d.kind {
        Wk::Knob { param, .. } | Wk::Slider { param, .. } => *param,
        _ => return Vec::new(),
    };
    let key = key_static(d, param.key.as_str());
    let inc = param.increment() * if ctrl { 0.1 } else { 1.0 };
    let now = param.to_01((cx.param)(key));
    let mut v = param.from_01(now + notches * inc);
    if matches!(param.flags & super::params::PF_TYPEMASK, super::params::PF_INT | super::params::PF_BOOL) {
        // an integer parameter moves by at least one whole step
        let cur = (cx.param)(key);
        if (v - cur).abs() < 1.0 {
            v = cur + notches.signum();
        }
    }
    vec![(key, snap(param, v))]
}

fn snap(param: &Param, v: f64) -> f64 {
    v.clamp(f64::from(param.min), f64::from(param.max))
}

/// The parameter's key as `&'static str` (the unit's description lives for the whole program)
fn key_static(d: &Wd, key: &str) -> &'static str {
    d.unit.params.iter().find(|p| p.key == key).map_or("", |p| p.key.as_str())
}

/// The ring colour's hex, for pictures
#[allow(dead_code)]
pub fn ring_hex() -> u32 {
    rgb(RING_LIT)
}

#[allow(dead_code)]
fn unused(_: GraphKind, _: &Backdrop, _: fn(f32) -> f32) {
    let _ = line_h(1.0);
}

/// The combo skin's drawing: the face's pixels in, Calf's pixels out
pub fn skin_draw(c: &mut Canvas, w: f32, h: f32, tag: u32) {
    let d = reg::get(tag);
    let mut p = Pen { c, k: d.k };
    combo(&mut p, w / d.k, h / d.k);
}

/// Where the combo's text goes (left, baseline, size)
pub fn skin_text(w: f32, h: f32, tag: u32) -> (f32, f32, f32) {
    combo_text(w, h, reg::get(tag).k)
}
