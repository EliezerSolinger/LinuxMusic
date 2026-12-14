//! An acoustic double bass (an upright bass), gamba shoulders and violin-style lower corners, drawn with the instruments' kit
//! ([`crate::rackkit_instruments`]).
//!
//! The choices: a spruce top under a red-brown varnish that darkens toward the edge, with two f-holes; maple ribs seen as
//! a thin band at the edge; an ebony fingerboard on a maple neck; a maple pegbox and scroll with four geared machines
//! (nickel, with pearl-white keys); a maple bridge; an ebony tailpiece with fine-tuners; an ebony endpin rod with a steel
//! spike; four orchestra strings (E A D G, the E at the top).
//!
//! Drawn lying horizontally like the electric basses so that the instrument card keeps its width and its aspect: the
//! scroll to the left and the body to the right, the face up, the E string at the top. The geometry is in millimetres
//! (1 unit is 1 mm): the strings are 1050 mm long (the nut at 225 px of the reference photo, the bridge at 1003 px), the
//! instrument measures about 1830 mm from the scroll to the foot and a bit more with the endpin out, the lower bout is
//! 560 mm across.
//!
//! Traced from a photograph of a gamba-shouldered double bass (Andrew Kepert, CC BY-SA 3.0, Wikimedia Commons,
//! `AGK_bass1_full.jpg`); the points below are that photo's pixels (`pp`), stretched to the real scale along the strings
//! (1.35 mm per px) and across (1.05 mm per px).

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    Coat, Gloss, Layer, Mask, Metal, P, Path, Species, StringKind, Surface, Wood, Figure, fbm, metal_with,
    paint_surface, paint_wood, plastic, screw_head, string, vnoise,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.505 px per mm: the 1830 mm instrument and its endpin fill the card with a margin each side
    draw(&mut layer, (14.0, SIZE.1 / 2.0), 0.505);
    layer
}

/// The photo's pixel (x across, y along from the scroll's tip) to mm: along the strings, then across (the photo's left,
/// the E string's side, is up in the drawing)
fn mm(px: f32, py: f32) -> P {
    ((py - 40.0) * 1.35, (px - 335.0) * 1.05)
}

/// The body's outline in the photo's pixels, the left half (the bass side) from the neck down; the right half mirrors it
/// about x = 335. `true` marks a corner
fn body_left() -> Vec<(f32, f32, bool)> {
    vec![
        (305.0, 548.0, false),
        (284.0, 568.0, false),
        (250.0, 596.0, false),
        (214.0, 633.0, false),
        (184.0, 672.0, false),
        (160.0, 722.0, false),
        (144.0, 772.0, false),
        (137.0, 814.0, false),
        (135.0, 843.0, true),
        (150.0, 858.0, false),
        (168.0, 869.0, false),
        (178.0, 892.0, false),
        (180.0, 928.0, false),
        (170.0, 968.0, false),
        (148.0, 1004.0, false),
        (116.0, 1020.0, false),
        (101.0, 1033.0, true),
        (86.0, 1064.0, false),
        (70.0, 1112.0, false),
        (62.0, 1180.0, false),
        (63.0, 1250.0, false),
        (74.0, 1308.0, false),
        (100.0, 1354.0, false),
        (150.0, 1385.0, false),
        (230.0, 1402.0, false),
        (335.0, 1407.0, false),
    ]
}

/// The body's outline as a closed path in mm
fn body_path(k: f32, o: P) -> Path {
    let left = body_left();
    let mut pts: Vec<(f32, f32, bool)> = left.iter().map(|&(x, y, c)| (x, y, c)).collect();
    // the right half, from the bottom centre back up (the centre point is not repeated)
    for &(x, y, c) in left.iter().rev().skip(1) {
        pts.push((670.0 - x, y, c));
    }
    let mapped: Vec<(f32, f32, bool)> = pts
        .iter()
        .map(|&(x, y, c)| {
            let m = mm(x, y);
            (o.0 + m.0 * k, o.1 + m.1 * k, c)
        })
        .collect();
    Path::spline_corners(&mapped, true)
}

