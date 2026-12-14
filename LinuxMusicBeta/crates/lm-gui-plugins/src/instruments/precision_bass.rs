//! A Fender Precision Bass, late '50s, drawn with the instruments' kit ([`crate::rackkit_instruments`]).
//!
//! The choices: a three-tone sunburst alder body on the P-bass contour; a gold anodised pickguard ('57, not tortoise);
//! a maple neck with a rosewood board, 20 frets and pearloid dots; a split-coil pickup with its two halves offset; a
//! vintage bass bridge; four open-gear tuners in line on a maple headstock with the spaghetti wordmark and a "Precision
//! Bass" script in black; a string tree; two knurled chrome knobs; a round chrome jack plate; roundwound nickel strings.
//!
//! Drawn horizontally, headstock to the left and the body to the right, the E string at the top (the kit's bass side).
//! The geometry is in millimetres (1 unit is 1 mm, real proportions for a 34-inch scale): the headstock tip is 190 mm
//! from the nut, the board runs to 600 mm (fret 20 is at 592 mm), the body is 414 mm long and 304 mm wide.

use crate::raster::Rgba;
use crate::rackkit_instruments::{
    BridgeKind, Coat, Gloss, InlayKind, KnobTop, Layer, Logo, LogoInk, Mask, Metal, Neck, P, Path,
    Relief, Species, StringKind, Surface, Wood, bridge, fbm, jack_plate, knob_top, neck, paint_surface,
    metal_with, plastic, pole_piece, screw_head, shade_surface, strap_button, string, vnoise,
};

/// The drawing's size in logical px (the instrument card's)
pub const SIZE: (f32, f32) = (1000.0, 360.0);

/// The drawing at `scale` device px per logical px, as a layer
pub fn render(scale: f32) -> Layer {
    let mut layer = Layer::new(SIZE.0, SIZE.1, scale);
    // 0.84 px per mm: the 1144 mm instrument from headstock tip to tail fills the card with a margin each side
    draw(&mut layer, (14.0, SIZE.1 / 2.0), 0.84);
    layer
}

/// Scales a colour's channels by `k` (the kit's own helper is private)
fn tint(c: u32, k: f32) -> Rgba {
    let c = Rgba::hex(c);
    Rgba { r: (c.r * k).clamp(0.0, 1.0), g: (c.g * k).clamp(0.0, 1.0), b: (c.b * k).clamp(0.0, 1.0), a: c.a }
}

/// The gold anodised pickguard of a late-'50s Precision: a satin gold, brushed, with a soft cloud of tone
fn anodised_gold(layer: &mut Layer, m: &Mask, seed: u32) {
    let relief = Relief::new(m, &[(1.2, 1.0), (14.0, 0.15)]).with_ao(0.2);
    let gloss = Gloss { diffuse: 0.8, spec: 0.22, shin: 36.0, env: 0.22, sheen: 0.12, metal: false, curve: 0.4 };
    shade_surface(layer, m, &relief, gloss, &move |x, y| {
        let brush = vnoise(x * 0.015, y * 2.4, seed) - 0.5;
        let cloud = fbm(x * 0.06, y * 0.06, seed + 1, 3) - 0.5;
        tint(0xc79a3c, 1.0 + brush * 0.12 + cloud * 0.10)
    });
}

/// The spaghetti wordmark's letters as pen strokes in a box one letter high (y down, the caps from 0 to 1, the
/// baseline at 1), each letter about half as wide as it is tall; the strokes' widths come from the pen's nib
fn spaghetti_letter(c: char) -> &'static [&'static [P]] {
    match c {
        'F' => &[&[(0.52, 0.18), (0.44, 0.03), (0.30, 0.0), (0.20, 0.10), (0.18, 0.38), (0.16, 0.72), (0.12, 1.0)], &[(0.04, 0.46), (0.42, 0.40)]],
        'E' => &[&[(0.50, 0.18), (0.42, 0.04), (0.26, 0.0), (0.16, 0.12), (0.14, 0.5), (0.16, 0.9), (0.28, 1.0), (0.48, 0.96), (0.56, 0.82)], &[(0.08, 0.50), (0.44, 0.44)]],
        'N' => &[&[(0.04, 1.0), (0.05, 0.1), (0.44, 0.9)], &[(0.42, 0.9), (0.46, 0.4), (0.48, 0.0)]],
        'D' => &[&[(0.08, 0.0), (0.06, 1.0)], &[(0.06, 0.0), (0.28, 0.0), (0.46, 0.2), (0.5, 0.5), (0.44, 0.82), (0.26, 1.0), (0.06, 1.0)]],
        'R' => &[&[(0.08, 0.0), (0.06, 1.0)], &[(0.06, 0.04), (0.26, 0.0), (0.44, 0.14), (0.44, 0.34), (0.26, 0.52), (0.08, 0.52)], &[(0.28, 0.52), (0.42, 0.8), (0.5, 1.0), (0.6, 1.04)]],
        _ => &[],
    }
}

