//! The rack kit's wider repertoire: knobs, faders, switches, indicators, displays and plate finishes of gear of other
//! eras and makers than the kit's first set ([`crate::rackkit`] has the API; this file has the drawings).
//!
//! Every drawing keeps the kit's light (from the upper left), its soft shadows and its specular touches, and is
//! scale-aware (hairlines are drawn with a pen that never goes under a device pixel). No drawing carries a name or a
//! logo: each evokes a kind of gear by its shape alone.

use crate::rackkit::{
    Align, Glass, KnobKind, RackKnob, SliderCap, SliderSlot, dome, gradient_rect, mix, noise, polar, round_rect, shade,
    text, with_alpha,
};
use crate::raster::{Canvas, Cap, Paint, Rgba};

// ---- small tools -----------------------------------------------------------------------------------------------

/// How much a surface that faces `a` degrees (0 up, clockwise) is lit: 1 up left, 0 down right
fn lit(a: f32) -> f32 {
    ((a - 315.0).to_radians().cos() + 1.0) / 2.0
}

fn white(a: u8) -> Rgba {
    Rgba::alpha(255, 255, 255, a)
}

fn black(a: u8) -> Rgba {
    Rgba::alpha(0, 0, 0, a)
}

fn luma(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// A mark that shows on `body`: dark on a light one, pale on a dark one
fn contrast(body: Rgba) -> Rgba {
    if luma(body) > 0.45 { Rgba::rgb(24, 24, 26) } else { Rgba::rgb(236, 234, 226) }
}

fn solid(c: Rgba) -> Paint {
    Paint::Solid(c)
}

/// A light edge on the upper left of the circle of radius `r` and a shadow on its lower right
fn bevel(c: &mut Canvas, cx: f32, cy: f32, r: f32, w: f32, hi: u8, lo: u8) {
    c.arc(cx - r, cy - r, 2.0 * r, 100.0, 80.0, w, Cap::Round, white(hi));
    c.arc(cx - r, cy - r, 2.0 * r, 280.0, 80.0, w, Cap::Round, black(lo));
}

/// A whole circle drawn as a line `w` wide
fn ring(c: &mut Canvas, cx: f32, cy: f32, r: f32, w: f32, color: Rgba) {
    c.arc(cx - r, cy - r, 2.0 * r, 0.0, 360.0, w, Cap::Flat, color);
}

/// Brushed metal over a circle of radius `r`: the sheen of spun aluminium, two lobes of light on the diagonal
fn spun(c: &mut Canvas, center: (f32, f32), r: f32, base: Rgba) {
    let n = 36;
    for i in 0..n {
        let (a0, a1) = (i as f32 * 360.0 / n as f32, (i + 1) as f32 * 360.0 / n as f32 + 0.6);
        let mid = (a0 + a1) / 2.0;
        let t = (((mid - 315.0).to_radians() * 2.0).cos() + 1.0) / 2.0;
        let tone = mix(shade(base, -0.42), shade(base, 0.62), t.powf(1.6));
        c.fill_polygon(
            &[center, polar(center, a0, r), polar(center, (a0 + a1) / 2.0, r + 0.2), polar(center, a1, r)],
            &solid(tone),
        );
    }
}

// ---- knobs -----------------------------------------------------------------------------------------------------

/// Draws a knob of the wider set (the kit's `draw_knob` has drawn the shadow already)
pub(crate) fn knob(c: &mut Canvas, k: RackKnob, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    match k.kind {
        KnobKind::Bakelite => bakelite(c, center, r, angle, body, mark),
        KnobKind::ConsoleCap => console_cap(c, center, r, angle, body, mark),
        KnobKind::Knurled => knurled(c, center, r, angle, body, mark),
        KnobKind::SoftTouch => soft_touch(c, center, r, angle, body, mark),
        KnobKind::RackCap => rack_cap(c, center, r, angle, body, mark),
        KnobKind::TubeSkirt => tube_skirt(c, center, r, angle, body, mark),
        KnobKind::Jog => jog(c, center, r, angle, body, mark),
        KnobKind::Collet => collet(c, center, r, angle, body, mark),
        KnobKind::Stepped => stepped(c, center, r, angle, body, mark, k.steps),
        KnobKind::Davies => crate::rackkit_pedal::davies(c, center, r, angle, body, mark),
        KnobKind::SilverRing => crate::rackkit_pedal::silver_ring(c, center, r, angle, body, mark),
        KnobKind::WhiteLine => crate::rackkit_pedal::white_line(c, center, r, angle, body, mark),
        _ => {}
    }
}

/// A sixties bakelite knob: a wide skirt printed with the numbers 0 to 10 (it stays put on the panel), a domed
/// bakelite cap that turns, and a brass or aluminium insert (the mark's color) with the pointer running out of it
fn bakelite(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    // the skirt
    c.fill_circle(cx, cy, r, &dome(center, r, shade(body, -0.12), 0.3));
    bevel(c, cx, cy, r - 0.6, 0.9, 70, 90);
    // its numbers, or just the marks on a small one
    let ivory = 0xe6dcc0;
    for i in 0..11 {
        let a = -135.0 + 27.0 * i as f32;
        if r >= 17.0 {
            let size = (r * 0.15).max(3.0);
            let p = polar(center, a, r * 0.8);
            text(c, p.0, p.1 - size / 2.0, &i.to_string(), size, ivory, Align::Center);
        } else {
            c.line(polar(center, a, r * 0.7), polar(center, a, r * 0.92), 0.9, Cap::Flat, &solid(Rgba::hex(ivory)));
        }
    }
    // the cap
    let cap = r * 0.56;
    c.fill_circle(cx, cy, cap + 1.2, &solid(black(120)));
    c.fill_circle(cx, cy, cap + 0.5, &solid(shade(body, -0.65)));
    c.fill_circle(cx, cy, cap, &dome(center, cap, body, 0.55));
    c.arc(cx - cap * 0.8, cy - cap * 0.84, cap * 1.3, 100.0, 60.0, 1.3, Cap::Round, white(70));
    // the pointer, an inlay of the insert's metal along the cap, and the insert
    let metal = Paint::Radial {
        cx: cx - r * 0.1,
        cy: cy - r * 0.14,
        radius: r * 0.5,
        stops: vec![(0.0, shade(mark, 0.6)), (0.45, mark), (1.0, shade(mark, -0.5))],
    };
    c.line(
        polar(center, angle, cap * 0.3),
        polar(center, angle, cap - 1.0),
        1.9,
        Cap::Round,
        &solid(shade(mark, -0.55)),
    );
    c.line(polar(center, angle, cap * 0.3), polar(center, angle, cap - 1.0), 1.1, Cap::Round, &solid(shade(mark, 0.1)));
    let insert = r * 0.3;
    c.fill_circle(cx + 0.4, cy + 0.6, insert + 0.9, &solid(black(110)));
    c.fill_circle(cx, cy, insert, &metal);
    ring(c, cx, cy, insert * 0.66, 0.5, black(70));
    ring(c, cx, cy, insert * 0.34, 0.5, white(60));
    c.arc(cx - insert + 0.6, cy - insert + 0.6, 2.0 * insert - 1.2, 100.0, 70.0, 0.8, Cap::Round, white(150));
}

/// A seventies console's big knob: a deep knurled grey skirt under a flat colored cap with a white line to its edge
/// (the British desk look)
fn console_cap(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    // the cylinder's height: its side, seen from the upper left, shows to the lower right
    c.fill_circle(cx + 0.8, cy + 1.3, r, &solid(Rgba::rgb(10, 10, 12)));
    let dark = Rgba::rgb(46, 47, 52);
    c.fill_circle(cx, cy, r, &dome(center, r, dark, 0.32));
    let n = ((r * 3.4) as i32).max(24);
    for i in 0..n {
        let a = angle + i as f32 * 360.0 / n as f32;
        let tone = mix(shade(dark, -0.5), shade(dark, 0.7), lit(a).powf(1.8));
        c.line(polar(center, a, r * 0.82), polar(center, a, r - 0.3), 0.9, Cap::Flat, &solid(tone));
    }
    bevel(c, cx, cy, r - 0.5, 0.8, 80, 110);
    // the step, then the cap
    let cap = r * 0.76;
    c.fill_circle(cx, cy, cap + 1.1, &solid(black(170)));
    c.fill_circle(
        cx,
        cy,
        cap,
        &Paint::Radial {
            cx: cx - cap * 0.4,
            cy: cy - cap * 0.5,
            radius: cap * 1.9,
            stops: vec![(0.0, shade(body, 0.3)), (0.5, body), (1.0, shade(body, -0.38))],
        },
    );
    for k in 1..4 {
        let rr = cap * k as f32 / 4.0;
        c.arc(cx - rr, cy - rr, 2.0 * rr, 105.0, 60.0, 0.6, Cap::Flat, white(26));
    }
    bevel(c, cx, cy, cap - 0.7, 1.0, 110, 70);
    let w = (r * 0.1).max(1.6);
    c.line(polar(center, angle, cap * 0.12), polar(center, angle, cap - 0.4), w, Cap::Flat, &solid(black(70)));
    c.line(
        polar(center, angle, cap * 0.12),
        polar(center, angle, cap - 0.4),
        (w - 0.7).max(0.9),
        Cap::Flat,
        &solid(mark),
    );
}

/// A seventies Japanese silver knob: a smooth flange under a diamond-knurled cylinder and a spun aluminium top with a
/// black line (hi-fi receivers and tape decks)
fn knurled(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    // the flange
    c.fill_circle(cx, cy, r, &dome(center, r, shade(body, -0.28), 0.5));
    bevel(c, cx, cy, r - 0.5, 0.9, 90, 120);
    for k in 0..3 {
        let rr = r * (0.9 + 0.03 * k as f32);
        c.arc(cx - rr, cy - rr, 2.0 * rr, 110.0, 60.0, 0.4, Cap::Flat, white(34));
    }
    // the knurl: two crossing sets of cuts, each lit by where it faces
    let core = r * 0.84;
    c.fill_circle(cx, cy, core, &solid(shade(body, -0.55)));
    let n = ((r * 4.4) as i32).max(30);
    for i in 0..n {
        let a = angle + i as f32 * 360.0 / n as f32;
        let wob = if i % 2 == 0 { 0.1 } else { -0.12 };
        let tone = mix(shade(body, -0.4 + wob), shade(body, 0.72 + wob), lit(a).powf(1.4));
        c.line(polar(center, a, core * 0.8), polar(center, a, core - 0.2), 0.85, Cap::Flat, &solid(tone));
    }
    // the top: spun aluminium inside a thin chamfer
    let top = r * 0.66;
    c.fill_circle(cx, cy, top + 0.9, &solid(shade(body, -0.7)));
    spun(c, center, top, body);
    for k in 1..4 {
        let rr = top * k as f32 / 4.0;
        ring(c, cx, cy, rr, 0.35, black(22));
    }
    bevel(c, cx, cy, top - 0.4, 0.9, 130, 100);
    c.line(
        polar(center, angle, top * 0.1),
        polar(center, angle, top - 0.5),
        (r * 0.09).max(1.4),
        Cap::Flat,
        &solid(mark),
    );
    c.fill_circle(cx, cy, r * 0.07 + 0.3, &solid(mark));
}

/// An eighties soft-touch knob: a rubberised matte body (no gloss, a stippled grain) with a light dot near its edge
fn soft_touch(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    // the flared base, then the body
    c.fill_circle(cx, cy, r, &solid(shade(body, -0.5)));
    c.fill_circle(
        cx,
        cy,
        r - 0.5,
        &Paint::Radial {
            cx: cx - r * 0.3,
            cy: cy - r * 0.4,
            radius: r * 1.7,
            stops: vec![(0.0, shade(body, 0.1)), (0.55, shade(body, -0.06)), (1.0, shade(body, -0.5))],
        },
    );
    let top = r * 0.8;
    ring(c, cx, cy, top + 0.5, 1.0, black(90));
    c.arc(cx - top - 0.4, cy - top - 0.4, 2.0 * top + 0.8, 280.0, 80.0, 0.7, Cap::Round, white(24));
    c.fill_circle(
        cx,
        cy,
        top,
        &Paint::Radial {
            cx: cx - top * 0.35,
            cy: cy - top * 0.45,
            radius: top * 1.6,
            stops: vec![(0.0, shade(body, 0.14)), (0.6, shade(body, 0.0)), (1.0, shade(body, -0.28))],
        },
    );
    // the rubber's grain
    let dots = (top * top * 1.1) as u32;
    for k in 0..dots {
        let (a, d) = (noise(k * 3 + 1) * 360.0, noise(k * 3 + 2).sqrt() * top * 0.97);
        let p = polar(center, a, d);
        let tone = if noise(k * 3 + 3) > 0.5 { white(16) } else { black(28) };
        c.fill_circle(p.0, p.1, 0.42, &solid(tone));
    }
    // the light dot, sunk in a little pit
    let d = polar(center, angle, top * 0.7);
    let dr = (r * 0.11).max(1.3);
    c.fill_circle(d.0, d.1, dr + 0.7, &solid(black(70)));
    c.fill_circle(d.0, d.1, dr, &solid(mark));
    c.fill_circle(d.0 - dr * 0.3, d.1 - dr * 0.3, dr * 0.4, &solid(white(90)));
}

/// An eighties-nineties digital rack's knob: a grey plastic cap with a thin line, on a collar ringed by a pressed
/// groove (the endless encoder you can push)
fn rack_cap(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    // the collar
    let collar = shade(body, -0.32);
    c.fill_circle(cx, cy, r, &solid(shade(collar, -0.5)));
    c.fill_circle(cx, cy, r - 0.7, &dome(center, r - 0.7, collar, 0.3));
    bevel(c, cx, cy, r - 1.0, 0.7, 60, 90);
    // the pressed groove between collar and cap
    let g = r * 0.84;
    ring(c, cx, cy, g, 1.1, black(190));
    c.arc(cx - g + 0.9, cy - g + 0.9, 2.0 * g - 1.8, 280.0, 80.0, 0.6, Cap::Round, white(50));
    // the cap
    let cap = r * 0.78;
    c.fill_circle(cx, cy, cap, &dome(center, cap, body, 0.18));
    bevel(c, cx, cy, cap - 0.6, 0.9, 70, 70);
    // fine concentric turning on the cap
    for k in 1..3 {
        let rr = cap * k as f32 / 3.0;
        c.arc(cx - rr, cy - rr, 2.0 * rr, 105.0, 55.0, 0.5, Cap::Flat, white(20));
    }
    c.line(
        polar(center, angle, cap * 0.22),
        polar(center, angle, cap - 1.0),
        (r * 0.06).max(1.0),
        Cap::Round,
        &solid(mark),
    );
    // the collar's own dot, to see the ring turn
    let d = polar(center, angle, r * 0.92);
    c.fill_circle(d.0, d.1, (r * 0.04).max(0.7), &solid(with_alpha(mark, 0.7)));
}

/// A fifties-sixties tube-gear knob: a black molded cap on a skirt that runs out into a pointer, the pointer painted
/// white (the mark's color)
fn tube_skirt(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    let at = |a: f32, d: f32| polar(center, angle + a, r * d);
    // the skirt: a round flange with a broad tongue drawn out to the pointer's tip
    let tongue = [at(0.0, 1.0), at(58.0, 0.66), at(-58.0, 0.66)];
    let off = |p: (f32, f32)| (p.0 + 0.7, p.1 + 1.0);
    c.fill_circle(cx + 0.7, cy + 1.0, r * 0.76, &solid(black(110)));
    c.fill_polygon(&tongue.map(off), &solid(black(110)));
    c.fill_circle(cx, cy, r * 0.76, &solid(shade(body, -0.6)));
    c.fill_polygon(&tongue, &solid(shade(body, -0.6)));
    c.fill_circle(cx, cy, r * 0.74, &dome(center, r * 0.9, shade(body, 0.02), 0.5));
    c.fill_polygon(&[at(0.0, 0.97), at(56.0, 0.64), at(-56.0, 0.64)], &dome(center, r * 1.1, shade(body, 0.02), 0.5));
    // the white pointer painted along the tongue: a long thin wedge
    let wedge =
        [at(0.0, 0.94), polar(at(0.0, 0.46), angle + 90.0, r * 0.1), polar(at(0.0, 0.46), angle - 90.0, r * 0.1)];
    c.fill_polygon(&wedge, &solid(mark));
    c.line(at(0.0, 0.5), at(0.0, 0.9), (r * 0.04).max(0.6), Cap::Round, &solid(shade(mark, -0.2)));
    // the cap: a glossy dome on a step
    let cap = r * 0.5;
    c.fill_circle(cx, cy, cap + 1.0, &solid(black(170)));
    ring(c, cx, cy, cap + 1.4, 0.5, white(36));
    c.fill_circle(cx, cy, cap, &dome(center, cap, body, 0.5));
    ring(c, cx, cy, cap * 0.66, 0.5, black(90));
    c.arc(cx - cap * 0.78, cy - cap * 0.84, cap * 1.3, 95.0, 70.0, 1.8, Cap::Round, white(110));
    c.fill_circle(cx - cap * 0.34, cy - cap * 0.42, cap * 0.1, &solid(white(130)));
}

/// A big transparent smoked wheel for nineties digital gear: finger dimples on a clear rim, a darker disc seen
/// through it and a lit mark (the mark's color) where the wheel is pointing
fn jog(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    // the clear rim: it takes the plate's tone in a smoky body
    c.fill_circle(cx, cy, r, &solid(shade(body, -0.6)));
    c.fill_circle(
        cx,
        cy,
        r - 0.6,
        &Paint::Radial {
            cx: cx - r * 0.4,
            cy: cy - r * 0.5,
            radius: r * 1.9,
            stops: vec![(0.0, shade(body, 0.35)), (0.55, shade(body, 0.05)), (1.0, shade(body, -0.45))],
        },
    );
    // the rim lit through: caustic light collecting on the far side
    c.arc(cx - r + 1.0, cy - r + 1.0, 2.0 * r - 2.0, 275.0, 70.0, 1.6, Cap::Round, white(40));
    // finger dimples on the rim
    let dimples = ((r * 0.55) as i32).max(8);
    for i in 0..dimples {
        let a = angle + i as f32 * 360.0 / dimples as f32;
        let p = polar(center, a, r * 0.8);
        let dr = (r * 0.075).max(1.2);
        c.fill_circle(p.0, p.1, dr + 0.4, &solid(white(28)));
        c.fill_circle(p.0, p.1, dr, &solid(black(60)));
        c.fill_circle(p.0 - dr * 0.25, p.1 - dr * 0.3, dr * 0.75, &solid(shade(body, -0.18)));
    }
    // the disc seen through the wheel
    let disc = r * 0.6;
    c.fill_circle(cx, cy, disc + 0.7, &solid(black(120)));
    c.fill_circle(cx, cy, disc, &solid(shade(body, -0.52)));
    for k in 1..6 {
        let rr = disc * k as f32 / 6.0;
        ring(c, cx, cy, rr, 0.4, white(if k % 2 == 0 { 14 } else { 7 }));
    }
    // the lit mark: a short arc of light on the disc's edge
    let m = 90.0 - angle;
    c.arc(
        cx - disc * 0.88,
        cy - disc * 0.88,
        disc * 1.76,
        m - 9.0,
        18.0,
        (r * 0.08).max(1.6) + 2.0,
        Cap::Round,
        with_alpha(mark, 0.25),
    );
    c.arc(cx - disc * 0.88, cy - disc * 0.88, disc * 1.76, m - 9.0, 18.0, (r * 0.08).max(1.6), Cap::Round, mark);
    // the finger dimple at the centre: concave, dark up left, light down right
    let dimple = r * 0.26;
    c.fill_circle(cx, cy, dimple + 0.8, &solid(black(110)));
    c.fill_circle(
        cx,
        cy,
        dimple,
        &Paint::Radial {
            cx: cx + dimple * 0.4,
            cy: cy + dimple * 0.5,
            radius: dimple * 1.8,
            stops: vec![(0.0, shade(body, 0.3)), (0.6, shade(body, -0.2)), (1.0, shade(body, -0.7))],
        },
    );
    // the glass: a bright crescent up left and a spark
    c.arc(cx - r * 0.9, cy - r * 0.9, r * 1.8, 105.0, 55.0, 2.2, Cap::Round, white(95));
    c.arc(cx - r * 0.8, cy - r * 0.8, r * 1.6, 112.0, 25.0, 1.0, Cap::Round, white(150));
    c.fill_circle(cx - r * 0.52, cy - r * 0.62, r * 0.045 + 0.4, &solid(white(190)));
}

/// A small trimmer knob with a collet: a metal collar under a colored domed cap cut by a screwdriver slot that
/// points where the knob is set (the studio gear of the seventies)
fn collet(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    let collar = Rgba::rgb(150, 154, 160);
    c.fill_circle(cx, cy, r, &dome(center, r, collar, 0.6));
    let n = ((r * 3.0) as i32).max(14);
    for i in 0..n {
        let a = angle + i as f32 * 360.0 / n as f32;
        let tone = mix(shade(collar, -0.45), shade(collar, 0.4), lit(a));
        c.line(polar(center, a, r * 0.86), polar(center, a, r - 0.2), 0.7, Cap::Flat, &solid(tone));
    }
    // the collet's cut: a notch in the collar at the pointer
    c.line(polar(center, angle, r * 0.78), polar(center, angle, r - 0.1), (r * 0.16).max(1.2), Cap::Flat, &solid(mark));
    let cap = r * 0.68;
    c.fill_circle(cx, cy, cap + 0.8, &solid(black(150)));
    c.fill_circle(cx, cy, cap, &dome(center, cap, body, 0.5));
    c.arc(cx - cap * 0.76, cy - cap * 0.8, cap * 1.3, 100.0, 60.0, 1.0, Cap::Round, white(90));
    // the slot
    let slot = (r * 0.11).max(1.1);
    c.line(
        polar(center, angle, -cap * 0.82),
        polar(center, angle, cap * 0.82),
        slot + 0.6,
        Cap::Flat,
        &solid(white(40)),
    );
    c.line(
        polar(center, angle, -cap * 0.82),
        polar(center, angle, cap * 0.82),
        slot,
        Cap::Flat,
        &solid(shade(body, -0.75)),
    );
}

/// A rotary switch's knob with its detents printed around it (`steps` of them, from the knob's minimum to its
/// maximum; the mark's color is the printing): a black lug-and-dome handle with an inlaid pointer. The ticks lie in
/// the 5 px around the knob's diameter
fn stepped(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba, steps: u8) {
    let (cx, cy) = center;
    let n = steps.clamp(2, 16) as usize;
    let here = ((angle + 135.0) / 270.0 * (n - 1) as f32).round().clamp(0.0, (n - 1) as f32) as usize;
    for i in 0..n {
        let a = -135.0 + 270.0 * i as f32 / (n - 1) as f32;
        let on = i == here;
        let (from, to) = (r + 1.2, r + if on { 4.9 } else { 3.9 });
        c.line(polar(center, a, from), polar(center, a, to), if on { 1.7 } else { 1.2 }, Cap::Flat, &solid(mark));
    }
    // the handle: a dome with a lug that points
    let at = |a: f32, d: f32| polar(center, angle + a, r * d);
    let lug = [at(-17.0, 0.95), at(17.0, 0.95), at(40.0, 0.5), at(-40.0, 0.5)];
    let dome_r = r * 0.74;
    c.fill_circle(cx, cy, dome_r + 0.8, &solid(black(140)));
    c.fill_polygon(&lug, &solid(shade(body, -0.5)));
    c.fill_polygon(&lug.map(|p| (p.0 - 0.2, p.1 - 0.3)), &dome(center, r, shade(body, -0.05), 0.35));
    c.fill_circle(cx, cy, dome_r, &dome(center, dome_r, body, 0.4));
    c.arc(cx - dome_r * 0.8, cy - dome_r * 0.84, dome_r * 1.3, 100.0, 60.0, 1.1, Cap::Round, white(80));
    let pointer = contrast(body);
    c.line(at(0.0, 0.35), at(0.0, 0.9), (r * 0.09).max(1.4), Cap::Round, &solid(pointer));
}

// ---- sliders ---------------------------------------------------------------------------------------------------

/// A color to light a slot with: the cap's own when it is bright enough to read as light, else a warm white
fn glow_of(color: u32) -> Rgba {
    let c = Rgba::hex(color);
    if luma(c) < 0.3 { Rgba::rgb(255, 214, 140) } else { c }
}

/// `(x, y)` of a point `along` the slider's travel and `across` it
fn at(vertical: bool, across: f32, along: f32) -> (f32, f32) {
    if vertical { (across, along) } else { (along, across) }
}

/// A rounded bar `thick` across, from `a0` to `a1` along the travel
#[allow(clippy::too_many_arguments)]
fn bar(c: &mut Canvas, vertical: bool, across: f32, a0: f32, a1: f32, thick: f32, r: f32, color: Rgba) {
    let ((x0, y0), (x1, y1)) = (at(vertical, across - thick / 2.0, a0), at(vertical, across + thick / 2.0, a1));
    round_rect(c, x0, y0, x1 - x0, y1 - y0, r, color);
}

/// The slot of a slider (or crossfader) and, around it, what its style adds. `a0..a1` is where the cap's centre
/// travels, `cap_across` the cap's width, `at_cap` the cap's place along the travel
#[allow(clippy::too_many_arguments)]
fn slot(
    c: &mut Canvas,
    vertical: bool,
    across: f32,
    a0: f32,
    a1: f32,
    cap_across: f32,
    style: SliderSlot,
    glow: Rgba,
    at_cap: f32,
) {
    let ext = 3.0;
    match style {
        SliderSlot::Plain => {
            bar(c, vertical, across, a0 - ext, a1 + ext, 4.4, 2.0, Rgba::rgb(6, 6, 7));
            bar(c, vertical, across, a0 - ext + 1.0, a1 + ext - 1.0, 2.0, 1.0, Rgba::rgb(0, 0, 0));
        }
        SliderSlot::Scaled => {
            // a wide black slot with a lip, and a printed scale down both sides
            bar(c, vertical, across, a0 - ext - 1.0, a1 + ext + 1.0, 6.2, 2.4, white(46));
            bar(c, vertical, across, a0 - ext - 0.4, a1 + ext + 0.4, 5.6, 2.2, Rgba::rgb(2, 2, 3));
            bar(c, vertical, across, a0 - ext + 0.6, a1 + ext - 0.6, 2.0, 1.0, Rgba::rgb(0, 0, 0));
            let ticks = 13;
            let ink = Rgba::rgb(200, 203, 208);
            for k in 0..ticks {
                let t = a0 + (a1 - a0) * k as f32 / (ticks - 1) as f32;
                let long = k % 6 == 0;
                let key = k == 4;
                let len = if long {
                    5.0
                } else if key {
                    4.0
                } else {
                    2.6
                };
                for side in [-1.0f32, 1.0] {
                    let from = cap_across / 2.0 + 2.2;
                    let (p, q) = (at(vertical, across + side * from, t), at(vertical, across + side * (from + len), t));
                    c.line(
                        p,
                        q,
                        if long { 1.0 } else { 0.8 },
                        Cap::Flat,
                        &solid(if key { Rgba::rgb(240, 120, 90) } else { ink }),
                    );
                }
            }
        }
        SliderSlot::Recessed => {
            // the slot sinks into its own recessed plate: shadow up left, a lit lip down right
            let half = (cap_across / 2.0 + 3.0).max(6.0);
            let (b0, b1) = (a0 - ext - 3.0, a1 + ext + 3.0);
            bar(c, vertical, across, b0 - 1.0, b1 + 1.0, 2.0 * half + 2.0, 3.0, white(52));
            bar(c, vertical, across, b0 - 1.0, b1 + 0.2, 2.0 * half + 1.2, 3.0, black(170));
            bar(c, vertical, across, b0 + 0.4, b1, 2.0 * half - 0.4, 2.6, Rgba::rgb(22, 23, 25));
            let ((x0, y0), (x1, y1)) = (at(vertical, across - half, b0), at(vertical, across + half, b1));
            gradient_rect(c, x0 + 1.0, y0 + 0.5, x1 - x0 - 2.0, ((y1 - y0) * 0.1).min(6.0), black(110), black(0));
            bar(c, vertical, across, a0 - ext, a1 + ext, 4.4, 2.0, Rgba::rgb(3, 3, 4));
            bar(c, vertical, across, a0 - ext + 1.0, a1 + ext - 1.0, 1.8, 0.9, Rgba::rgb(0, 0, 0));
        }
        SliderSlot::Lit => {
            // an LED strip under the slot: lit from the end the travel starts at (the bottom, the left) to the cap
            bar(c, vertical, across, a0 - ext, a1 + ext, 4.8, 2.2, Rgba::rgb(5, 5, 6));
            let (from, to) = if vertical { (at_cap, a1 + ext - 0.6) } else { (a0 - ext + 0.6, at_cap) };
            for k in 0..4 {
                bar(
                    c,
                    vertical,
                    across,
                    from - k as f32,
                    to + k as f32,
                    3.4 + k as f32 * 2.2,
                    2.0,
                    with_alpha(glow, 0.07),
                );
            }
            bar(c, vertical, across, from, to, 2.4, 1.2, glow);
            bar(c, vertical, across, from, to, 0.9, 0.5, mix(glow, Rgba::rgb(255, 255, 255), 0.75));
            // the unlit rest of the strip
            let (rf, rt) = if vertical { (a0 - ext + 0.6, at_cap) } else { (at_cap, a1 + ext - 0.6) };
            if rt > rf {
                bar(c, vertical, across, rf, rt, 2.0, 1.0, shade(glow, -0.82));
            }
        }
    }
}

/// A vertical slider of the wider set: the slot of `style` and the cap `cap` of `color` at `unit`
pub(crate) fn slider(c: &mut Canvas, w: f32, h: f32, unit: f32, cap: SliderCap, style: SliderSlot, color: u32) {
    let pad = cap.pad();
    let cx = w / 2.0;
    let y = pad + (1.0 - unit.clamp(0.0, 1.0)) * (h - 2.0 * pad);
    let cw = match cap {
        SliderCap::Bar => (w - 1.0).min(15.0),
        SliderCap::Ridged => (w - 2.0).min(11.0),
        SliderCap::Console => (w - 2.0).min(14.0),
        SliderCap::FlatAlu => (w - 1.0).min(15.0),
        SliderCap::Tall => (w - 2.0).min(12.0),
        SliderCap::Mini => (w - 2.0).min(9.0),
    };
    slot(c, true, cx, pad, h - pad, cw, style, glow_of(color), y);
    let body = Rgba::hex(color);
    match cap {
        SliderCap::Bar | SliderCap::Ridged => crate::rackkit::draw_slider_cap(c, w, cx, y, cap, body),
        SliderCap::Console => console_fader(c, cx, y, cw, 26.0, body),
        SliderCap::FlatAlu => flat_fader(c, cx, y, cw, 18.0, body),
        SliderCap::Tall => tall_fader(c, cx, y, cw, 30.0, body),
        SliderCap::Mini => mini_fader(c, cx, y, cw, 12.0, body),
    }
}

/// A cap's body: a rounded block shaded across its width (the light is from the left)
#[allow(clippy::too_many_arguments)]
fn block(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, body: Rgba, gloss: f32) {
    c.fill_rrect(x + 0.9, y + 1.4, w, h, r, &solid(black(110)));
    c.fill_rrect(
        x,
        y,
        w,
        h,
        r,
        &Paint::Linear {
            x0: x,
            y0: 0.0,
            x1: x + w,
            y1: 0.0,
            stops: vec![(0.0, shade(body, gloss)), (0.3, body), (1.0, shade(body, -0.5))],
        },
    );
}

/// A seventies British console fader's cap: a tall dark ribbed block with a colored insert across its middle
fn console_fader(c: &mut Canvas, cx: f32, y: f32, w: f32, h: f32, insert: Rgba) {
    let (x0, y0) = (cx - w / 2.0, y - h / 2.0);
    block(c, x0, y0, w, h, 2.2, Rgba::rgb(52, 53, 57), 0.3);
    for k in 0..4 {
        for base in [y0 + 2.4, y0 + h - 2.4 - 3.0 * 2.7] {
            c.fill_rect(x0 + 1.0, base + k as f32 * 2.7 * 0.8, w - 2.0, 0.7, black(110));
            c.fill_rect(x0 + 1.0, base + k as f32 * 2.7 * 0.8 + 0.7, w - 2.0, 0.5, white(22));
        }
    }
    // the insert
    let (iy, ih) = (y - 3.6, 7.2);
    c.fill_rrect(x0 + 0.9, iy - 0.6, w - 1.8, ih + 1.2, 1.4, &solid(black(150)));
    c.fill_rrect(
        x0 + 1.3,
        iy,
        w - 2.6,
        ih,
        1.1,
        &Paint::Linear {
            x0: 0.0,
            y0: iy,
            x1: 0.0,
            y1: iy + ih,
            stops: vec![(0.0, shade(insert, 0.4)), (0.4, insert), (1.0, shade(insert, -0.35))],
        },
    );
    c.fill_rect(x0 + 1.3, iy + 0.3, w - 2.6, 0.7, white(110));
    c.fill_rect(x0 + 1.3, y - 0.3, w - 2.6, 0.6, Rgba::rgb(240, 240, 234));
    c.fill_rect(x0 + 0.5, y0 + 0.5, w - 1.0, 0.8, white(90));
    c.fill_rect(x0 + 0.5, y0 + h - 1.3, w - 1.0, 0.8, black(130));
}

/// An eighties flat aluminium cap: brushed metal, a bevelled edge and one black line across it
fn flat_fader(c: &mut Canvas, cx: f32, y: f32, w: f32, h: f32, body: Rgba) {
    let (x0, y0) = (cx - w / 2.0, y - h / 2.0);
    block(c, x0, y0, w, h, 1.6, body, 0.6);
    for k in 0..(h as i32 - 2) {
        let n = noise(k as u32 * 5 + 2);
        c.fill_rect(
            x0 + 0.6,
            y0 + 1.0 + k as f32,
            w - 1.2,
            0.5,
            if n > 0.5 { white(((n - 0.5) * 60.0) as u8) } else { black(((0.5 - n) * 50.0) as u8) },
        );
    }
    c.fill_rect(x0 + 0.4, y0 + 0.4, w - 0.8, 1.0, white(150));
    c.fill_rect(x0 + 0.4, y0 + h - 1.4, w - 0.8, 1.0, black(110));
    c.fill_rect(x0 + 0.4, y0 + 0.4, 0.8, h - 0.8, white(70));
    c.fill_rect(x0 + 0.8, y - 0.7, w - 1.6, 1.4, Rgba::rgb(14, 14, 16));
    c.fill_rect(x0 + 0.8, y + 0.7, w - 1.6, 0.5, white(60));
}

/// A nineties tall grey cap: a slightly tapered block with a lit top, two grooves and a white line
fn tall_fader(c: &mut Canvas, cx: f32, y: f32, w: f32, h: f32, body: Rgba) {
    let (x0, y0) = (cx - w / 2.0, y - h / 2.0);
    let shape = [(x0 + 1.3, y0), (x0 + w - 1.3, y0), (x0 + w, y0 + h), (x0, y0 + h)];
    c.fill_polygon(&shape.map(|p| (p.0 + 0.9, p.1 + 1.5)), &solid(black(110)));
    c.fill_polygon(
        &shape,
        &Paint::Linear {
            x0,
            y0: 0.0,
            x1: x0 + w,
            y1: 0.0,
            stops: vec![(0.0, shade(body, 0.25)), (0.3, body), (1.0, shade(body, -0.5))],
        },
    );
    gradient_rect(c, x0 + 1.4, y0, w - 2.8, 3.0, white(110), white(0));
    c.fill_rect(x0 + 1.3, y0, w - 2.6, 0.8, white(130));
    for dy in [-6.0f32, -3.5, 3.5, 6.0] {
        c.fill_rect(x0 + 1.0, y + dy * 1.6 - 0.4, w - 2.0, 0.7, black(100));
        c.fill_rect(x0 + 1.0, y + dy * 1.6 + 0.3, w - 2.0, 0.5, white(30));
    }
    c.fill_rect(x0 + 1.0, y - 0.7, w - 2.0, 1.4, Rgba::rgb(238, 238, 232));
    c.fill_rect(x0 + 0.3, y0 + h - 1.0, w - 0.6, 1.0, black(120));
}

/// A miniature black cap, a graphic equalizer's, with a white line
fn mini_fader(c: &mut Canvas, cx: f32, y: f32, w: f32, h: f32, body: Rgba) {
    let (x0, y0) = (cx - w / 2.0, y - h / 2.0);
    block(c, x0, y0, w, h, 1.3, body, 0.5);
    c.fill_rect(x0 + 0.4, y0 + 0.4, w - 0.8, 0.8, white(100));
    c.fill_rect(x0 + 0.4, y0 + h - 1.2, w - 0.8, 0.8, black(130));
    c.fill_rect(x0 + 0.9, y - 0.5, w - 1.8, 1.0, Rgba::rgb(236, 236, 230));
}

/// The cap's centre along a horizontal slider's box (`pad` in from either end)
pub fn hslider_x(w: f32, unit: f32, pad: f32) -> f32 {
    pad + unit.clamp(0.0, 1.0) * (w - 2.0 * pad)
}

/// A horizontal slider: the slot of `style` and the cap `cap` of `color` at `unit` (0 at the left)
pub(crate) fn hslider(
    c: &mut Canvas,
    w: f32,
    h: f32,
    unit: f32,
    cap: crate::rackkit::HSliderCap,
    style: SliderSlot,
    color: u32,
) {
    use crate::rackkit::HSliderCap;
    let pad = cap.pad();
    let cy = h / 2.0;
    let x = hslider_x(w, unit, pad);
    let ch = match cap {
        HSliderCap::Crossfader => (h - 2.0).min(15.0),
        HSliderCap::Pan => (h - 2.0).min(14.0),
    };
    slot(c, false, cy, pad, w - pad, ch, style, glow_of(color), x);
    let body = Rgba::hex(color);
    match cap {
        HSliderCap::Crossfader => {
            // a wide black block, ribbed across, with a white line down its middle
            let (cw, y0) = (18.0, cy - ch / 2.0);
            let x0 = x - cw / 2.0;
            c.fill_rrect(x0 + 0.9, y0 + 1.4, cw, ch, 2.0, &solid(black(110)));
            c.fill_rrect(
                x0,
                y0,
                cw,
                ch,
                2.0,
                &Paint::Linear {
                    x0: 0.0,
                    y0,
                    x1: 0.0,
                    y1: y0 + ch,
                    stops: vec![(0.0, shade(body, 0.35)), (0.35, body), (1.0, shade(body, -0.5))],
                },
            );
            for k in 0..3 {
                for side in [-1.0f32, 1.0] {
                    let rx = x + side * (3.0 + k as f32 * 1.8) - 0.4;
                    c.fill_rect(rx, y0 + 1.5, 0.7, ch - 3.0, black(110));
                    c.fill_rect(rx + 0.7, y0 + 1.5, 0.4, ch - 3.0, white(24));
                }
            }
            c.fill_rect(x - 0.6, y0 + 0.8, 1.2, ch - 1.6, Rgba::rgb(238, 238, 232));
            c.fill_rect(x0 + 0.6, y0 + 0.4, cw - 1.2, 0.8, white(90));
            c.fill_rect(x0 + 0.6, y0 + ch - 1.2, cw - 1.2, 0.8, black(130));
        }
        HSliderCap::Pan => {
            // a small round-shouldered cap with a notch on its top edge
            let (cw, y0) = (12.0, cy - ch / 2.0);
            let x0 = x - cw / 2.0;
            c.fill_rrect(x0 + 0.9, y0 + 1.4, cw, ch, 4.5, &solid(black(110)));
            c.fill_rrect(
                x0,
                y0,
                cw,
                ch,
                4.5,
                &Paint::Radial {
                    cx: x0 + cw * 0.35,
                    cy: y0 + ch * 0.3,
                    radius: cw * 1.1,
                    stops: vec![(0.0, shade(body, 0.4)), (0.45, body), (1.0, shade(body, -0.55))],
                },
            );
            c.fill_rect(x - 0.5, y0 + 1.5, 1.0, ch - 3.0, contrast(body));
            c.fill_rect(x - 1.5, y0, 3.0, 1.3, black(160));
            c.arc(x0 + 1.0, y0 + 1.0, 8.0, 100.0, 60.0, 0.8, Cap::Round, white(110));
        }
    }
}

// ---- switches --------------------------------------------------------------------------------------------------

/// A sixties bat-handle toggle: a hex nut and a flat chrome bat that tilts to either side, its tip capped in `tint`
pub(crate) fn bat_toggle(c: &mut Canvas, w: f32, h: f32, tint: Rgba, on: bool) {
    let (cx, cy) = (w / 2.0, h / 2.0);
    c.fill_circle(cx + 0.5, cy + 0.9, 7.8, &solid(black(90)));
    let hex: Vec<(f32, f32)> = (0..6).map(|k| polar((cx, cy), k as f32 * 60.0 + 30.0, 7.6)).collect();
    c.fill_polygon(&hex, &dome((cx, cy), 7.6, Rgba::rgb(168, 172, 176), 0.5));
    for k in 0..6 {
        let (p, q) = (hex[k], hex[(k + 1) % 6]);
        c.line(p, q, 0.6, Cap::Flat, &solid(black(80)));
    }
    c.fill_circle(cx, cy, 4.4, &solid(Rgba::rgb(34, 35, 38)));
    c.fill_circle(cx, cy, 3.2, &dome((cx, cy), 3.2, Rgba::rgb(110, 114, 120), 0.5));
    // the bat: narrow at the pivot, broad and rounded at the tip
    let dir = if on { -1.0f32 } else { 1.0 };
    let tip = cy + dir * 15.0;
    let pivot = cy + dir * 2.0;
    let wide = |y: f32| 1.9 + 2.9 * ((y - pivot).abs() / 13.0).clamp(0.0, 1.0);
    let steps = 12;
    let mut left = Vec::new();
    let mut right = Vec::new();
    for k in 0..=steps {
        let y = pivot + (tip - pivot) * k as f32 / steps as f32;
        left.push((cx - wide(y) + 0.0, y));
        right.push((cx + wide(y), y));
    }
    let shape = |dx: f32, dy: f32| -> Vec<(f32, f32)> {
        let mut pts: Vec<(f32, f32)> = left.iter().map(|p| (p.0 + dx, p.1 + dy)).collect();
        let cap_y = tip + dir * 1.2;
        pts.push((cx - 3.2 + dx, cap_y + dy));
        pts.push((cx + dx, cap_y + dir * 0.5 + dy));
        pts.push((cx + 3.2 + dx, cap_y + dy));
        pts.extend(right.iter().rev().map(|p| (p.0 + dx, p.1 + dy)));
        pts
    };
    c.fill_polygon(&shape(1.5, 1.9), &solid(black(80)));
    c.fill_polygon(
        &shape(0.0, 0.0),
        &Paint::Linear {
            x0: cx - 4.0,
            y0: 0.0,
            x1: cx + 4.0,
            y1: 0.0,
            stops: vec![
                (0.0, Rgba::rgb(246, 247, 248)),
                (0.35, Rgba::rgb(176, 180, 186)),
                (0.7, Rgba::rgb(96, 100, 106)),
                (1.0, Rgba::rgb(190, 194, 198)),
            ],
        },
    );
    // the colored tip cover
    let cover_from = tip - dir * 4.0;
    let (y0, y1) = if dir < 0.0 { (tip - 1.0, cover_from) } else { (cover_from, tip + 1.0) };
    c.fill_rrect(
        cx - 4.0,
        y0.min(y1),
        8.0,
        (y1 - y0).abs(),
        2.6,
        &Paint::Linear {
            x0: cx - 4.0,
            y0: 0.0,
            x1: cx + 4.0,
            y1: 0.0,
            stops: vec![(0.0, shade(tint, 0.35)), (0.4, tint), (1.0, shade(tint, -0.5))],
        },
    );
    c.fill_rect(cx - 0.9, y0.min(y1) + 0.5, 0.9, (y1 - y0).abs() - 1.0, white(90));
    c.line((cx - 0.8, pivot + dir * 1.0), (cx - 0.8, tip - dir * 3.8), 0.7, Cap::Flat, &solid(white(130)));
}

/// An eighties push button with a colored square cap: a black bezel, the cap lit and pressed in when on
pub(crate) fn square_button(c: &mut Canvas, w: f32, h: f32, tint: Rgba, on: bool) {
    round_rect(c, 0.0, 1.0, w, h - 1.0, 2.4, black(150));
    round_rect(c, 0.5, 0.5, w - 1.0, h - 1.5, 2.2, Rgba::rgb(12, 12, 13));
    let (m, press) = (2.2, if on { 0.7 } else { 0.0 });
    let body = if on { mix(tint, Rgba::rgb(255, 255, 255), 0.18) } else { shade(tint, -0.5) };
    if on {
        round_rect(c, -1.5, -1.0, w + 3.0, h + 2.0, 4.0, with_alpha(tint, 0.13));
    }
    let (x, y, cw, ch) = (m, m + press, w - 2.0 * m, h - 2.0 * m - 0.5);
    c.fill_rrect(x, y, cw, ch, 1.8, &solid(black(90)));
    c.fill_rrect(
        x,
        y,
        cw - 0.4,
        ch - 0.6,
        1.6,
        &Paint::Linear {
            x0: 0.0,
            y0: y,
            x1: 0.0,
            y1: y + ch,
            stops: vec![(0.0, shade(body, 0.22)), (0.5, body), (1.0, shade(body, -0.28))],
        },
    );
    c.fill_rect(x + 1.0, y + 0.4, cw - 2.4, 0.9, white(if on { 130 } else { 80 }));
    c.fill_rect(x + 0.4, y + 1.0, 0.8, ch - 2.4, white(if on { 70 } else { 40 }));
    if on {
        c.fill_rrect(x + cw * 0.3, y + ch * 0.28, cw * 0.4, ch * 0.3, 2.0, &solid(white(50)));
    }
}

/// A rotary selector for two positions: a black pointer knob that turns between two engraved marks (`0` and `1`)
pub(crate) fn selector(c: &mut Canvas, w: f32, h: f32, tint: Rgba, on: bool) {
    let center = (w / 2.0, h / 2.0 + 1.5);
    let r = 10.0;
    // the engraved positions, one under each end of the throw
    let ink = Rgba::rgb(222, 222, 216);
    for (a, label) in [(-45.0f32, "0"), (45.0, "1")] {
        let (p, q) = (polar(center, a, r + 2.0), polar(center, a, r + 5.0));
        let lit_here = (a > 0.0) == on;
        c.line(p, q, 1.0, Cap::Flat, &solid(if lit_here { tint } else { ink }));
        let t = polar(center, a, r + 8.8);
        text(c, t.0, t.1 - 2.2, label, 4.4, 0xdedcd0, Align::Center);
    }
    let a = if on { 45.0 } else { -45.0 };
    c.fill_circle(center.0 + 0.7, center.1 + 1.2, r + 0.8, &solid(black(120)));
    c.fill_circle(center.0, center.1, r, &dome(center, r, Rgba::rgb(36, 37, 40), 0.35));
    let lug = [
        polar(center, a - 20.0, r * 0.98),
        polar(center, a + 20.0, r * 0.98),
        polar(center, a + 38.0, r * 0.4),
        polar(center, a - 38.0, r * 0.4),
    ];
    c.fill_polygon(&lug, &solid(shade(Rgba::rgb(36, 37, 40), 0.22)));
    c.fill_polygon(&lug.map(|p| (p.0 - 0.3, p.1 - 0.4)), &dome(center, r, Rgba::rgb(78, 80, 86), 0.3));
    c.arc(center.0 - r + 0.9, center.1 - r + 0.9, 2.0 * r - 1.8, 100.0, 70.0, 0.8, Cap::Round, white(70));
    c.line(polar(center, a, r * 0.3), polar(center, a, r * 0.92), 1.5, Cap::Round, &solid(Rgba::rgb(238, 236, 226)));
}

// ---- indicators ------------------------------------------------------------------------------------------------

/// An orange neon pilot lamp in a chrome bezel: a frosted lens that glows orange, the pair of electrodes in it
/// showing when lit (mains-powered gear of the fifties to the seventies)
pub fn neon(c: &mut Canvas, x: f32, y: f32, r: f32, level: f32) {
    let level = level.clamp(0.0, 1.0);
    let orange = Rgba::rgb(255, 120, 30);
    c.fill_circle(x + 0.6, y + 1.0, r + 2.6, &solid(black(100)));
    c.fill_circle(
        x,
        y,
        r + 2.2,
        &Paint::Radial {
            cx: x - r * 0.5,
            cy: y - r * 0.6,
            radius: r * 2.8,
            stops: vec![(0.0, Rgba::rgb(240, 242, 244)), (0.5, Rgba::rgb(144, 148, 154)), (1.0, Rgba::rgb(56, 58, 62))],
        },
    );
    c.fill_circle(x, y, r + 0.6, &solid(black(200)));
    if level > 0.02 {
        for k in 0..5 {
            c.fill_circle(
                x,
                y,
                r + 1.5 + k as f32 * 1.5,
                &solid(with_alpha(orange, 0.1 * level * (1.0 - k as f32 / 5.0))),
            );
        }
    }
    // the frosted dome
    let lens = mix(Rgba::rgb(104, 62, 40), orange, level);
    c.fill_circle(
        x,
        y,
        r,
        &Paint::Radial {
            cx: x - r * 0.15,
            cy: y - r * 0.2,
            radius: r * 1.3,
            stops: vec![(0.0, shade(lens, 0.3 + 0.4 * level)), (0.55, lens), (1.0, shade(lens, -0.45))],
        },
    );
    // the electrodes: two little plates, bright orange-white when the gas glows
    let tone = mix(Rgba::rgb(64, 38, 28), Rgba::rgb(255, 214, 150), level);
    for dx in [-0.3f32, 0.3] {
        c.fill_rrect(x + dx * r - r * 0.07, y - r * 0.42, r * 0.14, r * 0.84, r * 0.07, &solid(tone));
    }
    if level > 0.02 {
        for dx in [-0.3f32, 0.3] {
            c.fill_rrect(
                x + dx * r - r * 0.16,
                y - r * 0.5,
                r * 0.32,
                r * 1.0,
                r * 0.16,
                &solid(with_alpha(orange, 0.35 * level)),
            );
        }
    }
    c.arc(x - r * 0.78, y - r * 0.8, r * 1.3, 105.0, 55.0, 0.9, Cap::Round, white(110));
    c.fill_circle(x - r * 0.38, y - r * 0.45, r * 0.13, &solid(white(150)));
}

/// A panel lamp: a colored lens in a black gasket and a knurled chrome nut, its lens ringed with fresnel steps and
/// glowing (with a white-hot centre) when lit; `color` is the lens's, red or green or any
pub fn panel_lamp(c: &mut Canvas, x: f32, y: f32, r: f32, color: u32, level: f32) {
    let on = Rgba::hex(color);
    let level = level.clamp(0.0, 1.0);
    let nut = r + 3.2;
    c.fill_circle(x + 0.7, y + 1.1, nut + 0.8, &solid(black(100)));
    // the nut: chrome, a knurled edge
    c.fill_circle(
        x,
        y,
        nut,
        &Paint::Radial {
            cx: x - nut * 0.5,
            cy: y - nut * 0.6,
            radius: nut * 2.6,
            stops: vec![(0.0, Rgba::rgb(248, 249, 250)), (0.5, Rgba::rgb(150, 154, 158)), (1.0, Rgba::rgb(58, 60, 64))],
        },
    );
    let teeth = ((nut * 5.0) as i32).max(18);
    for k in 0..teeth {
        let a = k as f32 * 360.0 / teeth as f32;
        let t = lit(a);
        c.line(
            polar((x, y), a, nut - 1.1),
            polar((x, y), a, nut - 0.1),
            0.6,
            Cap::Flat,
            &solid(mix(black(130), white(110), t)),
        );
    }
    // the gasket
    c.fill_circle(x, y, r + 1.5, &solid(Rgba::rgb(12, 12, 14)));
    c.fill_circle(x, y, r + 0.8, &solid(Rgba::rgb(30, 30, 33)));
    if level > 0.02 {
        for k in 0..5 {
            c.fill_circle(x, y, r + 1.0 + k as f32 * 1.5, &solid(with_alpha(on, 0.1 * level * (1.0 - k as f32 / 5.0))));
        }
    }
    // the lens
    let body = mix(shade(on, -0.74), on, level);
    c.fill_circle(
        x,
        y,
        r,
        &Paint::Radial {
            cx: x - r * 0.25,
            cy: y - r * 0.3,
            radius: r * 1.5,
            stops: vec![(0.0, shade(body, 0.2 + 0.6 * level)), (0.55, body), (1.0, shade(body, -0.45))],
        },
    );
    for k in 1..4 {
        ring(c, x, y, r * k as f32 / 4.0, 0.45, if level > 0.5 { white(36) } else { black(60) });
    }
    if level > 0.02 {
        c.fill_circle(x, y, r * 0.3, &solid(with_alpha(mix(on, Rgba::rgb(255, 255, 255), 0.8), 0.55 * level)));
    }
    c.arc(x - r * 0.8, y - r * 0.82, r * 1.4, 105.0, 55.0, 0.9, Cap::Round, white(120));
    c.fill_circle(x - r * 0.4, y - r * 0.48, r * 0.12, &solid(white(160)));
}

/// A small round analogue needle meter: a black bezel round a paper face with a scale across its upper part, a red
/// zone at the end, a needle at `deflection` (0 to 1) with a counterweight, and a glass over it, lit from behind by
/// `lamp`. `(x, y)` is the centre, `r` the bezel's radius (14 or more to read)
#[allow(clippy::too_many_arguments)]
pub fn needle_meter(c: &mut Canvas, x: f32, y: f32, r: f32, deflection: f32, paper: u32, legend: &str, lamp: f32) {
    let face = Rgba::hex(paper);
    c.fill_circle(x + 1.0, y + 1.6, r + 1.2, &solid(black(120)));
    // the bezel: black plastic with a lit edge, a chrome lip inside it
    c.fill_circle(x, y, r, &dome((x, y), r, Rgba::rgb(26, 27, 30), 0.35));
    bevel(c, x, y, r - 0.6, 0.9, 90, 110);
    c.fill_circle(x, y, r * 0.9, &solid(Rgba::rgb(150, 154, 160)));
    c.fill_circle(x, y, r * 0.875, &solid(black(200)));
    let f = r * 0.86;
    c.fill_circle(
        x,
        y,
        f,
        &Paint::Radial {
            cx: x,
            cy: y + f * 0.7,
            radius: f * 1.7,
            stops: vec![(0.0, shade(face, 0.1 * lamp + 0.02)), (0.7, face), (1.0, shade(face, -0.28))],
        },
    );
    for k in 0..4 {
        c.fill_circle(
            x,
            y + f * 0.7,
            f * (0.2 + k as f32 * 0.12),
            &solid(Rgba::alpha(255, 206, 120, (11.0 * lamp) as u8)),
        );
    }
    // the scale: an arc across the top, the pivot low in the face
    let pivot = (x, y + f * 0.42);
    let radius = f * 0.74;
    let span = 52.0f32;
    let ink = Rgba::rgb(26, 24, 20);
    let red = Rgba::rgb(190, 34, 26);
    let zero = 0.78;
    c.arc(pivot.0 - radius, pivot.1 - radius, 2.0 * radius, 90.0 + span, -2.0 * span * zero, 1.0, Cap::Flat, ink);
    c.arc(
        pivot.0 - radius,
        pivot.1 - radius,
        2.0 * radius,
        90.0 + span - 2.0 * span * zero,
        -2.0 * span * (1.0 - zero),
        2.4,
        Cap::Flat,
        red,
    );
    let n = 11;
    let small = (r * 0.17).clamp(2.6, 5.5);
    for k in 0..n {
        let t = k as f32 / (n - 1) as f32;
        let a = -span + 2.0 * span * t;
        let long = k % 5 == 0;
        let color = if t > zero + 0.01 { red } else { ink };
        let len = if long { f * 0.13 } else { f * 0.07 };
        c.line(
            polar(pivot, a, radius),
            polar(pivot, a, radius + len),
            if long { 1.0 } else { 0.7 },
            Cap::Flat,
            &solid(color),
        );
        if long && r >= 22.0 {
            let p = polar(pivot, a, radius + f * 0.26);
            let label = ["0", "5", "10"][k / 5];
            text(
                c,
                p.0,
                p.1 - small / 2.0,
                label,
                small,
                if t > zero + 0.01 { 0xbe221a } else { 0x1a1814 },
                Align::Center,
            );
        }
    }
    text(c, x, y + f * 0.62, legend, (r * 0.15).clamp(2.6, 4.6), 0x1a1814, Align::Center);
    // the needle, with its shadow and the counterweight behind the pivot
    let a = -span + 2.0 * span * deflection.clamp(-0.03, 1.04);
    let (tail, tip) = (polar(pivot, a + 180.0, radius * 0.2), polar(pivot, a, radius + f * 0.1));
    c.line(
        (tail.0 + 1.0, tail.1 + 1.4),
        (tip.0 + 1.0, tip.1 + 1.4),
        1.0,
        Cap::Round,
        &solid(Rgba::alpha(40, 28, 10, 70)),
    );
    c.line(tail, tip, 0.95, Cap::Round, &solid(ink));
    c.fill_circle(pivot.0, pivot.1, f * 0.09, &solid(Rgba::rgb(40, 40, 44)));
    c.fill_circle(pivot.0 - f * 0.025, pivot.1 - f * 0.03, f * 0.035, &solid(white(110)));
    // the glass: a bright wedge across the upper left and a ring of light on its rim
    c.fill_polygon(
        &[
            (x - f * 0.9, y - f * 0.3),
            (x - f * 0.3, y - f * 0.88),
            (x + f * 0.1, y - f * 0.9),
            (x - f * 0.85, y + f * 0.1),
        ],
        &solid(white(17)),
    );
    c.arc(x - f, y - f, 2.0 * f, 110.0, 50.0, 0.8, Cap::Round, white(60));
}

/// A pair of LEDs for a signal and its peak: green (the signal's `level`, 0 to 1) and red (`peak`, lit above 0.5),
/// side by side, centre `(x, y)`, each of radius `r`
pub fn peak_pair(c: &mut Canvas, x: f32, y: f32, r: f32, level: f32, peak: f32) {
    let gap = r * 1.7;
    super::rackkit::led(c, x - gap, y, r, 0x30e070, level);
    super::rackkit::led(c, x + gap, y, r, 0xff3a2c, if peak > 0.5 { 1.0 } else { 0.0 });
}

/// A nixie tube readout: `s` in tubes of height `h` (each 0.62 of it wide), the left edge at `x`, the top at `y`.
/// Digits, a point and spaces. An orange wire digit glows in each lit tube, over the faint outlines of its unlit
/// neighbours of the stack and the anode mesh (the digital gear of the sixties and seventies)
pub fn nixie(c: &mut Canvas, x: f32, y: f32, h: f32, s: &str) {
    let w = h * 0.62;
    let gap = h * 0.1;
    let orange = Rgba::rgb(255, 128, 36);
    let mut at_x = x;
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let point = chars.get(i + 1) == Some(&'.');
        if ch == '.' {
            i += 1;
            continue;
        }
        // the glass envelope: a dark tube with a rounded top, its pins at the foot
        c.fill_rrect(at_x + 0.8, y + 1.4, w, h, w * 0.4, &solid(black(100)));
        c.fill_rrect(at_x, y, w, h, w * 0.4, &solid(Rgba::rgb(20, 14, 12)));
        c.fill_rrect(
            at_x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            w * 0.38,
            &Paint::Radial {
                cx: at_x + w / 2.0,
                cy: y + h * 0.5,
                radius: h * 0.7,
                stops: vec![(0.0, Rgba::rgb(56, 30, 20)), (0.6, Rgba::rgb(26, 16, 13)), (1.0, Rgba::rgb(10, 8, 8))],
            },
        );
        let lit_digit = ch.is_ascii_digit();
        // the anode mesh
        let (mx0, my0, mw, mh) = (at_x + w * 0.12, y + h * 0.12, w * 0.76, h * 0.7);
        let cols = ((mw / 1.4) as i32).max(3);
        let rows = ((mh / 1.4) as i32).max(3);
        for gx in 0..cols {
            for gy in 0..rows {
                if (gx + gy) % 2 == 0 {
                    c.fill_rect(
                        mx0 + gx as f32 * mw / cols as f32,
                        my0 + gy as f32 * mh / rows as f32,
                        0.45,
                        0.45,
                        with_alpha(orange, if lit_digit { 0.2 } else { 0.07 }),
                    );
                }
            }
        }
        if lit_digit {
            // the stack: every digit's cathode as a faint wire, the lit one glowing
            let size = h * 0.5;
            let top = y + h * 0.17;
            let mid = at_x + w / 2.0;
            for d in 0..10u8 {
                let g = char::from(b'0' + d);
                if g != ch {
                    text(c, mid, top, &g.to_string(), size, 0x4a2412, Align::Center);
                }
            }
            c.fill_circle(mid, top + size / 2.0, h * 0.42, &solid(with_alpha(orange, 0.08)));
            c.fill_circle(mid, top + size / 2.0, h * 0.3, &solid(with_alpha(orange, 0.1)));
            let glow = (size * 0.3).max(1.8);
            text_pen(c, mid, top, &ch.to_string(), size, with_alpha(orange, 0.3), glow);
            text_pen(c, mid, top, &ch.to_string(), size, Rgba::rgb(255, 150, 60), (size * 0.12).max(0.9));
            text_pen(c, mid, top, &ch.to_string(), size, Rgba::rgb(255, 224, 170), (size * 0.04).max(0.45));
        }
        if point {
            c.fill_circle(at_x + w * 0.82, y + h * 0.84, (h * 0.045).max(0.8) + 1.0, &solid(with_alpha(orange, 0.3)));
            c.fill_circle(at_x + w * 0.82, y + h * 0.84, (h * 0.045).max(0.8), &solid(Rgba::rgb(255, 190, 110)));
        }
        // the glass: a streak of reflection, the lit rim, the base
        c.fill_rrect(at_x + w * 0.12, y + h * 0.06, w * 0.1, h * 0.55, w * 0.05, &solid(white(34)));
        c.arc(at_x + 0.6, y + 0.6, w - 1.2, 110.0, 70.0, 0.7, Cap::Round, white(50));
        c.fill_rect(at_x + w * 0.1, y + h - 1.6, w * 0.8, 1.6, Rgba::rgb(70, 60, 50));
        for p in 0..5 {
            c.fill_rect(at_x + w * (0.2 + 0.15 * p as f32), y + h - 2.6, 0.5, 1.0, Rgba::rgb(150, 150, 150));
        }
        at_x += w + gap;
        i += 1;
    }
}

