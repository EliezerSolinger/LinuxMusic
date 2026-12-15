//! The pieces of the desk shared by the strips and the page (the send button and arrow, the plain knob, the effect LEDs,
//! the ghost channel), drawn as the legacy draws them (legado/src/gui: MixerChannelView.cpp, widgets/DeskKnob.cpp and
//! the desk's rules in data/themes/default/style.css): the same sizes in pixels, the same colors.
//!
//! The desk keeps the legacy's colors in both themes, as hardware keeps its colors in any room: they are the desk's
//! own, not the interface's (decisoes-autonomas.md, "A mesa de mixagem"). Everything else of the page takes the theme.

use gpui::{
    BorderStyle, Bounds, Div, IntoElement, PathBuilder, Rgba, Stateful, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgba, size,
};

/// The desk's colors (style.css and the C++ sources), 0xRRGGBB
pub mod col {
    pub const STROKE_INNER: u32 = 0x0c0d0f;
    pub const TEXT: u32 = 0xd1d8e4;
    pub const DIM: u32 = 0x8c96a3;
    pub const BUTTON_BORDER: u32 = 0x080b12;
    pub const GREEN_LED: u32 = 0x4afd85;
    pub const LED_OFF: u32 = 0x326e48;
    pub const LED_EMPTY: u32 = 0x1e2227;
    pub const LED_RED: u32 = 0xdc3c3c;
    // The knobs' caps, after their sections, as on Soundcraft and SSL desks
    pub const RED: u32 = 0xb02c2c;
    pub const GREY: u32 = 0x60666e;
    pub const PAN: u32 = 0x969ca4;
    pub const BUS: u32 = 0x3c4046;
    // The meters' gradient (lmms--gui--Fader)
}

/// Sizes in pixels (the legacy's constants)
pub const STRIP_W: f32 = 58.0;

pub fn rgb(hex: u32) -> Rgba {
    gpui::rgb(hex)
}

/// A color made lighter (`factor` > 100) or darker (< 100), as QColor::lighter and darker
pub fn shade(hex: u32, factor: f32) -> Rgba {
    let c = rgb(hex);
    let f = factor / 100.0;
    Rgba { r: (c.r * f).min(1.0), g: (c.g * f).min(1.0), b: (c.b * f).min(1.0), a: 1.0 }
}

fn glass() -> gpui::Background {
    // light mode: flat (the gradient costs the GPU of an old machine a blend per button and says nothing)
    if lm_gui_plugins::pace::light_now() {
        return rgba(0x1d2025aa).into();
    }
    // the buttons' gradient: light at the top, dark at the bottom
    linear_gradient(180.0, linear_color_stop(rgba(0x3a3f4633), 0.0), linear_color_stop(rgba(0x10131766), 1.0))
}

fn lit(top: u32, bottom: u32) -> gpui::Background {
    if lm_gui_plugins::pace::light_now() {
        return rgb(bottom).into();
    }
    linear_gradient(180.0, linear_color_stop(rgb(top), 0.0), linear_color_stop(rgb(bottom), 1.0))
}

/// The plain knob (Knob Small17 and Bright26): a dark disc with a light ring and a pointer
pub fn plain_knob(t: f64, d: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let center = b.center();
            let r = d / 2.0 - 1.0;
            let disc = Bounds::new(point(center.x - px(r), center.y - px(r)), size(px(2.0 * r), px(2.0 * r)));
            window.paint_quad(gpui::quad(disc, px(r), rgb(0x23272c), px(1.0), rgb(0x5a626c), BorderStyle::Solid));
            let a = ((t.clamp(0.0, 1.0) - 0.5) * 270.0).to_radians() as f32;
            let mut pb = PathBuilder::stroke(px(1.5));
            pb.move_to(point(center.x + px(a.sin() * r * 0.25), center.y - px(a.cos() * r * 0.25)));
            pb.line_to(point(center.x + px(a.sin() * (r - 1.0)), center.y - px(a.cos() * (r - 1.0))));
            if let Ok(p) = pb.build() {
                window.paint_path(p, rgb(col::GREEN_LED));
            }
        },
    )
    .size(px(d))
}

/// An effect slot's state, for the LEDs and the list
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    On,
    Off,
    Corrupted,
}

pub const SLOTS: usize = 5;
pub const LED_W: f32 = 11.0;
pub const LED_H: f32 = 5.0;
pub const LED_PITCH: f32 = LED_H + 2.0;

/// An effect LED's color (EffectLeds): empty, on, off, or red for corrupted audio
pub fn slot_color(state: Option<Slot>) -> u32 {
    match state {
        None => col::LED_EMPTY,
        Some(Slot::On) => col::GREEN_LED,
        Some(Slot::Off) => col::LED_OFF,
        Some(Slot::Corrupted) => col::LED_RED,
    }
}