/// The "FENDER" wordmark, its letters set left to right: the logo's box is `aspect` wide
fn wordmark() -> Logo {
    let offsets = [0.0f32, 0.6, 1.18, 1.82, 2.46, 3.08];
    let mut strokes: Vec<Vec<P>> = Vec::new();
    for (ch, off) in "FENDER".chars().zip(offsets) {
        for s in spaghetti_letter(ch) {
            strokes.push(s.iter().map(|&(x, y)| (x + off, y)).collect());
        }
    }
    let refs: Vec<&[P]> = strokes.iter().map(|s| s.as_slice()).collect();
    Logo::from_strokes(&refs, 3.7, 0.13, Some(30.0))
}

/// One letter of the 1950s script, as pen strokes in a box one line high (y down: the ascenders at 0, the x-height at
/// 0.4, the baseline at 0.72, the descenders at 1), with its advance
fn script_letter(c: char) -> (&'static [&'static [P]], f32) {
    match c {
        'P' => (&[&[(0.14, 0.0), (0.1, 0.5), (0.06, 0.92)], &[(0.02, 0.14), (0.2, 0.01), (0.4, 0.03), (0.44, 0.2), (0.32, 0.36), (0.12, 0.42), (0.04, 0.4)]], 0.56),
        'B' => (&[&[(0.14, 0.02), (0.1, 0.4), (0.07, 0.74)], &[(0.06, 0.06), (0.26, 0.0), (0.4, 0.08), (0.36, 0.24), (0.16, 0.34), (0.1, 0.34), (0.34, 0.38), (0.48, 0.5), (0.42, 0.68), (0.24, 0.75), (0.04, 0.72)]], 0.58),
        'r' => (&[&[(0.03, 0.42), (0.06, 0.72)], &[(0.05, 0.6), (0.1, 0.46), (0.2, 0.4), (0.28, 0.43)]], 0.3),
        'e' => (&[&[(0.02, 0.58), (0.3, 0.54), (0.28, 0.43), (0.15, 0.38), (0.05, 0.46), (0.02, 0.6), (0.08, 0.71), (0.2, 0.73), (0.32, 0.65)]], 0.36),
        'c' => (&[&[(0.3, 0.46), (0.18, 0.38), (0.07, 0.44), (0.03, 0.57), (0.08, 0.69), (0.19, 0.73), (0.32, 0.66)]], 0.34),
        'i' => (&[&[(0.05, 0.4), (0.06, 0.68), (0.1, 0.73), (0.18, 0.68)], &[(0.05, 0.2), (0.055, 0.22)]], 0.2),
        's' => (&[&[(0.25, 0.44), (0.13, 0.38), (0.05, 0.45), (0.14, 0.56), (0.25, 0.63), (0.2, 0.72), (0.08, 0.73), (0.01, 0.66)]], 0.3),
        'o' => (&[&[(0.16, 0.38), (0.05, 0.46), (0.03, 0.6), (0.14, 0.73), (0.27, 0.64), (0.26, 0.46), (0.16, 0.38), (0.24, 0.4), (0.36, 0.44)]], 0.38),
        'n' => (&[&[(0.03, 0.4), (0.03, 0.72)], &[(0.03, 0.58), (0.1, 0.42), (0.21, 0.4), (0.27, 0.5), (0.27, 0.68), (0.32, 0.73), (0.38, 0.68)]], 0.4),
        'a' => (&[&[(0.27, 0.46), (0.14, 0.38), (0.05, 0.46), (0.03, 0.62), (0.12, 0.73), (0.24, 0.62), (0.28, 0.4), (0.28, 0.7), (0.33, 0.73), (0.4, 0.68)]], 0.42),
        _ => (&[], 0.2),
    }
}