/// The stroke font's `s` in a pen of `pen` (the kit's own `text` has fixed pens)
fn text_pen(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: Rgba, pen: f32) {
    crate::rackkit::text_with_pen(c, x, y, s, size, color, Align::Center, pen);
}

/// The 5 by 7 dots of a character, from the stroke font (each stroke drawn onto the grid), as 7 rows of 5 bits
fn dots_of(ch: char) -> [u8; 7] {
    let mut rows = [0u8; 7];
    let (strokes, width) = crate::rackkit::glyph_of(ch);
    // a narrow character sits in the middle of the cell
    let shift = ((4.0 - width) / 2.0).round() as i32;
    let mut put = |x: i32, y: i32| {
        let x = x + shift;
        if (0..5).contains(&x) && (0..7).contains(&y) {
            rows[y as usize] |= 1 << (4 - x);
        }
    };
    for stroke in strokes {
        for pair in stroke.windows(2) {
            let ((x0, y0), (x1, y1)) =
                ((i32::from(pair[0].0), i32::from(pair[0].1)), (i32::from(pair[1].0), i32::from(pair[1].1)));
            let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
            for k in 0..=steps {
                put(
                    x0 + ((x1 - x0) as f32 * k as f32 / steps as f32).round() as i32,
                    y0 + ((y1 - y0) as f32 * k as f32 / steps as f32).round() as i32,
                );
            }
        }
        if stroke.len() == 1 {
            put(i32::from(stroke[0].0), i32::from(stroke[0].1));
        }
    }
    rows
}

