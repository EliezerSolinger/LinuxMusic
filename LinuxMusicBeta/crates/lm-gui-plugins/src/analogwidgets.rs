//! The analog units' controls, drawn as the hardware's (lm-plugins-analog): their knobs as a knob style of the
//! panels ([`crate::widgets::KnobStyle::Analog`], so they turn, take the wheel, MIDI and automation as every knob),
//! and what their panels draw live: toggle switches' levers and meters' needles.
//!
//! Light comes from the upper left, as on the panels' artwork (assets-src).

use crate::raster::{Canvas, Cap, Paint, Rgba};

/// A knob of an analog unit
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnalogKnob {
    /// The LA-2A's GAIN and PEAK REDUCTION: a black skirted bakelite knob, a cream pointer line across its cap
    La2aLarge,
    /// The LA-2A's meter selector: the same, smaller, its three positions at left, top and right
    La2aSelector,
    /// A screwdriver pot on a back panel (the LA-2A's R37): a slotted metal head in its bushing
    Trim,
}

impl AnalogKnob {
    /// The knob's drawn size (its box; the knob is centered in it)
    pub fn size(self) -> (f32, f32) {
        match self {
            AnalogKnob::La2aLarge => (48.0, 48.0),
            AnalogKnob::La2aSelector => (42.0, 42.0),
            AnalogKnob::Trim => (24.0, 24.0),
        }
    }
}

/// The point at `radius` from `center` at `angle` degrees (0 up, clockwise)
fn polar(center: (f32, f32), angle: f32, radius: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (center.0 + radius * a.sin(), center.1 - radius * a.cos())
}

/// A soft shadow under a round thing: rings of decreasing alpha
fn shadow(c: &mut Canvas, cx: f32, cy: f32, r: f32, strength: f32) {
    for k in 0..5 {
        let grow = k as f32 * 0.9;
        let a = strength * (1.0 - k as f32 / 5.0) / 3.0;
        c.fill_circle(cx + 1.2, cy + 2.0, r + grow, &Paint::Solid(Rgba { r: 0.0, g: 0.0, b: 0.0, a }));
    }
}

/// A black bakelite knob with a skirt and a cap, its pointer line at `angle`
fn bakelite(c: &mut Canvas, center: (f32, f32), skirt: f32, cap: f32, angle: f32, enabled: bool) {
    let (cx, cy) = center;
    shadow(c, cx, cy, skirt, 0.9);
    let dim = if enabled { 1.0 } else { 0.6 };
    let shade = |v: u8| Rgba::rgb(v, v, v);
    // The skirt: lit from the upper left, its rim catching the light
    c.fill_circle(
        cx,
        cy,
        skirt,
        &Paint::Radial {
            cx: cx - skirt * 0.35,
            cy: cy - skirt * 0.45,
            radius: skirt * 1.6,
            stops: vec![(0.0, shade(70)), (0.45, shade(22)), (1.0, shade(6))],
        },
    );
    c.arc(
        cx - skirt + 0.6,
        cy - skirt + 0.6,
        2.0 * skirt - 1.2,
        95.0,
        80.0,
        1.0,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 45),
    );
    // Its flutes: faint radial lines on the skirt, turning with the knob
    for k in 0..24 {
        let a = angle + k as f32 * 15.0;
        let (p, q) = (polar(center, a, cap + 1.5), polar(center, a, skirt - 1.2));
        c.line(p, q, 0.6, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    }
    // The cap: a domed top, its gloss up left
    c.fill_circle(cx, cy, cap + 0.8, &Paint::Solid(shade(4)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.4,
            cy: cy - cap * 0.5,
            radius: cap * 1.7,
            stops: vec![(0.0, shade(88)), (0.3, shade(34)), (1.0, shade(10))],
        },
    );
    c.arc(cx - cap * 0.75, cy - cap * 0.8, cap * 1.2, 100.0, 60.0, 1.6, Cap::Round, Rgba::alpha(255, 255, 255, 70));
    // The pointer line, from near the center to the skirt's edge
    let color = Rgba { a: dim, ..Rgba::hex(0xe9e3d3) };
    let (p, q) = (polar(center, angle, cap * 0.25), polar(center, angle, skirt - 0.8));
    c.line(p, q, 2.0, Cap::Round, &Paint::Solid(color));
}

