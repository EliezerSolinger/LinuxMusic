//! A Siodoni Luthieria two-string bass ("T-Bird 2C", Serrana, SP, Brazil), drawn with the instruments' kit
//! ([`crate::rackkit_instruments`]).
//!
//! Traced from the maker's own portfolio photograph of a 2025 instrument (serial 71_2025, front view, headstock to the
//! right), provided by the user as a reference. That photo is NOT freely licensed: it is kept only in
//! `refs/images/siodoni-2/` as a private reference and is never shipped; the drawing is original vector work whose
//! outlines were read off it. Every point below is in that photo's pixels (1080 x 720) and converted by [`Frame`]: the
//! nut (x = 897) to the saddles (x = 125) is the 30-inch (762 mm) scale, which fixes the size of everything else, and
//! the photo's x runs toward the headstock, so the conversion mirrors it to the kit's headstock-left convention (the
//! tuners stay on the bass side, up).
//!
//! What is drawn: a Thunderbird-style body (long lower horn, a tall upper wing) in light natural pine (upper wing)
//! and ash (lower wing) with a dark imbuia stripe, flecked with glitter, down the middle that carries the neck
//! through; a thin freijo neck under an imbuia/rosewood board with 20 frets and white dots; a black P-style half
//! pickup; a gold two-saddle bridge; two knurled knobs; a small angled freijo headstock with two gold butterfly
//! tuners and the inlaid scroll "S"; two gold strap buttons; two roundwound strings.
//!
//! The "S" mark is drawn upright (not mirrored) so that it still reads as an S.
//!
//! Drawn horizontally, headstock to the left, the E string at the top (the kit's bass side) like the Precision.

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    Coat, Gloss, InlayKind, KnobTop, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path, Species, StringKind, Surface,
    Wood, knob_top, metal_with, neck, paint_surface, plastic, string, vnoise,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.99 px per mm: the 980 mm instrument from headstock tip to tail fills the card with a margin each side
    draw(&mut layer, (14.0, SIZE.1 / 2.0), 0.99);
    layer
}

/// Photo pixels to drawing px: the instrument's axis in the photo is the line y = 381.5, the nut at x = 897, the saddles at
/// x = 125 (772 px = 762 mm); the drawing's x grows toward the tail (the photo's x falls), the bass side stays up
struct Frame {
    nut: P,
    k: f32,
}

impl Frame {
    const MM: f32 = 762.0 / 772.0;

    fn px(&self, x: f32, y: f32) -> P {
        (self.nut.0 + (897.0 - x) * Self::MM * self.k, self.nut.1 + (y - 381.5) * Self::MM * self.k)
    }

    fn len(&self, l: f32) -> f32 {
        l * Self::MM * self.k
    }

    fn outline(&self, pts: &[(f32, f32, bool)]) -> Path {
        let v: Vec<(f32, f32, bool)> = pts.iter().map(|&(x, y, c)| {
            let p = self.px(x, y);
            (p.0, p.1, c)
        }).collect();
        Path::spline_corners(&v, true)
    }

    /// A rectangle of the photo (x0..x1 along, y0..y1 across), corner radius `r` photo px
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Path {
        let a = self.px(x1, y0);
        let b = self.px(x0, y1);
        Path::rrect(a.0, a.1, b.0 - a.0, b.1 - a.1, self.len(r))
    }
}