/// A dot-matrix display's characters (the liquid crystal modules of the nineties): `s` in 5 by 7 dots, `dot` px
/// between the dots' centres, the top left of the first cell at `(x, y)`, in the colors of `g` over the glass a
/// [`crate::rackkit::glass`] has drawn. The unlit dots show faintly, as on the real ones
pub fn dot_matrix(c: &mut Canvas, x: f32, y: f32, s: &str, dot: f32, g: Glass) {
    let (_, on, off) = g.colors();
    let (on, off) = (Rgba::hex(on), Rgba::hex(off));
    let size = dot * 0.78;
    for (n, ch) in s.chars().enumerate() {
        let rows = dots_of(ch);
        let x0 = x + n as f32 * dot * 6.0;
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5 {
                let (px, py) = (x0 + rx as f32 * dot, y + ry as f32 * dot);
                let lit_dot = row & (1 << (4 - rx)) != 0;
                if lit_dot {
                    if g.glows() {
                        c.fill_rect(px - size * 0.4, py - size * 0.4, size * 1.8, size * 1.8, with_alpha(on, 0.14));
                    } else {
                        c.fill_rect(px + 0.35, py + 0.45, size, size, black(36));
                    }
                }
                c.fill_rect(px, py, size, size, if lit_dot { on } else { off });
            }
        }
    }
}

