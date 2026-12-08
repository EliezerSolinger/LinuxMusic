//! The painted pieces of the analog desk, a 4000 G channel module (decisoes-autonomas.md, "Mesa 4000 G (07/12): tela").
//!
//! Everything is vector and takes a scale `u` (1.0 = the design size, the one that makes the whole channel fit a
//! 1080p window): the desk shrinks with the window instead of scrolling vertically. Sizes in the functions are design
//! units, multiplied by `u` when drawn. No brand name or logo is drawn: only the shapes, the colors and the legends
//! of the controls.

use gpui::{
    BorderStyle, Bounds, Div, FontWeight, Hsla, IntoElement, PathBuilder, Rgba, SharedString, Stateful, canvas, div,
    fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use super::desk::{rgb, shade};
use crate::view;

/// The module's palette, 0xRRGGBB
pub mod pal {
    /// the panel, dark charcoal grey, and its section lines and shadows
    pub const PANEL: u32 = 0x3a3d41;
    pub const PANEL_HI: u32 = 0x45484c;
    pub const PANEL_LO: u32 = 0x303336;
    pub const LINE: u32 = 0x6e7277;
    pub const SHADOW: u32 = 0x17181a;
    /// legends: light, printed on the dark panel
    pub const LEGEND: u32 = 0xe4e6e2;
    pub const LEGEND_DIM: u32 = 0x9ca0a4;
    /// the ink on what is light: the button caps, the name plate
    pub const INK: u32 = 0x1e2124;
    // knob caps by function
    pub const WHITE: u32 = 0xdedcd0;
    pub const BLACK: u32 = 0x232528;
    pub const RED: u32 = 0xc0302a;
    pub const PINK: u32 = 0xcf3d70;
    pub const GREEN: u32 = 0x2c9a68;
    pub const BLUE: u32 = 0x2f7ad0;
    /// the knobs' body, a warm light grey
    pub const BODY: u32 = 0xc6c5ba;
    pub const BROWN: u32 = 0x73492c;
    pub const ORANGE: u32 = 0xd8862a;
    pub const GREY: u32 = 0x8c9096;
    // lamps
    pub const LED_RED: u32 = 0xff3a2c;
    pub const LED_AMBER: u32 = 0xffb02e;
    pub const LED_GREEN: u32 = 0x38e070;
    pub const LED_OFF: u32 = 0x4a4d4a;
    // the meters' paper
    pub const PAPER_HI: u32 = 0xfaedc2;
    pub const PAPER_LO: u32 = 0xe4cb8e;
}

/// What a knob's cap looks like: a solid color, or the E series' black knob with a colored band
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Solid(u32),
    Black(u32),
}

impl Cap {
    /// The cap an EQ band wears: the G series' own color, or the E series' black knob when `black`
    pub fn eq(color: u32, black: bool) -> Cap {
        if black { Cap::Black(color) } else { Cap::Solid(color) }
    }

    fn dark(self) -> bool {
        match self {
            Cap::Black(_) => true,
            Cap::Solid(c) => {
                let c = rgb(c);
                0.3 * c.r + 0.59 * c.g + 0.11 * c.b < 0.5
            }
        }
    }
}

/// A knob's footprint: the cap's diameter plus the printed scale around it
pub fn knob_box(d: f32) -> f32 {
    d + 9.0
}

fn arc_point(center: gpui::Point<gpui::Pixels>, t: f64, r: f32) -> gpui::Point<gpui::Pixels> {
    let a = ((t.clamp(0.0, 1.0) - 0.5) * 270.0).to_radians() as f32;
    point(center.x + px(a.sin() * r), center.y - px(a.cos() * r))
}

