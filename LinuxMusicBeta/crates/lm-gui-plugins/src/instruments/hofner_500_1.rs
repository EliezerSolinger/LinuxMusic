//! A Hofner 500/1 "violin bass" (the Beatles' bass), early '60s, drawn with the instruments' kit
//! ([`crate::rackkit_instruments`]).
//!
//! Traced from a photograph: "H500@1-62-0 1.jpg" (a 1962-model reissue, front view), Wikimedia Commons, by Nickwass,
//! CC BY-SA 4.0 (kept in `refs/images/hofner-500-1/` with its `SOURCE.txt`). Every outline below is written in that
//! photo's own pixels (750 x 1496, the headstock up) and converted by [`Frame`]: the nut-to-saddle distance in the
//! photo (1016 px) is the 30-inch (762 mm) scale, which fixes the scale of everything else.
//!
//! The choices: a hollow violin-shaped body with a spruce top in a two-colour sunburst (honey in the middle, dark brown
//! at the edge), its rim showing along one side and cream binding on the top's edge; a white pearloid guard on the
//! treble side; a rosewood board with 22 frets and pearl dots on a maple neck; two chrome "staple" pickups in black
//! frames, four strings; a floating ebony bridge with two thumbwheels; the trapeze tailpiece (a nickel bar, two wires, a
//! cross wire and the tail lug); the pearloid control plate (two gold knobs and three slide switches) set aslant on
//! the lower bout; a black headstock with the gold "Hofner" script, a pointed-arch inlay at the nut, four ivory
//! buttons two and two.
//!
//! Drawn horizontally, headstock to the left, the E string at the top (the kit's bass side) like the Precision.

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    Coat, Gloss, Guard, InlayKind, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path, Species, StringKind,
    Surface, Wood, metal_with, neck, paint_surface, paint_wood, pickguard, plastic, screw_head, string,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.91 px per mm: the 1070 mm instrument from headstock tip to tail fills the card with a margin each side
    draw(&mut layer, (14.0, SIZE.1 / 2.0), 0.91);
    layer
}

/// Photo pixels to drawing px: the instrument's axis in the photo runs from the nut's centre (378, 246) to the saddle
/// line's centre (367, 1262); along it 1016 photo px are 762 mm. The nut is at `nut` in the drawing, `k` px per mm
struct Frame {
    nut: P,
    k: f32,
}

impl Frame {
    const MM: f32 = 762.0 / 1016.0;

    /// The point of the photo at (`x`, `y`): toward the body to the right of the nut, the bass side up
    fn px(&self, x: f32, y: f32) -> P {
        let axis = 378.0 - 11.0 * (y - 246.0) / 1016.0;
        (self.nut.0 + (y - 246.0) * Self::MM * self.k, self.nut.1 + (x - axis) * Self::MM * self.k)
    }

    /// A length in photo px, in drawing px
    fn len(&self, l: f32) -> f32 {
        l * Self::MM * self.k
    }

    /// A smooth closed outline through photo points (the flag marks a corner)
    fn outline(&self, pts: &[(f32, f32, bool)]) -> Path {
        let v: Vec<(f32, f32, bool)> = pts.iter().map(|&(x, y, c)| {
            let p = self.px(x, y);
            (p.0, p.1, c)
        }).collect();
        Path::spline_corners(&v, true)
    }

    /// A polygon through photo points
    fn poly(&self, pts: &[P]) -> Path {
        Path::polygon(&pts.iter().map(|&(x, y)| self.px(x, y)).collect::<Vec<_>>())
    }

    /// A rectangle of the photo (x0..x1 across, y0..y1 along), corner radius `r` photo px
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Path {
        let a = self.px(x0, y0);
        let b = self.px(x1, y1);
        Path::rrect(a.0, a.1.min(b.1), b.0 - a.0, (b.1 - a.1).abs(), self.len(r))
    }

