//! A Fender Jazz Bass, 1966, drawn with the instruments' kit ([`crate::rackkit_instruments`]).
//!
//! Traced from a photograph of a 1966 Jazz Bass in Olympic White (Wikimedia Commons, "Fender Jazz-Bass 1966.jpg" by
//! Th. Ott, CC BY-SA 3.0; the file is in `refs/images/jazz-bass/`). The photo's pixels are measured and mapped to
//! millimetres on the 34-inch scale (the nut to the saddles is 864 mm), so every outline below is a list of photo points
//! that [`Photo::mm`] turns into the neck's frame (x along the strings from the nut, y across them, the bass side
//! negative).
//!
//! The choices: an aged Olympic White alder body on the offset-waist contour; a red tortoiseshell pickguard; a rosewood
//! board on a maple neck, 20 frets, pearl dots; the narrow 1.5 inch nut; two Jazz single coils; a chrome control plate
//! with three black knobs and the jack; the vintage bass bridge; four open tuners on the big maple headstock with the
//! gold "Fender" script (black edge) and "JAZZ BASS".
//!
//! Drawn horizontally, headstock to the left and the body to the right, the E string at the top (the kit's bass side).

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    BridgeKind, Coat, Gloss, InlayKind, KnobTop, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path, Relief,
    Species, StringKind, Surface, Wood, bridge, fbm, jack_plate, knob_top, neck, paint_surface, metal_with,
    plastic, pole_piece, screw_head, shade_surface, strap_button, string,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The reference photo's frame: its nut centre, its saddle-line centre (px), 864 mm apart
struct Photo {
    nut: (f32, f32),
    u: (f32, f32),
    px_per_mm: f32,
}