/// A knob of `d` design pixels: the printed scale around it (`ticks` marks over the 270 degrees, the middle one
/// longer when `bipolar`), a skirt, the cap with its light from the top left, and the indicator line at `t` (0..1)
pub fn knob_face(cap: Cap, t: f64, d: f32, u: f32, enabled: bool, bipolar: bool, ticks: usize) -> impl IntoElement {
    let side = knob_box(d) * u;
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let c = point(b.origin.x + b.size.width / 2.0, b.origin.y + b.size.height / 2.0);
            let r = d / 2.0 * u;
            let tick_color = rgb(if enabled { pal::LEGEND } else { pal::LEGEND_DIM });
            // the printed scale: dots around the knob, the ends and the middle a little bigger
            for i in 0..ticks {
                let f = i as f64 / (ticks.max(2) - 1) as f64;
                let major = (bipolar && (f - 0.5).abs() < 1e-6) || i == 0 || i + 1 == ticks;
                let p = arc_point(c, f, r + 3.4 * u);
                let dr = (if major { 0.95 } else { 0.7 }) * u;
                window.paint_quad(
                    fill(Bounds::new(point(p.x - px(dr), p.y - px(dr)), size(px(2.0 * dr), px(2.0 * dr))), tick_color)
                        .corner_radii(px(dr)),
                );
            }
            let disc_at = |center: gpui::Point<gpui::Pixels>, rr: f32| {
                Bounds::new(point(center.x - px(rr), center.y - px(rr)), size(px(2.0 * rr), px(2.0 * rr)))
            };
            let a8 = |c: u32, a: f32| {
                let c = rgb(c);
                Rgba { r: c.r, g: c.g, b: c.b, a }
            };
            let grad_at = |center: gpui::Point<gpui::Pixels>, hi: Rgba, lo: Rgba, rr: f32, angle: f32| {
                gpui::quad(
                    disc_at(center, rr),
                    px(rr),
                    linear_gradient(angle, linear_color_stop(hi, 0.0), linear_color_stop(lo, 1.0)),
                    px(0.0),
                    Hsla::transparent_black(),
                    BorderStyle::Solid,
                )
                .corner_radii(px(rr))
            };
            // an arc of a circle around the knob, in screen degrees (0 at the top, clockwise)
            let arc = |rr: f32, from: f32, to: f32, width: f32, color: Rgba, window: &mut gpui::Window| {
                let mut pb = PathBuilder::stroke(px(width));
                let steps = 14;
                for i in 0..=steps {
                    let a = (from + (to - from) * i as f32 / steps as f32).to_radians();
                    let p = point(c.x + px(a.sin() * rr), c.y - px(a.cos() * rr));
                    if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
                }
                if let Ok(p) = pb.build() {
                    window.paint_path(p, color);
                }
            };
            let dim = if enabled { 1.0 } else { 0.6 };
            // the shadow the knob casts on the panel: soft, down and to the right (the light comes from the top left)
            for (k, a) in [(1.0f32, 0.10), (0.7, 0.14), (0.4, 0.18)] {
                let sh = point(c.x + px(1.8 * u * k), c.y + px(2.4 * u * k));
                window.paint_quad(fill(disc_at(sh, r + 0.6 * u), a8(0x000000, a)).corner_radii(px(r + 0.6 * u)));
            }
            let cr = r;
            let (body, band) = match cap {
                Cap::Black(band) => (0x3a3b3e, Some(band)),
                Cap::Solid(_) => (pal::BODY, None),
            };
            // the body: its wall seen from above, lit from the top left, with a bright rim and a dark foot
            window.paint_quad(fill(disc_at(c, cr + 0.5 * u), rgb(0x0b0b0c)).corner_radii(px(cr + 0.5 * u)));
            window.paint_quad(grad_at(c, shade(body, 124.0 * dim), shade(body, 52.0 * dim), cr, 135.0));
            arc(cr - 0.5 * u, -100.0, 10.0, 0.8 * u, a8(0xffffff, 0.45 * dim), window);
            arc(cr - 0.5 * u, 80.0, 190.0, 0.8 * u, a8(0x000000, 0.35), window);
            // the body is a smooth cylinder only a little wider at its foot: the cap is most of what is seen
            let ir = cr * 0.82;
            // the cap in its recess: a dark joint, the colored top slightly domed, its gloss
            let top = match cap {
                Cap::Black(_) => 0x1c1d1f,
                Cap::Solid(col) => col,
            };
            window.paint_quad(fill(disc_at(c, ir + 0.7 * u), a8(0x000000, 0.55)).corner_radii(px(ir + 0.7 * u)));
            window.paint_quad(grad_at(c, shade(top, 96.0 * dim), shade(top, 58.0 * dim), ir, 135.0));
            window.paint_quad(grad_at(c, shade(top, 132.0 * dim), shade(top, 84.0 * dim), ir * 0.86, 135.0));
            if let Some(band) = band {
                let br = ir * 0.9;
                window.paint_quad(gpui::quad(
                    disc_at(c, br),
                    px(br),
                    Hsla::transparent_black(),
                    px(1.4 * u),
                    if enabled { rgb(band) } else { shade(band, 50.0) },
                    BorderStyle::Solid,
                ));
            }
            let gloss = point(c.x - px(ir * 0.34), c.y - px(ir * 0.38));
            window.paint_quad(fill(disc_at(gloss, ir * 0.42), a8(0xffffff, 0.16 * dim)).corner_radii(px(ir * 0.42)));
            window.paint_quad(fill(disc_at(gloss, ir * 0.20), a8(0xffffff, 0.22 * dim)).corner_radii(px(ir * 0.20)));
            // the indicator: a white line on the cap (dark on a light cap) from near its edge inward, and down the wall
            let light_cap = matches!(cap, Cap::Solid(_)) && !cap.dark();
            let segments: [(f32, f32, f32, Rgba); 3] = [
                (0.30, 0.82, 2.3, a8(0x000000, 0.35)),
                (0.30, 0.82, 1.4, if light_cap { rgb(0x151515) } else { rgb(0xfafafa) }),
                (0.84, 1.0, 1.4, if band.is_some() { rgb(0xf0f0f0) } else { rgb(0x1a1a1a) }),
            ];
            for (from, to, width, color) in segments {
                let mut pb = PathBuilder::stroke(px(width * u));
                pb.move_to(arc_point(c, t, cr * from));
                pb.line_to(arc_point(c, t, cr * to - 0.3 * u));
                if let Ok(p) = pb.build() {
                    window.paint_path(p, if enabled { color } else { a8(0x8a8f96, 1.0) });
                }
            }
        },
    )
    .w(px(side))
    .h(px(side))
}

