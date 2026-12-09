//! The gear of the top bar (09/12): the pieces the transport remote, the display window, the LED meters and the page
//! selector are made of, in the desk's own palette (`ssl::pal`): ivory key caps that light in a color, engraved
//! capitals, dark glass with seven-segment digits, lit annunciators. Everything is vector, no images.

use gpui::{
    AnyView, App, AppContext, Context, Div, ElementId, FontWeight, IntoElement, PathBuilder, Render, Rgba,
    SharedString, Stateful, Window, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
};
use gpui_component::tooltip::Tooltip;

use super::desk::{rgb, shade};
use super::ssl::pal;

/// The cap of a transport key
pub const KEY_W: f32 = 34.0;
pub const KEY_H: f32 = 28.0;

/// The dim of an annunciator that is off, and of the glass's unlit digits
const OFF_TEXT: u32 = 0x4b5852;
const OFF_LED: u32 = 0x1d2823;

fn with_alpha(hex: u32, a: f32) -> Rgba {
    let c = rgb(hex);
    Rgba { r: c.r, g: c.g, b: c.b, a }
}

/// A tooltip with a text made at draw time (a value in it), off when the preference says so
pub fn tip_text(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| {
        if crate::ui::tooltips() { Tooltip::new(text.clone()).build(window, cx) } else { cx.new(|_| NoTip).into() }
    }
}

struct NoTip;
impl Render for NoTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

// --- glyphs -------------------------------------------------------------------------------------------------------

/// What a key's cap shows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Rewind,
    Stop,
    Play,
    Record,
    Loop,
    Speaker,
    SpeakerOff,
}

/// A glyph painted in `color`, in a square of `size` pixels
pub fn glyph(kind: Glyph, color: u32, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (ox, oy) = (b.origin.x, b.origin.y);
            let at = |x: f32, y: f32| point(ox + px(x * size), oy + px(y * size));
            let color = rgb(color);
            let poly = |pts: &[(f32, f32)], window: &mut Window| {
                let mut pb = PathBuilder::fill();
                for (i, (x, y)) in pts.iter().enumerate() {
                    if i == 0 { pb.move_to(at(*x, *y)) } else { pb.line_to(at(*x, *y)) }
                }
                pb.close();
                if let Ok(p) = pb.build() {
                    window.paint_path(p, color);
                }
            };
            let line = |pts: &[(f32, f32)], width: f32, window: &mut Window| {
                let mut pb = PathBuilder::stroke(px(width));
                for (i, (x, y)) in pts.iter().enumerate() {
                    if i == 0 { pb.move_to(at(*x, *y)) } else { pb.line_to(at(*x, *y)) }
                }
                if let Ok(p) = pb.build() {
                    window.paint_path(p, color);
                }
            };
            match kind {
                Glyph::Rewind => {
                    poly(&[(0.12, 0.2), (0.26, 0.2), (0.26, 0.8), (0.12, 0.8)], window);
                    poly(&[(0.88, 0.2), (0.88, 0.8), (0.3, 0.5)], window);
                }
                Glyph::Stop => poly(&[(0.22, 0.22), (0.78, 0.22), (0.78, 0.78), (0.22, 0.78)], window),
                Glyph::Play => poly(&[(0.28, 0.14), (0.28, 0.86), (0.88, 0.5)], window),
                Glyph::Record => {
                    let pts: Vec<(f32, f32)> = (0..28)
                        .map(|i| {
                            let a = i as f32 / 28.0 * std::f32::consts::TAU;
                            (0.5 + 0.31 * a.cos(), 0.5 + 0.31 * a.sin())
                        })
                        .collect();
                    poly(&pts, window);
                }
                Glyph::Loop => {
                    line(&[(0.12, 0.6), (0.12, 0.32), (0.7, 0.32)], 1.6, window);
                    poly(&[(0.68, 0.12), (0.68, 0.52), (0.92, 0.32)], window);
                    line(&[(0.88, 0.4), (0.88, 0.68), (0.3, 0.68)], 1.6, window);
                    poly(&[(0.32, 0.48), (0.32, 0.88), (0.08, 0.68)], window);
                }
                Glyph::Speaker | Glyph::SpeakerOff => {
                    poly(&[(0.1, 0.38), (0.28, 0.38), (0.5, 0.18), (0.5, 0.82), (0.28, 0.62), (0.1, 0.62)], window);
                    if kind == Glyph::Speaker {
                        for r in [0.2f32, 0.36] {
                            let arc: Vec<(f32, f32)> = (0..=8)
                                .map(|i| {
                                    let a = (-42.0 + 84.0 * i as f32 / 8.0).to_radians();
                                    (0.5 + r * a.cos(), 0.5 + r * a.sin())
                                })
                                .collect();
                            line(&arc, 1.4, window);
                        }
                    } else {
                        line(&[(0.64, 0.38), (0.9, 0.62)], 1.6, window);
                        line(&[(0.64, 0.62), (0.9, 0.38)], 1.6, window);
                    }
                }
            }
        },
    )
    .w(px(size))
    .h(px(size))
}