/// One f-hole as a mask: a variable-width stroke along its spine (the photo's left one; `mirror` for the right) with a
/// round eye at each end, the upper eye turned in toward the bridge
fn f_hole(layer: &Layer, o: P, k: f32, mirror: bool) -> Mask {
    let spine: [(f32, f32); 9] = [
        (272.0, 927.0),
        (255.0, 921.0),
        (236.0, 929.0),
        (224.0, 950.0),
        (219.0, 990.0),
        (219.0, 1030.0),
        (208.0, 1060.0),
        (190.0, 1078.0),
        (174.0, 1074.0),
    ];
    let widths_mm = [8.0f32, 10.5, 10.5, 8.5, 7.0, 7.0, 9.0, 11.0, 11.0];
    let to = |p: (f32, f32)| {
        let x = if mirror { 670.0 - p.0 } else { p.0 };
        let m = mm(x, p.1);
        (o.0 + m.0 * k, o.1 + m.1 * k)
    };
    let pts: Vec<P> = spine.iter().map(|&p| to(p)).collect();
    // a smooth path through the spine, sampled, so the stroke is round
    let n = pts.len();
    let at = |i: isize| pts[i.clamp(0, n as isize - 1) as usize];
    let mut sampled: Vec<P> = Vec::new();
    let mut widths: Vec<f32> = Vec::new();
    for i in 0..(n as isize - 1) {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for j in 0..12 {
            let t = j as f32 / 12.0;
            let cr = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (-a + 3.0 * b - 3.0 * c + d) * t * t * t);
            sampled.push((cr(p0.0, p1.0, p2.0, p3.0), cr(p0.1, p1.1, p2.1, p3.1)));
            widths.push((widths_mm[i as usize] * (1.0 - t) + widths_mm[i as usize + 1] * t) * k);
        }
    }
    sampled.push(pts[n - 1]);
    widths.push(widths_mm[n - 1] * k);
    let mut m = Mask::stroke_var(&sampled, &widths, layer.scale);
    // the eyes
    let e1 = to(spine[0]);
    let e2 = to(spine[8]);
    m = m.union(&Mask::from_path(&Path::circle(e1.0, e1.1, 6.0 * k), layer.scale));
    m = m.union(&Mask::from_path(&Path::circle(e2.0, e2.1, 8.2 * k), layer.scale));
    m
}

/// The scroll and the pegbox's front: a maple volute, its cheeks and the box that holds the machines. Its outline in
/// the photo's pixels, the left half from the tip; the right half mirrors it
fn scroll_left() -> Vec<(f32, f32, bool)> {
    vec![
        (335.0, 38.0, false),
        (318.0, 42.0, false),
        (302.0, 52.0, false),
        (297.0, 66.0, false),
        (303.0, 80.0, false),
        (312.0, 92.0, false),
        (313.0, 108.0, false),
        (310.0, 130.0, false),
        (309.0, 165.0, false),
        (311.0, 200.0, false),
        (314.0, 226.0, false),
    ]
}

/// A maple colour finish: a warm amber over the grain, with flame
fn maple_wood(seed: u32) -> Wood {
    Wood::new(Species::Maple).figure(Figure::Flame).seed(seed)
}