/// A legend: small dark text printed on the panel
pub fn legend(text: impl Into<SharedString>, size_px: f32, u: f32) -> Div {
    div()
        .h(px((size_px + 2.0) * u))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(size_px * u))
        .line_height(px((size_px + 2.0) * u))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal::LEGEND))
        .child(text.into())
}

/// A knob with its legend below; a long legend is printed smaller to stay under its knob
pub fn knob_cell(
    cap: Cap,
    label: impl Into<SharedString>,
    t: f64,
    d: f32,
    u: f32,
    enabled: bool,
    bipolar: bool,
) -> Div {
    let label: SharedString = label.into();
    let size_px = if label.chars().count() > 6 { 5.0 } else { 6.5 };
    div()
        .w(px(knob_box(d) * u))
        .flex()
        .flex_col()
        .items_center()
        .child(knob_face(cap, t, d, u, enabled, bipolar, 11))
        .child(legend(label, size_px, u).mt(px(-2.0 * u)))
}

/// A rotary switch with printed steps (the bus compressor's ATTACK, RELEASE and RATIO): `labels` around the 270
/// degrees, the knob pointing at `index`
pub fn step_switch(cap: Cap, labels: &[&'static str], index: usize, d: f32, u: f32) -> Div {
    let n = labels.len().max(2);
    let w = (d + 30.0) * u;
    let h = (d + 22.0) * u;
    let center = (w / 2.0, h / 2.0 + 1.0 * u);
    let r = (d / 2.0 + 8.0) * u;
    let mut root = div().relative().w(px(w)).h(px(h));
    for (i, l) in labels.iter().enumerate() {
        let a = ((i as f64 / (n - 1) as f64 - 0.5) * 270.0).to_radians() as f32;
        let (x, y) = (center.0 + a.sin() * r, center.1 - a.cos() * r);
        let on = i == index;
        root = root.child(
            div()
                .absolute()
                .left(px(x - 9.0 * u))
                .top(px(y - 4.0 * u))
                .w(px(18.0 * u))
                .h(px(8.0 * u))
                .flex()
                .justify_center()
                .items_center()
                .text_size(px(5.8 * u))
                .line_height(px(8.0 * u))
                .font_weight(if on { FontWeight::BOLD } else { FontWeight::NORMAL })
                .text_color(rgb(if on { pal::LEGEND } else { pal::LEGEND_DIM }))
                .child(*l),
        );
    }
    let t = index as f64 / (n - 1) as f64;
    let side = knob_box(d) * u;
    root.child(
        div()
            .absolute()
            .left(px(center.0 - side / 2.0))
            .top(px(center.1 - side / 2.0))
            .child(knob_face(cap, t, d, u, true, false, 0)),
    )
}

/// A small rectangular button, an ivory cap that lights in `led`'s color when on
pub fn sbutton(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    led: u32,
    w: f32,
    h: f32,
    u: f32,
) -> Stateful<Div> {
    let (top, bottom) = if on { (shade(led, 118.0), shade(led, 82.0)) } else { (rgb(0xdcdacd), rgb(0xa9a79b)) };
    div()
        .id(id.into())
        .w(px(w * u))
        .h(px(h * u))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(1.2 * u))
        .border_1()
        .border_color(rgb(pal::SHADOW))
        .bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0)))
        .cursor_pointer()
        .child(
            div()
                .text_size(px(5.6 * u))
                .line_height(px(6.4 * u))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal::INK))
                .child(label.into()),
        )
}

