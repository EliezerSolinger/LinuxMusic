//! A Music Man StingRay bass, drawn with the instruments' kit ([`crate::rackkit_instruments`]).
//!
//! Traced from a photograph of a StingRay (Wikimedia Commons, "MusicmanStingray.jpg" by Th. Ott, CC BY-SA 3.0; the file
//! is in `refs/images/stingray/`). The photo's pixels are measured and mapped to millimetres on the 34-inch scale (the nut
//! to the saddles is 864 mm), so every outline below is a list of photo points that [`Photo::mm`] turns into the neck's
//! frame (x along the strings from the nut, y across them, the bass side negative).
//!
//! The choices: a natural ash body on the StingRay's contour (the long upper horn and the short lower one, deeply
//! sculpted); the egg-shaped white pearloid pickguard; a maple neck and board, 21 frets, black dots; the one big
//! humbucker with its eight poles; the chrome crescent control plate with three knobs and the jack; the big chrome
//! bridge with its foam string mutes; the 3 + 1 tuner headstock (three keys on the bass side, one on the treble side)
//! with the "MUSIC MAN" and "StingRay" marks.
//!
//! Drawn horizontally, headstock to the left and the body to the right, the E string at the top (the kit's bass side).

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    Coat, Gloss, InlayKind, KnobTop, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path, Species, StringKind,
    Surface, Wood, fbm, jack_plate, knob_top, neck, paint_surface, metal_with, plastic, pole_piece, screw_head,
    shade_surface, strap_button, string, Relief,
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
        let (nut, sad) = ((351.0f32, 392.0f32), (342.0f32, 1930.0f32));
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
    let span = 1112.0;
    draw(&mut layer, ((SIZE.0 - span * k) / 2.0, SIZE.1 / 2.0), k);
    layer
}

/// White pearloid, the StingRay's guard: a creamy swirl of pearl
fn pearloid(layer: &mut Layer, m: &Mask, seed: u32) {
    let relief = Relief::new(m, &[(1.5, 1.0)]).with_ao(0.15);
    let gloss = Gloss { spec: 0.4, shin: 50.0, env: 0.18, ..Gloss::SATIN };
    shade_surface(layer, m, &relief, gloss, &move |x, y| {
        // a crazed pearl: pale plates, each edged by a thin darker vein, with a slow drift of warmth across them
        let a = fbm(x * 0.17, y * 0.17, seed, 3);
        let vein = 1.0 - smoothstep((a - 0.5).abs(), 0.0, 0.035);
        let plate = fbm(x * 0.5 + 9.0, y * 0.5, seed + 2, 2);
        let drift = fbm(x * 0.03, y * 0.03, seed + 5, 2);
        let cream = Rgba::hex(0xeee8d4);
        let pale = Rgba::hex(0xfaf7ec);
        let warm = Rgba::hex(0xe2d6b4);
        let base = mixc(mixc(cream, pale, smoothstep(plate, 0.35, 0.75)), warm, smoothstep(drift, 0.45, 0.8) * 0.6);
        mixc(base, Rgba::hex(0xbdb18c), vein * 0.55)
    });
}

/// A tuner's clover key at `c`, its stem toward `post`: three round lobes and the neck of the stem, `r` mm per unit
fn clover_key(layer: &mut Layer, c: P, post: P, r: f32) {
    let (dx, dy) = (post.0 - c.0, post.1 - c.1);
    let l = dx.hypot(dy).max(1e-3);
    let d = (dx / l, dy / l);
    let e = (-d.1, d.0);
    let at = |lx: f32, ly: f32| (c.0 + e.0 * lx * r + d.0 * ly * r, c.1 + e.1 * lx * r + d.1 * ly * r);
    let lobe = |lx: f32, ly: f32, rr: f32| {
        let p = at(lx, ly);
        Mask::from_path(&Path::circle(p.0, p.1, rr * r), layer.scale)
    };
    let m = lobe(-6.5, -2.0, 6.8).union(&lobe(6.5, -2.0, 6.8)).union(&lobe(0.0, -8.5, 7.8)).union(&lobe(0.0, 1.0, 6.2));
    layer.drop_shadow(&m, 0.6, 1.2, 1.6, 0.45);
    metal_with(layer, &m, Metal::Chrome, 2.8, 1.2, 0.6);
}

