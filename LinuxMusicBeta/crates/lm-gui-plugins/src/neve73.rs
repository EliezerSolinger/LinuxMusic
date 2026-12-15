//! The Neve 1073 and 1084 modules' knobs and buttons (lm-plugins-analog `neve1073`, `neve1084`), drawn as the
//! hardware's: the grey fluted gain knob inside its coloured frequency ring, the wing knobs of the input gain and the
//! filters, and the push buttons. Their scales are the recall sheets' (AMS Neve "1073 & 1084 User Manual", issue 5):
//! angles are degrees clockwise from up on the face (0 up, 180 down), as the artwork's dots are.

use crate::raster::{Canvas, Cap, Paint, Rgba};

/// The red of the gain wing, the blue of the high-pass wing (the only coloured parts of the unit's face; the frequency
/// rings are bright knurled aluminium, the 1084's filter knob a blue fluted cap in a silver ring)
pub const RED: Rgba = Rgba { r: 0.70, g: 0.15, b: 0.12, a: 1.0 };
pub const BLUE: Rgba = Rgba { r: 0.12, g: 0.31, b: 0.60, a: 1.0 };
/// The 1084's filter cap
pub const CAP_BLUE: Rgba = Rgba { r: 0.078, g: 0.322, b: 0.494, a: 1.0 };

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

/// The EQ's gain knob: a grey fluted knob, its white line at the face angle `angle`
pub fn draw_cap(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool) {
    draw_cap_tinted(c, center, radius, angle, enabled, None);
}

/// The same fluted knob in a colour (the 1084's filter knob is blue); `None` is the grey
pub fn draw_cap_tinted(c: &mut Canvas, center: (f32, f32), radius: f32, angle: f32, enabled: bool, tint: Option<Rgba>) {
    let (cx, cy) = center;
    shadow(c, center, radius);
    let tone = |grey: u8, k: f32| tint.map_or(shade(grey), |t| scaled(t, k));
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.7,
            stops: vec![(0.0, tone(176, 1.5)), (0.5, tone(112, 1.0)), (1.0, tone(58, 0.5))],
        },
    );
    for k in 0..28 {
        let a = k as f32 * (360.0 / 28.0);
        c.line(polar(center, a, radius * 0.82), polar(center, a, radius), 0.9, Cap::Flat, &Paint::Solid(Rgba::alpha(14, 14, 16, 150)));
        let b = a + 360.0 / 56.0;
        c.line(polar(center, b, radius * 0.9), polar(center, b, radius), 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 40)));
    }
    c.fill_circle(
        cx,
        cy,
        radius * 0.6,
        &Paint::Radial {
            cx: cx - radius * 0.2,
            cy: cy - radius * 0.28,
            radius: radius * 1.0,
            stops: vec![(0.0, tone(196, 1.3)), (1.0, tone(126, 0.85))],
        },
    );
    let color = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf6f4ee) };
    c.line(polar(center, angle, radius * 0.18), polar(center, angle, radius * 0.92), 1.3, Cap::Round, &Paint::Solid(color));
}

/// The high shelf's gain knob (the 1073's, the 1084's): the grey fluted knob of the photos (about 30 units across)
/// standing on a black skirt (about 40 across) with a faint rim light, its white line at the face angle `angle`
pub fn draw_cap_skirted(c: &mut Canvas, center: (f32, f32), skirt: f32, cap: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, center, skirt);
    c.fill_circle(cx, cy, skirt + 0.5, &Paint::Solid(shade(14)));
    c.fill_circle(
        cx,
        cy,
        skirt,
        &Paint::Radial {
            cx: cx - skirt * 0.3,
            cy: cy - skirt * 0.4,
            radius: skirt * 1.6,
            stops: vec![(0.0, shade(58)), (0.45, shade(30)), (1.0, shade(12))],
        },
    );
    c.arc(cx - skirt + 1.0, cy - skirt + 1.0, 2.0 * skirt - 2.0, 105.0, 60.0, 0.9, Cap::Round, Rgba::alpha(255, 255, 255, 90));
    c.fill_circle(cx, cy, cap + 1.2, &Paint::Solid(shade(20)));
    draw_cap(c, center, cap, angle, enabled);
}

/// The frequency ring: bright knurled aluminium round the grey knob, a dark pointer line at `angle`. (`_tint` is
/// kept for the callers: no ring is coloured on the real unit.)
pub fn draw_ring(c: &mut Canvas, center: (f32, f32), radius: f32, _tint: Rgba, angle: Option<f32>, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, center, radius);
    c.fill_circle(cx, cy, radius + 0.5, &Paint::Solid(shade(52)));
    c.fill_circle(
        cx,
        cy,
        radius,
        &Paint::Radial {
            cx: cx - radius * 0.35,
            cy: cy - radius * 0.45,
            radius: radius * 1.9,
            stops: vec![(0.0, Rgba::hex(0xd6d8d9)), (0.55, Rgba::hex(0xc2c4c5)), (1.0, Rgba::hex(0x9a9d9f))],
        },
    );
    // the knurl at the rim: fine ridges
    for k in 0..90 {
        let a = k as f32 * 4.0;
        c.line(polar(center, a, radius * 0.9), polar(center, a, radius - 0.2), 0.55, Cap::Flat, &Paint::Solid(Rgba::alpha(40, 42, 44, 120)));
        let b = a + 2.0;
        c.line(polar(center, b, radius * 0.93), polar(center, b, radius - 0.2), 0.4, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 90)));
    }
    // the well the knob sits in
    c.fill_circle(cx, cy, radius * 0.76, &Paint::Solid(Rgba::alpha(70, 72, 75, 255)));
    c.fill_circle(cx, cy, radius * 0.72, &Paint::Solid(Rgba::alpha(40, 41, 44, 255)));
    if let Some(a) = angle {
        let color = Rgba { a: if enabled { 1.0 } else { 0.5 }, ..Rgba::hex(0x2a2c2e) };
        c.line(polar(center, a, radius * 0.74), polar(center, a, radius - 0.6), 1.5, Cap::Round, &Paint::Solid(color));
    }
}

