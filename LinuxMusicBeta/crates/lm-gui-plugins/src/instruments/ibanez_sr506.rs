//! An Ibanez SR506 (six strings, 34-inch scale), drawn with the instruments' kit ([`crate::rackkit_instruments`]).
//!
//! Traced from a freely licensed photograph (Wikimedia Commons, `refs/images/ibanez-sr506/sr5_pair.jpg`, Skimel, CC BY-SA
//! 4.0): a five-string Ibanez SR hanging on a wall, whose silhouette (the SR's slim contoured body with the long
//! bass horn and the swept treble horn, the head) is traced here. There is no free photograph of the SR506 itself; its
//! sixth string, wider neck, six tuners, pickups and knobs come from the model's specification. The photo's pixels are
//! mapped to millimetres on the 34-inch scale (nut to saddles 864 mm), so every outline below is a list of photo points
//! that [`Photo::mm`] turns into the neck's frame (x along the strings from the nut, y across them, the bass side
//! negative).
//!
//! The choices: a brown mahogany body in a satin oil finish, the SR's rolled edges; a dark rosewood board on a
//! five-piece neck, 24 frets, white dots; two black humbuckers; five knobs (volume, balance, treble, middle, bass) of the
//! active preamp; the black six-saddle bridge; six black tuners three a side on the slim head with the "Ibanez" and "SR"
//! marks.
//!
//! Drawn horizontally, headstock to the left and the body to the right, the low B string at the top (the kit's bass side).

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    Coat, Gloss, InlayKind, KnobTop, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path, Species, StringKind, Surface, Wood,
    knob_top, neck, paint_surface, metal_with, plastic, screw_head, strap_button, string,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The reference photo's frame: its nut centre and its saddle-line centre (px), 864 mm apart
struct Photo {
    nut: (f32, f32),
    u: (f32, f32),
    px_per_mm: f32,
}

impl Photo {
    fn new() -> Photo {
        let (nut, sad) = ((1146.0f32, 482.0f32), (1150.0f32, 1872.0f32));
        let (dx, dy) = (sad.0 - nut.0, sad.1 - nut.1);
        let l = dx.hypot(dy);
        Photo { nut, u: (dx / l, dy / l), px_per_mm: l / 864.0 }
    }

    /// A photo point (px) in millimetres: x along the strings from the nut, y across (the photo's left, the bass side, negative)
    fn mm(&self, px: f32, py: f32) -> P {
        let (dx, dy) = (px - self.nut.0, py - self.nut.1);
        ((dx * self.u.0 + dy * self.u.1) / self.px_per_mm, (dx * self.u.1 - dy * self.u.0) / self.px_per_mm)
    }
}

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.80 px per mm: from the headstock's tip to the tail fills the card with a margin each side
    let k = 0.80;
    let span = 1150.0;
    draw(&mut layer, ((SIZE.0 - span * k) / 2.0, SIZE.1 / 2.0), k);
    layer
}

/// The "Ibanez" wordmark as pen strokes in a box one unit high (y down; the capital I and the b's stem from 0, the
/// x-height from 0.3, the baseline at 0.72), the whole word 2.2 wide, in the logo's heavy forward slant
fn ibanez_mark() -> Logo {
    let s: &[&[P]] = &[
        &[(0.08, 0.0), (0.08, 0.72)],
        &[(0.3, 0.0), (0.3, 0.72)],
        &[(0.3, 0.46), (0.4, 0.32), (0.54, 0.32), (0.62, 0.5), (0.54, 0.69), (0.4, 0.72), (0.3, 0.6)],
        &[(0.92, 0.32), (0.8, 0.31), (0.72, 0.5), (0.8, 0.69), (0.92, 0.66)],
        &[(0.92, 0.3), (0.92, 0.72)],
        &[(1.1, 0.3), (1.1, 0.72)],
        &[(1.1, 0.46), (1.2, 0.32), (1.32, 0.32), (1.38, 0.46), (1.38, 0.72)],
        &[(1.5, 0.52), (1.74, 0.52), (1.72, 0.4), (1.62, 0.31), (1.52, 0.36), (1.47, 0.52), (1.52, 0.68), (1.64, 0.72), (1.74, 0.66)],
        &[(1.84, 0.31), (2.08, 0.31), (1.84, 0.72), (2.1, 0.72)],
    ];
    // the forward slant: the top leans right
    let slanted: Vec<Vec<P>> = s.iter().map(|st| st.iter().map(|&(x, y)| (x + (0.72 - y) * 0.2, y)).collect()).collect();
    let refs: Vec<&[P]> = slanted.iter().map(|v| v.as_slice()).collect();
    Logo::from_strokes(&refs, 2.35, 0.12, None)
}