/// The whole instrument, drawn into `layer`: the scroll's tip at `origin.0`, the centre line at `origin.1`, `k` px per mm
pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let at = |u: f32, v: f32| (origin.0 + u * k, origin.1 + v * k);
    let pp = |x: f32, y: f32| {
        let m = mm(x, y);
        at(m.0, m.1)
    };
    let sc = layer.scale;

    // ---- the body ----
    let top_path = body_path(k, origin);
    let top = Mask::from_path(&top_path, sc);
    layer.drop_shadow(&top, 3.0, 6.0, 9.0, 0.5);
    // the ribs: a band of flamed maple under the edge of the top, a hair wider than it
    let ribs = Mask::from_path(&top_path.offset(2.6), sc);
    paint_surface(
        layer,
        &ribs,
        &Surface::new(maple_wood(5).angle(90.0), Coat::Translucent { tint: 0x8a3a12, amount: 0.62 }).relief(1.6, 0.0),
    );
    // the top: spruce, its grain along the strings, under a red-brown varnish deeper at the rim
    let spruce = Wood::new(Species::Spruce).seed(3).scale(1.1);
    paint_surface(
        layer,
        &top,
        &Surface::new(spruce, Coat::Sunburst { inner: Some(0x8a3410), mid: 0x5e200a, outer: 0x2e0f05, width: 40.0 * k + 12.0 })
            .gloss(Gloss { spec: 0.38, shin: 40.0, env: 0.22, sheen: 0.14, curve: 0.45, ..Gloss::GLOSS })
            .relief(2.6, 18.0)
            .worn(0.05),
    );
    // the varnish's depth: a red-brown glaze, cloudier toward the lower bout, where it pools
    layer.fill(&top, &|x, y| {
        let cloud = fbm(x * 0.02, y * 0.02, 17, 3);
        let a = 0.30 + 0.22 * cloud;
        Rgba { r: 0.50, g: 0.15, b: 0.03, a }
    });
    // the purfling: a black line inlaid a few millimetres inside the edge, with a pale line in it
    let pur = top_path.offset(-7.0 * k - 1.0);
    layer.outline(&pur, 1.5, Rgba::alpha(24, 12, 8, 200));
    layer.outline(&top_path.offset(-7.0 * k - 2.2), 0.55, Rgba::alpha(236, 220, 176, 130));

    // ---- the neck, the fingerboard, the pegbox and scroll ----
    let nut_u = (225.0 - 40.0) * 1.35;
    let board_end_u = (858.0 - 40.0) * 1.35;
    let neck_hw = |u: f32| {
        // the neck's half width: 26 mm at the nut to 41 mm where it meets the body
        let t = ((u - nut_u) / ((548.0 - 40.0) * 1.35 - nut_u)).clamp(0.0, 1.0);
        26.0 + 15.0 * t
    };
    let board_hw = |u: f32| {
        let t = ((u - nut_u) / (board_end_u - nut_u)).clamp(0.0, 1.0);
        21.0 + 19.0 * t
    };
    let neck_end_u = (560.0 - 40.0) * 1.35;
    let neck_poly = Path::polygon(&[
        at(nut_u, -neck_hw(nut_u)),
        at(neck_end_u, -neck_hw(neck_end_u)),
        at(neck_end_u, neck_hw(neck_end_u)),
        at(nut_u, neck_hw(nut_u)),
    ]);
    let neck_m = Mask::from_path(&neck_poly, sc);
    layer.drop_shadow(&neck_m, 1.0, 2.0, 3.0, 0.5);
    paint_wood(layer, &neck_m, maple_wood(8).angle(0.0).dyed(0xb4561a, 0.45), Gloss { spec: 0.4, shin: 40.0, env: 0.16, ..Gloss::GLOSS }, 1.6);

    // the scroll: left half outlined, mirrored for the right
    let mut sp: Vec<(f32, f32, bool)> = scroll_left()
        .iter()
        .map(|&(x, y, c)| {
            let p = pp(x, y);
            (p.0, p.1, c)
        })
        .collect();
    for &(x, y, c) in scroll_left().iter().rev().skip(1).take(10) {
        let p = pp(670.0 - x, y);
        sp.push((p.0, p.1, c));
    }
    // the scroll's tip is where the two halves meet; close at the nut end
    let scroll = Mask::from_path(&Path::spline_corners(&sp, true), sc);
    layer.drop_shadow(&scroll, 1.2, 2.4, 3.2, 0.5);
    paint_surface(
        layer,
        &scroll,
        &Surface::new(maple_wood(11).angle(0.0).dyed(0xb4561a, 0.5), Coat::Translucent { tint: 0xa7410f, amount: 0.35 })
            .gloss(Gloss { spec: 0.5, shin: 50.0, env: 0.24, ..Gloss::GLOSS })
            .relief(2.0, 6.0),
    );
    // the scroll's volute seen from the front: its two cheek turns as short curved ridges either side of the centre line
    for s in [-1.0f32, 1.0] {
        let spiral: Vec<P> = (0..28)
            .map(|i| {
                let a = i as f32 * 0.32 + if s < 0.0 { 0.0 } else { 0.0 };
                let r = (7.5 - i as f32 * 0.2) * 1.0;
                let c = at(100.0, s * 15.0);
                (c.0 + a.cos() * r * k * 1.3, c.1 + s * a.sin() * r * k * 1.3)
            })
            .collect();
        layer.polyline(&spiral, 0.9, Rgba::alpha(70, 25, 6, 120));
    }
    // the ridge down the middle
    layer.line(at(30.0, 0.0), at(300.0, 0.0), 2.4 * k + 0.4, Rgba::alpha(255, 214, 150, 60));
    // the pegbox's two dark slots (the strings' way) between the machines
    let slot = Mask::from_path(&Path::rrect(at(190.0, -4.5).0, at(190.0, -4.5).1, (385.0 - 190.0) * k, 9.0 * k, 1.0), sc);
    layer.fill_color(&slot, Rgba::alpha(12, 6, 4, 235));
    let rim = Mask::from_path(&Path::rrect(at(190.0, -4.5).0, at(190.0, -4.5).1, (385.0 - 190.0) * k, 9.0 * k, 1.0).offset(0.6), sc).minus(&slot);
    layer.fill_color(&rim, Rgba::alpha(255, 190, 120, 70));

    // the ebony fingerboard, from the nut to its rounded end
    let board_poly = Path::spline_corners(
        &[
            {
                let p = at(nut_u, -board_hw(nut_u));
                (p.0, p.1, true)
            },
            {
                let p = at(board_end_u - 20.0, -board_hw(board_end_u - 20.0));
                (p.0, p.1, true)
            },
            {
                let p = at(board_end_u, -board_hw(board_end_u) + 5.0);
                (p.0, p.1, false)
            },
            {
                let p = at(board_end_u + 4.0, 0.0);
                (p.0, p.1, false)
            },
            {
                let p = at(board_end_u, board_hw(board_end_u) - 5.0);
                (p.0, p.1, false)
            },
            {
                let p = at(board_end_u - 20.0, board_hw(board_end_u - 20.0));
                (p.0, p.1, true)
            },
            {
                let p = at(nut_u, board_hw(nut_u));
                (p.0, p.1, true)
            },
        ],
        true,
    );
    let board = Mask::from_path(&board_poly, sc);
    layer.drop_shadow(&board, 1.0, 2.0, 2.4, 0.55);
    paint_wood(layer, &board, Wood::new(Species::Ebony).seed(14).angle(0.0), Gloss { spec: 0.7, shin: 55.0, env: 0.35, sheen: 0.16, curve: 0.9, ..Gloss::GLOSS }, 2.0);
    // the nut: a thin ebony bar with four grooves
    let nut_bar = Mask::from_path(&Path::rrect(at(nut_u - 5.0, -board_hw(nut_u) - 1.5).0, at(nut_u - 5.0, -board_hw(nut_u) - 1.5).1, 6.0 * k, (2.0 * board_hw(nut_u) + 3.0) * k, 0.6), sc);
    plastic(layer, &nut_bar, 0x15110f, 1.0, Gloss { spec: 0.6, shin: 50.0, env: 0.2, ..Gloss::SATIN });

    // ---- the four machines in the pegbox, two to a side, geared (nickel) with pearl-white keys ----
    let machine = |layer: &mut Layer, u: f32, side: f32| {
        // the plate and the gear on the pegbox's cheek, the shaft out to the key
        let base = at(u, side * 24.0);
        let plate = Mask::from_path(&Path::rrect(base.0 - 9.0 * k, base.1 - 4.0 * k - if side < 0.0 { 4.0 * k } else { 0.0 }, 18.0 * k, 8.0 * k + 4.0 * k, 1.0), sc);
        layer.drop_shadow(&plate, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &plate, Metal::Nickel, 1.2, 1.0, 0.6);
        let shaft_end = at(u, side * 46.0);
        layer.line(base, shaft_end, 1.9, Rgba::alpha(0, 0, 0, 90));
        layer.line((base.0 - 0.3, base.1 - 0.3), (shaft_end.0 - 0.3, shaft_end.1 - 0.3), 1.4, Rgba::hex(0xc9ccd0));
        // the butterfly key
        let key = Mask::from_path(&Path::ellipse(shaft_end.0, shaft_end.1 + side * 4.0, 9.5 * k.max(0.6), 4.2 * k.max(0.6) + 1.5), sc);
        layer.drop_shadow(&key, 0.6, 1.2, 1.4, 0.45);
        plastic(layer, &key, 0xf0ebdc, 2.2, Gloss { spec: 0.4, shin: 30.0, env: 0.1, ..Gloss::SATIN });
        let ctr = Mask::from_path(&Path::circle(base.0, base.1 - side * 0.0, 3.0), sc);
        metal_with(layer, &ctr, Metal::Nickel, 1.8, 1.2, 0.2);
        screw_head(layer, (base.0, base.1), 1.2, Metal::Steel, false, 25.0);
    };
    // the E and D on the bass side, the A and G on the other
    let mu = |py: f32| (py - 40.0) * 1.35;
    machine(layer, mu(138.0), -1.0);
    machine(layer, mu(186.0), -1.0);
    machine(layer, mu(150.0), 1.0);
    machine(layer, mu(198.0), 1.0);

    // ---- the f-holes ----
    for mirror in [false, true] {
        let f = f_hole(layer, origin, k, mirror);
        // a hair of varnish-light around the cut, then the dark inside
        layer.fill_color(&f.blurred(1.2), Rgba::alpha(255, 190, 120, 40));
        layer.fill_color(&f, Rgba::alpha(10, 4, 2, 250));
        layer.fill_color(&f.translated(0.5, 0.7).minus(&f), Rgba::alpha(255, 205, 140, 60));
    }

    // ---- the tailpiece: ebony, tapering to the foot, with four fine-tuners, its gut to the endpin ----
    let tail_pts: [(f32, f32); 10] = [
        (293.0, 1138.0),
        (378.0, 1138.0),
        (384.0, 1168.0),
        (382.0, 1214.0),
        (366.0, 1290.0),
        (352.0, 1370.0),
        (318.0, 1370.0),
        (304.0, 1290.0),
        (288.0, 1214.0),
        (286.0, 1168.0),
    ];
    let tail_path = Path::spline_corners(
        &tail_pts
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| {
                let p = pp(x, y);
                (p.0, p.1, i < 2 || i == 5 || i == 6)
            })
            .collect::<Vec<_>>(),
        true,
    );
    // the tailgut: a loop of wire from the tailpiece's foot to the endpin collar
    let gut_from = pp(335.0, 1366.0);
    let endpin_u = (1407.0 - 40.0) * 1.35;
    let gut_to = at(endpin_u - 8.0, 0.0);
    layer.line(gut_from, gut_to, 2.0 * k + 0.4, Rgba::alpha(12, 10, 10, 90));
    layer.line(gut_from, gut_to, 1.3 * k + 0.3, Rgba::hex(0x8d9094));

    let tail = Mask::from_path(&tail_path, sc);
    layer.drop_shadow(&tail, 1.5, 3.0, 4.0, 0.55);
    paint_wood(layer, &tail, Wood::new(Species::Ebony).seed(21).angle(0.0), Gloss { spec: 0.7, shin: 60.0, env: 0.35, sheen: 0.14, curve: 0.8, ..Gloss::GLOSS }, 3.0);
    // the fine-tuner bar (nickel) across the tailpiece's top part, with four adjuster screws
    let bar_a = pp(300.0, 1186.0);
    let bar_b = pp(370.0, 1186.0);
    let bar = Mask::from_path(&Path::rrect(bar_a.0 - 2.0, bar_a.1.min(bar_b.1) - 2.0 * k, 5.0 * k + 1.0, (bar_b.1 - bar_a.1).abs() + 4.0 * k, 1.0).offset(0.0), sc);
    layer.drop_shadow(&bar, 0.5, 1.0, 1.2, 0.4);
    metal_with(layer, &bar, Metal::Nickel, 1.4, 1.0, 0.6);
    for i in 0..4 {
        let t = (i as f32 + 0.5) / 4.0;
        let c = (bar_a.0 + 0.5, bar_a.1 + (bar_b.1 - bar_a.1) * t);
        screw_head(layer, c, 1.5, Metal::Steel, false, 20.0 + 37.0 * i as f32);
    }
    // the tailpiece's top edge rests on a saddle: a pale strip along the first 20 mm
    let strip_a = pp(300.0, 1140.0);
    let strip_b = pp(372.0, 1140.0);
    layer.line((strip_a.0 + 0.8, strip_a.1), (strip_b.0 + 0.8, strip_b.1), 1.1, Rgba::alpha(255, 245, 220, 70));

    // ---- the endpin: a collar on the foot, an ebony rod, a steel spike ----
    let foot = at(endpin_u, 0.0);
    let rod_end = (foot.0 + 85.0 * k, foot.1);
    let rod = Mask::from_path(&Path::rrect(foot.0 - 3.0, foot.1 - 2.4 * k - 0.6, rod_end.0 - foot.0 + 3.0, 4.8 * k + 1.2, 0.8), sc);
    layer.drop_shadow(&rod, 0.8, 1.4, 1.8, 0.5);
    plastic(layer, &rod, 0x111010, 1.2, Gloss { spec: 0.7, shin: 50.0, env: 0.3, ..Gloss::SATIN });
    let spike = Mask::from_path(&Path::stick((rod_end.0, rod_end.1), (rod_end.0 + 14.0 * k + 2.0, rod_end.1), 1.8 * k + 0.4, 0.4), sc);
    metal_with(layer, &spike, Metal::Steel, 1.2, 1.2, 0.7);
    let collar = Mask::from_path(&Path::rrect(foot.0 - 2.5, foot.1 - 3.6 * k - 0.6, 5.0 * k + 1.5, 7.2 * k + 1.2, 1.0), sc);
    layer.drop_shadow(&collar, 0.6, 1.0, 1.4, 0.45);
    metal_with(layer, &collar, Metal::Nickel, 1.4, 1.1, 0.5);
    // a bit of the ebony button on the foot's end
    let button = Mask::from_path(&Path::ellipse(foot.0 - 4.0 * k - 1.2, foot.1, 3.2 * k + 0.8, 8.0 * k), sc);
    plastic(layer, &button, 0x16110f, 1.0, Gloss { spec: 0.6, shin: 50.0, env: 0.25, ..Gloss::SATIN });

    // ---- the bridge: a maple wing across the strings, with its feet, ears and two cut-outs ----
    let bu = (1003.0 - 40.0) * 1.35;
    let bridge_outline = Path::spline_corners(
        &[
            (at(bu - 6.0, -62.0).0, at(bu - 6.0, -62.0).1, true),
            (at(bu - 6.0, 62.0).0, at(bu - 6.0, 62.0).1, true),
            (at(bu - 4.0, 66.0).0, at(bu - 4.0, 66.0).1, true),
            (at(bu + 5.0, 64.0).0, at(bu + 5.0, 64.0).1, false),
            (at(bu + 6.0, 48.0).0, at(bu + 6.0, 48.0).1, false),
            (at(bu + 6.0, -48.0).0, at(bu + 6.0, -48.0).1, false),
            (at(bu + 5.0, -64.0).0, at(bu + 5.0, -64.0).1, false),
            (at(bu - 4.0, -66.0).0, at(bu - 4.0, -66.0).1, true),
        ],
        true,
    );
    let bridge = Mask::from_path(&bridge_outline, sc);
    layer.drop_shadow(&bridge, 1.6, 2.8, 3.4, 0.6);
    paint_wood(layer, &bridge, Wood::new(Species::Maple).seed(30).angle(90.0).dyed(0xd9b56a, 0.2), Gloss { spec: 0.3, shin: 24.0, env: 0.08, ..Gloss::SATIN }, 1.4);
    // the feet's adjusters: two wheels' ends on the bass and treble sides
    for s in [-1.0f32, 1.0] {
        let c = at(bu, s * 58.0);
        let w = Mask::from_path(&Path::rrect(c.0 - 1.8 * k - 0.4, c.1 - 3.0 * k, 3.6 * k + 0.8, 6.0 * k, 0.6), sc);
        metal_with(layer, &w, Metal::Steel, 1.0, 1.1, 0.5);
    }
    // a dark line under the feet where the bridge stands on the top
    layer.line(at(bu - 6.2, -60.0), at(bu - 6.2, 60.0), 0.8, Rgba::alpha(24, 10, 4, 140));
    // a lighter edge on the grain's top (kept soft)
    layer.line(at(bu + 5.8, -44.0), at(bu + 5.8, 44.0), 0.5, Rgba::alpha(255, 238, 190, 90));
    let _ = vnoise(0.0, 0.0, 1);

    // ---- the four strings: E A D G, the E at the top, over the nut, the bridge and on to the tailpiece ----
    let gauges = [3.4f32, 2.7, 2.1, 1.7];
    let nut_y = |s: usize| (-14.25 + 9.5 * s as f32) as f32;
    let bridge_y = |s: usize| (-27.0 + 18.0 * s as f32) as f32;
    let tail_u = (1148.0 - 40.0) * 1.35;
    let tail_y = |s: usize| (-12.0 + 8.0 * s as f32) as f32;
    let _ = tail_y;
    for s in 0..4 {
        let g = (gauges[s] * k).max(0.9);
        // from the post in the pegbox to the nut
        let post_u = mu_of([138.0, 150.0, 186.0, 198.0][s]);
        let post = at(post_u, [-12.0, 12.0, -12.0, 12.0][s]);
        let nut_pt = at(nut_u, nut_y(s));
        string(layer, post, nut_pt, g * 0.8, StringKind::Roundwound(Metal::Steel), false);
        // nut to bridge
        let bridge_pt = at(bu, bridge_y(s));
        string(layer, nut_pt, bridge_pt, g, StringKind::Roundwound(Metal::Steel), true);
        // bridge to the tailpiece
        let tail_pt = at(tail_u, bridge_y(s) * 0.52);
        string(layer, bridge_pt, tail_pt, g, StringKind::Roundwound(Metal::Steel), true);
    }
}

fn mu_of(py: f32) -> f32 {
    (py - 40.0) * 1.35
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the neck and the scroll are painted and the corner stays empty
    #[test]
    fn the_double_bass_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(780.0, 180.0), "the body");
        assert!(painted(300.0, 180.0), "the neck");
        assert!(painted(30.0, 180.0), "the scroll");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