/// The needle's travel for a level in dB (VU): proportional to the voltage, +3 VU at the end
pub fn vu_position(db: f32) -> f32 {
    10f32.powf(db / 20.0) / 10f32.powf(3.0 / 20.0)
}

/// The goniometer: mid up, side sideways, the latest points brightest
pub fn goniometer(points: Vec<(f32, f32)>, w: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            window.paint_quad(fill(b, rgb(0x0c0d0f)));
            let c = b.center();
            let r = b.size.height.as_f32() / 2.0 - 2.0;
            for (from, to) in [((0.0, -r), (0.0, r)), ((-r, 0.0), (r, 0.0)), ((-r, -r), (r, r)), ((r, -r), (-r, r))] {
                let mut pb = PathBuilder::stroke(px(1.0));
                pb.move_to(point(c.x + px(from.0), c.y + px(from.1)));
                pb.line_to(point(c.x + px(to.0), c.y + px(to.1)));
                if let Ok(p) = pb.build() {
                    window.paint_path(p, rgb(0x282d32));
                }
            }
            let n = points.len().max(1) as f32;
            for (i, (side, mid)) in points.iter().enumerate() {
                let x = (-side * r).clamp(-r, r);
                let y = (mid * r).clamp(-r, r);
                let alpha = 0.15 + 0.6 * i as f32 / n;
                let mut color = rgb(col::GREEN_LED);
                color.a = alpha;
                window.paint_quad(fill(Bounds::new(point(c.x + px(x), c.y - px(y)), size(px(1.2), px(1.2))), color));
            }
        },
    )
    .w(px(w))
    .h(px(56.))
}

/// The correlation of left and right: +1 mono, 0 wide, below 0 they cancel
pub fn correlation(v: f32, w: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            window.paint_quad(fill(b, rgb(0x0c0d0f)));
            let center = b.origin.x + b.size.width / 2.0;
            let at = center + (b.size.width / 2.0 - px(1.0)) * v.clamp(-1.0, 1.0);
            let (x0, x1) = if at < center { (at, center) } else { (center, at) };
            window.paint_quad(fill(
                Bounds::new(point(x0, b.origin.y + px(1.0)), size(x1 - x0 + px(1.0), b.size.height - px(2.0))),
                rgb(if v < 0.0 { col::LED_RED } else { col::GREEN_LED }),
            ));
            window
                .paint_quad(fill(Bounds::new(point(center, b.origin.y), size(px(1.0), b.size.height)), rgb(0x8c96a3)));
        },
    )
    .w(px(w))
    .h(px(8.))
}

/// The send button (SendButtonIndicator): lit while the selected channel sends to this one
pub fn send_button(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .w(px(29.))
        .h(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(2.))
        .border_1()
        .border_color(rgb(col::BUTTON_BORDER))
        .bg(if on { lit(0x7affa8, 0x1f9a4c) } else { glass() })
        .text_size(px(8.))
        .text_color(rgb(if on { 0x0c1a10 } else { col::DIM }))
        .cursor_pointer()
        .child("▼")
}

/// The receive arrow: this channel sends to the selected one
pub fn receive_arrow() -> Div {
    div()
        .w(px(29.))
        .h(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(9.))
        .text_color(rgb(col::GREEN_LED))
        .child("▲")
}

/// The ghost channel at the end of the channels: a dashed outline and a plus; a click makes a channel
pub fn ghost(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id.into()).w(px(STRIP_W)).h_full().p(px(3.)).cursor_pointer().child(
        div()
            .size_full()
            .rounded(px(3.))
            .border_1()
            .border_dashed()
            .border_color(rgb(0x464c54))
            .hover(|d| d.border_color(rgb(0x8c96a3)))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(16.))
            .text_color(rgb(0x464c54))
            .child("+"),
    )
}

/// The group channel's marker (a triangle, down while its channels show, right while hidden) and the line in the
/// group's color along a member's left edge
pub fn group_marker(collapsed: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (x, y, s) = (b.origin.x + px(2.0), b.origin.y + px(2.0), px(8.0));
            let mut pb = PathBuilder::fill();
            if collapsed {
                pb.move_to(point(x, y));
                pb.line_to(point(x, y + s));
                pb.line_to(point(x + s, y + s / 2.0));
            } else {
                pb.move_to(point(x, y));
                pb.line_to(point(x + s, y));
                pb.line_to(point(x + s / 2.0, y + s));
            }
            pb.close();
            if let Ok(p) = pb.build() {
                window.paint_path(p, rgb(col::TEXT));
            }
        },
    )
    .size(px(12.))
}