/// The "SR" mark: two heavy letters in a box one unit high, 1.45 wide
fn sr_mark() -> Logo {
    let s: &[&[P]] = &[
        &[(0.62, 0.14), (0.46, 0.02), (0.22, 0.04), (0.08, 0.22), (0.2, 0.42), (0.46, 0.54), (0.6, 0.74), (0.48, 0.95), (0.22, 0.98), (0.04, 0.84)],
        &[(0.82, 1.0), (0.82, 0.02)],
        &[(0.82, 0.02), (1.1, 0.03), (1.24, 0.2), (1.12, 0.46), (0.82, 0.5)],
        &[(1.0, 0.5), (1.28, 1.0)],
    ];
    Logo::from_strokes(s, 1.4, 0.14, None)
}

/// The body (photo points) from the treble side of the neck pocket round the tail to the bass side, up the long bass horn
fn body_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (1210.0, 1495.0, true),
        (1250.0, 1482.0, false),
        (1290.0, 1452.0, false),
        (1325.0, 1418.0, false),
        (1350.0, 1396.0, false),
        (1368.0, 1405.0, false),
        (1372.0, 1428.0, false),
        (1362.0, 1470.0, false),
        (1345.0, 1520.0, false),
        (1325.0, 1565.0, false),
        (1318.0, 1600.0, false),
        (1330.0, 1650.0, false),
        (1352.0, 1700.0, false),
        (1375.0, 1755.0, false),
        (1390.0, 1810.0, false),
        (1385.0, 1865.0, false),
        (1365.0, 1910.0, false),
        (1330.0, 1950.0, false),
        (1280.0, 1975.0, false),
        (1210.0, 1995.0, false),
        (1110.0, 1998.0, false),
        (1000.0, 1982.0, false),
        (930.0, 1952.0, false),
        (885.0, 1912.0, false),
        (868.0, 1860.0, false),
        (872.0, 1800.0, false),
        (895.0, 1730.0, false),
        (930.0, 1660.0, false),
        (955.0, 1590.0, false),
        (962.0, 1520.0, false),
        (950.0, 1450.0, false),
        (928.0, 1370.0, false),
        (912.0, 1280.0, false),
        (910.0, 1200.0, false),
        (922.0, 1160.0, false),
        (945.0, 1146.0, false),
        (965.0, 1160.0, false),
        (985.0, 1210.0, false),
        (1010.0, 1270.0, false),
        (1040.0, 1330.0, false),
        (1075.0, 1370.0, false),
        (1095.0, 1385.0, true),
    ];
    pts.to_vec()
}

/// The headstock (photo points): narrow at the tip, swelling toward the treble side before the nut
fn head_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (1110.0, 482.0, true),
        (1104.0, 430.0, false),
        (1100.0, 380.0, false),
        (1102.0, 320.0, false),
        (1106.0, 260.0, false),
        (1108.0, 200.0, false),
        (1106.0, 130.0, false),
        (1106.0, 75.0, false),
        (1110.0, 42.0, true),
        (1192.0, 56.0, true),
        (1196.0, 120.0, false),
        (1218.0, 200.0, false),
        (1240.0, 258.0, false),
        (1253.0, 302.0, false),
        (1252.0, 345.0, false),
        (1228.0, 388.0, false),
        (1198.0, 428.0, false),
        (1186.0, 482.0, true),
    ];
    pts.to_vec()
}