// --- keys ---------------------------------------------------------------------------------------------------------

/// A transport key: an ivory cap with its glyph, lit in `lit`'s color while it is on
pub fn transport_key(id: impl Into<ElementId>, kind: Glyph, lit: Option<u32>) -> Stateful<Div> {
    let (top, bottom, edge, ink) = match lit {
        Some(led) => (shade(led, 125.0), shade(led, 78.0), shade(led, 52.0), 0xffffff),
        None => {
            (rgb(0xe0decf), rgb(0xa9a79b), rgb(pal::SHADOW), if kind == Glyph::Record { 0xa8332c } else { pal::INK })
        }
    };
    div()
        .id(id.into())
        .w(px(KEY_W))
        .h(px(KEY_H))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(edge)
        .bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0)))
        .cursor_pointer()
        .active(|s| s.opacity(0.85))
        .child(glyph(kind, ink, 14.0))
}

/// A small ivory key with a word (TAP, SAVE): lit in `led` while `on`
pub fn word_key(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    led: u32,
    w: f32,
    h: f32,
) -> Stateful<Div> {
    let (top, bottom, edge, ink) = if on {
        (shade(led, 125.0), shade(led, 78.0), shade(led, 52.0), 0xffffff)
    } else {
        (rgb(0xe0decf), rgb(0xa9a79b), rgb(pal::SHADOW), pal::INK)
    };
    div()
        .id(id.into())
        .w(px(w))
        .h(px(h))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(2.))
        .border_1()
        .border_color(edge)
        .bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0)))
        .text_size(px(7.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(ink))
        .cursor_pointer()
        .active(|s| s.opacity(0.85))
        .child(label.into())
}

/// A key of the toolbar: the program's icon, pressed in and lit under it while its screen is open
pub fn tool_key(id: &'static str, icon: &'static str, on: bool, help: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(3.))
        .border_b_2()
        .border_color(if on { rgb(pal::LED_GREEN) } else { with_alpha(0, 0.0).into() })
        .bg(if on { rgb(pal::SHADOW) } else { with_alpha(pal::SHADOW, 0.0) })
        .hover(|s| s.bg(rgb(pal::PANEL_HI)))
        .cursor_pointer()
        .tooltip(crate::screens::piano_roll::kit::tip(help))
        .child(crate::ui::icon(icon))
}

/// A thin divider between groups: a dark line and the panel's light edge beside it
pub fn divider(h: f32) -> Div {
    div()
        .flex_none()
        .w(px(2.))
        .h(px(h))
        .mx(px(3.))
        .border_l_1()
        .border_color(rgb(pal::SHADOW))
        .border_r_1()
        .border_color(with_alpha(0xffffff, 0.07))
}

/// The page selector's position: a cap in a recessed slot, lit green on the active one
pub fn selector_key(id: &'static str, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    let (top, bottom) = (rgb(0xe0decf), rgb(0xa9a79b));
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .h(px(20.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .rounded(px(2.))
        .text_size(px(8.5))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0)))
                .border_1()
                .border_color(rgb(pal::SHADOW))
                .text_color(rgb(pal::INK))
        })
        .when(!active, |d| {
            d.border_1()
                .border_color(with_alpha(0, 0.0))
                .text_color(rgb(pal::LEGEND_DIM))
                .hover(|s| s.text_color(rgb(pal::LEGEND)))
        })
        .child(div().size(px(4.)).rounded(px(2.)).bg(rgb(if active { pal::LED_GREEN } else { 0x2a2d2f })))
        .child(label.into())
}