/// "StingRay" in a flowing script, as pen strokes in a box one unit high (y down: caps from 0, x-height from 0.4, the
/// baseline at 0.72, descenders to 1), 3.05 wide
fn stingray_script() -> Logo {
    let s: &[&[P]] = &[
        // S
        &[(0.40, 0.12), (0.30, 0.02), (0.16, 0.0), (0.06, 0.1), (0.08, 0.25), (0.22, 0.36), (0.34, 0.5), (0.32, 0.66), (0.2, 0.76), (0.06, 0.74), (0.0, 0.64)],
        // t
        &[(0.62, 0.1), (0.6, 0.4), (0.6, 0.62), (0.66, 0.72), (0.76, 0.68)],
        &[(0.5, 0.34), (0.74, 0.32)],
        // i and its dot
        &[(0.84, 0.4), (0.84, 0.62), (0.9, 0.72), (0.98, 0.66)],
        &[(0.85, 0.22), (0.855, 0.245)],
        // n
        &[(1.02, 0.4), (1.02, 0.72)],
        &[(1.02, 0.56), (1.1, 0.42), (1.2, 0.4), (1.26, 0.5), (1.26, 0.68), (1.32, 0.72), (1.4, 0.66)],
        // g
        &[(1.62, 0.42), (1.5, 0.38), (1.44, 0.5), (1.48, 0.64), (1.6, 0.66), (1.66, 0.5)],
        &[(1.66, 0.4), (1.66, 0.8), (1.6, 0.98), (1.48, 1.0), (1.42, 0.92)],
        // R
        &[(1.82, 0.02), (1.78, 0.4), (1.74, 0.7)],
        &[(1.76, 0.06), (1.98, 0.0), (2.14, 0.1), (2.1, 0.26), (1.92, 0.4), (1.8, 0.42)],
        &[(1.92, 0.42), (2.06, 0.58), (2.14, 0.72), (2.26, 0.7)],
        // a
        &[(2.5, 0.5), (2.4, 0.4), (2.3, 0.5), (2.28, 0.66), (2.38, 0.74), (2.48, 0.62), (2.5, 0.42), (2.5, 0.7), (2.56, 0.74), (2.64, 0.68)],
        // y
        &[(2.7, 0.42), (2.76, 0.68), (2.86, 0.72), (2.94, 0.62), (2.96, 0.4), (2.96, 0.8), (2.88, 1.0), (2.76, 1.02), (2.7, 0.94)],
    ];
    Logo::from_strokes(s, 3.05, 0.1, None)
}

/// The body (photo points), from the neck's bass corner round the long way to the treble corner
fn body_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (290.0, 1316.0, true),
        (283.0, 1327.0, false),
        (266.0, 1332.0, false),
        (251.0, 1332.0, false),
        (233.0, 1324.0, false),
        (219.0, 1310.0, false),
        (209.0, 1275.0, false),
        (204.0, 1230.0, false),
        (203.0, 1205.0, false),
        (198.0, 1187.0, false),
        (187.0, 1171.0, false),
        (182.0, 1158.0, false),
        (174.0, 1148.0, false),
        (160.0, 1143.0, false),
        (141.0, 1147.0, false),
        (126.0, 1162.0, false),
        (112.0, 1184.0, false),
        (98.0, 1221.0, false),
        (92.0, 1254.0, false),
        (93.0, 1285.0, false),
        (105.0, 1350.0, false),
        (122.0, 1405.0, false),
        (134.0, 1449.0, false),
        (139.0, 1487.0, false),
        (138.0, 1529.0, false),
        (124.0, 1571.0, false),
        (92.0, 1630.0, false),
        (60.0, 1690.0, false),
        (44.0, 1730.0, false),
        (37.0, 1760.0, false),
        (36.0, 1796.0, false),
        (41.0, 1832.0, false),
        (51.0, 1864.0, false),
        (70.0, 1902.0, false),
        (94.0, 1935.0, false),
        (124.0, 1965.0, false),
        (156.0, 1988.0, false),
        (185.0, 2002.0, false),
        (241.0, 2018.0, false),
        (320.0, 2026.0, false),
        (398.0, 2022.0, false),
        (440.0, 2016.0, false),
        (488.0, 2002.0, false),
        (525.0, 1983.0, false),
        (550.0, 1970.0, false),
        (578.0, 1950.0, false),
        (596.0, 1930.0, false),
        (620.0, 1890.0, false),
        (632.0, 1856.0, false),
        (639.0, 1818.0, false),
        (638.0, 1771.0, false),
        (628.0, 1735.0, false),
        (602.0, 1688.0, false),
        (562.0, 1632.0, false),
        (550.0, 1600.0, false),
        (552.0, 1565.0, false),
        (574.0, 1503.0, false),
        (588.0, 1448.0, false),
        (589.0, 1408.0, false),
        (578.0, 1376.0, false),
        (556.0, 1341.0, false),
        (543.0, 1332.0, false),
        (529.0, 1334.0, false),
        (521.0, 1341.0, false),
        (516.0, 1352.0, false),
        (510.0, 1385.0, false),
        (501.0, 1416.0, false),
        (483.0, 1443.0, false),
        (456.0, 1458.0, false),
        (433.0, 1461.0, false),
        (417.0, 1451.0, false),
        (405.0, 1436.0, true),
    ];
    pts.to_vec()
}

