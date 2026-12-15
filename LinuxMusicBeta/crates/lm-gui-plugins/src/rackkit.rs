//! The rack faces' kit: what a rack unit's faceplate is drawn with, by code (no artwork files), so every effect of
//! the program can have a face of its own in the effects' rack ([`crate::panels::rack`]).
//!
//! A face is a [`crate::spec::PanelSpec`] of a rack unit's size ([`crate::rack_size`]):
//! - its **backdrop**, a surface that only draws ([`backdrop`]): the plate with its finish ([`plate`]), the
//!   silk-screened legends ([`text`], a stroke font, so the same on the screen and in a preview), the scales around
//!   the knobs ([`scale`]), the windows of the displays ([`window`]), lines, vents, badges;
//! - its **knobs** ([`knob`]): ordinary knobs of the panels (they turn, take the wheel, MIDI and automation) in one of
//!   the kit's styles ([`RackKnob`]);
//! - its **switches** ([`switch`]): a lever, a rocker, a lit push button, a slide switch, a bat toggle, a colored square
//!   button or a rotary selector on a stepped 0-1
//!   parameter;
//! - its **displays**, surfaces drawn from the parameters or from the plugin's live frame ([`readout`], [`live`]):
//!   needles ([`vu`]), LED bars ([`led_bar`]), seven-segment numbers ([`seg7`]), LCD and fluorescent text
//!   ([`lcd_text`]), single LEDs and lamps ([`led`], [`jewel`], [`neon`], [`panel_lamp`]), round needle meters
//!   ([`needle_meter`]), nixie tubes ([`nixie`]) and dot-matrix text ([`dot_matrix`]).
//!
//! The wider repertoire (knob, fader, switch and plate styles of other eras) is drawn in [`crate::rackkit_extra`];
//! [`crate::rackkit_catalogue`] draws all of it on pages to be looked at.
//!
//! Light comes from the upper left. Coordinates are the panel's logical pixels; a control is placed by its centre.
//! [`preview`] draws a whole face into one picture without a window (the faces' tests save them as PNG).

use lm_port::Value;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{Control, Kind, PanelSpec, SurfDrawFn, SurfaceCx, SurfaceHandle, SurfaceSpec, knob as panel_knob, surface};
use crate::widgets::KnobStyle;

// the wider repertoire's indicators, displays and plate helpers (drawn in `rackkit_extra`)
pub use crate::rackkit_extra::{
    dot_matrix, needle_meter, neon, nixie, panel_lamp, peak_pair, stripe, tolex, tolex_strip, wood_cheeks,
};
// the pedal format (a stompbox on a pedalboard tray, one rack column wide): `rackkit_pedal`
pub use crate::rackkit_pedal::{
    JACK_Y as PEDAL_JACK_Y, PEDAL_SIZE, PEDAL_UNITS, Pedal, PedalFinish, PedalKind, PedalKnob, PedalLayout, PedalSwitch,
};

// ---- small tools ---------------------------------------------------------------------------------------------

/// The point at `radius` from `center` at `angle` degrees (0 up, clockwise)
pub fn polar(center: (f32, f32), angle: f32, radius: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (center.0 + radius * a.sin(), center.1 - radius * a.cos())
}

/// A number from 0 to 1 that depends only on `n`: the textures are the same at every draw
pub fn noise(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297a_2d39);
    x ^= x >> 15;
    (x & 0xffff) as f32 / 65535.0
}

pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

/// `color` lighter (`amount` > 0) or darker (< 0), -1 to 1
pub fn shade(color: Rgba, amount: f32) -> Rgba {
    if amount >= 0.0 { mix(color, Rgba::rgb(255, 255, 255), amount) } else { mix(color, Rgba::rgb(0, 0, 0), -amount) }
}

pub(crate) fn with_alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

/// A rectangle filled from `top` to `bottom` (a vertical gradient, one row at a time)
pub fn gradient_rect(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, top: Rgba, bottom: Rgba) {
    let rows = (h * c.scale).ceil().max(1.0) as usize;
    let step = h / rows as f32;
    for k in 0..rows {
        let t = if rows > 1 { k as f32 / (rows - 1) as f32 } else { 0.0 };
        c.fill_rect(x, y + k as f32 * step, w, step + 0.02, mix(top, bottom, t));
    }
}

/// A rectangle with rounded corners
pub fn round_rect(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    c.fill_rect(x + r, y, w - 2.0 * r, h, color);
    c.fill_rect(x, y + r, w, h - 2.0 * r, color);
    let p = Paint::Solid(color);
    for (cx, cy) in [(x + r, y + r), (x + w - r, y + r), (x + r, y + h - r), (x + w - r, y + h - r)] {
        c.fill_circle(cx, cy, r, &p);
    }
}

/// A soft shadow under a round thing
pub fn shadow(c: &mut Canvas, cx: f32, cy: f32, r: f32, strength: f32) {
    for k in 0..5 {
        let grow = k as f32 * 0.9;
        let a = strength * (1.0 - k as f32 / 5.0) / 3.0;
        c.fill_circle(cx + 1.2, cy + 2.0, r + grow, &Paint::Solid(Rgba { r: 0.0, g: 0.0, b: 0.0, a }));
    }
}

// ---- the plate -----------------------------------------------------------------------------------------------

/// How a faceplate's metal is finished
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Finish {
    /// Brushed aluminium: fine horizontal lines
    Brushed,
    /// Anodized: smooth and matte, a faint grain
    Anodized,
    /// Baked enamel: smooth, a soft gloss across the top
    Enamel,
    /// Hammertone paint: a mottled, dimpled look
    Hammertone,
    /// Wrinkle paint: a fine rough texture
    Wrinkle,
    /// Pebbled vinyl covering, the plate's color its tone (silver-grey for amplifier-like gear)
    Tolex,
    /// The plate's color between two walnut end cheeks (the side panels of seventies synthesizers); the cheeks are
    /// [`crate::rackkit::WOOD_CHEEK`] px wide, so keep the controls clear of them
    WoodCheeks,
    /// Diamond plate (tread plate): bright brushed aluminium with raised lozenges in a staggered pattern, each lit on
    /// its upper edge and shaded on its lower (the floors of buses and the skins of road cases). Busy: put legends
    /// on screen-printed panels or riveted plates over it
    DiamondPlate,
}

/// The width of the wooden end cheeks of [`Finish::WoodCheeks`], and the walnut they are of
pub const WOOD_CHEEK: f32 = 16.0;

/// A faceplate: its metal's color and finish
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pub color: u32,
    pub finish: Finish,
}

/// Draws the faceplate over the whole `w`×`h`: its finish, the light from above, its beveled edges
pub fn plate(c: &mut Canvas, w: f32, h: f32, p: Plate) {
    let base = Rgba::hex(p.color);
    gradient_rect(c, 0.0, 0.0, w, h, shade(base, 0.07), shade(base, -0.10));
    let rows = (h * c.scale) as u32;
    match p.finish {
        Finish::Brushed => {
            for k in 0..rows {
                let n = noise(k * 7 + 11);
                let line = if n > 0.5 { Rgba::alpha(255, 255, 255, 255) } else { Rgba::alpha(0, 0, 0, 255) };
                let a = (n - 0.5).abs() * 0.16;
                c.fill_rect(0.0, k as f32 / c.scale, w, 1.0 / c.scale, with_alpha(line, a));
                // a few longer scratches
                if noise(k * 13 + 5) > 0.93 {
                    let x = noise(k * 3 + 1) * w;
                    c.fill_rect(x, k as f32 / c.scale, w * 0.3 * noise(k + 9), 1.0 / c.scale, Rgba::alpha(255, 255, 255, 22));
                }
            }
        }
        Finish::Anodized => {
            for k in 0..rows {
                let a = (noise(k * 5 + 3) - 0.5) * 0.05;
                let line = if a > 0.0 { Rgba::alpha(255, 255, 255, 255) } else { Rgba::alpha(0, 0, 0, 255) };
                c.fill_rect(0.0, k as f32 / c.scale, w, 1.0 / c.scale, with_alpha(line, a.abs()));
            }
        }
        Finish::Enamel => {
            gradient_rect(c, 0.0, 0.0, w, h * 0.45, Rgba::alpha(255, 255, 255, 26), Rgba::alpha(255, 255, 255, 0));
        }
        Finish::Hammertone => {
            // dimples: each a darker pool with a lit rim up left
            let count = (w * h / 34.0) as u32;
            for k in 0..count {
                let (x, y) = (noise(k * 2 + 1) * w, noise(k * 2 + 2) * h);
                let r = 1.8 + noise(k + 77) * 3.0;
                c.fill_circle(x, y, r, &Paint::Solid(Rgba::alpha(0, 0, 0, 11)));
                c.fill_circle(x - r * 0.3, y - r * 0.35, r * 0.6, &Paint::Solid(Rgba::alpha(255, 255, 255, 9)));
            }
        }
        Finish::Wrinkle => {
            let count = (w * h / 5.0) as u32;
            for k in 0..count {
                let (x, y) = (noise(k * 2 + 1) * w, noise(k * 2 + 2) * h);
                let light = noise(k + 91) > 0.55;
                let tone = if light { Rgba::alpha(255, 255, 255, 20) } else { Rgba::alpha(0, 0, 0, 34) };
                c.fill_circle(x, y, 0.55 + noise(k + 5) * 0.5, &Paint::Solid(tone));
            }
        }
        Finish::Tolex => crate::rackkit_extra::tolex(c, 0.0, 0.0, w, h, p.color),
        Finish::WoodCheeks => crate::rackkit_extra::wood_cheeks(c, w, h, WOOD_CHEEK, 0x74482a),
        Finish::DiamondPlate => crate::rackkit_extra::diamond_plate(c, 0.0, 0.0, w, h, p.color),
    }
    // The edges: light on the top and the left, shadow on the bottom and the right
    c.fill_rect(0.0, 0.0, w, 1.0, Rgba::alpha(255, 255, 255, 70));
    c.fill_rect(0.0, 0.0, 1.0, h, Rgba::alpha(255, 255, 255, 36));
    c.fill_rect(0.0, h - 1.0, w, 1.0, Rgba::alpha(0, 0, 0, 120));
    c.fill_rect(w - 1.0, 0.0, 1.0, h, Rgba::alpha(0, 0, 0, 80));
}