impl Photo {
    fn new() -> Photo {
        let (nut, sad) = ((343.0f32, 401.0f32), (341.5f32, 1802.0f32));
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

/// A colour's channels mixed by `t`
fn mixc(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: 1.0 }
}

fn smoothstep(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.84 px per mm: the instrument from the headstock's tip to the tail fills the card with a margin each side
    let k = 0.84;
    let span = 1142.0;
    draw(&mut layer, ((SIZE.0 - span * k) / 2.0, SIZE.1 / 2.0), k);
    layer
}

/// The red tortoiseshell of a '60s Fender guard: a deep red, orange where the celluloid is thin, dark mottling
fn red_tortoise(layer: &mut Layer, m: &Mask, seed: u32) {
    let relief = Relief::new(m, &[(1.6, 1.0)]).with_ao(0.2);
    let gloss = Gloss { spec: 0.4, shin: 55.0, env: 0.16, ..Gloss::SATIN };
    shade_surface(layer, m, &relief, gloss, &move |x, y| {
        let a = fbm(x * 0.09, y * 0.12, seed, 3);
        let b = fbm(x * 0.16 + 7.0, y * 0.14, seed + 1, 3);
        let deep = Rgba::hex(0x560808);
        let red = Rgba::hex(0x86140c);
        let orange = Rgba::hex(0xb83a10);
        let base = mixc(mixc(deep, red, smoothstep(b, 0.3, 0.6)), orange, smoothstep(b, 0.72, 0.9) * 0.4);
        let dark = mixc(base, Rgba::hex(0x2a0707), smoothstep(a, 0.55, 0.68) * 0.55);
        let fleck = smoothstep(fbm(x * 0.2 + 3.0, y * 0.2, seed + 3, 3), 0.72, 0.82);
        mixc(dark, Rgba::hex(0xdc7a1c), fleck * 0.75)
    });
}

/// The "Fender" spaghetti-era script as pen strokes in a box one unit high (y down; the capital at 0 to 0.8, the
/// x-height from 0.42, the baseline at 0.74), the whole word 2.5 wide
fn fender_script() -> Logo {
    let s: &[&[P]] = &[
        // F: the stem with its flourish, the top bar, the crossbar
        &[(0.52, 0.16), (0.42, 0.03), (0.26, 0.0), (0.14, 0.12), (0.12, 0.4), (0.08, 0.68), (0.0, 0.86)],
        &[(0.12, 0.05), (0.34, 0.05), (0.52, 0.1)],
        &[(-0.04, 0.44), (0.2, 0.4), (0.44, 0.38)],
        // e
        &[(0.5, 0.62), (0.7, 0.58), (0.72, 0.48), (0.62, 0.41), (0.52, 0.47), (0.48, 0.6), (0.54, 0.72), (0.66, 0.75), (0.78, 0.68)],
        // n
        &[(0.82, 0.44), (0.84, 0.74)],
        &[(0.84, 0.62), (0.92, 0.46), (1.04, 0.42), (1.1, 0.52), (1.1, 0.7), (1.16, 0.75), (1.24, 0.68)],
        // d: the bowl and the tall stem
        &[(1.5, 0.48), (1.38, 0.42), (1.28, 0.5), (1.27, 0.64), (1.36, 0.75), (1.48, 0.68), (1.5, 0.48)],
        &[(1.52, 0.42), (1.56, 0.2), (1.68, 0.02), (1.78, 0.04), (1.7, 0.24), (1.6, 0.58), (1.62, 0.72), (1.74, 0.74), (1.84, 0.66)],
        // e
        &[(1.86, 0.62), (2.04, 0.58), (2.04, 0.48), (1.96, 0.42), (1.86, 0.48), (1.83, 0.62), (1.9, 0.74), (2.03, 0.74), (2.12, 0.67)],
        // r with its tail
        &[(2.16, 0.46), (2.18, 0.74)],
        &[(2.18, 0.62), (2.24, 0.48), (2.34, 0.43), (2.44, 0.48), (2.5, 0.46)],
    ];
    Logo::from_strokes(s, 2.6, 0.15, None)
}

/// The jazz-bass-sized body (photo points), the bass side first: the neck pocket's bass corner round the long way to the treble corner
fn body_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (292.0, 1226.0, true),
        (275.0, 1234.0, false),
        (255.0, 1231.0, false),
        (237.0, 1217.0, false),
        (222.0, 1195.0, false),
        (215.0, 1165.0, false),
        (211.0, 1145.0, false),
        (200.0, 1133.0, false),
        (180.0, 1128.0, false),
        (158.0, 1133.0, false),
        (138.0, 1146.0, false),
        (125.0, 1166.0, false),
        (118.0, 1200.0, false),
        (115.0, 1250.0, false),
        (122.0, 1290.0, false),
        (137.0, 1325.0, false),
        (152.0, 1360.0, false),
        (162.0, 1395.0, false),
        (160.0, 1420.0, false),
        (147.0, 1460.0, false),
        (125.0, 1495.0, false),
        (100.0, 1540.0, false),
        (82.0, 1580.0, false),
        (66.0, 1625.0, false),
        (52.0, 1670.0, false),
        (46.0, 1720.0, false),
        (55.0, 1765.0, false),
        (78.0, 1805.0, false),
        (112.0, 1840.0, false),
        (155.0, 1866.0, false),
        (205.0, 1884.0, false),
        (260.0, 1895.0, false),
        (340.0, 1900.0, false),
        (400.0, 1902.0, false),
        (455.0, 1905.0, false),
        (510.0, 1904.0, false),
        (547.0, 1894.0, false),
        (574.0, 1878.0, false),
        (600.0, 1850.0, false),
        (614.0, 1820.0, false),
        (620.0, 1780.0, false),
        (617.0, 1750.0, false),
        (609.0, 1718.0, false),
        (592.0, 1680.0, false),
        (570.0, 1635.0, false),
        (548.0, 1596.0, false),
        (535.0, 1570.0, false),
        (529.0, 1535.0, false),
        (535.0, 1490.0, false),
        (552.0, 1450.0, false),
        (565.0, 1415.0, false),
        (575.0, 1372.0, false),
        (578.0, 1330.0, false),
        (572.0, 1288.0, false),
        (560.0, 1256.0, false),
        (546.0, 1236.0, false),
        (526.0, 1226.0, false),
        (508.0, 1229.0, false),
        (496.0, 1242.0, false),
        (490.0, 1278.0, false),
        (477.0, 1294.0, false),
        (470.0, 1316.0, false),
        (459.0, 1326.0, false),
        (440.0, 1332.0, false),
        (414.0, 1329.0, false),
        (397.0, 1315.0, false),
        (390.0, 1297.0, true),
    ];
    pts.to_vec()
}