    /// A rectangle `w` x `h` photo px centred at (`cx`, `cy`), turned by `deg` degrees in the photo (a polygon)
    fn turned(&self, cx: f32, cy: f32, w: f32, h: f32, deg: f32) -> Path {
        let (s, c) = deg.to_radians().sin_cos();
        let pts: Vec<P> = [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|&(a, b)| (cx + a * w / 2.0 * c - b * h / 2.0 * s, cy + a * w / 2.0 * s + b * h / 2.0 * c))
            .collect();
        self.poly(&pts)
    }
}

/// One stroke list of the script "Hofner" in the photo's gilt logo, traced in a box of 1120 x 640 (the photo's crop at
/// 16x) and normalised to a unit height: the big H with its entry swash and long strokes, the o, the long f with its
/// descender and cross-stroke, then n, e, r
fn hofner_script() -> Logo {
    let raw: &[&[(i32, i32)]] = &[
        // the H's left stem, from its top curl down to the foot
        &[(335, 175), (352, 150), (385, 148), (390, 168), (340, 260), (290, 370), (255, 450), (238, 500)],
        // the lower-left entry swash that rises into the H
        &[(240, 500), (215, 540), (165, 560), (115, 548), (98, 520), (120, 490), (175, 470), (240, 400), (300, 290)],
        // the H's right stem
        &[(440, 215), (432, 190), (412, 188), (400, 230), (365, 320), (335, 405), (318, 470), (322, 500)],
        // the H's crossbar and its left loop
        &[(165, 345), (140, 315), (148, 285), (190, 262), (250, 250), (320, 262), (400, 295), (450, 300)],
        // the o
        &[(480, 345), (440, 335), (390, 355), (365, 410), (385, 480), (440, 480), (490, 430), (500, 360), (480, 340)],
        // the o's exit into the f's crossbar
        &[(490, 360), (540, 335), (600, 320), (660, 315), (730, 322)],
        // the f: a tall stroke from the top hook down through the baseline to the descender
        &[(640, 190), (650, 150), (690, 130), (705, 155), (680, 230), (640, 330), (590, 450), (545, 545), (520, 585), (505, 565), (530, 520)],
        // the n
        &[(715, 250), (690, 300), (655, 375), (632, 430)],
        &[(672, 365), (710, 290), (760, 262), (795, 275), (790, 320), (765, 385), (790, 400), (830, 370)],
        // the e
        &[(815, 345), (880, 325), (900, 290), (870, 262), (830, 280), (815, 335), (835, 390), (880, 385), (915, 350)],
        // the r
        &[(915, 245), (905, 215), (930, 210), (935, 240), (905, 320), (885, 375)],
        &[(895, 335), (930, 290), (965, 270), (1000, 250), (1010, 265), (985, 300)],
    ];
    let (x0, y0, h) = (80.0f32, 130.0f32, 460.0f32);
    let strokes: Vec<Vec<(f32, f32)>> = raw.iter().map(|s| s.iter().map(|&(x, y)| ((x as f32 - x0) / h, (y as f32 - y0) / h)).collect()).collect();
    let refs: Vec<&[(f32, f32)]> = strokes.iter().map(|s| s.as_slice()).collect();
    Logo::from_strokes(&refs, (1015.0 - x0) / h, 0.058, None)
}