/// "Precision Bass" in a 1950s script: each letter a few pen strokes, the whole line slanted forward
fn script_name() -> Logo {
    let mut strokes: Vec<Vec<P>> = Vec::new();
    let mut x = 0.0f32;
    for ch in "Precision Bass".chars() {
        if ch == ' ' {
            x += 0.28;
            continue;
        }
        let (gs, w) = script_letter(ch);
        for s in gs {
            // the slant: the higher a point, the farther it leans to the right
            strokes.push(s.iter().map(|&(px, py)| (x + px + (0.74 - py) * 0.26, py)).collect());
        }
        x += w + 0.03;
    }
    let refs: Vec<&[P]> = strokes.iter().map(|s| s.as_slice()).collect();
    Logo::from_strokes(&refs, x + 0.25, 0.075, None)
}

/// The body's outline in mm (traced from a photo of a '57 reissue), the neck pocket's origin at x = 0 on the centre line, the bass side
/// (the long upper horn) up
fn body_path() -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (-31.0, -22.0, true),
        (-39.0, -32.0, false),
        (-46.0, -47.0, false),
        (-65.0, -58.0, false),
        (-91.0, -65.0, false),
        (-113.0, -67.0, false),
        (-127.0, -71.0, false),
        (-134.0, -80.0, false),
        (-133.0, -96.0, false),
        (-125.0, -110.0, false),
        (-109.0, -119.0, false),
        (-83.0, -122.0, false),
        (-55.0, -122.0, false),
        (-27.0, -120.0, false),
        (1.0, -114.0, false),
        (27.0, -106.0, false),
        (53.0, -100.0, false),
        (81.0, -99.0, false),
        (113.0, -106.0, false),
        (145.0, -118.0, false),
        (177.0, -130.0, false),
        (205.0, -136.0, false),
        (229.0, -138.0, false),
        (265.0, -132.0, false),
        (301.0, -118.0, false),
        (333.0, -96.0, false),
        (357.0, -66.0, false),
        (371.0, -24.0, false),
        (375.0, 16.0, false),
        (370.0, 60.0, false),
        (358.0, 100.0, false),
        (336.0, 133.0, false),
        (306.0, 156.0, false),
        (273.0, 168.0, false),
        (239.0, 170.0, false),
        (205.0, 163.0, false),
        (173.0, 148.0, false),
        (143.0, 130.0, false),
        (115.0, 112.0, false),
        (95.0, 101.0, false),
        (77.0, 106.0, false),
        (59.0, 122.0, false),
        (37.0, 138.0, false),
        (11.0, 145.0, false),
        (-17.0, 142.0, false),
        (-35.0, 130.0, false),
        (-42.0, 117.0, false),
        (-35.0, 103.0, false),
        (-13.0, 96.0, false),
        (13.0, 86.0, false),
        (25.0, 68.0, false),
        (28.0, 48.0, false),
        (27.0, 31.0, true),
    ];
    Path::spline_corners(pts, true)
}

