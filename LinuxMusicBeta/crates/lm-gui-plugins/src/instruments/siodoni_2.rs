//! A handmade two-string bass in the manner of Siodoni Luthieria's "T-Bird 2C" (Serrana, SP, Brazil), drawn with the
//! instruments' kit ([`crate::rackkit_instruments`]).
//!
//! NOT TRACED FROM A PHOTOGRAPH. The only pictures of this builder's instruments are on its own site and Instagram
//! (@siodoni), and are not freely licensed, so none was downloaded or copied. This is an honest generic drawing from
//! what the maker's public pages say in words: a Thunderbird-inspired body of imbuia (a dark brown Brazilian
//! hardwood), a freijo neck with an imbuia fingerboard, a 30-inch (762 mm) scale, E-A tuning, one pickup (a Cabrera),
//! a bone nut and sealed Chinese tuners, around 2.4 kg. What is NOT known and is guessed here: the exact outline (a
//! generic Thunderbird-like one, drawn by eye), the finish (a clear oil/lacquer over the bare wood), the headstock's
//! shape (a small angled one with the two tuners in line), the pickup's cover (a black soapbar), the number and
//! place of the knobs (volume and tone) and the bridge (a plain two-saddle plate). The maker's logo is not public in
//! a form that could be drawn, so the name is set in plain stroke capitals.
//!
//! Drawn horizontally, headstock to the left, the E string at the top (the kit's bass side) like the Precision.
//! Geometry in millimetres: the headstock's tip is 158 mm before the nut, the board ends at 540 mm (fret 20 is at
//! 522 mm), the body starts at 380 mm and ends at 835 mm.

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    BridgeKind, Coat, Gloss, InlayKind, KnobTop, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path, PickupKind, Species,
    StringKind, Surface, Wood, bridge, jack_plate, knob_top, neck, paint_surface, paint_wood, pickup,
    screw_head, string, strap_button, metal_with,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.98 px per mm: the 993 mm instrument from headstock tip to tail fills the card with a margin each side
    draw(&mut layer, (14.0, SIZE.1 / 2.0), 0.98);
    layer
}

/// The body's outline in mm, the neck joint at x = 0 on the centre line, the bass side (the short upper horn) up:
/// two horns pointing to the headstock, the lower (treble) one longer, a deep waist behind each, a rounded tail
fn body_path() -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (-2.0, -31.0, true),
        (-24.0, -52.0, false),
        (-46.0, -74.0, false),
        (-60.0, -94.0, true),
        (-36.0, -100.0, false),
        (2.0, -102.0, false),
        (42.0, -112.0, false),
        (84.0, -132.0, false),
        (136.0, -149.0, false),
        (204.0, -158.0, false),
        (272.0, -154.0, false),
        (336.0, -136.0, false),
        (391.0, -102.0, false),
        (432.0, -56.0, false),
        (452.0, -4.0, false),
        (452.0, 28.0, false),
        (436.0, 72.0, false),
        (400.0, 113.0, false),
        (346.0, 146.0, false),
        (282.0, 164.0, false),
        (212.0, 169.0, false),
        (150.0, 160.0, false),
        (98.0, 142.0, false),
        (50.0, 120.0, false),
        (0.0, 110.0, false),
        (-52.0, 107.0, false),
        (-100.0, 100.0, false),
        (-136.0, 90.0, true),
        (-112.0, 70.0, false),
        (-72.0, 56.0, false),
        (-36.0, 44.0, false),
        (-2.0, 31.0, true),
    ];
    Path::spline_corners(pts, true)
}

/// The headstock's outline relative to the nut (x toward the tip, negative; y down): a small angled head, the tip cut
/// back toward the bass side
fn head_path(at: &dyn Fn(f32, f32) -> P) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (0.0, -21.0, true),
        (-10.0, -22.0, false),
        (-60.0, -30.0, false),
        (-110.0, -35.0, false),
        (-146.0, -34.0, false),
        (-158.0, -24.0, true),
        (-156.0, -6.0, false),
        (-148.0, 14.0, false),
        (-120.0, 28.0, false),
        (-80.0, 30.0, false),
        (-40.0, 26.0, false),
        (-10.0, 22.0, false),
        (0.0, 21.0, true),
    ];
    Path::spline_corners(&pts.iter().map(|&(x, y, c)| {
        let p = at(x, y);
        (p.0, p.1, c)
    }).collect::<Vec<_>>(), true)
}