/// A routing button as on the module: the cap with two lines of legend, and its round LED under it
pub fn route_button(
    id: impl Into<gpui::ElementId>,
    lines: [&'static str; 2],
    on: bool,
    led: u32,
    w: f32,
    u: f32,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .w(px(w * u))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(1.2 * u))
        .cursor_pointer()
        .child(
            div()
                .w(px(w * u))
                .h(px(15.0 * u))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .rounded(px(1.2 * u))
                .border_1()
                .border_color(rgb(pal::SHADOW))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xdcdacd), 0.0),
                    linear_color_stop(rgb(0xa9a79b), 1.0),
                ))
                .text_size(px(5.4 * u))
                .line_height(px(6.0 * u))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal::INK))
                .children(lines.into_iter().filter(|l| !l.is_empty())),
        )
        .child(lamp(if on { 1.0 } else { 0.0 }, led, 4.5, u))
}

/// CUT and SOLO: big, lit when on
pub fn big_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    lit: u32,
    w: f32,
    h: f32,
    u: f32,
) -> Stateful<Div> {
    let (top, bottom) = if on { (shade(lit, 125.0), shade(lit, 78.0)) } else { (rgb(0xe0e1de), rgb(0xa8aaa6)) };
    div()
        .id(id.into())
        .w(px(w * u))
        .h(px(h * u))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(2.5 * u))
        .border_1()
        .border_color(if on { shade(lit, 55.0) } else { rgb(pal::SHADOW) })
        .bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0)))
        .text_size(px(8.5 * u))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(if on { 0xffffff } else { pal::INK }))
        .cursor_pointer()
        .child(label.into())
}

/// A row of small LEDs (the reduction of the compressor and of the gate): `lit` of `n` on
pub fn led_row(lit: usize, n: usize, color: u32, u: f32) -> Div {
    div().flex().gap(px(1.5 * u)).children((0..n).map(move |i| {
        div().w(px(5.0 * u)).h(px(3.0 * u)).rounded(px(0.8 * u)).bg(rgb(if i < lit { color } else { pal::LED_OFF }))
    }))
}

/// A lamp (the tube's, or a section's): a small disc
pub fn lamp(on: f32, color: u32, d: f32, u: f32) -> Div {
    let c = rgb(color);
    let on = on.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| a + (b - a) * on;
    let shown = Rgba { r: mix(0.18, c.r), g: mix(0.18, c.g), b: mix(0.16, c.b), a: 1.0 };
    div().size(px(d * u)).rounded(px(d * u / 2.0)).bg(shown).border_1().border_color(rgb(pal::SHADOW))
}

/// A section's title, printed at the left over the line that opens the section
pub fn section(title: impl Into<SharedString>, w: f32, u: f32) -> Div {
    div()
        .w(px(w * u))
        .h(px(9.0 * u))
        .flex()
        .items_center()
        .gap(px(2.0 * u))
        .border_t_1()
        .border_color(rgb(pal::LINE))
        .child(
            div()
                .text_size(px(6.0 * u))
                .line_height(px(8.0 * u))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal::LEGEND))
                .child(title.into()),
        )
}

/// The module's panel: dark grey with a discreet apparatus shading
pub fn panel_bg() -> gpui::Background {
    linear_gradient(90.0, linear_color_stop(rgb(pal::PANEL_HI), 0.0), linear_color_stop(rgb(pal::PANEL_LO), 1.0))
}

fn cap_size(big: bool, u: f32) -> (f32, f32) {
    ((if big { 30.0 } else { 22.0 }) * u, (if big { 15.0 } else { 12.0 }) * u)
}

