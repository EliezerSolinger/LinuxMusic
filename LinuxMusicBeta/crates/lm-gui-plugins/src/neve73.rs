//! The Neve 1073 and 1084 modules' knobs and buttons (lm-plugins-analog `neve1073`, `neve1084`), drawn as the
//! hardware's: the grey fluted gain knob inside its coloured frequency ring, the wing knobs of the input gain and the
//! filters, and the push buttons. Their scales are the recall sheets' (AMS Neve "1073 & 1084 User Manual", issue 5):
//! angles are degrees clockwise from up on the face (0 up, 180 down), as the artwork's dots are.

use crate::raster::{Canvas, Cap, Paint, Rgba};

/// The red of the gain wing and the shelf rings, the blue of the mid ring and the high-pass wing
pub const RED: Rgba = Rgba { r: 0.69, g: 0.15, b: 0.13, a: 1.0 };
pub const BLUE: Rgba = Rgba { r: 0.14, g: 0.36, b: 0.67, a: 1.0 };

fn polar(center: (f32, f32), angle: f32, radius: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (center.0 + radius * a.sin(), center.1 - radius * a.cos())
}

fn shade(v: u8) -> Rgba {
    Rgba::rgb(v, v, v)
}

fn scaled(c: Rgba, k: f32) -> Rgba {
    Rgba { r: (c.r * k).min(1.0), g: (c.g * k).min(1.0), b: (c.b * k).min(1.0), a: c.a }
}

fn shadow(c: &mut Canvas, (cx, cy): (f32, f32), r: f32) {
    for k in 0..4 {
        let a = 0.8 * (1.0 - k as f32 / 4.0) / 3.0;
        c.fill_circle(cx + 0.8, cy + 1.4, r + k as f32 * 0.7, &Paint::Solid(Rgba { r: 0.0, g: 0.0, b: 0.0, a }));
    }
}

/// A position of the knob's travel (`std`, -135 at the minimum to +135 at the maximum) as the face's angle, the travel
/// running from `from` to `to`
pub fn on_face(std: f32, from: f32, to: f32) -> f32 {
    from + (to - from) * ((std + 135.0) / 270.0)
}

/// The EQ's gain knob: a grey fluted knob under a double ring, its white line at the face angle `angle`
pub fn draw_cap(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, center, radius);
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.7,
            stops: vec![(0.0, shade(176)), (0.5, shade(112)), (1.0, shade(58))],
        },
    );
    for k in 0..28 {
        let a = k as f32 * (360.0 / 28.0);
        c.line(polar(center, a, radius * 0.82), polar(center, a, radius), 0.7, Cap::Flat, &Paint::Solid(Rgba::alpha(20, 20, 22, 130)));
    }
    c.fill_circle(
        cx,
        cy,
        radius * 0.6,
        &Paint::Radial {
            cx: cx - radius * 0.2,
            cy: cy - radius * 0.28,
            radius: radius * 1.0,
            stops: vec![(0.0, shade(196)), (1.0, shade(126))],
        },
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf6f4ee) };
    c.line(polar(center, angle, radius * 0.18), polar(center, angle, radius * 0.92), 1.3, Cap::Round, &Paint::Solid(color));
}

/// The frequency ring: a coloured skirt with a pale line to its edge at `angle`
pub fn draw_ring(c: &mut Canvas, center: (f32, f32), radius: f32, color: Rgba, angle: Option<f32>, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, center, radius);
    c.fill_circle(cx, cy, radius + 0.6, &Paint::Solid(shade(10)));
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.7,
            stops: vec![(0.0, scaled(color, 1.35)), (0.55, color), (1.0, scaled(color, 0.45))],
        },
    );
    c.arc(
        cx - radius + 0.5,
        cy - radius + 0.5,
        2.0 * radius - 1.0,
        95.0,
        80.0,
        0.8,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 60),
    );
    if let Some(a) = angle {
        let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf6f4ee) };
        c.line(polar(center, a, radius * 0.55), polar(center, a, radius - 0.8), 1.4, Cap::Round, &Paint::Solid(color));
    }
}

/// A wing knob (the input gain, the filters): a coloured skirt, a rib across it, a lighter cap, its white line at
/// `angle`
pub fn draw_wing(c: &mut Canvas, center: (f32, f32), radius: f32, color: Rgba, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, center, radius);
    c.fill_circle(cx, cy, radius + 0.6, &Paint::Solid(shade(8)));
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.7,
            stops: vec![(0.0, scaled(color, 1.3)), (0.55, color), (1.0, scaled(color, 0.45))],
        },
    );
    // The rib across the skirt, along the pointer
    let side = |p: (f32, f32), w: f32| (polar(p, angle - 90.0, w), polar(p, angle + 90.0, w));
    let (a0, a1) = side(polar(center, angle, radius * 0.98), radius * 0.2);
    let (b0, b1) = side(polar(center, angle + 180.0, radius * 0.98), radius * 0.2);
    c.fill_polygon(&[a0, a1, b1, b0], &Paint::Solid(scaled(color, 0.62)));
    c.line(a0, b0, 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 60)));
    c.line(a1, b1, 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    c.fill_circle(cx, cy, radius * 0.55 + 0.5, &Paint::Solid(shade(8)));
    c.fill_circle(
        cx,
        cy,
        radius * 0.55,
        &Paint::Radial {
            cx: cx - radius * 0.2,
            cy: cy - radius * 0.28,
            radius: radius * 1.0,
            stops: vec![(0.0, scaled(color, 1.5)), (1.0, scaled(color, 0.8))],
        },
    );
    let line = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf6f4ee) };
    c.line(polar(center, angle, radius * 0.2), polar(center, angle, radius * 0.9), 1.4, Cap::Round, &Paint::Solid(line));
}

/// A push button's state laid over the artwork's engraved legend: engaged is a darker, lower face with a lit lower edge;
/// released a bright upper edge. `w` by `h`
pub fn draw_button(c: &mut Canvas, w: f32, h: f32, pushed: bool) {
    if pushed {
        c.fill_rect(0.0, 0.0, w, h, Rgba::alpha(0, 0, 0, 90));
        c.fill_rect(0.0, 0.0, w, 1.2, Rgba::alpha(0, 0, 0, 160));
        c.fill_rect(0.0, h - 1.0, w, 1.0, Rgba::alpha(255, 255, 255, 70));
        c.fill_rect(1.0, 1.2, w - 2.0, 1.0, Rgba::alpha(255, 196, 90, 110));
    } else {
        c.fill_rect(0.0, 0.0, w, 1.0, Rgba::alpha(255, 255, 255, 90));
        c.fill_rect(0.0, h - 1.4, w, 1.4, Rgba::alpha(0, 0, 0, 120));
    }
}