/// A screw head at `(x, y)`: `slot` degrees is its slot's angle (give each one its own)
pub fn screw(c: &mut Canvas, x: f32, y: f32, r: f32, slot: f32) {
    c.fill_circle(x + 0.5, y + 0.8, r + 0.6, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    c.fill_circle(
        x,
        y,
        r,
        &Paint::Radial {
            cx: x - r * 0.4,
            cy: y - r * 0.5,
            radius: r * 1.8,
            stops: vec![(0.0, Rgba::rgb(236, 238, 240)), (0.5, Rgba::rgb(150, 154, 158)), (1.0, Rgba::rgb(70, 73, 77))],
        },
    );
    let (p, q) = (polar((x, y), slot, r * 0.8), polar((x, y), slot + 180.0, r * 0.8));
    c.line(p, q, (r * 0.32).max(0.8), Cap::Flat, &Paint::Solid(Rgba::rgb(30, 31, 33)));
}

/// A recessed window in the plate (a display's, a meter's): dark inside, its upper edge in shadow
pub fn window(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, inside: u32) {
    round_rect(c, x - 1.5, y - 1.5, w + 3.0, h + 3.0, r + 1.5, Rgba::alpha(0, 0, 0, 150));
    round_rect(c, x - 0.6, y + 0.4, w + 1.2, h + 1.0, r + 0.6, Rgba::alpha(255, 255, 255, 46));
    round_rect(c, x, y, w, h, r, Rgba::hex(inside));
    gradient_rect(c, x + r, y, w - 2.0 * r, (h * 0.3).min(7.0), Rgba::alpha(0, 0, 0, 110), Rgba::alpha(0, 0, 0, 0));
}

/// A row of ventilation slots
pub fn vent(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, slots: u32) {
    let pitch = w / slots.max(1) as f32;
    for k in 0..slots {
        let sx = x + k as f32 * pitch + pitch * 0.25;
        round_rect(c, sx, y, pitch * 0.5, h, pitch * 0.25, Rgba::alpha(0, 0, 0, 215));
        c.fill_rect(sx + pitch * 0.5, y + 1.0, 0.7, h - 2.0, Rgba::alpha(255, 255, 255, 40));
    }
}

/// A printed line (a frame around a group of controls, an underline)
pub fn rule(c: &mut Canvas, a: (f32, f32), b: (f32, f32), width: f32, color: u32) {
    c.line(a, b, width, Cap::Flat, &Paint::Solid(Rgba::hex(color)));
}

// ---- the silk screen: a stroke font ----------------------------------------------------------------------------

type Stroke = &'static [(i8, i8)];

const O: Stroke = &[(1, 0), (3, 0), (4, 1), (4, 5), (3, 6), (1, 6), (0, 5), (0, 1), (1, 0)];
const P: Stroke = &[(0, 6), (0, 0), (3, 0), (4, 1), (4, 2), (3, 3), (0, 3)];

/// A character's strokes on a grid 4 wide (its second number) and 6 high, the baseline at 6
/// The marks of the accented capitals of Portuguese (above the cap, or under it for the cedilla), in the cell's units
const ACUTE: Stroke = &[(1, -1), (3, -3)];
const GRAVE: Stroke = &[(1, -3), (3, -1)];
const CIRCUMFLEX: Stroke = &[(1, -1), (2, -3), (3, -1)];
const TILDE: Stroke = &[(0, -2), (1, -3), (2, -2), (3, -3), (4, -2)];
const CEDILLA: Stroke = &[(2, 6), (2, 7), (1, 7), (0, 7)];

/// A letter of the stroke font as its base letter (capital, ASCII) and its mark: an accented capital of Portuguese is
/// its letter with the mark drawn over it, so a legend keeps its accents. Any other character is its own capital
fn decompose(ch: char) -> (char, &'static [Stroke]) {
    let up = ch.to_uppercase().next().unwrap_or(ch);
    match up {
        'Á' => ('A', &[ACUTE]),
        'À' => ('A', &[GRAVE]),
        'Â' => ('A', &[CIRCUMFLEX]),
        'Ã' => ('A', &[TILDE]),
        'É' => ('E', &[ACUTE]),
        'Ê' => ('E', &[CIRCUMFLEX]),
        'Í' => ('I', &[ACUTE]),
        'Ó' => ('O', &[ACUTE]),
        'Ô' => ('O', &[CIRCUMFLEX]),
        'Õ' => ('O', &[TILDE]),
        'Ú' => ('U', &[ACUTE]),
        'Ç' => ('C', &[CEDILLA]),
        _ => (up, &[]),
    }
}

fn glyph(ch: char) -> (&'static [Stroke], f32) {
    let wide = |s: &'static [Stroke]| (s, 4.0);
    match decompose(ch).0.to_ascii_uppercase() {
        'A' => wide(&[&[(0, 6), (0, 2), (2, 0), (4, 2), (4, 6)], &[(0, 4), (4, 4)]]),
        'B' => wide(&[&[(0, 0), (0, 6), (3, 6), (4, 5), (4, 4), (3, 3), (0, 3)], &[(0, 0), (3, 0), (4, 1), (4, 2), (3, 3)]]),
        'C' => wide(&[&[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5)]]),
        'D' => wide(&[&[(0, 0), (0, 6), (2, 6), (4, 4), (4, 2), (2, 0), (0, 0)]]),
        'E' => wide(&[&[(4, 0), (0, 0), (0, 6), (4, 6)], &[(0, 3), (3, 3)]]),
        'F' => wide(&[&[(4, 0), (0, 0), (0, 6)], &[(0, 3), (3, 3)]]),
        'G' => wide(&[&[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3), (2, 3)]]),
        'H' => wide(&[&[(0, 0), (0, 6)], &[(4, 0), (4, 6)], &[(0, 3), (4, 3)]]),
        'I' => (&[&[(1, 0), (1, 6)]], 2.0),
        'J' => wide(&[&[(4, 0), (4, 5), (3, 6), (1, 6), (0, 5)]]),
        'K' => wide(&[&[(0, 0), (0, 6)], &[(4, 0), (0, 3), (4, 6)]]),
        'L' => wide(&[&[(0, 0), (0, 6), (4, 6)]]),
        'M' => wide(&[&[(0, 6), (0, 0), (2, 3), (4, 0), (4, 6)]]),
        'N' => wide(&[&[(0, 6), (0, 0), (4, 6), (4, 0)]]),
        'O' | '0' => wide(&[O]),
        'P' => wide(&[P]),
        'Q' => wide(&[O, &[(2, 4), (4, 6)]]),
        'R' => wide(&[P, &[(2, 3), (4, 6)]]),
        'S' => wide(&[&[(4, 1), (3, 0), (1, 0), (0, 1), (0, 2), (1, 3), (3, 3), (4, 4), (4, 5), (3, 6), (1, 6), (0, 5)]]),
        'T' => wide(&[&[(0, 0), (4, 0)], &[(2, 0), (2, 6)]]),
        'U' => wide(&[&[(0, 0), (0, 5), (1, 6), (3, 6), (4, 5), (4, 0)]]),
        'V' => wide(&[&[(0, 0), (2, 6), (4, 0)]]),
        'W' => wide(&[&[(0, 0), (1, 6), (2, 3), (3, 6), (4, 0)]]),
        'X' => wide(&[&[(0, 0), (4, 6)], &[(4, 0), (0, 6)]]),
        'Y' => wide(&[&[(0, 0), (2, 3), (4, 0)], &[(2, 3), (2, 6)]]),
        'Z' => wide(&[&[(0, 0), (4, 0), (0, 6), (4, 6)]]),
        '1' => (&[&[(0, 1), (1, 0), (1, 6)]], 2.0),
        '2' => wide(&[&[(0, 1), (1, 0), (3, 0), (4, 1), (4, 2), (0, 6), (4, 6)]]),
        '3' => wide(&[&[(0, 1), (1, 0), (3, 0), (4, 1), (4, 2), (3, 3), (4, 4), (4, 5), (3, 6), (1, 6), (0, 5)], &[(2, 3), (3, 3)]]),
        '4' => wide(&[&[(3, 6), (3, 0), (0, 4), (4, 4)]]),
        '5' => wide(&[&[(4, 0), (0, 0), (0, 3), (3, 3), (4, 4), (4, 5), (3, 6), (1, 6), (0, 5)]]),
        '6' => wide(&[&[(3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 4), (3, 3), (0, 3)]]),
        '7' => wide(&[&[(0, 0), (4, 0), (2, 6)]]),
        '8' => wide(&[&[
            (1, 3),
            (0, 2),
            (0, 1),
            (1, 0),
            (3, 0),
            (4, 1),
            (4, 2),
            (3, 3),
            (1, 3),
            (0, 4),
            (0, 5),
            (1, 6),
            (3, 6),
            (4, 5),
            (4, 4),
            (3, 3),
        ]]),
        '9' => wide(&[&[(1, 6), (3, 6), (4, 5), (4, 1), (3, 0), (1, 0), (0, 1), (0, 2), (1, 3), (4, 3)]]),
        '-' => wide(&[&[(1, 3), (3, 3)]]),
        '∞' => wide(&[&[(0, 3), (1, 1), (2, 3), (3, 5), (4, 3), (3, 1), (2, 3), (1, 5), (0, 3)]]),
        '+' => wide(&[&[(0, 3), (4, 3)], &[(2, 1), (2, 5)]]),
        '=' => wide(&[&[(0, 2), (4, 2)], &[(0, 4), (4, 4)]]),
        '/' => wide(&[&[(4, 0), (0, 6)]]),
        '<' => wide(&[&[(4, 0), (0, 3), (4, 6)]]),
        '>' => wide(&[&[(0, 0), (4, 3), (0, 6)]]),
        '%' => wide(&[&[(0, 6), (4, 0)], &[(0, 0), (1, 0), (1, 1), (0, 1), (0, 0)], &[(3, 5), (4, 5), (4, 6), (3, 6), (3, 5)]]),
        '#' => wide(&[&[(1, 0), (1, 6)], &[(3, 0), (3, 6)], &[(0, 2), (4, 2)], &[(0, 4), (4, 4)]]),
        '&' => wide(&[&[(4, 6), (1, 2), (1, 1), (2, 0), (3, 1), (0, 4), (0, 5), (1, 6), (2, 6), (4, 4)]]),
        '.' => (&[&[(1, 6), (1, 6)]], 2.0),
        ',' => (&[&[(1, 6), (0, 7)]], 2.0),
        ':' => (&[&[(1, 2), (1, 2)], &[(1, 5), (1, 5)]], 2.0),
        '\'' => (&[&[(1, 0), (1, 1)]], 2.0),
        '(' => (&[&[(2, 0), (1, 1), (1, 5), (2, 6)]], 2.0),
        ')' => (&[&[(0, 0), (1, 1), (1, 5), (0, 6)]], 2.0),
        '°' => (&[&[(0, 0), (1, 0), (1, 1), (0, 1), (0, 0)]], 2.0),
        ' ' => (&[], 2.4),
        _ => (&[], 4.0),
    }
}

/// A character's strokes and width in the stroke font (for the dot-matrix display's dots)
pub(crate) fn glyph_of(ch: char) -> (&'static [Stroke], f32) {
    glyph(ch)
}

/// [`text`] in a pen of the caller's width and color
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_with_pen(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: Rgba, align: Align, pen: f32) {
    text_in(c, x, y, s, size, color, align, pen);
}

/// Where a text sits against its `x`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The width of `s` at capital height `size`
pub fn text_width(s: &str, size: f32) -> f32 {
    let u = size / 6.0;
    let n = s.chars().count() as f32;
    s.chars().map(|ch| glyph(ch).1 * u).sum::<f32>() + (n - 1.0).max(0.0) * u * 1.7
}

/// A silk-screened legend: `s` with capitals `size` pixels high, its top at `y` (capitals only: lower case letters are
/// drawn as capitals, as on most gear)
pub fn text(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: u32, align: Align) {
    text_in(c, x, y, s, size, Rgba::hex(color), align, (size * 0.14).max(0.75));
}

/// [`text`] in bold (a brand, a model's name)
pub fn text_bold(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: u32, align: Align) {
    text_in(c, x, y, s, size, Rgba::hex(color), align, (size * 0.24).max(1.1));
}

/// What lies under a legend: its mean colour, and how much the plate's texture varies there (the standard deviation
/// of the luminance); `None` where nothing opaque is painted yet
fn ground_under(c: &Canvas, x: f32, y: f32, w: f32, h: f32) -> Option<(Rgba, f32)> {
    let s = c.scale;
    let (x0, x1) = (((x * s).floor().max(0.0)) as usize, ((((x + w) * s).ceil()) as usize).min(c.width));
    let (y0, y1) = (((y * s).floor().max(0.0)) as usize, ((((y + h) * s).ceil()) as usize).min(c.height));
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let (mut n, mut sum, mut sq) = (0.0f32, [0.0f32; 3], 0.0f32);
    for py in (y0..y1).step_by(1) {
        for px in (x0..x1).step_by(1) {
            let p = c.pixel(px, py);
            if p[3] < 0.98 {
                continue;
            }
            let l = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            n += 1.0;
            sum[0] += p[0];
            sum[1] += p[1];
            sum[2] += p[2];
            sq += l * l;
        }
    }
    if n < 4.0 {
        return None;
    }
    let mean = Rgba { r: sum[0] / n, g: sum[1] / n, b: sum[2] / n, a: 1.0 };
    let l = 0.2126 * mean.r + 0.7152 * mean.g + 0.0722 * mean.b;
    Some((mean, (sq / n - l * l).max(0.0).sqrt()))
}