/// The tortoiseshell guard (photo points)
fn guard_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (252.0, 1267.0, false),
        (262.0, 1266.0, false),
        (277.0, 1275.0, false),
        (292.0, 1288.0, true),
        (392.0, 1362.0, true),
        (425.0, 1367.0, false),
        (460.0, 1361.0, false),
        (490.0, 1346.0, false),
        (514.0, 1316.0, false),
        (526.0, 1276.0, false),
        (528.0, 1262.0, false),
        (538.0, 1282.0, false),
        (547.0, 1312.0, false),
        (552.0, 1346.0, false),
        (551.0, 1380.0, false),
        (547.0, 1410.0, false),
        (538.0, 1445.0, false),
        (525.0, 1475.0, false),
        (510.0, 1500.0, false),
        (504.0, 1525.0, false),
        (505.0, 1548.0, false),
        (510.0, 1565.0, false),
        (500.0, 1578.0, false),
        (465.0, 1603.0, false),
        (425.0, 1630.0, false),
        (380.0, 1627.0, false),
        (340.0, 1618.0, false),
        (300.0, 1611.0, false),
        (262.0, 1603.0, false),
        (234.0, 1590.0, false),
        (219.0, 1563.0, false),
        (216.0, 1540.0, false),
        (225.0, 1505.0, false),
        (240.0, 1470.0, false),
        (255.0, 1450.0, false),
        (267.0, 1420.0, false),
        (272.0, 1385.0, false),
        (264.0, 1352.0, false),
        (260.0, 1312.0, false),
        (252.0, 1282.0, false),
    ];
    pts.to_vec()
}

/// The chrome control plate (photo points)
fn plate_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (420.0, 1632.0, true),
        (510.0, 1575.0, true),
        (518.0, 1590.0, false),
        (536.0, 1616.0, false),
        (566.0, 1670.0, false),
        (582.0, 1705.0, false),
        (592.0, 1735.0, false),
        (596.0, 1760.0, false),
        (588.0, 1775.0, true),
        (565.0, 1781.0, true),
        (530.0, 1765.0, false),
        (495.0, 1730.0, false),
        (470.0, 1690.0, false),
        (445.0, 1655.0, false),
    ];
    pts.to_vec()
}

/// The headstock (photo points): a flare on the treble side, the S of the big Fender bass head
fn head_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (369.0, 401.0, true),
        (370.0, 375.0, false),
        (377.0, 355.0, false),
        (392.0, 337.0, false),
        (412.0, 328.0, false),
        (418.0, 318.0, true),
        (414.0, 295.0, false),
        (407.0, 261.0, false),
        (395.0, 225.0, false),
        (384.0, 193.0, false),
        (379.0, 172.0, false),
        (381.0, 164.0, false),
        (392.0, 152.0, false),
        (404.0, 141.0, false),
        (410.0, 130.0, false),
        (413.0, 112.0, false),
        (410.0, 92.0, false),
        (402.0, 77.0, false),
        (389.0, 65.0, false),
        (374.0, 58.0, false),
        (357.0, 57.0, false),
        (342.0, 59.0, false),
        (329.0, 65.0, false),
        (320.0, 76.0, false),
        (315.0, 92.0, false),
        (310.0, 115.0, false),
        (304.0, 145.0, false),
        (297.0, 180.0, false),
        (289.0, 215.0, false),
        (281.0, 250.0, false),
        (272.0, 285.0, false),
        (267.0, 315.0, false),
        (264.0, 342.0, true),
        (270.0, 366.0, false),
        (283.0, 383.0, false),
        (300.0, 395.0, false),
        (314.0, 400.0, true),
    ];
    pts.to_vec()
}