/// A fader (the small or the big one): the slot cut in the panel and the knob, a tall block with a finger dip
/// across its middle, grip ridges above and below it and the index line. `t` is the travel, `h` and `w` the size
/// in pixels already scaled
pub fn fader(t: f64, h: f32, w: f32, u: f32, big: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (cap_h, cap_w) = cap_size(big, u);
            let cx = b.origin.x + b.size.width / 2.0;
            let top = b.origin.y + px(cap_h / 2.0);
            let travel = (h - cap_h).max(1.0);
            let a8 = |c: u32, a: f32| {
                let c = rgb(c);
                Rgba { r: c.r, g: c.g, b: c.b, a }
            };
            let rect =
                |x: gpui::Pixels, y: gpui::Pixels, ww: f32, hh: f32| Bounds::new(point(x, y), size(px(ww), px(hh)));
            // the slot: a groove with its lit lower-right edge
            window.paint_quad(
                fill(rect(cx - px(1.9 * u), top - px(1.0 * u), 3.8 * u, travel + 2.0 * u), a8(0xffffff, 0.10))
                    .corner_radii(px(1.9 * u)),
            );
            window.paint_quad(
                fill(rect(cx - px(1.6 * u), top - px(1.0 * u), 3.0 * u, travel + 1.6 * u), rgb(0x050506))
                    .corner_radii(px(1.5 * u)),
            );
            let cy = top + px(travel * (1.0 - t.clamp(0.0, 1.0) as f32));
            let (x0, y0) = (cx - px(cap_w / 2.0), cy - px(cap_h / 2.0));
            // the knob's shadow on the panel
            for (k, a) in [(1.0f32, 0.12), (0.6, 0.16), (0.3, 0.20)] {
                window.paint_quad(
                    fill(rect(x0 + px(2.0 * u * k), y0 + px(2.6 * u * k), cap_w, cap_h), a8(0x000000, a))
                        .corner_radii(px(1.8 * u)),
                );
            }
            // the block: its two slopes fall to the dip in the middle
            let (hi, mid, lo) = (0xf2f1e8, 0x9a998f, 0xcfcec4);
            window.paint_quad(
                fill(rect(x0 - px(0.5), y0 - px(0.5), cap_w + 1.0, cap_h + 1.0), rgb(0x0a0a0b))
                    .corner_radii(px(1.9 * u)),
            );
            let half = cap_h / 2.0;
            let top_half = gpui::quad(
                rect(x0, y0, cap_w, half),
                px(0.0),
                linear_gradient(180.0, linear_color_stop(rgb(hi), 0.0), linear_color_stop(rgb(mid), 1.0)),
                px(0.0),
                Hsla::transparent_black(),
                BorderStyle::Solid,
            )
            .corner_radii(gpui::Corners {
                top_left: px(1.6 * u),
                top_right: px(1.6 * u),
                bottom_left: px(0.0),
                bottom_right: px(0.0),
            });
            let bottom_half = gpui::quad(
                rect(x0, cy, cap_w, half),
                px(0.0),
                linear_gradient(180.0, linear_color_stop(rgb(mid), 0.0), linear_color_stop(rgb(lo), 1.0)),
                px(0.0),
                Hsla::transparent_black(),
                BorderStyle::Solid,
            )
            .corner_radii(gpui::Corners {
                top_left: px(0.0),
                top_right: px(0.0),
                bottom_left: px(1.6 * u),
                bottom_right: px(1.6 * u),
            });
            window.paint_quad(top_half);
            window.paint_quad(bottom_half);
            // the grip ridges: a dark groove and its lit edge, three above and three below the index
            let ridges = if big { 3 } else { 2 };
            for i in 1..=ridges {
                for sign in [-1.0f32, 1.0] {
                    let y = cy + px(sign * (2.2 + 2.6 * i as f32) * u);
                    window.paint_quad(fill(
                        rect(x0 + px(1.2 * u), y - px(0.4 * u), cap_w - 2.4 * u, 0.8 * u),
                        a8(0x000000, 0.34),
                    ));
                    window.paint_quad(fill(
                        rect(x0 + px(1.2 * u), y + px(0.4 * u), cap_w - 2.4 * u, 0.6 * u),
                        a8(0xffffff, 0.40),
                    ));
                }
            }
            // the sides: light at the left, shade at the right
            window.paint_quad(fill(rect(x0, y0 + px(1.5 * u), 0.9 * u, cap_h - 3.0 * u), a8(0xffffff, 0.45)));
            window.paint_quad(fill(
                rect(x0 + px(cap_w - 1.1 * u), y0 + px(1.5 * u), 1.1 * u, cap_h - 3.0 * u),
                a8(0x000000, 0.28),
            ));
            // the index line
            window.paint_quad(fill(rect(x0, cy - px(0.9 * u), cap_w, 1.8 * u), rgb(0x0c0c0c)));
        },
    )
    .w(px(w))
    .h(px(h))
}