/// The recessed slot the selector's caps sit in
pub fn slot() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(3.))
        .bg(rgb(pal::SHADOW))
        .border_1()
        .border_color(rgb(0x4a4d51))
}

// --- the display --------------------------------------------------------------------------------------------------

/// The window of dark glass: the bezel round it, and the glass lit at its edge in the state's color
pub fn window_frame(edge: Option<u32>, content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .p(px(2.))
        .rounded(px(6.))
        .bg(rgb(pal::SHADOW))
        .border_1()
        .border_color(rgb(0x55595e))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .px(px(9.))
                .h(px(40.))
                .rounded(px(4.))
                .border_1()
                .border_color(match edge {
                    Some(e) => with_alpha(e, 0.7),
                    None => with_alpha(0x2c3a34, 1.0),
                })
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0x0d1512), 0.0),
                    linear_color_stop(rgb(0x050807), 1.0),
                ))
                .child(content),
        )
}

/// A thin vertical rule in the glass
pub fn glass_rule() -> Div {
    div().flex_none().w(px(1.)).h(px(26.)).bg(with_alpha(0x2f423a, 1.0))
}

/// A tiny legend printed under a value in the glass
pub fn glass_legend(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_size(px(6.5))
        .line_height(px(8.))
        .font_weight(FontWeight::BOLD)
        .text_color(with_alpha(color, 0.75))
        .child(text.into())
}

/// An annunciator: a lamp and a short capital word (and a value), lit in `led` while on, dim but clickable while off
pub fn chip(
    id: impl Into<ElementId>,
    legend: impl Into<SharedString>,
    value: Option<String>,
    on: bool,
    led: u32,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_row()
        .flex_none()
        .items_center()
        .gap(px(3.))
        .w(px(70.))
        .h(px(16.))
        .px(px(4.))
        .rounded(px(2.))
        .bg(if on { with_alpha(led, 0.13) } else { with_alpha(0xffffff, 0.0) })
        .hover(|s| s.bg(with_alpha(0xffffff, 0.07)))
        .cursor_pointer()
        .text_size(px(7.5))
        .font_weight(FontWeight::BOLD)
        .text_color(if on { rgb(led) } else { rgb(OFF_TEXT) })
        .child(div().flex_none().size(px(4.)).rounded(px(2.)).bg(if on { rgb(led) } else { rgb(OFF_LED) }))
        .child(div().child(legend.into()))
        .children(value.map(|v| div().flex_1().flex().justify_end().child(v)))
}

