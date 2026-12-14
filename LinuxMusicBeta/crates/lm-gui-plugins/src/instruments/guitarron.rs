//! A Mexican guitarrón (the mariachi's six-string bass), drawn with the instruments' kit ([`crate::rackkit_instruments`]).
//!
//! The choices: a big, deep, guitar-shaped body with a honey-varnished cedar top that darkens to an amber rim, a black and
//! white rope purfling round the edge and a round soundhole close to the neck in a mosaic rosette; a short, wide fretless
//! neck of mahogany with a dark board; a long slab headstock with three open-gear machines to a side; a long, wide bridge
//! bar glued low on the top with the strings tied through it; six strings, bronze-wound for the low ones, nylon for the
//! two highs. The ribs are a deep mahogany red, shown as a band under the lower edge to hint at the body's depth and its
//! V-shaped back (a front view cannot show the V itself).
//!
//! Drawn lying horizontally like the electric basses, the headstock to the left, the lowest string at the top. The geometry
//! is in millimetres from the nut (1 unit is 1 mm, the nut at x = 0): a 760 mm string length, the headstock 190 mm long, the
//! neck joining the body 320 mm from the nut, the body 580 mm long and 505 mm across the lower bout.
//!
//! Traced from the photographs listed in `refs/images/guitarron/SOURCE.txt` (Wikimedia Commons, CC BY / CC BY-SA).

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    Coat, Gloss, Layer, Mask, Metal, P, Path, Species, StringKind, Surface, TunerKind, Wood, fbm, metal_with,
    paint_surface, paint_wood, plastic, screw_head, strap_button, string, tuner,
};

/// The drawing's size in logical px (the instrument card's: the body is deep, so the card is taller than the electrics')
pub const SIZE: (f32, f32) = (1000.0, 460.0);

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.88 px per mm: the 1090 mm from headstock tip to tail fills the card with a margin each side
    draw(&mut layer, (20.0 + 190.0 * 0.88, SIZE.1 / 2.0 - 4.0), 0.88);
    layer
}

/// The top half of the body's outline: (mm from the neck's join along the body, half width), from the neck to the tail;
/// the lower half mirrors it
const BODY: [(f32, f32); 17] = [
    (0.0, 38.0),
    (20.0, 78.0),
    (52.0, 134.0),
    (95.0, 172.0),
    (140.0, 189.0),
    (185.0, 184.0),
    (225.0, 166.0),
    (255.0, 156.0),
    (290.0, 166.0),
    (335.0, 200.0),
    (385.0, 233.0),
    (440.0, 250.0),
    (495.0, 248.0),
    (540.0, 224.0),
    (568.0, 170.0),
    (580.0, 90.0),
    (582.0, 0.0),
];

fn body_path(at: &dyn Fn(f32, f32) -> P, join: f32) -> Path {
    let mut pts: Vec<(f32, f32, bool)> = Vec::new();
    for (i, &(u, hw)) in BODY.iter().enumerate() {
        let p = at(join + u, -hw);
        pts.push((p.0, p.1, i == 0));
    }
    // the tail's centre point (the last above) is shared with the lower half
    for (i, &(u, hw)) in BODY.iter().enumerate().rev().skip(1) {
        let p = at(join + u, hw);
        pts.push((p.0, p.1, i == 0));
    }
    Path::spline_corners(&pts, true)
}

/// Rope purfling along `path` (a closed outline): dashes of two inks laid end to end, the pen `width` px wide
fn rope(layer: &mut Layer, path: &Path, width: f32, dash: f32, inks: [Rgba; 2]) {
    let Some(s) = path.subpaths.first() else { return };
    let n = s.len();
    let mut acc = 0.0f32;
    let mut cur = 0usize;
    let mut prev = s[0];
    for i in 1..=n {
        let p = s[i % n];
        let seg = (p.0 - prev.0).hypot(p.1 - prev.1);
        acc += seg;
        if acc >= dash {
            // slanted ticks give the rope its twist
            let d = (p.0 - prev.0, p.1 - prev.1);
            let l = d.0.hypot(d.1).max(1e-6);
            let nrm = (-d.1 / l, d.0 / l);
            let a = (p.0 - nrm.0 * width * 0.5 - d.0 / l * width * 0.25, p.1 - nrm.1 * width * 0.5 - d.1 / l * width * 0.25);
            let b = (p.0 + nrm.0 * width * 0.5 + d.0 / l * width * 0.25, p.1 + nrm.1 * width * 0.5 + d.1 / l * width * 0.25);
            layer.line(a, b, dash * 0.62, inks[cur % 2]);
            cur += 1;
            acc = 0.0;
        }
        prev = p;
    }
}