// ---- plates ----------------------------------------------------------------------------------------------------

/// A pebbled vinyl covering (tolex) over the rectangle in `color`: a leathery grain of tiny dimples, each lit on its
/// upper left, and a slow mottling
pub fn tolex(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, color: u32) {
    let base = Rgba::hex(color);
    gradient_rect(c, x, y, w, h, shade(base, 0.05), shade(base, -0.08));
    // the mottling: broad soft patches of the vinyl's sheen
    for k in 0..(w * h / 900.0) as u32 {
        let (px, py) = (x + noise(k * 2 + 41) * w, y + noise(k * 2 + 42) * h);
        let r = 8.0 + noise(k + 3) * 14.0;
        let light = noise(k + 17) > 0.5;
        c.fill_circle(px, py, r, &solid(if light { white(6) } else { black(8) }));
    }
    // the pebbles
    let count = (w * h / 3.2) as u32;
    for k in 0..count {
        let (px, py) = (x + noise(k * 2 + 1) * w, y + noise(k * 2 + 2) * h);
        let r = 0.9 + noise(k + 5) * 0.8;
        // a raised pebble: a dark seam round it, its upper left catching the light
        c.fill_circle(px + 0.3, py + 0.35, r, &solid(black(26)));
        c.fill_circle(px - 0.1, py - 0.12, r * 0.82, &solid(shade(base, 0.04 + 0.05 * noise(k + 9))));
        c.fill_circle(px - 0.3, py - 0.35, r * 0.36, &solid(white(22)));
    }
}