/// Draws an analog knob at `angle` degrees of the knobs' travel (−135 at the minimum, +135 at the maximum)
pub fn draw_knob(c: &mut Canvas, knob: AnalogKnob, angle: i32, enabled: bool) {
    let (w, h) = knob.size();
    let center = (w / 2.0, h / 2.0);
    match knob {
        AnalogKnob::La2aLarge => bakelite(c, center, 21.0, 13.0, angle as f32, enabled),
        AnalogKnob::La2aSelector => {
            // Three positions over the travel: the selector stops at -50, 0 and +50 degrees
            let position = ((angle as f32 + 135.0) / 135.0).round().clamp(0.0, 2.0);
            bakelite(c, center, 18.0, 11.0, (position - 1.0) * 50.0, enabled)
        }
        AnalogKnob::Trim => {
            let (cx, cy) = center;
            c.fill_circle(cx, cy, 10.5, &Paint::Solid(Rgba::rgb(18, 19, 21)));
            c.fill_circle(
                cx,
                cy,
                8.0,
                &Paint::Radial {
                    cx: cx - 3.0,
                    cy: cy - 3.5,
                    radius: 13.0,
                    stops: vec![
                        (0.0, Rgba::rgb(230, 232, 233)),
                        (0.5, Rgba::rgb(150, 154, 156)),
                        (1.0, Rgba::rgb(80, 83, 86)),
                    ],
                },
            );
            let (p, q) = (polar(center, angle as f32, 6.6), polar(center, angle as f32 + 180.0, 6.6));
            c.line(p, q, 1.8, Cap::Flat, &Paint::Solid(Rgba::rgb(35, 36, 38)));
        }
    }
}

/// A toggle switch's chrome bat lever out of its bushing at `center`, up or down
pub fn draw_toggle(c: &mut Canvas, center: (f32, f32), up: bool) {
    let (cx, cy) = center;
    let tip = (cx, if up { cy - 12.5 } else { cy + 12.5 });
    // Its shadow on the panel, falling down right
    c.line((cx + 1.4, cy + 1.8), (tip.0 + 1.6, tip.1 + 2.2), 3.6, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 70)));
    let chrome = Paint::Radial {
        cx: cx - 1.6,
        cy: (cy + tip.1) / 2.0 - 3.0,
        radius: 12.0,
        stops: vec![(0.0, Rgba::rgb(245, 246, 246)), (0.5, Rgba::rgb(160, 164, 166)), (1.0, Rgba::rgb(90, 94, 96))],
    };
    c.line(center, tip, 3.0, Cap::Round, &chrome);
    c.fill_circle(tip.0, tip.1, 2.6, &chrome);
    c.fill_circle(tip.0 - 0.8, tip.1 - 0.8, 0.9, &Paint::Solid(Rgba::alpha(255, 255, 255, 200)));
}

/// A moving-coil meter's needle from its pivot at `angle` degrees (0 upright), seen between radii `from` and `to`,
/// with its shadow on the face
pub fn draw_needle(c: &mut Canvas, pivot: (f32, f32), angle: f32, from: f32, to: f32) {
    let (p, q) = (polar(pivot, angle, from), polar(pivot, angle, to));
    c.line((p.0 + 1.3, p.1 + 1.8), (q.0 + 1.3, q.1 + 1.8), 1.0, Cap::Round, &Paint::Solid(Rgba::alpha(60, 45, 20, 70)));
    c.line(p, q, 0.9, Cap::Round, &Paint::Solid(Rgba::rgb(20, 20, 22)));
}

/// A VU meter's movement (ANSI C16.5: 99 % of the way in 300 ms, overshooting by about 1 %): its needle's deflection
/// (0 to 1 of the scale) after `history`, the readings (deflections, 0 to 1) and their ages in milliseconds, oldest
/// first. The surface draws again each frame from the panel's history, so the movement starts at rest at its oldest
/// reading
pub fn vu_ballistics(history: &[(f32, f32)]) -> f32 {
    let Some(&(first_age, first)) = history.first() else { return 0.0 };
    // A second-order movement: 2.3 Hz, damped at 0.81
    let (omega, zeta) = (2.0 * std::f32::consts::PI * 2.3, 0.81);
    let (mut x, mut v) = (first, 0.0f32);
    let mut age = first_age;
    for &(a, target) in &history[1..] {
        let mut dt = ((age - a) / 1000.0).max(0.0);
        age = a;
        // Small steps, for stability whatever the frames' spacing
        while dt > 0.0 {
            let h = dt.min(0.004);
            let acc = omega * omega * (target - x) - 2.0 * zeta * omega * v;
            v += acc * h;
            x += v * h;
            dt -= h;
        }
    }
    x.clamp(-0.05, 1.08)
}