/// The relative luminance of a colour (sRGB)
fn luminance(c: Rgba) -> f32 {
    let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// The least contrast (ratio of luminances) a legend keeps against what it is printed on
const LEGEND_CONTRAST: f32 = 4.2;
/// The smallest capital height of a legend, in logical pixels
const LEGEND_MIN: f32 = 3.6;
/// How much the luminance under a legend must vary (the plate's texture) for it to get a halo
const TEXTURE_VARIATION: f32 = 0.03;

#[allow(clippy::too_many_arguments)]
fn text_in(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: Rgba, align: Align, pen: f32) {
    let size0 = size;
    let size = size.max(LEGEND_MIN);
    let pen = if size > size0 { pen.max((size * 0.14).max(0.75)) } else { pen };
    let u = size / 6.0;
    let mut at = match align {
        Align::Left => x,
        Align::Center => x - text_width(s, size) / 2.0,
        Align::Right => x - text_width(s, size),
    };
    let mut color = color;
    let mut halo = None;
    if size <= 9.0 {
        let tw = text_width(s, size);
        if let Some((ground, spread)) = ground_under(c, at - 1.0, y - 1.0, tw + 2.0, size + 2.0) {
            let (lg, lt) = (luminance(ground), luminance(color));
            let (hi, lo) = if lt > lg { (lt, lg) } else { (lg, lt) };
            if (hi + 0.05) / (lo + 0.05) < LEGEND_CONTRAST {
                // too faint against the plate: pushed away from it until it reads
                let to = if lt > lg || lg < 0.18 { Rgba::rgb(255, 255, 255) } else { Rgba::rgb(0, 0, 0) };
                for k in 1..=20 {
                    let cand = mix(color, to, k as f32 / 20.0);
                    let lc = luminance(cand);
                    let (hi, lo) = if lc > lg { (lc, lg) } else { (lg, lc) };
                    color = cand;
                    if (hi + 0.05) / (lo + 0.05) >= LEGEND_CONTRAST {
                        break;
                    }
                }
            }
            if spread > TEXTURE_VARIATION {
                halo = Some(with_alpha(ground, 0.72));
            }
        }
    }
    let start = at;
    let passes: &[(Rgba, f32)] = &[(halo.unwrap_or(color), pen + 1.3), (color, pen)];
    for (k, &(col, width)) in passes.iter().enumerate() {
        if k == 0 && halo.is_none() {
            continue;
        }
        at = start;
        let paint = Paint::Solid(col);
        for ch in s.chars() {
            let (strokes, w) = glyph(ch);
            let marks = decompose(ch).1;
            for stroke in strokes.iter().chain(marks) {
                if stroke.len() == 1 || (stroke.len() == 2 && stroke[0] == stroke[1]) {
                    c.fill_circle(at + f32::from(stroke[0].0) * u, y + f32::from(stroke[0].1) * u, width * 0.62, &paint);
                    continue;
                }
                for pair in stroke.windows(2) {
                    let a = (at + f32::from(pair[0].0) * u, y + f32::from(pair[0].1) * u);
                    let b = (at + f32::from(pair[1].0) * u, y + f32::from(pair[1].1) * u);
                    c.line(a, b, width, Cap::Round, &paint);
                }
            }
            at += w * u + u * 1.7;
        }
    }
}

/// The scale around a knob at `center`: `ticks` marks from the knob's minimum to its maximum (-135 to +135 degrees)
/// at `radius`, each `len` long, the first and the last longer
pub fn scale(c: &mut Canvas, center: (f32, f32), radius: f32, ticks: u32, len: f32, color: u32) {
    let paint = Paint::Solid(Rgba::hex(color));
    for k in 0..ticks {
        let t = if ticks > 1 { k as f32 / (ticks - 1) as f32 } else { 0.5 };
        let angle = -135.0 + 270.0 * t;
        let long = k == 0 || k + 1 == ticks || (ticks % 2 == 1 && k == ticks / 2);
        let l = if long { len * 1.5 } else { len };
        c.line(polar(center, angle, radius), polar(center, angle, radius + l), 0.9, Cap::Flat, &paint);
    }
}

/// Numbers (or words) around a knob at `center`, spread from its minimum to its maximum at `radius`
pub fn scale_labels(c: &mut Canvas, center: (f32, f32), radius: f32, labels: &[&str], size: f32, color: u32) {
    let n = labels.len();
    for (k, label) in labels.iter().enumerate() {
        let t = if n > 1 { k as f32 / (n - 1) as f32 } else { 0.5 };
        let p = polar(center, -135.0 + 270.0 * t, radius);
        text(c, p.0, p.1 - size / 2.0, label, size, color, Align::Center);
    }
}

// ---- knobs -----------------------------------------------------------------------------------------------------

/// The kinds of knob the kit draws
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KnobKind {
    /// A pointer ("chicken head") knob: a bakelite wedge, its tip the pointer
    Pointer,
    /// A machined aluminium knob with a knurled edge and a pointer line (hi-fi and mastering gear)
    Fluted,
    /// A round plastic knob with a skirt and an indicator line (the pedal and console classic)
    Skirted,
    /// A colored cap over a dark body (console channel strips)
    Capped,
    /// A flat, low encoder knob with a dot (digital gear)
    Encoder,
    /// A big bakelite dial with a domed cap and a flanged skirt (broadcast gear of the fifties)
    Dial,
    /// A black molded knob with deep coarse ribs around a flat matte top (the instrument knob of handmade gear)
    Ribbed,
    /// A chicken head: a round hub with a long beak in front and a blunt tail behind
    ChickenHead,
    /// A sixties bakelite knob: a skirt printed with 0 to 10, a domed cap, a brass or aluminium insert (the mark)
    Bakelite,
    /// A seventies British console's big knob: a deep knurled grey skirt under a flat colored cap, a white line
    ConsoleCap,
    /// A seventies Japanese hi-fi knob: spun silver aluminium, a diamond-knurled cylinder, a black line
    Knurled,
    /// An eighties soft-touch knob: matte rubberised body, a stippled grain, a light dot
    SoftTouch,
    /// An eighties-nineties digital rack's knob: a grey plastic cap with a thin line on a pressed-ring collar
    RackCap,
    /// A fifties-sixties tube gear's black knob on a skirt that draws out into a white pointer
    TubeSkirt,
    /// A big transparent smoked jog wheel with finger dimples and a lit mark (nineties digital gear)
    Jog,
    /// A small trimmer knob: a metal collet under a colored domed cap with a screwdriver slot (seventies studio gear)
    Collet,
    /// A rotary switch's handle with its detents (`RackKnob::steps`) printed around it in the mark's color
    Stepped,
    /// A pedal's small black knob: a skirt and a flat-topped cylinder with a pointer line (1900H-like)
    Davies,
    /// A compact pedal's black knob with a ring of spun silver round the top and a mark on the black
    SilverRing,
    /// A small-box pedal's black knurled knob with a long white line across its flat top
    WhiteLine,
}

/// A knob of the kit: its kind, its diameter in pixels, its body's color and its mark's
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RackKnob {
    pub kind: KnobKind,
    pub d: u8,
    pub body: u32,
    pub mark: u32,
    /// The detents of a [`KnobKind::Stepped`] knob (the others ignore it)
    pub steps: u8,
}

impl RackKnob {
    pub const fn new(kind: KnobKind, d: u8, body: u32, mark: u32) -> RackKnob {
        RackKnob { kind, d, body, mark, steps: 0 }
    }

    /// The same knob with `n` detents printed round it (a [`KnobKind::Stepped`] one)
    pub const fn steps(self, n: u8) -> RackKnob {
        RackKnob { steps: n, ..self }
    }

    /// The knob's box (it is centered in it, with room for its shadow)
    pub fn size(self) -> (f32, f32) {
        let s = f32::from(self.d) + 10.0;
        (s, s)
    }
}

pub(crate) fn dome(center: (f32, f32), r: f32, color: Rgba, gloss: f32) -> Paint {
    Paint::Radial {
        cx: center.0 - r * 0.38,
        cy: center.1 - r * 0.48,
        radius: r * 1.7,
        stops: vec![(0.0, shade(color, gloss)), (0.4, color), (1.0, shade(color, -0.55))],
    }
}

/// Draws a knob of the kit at `angle` degrees of its travel (-135 at the minimum, +135 at the maximum) in a canvas of
/// its [`RackKnob::size`]
pub fn draw_knob(c: &mut Canvas, k: RackKnob, angle: i32, enabled: bool) {
    let (w, h) = k.size();
    let center = (w / 2.0, h / 2.0);
    let (cx, cy) = center;
    let r = f32::from(k.d) / 2.0;
    let angle = angle as f32;
    let body = Rgba::hex(k.body);
    let mark = if enabled { Rgba::hex(k.mark) } else { with_alpha(Rgba::hex(k.mark), 0.5) };
    shadow(c, cx, cy, r, 0.85);
    match k.kind {
        KnobKind::Pointer => {
            // a round base, then the wedge that turns
            c.fill_circle(cx, cy, r * 0.62, &dome(center, r * 0.62, body, 0.35));
            let tip = polar(center, angle, r);
            let (l, rr) = (polar(center, angle + 90.0, r * 0.36), polar(center, angle - 90.0, r * 0.36));
            let (bl, br) = (polar(l, angle + 180.0, r * 0.62), polar(rr, angle + 180.0, r * 0.62));
            let (tl, tr) = (polar(tip, angle + 90.0, r * 0.1), polar(tip, angle - 90.0, r * 0.1));
            c.fill_polygon(&[bl, l, tl, tr, rr, br], &Paint::Solid(shade(body, -0.15)));
            // its ridge catches the light
            let (rl, rt) = (polar(center, angle + 180.0, r * 0.5), polar(center, angle, r * 0.92));
            c.line(rl, rt, r * 0.26, Cap::Round, &dome(center, r, body, 0.4));
            c.line(polar(center, angle, r * 0.25), polar(center, angle, r * 0.95), 1.3, Cap::Round, &Paint::Solid(mark));
        }
        KnobKind::Fluted => {
            c.fill_circle(cx, cy, r, &Paint::Solid(shade(body, -0.5)));
            // the knurled edge
            let flutes = (r * 2.2) as i32;
            for i in 0..flutes {
                let a = angle + i as f32 * 360.0 / flutes as f32;
                let lit = (((a - 315.0).to_radians().cos() + 1.0) / 2.0).powf(2.0);
                let tone = mix(shade(body, -0.35), shade(body, 0.6), lit);
                c.line(polar(center, a, r * 0.8), polar(center, a, r - 0.4), 1.1, Cap::Flat, &Paint::Solid(tone));
            }
            // the turned face: rings of light
            c.fill_circle(cx, cy, r * 0.8, &dome(center, r * 0.8, body, 0.55));
            for ring in 1..4 {
                let rr = r * 0.8 * ring as f32 / 4.0;
                c.arc(cx - rr, cy - rr, 2.0 * rr, 100.0, 70.0, 0.6, Cap::Flat, Rgba::alpha(255, 255, 255, 50));
            }
            c.line(polar(center, angle, r * 0.3), polar(center, angle, r * 0.78), 1.6, Cap::Flat, &Paint::Solid(mark));
        }
        KnobKind::Skirted => {
            c.fill_circle(cx, cy, r, &dome(center, r, shade(body, -0.1), 0.25));
            c.arc(cx - r + 0.5, cy - r + 0.5, 2.0 * r - 1.0, 95.0, 80.0, 0.9, Cap::Round, Rgba::alpha(255, 255, 255, 46));
            let top = r * 0.68;
            c.fill_circle(cx, cy, top + 0.7, &Paint::Solid(shade(body, -0.6)));
            c.fill_circle(cx, cy, top, &dome(center, top, body, 0.4));
            // grip lines on the top's side
            for i in 0..18 {
                let a = angle + i as f32 * 20.0;
                c.line(polar(center, a, top * 0.82), polar(center, a, top), 0.6, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 80)));
            }
            c.line(polar(center, angle, top * 0.2), polar(center, angle, r - 1.0), 1.8, Cap::Round, &Paint::Solid(mark));
        }
        KnobKind::Capped => {
            // a dark body, its colored cap on top
            let dark = Rgba::rgb(38, 39, 42);
            c.fill_circle(cx, cy, r, &dome(center, r, dark, 0.3));
            for i in 0..28 {
                let a = angle + i as f32 * 360.0 / 28.0;
                c.line(polar(center, a, r * 0.84), polar(center, a, r - 0.3), 0.7, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
            }
            let cap = r * 0.78;
            c.fill_circle(cx, cy, cap + 0.6, &Paint::Solid(Rgba::alpha(0, 0, 0, 150)));
            c.fill_circle(cx, cy, cap, &dome(center, cap, body, 0.45));
            c.line(polar(center, angle, cap * 0.15), polar(center, angle, r - 0.6), 1.7, Cap::Flat, &Paint::Solid(mark));
        }
        KnobKind::Ribbed => {
            // the ribs: wide teeth standing out of the body, each lit by where it faces
            let core = r * 0.84;
            c.fill_circle(cx, cy, core, &Paint::Solid(shade(body, -0.55)));
            let ribs = 16;
            for i in 0..ribs {
                let a = angle + (i as f32 + 0.5) * 360.0 / ribs as f32;
                let lit = (((a - 315.0).to_radians().cos() + 1.0) / 2.0).powf(2.2);
                let tone = mix(shade(body, -0.25), shade(body, 0.55), lit);
                let width = core * std::f32::consts::TAU / ribs as f32 * 0.58;
                c.line(polar(center, a, core * 0.86), polar(center, a, r - 0.6), width, Cap::Round, &Paint::Solid(tone));
            }
            // the flat top: matte, a soft sheen up left, a thin edge
            let top = r * 0.72;
            c.fill_circle(cx, cy, top + 0.8, &Paint::Solid(shade(body, -0.7)));
            c.fill_circle(cx, cy, top, &dome(center, top, body, 0.22));
            c.arc(cx - top + 0.8, cy - top + 0.8, 2.0 * top - 1.6, 100.0, 70.0, 0.7, Cap::Round, Rgba::alpha(255, 255, 255, 34));
            // the pointer: a line molded in the top, running out over a rib
            c.line(polar(center, angle, top * 0.35), polar(center, angle, r - 0.8), 1.5, Cap::Round, &Paint::Solid(mark));
        }
        KnobKind::ChickenHead => {
            let side = |a: f32, d: f32| polar(center, angle + a, r * d);
            // the body: the beak's tip, its shoulders, the hub's flanks, the blunt tail
            let outline = [
                side(0.0, 1.0),
                side(9.0, 0.78),
                side(42.0, 0.5),
                side(90.0, 0.5),
                side(140.0, 0.6),
                side(163.0, 0.78),
                side(180.0, 0.8),
                side(197.0, 0.78),
                side(220.0, 0.6),
                side(270.0, 0.5),
                side(318.0, 0.5),
                side(351.0, 0.78),
            ];
            c.fill_polygon(&outline, &Paint::Solid(shade(body, -0.35)));
            c.fill_circle(cx, cy, r * 0.5, &dome(center, r * 0.5, body, 0.3));
            // the ridge along its back catches the light, from the tail to the beak
            c.line(side(180.0, 0.7), side(0.0, 0.9), r * 0.3, Cap::Round, &dome(center, r, body, 0.5));
            c.line(side(180.0, 0.55), side(0.0, 0.8), r * 0.08, Cap::Round, &Paint::Solid(Rgba::alpha(255, 255, 255, 40)));
            // the set screw's hole and the white line at the beak
            c.fill_circle(cx, cy, r * 0.1, &Paint::Solid(shade(body, -0.8)));
            c.line(side(0.0, 0.55), side(0.0, 0.96), 1.4, Cap::Round, &Paint::Solid(mark));
        }
        KnobKind::Encoder => {
            c.fill_circle(cx, cy, r, &Paint::Solid(shade(body, -0.45)));
            c.fill_circle(cx, cy, r - 1.0, &dome(center, r - 1.0, body, 0.16));
            c.arc(cx - r + 1.5, cy - r + 1.5, 2.0 * r - 3.0, 100.0, 70.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 30));
            let dot = polar(center, angle, r * 0.62);
            c.fill_circle(dot.0, dot.1, (r * 0.13).max(1.2), &Paint::Solid(mark));
        }
        KnobKind::Dial => {
            // the flanged skirt
            c.fill_circle(cx, cy, r, &dome(center, r, shade(body, -0.2), 0.3));
            c.arc(cx - r + 0.6, cy - r + 0.6, 2.0 * r - 1.2, 95.0, 80.0, 1.0, Cap::Round, Rgba::alpha(255, 255, 255, 45));
            for i in 0..24 {
                let a = angle + i as f32 * 15.0;
                c.line(polar(center, a, r * 0.66), polar(center, a, r - 1.0), 0.6, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
            }
            let cap = r * 0.6;
            c.fill_circle(cx, cy, cap + 0.8, &Paint::Solid(shade(body, -0.7)));
            c.fill_circle(cx, cy, cap, &dome(center, cap, body, 0.5));
            c.arc(cx - cap * 0.75, cy - cap * 0.8, cap * 1.2, 100.0, 60.0, 1.4, Cap::Round, Rgba::alpha(255, 255, 255, 64));
            c.line(polar(center, angle, cap * 0.25), polar(center, angle, r - 0.8), 2.0, Cap::Round, &Paint::Solid(mark));
        }
        _ => crate::rackkit_extra::knob(c, k, center, r, angle, body, mark),
    }
}