/// The y (in pixels from the top of a fader `h` tall, cap `cap_h` tall) of the cap's center for a travel
pub fn cap_y(t: f64, h: f32, cap_h: f32) -> f32 {
    cap_h / 2.0 + (h - cap_h) * (1.0 - t.clamp(0.0, 1.0) as f32)
}

/// The printed scale of a fader: +10 ... -inf, at the fader's own positions (0 dB at 75 % of the travel)
pub fn fader_scale(h: f32, u: f32, big: bool) -> Div {
    let (cap_h, _) = cap_size(big, u);
    let marks: &[(f64, &str)] = if big {
        &[
            (10.0, "+10"),
            (5.0, "+5"),
            (0.0, "0"),
            (-5.0, "5"),
            (-10.0, "10"),
            (-20.0, "20"),
            (-30.0, "30"),
            (-40.0, "40"),
            (-60.0, "60"),
        ]
    } else {
        &[(10.0, "+10"), (0.0, "0"), (-10.0, "10"), (-20.0, "20"), (-40.0, "40")]
    };
    let mut d = div().relative().w(px(15.0 * u)).h(px(h));
    let mut last = -100.0;
    for (db, text) in marks {
        let y = cap_y(view::db_to_travel(*db), h, cap_h);
        if y - last < 7.5 * u {
            continue;
        }
        last = y;
        d = d.child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(y - 3.5 * u))
                .w(px(15.0 * u))
                .h(px(7.0 * u))
                .flex()
                .items_center()
                .justify_end()
                .gap(px(1.0 * u))
                .text_size(px(5.6 * u))
                .line_height(px(7.0 * u))
                .text_color(rgb(pal::LEGEND))
                .child(*text)
                .child(div().w(px(2.5 * u)).h(px(0.8 * u)).bg(rgb(pal::LEGEND))),
        );
    }
    d.child(
        div()
            .absolute()
            .left(px(0.0))
            .top(px(h - cap_h / 2.0 - 3.5 * u))
            .w(px(15.0 * u))
            .h(px(7.0 * u))
            .flex()
            .justify_end()
            .text_size(px(6.5 * u))
            .line_height(px(7.0 * u))
            .text_color(rgb(pal::LEGEND))
            .child("-\u{221e}"),
    )
}

/// Where a point of the meter's scale is, in a face `w` by `h`: `p` along the scale (0..1), `r` from the pivot
fn vu_at(p: f32, r: f32, w: f32, h: f32) -> (f32, f32) {
    let a = (-40.0 + 80.0 * p).to_radians();
    (w / 2.0 + a.sin() * r, h + 0.22 * vu_he(w, h) - a.cos() * r)
}

/// The height the meter's geometry is drawn for: the face's, or less when the face is too narrow for its arc
fn vu_he(w: f32, h: f32) -> f32 {
    h.min(w * 0.6)
}

/// The scale's radius in a face `w` by `h`
fn vu_scale_r(w: f32, h: f32) -> f32 {
    vu_he(w, h) * 1.12 * 0.80
}

/// The numbers of a meter's scale, to lay over its face: (position, text, red)
pub fn vu_numbers(marks: &[(f32, &'static str, bool)], w: f32, h: f32, u: f32, size_px: f32, dark: bool) -> Vec<Div> {
    marks
        .iter()
        .map(|(p, text, red)| {
            let (x, y) = vu_at(*p, vu_scale_r(w, h) + (size_px * 0.5 + 5.5) * u, w, h);
            div()
                .absolute()
                .left(px(x - 8.0 * u))
                .top(px(y - (size_px * 0.5 + 1.0) * u))
                .w(px(16.0 * u))
                .h(px((size_px + 2.0) * u))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(size_px * u))
                .line_height(px((size_px + 2.0) * u))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if *red {
                    0xb01410
                } else if dark {
                    0xe8e4d8
                } else {
                    0x1c1408
                }))
                .child(*text)
        })
        .collect()
}