/// The body's outline in the photo's pixels, the bass side (the photo's left) first going down the neck; read off the
/// silhouette row by row (the corners are the c-bouts' and the lower bout's shoulders)
fn body_path(f: &Frame) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (338.0, 886.0, true),
        (321.0, 915.0, false),
        (281.0, 945.0, false),
        (251.0, 975.0, false),
        (236.0, 1005.0, false),
        (229.0, 1035.0, false),
        (228.0, 1055.0, false),
        (229.0, 1080.0, false),
        (231.0, 1094.0, true),
        (248.0, 1102.0, false),
        (263.0, 1118.0, false),
        (269.0, 1140.0, false),
        (270.0, 1155.0, false),
        (267.0, 1170.0, false),
        (258.0, 1185.0, false),
        (251.0, 1196.0, true),
        (229.0, 1208.0, false),
        (213.0, 1220.0, false),
        (206.0, 1245.0, false),
        (198.0, 1290.0, false),
        (198.0, 1335.0, false),
        (207.0, 1365.0, false),
        (226.0, 1395.0, false),
        (261.0, 1425.0, false),
        (323.0, 1449.0, false),
        (370.0, 1458.0, false),
        (429.0, 1452.0, false),
        (471.0, 1440.0, false),
        (521.0, 1410.0, false),
        (549.0, 1380.0, false),
        (563.0, 1350.0, false),
        (567.0, 1305.0, false),
        (562.0, 1260.0, false),
        (556.0, 1236.0, false),
        (545.0, 1216.0, false),
        (527.0, 1208.0, false),
        (512.0, 1196.0, true),
        (505.0, 1186.0, false),
        (497.0, 1155.0, false),
        (496.0, 1140.0, false),
        (500.0, 1122.0, false),
        (511.0, 1106.0, false),
        (527.0, 1098.0, false),
        (537.0, 1088.0, true),
        (538.0, 1050.0, false),
        (531.0, 1005.0, false),
        (516.0, 975.0, false),
        (488.0, 945.0, false),
        (450.0, 915.0, false),
        (431.0, 885.0, false),
        (425.0, 850.0, true),
        (412.0, 850.0, true),
    ];
    f.outline(pts)
}

/// The pearloid guard on the treble side, from the neck down past the lower pickup to the bridge, following the
/// bouts' inner edge
fn guard_path(f: &Frame) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (405.0, 902.0, true),
        (430.0, 940.0, false),
        (460.0, 968.0, false),
        (495.0, 1008.0, false),
        (519.0, 1040.0, false),
        (529.0, 1078.0, false),
        (519.0, 1100.0, false),
        (480.0, 1112.0, false),
        (463.0, 1130.0, false),
        (460.0, 1150.0, false),
        (462.0, 1182.0, false),
        (475.0, 1210.0, false),
        (468.0, 1226.0, false),
        (445.0, 1238.0, false),
        (425.0, 1241.0, false),
        (407.0, 1240.0, true),
    ];
    f.outline(pts)
}

/// The headstock's outline in the photo's pixels: the nut's corners, the sides flaring out to the shoulders, the curl
/// of the top edge up to the tip
fn head_path(f: &Frame) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (351.0, 247.0, true),
        (343.0, 220.0, false),
        (336.0, 200.0, false),
        (341.0, 180.0, false),
        (345.0, 155.0, false),
        (346.0, 100.0, false),
        (343.0, 58.0, true),
        (365.0, 56.0, false),
        (385.0, 52.0, false),
        (402.0, 44.0, false),
        (418.0, 37.0, false),
        (435.0, 34.0, false),
        (446.0, 41.0, true),
        (440.0, 70.0, false),
        (433.0, 100.0, false),
        (428.0, 150.0, false),
        (427.0, 200.0, false),
        (413.0, 226.0, false),
        (404.0, 247.0, true),
    ];
    f.outline(pts)
}

/// The two gold-and-ivory knobs and the three slide switches of the control plate, on the plate set at an angle
fn control_plate(layer: &mut Layer, f: &Frame) {
    let plate = f.poly(&[(507.0, 1301.0), (536.0, 1326.0), (450.0, 1429.0), (422.0, 1404.0)]);
    let m = Mask::from_path(&plate, layer.scale);
    layer.drop_shadow(&m, 0.8, 1.5, 2.0, 0.5);
    pickguard(layer, &plate, Guard::Pearloid, &[], 41);
    layer.outline(&plate, 1.0, Rgba::alpha(34, 28, 22, 200));
    // the switches: a black slot with a cream tab, three in a row along the plate
    for (i, &(cx, cy)) in [(497.0f32, 1351.0f32), (482.0, 1368.0), (468.0, 1385.0)].iter().enumerate() {
        let tab = Mask::from_path(&f.turned(cx - 9.0, cy - 9.0, 16.0, 11.0, 41.0), layer.scale);
        plastic(layer, &tab, 0xe6d7b4, 1.2, Gloss::SATIN);
        let slot = Mask::from_path(&f.turned(cx, cy, 8.5, 8.5, 41.0), layer.scale);
        layer.fill_color(&slot, Rgba::hex(if i == 1 { 0x0d0d0d } else { 0x080808 }));
    }
    // the two knobs: a cream ring and a gold dome
    for (cx, cy) in [(505.0f32, 1334.0f32), (445.0, 1404.0)] {
        let c = f.px(cx, cy);
        let ring = Mask::from_path(&Path::circle(c.0, c.1, f.len(13.5)), layer.scale);
        layer.drop_shadow(&ring, 0.7, 1.2, 1.6, 0.5);
        plastic(layer, &ring, 0xe9e0c4, 2.2, Gloss::SATIN);
        let dome = Mask::from_path(&Path::circle(c.0, c.1, f.len(10.0)), layer.scale);
        metal_with(layer, &dome, Metal::Gold, 3.2, 1.2, 0.8);
        layer.line((c.0, c.1 - f.len(4.0)), (c.0, c.1 + f.len(4.0)), 1.4, Rgba::alpha(60, 40, 8, 120));
    }
}