/// Diamond plate over the rectangle in `color`: brushed aluminium between raised lozenges in a staggered pattern (each
/// cell's lozenge turned 90 degrees from its neighbours'), the light from the upper left: a bright edge on each
/// lozenge's upper left, a shadow under its lower right
pub fn diamond_plate(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, color: u32) {
    let base = Rgba::hex(color);
    gradient_rect(c, x, y, w, h, shade(base, 0.08), shade(base, -0.08));
    // the brushing between the lozenges
    let rows = (h * c.scale) as u32;
    for k in 0..rows {
        let n = noise(k * 7 + 11);
        let line = if n > 0.5 { white(255) } else { black(255) };
        c.fill_rect(x, y + k as f32 / c.scale, w, 1.0 / c.scale, with_alpha(line, (n - 0.5).abs() * 0.12));
    }
    let pitch = 10.0f32;
    let (half_len, half_wid) = (3.9f32, 1.25f32);
    let lozenge = |cx: f32, cy: f32, flip: bool, k: f32| -> [(f32, f32); 4] {
        // a long rhombus on the diagonal, `k` the share of its size
        let (l, wd) = (half_len * k, half_wid * k);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let axis = if flip { (s, -s) } else { (s, s) };
        let perp = (-axis.1, axis.0);
        [
            (cx + axis.0 * l, cy + axis.1 * l),
            (cx + perp.0 * wd, cy + perp.1 * wd),
            (cx - axis.0 * l, cy - axis.1 * l),
            (cx - perp.0 * wd, cy - perp.1 * wd),
        ]
    };
    let (cols, lines) = ((w / pitch) as i32 + 2, (h / (pitch * 0.5)) as i32 + 2);
    for j in 0..lines {
        for i in 0..cols {
            let (cx, cy) = (x + i as f32 * pitch + 0.5 * pitch * (j % 2) as f32, y + j as f32 * pitch * 0.5);
            let flip = (i + j / 2) % 2 == 1;
            let shift = |p: [(f32, f32); 4], dx: f32, dy: f32| p.map(|(a, b)| (a + dx, b + dy));
            let body = lozenge(cx, cy, flip, 1.0);
            c.fill_polygon(&shift(body, 0.7, 0.9), &solid(black(78)));
            c.fill_polygon(&shift(body, -0.45, -0.55), &solid(white(120)));
            c.fill_polygon(&body, &solid(shade(base, 0.02 + 0.05 * noise((i * 31 + j * 17) as u32 + 3))));
            // the crown of the lozenge, a touch brighter along its length
            c.fill_polygon(&lozenge(cx - 0.15, cy - 0.2, flip, 0.55), &solid(white(34)));
        }
    }
}