/// A knob of the kit on parameter `param`, its centre at `(x, y)`. `step` is the wheel's step in the parameter's unit
pub fn knob(param: &'static str, x: f32, y: f32, k: RackKnob, step: f64, name: &'static str, unit: &'static str) -> Control {
    let (w, h) = k.size();
    panel_knob(param, x - w / 2.0, y - h / 2.0, KnobStyle::Rack(k), step, name, name, unit)
}

// ---- lights ----------------------------------------------------------------------------------------------------

/// A small LED at `(x, y)`: lit (`level` 1) with its glow, or dark (0)
pub fn led(c: &mut Canvas, x: f32, y: f32, r: f32, color: u32, level: f32) {
    let on = Rgba::hex(color);
    let level = level.clamp(0.0, 1.0);
    c.fill_circle(x, y, r + 1.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 170)));
    if level > 0.02 {
        for k in 0..4 {
            c.fill_circle(x, y, r + 1.5 + k as f32 * 1.4, &Paint::Solid(with_alpha(on, 0.10 * level * (1.0 - k as f32 / 4.0))));
        }
    }
    let body = mix(shade(on, -0.78), on, level);
    c.fill_circle(
        x,
        y,
        r,
        &Paint::Radial {
            cx: x - r * 0.3,
            cy: y - r * 0.35,
            radius: r * 1.5,
            stops: vec![(0.0, shade(body, 0.25 + 0.5 * level)), (0.6, body), (1.0, shade(body, -0.4))],
        },
    );
    c.fill_circle(x - r * 0.3, y - r * 0.35, r * 0.25, &Paint::Solid(Rgba::alpha(255, 255, 255, 150)));
}

/// A jewel pilot lamp in its chrome bezel (old tube gear)
pub fn jewel(c: &mut Canvas, x: f32, y: f32, r: f32, color: u32, level: f32) {
    c.fill_circle(x + 0.6, y + 1.0, r + 2.4, &Paint::Solid(Rgba::alpha(0, 0, 0, 100)));
    c.fill_circle(
        x,
        y,
        r + 2.0,
        &Paint::Radial {
            cx: x - r * 0.5,
            cy: y - r * 0.6,
            radius: r * 2.6,
            stops: vec![(0.0, Rgba::rgb(245, 246, 247)), (0.5, Rgba::rgb(150, 154, 158)), (1.0, Rgba::rgb(60, 62, 66))],
        },
    );
    led(c, x, y, r, color, level);
    // the jewel's facets
    for k in 0..8 {
        let a = k as f32 * 45.0;
        c.line((x, y), polar((x, y), a, r * 0.95), 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 34)));
    }
}

/// A column or a row of LED segments showing `level` (0 to 1): green, then yellow from `yellow`, then red from `red`
#[allow(clippy::too_many_arguments)]
pub fn led_bar(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, segments: u32, level: f32, yellow: f32, red: f32) {
    let vertical = h > w;
    let n = segments.max(1);
    let lit = (level.clamp(0.0, 1.0) * n as f32).round() as u32;
    for k in 0..n {
        let t = (k as f32 + 0.5) / n as f32;
        let color = if t >= red {
            Rgba::rgb(255, 58, 44)
        } else if t >= yellow {
            Rgba::rgb(255, 196, 40)
        } else {
            Rgba::rgb(56, 224, 112)
        };
        let on = k < lit;
        let tone = if on { color } else { shade(color, -0.82) };
        let (sx, sy, sw, sh) = if vertical {
            let pitch = h / n as f32;
            (x, y + h - (k + 1) as f32 * pitch + pitch * 0.15, w, pitch * 0.7)
        } else {
            let pitch = w / n as f32;
            (x + k as f32 * pitch + pitch * 0.15, y, pitch * 0.7, h)
        };
        if on {
            round_rect(c, sx - 1.0, sy - 1.0, sw + 2.0, sh + 2.0, 1.5, with_alpha(color, 0.16));
        }
        round_rect(c, sx, sy, sw, sh, 0.8, tone);
    }
}

// ---- meters ----------------------------------------------------------------------------------------------------

/// A moving-coil meter's face in the rectangle: its paper, its arc with the red zone, its needle at `deflection`
/// (0 to 1 of the scale; give it [`crate::analogwidgets::vu_ballistics`] of the live frames for a real movement),
/// lit from behind by `lamp` (0 dark to 1)
#[allow(clippy::too_many_arguments)]
pub fn vu(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, deflection: f32, paper: u32, legend: &str, lamp: f32) {
    let face = Rgba::hex(paper);
    gradient_rect(c, x, y, w, h, shade(face, 0.10 * lamp), shade(face, -0.22));
    // the lamp behind the paper: a warm pool of light at the bottom
    for k in 0..6 {
        let rr = w * (0.18 + k as f32 * 0.07);
        c.fill_circle(x + w / 2.0, y + h * 0.95, rr, &Paint::Solid(Rgba::alpha(255, 206, 120, (16.0 * lamp) as u8)));
    }
    let pivot = (x + w / 2.0, y + h * 1.18);
    let radius = h * 0.98;
    let span = (w * 0.42 / radius).asin().to_degrees().min(48.0);
    let ink = Rgba::rgb(26, 24, 20);
    let red = Rgba::rgb(190, 34, 26);
    // the arc: black up to 0 VU (71 % of the way), red after it
    let zero = 0.71;
    let arc_d = 2.0 * radius;
    let (ax, ay) = (pivot.0 - radius, pivot.1 - radius);
    c.arc(ax, ay, arc_d, 90.0 + span, -2.0 * span * zero, 1.1, Cap::Flat, ink);
    c.arc(ax, ay, arc_d, 90.0 + span - 2.0 * span * zero, -2.0 * span * (1.0 - zero), 2.6, Cap::Flat, red);
    // a VU's marks: where each reading falls on a scale that is linear in voltage (0 VU at 71 %)
    let marks: [(f32, &str); 11] = [
        (-20.0, "20"),
        (-10.0, "10"),
        (-7.0, "7"),
        (-5.0, "5"),
        (-3.0, "3"),
        (-2.0, "2"),
        (-1.0, "1"),
        (0.0, "0"),
        (1.0, "1"),
        (2.0, "2"),
        (3.0, "3"),
    ];
    let small = (h * 0.075).clamp(3.0, 7.0);
    for (db, label) in marks {
        let t = 10f32.powf(db / 20.0) / 10f32.powf(3.0 / 20.0);
        let a = -span + 2.0 * span * t;
        let color = if db > 0.0 { red } else { ink };
        c.line(polar(pivot, a, radius), polar(pivot, a, radius + h * 0.08), 0.9, Cap::Flat, &Paint::Solid(color));
        let p = polar(pivot, a, radius + h * 0.15);
        text_in(c, p.0, p.1 - small / 2.0, label, small, color, Align::Center, (small * 0.14).max(0.7));
    }
    text(c, x + w / 2.0, y + h * 0.62, legend, (h * 0.1).clamp(4.0, 9.0), 0x1a1814, Align::Center);
    // the needle and its shadow, cut by the lower edge of the face
    let a = -span + 2.0 * span * deflection.clamp(-0.03, 1.05);
    let from = (pivot.1 - (y + h)) / a.to_radians().cos().max(0.3) + 0.5;
    let (p, q) = (polar(pivot, a, from), polar(pivot, a, radius + h * 0.08));
    c.line((p.0 + 1.4, p.1 + 1.6), (q.0 + 1.4, q.1 + 1.6), 1.0, Cap::Round, &Paint::Solid(Rgba::alpha(40, 28, 10, 70)));
    c.line(p, q, 0.95, Cap::Round, &Paint::Solid(ink));
    // the glass
    c.fill_polygon(
        &[(x, y), (x + w * 0.42, y), (x + w * 0.18, y + h), (x, y + h)],
        &Paint::Solid(Rgba::alpha(255, 255, 255, 15)),
    );
}