/// A wing knob (the input gain, the filters): a clear smoky skirt, an elongated coloured wing on it with a lighter
/// cap, its white line at `angle`
pub fn draw_wing(c: &mut Canvas, center: (f32, f32), radius: f32, color: Rgba, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, center, radius * 0.8);
    // the skirt: a dark translucent disc with a highlight arc
    c.fill_circle(cx, cy, radius + 0.5, &Paint::Solid(Rgba::alpha(8, 8, 10, 200)));
    c.fill_circle(cx, cy, radius, &Paint::Solid(Rgba::alpha(30, 30, 35, 150)));
    c.fill_circle(
        cx,
        cy,
        radius * 0.8,
        &Paint::Radial {
            cx: cx - radius * 0.3,
            cy: cy - radius * 0.4,
            radius: radius * 1.2,
            stops: vec![(0.0, Rgba::alpha(120, 122, 130, 70)), (1.0, Rgba::alpha(20, 20, 24, 60))],
        },
    );
    c.arc(cx - radius + 0.5, cy - radius + 0.5, 2.0 * radius - 1.0, 100.0, 70.0, 0.9, Cap::Round, Rgba::alpha(255, 255, 255, 120));
    // the wing: a rounded, elongated shape along the pointer
    let (la, wb) = (radius * 0.78, radius * 0.425);
    let n = 40;
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            let (ct, st) = (t.cos(), t.sin());
            let u = la * ct.signum() * ct.abs().powf(2.0 / 2.8);
            let v = wb * st.signum() * st.abs().powf(2.0 / 2.8);
            let (d, p) = (polar((0.0, 0.0), angle, 1.0), polar((0.0, 0.0), angle + 90.0, 1.0));
            (cx + d.0 * u + p.0 * v, cy + d.1 * u + p.1 * v)
        })
        .collect();
    let edge: Vec<(f32, f32)> = pts.iter().map(|q| (cx + (q.0 - cx) * 1.06, cy + (q.1 - cy) * 1.06)).collect();
    c.fill_polygon(&edge, &Paint::Solid(scaled(color, 0.3)));
    c.fill_polygon(
        &pts,
        &Paint::Radial {
            cx: cx - radius * 0.25,
            cy: cy - radius * 0.35,
            radius: radius * 1.3,
            stops: vec![(0.0, scaled(color, 1.45)), (0.55, color), (1.0, scaled(color, 0.55))],
        },
    );
    c.fill_circle(
        cx,
        cy,
        radius * 0.34,
        &Paint::Radial {
            cx: cx - radius * 0.1,
            cy: cy - radius * 0.14,
            radius: radius * 0.6,
            stops: vec![(0.0, scaled(color, 1.35)), (1.0, scaled(color, 0.8))],
        },
    );
    let line = Rgba { a: if enabled { 1.0 } else { 0.6 }, ..Rgba::hex(0xf6f4ee) };
    c.line(polar(center, angle, radius * 0.3), polar(center, angle, radius * 0.86), 1.4, Cap::Round, &Paint::Solid(line));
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

/// A small mechanical toggle lever in a `w` by `h` box (the LOW LATENCY switch): a chrome hex nut on the plate and a
/// bright lever pointing up (`up`) or down, its ball tip lit
pub fn draw_mini_lever(c: &mut Canvas, w: f32, h: f32, up: bool) {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let tip = (cx, if up { 1.9 } else { h - 1.9 });
    c.fill_circle(cx + 0.4, cy + 0.9, 3.7, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
    c.fill_circle(cx, cy, 3.5, &Paint::Solid(shade(36)));
    c.fill_circle(
        cx,
        cy,
        3.0,
        &Paint::Radial { cx: cx - 1.0, cy: cy - 1.2, radius: 4.5, stops: vec![(0.0, shade(228)), (0.6, shade(150)), (1.0, shade(84))] },
    );
    c.line((cx + 0.9, cy + 1.2), (tip.0 + 0.9, tip.1 + 1.2), 2.6, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    let chrome = Paint::Radial {
        cx: cx - 1.0,
        cy: (cy + tip.1) / 2.0 - 2.0,
        radius: 7.0,
        stops: vec![(0.0, shade(248)), (0.5, shade(168)), (1.0, shade(96))],
    };
    c.line((cx, cy), tip, 2.2, Cap::Round, &chrome);
    c.fill_circle(tip.0, tip.1, 1.9, &chrome);
    c.fill_circle(tip.0 - 0.5, tip.1 - 0.5, 0.6, &Paint::Solid(Rgba::alpha(255, 255, 255, 220)));
}