/// A strip of tolex: the covering with a welted, stitched edge on both long sides and a seam of dark thread (for the
/// band of an amplifier-like unit)
pub fn tolex_strip(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, color: u32) {
    tolex(c, x, y, w, h, color);
    let base = Rgba::hex(color);
    for (edge, dir) in [(y, 1.0f32), (y + h, -1.0)] {
        // the welt: a rolled edge, lit on top and shaded under
        let (a, b) = if dir > 0.0 { (edge, edge + 3.0) } else { (edge - 3.0, edge) };
        gradient_rect(
            c,
            x,
            a,
            w,
            b - a,
            if dir > 0.0 { shade(base, 0.25) } else { shade(base, -0.4) },
            if dir > 0.0 { shade(base, -0.25) } else { shade(base, 0.1) },
        );
        c.fill_rect(x, if dir > 0.0 { edge + 3.0 } else { edge - 4.0 }, w, 1.0, black(110));
        // the stitches
        let sy = edge + dir * 5.4;
        let mut sx = x + 3.0;
        while sx + 3.0 < x + w {
            c.line((sx, sy), (sx + 3.0, sy), 0.9, Cap::Round, &solid(Rgba::rgb(40, 38, 36)));
            c.line((sx, sy - 0.8), (sx + 3.0, sy - 0.8), 0.5, Cap::Round, &solid(white(30)));
            sx += 5.0;
        }
    }
}