// ---- digital displays ------------------------------------------------------------------------------------------

/// A display's colors
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glass {
    /// A backlit liquid crystal display: dark characters on yellow-green
    LcdGreen,
    /// A blue liquid crystal display with white characters
    LcdBlue,
    /// A vacuum fluorescent display: cyan-green characters glowing on black
    Vfd,
    /// Red LED digits behind a red filter
    LedRed,
    /// Amber plasma or LED
    Amber,
}

impl Glass {
    /// (background, lit, unlit segment)
    pub fn colors(self) -> (u32, u32, u32) {
        match self {
            Glass::LcdGreen => (0x9aa63a, 0x1c2408, 0x8f9b36),
            Glass::LcdBlue => (0x1d3fb5, 0xeaf2ff, 0x2548bd),
            Glass::Vfd => (0x050a0a, 0x54f0d2, 0x0c1a18),
            Glass::LedRed => (0x1a0303, 0xff3a22, 0x300606),
            Glass::Amber => (0x140a02, 0xffa41e, 0x2a1604),
        }
    }

    pub(crate) fn glows(self) -> bool {
        !matches!(self, Glass::LcdGreen | Glass::LcdBlue)
    }
}

/// A display's glass in the rectangle (inside a [`window`]): its background, and for the liquid crystal ones the
/// light of the backlight
pub fn glass(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, g: Glass) {
    let (back, ..) = g.colors();
    let base = Rgba::hex(back);
    if g.glows() {
        c.fill_rect(x, y, w, h, base);
    } else {
        gradient_rect(c, x, y, w, h, shade(base, 0.12), shade(base, -0.12));
    }
    c.fill_polygon(
        &[(x, y), (x + w * 0.5, y), (x + w * 0.3, y + h), (x, y + h)],
        &Paint::Solid(Rgba::alpha(255, 255, 255, 12)),
    );
}

/// Characters on a display, `size` high, its top at `y`: the stroke font in the display's color, glowing on the
/// displays that emit light
pub fn lcd_text(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, g: Glass, align: Align) {
    let (_, lit, _) = g.colors();
    let color = Rgba::hex(lit);
    if g.glows() {
        text_in(c, x, y, s, size, with_alpha(color, 0.22), align, (size * 0.42).max(2.0));
    }
    text_in(c, x, y, s, size, color, align, (size * 0.16).max(0.9));
}

const SEGMENTS: [u8; 10] = [0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111, 0b1111111, 0b1101111];

/// Seven-segment digits, `h` high, right-aligned at `x_right`: `s` may hold digits, a minus, a point and spaces; the
/// unlit segments show faintly, as on the real ones
pub fn seg7(c: &mut Canvas, x_right: f32, y: f32, s: &str, h: f32, g: Glass) {
    let (_, lit, unlit) = g.colors();
    let (on, off) = (Rgba::hex(lit), Rgba::hex(unlit));
    let w = h * 0.52;
    let pitch = w + h * 0.22;
    let pen = (h * 0.13).max(1.0);
    let cells: Vec<char> = s.chars().filter(|ch| *ch != '.').collect();
    let mut points = vec![false; cells.len()];
    let mut i = 0;
    for ch in s.chars() {
        if ch == '.' {
            if i > 0 {
                points[i - 1] = true;
            }
        } else {
            i += 1;
        }
    }
    let n = cells.len();
    for (k, ch) in cells.iter().enumerate() {
        let x = x_right - (n - k) as f32 * pitch + h * 0.22;
        let bits = match ch {
            '0'..='9' => SEGMENTS[*ch as usize - '0' as usize],
            '-' => 0b1000000,
            _ => 0,
        };
        // a, b, c, d, e, f, g: slanted a little, as the displays are
        let slant = h * 0.08;
        let (t, m, b) = (y, y + h / 2.0, y + h);
        let seg: [((f32, f32), (f32, f32)); 7] = [
            ((x + slant, t), (x + w + slant, t)),
            ((x + w + slant, t), (x + w + slant / 2.0, m)),
            ((x + w + slant / 2.0, m), (x + w, b)),
            ((x, b), (x + w, b)),
            ((x + slant / 2.0, m), (x, b)),
            ((x + slant, t), (x + slant / 2.0, m)),
            ((x + slant / 2.0, m), (x + w + slant / 2.0, m)),
        ];
        for (j, (p, q)) in seg.iter().enumerate() {
            let lit_now = bits & (1 << j) != 0;
            let inset = pen * 0.75;
            let d = ((q.0 - p.0), (q.1 - p.1));
            let len = d.0.hypot(d.1).max(0.001);
            let (ux, uy) = (d.0 / len, d.1 / len);
            let (p, q) = ((p.0 + ux * inset, p.1 + uy * inset), (q.0 - ux * inset, q.1 - uy * inset));
            if lit_now && g.glows() {
                c.line(p, q, pen * 2.6, Cap::Round, &Paint::Solid(with_alpha(on, 0.16)));
            }
            c.line(p, q, pen, Cap::Round, &Paint::Solid(if lit_now { on } else { off }));
        }
        let dot = (x + w + h * 0.1, b);
        c.fill_circle(dot.0, dot.1, pen * 0.6, &Paint::Solid(if points[k] { on } else { off }));
    }
}