/// Seven-segment text `h` pixels high: digits, `:` `.` `-` `/` and spaces; the unlit segments show faintly
pub fn seg_text(text: &str, h: f32, color: u32) -> impl IntoElement {
    let chars: Vec<char> = text.chars().collect();
    let w: f32 = chars.iter().map(|ch| cell_w(*ch, h)).sum();
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let on = rgb(color);
            let ghost = with_alpha(color, 0.09);
            let pen = (h * 0.12).max(1.1);
            let dw = h * 0.5;
            let slant = h * 0.07;
            let mut x = b.origin.x.as_f32();
            let y = b.origin.y.as_f32();
            let stroke = |p: (f32, f32), q: (f32, f32), c: Rgba, window: &mut Window| {
                let mut pb = PathBuilder::stroke(px(pen));
                pb.move_to(point(px(p.0), px(p.1)));
                pb.line_to(point(px(q.0), px(q.1)));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, c);
                }
            };
            let dot = |cx: f32, cy: f32, window: &mut Window| {
                let r = pen * 0.62;
                window.paint_quad(
                    fill(gpui::Bounds::new(point(px(cx - r), px(cy - r)), gpui::size(px(2.0 * r), px(2.0 * r))), on)
                        .corner_radii(px(r * 0.4)),
                );
            };
            for ch in chars.iter() {
                let cw = cell_w(*ch, h);
                match ch {
                    '0'..='9' | '-' => {
                        const SEG: [u8; 10] = [
                            0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
                            0b1111111, 0b1101111,
                        ];
                        let bits = if *ch == '-' { 0b1000000 } else { SEG[*ch as usize - '0' as usize] };
                        // each segment a hexagon, the whole leaning to the right at the top
                        let t = pen * 1.15;
                        let ct = t / 2.0;
                        let gap = ct * 1.05;
                        let (yt, ym, yb) = (y + ct, y + h / 2.0, y + h - ct);
                        let (xl, xr) = (x + ct, x + dw - ct);
                        let lean = |px_: f32, py: f32| point(px(px_ + slant * (1.0 - (py - y) / h)), px(py));
                        let hex = |pts: [(f32, f32); 6], c: Rgba, window: &mut Window| {
                            let mut pb = PathBuilder::fill();
                            for (i, (a, b)) in pts.iter().enumerate() {
                                if i == 0 { pb.move_to(lean(*a, *b)) } else { pb.line_to(lean(*a, *b)) }
                            }
                            pb.close();
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, c);
                            }
                        };
                        let horiz = |cy: f32| {
                            let (x0, x1) = (xl + gap, xr - gap);
                            [(x0 - ct, cy), (x0, cy - ct), (x1, cy - ct), (x1 + ct, cy), (x1, cy + ct), (x0, cy + ct)]
                        };
                        let vert = |cx: f32, y0: f32, y1: f32| {
                            let (y0, y1) = (y0 + gap, y1 - gap);
                            [(cx, y0 - ct), (cx + ct, y0), (cx + ct, y1), (cx, y1 + ct), (cx - ct, y1), (cx - ct, y0)]
                        };
                        let segs = [
                            horiz(yt),
                            vert(xr, yt, ym),
                            vert(xr, ym, yb),
                            horiz(yb),
                            vert(xl, ym, yb),
                            vert(xl, yt, ym),
                            horiz(ym),
                        ];
                        for (j, pts) in segs.into_iter().enumerate() {
                            hex(pts, if bits & (1 << j) != 0 { on } else { ghost }, window);
                        }
                    }
                    '.' => dot(x + cw * 0.45, y + h - pen * 0.6, window),
                    ':' => {
                        dot(x + cw * 0.5, y + h * 0.32, window);
                        dot(x + cw * 0.5, y + h * 0.7, window);
                    }
                    '/' => stroke((x + cw * 0.8, y + h * 0.05), (x + cw * 0.2, y + h * 0.95), on, window),
                    _ => {}
                }
                x += cw;
            }
        },
    )
    .w(px(w))
    .h(px(h))
}

fn cell_w(ch: char, h: f32) -> f32 {
    match ch {
        '.' => h * 0.3,
        ':' => h * 0.36,
        '/' => h * 0.55,
        ' ' => h * 0.4,
        _ => h * 0.5 + h * 0.22,
    }
}

// --- meters -------------------------------------------------------------------------------------------------------

/// A short LED bar meter with its tiny legend over it: green, then amber, red on the last two
pub fn led_meter(
    id: &'static str,
    legend: impl Into<SharedString>,
    help: &'static str,
    fraction: f32,
) -> impl IntoElement {
    const SEGS: usize = 10;
    let lit = (fraction.clamp(0.0, 1.0) * SEGS as f32).round() as usize;
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(2.))
        .tooltip(crate::screens::piano_roll::kit::tip(help))
        .child(
            div()
                .text_size(px(6.5))
                .line_height(px(8.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(pal::LEGEND_DIM))
                .child(legend.into()),
        )
        .child(
            div()
                .flex()
                .gap(px(1.))
                .p(px(2.))
                .rounded(px(2.))
                .bg(rgb(0x101211))
                .border_1()
                .border_color(rgb(pal::SHADOW))
                .children((0..SEGS).map(move |i| {
                    let color = if i >= SEGS - 1 {
                        pal::LED_RED
                    } else if i >= SEGS - 3 {
                        pal::LED_AMBER
                    } else {
                        pal::LED_GREEN
                    };
                    div().w(px(4.)).h(px(8.)).rounded(px(0.8)).bg(if i < lit { rgb(color) } else { rgb(0x252a27) })
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_wider_than_its_dot() {
        assert!(cell_w('8', 20.0) > cell_w('.', 20.0));
    }
}