/// A mosaic ring (the rosette) of `r0`..`r1` px round `c`: small squares in black, ivory and amber
fn rosette(layer: &mut Layer, c: P, r0: f32, r1: f32) {
    let ring = Mask::from_path(&Path::circle(c.0, c.1, r1), layer.scale).minus(&Mask::from_path(&Path::circle(c.0, c.1, r0), layer.scale));
    layer.fill_color(&ring, Rgba::hex(0x2a1608));
    let mid = (r0 + r1) / 2.0;
    let n = ((std::f32::consts::TAU * mid) / ((r1 - r0) * 0.62)).round().max(8.0) as usize;
    let inks = [Rgba::hex(0xf1e6c8), Rgba::hex(0x1a0f08), Rgba::hex(0xc8873a), Rgba::hex(0x1a0f08)];
    for i in 0..n {
        let a = std::f32::consts::TAU * (i as f32 + 0.5) / n as f32;
        let p = (c.0 + a.cos() * mid, c.1 + a.sin() * mid);
        let tang = (-a.sin(), a.cos());
        let half = (std::f32::consts::TAU * mid / n as f32) * 0.46;
        let q0 = (p.0 - tang.0 * half, p.1 - tang.1 * half);
        let q1 = (p.0 + tang.0 * half, p.1 + tang.1 * half);
        layer.line(q0, q1, (r1 - r0) * 0.56, inks[i % 4]);
    }
    layer.outline(&Path::circle(c.0, c.1, r1), 0.9, Rgba::alpha(20, 10, 4, 220));
    layer.outline(&Path::circle(c.0, c.1, r0), 0.9, Rgba::alpha(20, 10, 4, 220));
}