/// A number as a display shows it: `decimals` places, at most `width` characters (the sign included)
pub fn number(v: f64, decimals: usize, width: usize) -> String {
    let mut s = format!("{v:.decimals$}");
    while s.chars().filter(|c| *c != '.').count() > width && s.contains('.') {
        s.pop();
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

// ---- switches --------------------------------------------------------------------------------------------------

/// The kinds of two-position switch the kit draws
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwitchKind {
    /// A chrome bat lever: up is on
    Lever,
    /// A rocker: its upper half pressed in is on, with a lit stripe
    Rocker,
    /// A square push button that lights when on (digital and broadcast gear)
    LitButton,
    /// A small slide switch: right is on
    Slide,
    /// A round push button with an LED above it
    LedButton,
    /// A sixties toggle with a flat bat handle tilted up or down, its tip capped in the color
    BatToggle,
    /// An eighties push button with a colored square cap, lit and pressed when on
    SquareButton,
    /// A rotary selector: a black pointer knob between two engraved positions, `0` and `1`
    Selector,
    /// A pedal's mini toggle: a small chrome nut and bat, up is on
    MiniToggle,
}

impl SwitchKind {
    /// The switch's box
    pub fn size(self) -> (f32, f32) {
        match self {
            SwitchKind::Lever => (22.0, 38.0),
            SwitchKind::Rocker => (18.0, 28.0),
            SwitchKind::LitButton => (26.0, 18.0),
            SwitchKind::Slide => (26.0, 14.0),
            SwitchKind::LedButton => (20.0, 30.0),
            SwitchKind::BatToggle => (22.0, 38.0),
            SwitchKind::SquareButton => (22.0, 22.0),
            SwitchKind::Selector => (40.0, 40.0),
            SwitchKind::MiniToggle => (18.0, 26.0),
        }
    }

    fn code(self) -> u32 {
        match self {
            SwitchKind::Lever => 0,
            SwitchKind::Rocker => 1,
            SwitchKind::LitButton => 2,
            SwitchKind::Slide => 3,
            SwitchKind::LedButton => 4,
            SwitchKind::BatToggle => 5,
            SwitchKind::SquareButton => 6,
            SwitchKind::Selector => 7,
            SwitchKind::MiniToggle => 8,
        }
    }

    fn of(code: u32) -> SwitchKind {
        match code {
            1 => SwitchKind::Rocker,
            2 => SwitchKind::LitButton,
            3 => SwitchKind::Slide,
            4 => SwitchKind::LedButton,
            5 => SwitchKind::BatToggle,
            6 => SwitchKind::SquareButton,
            7 => SwitchKind::Selector,
            8 => SwitchKind::MiniToggle,
            _ => SwitchKind::Lever,
        }
    }
}

/// Draws a switch of `kind` in a canvas of its size, on or off; `color` is its light's (or its cap's)
pub fn draw_switch(c: &mut Canvas, kind: SwitchKind, color: u32, on: bool) {
    let (w, h) = kind.size();
    let tint = Rgba::hex(color);
    match kind {
        SwitchKind::Lever => {
            let (cx, cy) = (w / 2.0, h / 2.0);
            // the nut and the bushing
            c.fill_circle(cx + 0.5, cy + 0.8, 7.6, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
            let hex: Vec<(f32, f32)> = (0..6).map(|k| polar((cx, cy), k as f32 * 60.0 + 30.0, 7.4)).collect();
            c.fill_polygon(&hex, &dome((cx, cy), 7.4, Rgba::rgb(170, 174, 178), 0.5));
            c.fill_circle(cx, cy, 4.2, &Paint::Solid(Rgba::rgb(40, 41, 44)));
            crate::analogwidgets::draw_toggle(c, (cx, cy), on);
        }
        SwitchKind::Rocker => {
            round_rect(c, 0.0, 0.0, w, h, 2.5, Rgba::rgb(12, 12, 13));
            let (top, bottom) = if on { (-0.25, 0.12) } else { (0.12, -0.25) };
            let body = Rgba::rgb(46, 47, 50);
            gradient_rect(c, 2.0, 2.0, w - 4.0, (h - 4.0) / 2.0, shade(body, top), shade(body, top - 0.1));
            gradient_rect(c, 2.0, h / 2.0, w - 4.0, (h - 4.0) / 2.0, shade(body, bottom + 0.1), shade(body, bottom));
            let stripe = if on { tint } else { shade(tint, -0.75) };
            round_rect(c, 5.0, 5.0, w - 10.0, 3.0, 1.0, stripe);
            if on {
                round_rect(c, 3.5, 3.5, w - 7.0, 6.0, 2.0, with_alpha(tint, 0.2));
            }
        }
        SwitchKind::LitButton => {
            round_rect(c, 0.0, 1.0, w, h, 2.5, Rgba::alpha(0, 0, 0, 150));
            let cap = if on { mix(Rgba::rgb(236, 236, 228), tint, 0.75) } else { mix(Rgba::rgb(200, 200, 192), tint, 0.12) };
            let y = if on { 1.0 } else { 0.0 };
            gradient_rect(c, 1.0, y + 1.0, w - 2.0, h - 3.0, shade(cap, 0.22), shade(cap, -0.2));
            c.fill_rect(1.0, y + 1.0, w - 2.0, 1.0, Rgba::alpha(255, 255, 255, 110));
            if on {
                round_rect(c, -1.5, -0.5, w + 3.0, h + 2.0, 4.0, with_alpha(tint, 0.14));
            }
        }
        SwitchKind::Slide => {
            round_rect(c, 0.0, 0.0, w, h, 2.0, Rgba::rgb(22, 22, 24));
            round_rect(c, 3.0, 4.0, w - 6.0, h - 8.0, 2.0, Rgba::rgb(4, 4, 5));
            let x = if on { w - 13.0 } else { 3.0 };
            let knob = Rgba::rgb(200, 202, 204);
            gradient_rect(c, x, 2.5, 10.0, h - 5.0, shade(knob, 0.3), shade(knob, -0.35));
            for k in 0..3 {
                c.fill_rect(x + 2.5 + k as f32 * 2.5, 3.5, 0.8, h - 7.0, Rgba::alpha(0, 0, 0, 90));
            }
        }
        SwitchKind::LedButton => {
            led(c, w / 2.0, 5.0, 2.6, color, if on { 1.0 } else { 0.0 });
            let (cx, cy) = (w / 2.0, h - 10.0);
            c.fill_circle(cx + 0.5, cy + 1.0, 8.6, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
            c.fill_circle(cx, cy, 8.0, &Paint::Solid(Rgba::rgb(24, 24, 26)));
            let cap = Rgba::rgb(64, 66, 70);
            c.fill_circle(cx, cy + if on { 0.6 } else { 0.0 }, 6.4, &dome((cx, cy), 6.4, cap, if on { 0.1 } else { 0.35 }));
        }
        SwitchKind::BatToggle => crate::rackkit_extra::bat_toggle(c, w, h, tint, on),
        SwitchKind::SquareButton => crate::rackkit_extra::square_button(c, w, h, tint, on),
        SwitchKind::Selector => crate::rackkit_extra::selector(c, w, h, tint, on),
        SwitchKind::MiniToggle => crate::rackkit_pedal::mini_toggle(c, w, h, on),
    }
}

fn switch_draw(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_switch(c, SwitchKind::of(cx.tag >> 24), cx.tag & 0xff_ffff, (cx.param)(cx.primary) >= 0.5);
}

fn switch_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press flips the switch (the value it had when the press began, turned over: the moves that follow change
/// nothing more); a lever goes to the half that is clicked
fn switch_drag(cx: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    let on = match SwitchKind::of(cx.tag >> 24) {
        SwitchKind::Lever | SwitchKind::BatToggle | SwitchKind::MiniToggle => y < cx.h / 2.0,
        _ => (cx.base)(cx.primary) < 0.5,
    };
    vec![(cx.primary, if on { 1.0 } else { 0.0 })]
}

/// A two-position switch on the stepped 0-1 parameter `param`, its centre at `(x, y)`; `color` is its light's
pub fn switch(param: &'static str, x: f32, y: f32, kind: SwitchKind, color: u32, name: &'static str) -> Control {
    let (w, h) = kind.size();
    surface(
        SurfaceSpec {
            w,
            h,
            primary: param,
            reads: std::slice::from_ref(Box::leak(Box::new(param))),
            field_reads: &[],
            draw: switch_draw,
            texts: None,
            handles: Some(switch_handles),
            drag: Some(switch_drag),
            grab: f32::INFINITY,
            set_on_press: true,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            markers: None,
            tag: (kind.code() << 24) | (color & 0xff_ffff),
        },
        param,
        x - w / 2.0,
        y - h / 2.0,
        name,
    )
}

fn hotspot_draw(_: &mut Canvas, _: &SurfaceCx<'_>) {}

/// An invisible two-position switch over a `w` x `h` area centred at `(x, y)` on the stepped 0-1 parameter `param`:
/// a press flips it. What it flips is drawn by the face under it (a pedal's footswitch bound to a parameter)
pub fn hotspot_switch(param: &'static str, x: f32, y: f32, w: f32, h: f32, name: &'static str) -> Control {
    surface(
        SurfaceSpec {
            w,
            h,
            primary: param,
            reads: std::slice::from_ref(Box::leak(Box::new(param))),
            field_reads: &[],
            draw: hotspot_draw,
            texts: None,
            handles: Some(switch_handles),
            drag: Some(switch_drag),
            grab: f32::INFINITY,
            set_on_press: true,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            markers: None,
            tag: SwitchKind::Rocker.code() << 24,
        },
        param,
        x - w / 2.0,
        y - h / 2.0,
        name,
    )
}

// ---- the LOW LAT lever -----------------------------------------------------------------------------------------

/// The choice field every unit with a low-latency mode has: `off` (default) or `on`
pub const LOW_LATENCY_FIELD: &str = "lowLatency";

fn low_lat_size(kind: SwitchKind) -> (f32, f32) {
    let (w, h) = kind.size();
    (w.max(30.0), h + 10.0)
}

fn low_lat_draw(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let kind = SwitchKind::of((cx.tag >> 24) & 0xf);
    let above = cx.tag & (1 << 28) != 0;
    let ink = cx.tag & 0xff_ffff;
    let on = (cx.field)(LOW_LATENCY_FIELD).as_text() == Some("on");
    let (sw, sh) = kind.size();
    let (bw, _) = low_lat_size(kind);
    let ly = if above { 8.0 } else { 0.0 };
    let mut lever = Canvas::new(sw, sh, c.scale);
    draw_switch(&mut lever, kind, ink, on);
    c.composite(&lever, (bw - sw) / 2.0, ly);
    let ty = if above { 5.2 } else { sh + 5.6 };
    text_bold(c, bw / 2.0, ty, "LOW LAT", 3.6, ink, Align::Center);
}

/// The LOW LAT lever of a unit with the choice field `lowLatency`: a small toggle of `kind` (the lever's centre at
/// `(x, y)`) in the legend's colour `ink`, up = on, with "LOW LAT" printed under it (`above`: over it). The lever
/// and its two invisible halves (a press on the upper half is `on`, on the lower `off`) come as controls to add to
/// the face; the legend is in the face's own typography, small and discreet
pub fn low_latency(x: f32, y: f32, kind: SwitchKind, ink: u32, above: bool) -> Vec<Control> {
    use crate::spec::{toggle, Bind};
    let (sw, sh) = kind.size();
    let (bw, bh) = low_lat_size(kind);
    let top = if above { y - sh / 2.0 - 8.0 } else { y - sh / 2.0 };
    let lever_y = if above { top + 8.0 } else { top };
    let mut out = vec![surface(
        SurfaceSpec {
            w: bw,
            h: bh,
            primary: "",
            reads: &[],
            field_reads: &[LOW_LATENCY_FIELD],
            draw: low_lat_draw,
            texts: None,
            handles: None,
            drag: None,
            grab: 0.0,
            set_on_press: false,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            markers: None,
            field_drag: None,
            tag: (kind.code() << 24) | (u32::from(above) << 28) | (ink & 0xff_ffff),
        },
        "lowlat-lever",
        x - bw / 2.0,
        top,
        "Low latency",
    )];
    for (key, id, ty) in [("on", "lowlat-on", lever_y), ("off", "lowlat-off", lever_y + sh / 2.0)] {
        out.push(
            toggle(
                Bind::Choice { field: LOW_LATENCY_FIELD, key },
                id,
                x - sw / 2.0,
                ty,
                sw,
                sh / 2.0,
                |_, _| {},
                "Low latency",
            )
            .tip("Low latency: lower latency and CPU, a slight loss of fidelity"),
        );
    }
    out
}

// ---- sliders ---------------------------------------------------------------------------------------------------

/// The caps of a vertical slider
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SliderCap {
    /// A broad flat cap with a white line across the middle (a graphic equalizer's fader)
    Bar,
    /// A narrow tall cap with ridges (a mixer's fader)
    Ridged,
    /// A long-throw console fader of the seventies British desks: a tall dark ribbed cap with a colored insert (the
    /// slider's `color` is the insert's)
    Console,
    /// An eighties console's flat brushed aluminium cap with a black line (the `color` is the metal's tone)
    FlatAlu,
    /// A nineties console's tall grey cap, tapered, with grooves and a white line (the `color` is its grey)
    Tall,
    /// A small black miniature cap of a graphic equalizer (the `color` is its body's)
    Mini,
}

impl SliderCap {
    fn code(self) -> u32 {
        match self {
            SliderCap::Bar => 0,
            SliderCap::Ridged => 1,
            SliderCap::Console => 2,
            SliderCap::FlatAlu => 3,
            SliderCap::Tall => 4,
            SliderCap::Mini => 5,
        }
    }

    fn of(code: u32) -> SliderCap {
        match code {
            1 => SliderCap::Ridged,
            2 => SliderCap::Console,
            3 => SliderCap::FlatAlu,
            4 => SliderCap::Tall,
            5 => SliderCap::Mini,
            _ => SliderCap::Bar,
        }
    }

    /// How far in from the box's ends the cap's centre travels (px): half the cap's height
    pub fn pad(self) -> f32 {
        match self {
            SliderCap::Bar | SliderCap::Ridged => SLIDER_PAD,
            SliderCap::Console => 13.0,
            SliderCap::FlatAlu => 9.0,
            SliderCap::Tall => 15.0,
            SliderCap::Mini => 6.0,
        }
    }
}

/// How a slider's slot is made (the slot is drawn by the slider; the box has to be wide enough for what it adds)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SliderSlot {
    /// A thin black groove (the kit's first look)
    Plain,
    /// A black slot with a printed scale down both sides (a console's: the box 30 px wide or more)
    Scaled,
    /// A slot sunk in a recessed plate with a lit lip (a rack unit's: the box 20 px wide or more)
    Recessed,
    /// A slot with an LED strip lit from the travel's start to the cap (digital desks of the nineties; the glow is the
    /// color's, a warm white for a dark one)
    Lit,
}

impl SliderSlot {
    fn code(self) -> u32 {
        match self {
            SliderSlot::Plain => 0,
            SliderSlot::Scaled => 1,
            SliderSlot::Recessed => 2,
            SliderSlot::Lit => 3,
        }
    }

    fn of(code: u32) -> SliderSlot {
        match code {
            1 => SliderSlot::Scaled,
            2 => SliderSlot::Recessed,
            3 => SliderSlot::Lit,
            _ => SliderSlot::Plain,
        }
    }
}

/// The caps of a horizontal slider
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HSliderCap {
    /// A broad black block with ribs and a white line (a crossfader)
    Crossfader,
    /// A small round-shouldered cap with a notch (a pan slider)
    Pan,
}

impl HSliderCap {
    fn code(self) -> u32 {
        match self {
            HSliderCap::Crossfader => 0,
            HSliderCap::Pan => 1,
        }
    }

    /// How far in from the box's ends the cap's centre travels (px): half the cap's width
    pub fn pad(self) -> f32 {
        match self {
            HSliderCap::Crossfader => 9.0,
            HSliderCap::Pan => 6.0,
        }
    }
}

/// How far in from the box's ends the cap's centre travels (px): half the cap's height
const SLIDER_PAD: f32 = 8.0;

/// Draws a vertical slider in a canvas of `w` by `h`: the slot with its groove, and the cap at `unit` (0 at the
/// bottom, 1 at the top), of `color`. The cap's centre travels from `SLIDER_PAD` px under the top to as far over the
/// bottom, so the box is the cap's whole reach
pub fn draw_slider(c: &mut Canvas, w: f32, h: f32, unit: f32, cap: SliderCap, color: u32) {
    draw_slider_styled(c, w, h, unit, cap, SliderSlot::Plain, color);
}

/// [`draw_slider`] with the slot of `slot`; the cap's centre travels from `cap.pad()` px under the top to as far over
/// the bottom
pub fn draw_slider_styled(c: &mut Canvas, w: f32, h: f32, unit: f32, cap: SliderCap, slot: SliderSlot, color: u32) {
    if !matches!(cap, SliderCap::Bar | SliderCap::Ridged) || slot != SliderSlot::Plain {
        crate::rackkit_extra::slider(c, w, h, unit, cap, slot, color);
        return;
    }
    let cx = w / 2.0;
    // the slot: a dark groove with a lighter lip, the length the cap's centre travels
    round_rect(c, cx - 2.2, SLIDER_PAD - 3.0, 4.4, h - 2.0 * SLIDER_PAD + 6.0, 2.0, Rgba::rgb(6, 6, 7));
    round_rect(c, cx - 1.0, SLIDER_PAD - 2.0, 2.0, h - 2.0 * SLIDER_PAD + 4.0, 1.0, Rgba::rgb(0, 0, 0));
    let y = slider_y(h, unit, SLIDER_PAD);
    draw_slider_cap(c, w, cx, y, cap, Rgba::hex(color));
}

/// The first two caps, centred at `(cx, y)` in a box `w` wide
pub(crate) fn draw_slider_cap(c: &mut Canvas, w: f32, cx: f32, y: f32, cap: SliderCap, body: Rgba) {
    match cap {
        SliderCap::Bar => {
            let (cw, ch) = ((w - 1.0).min(15.0), 14.0);
            round_rect(c, cx - cw / 2.0 + 0.7, y - ch / 2.0 + 1.2, cw, ch, 1.6, Rgba::alpha(0, 0, 0, 120));
            gradient_rect(c, cx - cw / 2.0, y - ch / 2.0, cw, ch, shade(body, 0.28), shade(body, -0.32));
            c.fill_rect(cx - cw / 2.0, y - ch / 2.0, cw, 1.0, Rgba::alpha(255, 255, 255, 120));
            c.fill_rect(cx - cw / 2.0 + 1.0, y - 0.6, cw - 2.0, 1.2, Rgba::rgb(236, 236, 230));
            c.fill_rect(cx - cw / 2.0, y + ch / 2.0 - 1.0, cw, 1.0, Rgba::alpha(0, 0, 0, 110));
        }
        SliderCap::Ridged => {
            let (cw, ch) = ((w - 2.0).min(11.0), 16.0);
            round_rect(c, cx - cw / 2.0 + 0.7, y - ch / 2.0 + 1.2, cw, ch, 1.4, Rgba::alpha(0, 0, 0, 120));
            gradient_rect(c, cx - cw / 2.0, y - ch / 2.0, cw, ch, shade(body, 0.2), shade(body, -0.35));
            for k in 0..5 {
                c.fill_rect(cx - cw / 2.0 + 1.0, y - ch / 2.0 + 2.5 + k as f32 * 2.7, cw - 2.0, 0.8, Rgba::alpha(0, 0, 0, 100));
            }
            c.fill_rect(cx - 0.5, y - ch / 2.0, 1.0, ch, Rgba::rgb(236, 236, 230));
        }
        _ => {}
    }
}

/// The cap's centre in a slider box of height `h` at `unit`
fn slider_y(h: f32, unit: f32, pad: f32) -> f32 {
    pad + (1.0 - unit.clamp(0.0, 1.0)) * (h - 2.0 * pad)
}

/// The slider position (0 to 1) of a point `y` px down a box of height `h`: where a press or a drag has the cap
pub fn slider_unit_at(h: f32, y: f32) -> f64 {
    f64::from(1.0 - (y - SLIDER_PAD) / (h - 2.0 * SLIDER_PAD)).clamp(0.0, 1.0)
}

/// A slider surface's tag: its cap (bits 24 to 27), its slot (28 to 30) and its color
fn slider_tag(cap: SliderCap, slot: SliderSlot, color: u32) -> u32 {
    (cap.code() << 24) | (slot.code() << 28) | (color & 0xff_ffff)
}

fn slider_draw(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (cap, slot) = (SliderCap::of((cx.tag >> 24) & 0xf), SliderSlot::of((cx.tag >> 28) & 0x7));
    draw_slider_styled(c, cx.w, cx.h, cx.unit(cx.primary) as f32, cap, slot, cx.tag & 0xff_ffff);
}

fn slider_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let pad = SliderCap::of((cx.tag >> 24) & 0xf).pad();
    vec![SurfaceHandle { x: cx.w / 2.0, y: slider_y(cx.h, cx.unit(cx.primary) as f32, pad) }]
}

/// The parameter's value for a drag to `y`, from the range of the parameter, with a click to nothing where the slider
/// is within a pixel of the middle of the range (the detent of a graphic equalizer's flat position)
pub fn slider_value_at(cx: &SurfaceCx<'_>, key: &'static str, y: f32) -> f64 {
    slider_value_padded(cx, key, y, SLIDER_PAD)
}

/// [`slider_value_at`] for a cap whose centre travels `pad` px in from the box's ends (`SliderCap::pad`)
pub fn slider_value_padded(cx: &SurfaceCx<'_>, key: &'static str, y: f32, pad: f32) -> f64 {
    let (lo, hi) = (cx.range)(key);
    let unit = f64::from(1.0 - (y - pad) / (cx.h - 2.0 * pad)).clamp(0.0, 1.0);
    detent(lo + unit * (hi - lo), lo, hi, cx.h - 2.0 * pad)
}

/// `v` with the click of a symmetric range's middle: within a pixel and a half of it, the middle itself
fn detent(v: f64, lo: f64, hi: f64, travel: f32) -> f64 {
    let mid = 0.5 * (lo + hi);
    if lo < 0.0 && hi > 0.0 && (v - mid).abs() < (hi - lo) / f64::from(travel) * 1.5 { mid } else { v }
}

fn slider_drag(cx: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    let pad = SliderCap::of((cx.tag >> 24) & 0xf).pad();
    vec![(cx.primary, slider_value_padded(cx, cx.primary, y, pad))]
}

/// A vertical slider on the parameter `param`: a slot `h` px long and `w` wide with a cap (of `color`) that is dragged
/// (a press puts the cap there), takes the wheel, MIDI and automation as any control of the face. Its box's top-left
/// corner at `(x, y)`. A slider of a symmetric range has a detent in the middle. `w` of 16 and `h` of 120 for a
/// graphic equalizer's fader; its scale is drawn by the face's backdrop
pub fn slider(param: &'static str, x: f32, y: f32, w: f32, h: f32, cap: SliderCap, color: u32, name: &'static str) -> Control {
    slider_styled(param, x, y, w, h, cap, SliderSlot::Plain, color, name)
}

/// [`slider`] with the slot of `slot` (`SliderSlot`) and any of the caps; each cap's `color` is the part its doc says
#[allow(clippy::too_many_arguments)]
pub fn slider_styled(
    param: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cap: SliderCap,
    slot: SliderSlot,
    color: u32,
    name: &'static str,
) -> Control {
    let reads = std::slice::from_ref(Box::leak(Box::new(param)));
    slider_surface(param, reads, x, y, w, h, slider_tag(cap, slot, color), slider_draw, slider_drag, name)
}

fn hslider_draw(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let cap = if (cx.tag >> 24) & 0xf == 1 { HSliderCap::Pan } else { HSliderCap::Crossfader };
    let slot = SliderSlot::of((cx.tag >> 28) & 0x7);
    crate::rackkit_extra::hslider(c, cx.w, cx.h, cx.unit(cx.primary) as f32, cap, slot, cx.tag & 0xff_ffff);
}

fn hslider_pad(cx: &SurfaceCx<'_>) -> f32 {
    if (cx.tag >> 24) & 0xf == 1 { HSliderCap::Pan.pad() } else { HSliderCap::Crossfader.pad() }
}

fn hslider_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let pad = hslider_pad(cx);
    vec![SurfaceHandle { x: crate::rackkit_extra::hslider_x(cx.w, cx.unit(cx.primary) as f32, pad), y: cx.h / 2.0 }]
}

fn hslider_drag(cx: &SurfaceCx<'_>, _: usize, x: f32, _: f32) -> Vec<(&'static str, f64)> {
    let pad = hslider_pad(cx);
    let (lo, hi) = (cx.range)(cx.primary);
    let unit = f64::from((x - pad) / (cx.w - 2.0 * pad)).clamp(0.0, 1.0);
    vec![(cx.primary, detent(lo + unit * (hi - lo), lo, hi, cx.w - 2.0 * pad))]
}

/// A horizontal slider (a crossfader, a pan) on the parameter `param`: a slot `w` px long and `h` across, its cap of
/// `color` dragged left to right (a press puts the cap there), with the wheel, MIDI and automation as any control; a
/// symmetric range clicks in the middle. Its box's top-left corner at `(x, y)`; `w` of 100 and `h` of 22 for a
/// crossfader, 20 and 18 for a pan slider
#[allow(clippy::too_many_arguments)]
pub fn hslider(
    param: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cap: HSliderCap,
    slot: SliderSlot,
    color: u32,
    name: &'static str,
) -> Control {
    let reads = std::slice::from_ref(Box::leak(Box::new(param)));
    let tag = (cap.code() << 24) | (slot.code() << 28) | (color & 0xff_ffff);
    let mut control = slider_surface(param, reads, x, y, w, h, tag, hslider_draw, hslider_drag, name);
    if let Kind::Surface(s) = &mut control.kind {
        s.handles = Some(hslider_handles);
    }
    control
}

/// A slider of the face's own, with its own `draw` (which calls [`draw_slider`]) and `drag` (which can say which
/// parameters a drag moves, by [`slider_value_at`]): for a slider that edits one parameter or another by a switch.
/// `reads` are the parameters the drawing depends on and `tag` is the number `SurfaceCx::tag` gives them
#[allow(clippy::too_many_arguments)]
pub fn slider_surface(
    param: &'static str,
    reads: &'static [&'static str],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    tag: u32,
    draw: SurfDrawFn,
    drag: crate::spec::SurfDragFn,
    name: &'static str,
) -> Control {
    surface(
        SurfaceSpec {
            w,
            h,
            primary: param,
            reads,
            field_reads: &[],
            draw,
            texts: None,
            handles: Some(slider_handles),
            drag: Some(drag),
            grab: f32::INFINITY,
            set_on_press: true,
            live: false,
            wheel: true,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            markers: None,
            tag,
        },
        param,
        x,
        y,
        name,
    )
}

// ---- surfaces --------------------------------------------------------------------------------------------------

fn plain(w: f32, h: f32, draw: SurfDrawFn, reads: &'static [&'static str], live: bool) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary: "",
        reads,
        field_reads: &[],
        draw,
        texts: None,
        handles: None,
        drag: None,
        grab: 0.0,
        set_on_press: false,
        live,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag: 0,
    }
}