/// The body's outline in the photo's pixels (read off the silhouette column by column): the tall upper wing, the notch
/// at the neck, the long lower horn, and the tail end where the bridge sits
fn body_path(f: &Frame) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (55.0, 245.0, false),
        (66.0, 237.0, false),
        (80.0, 235.0, false),
        (110.0, 241.0, false),
        (140.0, 255.0, false),
        (170.0, 269.0, false),
        (200.0, 283.0, false),
        (230.0, 293.0, false),
        (255.0, 295.0, false),
        (280.0, 292.0, false),
        (305.0, 285.0, false),
        (335.0, 272.0, false),
        (353.0, 268.0, false),
        (375.0, 271.0, false),
        (390.0, 282.0, false),
        (401.0, 297.0, false),
        (404.0, 320.0, false),
        (404.0, 338.0, true),
        (414.0, 350.0, false),
        (426.0, 361.0, true),
        (432.0, 361.0, true),
        (432.0, 401.0, true),
        (424.0, 402.0, true),
        (412.0, 408.0, false),
        (406.0, 418.0, false),
        (408.0, 432.0, false),
        (420.0, 450.0, false),
        (436.0, 470.0, false),
        (449.0, 486.0, false),
        (449.0, 500.0, false),
        (440.0, 512.0, false),
        (425.0, 514.0, false),
        (400.0, 509.0, false),
        (375.0, 502.0, false),
        (345.0, 491.0, false),
        (310.0, 480.0, false),
        (275.0, 473.0, false),
        (240.0, 474.0, false),
        (200.0, 484.0, false),
        (170.0, 497.0, false),
        (150.0, 505.0, false),
        (130.0, 500.0, false),
        (115.0, 484.0, false),
        (100.0, 467.0, false),
        (88.0, 445.0, false),
        (80.0, 420.0, false),
        (72.0, 392.0, false),
        (64.0, 355.0, false),
        (58.0, 322.0, false),
        (54.0, 285.0, false),
        (52.0, 258.0, false),
    ];
    f.outline(pts)
}

/// The headstock's outline in the photo's pixels: the small angled head, its tip cut back, a bulge at the nut on the
/// bass side
fn head_path(f: &Frame) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (905.0, 369.0, true),
        (912.0, 362.0, false),
        (916.0, 354.0, false),
        (922.0, 344.0, true),
        (950.0, 350.0, false),
        (997.0, 361.0, false),
        (1030.0, 370.0, false),
        (1041.0, 375.0, false),
        (1045.0, 381.0, true),
        (1042.0, 390.0, false),
        (1032.0, 398.0, false),
        (1023.0, 401.0, false),
        (1019.0, 413.0, false),
        (1012.0, 422.0, true),
        (988.0, 416.0, false),
        (950.0, 407.0, false),
        (922.0, 400.0, false),
        (912.0, 394.0, false),
        (905.0, 394.0, true),
    ];
    f.outline(pts)
}

/// The scroll "S" inlay as pen strokes in a box (x 0..0.55, y 0..1): a hook at the top, the spine, a curl at the foot
fn scroll_s() -> Logo {
    let top: &[(f32, f32)] = &[(0.50, 0.12), (0.44, 0.03), (0.30, 0.02), (0.18, 0.10), (0.18, 0.26), (0.30, 0.40), (0.42, 0.52), (0.46, 0.66), (0.38, 0.82), (0.22, 0.88), (0.10, 0.80), (0.10, 0.70), (0.18, 0.68)];
    let dot: &[(f32, f32)] = &[(0.40, 0.10), (0.37, 0.14), (0.30, 0.15)];
    Logo::from_strokes(&[top, dot], 0.55, 0.075, None)
}

