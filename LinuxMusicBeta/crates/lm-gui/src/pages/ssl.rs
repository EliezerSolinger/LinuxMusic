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
    pub const PANEL_HI: u32 = 0x43464a;
    pub const PANEL_LO: u32 = 0x34373a;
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
            let disc = |r: f32| Bounds::new(point(c.x - px(r), c.y - px(r)), size(px(2.0 * r), px(2.0 * r)));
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
            // the knob's shadow on the panel, then its skirt
            let sh = point(c.x + px(1.2 * u), c.y + px(1.6 * u));
            window.paint_quad(
                fill(Bounds::new(point(sh.x - px(r + 0.8 * u), sh.y - px(r + 0.8 * u)), size(px(2.0 * r + 1.6 * u), px(2.0 * r + 1.6 * u))), gpui::rgba(0x00000055))
                    .corner_radii(px(r + 0.8 * u)),
            );
            window.paint_quad(fill(disc(r + 0.6 * u), rgb(0x0e0f10)).corner_radii(px(r + 0.6 * u)));
            let cr = r - 1.2 * u;
            let grad = |hi: gpui::Rgba, lo: gpui::Rgba, rr: f32| {
                gpui::quad(
                    disc(rr),
                    px(rr),
                    linear_gradient(135.0, linear_color_stop(hi, 0.0), linear_color_stop(lo, 1.0)),
                    px(0.0),
                    Hsla::transparent_black(),
                    BorderStyle::Solid,
                )
                .corner_radii(px(rr))
            };
            let dim = if enabled { 1.0 } else { 0.6 };
            match cap {
                // the E series' knob: black, with a colored band
                Cap::Black(band) => {
                    window.paint_quad(grad(rgb(if enabled { 0x4a4c50 } else { 0x303236 }), rgb(0x161719), cr));
                    let br = cr * 0.62;
                    window.paint_quad(gpui::quad(
                        disc(br),
                        px(br),
                        Hsla::transparent_black(),
                        px(1.6 * u),
                        if enabled { rgb(band) } else { shade(band, 50.0) },
                        BorderStyle::Solid,
                    ));
                }
                // the module's knob: a light grey body and the colored cap on its top
                Cap::Solid(col) => {
                    window.paint_quad(grad(shade(pal::BODY, 112.0 * dim), shade(pal::BODY, 66.0 * dim), cr));
                    let ir = cr * 0.66;
                    // the body's knurl: fine radial grooves between the cap and the edge
                    for k in 0..28 {
                        let a = (k as f32 / 28.0) * std::f32::consts::TAU;
                        let (sn, cs) = a.sin_cos();
                        let mut pb = PathBuilder::stroke(px(0.55 * u));
                        pb.move_to(point(c.x + px(sn * (ir + 0.8 * u)), c.y - px(cs * (ir + 0.8 * u))));
                        pb.line_to(point(c.x + px(sn * (cr - 0.5 * u)), c.y - px(cs * (cr - 0.5 * u))));
                        if let Ok(p) = pb.build() {
                            window.paint_path(p, gpui::rgba(0x00000030));
                        }
                    }
                    window.paint_quad(fill(disc(ir + 0.5 * u), shade(pal::BODY, 50.0 * dim)).corner_radii(px(ir + 0.5 * u)));
                    window.paint_quad(grad(shade(col, 122.0 * dim), shade(col, 78.0 * dim), ir));
                }
            }
            // the indicator: across the cap in white (dark on a light cap), down the body in black
            let (on_cap, on_body, split) = match cap {
                Cap::Black(_) => (0xf2f2f2, 0xf2f2f2, 1.0),
                Cap::Solid(_) => (if cap.dark() { 0xf8f8f8 } else { 0x1a1a1a }, 0x1a1a1a, 0.66),
            };
            for (from, to, color) in [(0.12, split, on_cap), (split, 1.0, on_body)] {
                if to <= from {
                    continue;
                }
                let mut pb = PathBuilder::stroke(px(1.7 * u));
                pb.move_to(arc_point(c, t, cr * from));
                pb.line_to(arc_point(c, t, cr * to - 0.3 * u));
                if let Ok(p) = pb.build() {
                    window.paint_path(p, rgb(if enabled { color } else { 0x8a8f96 }));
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
                .bg(linear_gradient(180.0, linear_color_stop(rgb(0xdcdacd), 0.0), linear_color_stop(rgb(0xa9a79b), 1.0)))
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
    ((if big { 26.0 } else { 20.0 }) * u, (if big { 20.0 } else { 16.0 }) * u)
}

/// A fader (the small or the big one): a slot and the cap with its line. `t` is the travel, `h` and `w` the size in
/// pixels already scaled
pub fn fader(t: f64, h: f32, w: f32, u: f32, big: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (cap_h, cap_w) = cap_size(big, u);
            let cx = b.origin.x + b.size.width / 2.0;
            let top = b.origin.y + px(cap_h / 2.0);
            let travel = (h - cap_h).max(1.0);
            let slot = Bounds::new(point(cx - px(1.4 * u), top), size(px(2.8 * u), px(travel)));
            window.paint_quad(fill(slot, rgb(0x0c0d0e)).corner_radii(px(1.4 * u)));
            let cy = top + px(travel * (1.0 - t.clamp(0.0, 1.0) as f32));
            let body = Bounds::new(point(cx - px(cap_w / 2.0), cy - px(cap_h / 2.0)), size(px(cap_w), px(cap_h)));
            window.paint_quad(gpui::quad(
                body,
                px(2.0 * u),
                linear_gradient(180.0, linear_color_stop(rgb(0xe4e3d9), 0.0), linear_color_stop(rgb(0x9f9e94), 1.0)),
                px(1.0),
                rgb(0x0a0a0b),
                BorderStyle::Solid,
            ));
            window.paint_quad(fill(
                Bounds::new(
                    point(cx - px(cap_w / 2.0 - 1.5 * u), cy - px(0.9 * u)),
                    size(px(cap_w - 3.0 * u), px(1.8 * u)),
                ),
                rgb(0x141414),
            ));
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

/// The moving-coil meter's face: paper, a scale arc (red from `red_from`), `ticks` and the needle at `position`
/// (0..1; the needle may go a little past the end). `w` and `h` are in pixels, already scaled; `u` scales the strokes
pub fn vu_face(position: f32, red_from: f32, ticks: Vec<f32>, w: f32, h: f32, u: f32, dark: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            window.paint_quad(gpui::quad(
                b,
                px(3.0 * u),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgb(if dark { 0x2a2c2e } else { pal::PAPER_HI }), 0.0),
                    linear_color_stop(rgb(if dark { 0x121314 } else { pal::PAPER_LO }), 1.0),
                ),
                px(1.0),
                rgb(0x141619),
                BorderStyle::Solid,
            ));
            let pivot = point(b.origin.x + b.size.width / 2.0, b.origin.y + b.size.height + px(h * 0.22));
            let radius = h * 1.12;
            let at = |p: f32, r: f32| {
                let a = (-46.0 + 92.0 * p).to_radians();
                point(pivot.x + px(a.sin() * r), pivot.y - px(a.cos() * r))
            };
            let scale_r = radius * 0.80;
            let ink = if dark { 0xe8e8e2 } else { 0x1e1e1e };
            for (from, to, color, width) in [(0.0, red_from, ink, 1.0), (red_from, 1.0, 0xc81e1e, 2.6)] {
                if to <= from {
                    continue;
                }
                let mut pb = PathBuilder::stroke(px(width * u));
                pb.move_to(at(from, scale_r));
                let mut p = from;
                while p < to {
                    p = (p + 0.02).min(to);
                    pb.line_to(at(p, scale_r));
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgb(color));
                }
            }
            for p in &ticks {
                let mut pb = PathBuilder::stroke(px(1.0 * u));
                pb.move_to(at(*p, scale_r));
                pb.line_to(at(*p, scale_r + 4.0 * u));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgb(if *p > red_from { 0xc81e1e } else { ink }));
                }
            }
            // the needle, from the bottom edge of the face to a little past the scale
            let pos = position.clamp(0.0, 1.06);
            let angle = (-46.0 + 92.0 * pos).to_radians();
            let from = (h * 0.22 / angle.cos() + 1.5 * u).max(radius * 0.28);
            let mut pb = PathBuilder::stroke(px(1.2 * u));
            pb.move_to(at(pos, from));
            pb.line_to(at(pos, scale_r + 4.5 * u));
            if let Ok(path) = pb.build() {
                window.paint_path(path, rgb(if dark { 0xf4f4f0 } else { 0x0f0f0f }));
            }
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
    let tau = if peak {
        if target > now { 0.005 } else { 0.30 }
    } else {
        0.02
    };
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