/// The face's backdrop: `draw` paints the whole `w`×`h` plate with its legends, once. The first control of a face
pub fn backdrop(w: f32, h: f32, draw: SurfDrawFn) -> Control {
    surface(plain(w, h, draw, &[], false), "face", 0.0, 0.0, "")
}

/// A display drawn from the parameters in `reads` (it is drawn again when one of them changes): a number, a name, a
/// curve. Its top-left corner at `(x, y)`; the mouse passes through it
pub fn readout(id: &'static str, x: f32, y: f32, w: f32, h: f32, reads: &'static [&'static str], draw: SurfDrawFn) -> Control {
    surface(plain(w, h, draw, reads, false), id, x, y, "")
}

/// A display drawn from the plugin's live frame ([`SurfaceCx::frame`], [`SurfaceCx::history`]) every frame: a meter,
/// a scope. Its top-left corner at `(x, y)`; the mouse passes through it
pub fn live(id: &'static str, x: f32, y: f32, w: f32, h: f32, reads: &'static [&'static str], draw: SurfDrawFn) -> Control {
    surface(plain(w, h, draw, reads, true), id, x, y, "")
}

/// A level in decibels full scale (from a linear peak) as a meter's 0 to 1, over `range` dB below full scale
pub fn meter_level(peak: f32, range: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    (1.0 + 20.0 * peak.log10() / range).clamp(0.0, 1.0)
}

/// What a live frame's value `i` was over the last moments, as a meter that falls slowly shows it: the highest of
/// the history's values, each lowered by `fall` per second of its age
pub fn held(cx: &SurfaceCx<'_>, i: usize, fall: f32) -> f32 {
    let now = cx.live(i, 0.0);
    cx.history
        .iter()
        .map(|(age, frame)| frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0) - fall * age / 1000.0)
        .fold(now, f32::max)
}

// ---- the preview -----------------------------------------------------------------------------------------------

/// What a preview knows of a parameter: its value, its minimum and its maximum
pub type ParamOf<'a> = &'a dyn Fn(&str) -> (f64, f64, f64);

/// What a picture of a face shows of the plugin's state beyond its parameters: the live frame and its history (newest
/// last, the ages in ms), the panel's own values ([`Bind::Local`]), the choices of the fields, and the knob dragged
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown<'a> {
    /// The view (tab) drawn: its controls, and the views' selectors in their state
    pub view: u8,
    pub frame: &'a [f32],
    pub history: &'a [(f32, Vec<f32>)],
    pub locals: &'a [(&'static str, f64)],
    pub fields: &'a [(&'static str, &'static str)],
    pub dragging: Option<&'static str>,
}