/// The whole instrument, drawn into `layer`: the nut's centre at `origin`, `k` px per mm
pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let at = |u: f32, v: f32| (origin.0 + u * k, origin.1 + v * k);
    let sc = layer.scale;
    let join = 320.0f32;
    let bridge_u = join + 440.0;
    let hole_u = join + 168.0;

    // ---- the body ----
    let outline = body_path(&at, join);
    let top = Mask::from_path(&outline, sc);
    layer.drop_shadow(&top, 3.0, 8.0, 10.0, 0.5);
    // the ribs: the deep body's side, a mahogany band that shows below the top's lower edge (and a hair above it)
    let ribs = Mask::from_path(&outline, sc).translated(2.5, 9.0 * k + 3.0).union(&Mask::from_path(&outline.offset(2.4), sc));
    paint_surface(
        layer,
        &ribs,
        &Surface::new(Wood::new(Species::Mahogany).seed(6).angle(90.0), Coat::Translucent { tint: 0x7a160c, amount: 0.7 })
            .gloss(Gloss { spec: 0.5, shin: 50.0, env: 0.3, sheen: 0.16, curve: 0.6, ..Gloss::GLOSS })
            .relief(2.0, 12.0),
    );
    // the top: cedar, honey-varnished, darker toward the rim
    paint_surface(
        layer,
        &top,
        &Surface::new(
            Wood::new(Species::Spruce).seed(7).scale(1.2),
            Coat::Sunburst { inner: Some(0xe9ba48), mid: 0xc9822a, outer: 0x8e4a12, width: 46.0 * k + 10.0 },
        )
        .gloss(Gloss { spec: 0.5, shin: 55.0, env: 0.28, sheen: 0.2, curve: 0.5, ..Gloss::GLOSS })
        .relief(2.4, 18.0)
        .worn(0.06),
    );
    // a warm glaze with a cloud in it, as old nitro has
    layer.fill(&top, &|x, y| {
        let c = fbm(x * 0.017, y * 0.017, 41, 3);
        Rgba { r: 0.62, g: 0.30, b: 0.05, a: 0.10 + 0.16 * c }
    });
    // the purfling: the rope of black and ivory, between two black lines, round the edge
    let rope_path = outline.offset(-10.5 * k - 1.0);
    layer.outline(&outline.offset(-4.6 * k), 1.0, Rgba::alpha(26, 14, 6, 235));
    layer.outline(&outline.offset(-16.0 * k), 1.0, Rgba::alpha(26, 14, 6, 235));
    rope(layer, &rope_path, 9.0 * k, 3.2, [Rgba::hex(0xf2e8cf), Rgba::hex(0x1a1008)]);

    // ---- the neck and the headstock ----
    let hs_pts: [(f32, f32, bool); 12] = [
        (0.0, -42.0, true),
        (-40.0, -44.0, false),
        (-110.0, -47.0, false),
        (-160.0, -51.0, false),
        (-184.0, -42.0, false),
        (-192.0, -20.0, false),
        (-192.0, 20.0, false),
        (-184.0, 42.0, false),
        (-160.0, 51.0, false),
        (-110.0, 47.0, false),
        (-40.0, 44.0, false),
        (0.0, 42.0, true),
    ];
    let head = Mask::from_path(
        &Path::spline_corners(&hs_pts.iter().map(|&(u, v, c)| { let p = at(u, v); (p.0, p.1, c) }).collect::<Vec<_>>(), true),
        sc,
    );
    // the neck: mahogany, 76 mm wide at the nut and 100 at the join, the heel blending into the body
    let neck_poly = Path::polygon(&[at(0.0, -42.0), at(join + 6.0, -60.0), at(join + 6.0, 60.0), at(0.0, 42.0)]);
    let neck_m = Mask::from_path(&neck_poly, sc);
    layer.drop_shadow(&neck_m.union(&head), 1.2, 2.6, 3.4, 0.5);
    paint_wood(layer, &neck_m, Wood::new(Species::Mahogany).seed(12).dyed(0xb4561a, 0.2), Gloss { spec: 0.5, shin: 45.0, env: 0.2, ..Gloss::GLOSS }, 1.8);
    paint_surface(
        layer,
        &head,
        &Surface::new(Wood::new(Species::Mahogany).seed(13).dyed(0xb4561a, 0.25), Coat::Translucent { tint: 0xa8450f, amount: 0.3 })
            .gloss(Gloss { spec: 0.55, shin: 55.0, env: 0.28, ..Gloss::GLOSS })
            .relief(2.0, 4.0),
    );
    // the headstock's inlaid edge line and a pearl-and-ebony diamond below the nut
    layer.outline(&Path::spline_corners(&hs_pts.iter().map(|&(u, v, c)| { let p = at(u * 0.94 - 1.0, v * 0.88); (p.0, p.1, c) }).collect::<Vec<_>>(), true), 0.9, Rgba::alpha(24, 12, 6, 170));
    let dc = at(-95.0, 0.0);
    let diamond = Mask::from_path(&Path::polygon(&[(dc.0 - 24.0 * k, dc.1), (dc.0, dc.1 - 12.0 * k), (dc.0 + 24.0 * k, dc.1), (dc.0, dc.1 + 12.0 * k)]), sc);
    plastic(layer, &diamond, 0xe9e1cc, 1.4, Gloss::SATIN);
    layer.outline(&Path::polygon(&[(dc.0 - 24.0 * k, dc.1), (dc.0, dc.1 - 12.0 * k), (dc.0 + 24.0 * k, dc.1), (dc.0, dc.1 + 12.0 * k)]), 1.0, Rgba::alpha(24, 12, 6, 230));

    // the fretless board: rosewood, wide, its end rounded at the soundhole; a pale nut
    let board_end = join + 80.0;
    let board = Path::spline_corners(
        &[
            { let p = at(0.0, -36.0); (p.0, p.1, true) },
            { let p = at(board_end - 14.0, -54.0); (p.0, p.1, true) },
            { let p = at(board_end, -36.0); (p.0, p.1, false) },
            { let p = at(board_end + 6.0, 0.0); (p.0, p.1, false) },
            { let p = at(board_end, 36.0); (p.0, p.1, false) },
            { let p = at(board_end - 14.0, 54.0); (p.0, p.1, true) },
            { let p = at(0.0, 36.0); (p.0, p.1, true) },
        ],
        true,
    );
    let board_m = Mask::from_path(&board, sc);
    layer.drop_shadow(&board_m, 1.0, 2.2, 2.8, 0.55);
    paint_wood(layer, &board_m, Wood::new(Species::Rosewood).seed(15), Gloss { spec: 0.55, shin: 50.0, env: 0.26, sheen: 0.1, curve: 0.8, ..Gloss::GLOSS }, 2.0);
    let nut = Mask::from_path(&Path::rrect(at(-4.0, -38.0).0, at(-4.0, -38.0).1, 5.0 * k + 0.5, 76.0 * k, 0.6), sc);
    plastic(layer, &nut, 0xeee6d0, 1.0, Gloss::SATIN);

    // ---- the soundhole with its rosette ----
    let hc = at(hole_u, 0.0);
    let hole_r = 56.0 * k;
    let hole = Mask::from_path(&Path::circle(hc.0, hc.1, hole_r), sc);
    layer.fill_color(&hole.blurred(1.5), Rgba::alpha(30, 14, 4, 70));
    layer.fill(&hole, &|x, y| {
        // the inside of the body: dark, a little light on the far lower rim
        let t = ((y - hc.1) / hole_r).clamp(-1.0, 1.0) * 0.5 + 0.5;
        let d = ((x - hc.0).hypot(y - hc.1) / hole_r).clamp(0.0, 1.0);
        let l = 0.05 + 0.10 * t * d * d;
        Rgba { r: 0.30 * l + 0.03, g: 0.12 * l + 0.02, b: 0.04 * l + 0.01, a: 1.0 }
    });
    rosette(layer, hc, hole_r + 0.6, hole_r + 18.0 * k);
    layer.outline(&Path::circle(hc.0, hc.1, hole_r + 21.0 * k), 0.8, Rgba::alpha(24, 12, 6, 200));

    // ---- the bridge: a long bar glued to the top, the strings tied through it ----
    let bridge_hw = 98.0f32;
    let br_outline = Path::spline_corners(
        &[
            { let p = at(bridge_u - 14.0, -bridge_hw + 6.0); (p.0, p.1, false) },
            { let p = at(bridge_u - 10.0, -bridge_hw - 4.0); (p.0, p.1, false) },
            { let p = at(bridge_u + 14.0, -bridge_hw - 2.0); (p.0, p.1, false) },
            { let p = at(bridge_u + 16.0, -bridge_hw + 10.0); (p.0, p.1, false) },
            { let p = at(bridge_u + 14.0, bridge_hw - 10.0); (p.0, p.1, false) },
            { let p = at(bridge_u + 14.0, bridge_hw + 2.0); (p.0, p.1, false) },
            { let p = at(bridge_u - 10.0, bridge_hw + 4.0); (p.0, p.1, false) },
            { let p = at(bridge_u - 14.0, bridge_hw - 6.0); (p.0, p.1, false) },
        ],
        true,
    );
    let bridge = Mask::from_path(&br_outline, sc);
    layer.drop_shadow(&bridge, 1.6, 3.0, 3.6, 0.6);
    paint_wood(layer, &bridge, Wood::new(Species::Rosewood).seed(22).angle(90.0).dyed(0xa05a2a, 0.15), Gloss { spec: 0.4, shin: 36.0, env: 0.12, ..Gloss::SATIN }, 1.8);
    // the bone saddle on its front edge
    let sa = at(bridge_u - 6.0, -bridge_hw + 6.0);
    let sb = at(bridge_u - 6.0, bridge_hw - 6.0);
    layer.line(sa, sb, 2.6 * k + 0.5, Rgba::alpha(0, 0, 0, 80));
    layer.line((sa.0 - 0.3, sa.1), (sb.0 - 0.3, sb.1), 2.1 * k + 0.4, Rgba::hex(0xf0e8d4));
    // the strings' holes behind the saddle, each with its knot tail
    let bridge_y = |s: usize| -75.0 + 30.0 * s as f32;
    for s in 0..6 {
        let c = at(bridge_u + 7.0, bridge_y(s));
        let h = Mask::from_path(&Path::circle(c.0, c.1, 2.0 * k + 0.5), sc);
        layer.fill_color(&h, Rgba::hex(0x100905));
    }

    // ---- the machines: three to a side, open gear, chrome with black buttons' look ----
    let post_u = [-52.0f32, -100.0, -148.0];
    for (i, &u) in post_u.iter().enumerate() {
        for side in [-1.0f32, 1.0] {
            let post = at(u - side * 0.0 + 8.0 * (i as f32 - 1.0) * 0.0, side * 36.0);
            tuner(layer, TunerKind::Vintage, post, side, Metal::Chrome);
        }
    }

    // ---- the strings: the three low ones bronze-wound, the three high nylon; each from its post, over the nut, to the bridge ----
    let gauges = [3.4f32, 2.8, 2.3, 1.8, 1.4, 1.1];
    let kinds = [StringKind::Bronze, StringKind::Bronze, StringKind::Bronze, StringKind::Bronze, StringKind::Nylon, StringKind::Nylon];
    let nut_y = |s: usize| -27.5 + 11.0 * s as f32;
    // the machines: strings 0, 2, 4 to the top posts, 1, 3, 5 to the bottom ones, from the nut outward (the pairs in order)
    let post_of = |s: usize| {
        let (side, idx) = if s < 3 { (-1.0f32, s) } else { (1.0f32, s - 3) };
        at(post_u[idx], side * 36.0)
    };
    for s in 0..6 {
        let g = (gauges[s] * k).max(0.9);
        let nut_pt = at(0.0, nut_y(s));
        string(layer, post_of(s), nut_pt, g * 0.8, kinds[s], false);
        string(layer, nut_pt, at(bridge_u - 6.0, bridge_y(s)), g, kinds[s], true);
        // the tied end behind the saddle
        let knot = at(bridge_u + 9.0, bridge_y(s));
        layer.line(at(bridge_u - 6.0, bridge_y(s)), knot, g * 0.8, Rgba::alpha(200, 160, 100, 220));
    }
    // a strap button on the tail and one on the heel
    strap_button(layer, at(join + 570.0, 0.0));
    screw_head(layer, at(join + 6.0, 0.0), 1.4, Metal::Chrome, true, 30.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the neck and the headstock are painted and the corner stays empty
    #[test]
    fn the_guitarron_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(750.0, 226.0), "the body");
        assert!(painted(300.0, 226.0), "the neck");
        assert!(painted(80.0, 226.0), "the headstock");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