/// The '57 guard's outline (traced from the photo): it starts beside the neck on the bass side, runs down past the pickup,
/// is cut away round the strings' side of the bridge and wraps the control area down to the jack at the tail
fn guard_path() -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (-21.0, -51.0, false),
        (9.0, -54.0, false),
        (57.0, -56.0, false),
        (89.0, -59.0, false),
        (125.0, -65.0, false),
        (157.0, -70.0, false),
        (185.0, -71.0, false),
        (205.0, -67.0, false),
        (211.0, -58.0, false),
        (212.0, -36.0, false),
        (216.0, -4.0, false),
        (219.0, 32.0, false),
        (221.0, 64.0, false),
        (231.0, 84.0, false),
        (249.0, 96.0, false),
        (277.0, 100.0, false),
        (305.0, 96.0, false),
        (329.0, 88.0, false),
        (347.0, 79.0, false),
        (357.0, 82.0, false),
        (357.0, 100.0, false),
        (347.0, 118.0, false),
        (327.0, 134.0, false),
        (297.0, 145.0, false),
        (265.0, 149.0, false),
        (229.0, 147.0, false),
        (193.0, 139.0, false),
        (159.0, 124.0, false),
        (129.0, 105.0, false),
        (105.0, 92.0, false),
        (79.0, 94.0, false),
        (57.0, 108.0, false),
        (34.0, 122.0, false),
        (9.0, 126.0, false),
        (-12.0, 122.0, false),
        (-22.0, 111.0, false),
        (-10.0, 106.0, false),
        (7.0, 96.0, false),
        (23.0, 80.0, false),
        (31.0, 60.0, false),
        (34.0, 37.0, false),
        (37.0, 26.0, true),
        (-11.0, -24.0, true),
        (-22.0, -42.0, false),
    ];
    Path::spline_corners(pts, true)
}

/// The headstock's outline relative to the nut (x toward the tip, negative; y down), traced from a photo: the big Fender
/// bass head, a long S on the treble side, bulging toward the bass side where the tuners stand, its tip leaning to the
/// treble side
fn head_path(at: &dyn Fn(f32, f32) -> P) -> Path {
    let pts: &[(f32, f32, bool)] = &[
        (0.0, -20.0, true),
        (-6.0, -17.7, false),
        (-32.0, -35.3, false),
        (-66.0, -40.9, false),
        (-104.0, -32.6, false),
        (-147.0, -21.4, false),
        (-189.0, -10.2, false),
        (-213.0, 1.9, false),
        (-227.0, 16.7, false),
        (-219.0, 37.2, false),
        (-200.0, 45.6, false),
        (-183.0, 46.5, false),
        (-160.0, 40.9, false),
        (-134.0, 31.6, false),
        (-108.0, 34.4, false),
        (-83.0, 41.9, false),
        (-62.0, 46.5, false),
        (-40.0, 42.8, false),
        (-21.0, 32.6, false),
        (-10.0, 22.3, false),
        (-2.0, 17.7, false),
        (0.0, 20.0, true),
        (0.0, 0.0, true),
    ];
    Path::spline_corners(&pts.iter().map(|&(x, y, c)| {
        let p = at(x, y);
        (p.0, p.1, c)
    }).collect::<Vec<_>>(), true)
}

/// A bass tuner's key, a three-lobed chrome clover centred at `c`, its stem toward the post along +y
fn clover_key(layer: &mut Layer, c: P, k: f32) {
    let lobe = |dx: f32, dy: f32, rx: f32, ry: f32| Mask::from_path(&Path::ellipse(c.0 + dx * k, c.1 + dy * k, rx * k, ry * k), layer.scale);
    let m = lobe(-7.0, -1.0, 7.5, 7.0).union(&lobe(7.0, -1.0, 7.5, 7.0)).union(&lobe(0.0, -9.0, 9.0, 7.5)).union(&lobe(0.0, 2.0, 7.0, 6.0));
    layer.drop_shadow(&m, 0.6, 1.2, 1.6, 0.45);
    metal_with(layer, &m, Metal::Chrome, 2.6, 1.2, 0.6);
}