/// Draws a whole face as it looks with the parameters at `params` and the live frame `frame`, at `scale` device
/// pixels per pixel, without a window: its surfaces, knobs and the other controls in their state at `params` (the
/// graphs, lists and text fields are left out). The faces' tests save it as a PNG to be looked at
pub fn preview(spec: &PanelSpec, params: ParamOf<'_>, frame: &[f32], scale: f32) -> Canvas {
    preview_shown(spec, params, &Shown { frame, ..Shown::default() }, scale)
}

/// [`preview`] with the rest of what the faces show ([`Shown`]): a screen's history, the switches of the panel's own
pub fn preview_shown(spec: &PanelSpec, params: ParamOf<'_>, shown: &Shown<'_>, scale: f32) -> Canvas {
    let mut out = Canvas::new(spec.size.0, spec.size.1, scale);
    out.fill_rect(0.0, 0.0, spec.size.0, spec.size.1, Rgba::hex(spec.fill));
    paint_shown(&mut out, spec, params, shown);
    out
}

/// The controls of view 0 over what is already on `out` (the fill, the artwork), each in the state `params` gives it:
/// a switch is on when its parameter is 1 or more, a choice is at its first position, a control that exists only for
/// one choice is left out
pub(crate) fn paint_controls(out: &mut Canvas, spec: &PanelSpec, params: ParamOf<'_>, frame: &[f32]) {
    paint_shown(out, spec, params, &Shown { frame, ..Shown::default() });
}

/// [`paint_controls`] with what the faces show beyond their parameters ([`Shown`])
pub(crate) fn paint_shown(out: &mut Canvas, spec: &PanelSpec, params: ParamOf<'_>, shown: &Shown<'_>) {
    use crate::spec::Bind;
    let scale = out.scale;
    let frame = shown.frame;
    let value = |k: &str| params(k).0;
    let range = |k: &str| (params(k).1, params(k).2);
    let field = |k: &str| shown.fields.iter().find(|p| p.0 == k).map_or(Value::default(), |p| Value::text(p.1));
    let local = |k: &str| shown.locals.iter().find(|p| p.0 == k).map(|p| p.1);
    let on = |b: Bind| match b {
        Bind::Switch { param } => value(param) >= 0.5,
        Bind::Step { param, value: v } => (value(param) - v).abs() < 0.5,
        Bind::Choice { field: f, key } => field(f).as_text() == Some(key),
        Bind::View(n) => shown.view == n,
        Bind::Local { key, def } => local(key).unwrap_or(f64::from(u8::from(def))) >= 0.5,
        Bind::LocalStep { key, value: v, def } => (local(key).unwrap_or(f64::from(u8::from(def))) - v).abs() < 0.5,
        _ => false,
    };
    for control in spec.controls.iter().filter(|c| c.in_view(shown.view) && c.only.is_none()) {
        if let Some((param, wanted)) = control.when
            && (value(param) >= 0.5) != wanted
        {
            continue;
        }
        let (w, h) = control.size();
        match &control.kind {
            Kind::Surface(s) => {
                let mut c = Canvas::new(s.w, s.h, scale);
                let cx = SurfaceCx {
                    w: s.w,
                    h: s.h,
                    param: &value,
                    field: &field,
                    frame,
                    active: None,
                    range: &range,
                    peaks: None,
                    window: (0.0, 1.0),
                    rate: 48_000.0,
                    primary: s.primary,
                    tag: s.tag,
                    zoom: crate::spec::zoom_of(s.tag).0,
                    history: shown.history,
                    press: (0.0, 0.0),
                    base: &value,
                    hover: None,
                    bypass: false,
                    local: &local,
                    dragging: shown.dragging,
                };
                (s.draw)(&mut c, &cx);
                out.composite(&c, control.x, control.y);
            }
            Kind::Knob(k) => {
                let (w, h) = k.style.size();
                let mut c = Canvas::new(w, h, scale);
                // (a selector of a choice field is no parameter: drawn at its first position)
                let t = if k.choices.is_some() || k.int_field || k.real_field {
                    0.0
                } else {
                    let (v, lo, hi) = params(k.param);
                    if hi > lo { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 }
                };
                let angle = (-135.0 + 270.0 * t).round() as i32;
                crate::widgets::draw_knob(&mut c, &k.style, angle, -135, true);
                out.composite(&c, control.x, control.y);
            }
            Kind::Button(b) => {
                let asset = if on(b.bind) { b.active } else { b.inactive };
                let mut c = Canvas::new(w, h, scale);
                match crate::widgets::wave_icon_of(asset.path) {
                    Some((name, lit)) => crate::widgets::draw_wave_icon(&mut c, name, lit, w, h),
                    None => c.pixmap(crate::assets::image(asset), 0.0, 0.0, false),
                }
                out.composite(&c, control.x, control.y);
            }
            Kind::Toggle(t) => {
                let mut c = Canvas::new(w, h, scale);
                (t.draw)(&mut c, on(t.bind));
                out.composite(&c, control.x, control.y);
            }
            Kind::Led(l) => {
                let mut c = Canvas::new(w, h, scale);
                crate::widgets::draw_led(&mut c, l.color, on(l.bind));
                out.composite(&c, control.x, control.y);
            }
            Kind::Lcd(l) => {
                let mut c = Canvas::new(w, h, scale);
                let v = value(l.param);
                if l.frac > 0 {
                    let texts = crate::widgets::lcd_float_texts(v, l.frac);
                    crate::widgets::draw_lcd_float(&mut c, l.sheet, l.digits, l.frac, &texts, true);
                } else {
                    let text = crate::widgets::lcd_text(v, l.digits, l.leading_zero);
                    crate::widgets::draw_lcd(&mut c, l.sheet, l.digits, &text, true);
                }
                out.composite(&c, control.x, control.y);
            }
            Kind::Combo(cb) => {
                let mut c = Canvas::new(w, h, scale);
                if let Some(skin) = cb.skin {
                    (skin.draw)(&mut c, cb.w, skin.h, skin.tag);
                } else if cb.gx {
                    crate::gxwidgets::draw_selector(&mut c, cb.w);
                } else {
                    crate::widgets::draw_combo(&mut c, cb.w, None, false);
                }
                out.composite(&c, control.x, control.y);
            }
            _ => {}
        }
    }
}

// ---- the checks ------------------------------------------------------------------------------------------------

/// Checks a face against its plugin's parameters (`key, default, min, max`): it is a rack unit, its first control is
/// its backdrop, every control is on the plate and on a parameter the plugin has, and so is what its surfaces read.
/// `Ok` with notes worth reading (the parameters the face leaves to the whole panel), or the problems
pub fn check(face: &PanelSpec, plugin: &str, params: &[(&'static str, f64, f64, f64)]) -> Result<Vec<String>, Vec<String>> {
    use crate::spec::Target;
    let mut wrong = Vec::new();
    let has = |key: &str| params.iter().any(|p| p.0 == key);
    if face.plugin != plugin {
        wrong.push(format!("the face says it is of {:?}, not of {plugin:?}", face.plugin));
    }
    if crate::rack_format_of(face.size).is_none() {
        wrong.push(format!("its size {:?} is not a rack unit's: use rack_size(units, RackWidth::Quarter, Half, ThreeQuarter or Full)", face.size));
    }
    if face.background.is_some() || !face.labels.is_empty() {
        wrong.push("a face has no artwork file and no labels: its backdrop draws everything".to_owned());
    }
    match face.controls.first() {
        Some(first) if first.is_decoration() && first.size() == face.size => {}
        _ => wrong.push("the first control is the backdrop, of the whole face's size (rackkit::backdrop)".to_owned()),
    }
    let mut used: Vec<&str> = Vec::new();
    for c in &face.controls {
        let (w, h) = c.size();
        if c.x < 0.0 || c.y < 0.0 || c.x + w > face.size.0 + 0.01 || c.y + h > face.size.1 + 0.01 {
            wrong.push(format!("{:?} is off the plate: at ({}, {}), {}x{}", c.id, c.x, c.y, w, h));
        }
        if let Kind::Surface(s) = &c.kind {
            for key in s.reads {
                if !has(key) {
                    wrong.push(format!("{:?} reads {key:?}, which is no parameter of {plugin}", c.id));
                }
            }
        }
        if c.is_decoration() {
            continue;
        }
        if let Target::Param(key) = c.target() {
            if has(key) {
                used.push(key);
            } else {
                wrong.push(format!("{:?} is on {key:?}, which is no parameter of {plugin}", c.id));
            }
        }
    }
    // two controls over each other (their boxes' centres closer than half their sizes)
    let movers: Vec<&Control> = face.controls.iter().filter(|c| !c.is_decoration()).collect();
    for (i, a) in movers.iter().enumerate() {
        for b in &movers[i + 1..] {
            // controls shown one at a time (the pages of a notebook: the same field with other keys, or other views)
            let by_field = matches!((a.only, b.only), (Some((fa, ka)), Some((fb, kb))) if fa == fb && ka != kb);
            let by_view = matches!((a.view, b.view), (Some(va), Some(vb)) if va != vb);
            if by_field || by_view {
                continue;
            }
            let ((aw, ah), (bw, bh)) = (a.size(), b.size());
            let (dx, dy) = ((a.x + aw / 2.0 - b.x - bw / 2.0).abs(), (a.y + ah / 2.0 - b.y - bh / 2.0).abs());
            if dx < (aw + bw) / 2.0 * 0.72 && dy < (ah + bh) / 2.0 * 0.72 {
                wrong.push(format!("{:?} and {:?} are over each other", a.id, b.id));
            }
        }
    }
    if !wrong.is_empty() {
        return Err(wrong);
    }
    let left: Vec<&str> = params.iter().map(|p| p.0).filter(|k| !used.contains(k)).collect();
    let mut notes = Vec::new();
    if !left.is_empty() {
        notes.push(format!("not on the face (left to the whole panel): {}", left.join(", ")));
    }
    Ok(notes)
}

/// The fields a face's controls are bound to (a choice's buttons, a flag) and read (a surface's `field_reads`) are
/// fields of the plugin's schema: what [`check`] does for the parameters
pub fn check_fields(face: &PanelSpec, fields: &[&str]) -> Result<(), Vec<String>> {
    use crate::spec::Target;
    let mut wrong = Vec::new();
    for c in &face.controls {
        if let Target::Field(f) = c.target() {
            if !f.is_empty() && !fields.contains(&f) {
                wrong.push(format!("{:?} is on the field {f:?}, which is no field of the plugin", c.id));
            }
        }
        if let Kind::Surface(s) = &c.kind {
            for f in s.field_reads {
                if !fields.contains(f) {
                    wrong.push(format!("{:?} reads the field {f:?}, which is no field of the plugin", c.id));
                }
            }
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong) }
}

/// Saves the face's two pictures in `dir`, at twice the size: `<plugin>.png` at rest (the defaults, no signal) and
/// `<plugin>-work.png` at work (every parameter at 80 % of its range, so the switches are on, and a loud live
/// frame). The paths written
pub fn save_pictures(face: &PanelSpec, params: &[(&'static str, f64, f64, f64)], dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let of = |key: &str| {
        let p = params.iter().find(|p| p.0 == key).unwrap_or_else(|| panic!("{}: draws from no parameter {key:?}", face.plugin));
        (p.1, p.2, p.3)
    };
    let busy = |key: &str| {
        let (_, lo, hi) = of(key);
        (lo + (hi - lo) * 0.8, lo, hi)
    };
    let frame = [0.5f32, 0.35, 0.4, 0.3, 0.45, 0.5, 0.6, 0.2, 0.3, 0.25, 0.5, 0.4];
    let rest = dir.join(format!("{}.png", face.plugin));
    let work = dir.join(format!("{}-work.png", face.plugin));
    let zoom = std::env::var("LM_RACK_ZOOM").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
    preview(face, &of, &[], zoom).save_png(&rest.to_string_lossy());
    preview(face, &busy, &frame, zoom).save_png(&work.to_string_lossy());
    vec![rest, work]
}