/// The egg-shaped pickguard (photo points); its top lies under the neck's end
fn guard_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (330.0, 1470.0, false),
        (290.0, 1488.0, false),
        (255.0, 1503.0, false),
        (225.0, 1526.0, false),
        (197.0, 1570.0, false),
        (180.0, 1635.0, false),
        (173.0, 1700.0, false),
        (185.0, 1770.0, false),
        (213.0, 1820.0, false),
        (250.0, 1853.0, false),
        (300.0, 1866.0, false),
        (350.0, 1862.0, false),
        (400.0, 1846.0, false),
        (440.0, 1816.0, false),
        (474.0, 1766.0, false),
        (490.0, 1702.0, false),
        (488.0, 1630.0, false),
        (472.0, 1566.0, false),
        (440.0, 1520.0, false),
        (402.0, 1488.0, false),
        (370.0, 1472.0, false),
    ];
    pts.to_vec()
}

/// The chrome crescent control plate (photo points)
fn plate_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (548.0, 1658.0, false),
        (522.0, 1684.0, false),
        (524.0, 1735.0, false),
        (534.0, 1790.0, false),
        (538.0, 1832.0, false),
        (522.0, 1890.0, false),
        (474.0, 1940.0, false),
        (457.0, 1964.0, false),
        (470.0, 1984.0, false),
        (498.0, 1990.0, false),
        (535.0, 1978.0, false),
        (572.0, 1942.0, false),
        (605.0, 1900.0, false),
        (617.0, 1840.0, false),
        (608.0, 1752.0, false),
        (588.0, 1692.0, false),
        (568.0, 1664.0, false),
    ];
    pts.to_vec()
}

/// The headstock (photo points): the long wide paddle with the swept top
fn head_pts() -> Vec<(f32, f32, bool)> {
    let pts: &[(f32, f32, bool)] = &[
        (388.0, 393.0, true),
        (383.0, 373.0, false),
        (388.0, 350.0, false),
        (400.0, 337.0, false),
        (420.0, 317.0, false),
        (433.0, 293.0, false),
        (437.0, 277.0, false),
        (432.0, 255.0, false),
        (427.0, 237.0, false),
        (417.0, 203.0, false),
        (408.0, 170.0, false),
        (403.0, 142.0, false),
        (409.0, 124.0, false),
        (420.0, 108.0, false),
        (429.0, 94.0, true),
        (428.0, 84.0, false),
        (418.0, 71.0, false),
        (400.0, 60.0, false),
        (383.0, 51.0, false),
        (366.0, 48.0, false),
        (350.0, 52.0, false),
        (338.0, 63.0, false),
        (328.0, 80.0, false),
        (320.0, 113.0, false),
        (312.0, 150.0, false),
        (301.0, 187.0, false),
        (290.0, 223.0, false),
        (280.0, 260.0, false),
        (272.0, 290.0, false),
        (267.0, 317.0, false),
        (268.0, 337.0, true),
        (284.0, 349.0, false),
        (300.0, 357.0, false),
        (311.0, 367.0, false),
        (315.0, 381.0, false),
        (315.0, 393.0, true),
    ];
    pts.to_vec()
}