/// The moving-coil meter: a black bezel, the paper lit from behind by its lamp (a warm glow that fades to the
/// corners), the scale arc (red from `red_from`) with its `ticks`, the tapered needle with its shadow at `position`
/// (0..1; it may go a little past the end), the cover over the movement and the glass's reflection. `w` and `h` are
/// in pixels, already scaled; `u` scales the strokes. `dark`: a black face (the compressor's meter)
pub fn vu_face(position: f32, red_from: f32, ticks: Vec<f32>, w: f32, h: f32, u: f32, dark: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let o = b.origin;
            let rect =
                |x: f32, y: f32, ww: f32, hh: f32| Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(ww), px(hh)));
            let plain = |bounds: Bounds<gpui::Pixels>, radius: f32, bg: gpui::Background| {
                gpui::quad(bounds, px(radius), bg, px(0.0), Hsla::transparent_black(), BorderStyle::Solid)
            };
            let alpha = |c: u32, a: f32| {
                let c = rgb(c);
                Rgba { r: c.r, g: c.g, b: c.b, a }
            };
            // the bezel, and the face inside it
            let m = 2.2 * u;
            window.paint_quad(plain(
                b,
                3.2 * u,
                linear_gradient(180.0, linear_color_stop(rgb(0x2c2d2f), 0.0), linear_color_stop(rgb(0x070708), 1.0))
                    .into(),
            ));
            let (fw, fh) = (w - 2.0 * m, h - 2.0 * m);
            let (paper_hi, paper_lo) = if dark { (0x2b2824, 0x0e0d0c) } else { (0xf3d48a, 0xd9963c) };
            window.paint_quad(plain(
                rect(m, m, fw, fh),
                1.8 * u,
                linear_gradient(180.0, linear_color_stop(rgb(paper_lo), 0.0), linear_color_stop(rgb(paper_hi), 1.0))
                    .into(),
            ));
            // the lamp behind the paper: light pooled low in the middle, layer over layer
            let glow = if dark { (0xffa040, 0.035) } else { (0xfff6c8, 0.11) };
            for i in 0..9 {
                let k = 1.0 - i as f32 / 9.0;
                let (gw, gh) = (fw * (0.25 + 0.75 * k), fh * (0.3 + 0.85 * k));
                let (gx, gy) = (m + (fw - gw) / 2.0, m + fh * 0.72 - gh / 2.0);
                let (y0, y1) = (gy.max(m), (gy + gh).min(m + fh));
                window.paint_quad(plain(
                    rect(gx, y0, gw, y1 - y0),
                    gw.min(y1 - y0) / 2.0,
                    alpha(glow.0, glow.1).into(),
                ));
            }
            // the corners fall into shadow
            let shade_a = if dark { 0.35 } else { 0.30 };
            window.paint_quad(plain(
                rect(m, m, fw, fh * 0.45),
                1.8 * u,
                linear_gradient(
                    180.0,
                    linear_color_stop(alpha(0x3a1c00, shade_a), 0.0),
                    linear_color_stop(alpha(0x3a1c00, 0.0), 1.0),
                )
                .into(),
            ));
            for (x, angle) in [(m, 90.0), (m + fw * 0.78, 270.0)] {
                window.paint_quad(plain(
                    rect(x, m, fw * 0.22, fh),
                    1.8 * u,
                    linear_gradient(
                        angle,
                        linear_color_stop(alpha(0x3a1c00, shade_a * 0.8), 0.0),
                        linear_color_stop(alpha(0x3a1c00, 0.0), 1.0),
                    )
                    .into(),
                ));
            }
            let at = |p: f32, r: f32| {
                let (x, y) = vu_at(p, r, w, h);
                point(o.x + px(x), o.y + px(y))
            };
            let he = vu_he(w, h);
            let radius = he * 1.12;
            let scale_r = vu_scale_r(w, h);
            let ink = if dark { 0xe8e4d8 } else { 0x1c1408 };
            for (from, to, color, width) in [(0.0, red_from, ink, 0.9), (red_from, 1.0, 0xb01410, 2.4)] {
                if to <= from {
                    continue;
                }
                let mut pb = PathBuilder::stroke(px(width * u));
                // the red zone is a band over the scale's line
                let r = if color == ink { scale_r } else { scale_r + 1.2 * u };
                pb.move_to(at(from, r));
                let mut p = from;
                while p < to {
                    p = (p + 0.02).min(to);
                    pb.line_to(at(p, r));
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgb(color));
                }
            }
            for p in &ticks {
                let mut pb = PathBuilder::stroke(px(0.9 * u));
                pb.move_to(at(*p, scale_r));
                pb.line_to(at(*p, scale_r + 4.0 * u));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgb(if *p > red_from { 0xb01410 } else { ink }));
                }
            }
            // the needle: tapered, from under the cover to a little past the scale, with its shadow on the paper
            let pos = position.clamp(0.0, 1.06);
            let angle = (-40.0 + 80.0 * pos).to_radians();
            let cover_h = fh * 0.20;
            let from = ((he * 0.22 + m + 0.5 * u) / angle.cos()).max(radius * 0.2);
            let to = scale_r + 4.5 * u;
            let (nx, ny) = (angle.cos(), angle.sin());
            let blade = |dx: f32, dy: f32, base: f32, tip: f32, color: Rgba| {
                let (p0, p1) = (at(pos, from), at(pos, to));
                let off = |p: gpui::Point<gpui::Pixels>, half: f32, sign: f32| {
                    point(p.x + px(dx + sign * nx * half), p.y + px(dy + sign * ny * half))
                };
                let mut pb = PathBuilder::fill();
                pb.move_to(off(p0, base, 1.0));
                pb.line_to(off(p1, tip, 1.0));
                pb.line_to(off(p1, tip, -1.0));
                pb.line_to(off(p0, base, -1.0));
                pb.close();
                (pb.build(), color)
            };
            let shadow = blade(1.4 * u, 1.6 * u, 0.9 * u, 0.5 * u, alpha(0x000000, if dark { 0.5 } else { 0.22 }));
            let needle = blade(0.0, 0.0, 0.85 * u, 0.3 * u, if dark { rgb(0xf4f0e6) } else { rgb(0x16100a) });
            for (path, color) in [shadow, needle] {
                if let Ok(path) = path {
                    window.paint_path(path, color);
                }
            }
            // the cover over the movement, at the foot of the face
            let cw = fw * 0.36;
            window.paint_quad(
                gpui::quad(
                    rect(m + (fw - cw) / 2.0, m + fh - cover_h, cw, cover_h + 0.5),
                    px(0.0),
                    linear_gradient(
                        180.0,
                        linear_color_stop(rgb(0x2a2a2c), 0.0),
                        linear_color_stop(rgb(0x0c0c0d), 1.0),
                    ),
                    px(0.0),
                    Hsla::transparent_black(),
                    BorderStyle::Solid,
                )
                .corner_radii(gpui::Corners {
                    top_left: px(2.5 * u),
                    top_right: px(2.5 * u),
                    bottom_left: px(0.0),
                    bottom_right: px(0.0),
                }),
            );
            // the glass: a soft reflection across the top
            window.paint_quad(plain(
                rect(m, m, fw, fh * 0.42),
                1.8 * u,
                linear_gradient(
                    180.0,
                    linear_color_stop(alpha(0xffffff, 0.16), 0.0),
                    linear_color_stop(alpha(0xffffff, 0.0), 1.0),
                )
                .into(),
            ));
        },
    )
    .w(px(w))
    .h(px(h))
}