/// The whole instrument, drawn into `layer`: the instrument's centre line at `origin.1`, its headstock's tip at
/// `origin.0`, `k` px per mm
/// Where the drawing's strings and knobs are, at the `render` origin and scale (the same transforms as [`draw`])
pub fn board() -> super::Board {
    let k = 0.84;
    let ph = Photo::new();
    let origin = ((SIZE.0 - 1142.0 * k) / 2.0, SIZE.1 / 2.0);
    let nut = (origin.0 - ph.mm(357.0, 57.0).0 * k, origin.1);
    let pp = |px: f32, py: f32| {
        let m = ph.mm(px, py);
        (nut.0 + m.0 * k, nut.1 + m.1 * k)
    };
    let black = super::KnobLook::Top(KnobTop::Barrel(0x121212));
    super::Board {
        nut,
        k,
        scale_mm: 864.0,
        // E A D G, the E at the top
        strings: vec![(-15.45, -27.6), (-5.15, -9.2), (5.15, 9.2), (15.45, 27.6)],
        knobs: vec![
            super::BoardKnob { param: "volume", c: pp(470.0, 1605.0), r: 15.0 * k, look: black },
            super::BoardKnob { param: "volume_2", c: pp(502.0, 1652.0), r: 15.0 * k, look: black },
            super::BoardKnob { param: "tone", c: pp(534.0, 1697.0), r: 13.0 * k, look: black },
        ],
        switches: Vec::new(),
    }
}

pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let ph = Photo::new();
    let head_len = -ph.mm(357.0, 57.0).0;
    let nut = (origin.0 + head_len * k, origin.1);
    let at = |x: f32, y: f32| (nut.0 + x * k, nut.1 + y * k);
    let pp = |px: f32, py: f32| {
        let m = ph.mm(px, py);
        at(m.0, m.1)
    };
    let path_of = |pts: &[(f32, f32, bool)]| {
        let v: Vec<(f32, f32, bool)> = pts.iter().map(|&(x, y, c)| { let p = pp(x, y); (p.0, p.1, c) }).collect();
        Path::spline_corners(&v, true)
    };
    let scale_len = 864.0f32;
    // a string's y (mm) at `x` mm from the nut: 10.3 mm apart at the nut, 18.4 at the saddles
    let string_y = |s: usize, x: f32| {
        let f = x / scale_len;
        let (n, b) = (-15.45 + 10.3 * s as f32, -27.6 + 18.4 * s as f32);
        n * (1.0 - f) + b * f
    };

    // the keys and their shafts, drawn first: the headstock covers the shafts' inner ends
    let posts: [P; 4] = [pp(302.0, 343.0), pp(318.0, 275.0), pp(332.0, 203.0), pp(347.0, 128.0)];
    let keys: [(P, f32, f32); 4] = [(pp(232.0, 322.0), 11.0 * k, 1.7 * k), (pp(239.0, 247.0), 12.0 * k, 15.0 * k), (pp(250.0, 178.0), 12.5 * k, 15.5 * k), (pp(270.0, 107.0), 13.0 * k, 15.0 * k)];
    for (i, &post) in posts.iter().enumerate() {
        let (c, rx, ry) = keys[i];
        // the keys sit toward the bass side (up): the paddle's long axis across the shaft
        layer.line(post, c, 2.6 * k.max(0.7), Rgba::alpha(0, 0, 0, 90));
        layer.line(post, c, 1.8 * k.max(0.7), Rgba::hex(0xb8bbbe));
        if ry < 3.0 * k {
            // a key turned edge-on is a thin bar along the shaft's line
            layer.line((c.0, c.1 - rx), (c.0, c.1 + rx), 2.4, Rgba::alpha(0, 0, 0, 90));
            layer.line((c.0, c.1 - rx), (c.0, c.1 + rx), 1.6, Rgba::hex(0xaeb2b6));
            continue;
        }
        let key = Mask::from_path(&Path::ellipse(c.0, c.1, ry.max(1.0), rx.max(1.0)), layer.scale);
        layer.drop_shadow(&key, 0.6, 1.2, 1.6, 0.45);
        metal_with(layer, &key, Metal::Chrome, 2.8, 1.2, 0.5);
    }

    // the body: Olympic White gone to cream, over alder
    let body_path = path_of(&body_pts());
    let body = Mask::from_path(&body_path, layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    let body_surface = Surface::new(Wood::new(Species::Alder).seed(4), Coat::Solid { color: 0xeee4c2 }).worn(0.16);
    paint_surface(layer, &body, &body_surface);
    layer.outline(&body_path, 1.8, Rgba::alpha(190, 186, 172, 120));

    // the guard
    let gm = Mask::from_path(&path_of(&guard_pts()), layer.scale);
    layer.drop_shadow(&gm, 0.8, 1.5, 2.0, 0.45);
    red_tortoise(layer, &gm, 11);
    // the bevel's pale edge round the guard
    layer.outline(&path_of(&guard_pts()), 1.1, Rgba::alpha(232, 214, 170, 150));
    // the black bar set in the guard beside the neck pocket, with its two screws
    let bar = Mask::stroke(&[pp(412.0, 1376.0), pp(454.0, 1466.0)], 13.0 * k, layer.scale);
    layer.drop_shadow(&bar, 0.6, 1.0, 1.4, 0.4);
    plastic(layer, &bar, 0x0f0e0e, 1.8, Gloss { env: 0.1, spec: 0.3, shin: 40.0, ..Gloss::SATIN });
    for (x, y) in [(432.0f32, 1402.0f32), (446.0, 1455.0)] {
        screw_head(layer, pp(x, y), 1.6, Metal::Nickel, true, 50.0);
    }
    let guard_screws: [(f32, f32); 10] = [(256.0, 1274.0), (276.0, 1399.0), (404.0, 1380.0), (528.0, 1272.0), (386.0, 1387.0), (535.0, 1474.0), (508.0, 1570.0), (407.0, 1621.0), (242.0, 1580.0), (225.0, 1500.0)];
    for (i, (x, y)) in guard_screws.into_iter().enumerate() {
        screw_head(layer, pp(x, y), 1.7, Metal::Nickel, true, 20.0 + 37.0 * i as f32);
    }

    // the control plate: three black knobs and the jack
    let plate_path = path_of(&plate_pts());
    let plate = Mask::from_path(&plate_path, layer.scale);
    layer.drop_shadow(&plate, 0.9, 1.6, 2.2, 0.5);
    metal_with(layer, &plate, Metal::Chrome, 2.2, 1.0, 1.0);
    for (i, (x, y)) in [(425.0f32, 1637.0f32), (510.0, 1581.0), (582.0, 1767.0), (547.0, 1763.0)].into_iter().enumerate() {
        screw_head(layer, pp(x, y), 1.8, Metal::Chrome, true, 25.0 + 37.0 * i as f32);
    }
    for (i, ((x, y), r)) in [((470.0f32, 1605.0f32), 15.0f32), ((502.0, 1652.0), 15.0), ((534.0, 1697.0), 13.0)].into_iter().enumerate() {
        let c = pp(x, y);
        let ang = [-8.0f32, 4.0, 10.0][i];
        knob_top(layer, KnobTop::Barrel(0x121212), c, r * k, ang);
        // the white pointer line the black knobs carry
        let a = ang.to_radians();
        layer.line((c.0 + a.sin() * r * k * 0.25, c.1 - a.cos() * r * k * 0.25), (c.0 + a.sin() * r * k * 0.78, c.1 - a.cos() * r * k * 0.78), (r * k * 0.13).max(0.7), Rgba::alpha(236, 232, 220, 235));
    }
    jack_plate(layer, pp(562.0, 1744.0), true, 0.0);
    strap_button(layer, pp(185.0, 1133.0));
    strap_button(layer, pp(335.0, 1897.0));

    // the two Jazz single coils: a black cover each, a pole piece under every string, a screw at each end
    for (py, w, h) in [(1538.0f32, 20.0f32, 90.0f32), (1690.0, 22.0, 92.0)] {
        let c0 = ph.mm(344.0, py);
        let c = at(c0.0, c0.1);
        let tl = (c.0 - w * k / 2.0, c.1 - h * k / 2.0);
        let cav = Mask::from_path(&Path::rrect(tl.0 - 1.4, tl.1 - 1.4, w * k + 2.8, h * k + 2.8, 3.0), layer.scale);
        layer.fill_color(&cav, Rgba::alpha(10, 8, 7, 230));
        let m = Mask::from_path(&Path::rrect(tl.0, tl.1, w * k, h * k, 2.4), layer.scale);
        layer.drop_shadow(&m, 0.8, 1.4, 1.8, 0.5);
        plastic(layer, &m, 0x111010, 2.2, Gloss { env: 0.12, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
        for s in 0..4 {
            pole_piece(layer, at(c0.0, string_y(s, c0.0)), 2.0 * k.max(0.8), Metal::Nickel);
        }
        for sy in [-1.0f32, 1.0] {
            screw_head(layer, (c.0, c.1 + sy * (h * k / 2.0 - 3.5)), 1.5, Metal::Nickel, false, 40.0);
        }
    }

    // the vintage bass bridge: four saddles, 18.4 mm apart
    let bridge_x = at(870.0, 0.0).0;
    bridge(layer, BridgeKind::BassVintage, (bridge_x, nut.1), 78.0 * k, 4);

    // the neck: a maple neck with a rosewood board, pearl dots, 20 frets; the first and last millimetres of its width as in the photo
    let nk = Neck {
        nut,
        end: at(607.0, 0.0),
        width_nut: 37.5 * k,
        width_end: 58.0 * k,
        frets: 20,
        scale_length: scale_len * k,
        neck_wood: Wood::new(Species::Maple).seed(9),
        board_wood: Wood::new(Species::Rosewood).seed(14),
        inlays: InlayKind::Dots,
        inlay_color: 0xe9e2cb,
        binding: None,
    };
    neck(layer, &nk);

    // the headstock: maple under an amber nitrocellulose coat
    let head = Mask::from_path(&path_of(&head_pts()), layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    let maple = Surface::new(Wood::new(Species::Maple).seed(9), Coat::Natural { amber: 1.0 }).worn(0.12).relief(2.0, 0.0);
    paint_surface(layer, &head, &maple);
    layer.fill_color(&head, Rgba::alpha(212, 150, 36, 70));
    // the rounded corner of the heel the board's wood leaves just behind the nut
    let ends = Mask::from_path(&Path::rrect(nut.0 - 1.0 * k, nut.1 - 19.0 * k, 3.0 * k, 38.0 * k, 1.0), layer.scale);
    layer.fill_color(&ends, Rgba::alpha(30, 22, 14, 60));

    // the gold "Fender" script with its black edge, "JAZZ BASS" in small capitals before it, a string tree
    let fender = fender_script();
    fender.draw(layer, at(-101.0, 13.0), 17.0 * k, -17.0, LogoInk::Decal(0xdcb34a, 0x14100a));
    let jb = Logo::block_text("JAZZ BASS", 0.16);
    jb.draw(layer, at(-168.0, 11.0), 5.0 * k, -6.0, LogoInk::Paint(0x1c1408));
    let tree = pp(357.0, 280.0);
    let tm = Mask::from_path(&Path::circle(tree.0, tree.1, 6.2 * k.max(0.9)), layer.scale);
    layer.drop_shadow(&tm, 0.5, 1.0, 1.2, 0.45);
    metal_with(layer, &tm, Metal::Chrome, 2.4, 1.2, 0.4);
    screw_head(layer, tree, 1.8, Metal::Chrome, true, 30.0);

    // the tuners' bushings: a chrome ferrule on the face and the post's hole
    for &post in &posts {
        let bush = Mask::from_path(&Path::circle(post.0, post.1, 6.6 * k.max(0.8)), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::Chrome, 2.8, 1.2, 0.2);
        let hole = Mask::from_path(&Path::circle(post.0, post.1, 1.8), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the four roundwound strings, the E (thickest) at the top: from each post over the nut, then to the saddle
    let gauges = [2.3f32, 1.9, 1.5, 1.2];
    for s in 0..4 {
        let nut_pt = at(0.0, string_y(s, 0.0));
        let saddle = (bridge_x - 4.0 * k, nut.1 + string_y(s, scale_len) * k);
        string(layer, posts[s], nut_pt, gauges[s] * 0.8, StringKind::Roundwound(Metal::Nickel), false);
        string(layer, nut_pt, saddle, gauges[s], StringKind::Roundwound(Metal::Nickel), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the headstock and the strings are painted, and the corner stays empty
    #[test]
    fn the_jazz_bass_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(850.0, 180.0), "the body");
        assert!(painted(500.0, 180.0), "the neck");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