/// The whole instrument, drawn into `layer`: the nut at `origin.0 + 158 * k`, the instrument's centre line at
/// `origin.1`, `k` px per mm
pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let nut = (origin.0 + 158.0 * k, origin.1);
    let at = |x: f32, y: f32| (nut.0 + x * k, nut.1 + y * k);
    let body_o = at(380.0, 0.0);
    let b = |x: f32, y: f32| (body_o.0 + x * k, body_o.1 + y * k);
    let bridge_x = at(762.0, 0.0).0;
    // a string's y (mm from the centre line) at `x` mm from the nut: two strings, 22 mm apart at the nut, 38 at the saddles
    let string_y = |s: usize, x: f32| {
        let f = x / 762.0;
        (-11.0 + 22.0 * s as f32) * (1.0 - f) + (-19.0 + 38.0 * s as f32) * f
    };

    // the body: imbuia, a dark brown wood with black streaks, under a clear satin oil/lacquer
    let body = Mask::from_path(&body_path().placed(body_o, k), layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    let imbuia = Surface::new(
        Wood::new(Species::Walnut).seed(21).scale(0.55),
        Coat::Translucent { tint: 0x5a2c12, amount: 0.38 },
    )
    .gloss(Gloss { spec: 0.3, shin: 24.0, env: 0.12, sheen: 0.1, ..Gloss::SATIN })
    .relief(5.0, 3.0);
    paint_surface(layer, &body, &imbuia);

    // the neck: freijo (a golden brown) with an imbuia board, 20 frets, pearl dots; thin
    let nk = Neck {
        nut,
        end: at(540.0, 0.0),
        width_nut: 40.0 * k,
        width_end: 55.0 * k,
        frets: 20,
        scale_length: 762.0 * k,
        neck_wood: Wood::new(Species::Mahogany).seed(33),
        board_wood: Wood::new(Species::Walnut).seed(35),
        inlays: InlayKind::Dots,
        inlay_color: 0xe9e3cf,
        binding: None,
    };
    // the heel: the neck's end inside the body, a thin line of shadow round it
    let heel_tl = b(-6.0, -27.5);
    let heel = Mask::from_path(&Path::rrect(heel_tl.0, heel_tl.1, 40.0 * k, 55.0 * k, 5.0 * k), layer.scale);
    layer.drop_shadow(&heel, 0.5, 0.9, 1.2, 0.4);
    paint_wood(layer, &heel, Wood::new(Species::Mahogany).seed(33), Gloss::SATIN, 1.2);
    neck(layer, &nk);

    // the headstock: freijo with a clear coat, a small angled head
    let head = Mask::from_path(&head_path(&at), layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    paint_surface(layer, &head, &Surface::new(Wood::new(Species::Mahogany).seed(33), Coat::Natural { amber: 0.3 }).relief(2.0, 0.0));
    // the name in plain stroke capitals, along the head
    let name = Logo::block_text("SIODONI", 0.16);
    let lh = 9.0 * k;
    name.draw(layer, at(-136.0, -6.0 - 0.0), lh, 0.0, LogoInk::Paint(0xefe4c8));

    // the two sealed tuners in line on the bass edge (buttons up), the E nearer the nut
    let posts: [P; 2] = [at(-46.0, -14.0), at(-98.0, -12.0)];
    for &post in &posts {
        // a sealed tuner: a chrome bushing on the face, a shaft to a round button on the bass side
        let btn = (post.0, post.1 - 17.0 * k);
        layer.line(post, btn, 2.6, Rgba::alpha(0, 0, 0, 90));
        layer.line(post, btn, 1.8, Rgba::hex(0xb8bbbe));
        let bm = Mask::from_path(&Path::circle(btn.0, btn.1 - 4.0 * k, 8.0 * k), layer.scale);
        layer.drop_shadow(&bm, 0.6, 1.1, 1.4, 0.45);
        metal_with(layer, &bm, Metal::Chrome, 4.0, 1.2, 0.5);
        let bush = Mask::from_path(&Path::circle(post.0, post.1, 5.2 * k), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::Chrome, 2.4, 1.2, 0.2);
        let hole = Mask::from_path(&Path::circle(post.0, post.1, 1.8), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the single pickup, a black soapbar close to the bridge
    pickup(layer, PickupKind::Soapbar, b(300.0, 0.0), 48.0 * k, 66.0 * k, 0x111111);

    // the controls: volume and tone on the lower bout, the output jack on the face by the tail
    knob_top(layer, KnobTop::Barrel(0x16130f), b(318.0, 84.0), 9.5 * k, 20.0);
    knob_top(layer, KnobTop::Barrel(0x16130f), b(362.0, 98.0), 9.5 * k, -40.0);
    jack_plate(layer, b(410.0, 52.0), true, 0.0);
    strap_button(layer, b(448.0, 0.0));
    strap_button(layer, b(-46.0, -84.0));

    // the plain two-saddle bridge plate
    bridge(layer, BridgeKind::BassVintage, (bridge_x, nut.1), 48.0 * k, 2);
    for (i, &(x, y)) in [(bridge_x + 18.0 * k, -19.0 * k), (bridge_x + 18.0 * k, 19.0 * k)].iter().enumerate() {
        screw_head(layer, (x, nut.1 + y * 1.4), 1.7, Metal::Chrome, true, 25.0 + 40.0 * i as f32);
    }

    // the two roundwound strings (E thicker, on top)
    let gauges = [2.6f32, 1.9];
    for s in 0..2 {
        let post = posts[s];
        let nut_pt = at(0.0, -11.0 + 22.0 * s as f32);
        let saddle = (bridge_x - 4.0 * k, nut.1 + string_y(s, 762.0) * k);
        string(layer, post, nut_pt, gauges[s] * 0.8, StringKind::Roundwound(Metal::Nickel), false);
        string(layer, nut_pt, saddle, gauges[s], StringKind::Roundwound(Metal::Nickel), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing fills its card: the body, the headstock and the strings are painted, and nothing reaches past the
    /// card's edges
    #[test]
    fn the_two_string_bass_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(800.0, 180.0), "the body");
        assert!(painted(400.0, 180.0), "the neck");
        assert!(painted(80.0, 175.0), "the headstock");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