/// The needle's travel for a level in dB: proportional to the voltage, +3 VU at the end
pub fn vu_position(db: f32) -> f32 {
    super::desk::vu_position(db)
}

/// The VU's ticks, in VU
pub fn vu_ticks() -> Vec<f32> {
    [-20.0, -10.0, -7.0, -5.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0].iter().map(|d| vu_position(*d)).collect()
}

/// The VU needle's step: it integrates over 300 ms (the VU standard: 99 % in 300 ms), the peak reading attacks at
/// once and falls slowly. The engine already smooths the RMS, VU and K readings, so those only get a light smoothing
pub fn needle_step(now: f32, target: f32, dt: f32, peak: bool) -> f32 {
    let tau = if peak { if target > now { 0.005 } else { 0.30 } } else { 0.02 };
    now + (target - now) * (1.0 - (-dt / tau).exp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needle_falls_slowly_in_peak_and_rises_at_once() {
        let up = needle_step(0.0, 1.0, 0.016, true);
        assert!(up > 0.9, "{up}");
        let down = needle_step(1.0, 0.0, 0.016, true);
        assert!(down > 0.9, "{down}");
    }

    #[test]
    fn the_e_series_wears_black_knobs() {
        assert_eq!(Cap::eq(pal::RED, true), Cap::Black(pal::RED));
        assert_eq!(Cap::eq(pal::RED, false), Cap::Solid(pal::RED));
    }
}