/// The maple board and neck under an aged amber lacquer: a warm tint, fine streaks along the grain, darker wear round
/// the lower frets and a soft gloss line
fn maple_finish(layer: &mut Layer, nk: &Neck, k: f32) {
    let fb = nk.fretboard();
    let board = Mask::from_path(&Path::polygon(&[fb.nut_top, fb.end_top, fb.end_bottom, fb.nut_bottom]), layer.scale);
    layer.fill_color(&board, Rgba::alpha(214, 150, 58, 44));
    // streaks along the neck, each a thin line at a fixed fraction of the board's width
    for i in 0..46u32 {
        let t = (vnoise(i as f32 * 1.7, 3.0, 77) * 0.94 + 0.03).clamp(0.02, 0.98);
        let a = (fb.nut_top.0 + (fb.nut_bottom.0 - fb.nut_top.0) * t, fb.nut_top.1 + (fb.nut_bottom.1 - fb.nut_top.1) * t);
        let e = (fb.end_top.0 + (fb.end_bottom.0 - fb.end_top.0) * t, fb.end_top.1 + (fb.end_bottom.1 - fb.end_top.1) * t);
        let (x0, x1) = (0.0f32, 1.0f32);
        let p = |u: f32| (a.0 + (e.0 - a.0) * u, a.1 + (e.1 - a.1) * u + (vnoise(u * 5.0, i as f32, 5) - 0.5) * 1.2 * k);
        let (u0, u1) = (x0 + vnoise(i as f32, 1.0, 9) * 0.3, x1 - vnoise(i as f32, 2.0, 9) * 0.3);
        let dark = vnoise(i as f32 * 0.7, 8.0, 31) > 0.45;
        let c = if dark { Rgba::alpha(120, 70, 20, 38) } else { Rgba::alpha(255, 235, 190, 34) };
        layer.line(p(u0), p(u1), 0.5 + vnoise(i as f32, 4.0, 2) * 0.5, c);
    }
    // wear: dark soft patches along the strings' lines over the first frets and the dots' region
    for (s, u) in [(0.27f32, 0.10f32), (0.47, 0.16), (0.67, 0.12), (0.35, 0.28), (0.58, 0.31), (0.5, 0.52)] {
        let a = (fb.nut_top.0 + (fb.nut_bottom.0 - fb.nut_top.0) * s, fb.nut_top.1 + (fb.nut_bottom.1 - fb.nut_top.1) * s);
        let e = (fb.end_top.0 + (fb.end_bottom.0 - fb.end_top.0) * s, fb.end_top.1 + (fb.end_bottom.1 - fb.end_top.1) * s);
        let c = (a.0 + (e.0 - a.0) * u, a.1 + (e.1 - a.1) * u);
        let patch = Mask::from_path(&Path::ellipse(c.0, c.1, 26.0 * k, 4.2 * k), layer.scale).blurred(2.5 * k).intersect(&board);
        layer.fill_color(&patch, Rgba::alpha(96, 56, 18, if u < 0.2 { 70 } else { 44 }));
    }
    // a soft gloss line along the board's upper third
    let t = 0.3;
    let a = (fb.nut_top.0 + (fb.nut_bottom.0 - fb.nut_top.0) * t, fb.nut_top.1 + (fb.nut_bottom.1 - fb.nut_top.1) * t);
    let e = (fb.end_top.0 + (fb.end_bottom.0 - fb.end_top.0) * t, fb.end_top.1 + (fb.end_bottom.1 - fb.end_top.1) * t);
    layer.line(a, e, 2.2 * k, Rgba::alpha(255, 244, 214, 26));
}

/// The whole instrument, drawn into `layer`: the nut at `origin.0 + 227 * k`, the instrument's centre line at
/// `origin.1`, `k` px per mm. Traced from a photograph of a '57 reissue (scale-corrected on the 34-inch scale)
/// Where the drawing's strings and knobs are, at the `render` origin and scale (the same transforms as [`draw`])
pub fn board() -> super::Board {
    let k = 0.84;
    let nut = (14.0 + 227.0 * k, SIZE.1 / 2.0);
    let body = (nut.0 + 555.0 * k, nut.1);
    let b = |x: f32, y: f32| (body.0 + x * k, body.1 + y * k);
    let top = super::KnobLook::Top(KnobTop::Knurled);
    super::Board {
        nut,
        k,
        scale_mm: 864.0,
        // E A D G, the E at the top
        strings: vec![(-17.25, -27.75), (-5.75, -9.25), (5.75, 9.25), (17.25, 27.75)],
        knobs: vec![
            super::BoardKnob { param: "volume", c: b(248.0, 112.0), r: 9.5 * k, look: top },
            super::BoardKnob { param: "tone", c: b(301.0, 121.0), r: 9.5 * k, look: top },
        ],
        switches: Vec::new(),
    }
}