/// One staple pickup: a black frame, a brushed chrome cover with its four pole screws and a row of slots
fn staple_pickup(layer: &mut Layer, f: &Frame, y0: f32) {
    let frame = Mask::from_path(&f.rect(322.0, y0, 422.0, y0 + 50.0, 7.0), layer.scale);
    layer.drop_shadow(&frame, 0.8, 1.5, 2.0, 0.55);
    plastic(layer, &frame, 0x0d0d0d, 2.0, Gloss { env: 0.1, spec: 0.3, shin: 36.0, ..Gloss::SATIN });
    let cover = Mask::from_path(&f.rect(328.0, y0 + 5.0, 411.0, y0 + 44.0, 5.0), layer.scale);
    metal_with(layer, &cover, Metal::Chrome, 2.6, 1.0, 1.0);
    // the pole screws along the string line, the slots in a row below them
    for x in [345.0f32, 361.0, 379.0, 395.0] {
        let c = f.px(x, y0 + 15.0);
        let hole = Mask::from_path(&Path::circle(c.0, c.1, f.len(3.0)), layer.scale);
        metal_with(layer, &hole, Metal::Nickel, 1.2, 1.2, 0.0);
        layer.fill_color(&Mask::from_path(&Path::circle(c.0, c.1, f.len(1.2)), layer.scale), Rgba::alpha(20, 20, 20, 200));
    }
    for i in 0..6 {
        let x = 336.0 + i as f32 * 12.4;
        let slot = f.rect(x, y0 + 31.0, x + 9.0, y0 + 37.0, 3.0);
        layer.outline(&slot, 0.9, Rgba::alpha(40, 42, 44, 210));
    }
}

/// The whole instrument, drawn into `layer`: the nut at `origin.0 + 158 * k` (the headstock's tip 158 mm before it),
/// the instrument's centre line at `origin.1`, `k` px per mm
/// Where the drawing's strings, knobs and switches are, at the `render` origin and scale (the same transforms as
/// [`draw`]): the two gold knobs, the two slide switches of the plate that the model selects (the bass cut and the
/// rhythm/solo pickup; the middle slide is no choice and is not a hot spot)
pub fn board() -> super::Board {
    let k = 0.91;
    let f = Frame { nut: (14.0 + 158.0 * k, SIZE.1 / 2.0), k };
    let nut_y = [-17.25f32, -5.75, 5.75, 17.25];
    let saddle_y = [-20.25f32, -6.75, 7.5, 21.0];
    // a switch's two positions: its cream tab (centred 9 photo px up-left of the slot's centre: the rhythm and the bass
    // cut out) and the slot's centre (the solo and the cut in)
    let plate = |x: f32, y: f32| f.px(x, y);
    let half = |cx: f32, cy: f32| (plate(cx - 9.0, cy - 9.0), plate(cx, cy));
    let (bass_lo, bass_hi) = half(497.0, 1351.0);
    let (pick_lo, pick_hi) = half(468.0, 1385.0);
    super::Board {
        nut: f.nut,
        k,
        scale_mm: 762.0,
        strings: nut_y.iter().zip(saddle_y).map(|(&n, b)| (n, b)).collect(),
        knobs: vec![
            super::BoardKnob { param: "volume", c: plate(505.0, 1334.0), r: f.len(13.5), look: super::KnobLook::Hofner },
            super::BoardKnob { param: "volume_2", c: plate(445.0, 1404.0), r: f.len(13.5), look: super::KnobLook::Hofner },
        ],
        switches: vec![
            super::BoardSwitch { field: "bass_switch", low_key: "off", high_key: "on", low: bass_lo, high: bass_hi },
            super::BoardSwitch { field: "pickup_select", low_key: "rhythm", high_key: "solo", low: pick_lo, high: pick_hi },
        ],
    }
}

pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let f = Frame { nut: (origin.0 + 158.0 * k, origin.1), k };
    let at = |along: f32, lat: f32| (f.nut.0 + along * k, f.nut.1 + lat * k);
    // the strings' lateral places (mm from the axis): 11.5 apart at the nut, 13.8 at the saddles
    let nut_y = [-17.25f32, -5.75, 5.75, 17.25];
    let saddle_y = [-20.25f32, -6.75, 7.5, 21.0];

    // the body: the rim (dark brown) under the top plate, which is the same shape pulled toward the bass side so the
    // rim shows along the treble side as in the photo
    let body_p = body_path(&f);
    let body = Mask::from_path(&body_p, layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    paint_surface(layer, &body, &Surface::new(Wood::new(Species::Maple).seed(5), Coat::Solid { color: 0x4b210d }).relief(3.0, 0.0));
    let plate = body.intersect(&body.translated(0.0, -f.len(13.0)));
    let burst = Surface::new(
        Wood::new(Species::Spruce).seed(11),
        Coat::Sunburst { inner: Some(0xdc9a30), mid: 0xa84e10, outer: 0x1c0803, width: 100.0 * k },
    );
    paint_surface(layer, &plate, &burst);
    // the binding: a thin cream line on the body's edge and on the plate's edge, where the rim shows
    let ring = |p: &Path| Mask::from_path(&p.offset(0.8), layer.scale).minus(&Mask::from_path(&p.offset(-0.8), layer.scale));
    let binding = ring(&body_p).union(&ring(&body_p.translate(0.0, -f.len(13.0)))).intersect(&body);
    layer.fill_color(&binding, Rgba::alpha(238, 224, 172, 215));

    // the pearloid guard
    let gp = guard_path(&f);
    pickguard(layer, &gp, Guard::Pearloid, &[], 7);
    // the pearl is a warm cream with a mottle of deeper and paler flakes
    let gm = Mask::from_path(&gp, layer.scale);
    layer.fill(&gm, &|x, y| {
        let n = crate::rackkit_instruments::fbm(x * 0.11, y * 0.11, 23, 3);
        Rgba::alpha(226, 208, 150, (40.0 + 90.0 * n) as u8)
    });

    // the neck: a maple neck under a rosewood board, 22 frets, pearl dots, to the pickups' edge
    let nk = Neck {
        nut: at(0.0, 0.0),
        end: at(559.5, 0.0),
        width_nut: 42.5 * k,
        width_end: 51.0 * k,
        frets: 22,
        scale_length: 762.0 * k,
        neck_wood: Wood::new(Species::Maple).seed(9),
        board_wood: Wood::new(Species::Rosewood).seed(14),
        inlays: InlayKind::Dots,
        inlay_color: 0xe8e2cc,
        binding: None,
    };
    neck(layer, &nk);

    // the headstock: its side (maple, brown) under a black glossy face a little to the bass side
    let head_p = head_path(&f);
    let head = Mask::from_path(&head_p, layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    paint_wood(layer, &head, Wood::new(Species::Maple).seed(3), Gloss::SATIN, 1.0);
    let face = head.intersect(&head.translated(0.0, -f.len(6.0)));
    paint_surface(layer, &face, &Surface::new(Wood::new(Species::Maple).seed(3), Coat::Solid { color: 0x15191a }).gloss(Gloss::GLOSS).relief(2.0, 0.0));
    layer.fill_color(&face.minus(&face.translated(0.0, -f.len(1.0)).intersect(&face.translated(0.0, f.len(1.0)))), Rgba::alpha(224, 208, 150, 120));
    // the pointed-arch inlay over the nut: an ivory outline, three pearl dots
    let arch: Vec<P> = [(352.0f32, 246.0f32), (358.0, 232.0), (366.0, 214.0), (375.0, 197.0), (383.0, 186.0), (391.0, 198.0), (396.0, 214.0), (400.0, 230.0), (403.0, 246.0)].iter().map(|&(x, y)| f.px(x, y)).collect();
    layer.polyline(&arch, f.len(1.3), Rgba::alpha(232, 224, 196, 235));
    for (x, y, r) in [(380.0f32, 198.0f32, 3.2f32), (366.0, 232.0, 2.8), (389.0, 232.0, 2.8)] {
        let c = f.px(x, y);
        let d = Mask::from_path(&Path::circle(c.0, c.1, f.len(r)), layer.scale);
        plastic(layer, &d, 0xe9e5d4, 1.0, Gloss::SATIN);
    }
    // the gold script, laid along the neck: 44 mm wide
    let script = hofner_script();
    let lh = 27.0 * k;
    script.draw(layer, at(-122.0 - 13.5 * script.aspect, -13.5), lh, 0.0, LogoInk::Gold);

    // four tuners, two and two: the posts and their buttons (photo coordinates); E and A on the bass side
    let posts: [(f32, f32, f32, f32); 4] = [(356.0, 167.0, 334.0, 170.0), (361.0, 109.0, 339.0, 112.0), (408.0, 108.0, 446.0, 112.0), (406.0, 167.0, 444.0, 168.0)];
    let post_pts: Vec<P> = posts.iter().map(|p| f.px(p.0, p.1)).collect();
    for &(px, py, bx, by) in &posts {
        let (a, b) = (f.px(px, py), f.px(bx, by));
        layer.line(a, b, 2.4, Rgba::alpha(0, 0, 0, 110));
        layer.line(a, b, 1.5, Rgba::hex(0xb9bcbf));
        let button = Mask::from_path(&f.rect(bx - 10.0, by - 13.0, bx + 10.0, by + 13.0, 7.0), layer.scale);
        layer.drop_shadow(&button, 0.7, 1.2, 1.5, 0.45);
        plastic(layer, &button, 0xebe4cc, 3.0, Gloss { spec: 0.4, shin: 30.0, ..Gloss::SATIN });
    }
    for &p in &post_pts {
        let bush = Mask::from_path(&Path::circle(p.0, p.1, f.len(7.5)), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::Chrome, 2.6, 1.2, 0.2);
        let hole = Mask::from_path(&Path::circle(p.0, p.1, f.len(2.6)), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the two staple pickups: the neck one (to the nut) and the bridge one
    staple_pickup(layer, &f, 992.0);
    staple_pickup(layer, &f, 1185.0);

    // the floating bridge: an ebony bar with two thumbwheels and a nickel saddle for each string
    let bar = Mask::from_path(&f.rect(309.0, 1247.0, 439.0, 1265.0, 3.0), layer.scale);
    layer.drop_shadow(&bar, 1.0, 1.8, 2.4, 0.55);
    paint_wood(layer, &bar, Wood::new(Species::Ebony).seed(2), Gloss::SATIN, 1.6);
    for cx in [330.0f32, 418.0] {
        let c = f.px(cx, 1256.0);
        let wheel = Mask::from_path(&Path::ellipse(c.0, c.1, f.len(9.0), f.len(14.0)), layer.scale);
        layer.drop_shadow(&wheel, 0.6, 1.1, 1.4, 0.45);
        metal_with(layer, &wheel, Metal::Nickel, 2.6, 1.2, 0.5);
        for j in -2..=2 {
            let (a, b) = (f.px(cx - 8.0, 1256.0 + j as f32 * 3.4), f.px(cx + 8.0, 1256.0 + j as f32 * 3.4));
            layer.line(a, b, 0.7, Rgba::alpha(50, 50, 50, 130));
        }
    }
    for s in 0..4 {
        let p = at(762.0, saddle_y[s]);
        let sd = Mask::from_path(&Path::rrect(p.0 - f.len(1.8), p.1 - f.len(5.0), f.len(3.6), f.len(10.0), 0.8), layer.scale);
        metal_with(layer, &sd, Metal::Nickel, 1.2, 1.2, 0.3);
    }

    // the control plate on the lower bout
    control_plate(layer, &f);

    // the trapeze tailpiece: the nickel bar, two wires, a cross wire, the rail and the tail lug
    let wire = |layer: &mut Layer, a: P, b: P| {
        layer.line((a.0, a.1 + 0.9), (b.0, b.1 + 0.9), 1.6, Rgba::alpha(0, 0, 0, 80));
        layer.line(a, b, 1.5, Rgba::hex(0xd6d8da));
    };
    wire(layer, f.px(331.0, 1332.0), f.px(349.0, 1427.0));
    wire(layer, f.px(406.0, 1336.0), f.px(399.0, 1430.0));
    wire(layer, f.px(331.0, 1380.0), f.px(410.0, 1381.0));
    wire(layer, f.px(349.0, 1427.0), f.px(399.0, 1431.0));
    for (a, b) in [((356.0f32, 1335.0f32), (362.0f32, 1394.0f32)), ((368.0, 1335.0), (371.0, 1402.0)), ((381.0, 1335.0), (379.0, 1396.0))] {
        layer.line(f.px(a.0, a.1), f.px(b.0, b.1), 1.2, Rgba::hex(0xc9cbcd));
    }
    let lug = Mask::from_path(&f.rect(339.0, 1431.0, 409.0, 1455.0, 10.0), layer.scale);
    layer.drop_shadow(&lug, 0.9, 1.6, 2.2, 0.5);
    metal_with(layer, &lug, Metal::Nickel, 3.0, 1.0, 0.9);
    let tbar = Mask::from_path(&f.poly(&[(316.0, 1310.0), (419.0, 1314.0), (419.0, 1336.0), (316.0, 1331.0)]), layer.scale);
    layer.drop_shadow(&tbar, 0.9, 1.6, 2.2, 0.5);
    metal_with(layer, &tbar, Metal::Nickel, 2.6, 1.0, 0.8);

    // the four strings: from each post down the head (green silk), over the nut, along the board to the saddles and the
    // tailpiece bar, where the green silk wraps end
    let gauges = [2.2f32, 1.8, 1.4, 1.1];
    let bar_end: [P; 4] = [f.px(341.0, 1311.0), f.px(359.5, 1315.0), f.px(377.0, 1313.0), f.px(394.5, 1315.0)];
    for s in 0..4 {
        let nut_pt = at(0.0, nut_y[s]);
        let post = post_pts[s];
        string(layer, post, nut_pt, gauges[s] * 0.7, StringKind::Roundwound(Metal::Nickel), false);
        layer.line(post, nut_pt, gauges[s] * 0.55, Rgba::alpha(24, 122, 58, 190));
        let saddle = at(762.0, saddle_y[s]);
        string(layer, nut_pt, saddle, gauges[s], StringKind::Roundwound(Metal::Nickel), true);
        string(layer, saddle, bar_end[s], gauges[s], StringKind::Roundwound(Metal::Nickel), false);
        let g0 = (bar_end[s].0 - f.len(20.0), saddle.1 + (bar_end[s].1 - saddle.1) * 0.88);
        layer.line(g0, bar_end[s], gauges[s] * 0.9, Rgba::alpha(26, 120, 58, 235));
    }
    // a screw in the neck's heel to give the join a detail, and a strap button on the tail lug
    screw_head(layer, f.px(372.0, 1446.0), 1.6, Metal::Chrome, true, 30.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the headstock and the strings are painted, and nothing reaches past the
    /// card's edges
    #[test]
    fn the_violin_bass_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(700.0, 180.0), "the body");
        assert!(painted(300.0, 180.0), "the neck");
        assert!(painted(60.0, 180.0), "the headstock");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