/// The whole instrument, drawn into `layer`: the instrument's centre line at `origin.1`, its headstock's tip at
/// `origin.0`, `k` px per mm
/// Where the drawing's strings and knobs are, at the `render` origin and scale (the same transforms as [`draw`])
pub fn board() -> super::Board {
    let k = 0.80;
    let ph = Photo::new();
    let origin = ((SIZE.0 - 1150.0 * k) / 2.0, SIZE.1 / 2.0);
    let nut = (origin.0 - 0.88 * ph.mm(1150.0, 42.0).0 * k, origin.1);
    let pp = |px: f32, py: f32| {
        let m = ph.mm(px, py);
        (nut.0 + m.0 * k, nut.1 + m.1 * k)
    };
    let barrel = super::KnobLook::Top(KnobTop::Barrel(0x141416));
    super::Board {
        nut,
        k,
        scale_mm: 864.0,
        // the six from the low B at the top: B E A D G C
        strings: vec![(-21.0, -42.5), (-12.6, -25.5), (-4.2, -8.5), (4.2, 8.5), (12.6, 25.5), (21.0, 42.5)],
        // the five knobs in the drawing's order: volume, balance, treble, middle, bass
        knobs: vec![
            super::BoardKnob { param: "volume", c: pp(1290.0, 1722.0), r: 9.5 * k, look: barrel },
            super::BoardKnob { param: "balance", c: pp(1358.0, 1748.0), r: 9.5 * k, look: barrel },
            super::BoardKnob { param: "treble", c: pp(1278.0, 1805.0), r: 9.0 * k, look: barrel },
            super::BoardKnob { param: "mid", c: pp(1368.0, 1818.0), r: 9.0 * k, look: barrel },
            super::BoardKnob { param: "bass", c: pp(1346.0, 1880.0), r: 9.0 * k, look: barrel },
        ],
        switches: Vec::new(),
    }
}

pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let ph = Photo::new();
    // the head is compressed to the model's length, and widened to the six strings' nut
    let hmm = |px: f32, py: f32| {
        let m = ph.mm(px, py);
        (m.0 * 0.88, m.1 * 1.02)
    };
    let head_len = -hmm(1150.0, 42.0).0;
    let nut = (origin.0 + head_len * k, origin.1);
    let at = |x: f32, y: f32| (nut.0 + x * k, nut.1 + y * k);
    let pp = |px: f32, py: f32| {
        let m = ph.mm(px, py);
        at(m.0, m.1)
    };
    let scale_len = 864.0f32;
    // a string's y (mm) at `x` mm from the nut: 8.4 mm apart at the nut, 17 at the saddles
    let string_y = |s: usize, x: f32| {
        let f = x / scale_len;
        let (n, b) = (-21.0 + 8.4 * s as f32, -42.5 + 17.0 * s as f32);
        n * (1.0 - f) + b * f
    };

    // the tuners: three a side, in two rows down the head; the outermost string comes from the post nearest the nut
    let post_px: [(f32, f32); 6] = [(1130.0, 268.0), (1145.0, 183.0), (1145.0, 100.0), (1180.0, 125.0), (1192.0, 212.0), (1205.0, 285.0)];
    let posts: Vec<P> = post_px.iter().map(|&(x, y)| { let m = hmm(x, y); at(m.0, m.1) }).collect();
    for (i, &post) in posts.iter().enumerate() {
        let dir = if i < 3 { -1.0f32 } else { 1.0 };
        let c = (post.0, post.1 + dir * 29.0 * k);
        layer.line(post, c, 2.6 * k.max(0.7), Rgba::alpha(0, 0, 0, 90));
        layer.line(post, c, 1.8 * k.max(0.7), Rgba::hex(0x4a4c50));
        let key = Mask::from_path(&Path::ellipse(c.0, c.1 + dir * 3.0 * k, 11.0 * k, 6.5 * k), layer.scale);
        layer.drop_shadow(&key, 0.6, 1.2, 1.6, 0.45);
        metal_with(layer, &key, Metal::BlackChrome, 2.6, 1.2, 0.5);
    }

    // the body: brown mahogany in satin oil
    let body_pts: Vec<(f32, f32, bool)> = body_pts().iter().map(|&(x, y, c)| { let p = pp(x, y); (p.0, p.1, c) }).collect();
    let body_path = Path::spline_corners(&body_pts, true);
    let body = Mask::from_path(&body_path, layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    let body_surface = Surface::new(Wood::new(Species::Mahogany).seed(21), Coat::Translucent { tint: 0x5b3418, amount: 0.78 })
        .gloss(Gloss { spec: 0.22, shin: 24.0, env: 0.1, sheen: 0.1, ..Gloss::SATIN })
        .worn(0.05)
        .relief(7.0 * k.max(0.8), 30.0);
    paint_surface(layer, &body, &body_surface);
    layer.outline(&body_path, 1.6, Rgba::alpha(20, 10, 6, 150));

    // the two humbuckers: black covers, set across the six strings
    for (py, w, h) in [(1630.0f32, 36.0f32, 104.0f32), (1768.0, 36.0, 104.0)] {
        let c0 = ph.mm(1150.0, py);
        let c = at(c0.0, c0.1);
        let tl = (c.0 - w * k / 2.0, c.1 - h * k / 2.0);
        let cav = Mask::from_path(&Path::rrect(tl.0 - 1.6, tl.1 - 1.6, w * k + 3.2, h * k + 3.2, 3.0), layer.scale);
        layer.fill_color(&cav, Rgba::alpha(8, 6, 5, 235));
        let m = Mask::from_path(&Path::rrect(tl.0, tl.1, w * k, h * k, 3.0), layer.scale);
        layer.drop_shadow(&m, 0.8, 1.4, 1.8, 0.55);
        plastic(layer, &m, 0x131212, 2.4, Gloss { env: 0.14, spec: 0.4, shin: 44.0, ..Gloss::SATIN });
        for sy in [-1.0f32, 1.0] {
            screw_head(layer, (c.0, c.1 + sy * (h * k / 2.0 - 4.0)), 1.5, Metal::BlackChrome, false, 40.0);
        }
    }

    // the active controls: five black knobs on the treble side of the lower bout
    let knobs: [((f32, f32), f32); 5] = [((1290.0, 1722.0), 9.5), ((1358.0, 1748.0), 9.5), ((1278.0, 1805.0), 9.0), ((1368.0, 1818.0), 9.0), ((1346.0, 1880.0), 9.0)];
    for (i, ((x, y), r)) in knobs.into_iter().enumerate() {
        let c = pp(x, y);
        let ang = [-30.0f32, 20.0, 0.0, 40.0, -10.0][i];
        knob_top(layer, KnobTop::Barrel(0x141416), c, r * k, ang);
        let a = ang.to_radians();
        layer.line((c.0 + a.sin() * r * k * 0.2, c.1 - a.cos() * r * k * 0.2), (c.0 + a.sin() * r * k * 0.8, c.1 - a.cos() * r * k * 0.8), (r * k * 0.16).max(0.7), Rgba::alpha(226, 224, 218, 235));
    }

    // the bridge: a black plate, six saddles, the intonation screws at the back
    let bx = at(866.0, 0.0).0;
    let bh = 96.0 * k;
    let bw = 50.0 * k;
    let plate = Mask::from_path(&Path::rrect(bx - bw / 2.0, nut.1 - bh / 2.0, bw, bh, 4.0), layer.scale);
    layer.drop_shadow(&plate, 1.0, 1.8, 2.6, 0.55);
    metal_with(layer, &plate, Metal::BlackChrome, 3.0, 1.0, 1.1);
    for s in 0..6 {
        let sy = nut.1 + string_y(s, scale_len) * k;
        let sw = 12.0 * k;
        let saddle = Mask::from_path(&Path::rrect(bx - 11.0 * k, sy - sw / 2.0, 17.0 * k, sw, 1.6), layer.scale);
        layer.drop_shadow(&saddle, 0.6, 1.2, 1.4, 0.5);
        metal_with(layer, &saddle, Metal::BlackChrome, 1.8, 1.2, 0.6);
        screw_head(layer, (bx + bw / 2.0 - 5.0 * k, sy), 1.3, Metal::Steel, false, 20.0 + 41.0 * s as f32);
    }
    strap_button(layer, pp(947.0, 1150.0));
    strap_button(layer, pp(1110.0, 1990.0));

    // the neck: a five-piece neck with a dark board, white dots, 24 frets
    let nk = Neck {
        nut,
        end: at(655.0, 0.0),
        width_nut: 48.0 * k,
        width_end: 70.0 * k,
        frets: 24,
        scale_length: scale_len * k,
        neck_wood: Wood::new(Species::Walnut).seed(5),
        board_wood: Wood::new(Species::Rosewood).seed(8).dyed(0x20110a, 0.35),
        inlays: InlayKind::Dots,
        inlay_color: 0xf0eee4,
        binding: None,
    };
    neck(layer, &nk);

    // the headstock: slim, in the body's colour
    let head_v: Vec<(f32, f32, bool)> = head_pts().iter().map(|&(x, y, c)| { let m = hmm(x, y); let p = at(m.0, m.1); (p.0, p.1, c) }).collect();
    let head_path = Path::spline_corners(&head_v, true);
    let head = Mask::from_path(&head_path, layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    let head_surface = Surface::new(Wood::new(Species::Mahogany).seed(22), Coat::Translucent { tint: 0x3a2010, amount: 0.9 })
        .gloss(Gloss { spec: 0.3, shin: 30.0, env: 0.12, sheen: 0.1, ..Gloss::SATIN })
        .relief(2.0, 0.0);
    paint_surface(layer, &head, &head_surface);
    layer.outline(&head_path, 1.2, Rgba::alpha(14, 8, 5, 170));
    // the bone nut's end caps
    let ends = Mask::from_path(&Path::rrect(nut.0 - 1.0 * k, nut.1 - 24.0 * k, 3.0 * k, 48.0 * k, 1.0), layer.scale);
    layer.fill_color(&ends, Rgba::alpha(20, 14, 10, 90));

    // the marks: "Ibanez" in silver near the tip, "SR" under it
    let ibanez = ibanez_mark();
    ibanez.draw(layer, at(-230.0, 8.0), 14.0 * k, 0.0, LogoInk::Paint(0xd2d4d6));
    let sr = sr_mark();
    sr.draw(layer, at(-238.0, -15.0), 19.0 * k, 0.0, LogoInk::Paint(0xcfd1d3));
    // the tuners' bushings: a black ferrule on the face and the post's hole
    for &post in &posts {
        let bush = Mask::from_path(&Path::circle(post.0, post.1, 5.0 * k.max(0.8)), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::BlackChrome, 2.8, 1.2, 0.2);
        let hole = Mask::from_path(&Path::circle(post.0, post.1, 1.6), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the six roundwound strings, the low B at the top: from each post over the nut, then to the saddle
    let gauges = [2.7f32, 2.3, 1.9, 1.5, 1.25, 1.0];
    for s in 0..6 {
        let nut_pt = at(0.0, string_y(s, 0.0));
        let saddle = (bx - 4.0 * k, nut.1 + string_y(s, scale_len) * k);
        string(layer, posts[s], nut_pt, gauges[s] * 0.8, StringKind::Roundwound(Metal::Nickel), false);
        string(layer, nut_pt, saddle, gauges[s], StringKind::Roundwound(Metal::Nickel), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the headstock and the strings are painted, and the corner stays empty
    #[test]
    fn the_sr506_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(850.0, 180.0), "the body");
        assert!(painted(500.0, 180.0), "the neck");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