/// The whole instrument, drawn into `layer`: the nut at `origin.0 + 146 * k`, the instrument's centre line at
/// `origin.1`, `k` px per mm
pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let f = Frame { nut: (origin.0 + 146.0 * k, origin.1), k };
    let at = |along: f32, lat: f32| (f.nut.0 + along * k, f.nut.1 + lat * k);

    // the body: pine and ash wings with grain along the body, over them the imbuia stripe through the middle
    let body_p = body_path(&f);
    let body = Mask::from_path(&body_p, layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    let sheen = Gloss { spec: 0.22, shin: 22.0, env: 0.1, sheen: 0.1, ..Gloss::SATIN };
    let pine = Surface::new(Wood::new(Species::Spruce).seed(8).scale(0.8), Coat::Natural { amber: 1.0 }).gloss(sheen).relief(3.0, 0.0);
    paint_surface(layer, &body, &pine);
    let lower = body.intersect(&Mask::from_path(&f.rect(40.0, 424.0, 470.0, 530.0, 0.0), layer.scale));
    let ash = Surface::new(Wood::new(Species::Ash).seed(3).scale(0.8), Coat::Natural { amber: 1.0 }).gloss(sheen).relief(1.0, 0.0);
    paint_surface(layer, &lower, &ash);
    let stripe = body.intersect(&Mask::from_path(&f.rect(40.0, 339.0, 470.0, 424.0, 0.0), layer.scale));
    let imbuia = Surface::new(Wood::new(Species::Walnut).seed(21).scale(0.5), Coat::Translucent { tint: 0x3d1a10, amount: 0.62 })
        .gloss(Gloss { spec: 0.3, shin: 26.0, env: 0.1, sheen: 0.06, ..Gloss::SATIN })
        .relief(1.0, 0.0);
    paint_surface(layer, &stripe, &imbuia);
    // the glitter in the stripe's resin: tiny pale flecks
    layer.fill(&stripe, &|x, y| {
        let v = vnoise(x * 1.7, y * 1.7, 71);
        if v > 0.8 { Rgba::alpha(225, 170, 150, ((v - 0.8) * 5.0 * 140.0) as u8) } else { Rgba::alpha(0, 0, 0, 0) }
    });
    // the seams: a hair of shadow where the stripe meets the wings
    for y in [339.0f32, 424.0] {
        let (a, b) = (f.px(404.0, y), f.px(if y > 400.0 { 94.0 } else { 66.0 }, y));
        layer.line(a, b, 0.7, Rgba::alpha(30, 14, 8, 150));
    }

    // the neck: freijo, an imbuia board, 20 frets, white dots, thin; it runs into the stripe to x = 345
    let nk = Neck {
        nut: at(0.0, 0.0),
        end: f.px(345.0, 381.5),
        width_nut: 29.0 * k,
        width_end: 38.0 * k,
        frets: 20,
        scale_length: 762.0 * k,
        neck_wood: Wood::new(Species::Mahogany).seed(33),
        board_wood: Wood::new(Species::Rosewood).seed(35),
        inlays: InlayKind::Dots,
        inlay_color: 0xf2efe4,
        binding: None,
    };
    neck(layer, &nk);

    // the headstock: freijo under a clear coat, angled, with a little cut-back tip
    let head = Mask::from_path(&head_path(&f), layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    let freijo = Surface::new(Wood::new(Species::Mahogany).seed(33).scale(0.8), Coat::Natural { amber: 0.35 }).relief(2.0, 0.0);
    paint_surface(layer, &head, &freijo);
    // the scroll S, pearl, upright
    let s = scroll_s();
    let sc = f.px(1007.0, 390.0);
    s.draw(layer, (sc.0 - 0.275 * f.len(38.0), sc.1 - f.len(19.0)), f.len(38.0), 0.0, LogoInk::Pearl);

    // the two gold butterfly tuners on the bass side: bushing, stem, wings
    let posts: [(f32, f32); 2] = [(941.0, 364.0), (982.0, 377.5)];
    for (i, &(px, py)) in posts.iter().enumerate() {
        let post = f.px(px, py);
        let top = f.px(px - 0.5, py - 30.0);
        layer.line(post, top, 4.4, Rgba::alpha(0, 0, 0, 90));
        layer.line(post, top, 3.6, Rgba::hex(0xd8c070));
        // the wing: two gold lobes at the stem's end, leaning toward the tip
        let lean = if i == 0 { 12.0 } else { 14.0 };
        let wc = f.px(px + lean * 0.3, py - 43.0);
        let rot = |dx: f32, dy: f32| -> P {
            // the wing's own frame: y up from the stem, x toward the tip; turned by the lean
            let a = (lean * 2.5f32).to_radians();
            let (sn, cs) = a.sin_cos();
            (wc.0 - f.len(dx * cs + dy * sn), wc.1 + f.len(dy * cs - dx * sn))
        };
        let fan: Vec<P> = [(-3.0f32, 14.0f32), (3.0, 14.0), (15.0, -2.0), (14.0, -10.0), (2.0, -14.0), (-9.0, -8.0), (-10.0, 0.0)].iter().map(|&(x, y)| rot(x, y)).collect();
        let wing = Mask::from_path(&Path::polygon(&fan), layer.scale);
        layer.drop_shadow(&wing, 0.7, 1.2, 1.6, 0.45);
        metal_with(layer, &wing, Metal::Gold, 3.0, 1.2, 0.6);
        let hollow: Vec<P> = [(-6.0f32, -2.0f32), (0.0, 6.0), (8.0, -1.0), (3.0, -9.0)].iter().map(|&(x, y)| rot(x, y)).collect();
        layer.fill_color(&Mask::from_path(&Path::polygon(&hollow), layer.scale), Rgba::alpha(20, 14, 6, 235));
        let bush = Mask::from_path(&Path::circle(post.0, post.1, f.len(9.5)), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::Gold, 2.6, 1.2, 0.3);
        let well = Mask::from_path(&Path::circle(post.0, post.1, f.len(5.5)), layer.scale);
        layer.fill_color(&well, Rgba::alpha(60, 40, 12, 170));
        let hole = Mask::from_path(&Path::circle(post.0, post.1, f.len(1.8)), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the P-style half pickup: a black cover 30 x 60 photo px with two pole pieces and its two ear screws
    let pk = Mask::from_path(&f.rect(251.0, 352.0, 281.0, 412.0, 5.0), layer.scale);
    layer.drop_shadow(&pk, 0.8, 1.5, 2.0, 0.55);
    plastic(layer, &pk, 0x0e0e0e, 2.2, Gloss { env: 0.1, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
    for y in [372.7f32, 392.7] {
        let c = f.px(264.0, y);
        let pole = Mask::from_path(&Path::circle(c.0, c.1, f.len(4.6)), layer.scale);
        metal_with(layer, &pole, Metal::Nickel, 1.8, 1.2, 0.3);
    }
    for y in [348.0f32, 415.0] {
        let c = f.px(265.0, y);
        layer.fill_color(&Mask::from_path(&Path::circle(c.0, c.1, f.len(1.8)), layer.scale), Rgba::alpha(24, 24, 24, 230));
    }

    // the gold bridge: two blocks, one per string, each with its saddle, a slot and an adjusting screw
    for (y0, y1) in [(366.5f32, 380.0f32), (383.0, 397.5)] {
        let m = Mask::from_path(&f.rect(88.0, y0, 148.0, y1, 2.5), layer.scale);
        layer.drop_shadow(&m, 0.8, 1.4, 1.8, 0.5);
        metal_with(layer, &m, Metal::Gold, 2.4, 1.0, 0.9);
        let cy = (y0 + y1) / 2.0;
        for x in [104.0f32, 116.0] {
            layer.line(f.px(x, y0 + 2.0), f.px(x, y1 - 2.0), 0.9, Rgba::alpha(70, 48, 10, 170));
        }
        let c = f.px(139.0, cy);
        layer.fill_color(&Mask::from_path(&Path::circle(c.0, c.1, f.len(3.4)), layer.scale), Rgba::alpha(60, 40, 10, 200));
    }

    // the controls on the lower wing: two knurled knobs
    knob_top(layer, KnobTop::Knurled, f.px(162.0, 450.0), f.len(10.5), 30.0);
    knob_top(layer, KnobTop::Knurled, f.px(212.0, 450.0), f.len(10.5), -50.0);

    // two gold strap buttons: one at the upper wing's tip, one at the tail
    for (x, y) in [(403.0f32, 300.0f32), (72.0, 385.0)] {
        let c = f.px(x, y);
        let base = Mask::from_path(&Path::circle(c.0, c.1, f.len(5.5)), layer.scale);
        layer.drop_shadow(&base, 0.8, 1.4, 1.8, 0.5);
        metal_with(layer, &base, Metal::Gold, 2.4, 1.2, 0.3);
    }

    // the two roundwound strings (E, thicker, on top): from each post over the nut to the bridge blocks
    let gauges = [2.5f32, 1.9];
    let nut_ys = [373.5f32, 388.5];
    let end_ys = [373.0f32, 392.0];
    for s in 0..2 {
        let post = f.px(posts[s].0, posts[s].1);
        let nut_pt = f.px(897.0, nut_ys[s]);
        let end = f.px(140.0, end_ys[s]);
        string(layer, post, nut_pt, gauges[s] * 0.8, StringKind::Roundwound(Metal::Nickel), false);
        string(layer, nut_pt, end, gauges[s], StringKind::Roundwound(Metal::Nickel), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the neck and the headstock are painted, and nothing reaches past the
    /// card's edges
    #[test]
    fn the_two_string_bass_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(800.0, 180.0), "the body");
        assert!(painted(400.0, 180.0), "the neck");
        assert!(painted(60.0, 180.0), "the headstock");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