/// The StingRay's big chrome bridge at `c` (mm x along the strings, y across; here in px), `k` px per mm: a thick plate
/// 103 mm wide, four steel saddles with their intonation screws, a raised front lip, the foam mutes under the strings and
/// the tray along the rear edge
fn big_bridge(layer: &mut Layer, c: P, k: f32, saddle_y: &[f32; 4]) {
    let (hl, hw) = (27.0 * k, 51.5 * k);
    let plate = Mask::from_path(&Path::rrect(c.0 - hl, c.1 - hw, hl * 2.0, hw * 2.0, 5.0 * k), layer.scale);
    layer.drop_shadow(&plate, 1.2, 2.2, 3.4, 0.55);
    metal_with(layer, &plate, Metal::Chrome, 3.4, 1.0, 1.4);
    // the tray: a narrow chrome ledge past the rear edge
    let tray = Mask::from_path(&Path::rrect(c.0 + hl - 1.0 * k, c.1 - hw + 6.0 * k, 8.0 * k, hw * 2.0 - 12.0 * k, 2.0 * k), layer.scale);
    layer.drop_shadow(&tray, 0.8, 1.4, 1.8, 0.45);
    metal_with(layer, &tray, Metal::Chrome, 2.2, 1.2, 0.6);
    // the raised front lip
    let lip = Mask::from_path(&Path::rrect(c.0 - hl + 2.0 * k, c.1 - hw + 5.0 * k, 6.0 * k, hw * 2.0 - 10.0 * k, 2.0 * k), layer.scale);
    layer.drop_shadow(&lip, 0.6, 1.1, 1.4, 0.4);
    metal_with(layer, &lip, Metal::Chrome, 2.0, 1.2, 0.5);
    // the foam mutes: a dark pad under each string between the lip and the saddles
    for &sy in saddle_y {
        let pad = Mask::from_path(&Path::rrect(c.0 - hl + 9.0 * k, c.1 + sy * k - 6.0 * k, 9.0 * k, 12.0 * k, 1.5 * k), layer.scale);
        layer.fill_color(&pad, Rgba::alpha(26, 24, 22, 235));
    }
    // the saddles and the screws behind them
    for &sy in saddle_y {
        let y = c.1 + sy * k;
        let sad = Mask::from_path(&Path::rrect(c.0 - 6.0 * k, y - 7.5 * k, 11.0 * k, 15.0 * k, 1.6 * k), layer.scale);
        layer.drop_shadow(&sad, 0.7, 1.3, 1.6, 0.45);
        metal_with(layer, &sad, Metal::Steel, 2.0, 1.2, 0.8);
        layer.line((c.0 - 1.0 * k, y - 6.5 * k), (c.0 - 1.0 * k, y + 6.5 * k), 0.9, Rgba::alpha(30, 30, 32, 150));
        pole_piece(layer, (c.0 + 11.0 * k, y), 2.6 * k, Metal::Steel);
        layer.line((c.0 + 5.5 * k, y), (c.0 + 8.4 * k, y), 1.2, Rgba::alpha(20, 20, 22, 160));
    }
    for (sx, sy) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        screw_head(layer, (c.0 + sx * (hl - 5.0 * k), c.1 + sy * (hw - 6.0 * k)), 2.1, Metal::Chrome, true, 30.0 + sx * 20.0 + sy * 11.0);
    }
}

/// The whole instrument, drawn into `layer`: the instrument's centre line at `origin.1`, its headstock's tip at
/// `origin.0`, `k` px per mm
/// Where the drawing's strings and knobs are, at the `render` origin and scale (the same transforms as [`draw`])
pub fn board() -> super::Board {
    let k = 0.84;
    let ph = Photo::new();
    let origin = ((SIZE.0 - 1112.0 * k) / 2.0, SIZE.1 / 2.0);
    let nut = (origin.0 - ph.mm(366.0, 48.0).0 * k, origin.1);
    let pp = |px: f32, py: f32| {
        let m = ph.mm(px, py);
        (nut.0 + m.0 * k, nut.1 + m.1 * k)
    };
    let skirted = super::KnobLook::Top(KnobTop::Skirted(0x141414));
    super::Board {
        nut,
        k,
        scale_mm: 864.0,
        // E A D G, the E at the top
        strings: vec![(-16.35, -28.1), (-5.45, -9.4), (5.45, 9.3), (16.35, 28.0)],
        // the three knobs of the crescent plate, from the neck side: volume, treble, bass (the classic StingRay order;
        // the drawing's three knobs are placed by their position along the strings)
        knobs: {
            let mut pts = [pp(551.0, 1706.0), pp(577.0, 1789.0), pp(553.0, 1876.0)];
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            [("volume", pts[0]), ("treble", pts[1]), ("bass", pts[2])]
                .into_iter()
                .map(|(param, c)| super::BoardKnob { param, c, r: 10.5 * k, look: skirted })
                .collect()
        },
        switches: Vec::new(),
    }
}

pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let ph = Photo::new();
    let head_len = -ph.mm(366.0, 48.0).0;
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
    // a string's y (mm) at `x` mm from the nut: 10.9 mm apart at the nut, 18.7 at the saddles
    let string_y = |s: usize, x: f32| {
        let f = x / scale_len;
        let (n, b) = (-16.35 + 10.9 * s as f32, -28.1 + 18.7 * s as f32);
        n * (1.0 - f) + b * f
    };

    // the tuners' keys and shafts come first: the headstock covers the shafts' inner ends. The posts, nearest the nut first: E, A, D on the
    // bass side going up the head, and the G alone on the treble side
    let posts: [P; 4] = [pp(307.0, 307.0), pp(328.0, 228.0), pp(350.0, 147.0), pp(395.0, 273.0)];
    let keys: [P; 4] = [pp(242.0, 276.0), pp(262.0, 200.0), pp(283.0, 115.0), pp(447.0, 238.0)];
    for i in 0..4 {
        layer.line(posts[i], keys[i], 2.8 * k.max(0.7), Rgba::alpha(0, 0, 0, 90));
        layer.line(posts[i], keys[i], 2.0 * k.max(0.7), Rgba::hex(0xb8bbbe));
        clover_key(layer, keys[i], posts[i], 1.2 * k);
    }

    // the body: natural ash under clear lacquer
    let body_path = path_of(&body_pts());
    let body = Mask::from_path(&body_path, layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    let body_surface = Surface::new(Wood::new(Species::Ash).seed(7), Coat::Natural { amber: 0.55 }).worn(0.05);
    paint_surface(layer, &body, &body_surface);
    layer.outline(&body_path, 1.2, Rgba::alpha(60, 36, 14, 140));

    // the pearloid guard and its screws
    let guard_path = path_of(&guard_pts());
    let gm = Mask::from_path(&guard_path, layer.scale);
    layer.drop_shadow(&gm, 0.8, 1.5, 2.0, 0.45);
    pearloid(layer, &gm, 5);
    layer.outline(&guard_path, 1.0, Rgba::alpha(110, 98, 70, 130));
    let guard_screws: [(f32, f32); 9] = [(262.0, 1503.0), (395.0, 1487.0), (196.0, 1575.0), (473.0, 1570.0), (186.0, 1708.0), (487.0, 1700.0), (214.0, 1818.0), (440.0, 1820.0), (350.0, 1862.0)];
    for (i, (x, y)) in guard_screws.into_iter().enumerate() {
        screw_head(layer, pp(x, y), 1.6, Metal::Nickel, true, 20.0 + 37.0 * i as f32);
    }

    // the crescent plate: three knobs and the jack
    let plate_path = path_of(&plate_pts());
    let plate = Mask::from_path(&plate_path, layer.scale);
    layer.drop_shadow(&plate, 0.9, 1.6, 2.2, 0.5);
    metal_with(layer, &plate, Metal::Chrome, 2.4, 1.0, 1.0);
    for (i, (x, y)) in [(527.0f32, 1690.0f32), (535.0, 1760.0), (538.0, 1830.0), (590.0, 1700.0), (610.0, 1800.0), (586.0, 1925.0), (500.0, 1965.0), (473.0, 1948.0)].into_iter().enumerate() {
        screw_head(layer, pp(x, y), 1.6, Metal::Chrome, true, 25.0 + 37.0 * i as f32);
    }
    for (i, (x, y)) in [(551.0f32, 1706.0f32), (577.0, 1789.0), (553.0, 1876.0)].into_iter().enumerate() {
        knob_top(layer, KnobTop::Skirted(0x141414), pp(x, y), 10.5 * k, [12.0f32, -20.0, 30.0][i]);
    }
    jack_plate(layer, pp(497.0, 1936.0), true, 0.0);
    strap_button(layer, pp(167.0, 1141.0));
    strap_button(layer, pp(333.0, 2030.0));

    // the humbucker: a black cover with eight chrome poles, two to a string
    let hb_c = ph.mm(341.0, 1772.0);
    let hbc = at(hb_c.0, hb_c.1);
    let (hw, hh) = (50.0 * k, 92.0 * k);
    let cav = Mask::from_path(&Path::rrect(hbc.0 - hw / 2.0 - 1.4, hbc.1 - hh / 2.0 - 1.4, hw + 2.8, hh + 2.8, 4.0), layer.scale);
    layer.fill_color(&cav, Rgba::alpha(10, 8, 7, 230));
    let hm = Mask::from_path(&Path::rrect(hbc.0 - hw / 2.0, hbc.1 - hh / 2.0, hw, hh, 3.0), layer.scale);
    layer.drop_shadow(&hm, 0.9, 1.6, 2.0, 0.5);
    plastic(layer, &hm, 0x141313, 2.4, Gloss { env: 0.12, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
    for s in 0..4 {
        for dx in [-11.0f32, 11.0] {
            let p = at(hb_c.0 + dx, string_y(s, hb_c.0));
            let ring = Mask::from_path(&Path::circle(p.0, p.1, 5.6 * k), layer.scale);
            layer.fill_color(&ring, Rgba::alpha(0, 0, 0, 140));
            pole_piece(layer, p, 4.9 * k, Metal::Chrome);
        }
    }

    // the big chrome bridge
    let saddle_y = [string_y(0, scale_len), string_y(1, scale_len), string_y(2, scale_len), string_y(3, scale_len)];
    let bridge_c = at(877.0, 0.0);
    big_bridge(layer, bridge_c, k, &saddle_y);

    // the neck: maple, maple board, 21 frets, black dots
    let nk = Neck {
        nut,
        end: at(615.0, 0.0),
        width_nut: 39.5 * k,
        width_end: 59.0 * k,
        frets: 21,
        scale_length: scale_len * k,
        neck_wood: Wood::new(Species::Maple).seed(9),
        board_wood: Wood::new(Species::Maple).seed(12).dyed(0xd08a2c, 0.42),
        inlays: InlayKind::Dots,
        inlay_color: 0x0e0d0c,
        binding: None,
    };
    neck(layer, &nk);

    // the headstock: maple under an amber coat
    let head = Mask::from_path(&path_of(&head_pts()), layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    let maple = Surface::new(Wood::new(Species::Maple).seed(9), Coat::Natural { amber: 1.0 }).worn(0.05).relief(2.0, 0.0);
    paint_surface(layer, &head, &maple);
    layer.fill_color(&head, Rgba::alpha(206, 118, 24, 96));

    // the marks: the "StingRay" script and "MUSIC MAN" in bold capitals, both in dark brown-black ink
    let script = stingray_script();
    script.draw(layer, at(-141.0, 9.0), 15.0 * k, 12.0, LogoInk::Paint(0x1c1008));
    let mm = Logo::block_text("MUSIC MAN", 0.3);
    mm.draw(layer, at(-139.0, 26.0), 6.2 * k, 14.0, LogoInk::Paint(0x16100a));

    // the string tree for the D and G strings, and the bushings
    let tree = pp(353.0, 303.0);
    let tm = Mask::from_path(&Path::circle(tree.0, tree.1, 6.0 * k.max(0.9)), layer.scale);
    layer.drop_shadow(&tm, 0.5, 1.0, 1.2, 0.45);
    metal_with(layer, &tm, Metal::Chrome, 2.4, 1.2, 0.4);
    screw_head(layer, tree, 1.8, Metal::Chrome, true, 30.0);
    for &post in &posts {
        let bush = Mask::from_path(&Path::circle(post.0, post.1, 7.0 * k.max(0.8)), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::Chrome, 3.0, 1.2, 0.2);
        let hole = Mask::from_path(&Path::circle(post.0, post.1, 1.8), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the four roundwound strings, the E (thickest) at the top
    let gauges = [2.3f32, 1.9, 1.5, 1.2];
    for s in 0..4 {
        let nut_pt = at(0.0, string_y(s, 0.0));
        let saddle = (bridge_c.0 - 6.0 * k, nut.1 + string_y(s, scale_len) * k);
        string(layer, posts[s], nut_pt, gauges[s] * 0.8, StringKind::Roundwound(Metal::Nickel), false);
        string(layer, nut_pt, saddle, gauges[s], StringKind::Roundwound(Metal::Nickel), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the neck and the headstock are painted, and the corner stays empty
    #[test]
    fn the_stingray_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(850.0, 180.0), "the body");
        assert!(painted(500.0, 180.0), "the neck");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