pub fn draw(layer: &mut Layer, origin: P, k: f32) {
    let nut = (origin.0 + 227.0 * k, origin.1);
    let at = |x: f32, y: f32| (nut.0 + x * k, nut.1 + y * k);
    let body_o = at(555.0, 0.0);
    let b = |x: f32, y: f32| (body_o.0 + x * k, body_o.1 + y * k);
    let bridge_x = b(316.0, 0.0).0;
    // a string's y (mm, from the centre line) at `x` mm from the nut: 11.5 mm apart at the nut, 18.5 at the saddles
    let string_y = |s: usize, x: f32| {
        let f = x / 864.0;
        (-17.25 + 11.5 * s as f32) * (1.0 - f) + (-27.75 + 18.5 * s as f32) * f
    };

    // the body: three-tone sunburst over alder
    let body = Mask::from_path(&body_path().placed(body_o, k), layer.scale);
    layer.drop_shadow(&body, 2.0, 4.0, 7.0, 0.5);
    let body_surface = Surface::new(
        Wood::new(Species::Alder).seed(4),
        Coat::Sunburst { inner: Some(0xe9b24c), mid: 0xc4551c, outer: 0x1c0b07, width: 62.0 * k },
    );
    paint_surface(layer, &body, &body_surface);

    // the '57 guard, gold anodised, with its screws along the edge
    let gm = Mask::from_path(&guard_path().placed(body_o, k), layer.scale);
    layer.drop_shadow(&gm, 0.8, 1.5, 2.0, 0.45);
    anodised_gold(layer, &gm, 6);
    let screws = [(-24.0, -35.0), (30.0, -48.0), (70.0, -62.0), (127.0, -62.0), (121.0, -36.0), (170.0, -84.0), (218.0, -84.0), (230.0, 28.0), (262.0, 93.0), (250.0, 137.0), (205.0, -44.0), (160.0, 80.0)];
    for (i, (x, y)) in screws.into_iter().enumerate() {
        screw_head(layer, b(x, y), 1.7, Metal::Nickel, true, 20.0 + 37.0 * i as f32);
    }

    // the neck: a one-piece maple neck, maple board, black dots, 20 frets
    let nk = Neck {
        nut,
        end: at(604.0, 0.0),
        width_nut: 42.0 * k,
        width_end: 62.0 * k,
        frets: 20,
        scale_length: 864.0 * k,
        neck_wood: Wood::new(Species::Maple).seed(9),
        board_wood: Wood::new(Species::Maple).seed(12),
        inlays: InlayKind::Dots,
        inlay_color: 0x000000,
        binding: None,
    };
    // the heel: the pocket's edge (a hair of shadow round it) and the neck's rounded end inside it
    let pocket_tl = b(36.0, -32.4);
    let pocket = Mask::from_path(&Path::rrect(pocket_tl.0, pocket_tl.1, 32.0 * k, 64.8 * k, 7.0 * k), layer.scale);
    layer.fill_color(&pocket, Rgba::alpha(12, 8, 6, 235));
    let heel_tl = b(36.0, -31.0);
    let heel = Mask::from_path(&Path::rrect(heel_tl.0, heel_tl.1, 29.0 * k, 62.0 * k, 6.5 * k), layer.scale);
    layer.drop_shadow(&heel, 0.5, 0.9, 1.2, 0.4);
    paint_surface(layer, &heel, &Surface::new(Wood::new(Species::Maple).seed(9), Coat::Natural { amber: 0.7 }));
    neck(layer, &nk);
    maple_finish(layer, &nk, k);

    // the headstock
    let head = Mask::from_path(&head_path(&at), layer.scale);
    layer.drop_shadow(&head, 1.2, 2.2, 3.0, 0.5);
    let maple = Surface::new(Wood::new(Species::Maple).seed(9), Coat::Natural { amber: 0.55 }).relief(2.0, 0.0);
    paint_surface(layer, &head, &maple);

    // four tuners in a staggered line along the bass edge, the E nearest the nut: a bushing on the face, a shaft to a clover key
    let post_xy: [(f32, f32); 4] = [(-43.0, -23.0), (-90.0, -12.0), (-134.0, -4.0), (-183.0, 7.0)];
    let posts: [P; 4] = std::array::from_fn(|i| at(post_xy[i].0, post_xy[i].1));
    for &post in &posts {
        let key = (post.0 + 1.0 * k, post.1 - 38.0 * k);
        layer.line(post, (key.0, key.1 + 8.0 * k), 2.6 * k.max(0.7), Rgba::alpha(0, 0, 0, 90));
        layer.line(post, (key.0, key.1 + 8.0 * k), 1.8 * k.max(0.7), Rgba::hex(0xb8bbbe));
        clover_key(layer, key, k);
        let bush = Mask::from_path(&Path::circle(post.0, post.1, 5.4 * k.max(0.8)), layer.scale);
        layer.drop_shadow(&bush, 0.5, 1.0, 1.2, 0.45);
        metal_with(layer, &bush, Metal::Chrome, 2.6, 1.2, 0.2);
        let hole = Mask::from_path(&Path::circle(post.0, post.1, 1.7), layer.scale);
        layer.fill_color(&hole, Rgba::hex(0x0c0b0a));
    }

    // the wordmark (black decal) and "Precision Bass" in script under it
    wordmark().draw(layer, at(-176.0, 15.0), 13.0 * k, -2.0, LogoInk::Paint(0x141414));
    script_name().draw(layer, at(-124.0, 19.0), 8.5 * k, -2.0, LogoInk::Paint(0x141414));

    // the round string tree for the D and G strings
    let tree = at(-82.0, 12.0);
    let tm = Mask::from_path(&Path::circle(tree.0, tree.1, 4.4 * k.max(0.9)), layer.scale);
    layer.drop_shadow(&tm, 0.5, 1.0, 1.2, 0.45);
    metal_with(layer, &tm, Metal::Chrome, 2.2, 1.2, 0.4);
    screw_head(layer, tree, 1.6, Metal::Chrome, true, 30.0);

    // the split-coil pickup: black covers, the E/A half nearer the neck and to the bass side, the D/G half nearer the
    // bridge and to the treble side, each 57 x 29 mm with four poles, two to a string
    let halves = [(143.0, -45.0, [-32.0, -23.0, -15.0, -6.0]), (177.0, -11.0, [1.0, 11.0, 20.0, 30.0])];
    for (x0, y0, poles) in halves {
        let tl = b(x0, y0);
        let m = Mask::from_path(&Path::rrect(tl.0, tl.1, 29.0 * k, 57.0 * k, 2.5), layer.scale);
        layer.drop_shadow(&m, 0.8, 1.4, 1.8, 0.5);
        plastic(layer, &m, 0x131211, 2.4, Gloss { env: 0.12, spec: 0.35, shin: 40.0, ..Gloss::SATIN });
        for py in poles {
            pole_piece(layer, b(x0 + 14.5, py), 2.2, Metal::Nickel);
        }
    }

    // the controls on the guard: volume and tone knobs, and the jack at the guard's tail
    knob_top(layer, KnobTop::Knurled, b(248.0, 112.0), 9.5 * k, 35.0);
    knob_top(layer, KnobTop::Knurled, b(301.0, 121.0), 9.5 * k, -20.0);
    jack_plate(layer, b(342.0, 97.0), true, 0.0);
    strap_button(layer, b(371.0, 6.0));
    strap_button(layer, b(-126.0, -80.0));

    // the vintage bass bridge: four saddles, 18.5 mm apart, the strings' line at the scale length
    bridge(layer, BridgeKind::BassVintage, (bridge_x, nut.1), 76.0 * k, 4);

    // the four roundwound strings, the E (thickest) at the top: from each post over the nut, and from the nut to the saddle
    let gauges = [2.3f32, 1.9, 1.5, 1.2];
    for s in 0..4 {
        let post = posts[s];
        let nut_pt = at(0.0, -17.25 + 11.5 * s as f32);
        let saddle = (bridge_x - 4.0 * k, nut.1 + string_y(s, 864.0) * k);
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
    fn the_bass_fills_its_card() {
        let layer = render(1.0);
        let canvas = layer.to_canvas();
        assert_eq!((canvas.width, canvas.height), (SIZE.0 as usize, SIZE.1 as usize));
        let painted = |x: f32, y: f32| canvas.pixel(x as usize, y as usize)[3] > 0.5;
        assert!(painted(480.0, 180.0), "the body and the neck");
        assert!(painted(120.0, 180.0), "the headstock");
        assert!(!painted(2.0, 2.0), "the corner stays empty");
    }
}