/// Wooden end cheeks: a panel `cheek` wide at each end of `w` by `h`, of `color`'s wood, grained along its length, its
/// inner edge chamfered and lit (the side panels of seventies synthesizers and organs)
pub fn wood_cheeks(c: &mut Canvas, w: f32, h: f32, cheek: f32, color: u32) {
    let wood = Rgba::hex(color);
    for (k, x0) in [0.0, w - cheek].into_iter().enumerate() {
        let seed = k as u32 * 977;
        // the wood's tone, a gloss across its width
        c.fill_rrect(
            x0,
            0.0,
            cheek,
            h,
            0.0,
            &Paint::Linear {
                x0,
                y0: 0.0,
                x1: x0 + cheek,
                y1: 0.0,
                stops: vec![(0.0, shade(wood, 0.14)), (0.5, shade(wood, 0.02)), (1.0, shade(wood, -0.14))],
            },
        );
        // the figure: broad darker and lighter bands that drift along the length
        for i in 0..(cheek / 3.0) as u32 {
            let base = x0 + noise(i * 5 + seed + 21) * cheek;
            let (phase, amp) = (noise(i * 5 + seed + 22) * std::f32::consts::TAU, 0.6 + noise(i * 5 + seed + 23) * 1.4);
            let tone = if i % 2 == 0 { black(14) } else { white(9) };
            let width = 1.6 + noise(i * 5 + seed + 24) * 2.2;
            let mut prev = (base, 0.0f32);
            let mut y = 5.0;
            while y <= h + 5.0 {
                let px = (base + (y * 0.03 + phase).sin() * amp * 2.0).clamp(x0, x0 + cheek);
                c.line(prev, (px, y.min(h)), width, Cap::Flat, &solid(tone));
                prev = (px, y.min(h));
                y += 5.0;
            }
        }
        // the grain: fine long lines
        let lines = (cheek * 3.2) as u32;
        for i in 0..lines {
            let base = x0 + noise(i * 3 + seed + 1) * cheek;
            let phase = noise(i * 3 + seed + 2) * std::f32::consts::TAU;
            let amp = 0.3 + noise(i * 3 + seed + 3) * 0.9;
            let dark = noise(i + seed + 70) > 0.4;
            let tone = if dark {
                black((10.0 + noise(i + seed + 9) * 30.0) as u8)
            } else {
                white((6.0 + noise(i + seed + 11) * 16.0) as u8)
            };
            let mut prev = (base, 0.0f32);
            let mut y = 4.0;
            while y <= h + 4.0 {
                let px = (base + (y * 0.05 + phase).sin() * amp + (y * 0.017 + phase * 2.0).sin() * amp * 1.6)
                    .clamp(x0, x0 + cheek);
                c.line(prev, (px, y.min(h)), 0.5, Cap::Flat, &solid(tone));
                prev = (px, y.min(h));
                y += 4.0;
            }
        }
        // the inner edge: a lit chamfer, then a shadow cast on the plate
        let inner = if k == 0 { x0 + cheek } else { x0 };
        c.fill_rect(if k == 0 { inner - 1.2 } else { inner }, 0.0, 1.2, h, white(60));
        for s in 0..3 {
            let sx = if k == 0 { inner + s as f32 } else { inner - (s + 1) as f32 };
            c.fill_rect(sx, 0.0, 1.0, h, black(56 - s as u8 * 18));
        }
        // the outer edge, rounded off, and the end grain at the top and bottom
        c.fill_rect(
            if k == 0 { x0 } else { x0 + cheek - 1.0 },
            0.0,
            1.0,
            h,
            if k == 0 { white(40) } else { black(60) },
        );
        c.fill_rect(x0, 0.0, cheek, 1.0, white(46));
        c.fill_rect(x0, h - 1.0, cheek, 1.0, black(110));
    }
}

/// A screen-printed stripe: a band of flat ink (with a few pinholes where the screen missed), with `pins` fine pinstripes
/// above and below it (the accent band of gear of every era)
pub fn stripe(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, color: u32, pins: u32) {
    let ink = Rgba::hex(color);
    c.fill_rect(x, y, w, h, ink);
    // a slight build-up of ink along the lower edge and a thin lighter top
    c.fill_rect(x, y + h - 0.7, w, 0.7, black(30));
    c.fill_rect(x, y, w, 0.6, white(26));
    for k in 0..(w * h / 14.0) as u32 {
        let (px, py) = (x + noise(k * 2 + 11) * w, y + noise(k * 2 + 12) * h);
        c.fill_rect(px, py, 0.5, 0.5, white(28));
    }
    for k in 0..pins {
        let off = h * 0.5 + 2.0 + k as f32 * 2.2;
        let wd = (0.8 - k as f32 * 0.15).max(0.5);
        c.fill_rect(x, y - off, w, wd, ink);
        c.fill_rect(x, y + h + off - wd, w, wd, ink);
    }
}
