//! A MOCKUP of the face of the native ZynAddSubFX instrument (docs/zyn-port-plan.md, Z5), for approval: not wired to
//! the plugin. A hardware-synthesizer panel in orange: the simple face (preset browser, eight macros, volume, pan,
//! "EDITAR") and the editor (ADD tab; PAD tab with a build in progress). Pictures at 2x in `$LM_ZYN_DIR`
//! (else ~/Desktop/zyn-mockup): `zyn-1-simples.png`, `zyn-2-editor-add.png`, `zyn-3-editor-pad.png`.

use lm_gui_plugins::rackkit::{KnobKind, RackKnob, draw_knob, gradient_rect};
use lm_gui_plugins::raster::{Canvas, Cap, Paint, Rgba};
use ttf_parser::{Face, OutlineBuilder};

const S: f32 = 2.0;

// the signature colour and its relatives
const ORANGE: u32 = 0xe4580e;
const ORANGE_HI: u32 = 0xf06a1c;
const ORANGE_LO: u32 = 0xc84a08;
const WHITE: u32 = 0xfdf6ee;
const BLACK: u32 = 0x121314;
// the OLED display
const OLED: u32 = 0x07090a;
const OTEXT: u32 = 0xfff0dc;
const OORANGE: u32 = 0xff7a1c;
const ODIM: u32 = 0x9a6a44;
const OGRID: u32 = 0x2a1d14;

// ---- text with a real font (accents) -------------------------------------------------------------------------

#[derive(Default)]
struct Outline {
    contours: Vec<Vec<(f32, f32)>>,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(vec![(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        if let Some(c) = self.contours.last_mut() {
            c.push((x, y));
        }
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if let Some(c) = self.contours.last_mut() {
            let (x0, y0) = *c.last().unwrap_or(&(x, y));
            for k in 1..=8 {
                let t = k as f32 / 8.0;
                let u = 1.0 - t;
                c.push((u * u * x0 + 2.0 * u * t * x1 + t * t * x, u * u * y0 + 2.0 * u * t * y1 + t * t * y));
            }
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if let Some(c) = self.contours.last_mut() {
            let (x0, y0) = *c.last().unwrap_or(&(x, y));
            for k in 1..=10 {
                let t = k as f32 / 10.0;
                let u = 1.0 - t;
                c.push((
                    u * u * u * x0 + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x,
                    u * u * u * y0 + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y,
                ));
            }
        }
    }
    fn close(&mut self) {}
}

fn winding(cs: &[Vec<(f32, f32)>], px: f32, py: f32) -> i32 {
    let mut w = 0;
    for c in cs {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if a.1 <= py && b.1 > py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) > 0.0 {
                w += 1;
            } else if b.1 <= py && a.1 > py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) < 0.0 {
                w -= 1;
            }
        }
    }
    w
}


#[derive(Clone, Copy, PartialEq)]
enum Al {
    L,
    C,
    R,
}

fn advance(face: &Face, ch: char, scale: f32) -> f32 {
    face.glyph_index(ch).and_then(|g| face.glyph_hor_advance(g)).map_or(0.0, f32::from) * scale
}

fn text_w(face: &Face, s: &str, px: f32, track: f32) -> f32 {
    let sc = px / f32::from(face.units_per_em());
    s.chars().map(|c| advance(face, c, sc) + track).sum::<f32>() - track
}

#[allow(clippy::too_many_arguments)]
fn text(c: &mut Canvas, face: &Face, x: f32, baseline: f32, px: f32, s: &str, color: u32, al: Al, track: f32) {
    let sc = px / f32::from(face.units_per_em());
    let total = text_w(face, s, px, track);
    let mut pen = match al {
        Al::L => x,
        Al::C => x - total / 2.0,
        Al::R => x - total,
    };
    let col = Rgba::hex(color);
    let sx = c.scale;
    for ch in s.chars() {
        let a = advance(face, ch, sc);
        if let Some(g) = face.glyph_index(ch) {
            let mut o = Outline::default();
            if face.outline_glyph(g, &mut o).is_some() {
                let cs: Vec<Vec<(f32, f32)>> = o
                    .contours
                    .iter()
                    .map(|k| k.iter().map(|&(gx, gy)| ((pen + gx * sc) * sx, (baseline - gy * sc) * sx)).collect())
                    .collect();
                let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                for k in &cs {
                    for &(a, b) in k {
                        (x0, x1, y0, y1) = (x0.min(a), x1.max(a), y0.min(b), y1.max(b));
                    }
                }
                for yy in y0.floor() as i32..=y1.ceil() as i32 {
                    for xx in x0.floor() as i32..=x1.ceil() as i32 {
                        let mut hit = 0;
                        for sy in 0..4 {
                            for sx2 in 0..4 {
                                let (fx, fy) = (xx as f32 + (sx2 as f32 + 0.5) / 4.0, yy as f32 + (sy as f32 + 0.5) / 4.0);
                                if winding(&cs, fx, fy) != 0 {
                                    hit += 1;
                                }
                            }
                        }
                        if hit > 0 && xx >= 0 && yy >= 0 {
                            c.fill_rect(xx as f32 / sx, yy as f32 / sx, 1.0 / sx, 1.0 / sx, Rgba { a: hit as f32 / 16.0, ..col });
                        }
                    }
                }
            }
        }
        pen += a + track;
    }
}

/// Splits a label into at most two lines near its middle when it is wider than `max`
fn wrap(face: &Face, s: &str, px: f32, max: f32) -> Vec<String> {
    if text_w(face, s, px, 0.0) <= max {
        return vec![s.to_string()];
    }
    let words: Vec<&str> = s.split(' ').collect();
    let mut best = (f32::MAX, 1);
    for i in 1..words.len() {
        let (a, b) = (words[..i].join(" "), words[i..].join(" "));
        let w = text_w(face, &a, px, 0.0).max(text_w(face, &b, px, 0.0));
        if w < best.0 {
            best = (w, i);
        }
    }
    vec![words[..best.1].join(" "), words[best.1..].join(" ")]
}

// ---- drawing helpers -------------------------------------------------------------------------------------------

fn rgba(c: u32, a: f32) -> Rgba {
    Rgba { a, ..Rgba::hex(c) }
}

fn solid(c: u32) -> Paint {
    Paint::Solid(Rgba::hex(c))
}

fn lin(y0: f32, y1: f32, stops: &[(f32, u32)]) -> Paint {
    Paint::Linear { x0: 0.0, y0, x1: 0.0, y1, stops: stops.iter().map(|&(t, c)| (t, Rgba::hex(c))).collect() }
}

struct Fonts<'a> {
    reg: Face<'a>,
    bold: Face<'a>,
    narrow: Face<'a>,
    din: Face<'a>,
}

fn screw(c: &mut Canvas, x: f32, y: f32) {
    c.fill_circle(x, y + 1.0, 6.0, &solid(ORANGE_LO));
    c.fill_circle(x, y, 5.5, &Paint::Radial { cx: x - 1.5, cy: y - 2.0, radius: 8.0, stops: vec![(0.0, Rgba::hex(0xd9dce0)), (1.0, Rgba::hex(0x5c6068))] });
    c.line((x - 3.2, y + 1.6), (x + 3.2, y - 1.6), 1.3, Cap::Round, &solid(0x2a2c30));
}

/// The painted chassis with its black end cheeks, vents and screws
fn chassis(c: &mut Canvas, w: f32, h: f32) {
    gradient_rect(c, 0.0, 0.0, w, h, Rgba::hex(0x0b0c0d), Rgba::hex(0x0b0c0d));
    let cw = 30.0;
    c.fill_rrect(cw - 6.0, 0.0, w - 2.0 * cw + 12.0, h, 10.0, &lin(0.0, h, &[(0.0, ORANGE_HI), (0.5, ORANGE), (1.0, ORANGE_LO)]));
    // fine horizontal grain of the paint
    let mut y = 2.0;
    while y < h {
        c.fill_rect(cw, y, w - 2.0 * cw, 0.5, rgba(0xffffff, 0.025));
        y += 3.0;
    }
    // top bevel highlight and bottom shade
    c.fill_rect(cw, 0.0, w - 2.0 * cw, 1.5, rgba(0xffffff, 0.35));
    c.fill_rect(cw, h - 2.0, w - 2.0 * cw, 2.0, rgba(0x000000, 0.25));
    // the cheeks: black, with vents
    for x in [0.0, w - cw] {
        c.fill_rect(x, 0.0, cw, h, Rgba::hex(0x17181a));
        c.fill_rect(x + if x == 0.0 { cw - 1.5 } else { 0.0 }, 0.0, 1.5, h, rgba(0xffffff, 0.08));
        c.fill_rect(x + 4.0, 0.0, 6.0, h, rgba(0xffffff, 0.04));
        let mut vy = h * 0.5 - 70.0;
        for _ in 0..12 {
            c.fill_rrect(x + 8.0, vy, cw - 16.0, 4.0, 2.0, &solid(0x050506));
            c.fill_rrect(x + 8.0, vy + 4.0, cw - 16.0, 1.0, 0.5, &solid(0x34363a));
            vy += 12.0;
        }
    }
    for (sx, sy) in [(cw + 14.0, 14.0), (w - cw - 14.0, 14.0), (cw + 14.0, h - 14.0), (w - cw - 14.0, h - 14.0)] {
        screw(c, sx, sy);
    }
}

/// Silkscreen text (white on the chassis)
#[allow(clippy::too_many_arguments)]
fn silk(c: &mut Canvas, face: &Face, x: f32, y: f32, px: f32, s: &str, al: Al, track: f32) {
    text(c, face, x, y, px, s, WHITE, al, track);
}

/// A group bracket: a thin white outline broken by its title
fn group(c: &mut Canvas, f: &Fonts, x: f32, y: f32, w: f32, h: f32, title: &str) {
    let lw = text_w(&f.bold, title, 9.5, 1.6);
    let a = rgba(WHITE, 0.8);
    let p = Paint::Solid(a);
    let (r, b) = (x + w, y + h);
    c.line((x + 8.0, y), (x + 3.0, y), 1.1, Cap::Round, &p);
    c.line((x + 3.0, y), (x, y + 3.0), 1.1, Cap::Round, &p);
    c.line((x, y + 3.0), (x, b - 3.0), 1.1, Cap::Round, &p);
    c.line((x, b - 3.0), (x + 3.0, b), 1.1, Cap::Round, &p);
    c.line((x + 3.0, b), (r - 3.0, b), 1.1, Cap::Round, &p);
    c.line((r - 3.0, b), (r, b - 3.0), 1.1, Cap::Round, &p);
    c.line((r, b - 3.0), (r, y + 3.0), 1.1, Cap::Round, &p);
    c.line((r, y + 3.0), (r - 3.0, y), 1.1, Cap::Round, &p);
    c.line((r - 3.0, y), (x + 8.0 + 8.0 + lw + 8.0, y), 1.1, Cap::Round, &p);
    text(c, &f.bold, x + 16.0, y + 3.4, 9.5, title, WHITE, Al::L, 1.6);
}

/// A knob with its silkscreened scale of dots. `value` 0..1
fn knob(c: &mut Canvas, cx: f32, cy: f32, d: u8, value: f32) {
    let r = f32::from(d) / 2.0 + 7.0;
    for i in 0..=10 {
        let a = (-135.0 + 27.0 * i as f32).to_radians();
        let (sx, sy) = (a.sin(), -a.cos());
        let major = i == 0 || i == 5 || i == 10;
        let (r0, r1) = if major { (r - 1.0, r + 4.5) } else { (r, r + 2.8) };
        c.line((cx + sx * r0, cy + sy * r0), (cx + sx * r1, cy + sy * r1), if major { 1.5 } else { 1.1 }, Cap::Round, &Paint::Solid(rgba(WHITE, 0.95)));
    }
    let k = RackKnob::new(KnobKind::Ribbed, d, 0x15161a, 0xfdf6ee);
    let (kw, kh) = k.size();
    let mut kc = Canvas::new(kw, kh, c.scale);
    draw_knob(&mut kc, k, (value * 270.0 - 135.0) as i32, true);
    c.composite(&kc, cx - kw / 2.0, cy - kh / 2.0);
}

fn labelled_knob(c: &mut Canvas, f: &Fonts, cx: f32, cy: f32, d: u8, value: f32, label: &str) {
    knob(c, cx, cy, d, value);
    let by = cy + f32::from(d) / 2.0 + 21.0;
    silk(c, &f.narrow, cx, by, 11.0, &label.to_uppercase(), Al::C, 0.9);
}

fn led(c: &mut Canvas, x: f32, y: f32, on: bool) {
    c.fill_circle(x, y, 4.6, &solid(0x1a0c04));
    if on {
        c.fill_circle(x, y, 9.0, &Paint::Radial { cx: x, cy: y, radius: 9.0, stops: vec![(0.0, rgba(0xffe9a8, 0.55)), (1.0, rgba(0xffe9a8, 0.0))] });
        c.fill_circle(x, y, 3.6, &Paint::Radial { cx: x - 0.8, cy: y - 0.8, radius: 4.0, stops: vec![(0.0, Rgba::hex(0xffffff)), (1.0, Rgba::hex(0xffc24a))] });
    } else {
        c.fill_circle(x, y, 3.4, &solid(0x5a2a10));
    }
}

/// A hardware key: black, bevelled, with a lit LED strip on its top edge when `on`
#[allow(clippy::too_many_arguments)]
fn key(c: &mut Canvas, f: &Fonts, x: f32, y: f32, w: f32, h: f32, label: &str, on: bool, px: f32) {
    c.fill_rrect(x - 1.0, y + 1.5, w + 2.0, h + 1.0, 6.0, &solid(0x7a2e06));
    c.fill_rrect(x, y, w, h, 5.0, &solid(0x050506));
    let (top, bot) = if on { (0x3a3b3f, 0x1e1f22) } else { (0x303135, 0x17181a) };
    c.fill_rrect(x + 1.2, y + 1.2, w - 2.4, h - 2.8, 4.0, &lin(y, y + h, &[(0.0, top), (1.0, bot)]));
    c.fill_rect(x + 4.0, y + 1.3, w - 8.0, 1.0, rgba(0xffffff, 0.18));
    if on {
        c.fill_rrect(x + 8.0, y + h - 5.5, w - 16.0, 2.2, 1.0, &solid(0xffc24a));
        c.fill_rrect(x + 5.0, y + h - 8.0, w - 10.0, 7.0, 3.0, &Paint::Linear { x0: 0.0, y0: y + h - 8.0, x1: 0.0, y1: y + h, stops: vec![(0.0, rgba(0xffb040, 0.0)), (1.0, rgba(0xffb040, 0.28))] });
    }
    text(c, &f.bold, x + w / 2.0, y + h / 2.0 + px * 0.36 - 1.0, px, label, if on { 0xffffff } else { 0xc8c8cc }, Al::C, 0.8);
}

fn tri(c: &mut Canvas, cx: f32, cy: f32, s: f32, right: bool, color: u32) {
    let d = if right { 1.0 } else { -1.0 };
    c.fill_polygon(&[(cx - d * s * 0.6, cy - s), (cx - d * s * 0.6, cy + s), (cx + d * s * 0.9, cy)], &solid(color));
}

/// The OLED display: a black bezel, the glass, a faint reflection. Returns nothing; the content is drawn after
fn lcd(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    c.fill_rrect(x - 7.0, y - 7.0, w + 14.0, h + 14.0, 10.0, &solid(0x7a2e06));
    c.fill_rrect(x - 8.0, y - 8.0, w + 16.0, h + 16.0, 10.0, &lin(y - 8.0, y + h + 8.0, &[(0.0, 0x0a0a0b), (1.0, 0x242528)]));
    c.fill_rrect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 6.0, &solid(0x000000));
    c.fill_rrect(x, y, w, h, 4.0, &solid(OLED));
    c.fill_rrect(x, y, w, h, 4.0, &Paint::Radial { cx: x + w * 0.5, cy: y + h * 0.4, radius: w * 0.7, stops: vec![(0.0, rgba(0x3a2010, 0.45)), (1.0, rgba(0x3a2010, 0.0))] });
}

fn lcd_glass(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    c.fill_polygon(&[(x + 2.0, y + 1.0), (x + w * 0.55, y + 1.0), (x + w * 0.35, y + h * 0.42), (x + 2.0, y + h * 0.42)], &Paint::Solid(rgba(0xffffff, 0.035)));
    c.stroke_rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 4.0, 1.0, &Paint::Solid(rgba(0xffffff, 0.08)));
}

fn polyline(c: &mut Canvas, pts: &[(f32, f32)], w: f32, color: Rgba) {
    for p in pts.windows(2) {
        c.line(p[0], p[1], w, Cap::Round, &Paint::Solid(color));
    }
}

fn grid(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, nx: u32, ny: u32) {
    for i in 0..=nx {
        c.fill_rect(x + w * i as f32 / nx as f32 - 0.25, y, 0.5, h, rgba(0xff9a50, 0.13));
    }
    for j in 0..=ny {
        c.fill_rect(x, y + h * j as f32 / ny as f32 - 0.25, w, 0.5, rgba(0xff9a50, if j == ny / 2 { 0.22 } else { 0.13 }));
    }
}

/// A harmonic series: amplitude of the `n`th (1-based) harmonic of a bowed-string-like spectrum
fn harm(n: usize) -> f32 {
    let nf = n as f32;
    let base = 1.0 / nf.powf(0.9);
    let wob = 1.0 + 0.35 * (nf * 1.7).sin();
    (base * wob).clamp(0.02, 1.0)
}

fn wave(i: f32, n: usize) -> f32 {
    // one cycle: sum of the first harmonics
    let mut s = 0.0;
    for k in 1..=n {
        s += harm(k) * (std::f32::consts::TAU * k as f32 * i + 0.3 * k as f32).sin() * if k % 2 == 0 { -1.0 } else { 1.0 };
    }
    s
}

fn draw_wave(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    grid(c, x, y, w, h, 4, 4);
    let n = 220;
    let vals: Vec<f32> = (0..=n).map(|i| wave(i as f32 / n as f32, 24)).collect();
    let m = vals.iter().fold(0.0_f32, |a, &b| a.max(b.abs())).max(0.001);
    let pts: Vec<(f32, f32)> = vals.iter().enumerate().map(|(i, v)| (x + w * i as f32 / n as f32, y + h * 0.5 - v / m * h * 0.44)).collect();
    polyline(c, &pts, 4.2, rgba(OORANGE, 0.2));
    polyline(c, &pts, 1.8, Rgba::hex(0xffb070));
}

fn draw_bars(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, n: usize, hi: usize) {
    grid(c, x, y, w, h, 0, 4);
    let pitch = w / n as f32;
    for k in 0..n {
        let a = harm(k + 1);
        let bh = a * h * 0.96;
        let bx = x + k as f32 * pitch + pitch * 0.14;
        let bw = pitch * 0.72;
        let hot = k < hi;
        let top = if hot { 0xffd08a } else { 0x6a4a30 };
        let bot = if hot { 0xe0500c } else { 0x3a2818 };
        c.fill_rect(bx, y + h - bh, bw, bh, Rgba::hex(bot));
        c.fill_rect(bx, y + h - bh, bw, (bh * 0.45).min(bh), rgba(top, 0.55));
        c.fill_rect(bx, y + h - bh, bw, 1.4, Rgba::hex(top));
    }
}
// ---- common pieces of the faces ------------------------------------------------------------------------------------

fn title(c: &mut Canvas, f: &Fonts, x: f32, base: f32, px: f32, sub: bool) {
    text(c, &f.bold, x, base, px, "ZynAddSubFX", 0xffffff, Al::L, -0.3);
    if sub {
        let w = text_w(&f.bold, "ZynAddSubFX", px, -0.3);
        silk(c, &f.narrow, x + w + 16.0, base - 2.0, 10.0, "SINTETIZADOR ADITIVO + SUBTRATIVO + PAD", Al::L, 1.8);
    }
}

/// The engines' LEDs (ADD SUB PAD) of the preset
fn engine_leds(c: &mut Canvas, f: &Fonts, right: f32, y: f32, on: [bool; 3]) {
    let names = ["ADD", "SUB", "PAD"];
    for (i, n) in names.iter().enumerate() {
        let x = right - (2 - i) as f32 * 58.0;
        led(c, x - 17.0, y, on[i]);
        silk(c, &f.bold, x - 8.0, y + 3.5, 10.5, n, Al::L, 1.2);
    }
}

fn simple() -> Canvas {
    let (w, h) = (1100.0, 566.0);
    let fonts = load();
    let f = fonts.get();
    let mut c = Canvas::new(w, h, S);
    chassis(&mut c, w, h);
    let (l, r) = (64.0, w - 64.0);

    title(&mut c, &f, l, 62.0, 34.0, true);
    engine_leds(&mut c, &f, r, 50.0, [true, false, true]);
    silk(&mut c, &f.narrow, r, 70.0, 9.5, "PARTE 1  ·  POLIFONIA 64", Al::R, 1.4);

    // ---- middle row: volume and pan | display | preset keys and EDITAR
    let (dx, dy, dw, dh) = (216.0, 100.0, 668.0, 262.0);
    labelled_knob(&mut c, &f, 128.0, 168.0, 56, 0.78, "Volume");
    labelled_knob(&mut c, &f, 128.0, 296.0, 56, 0.5, "Pan");
    lcd(&mut c, dx, dy, dw, dh);
    // display content
    let pad = 18.0;
    text(&mut c, &f.narrow, dx + pad, dy + 26.0, 11.5, "BANCO 07  ·  CORDAS", OORANGE, Al::L, 1.6);
    text(&mut c, &f.narrow, dx + dw - pad, dy + 26.0, 11.5, "ADD + PAD  ·  4 VOZES", ODIM, Al::R, 1.6);
    c.fill_rect(dx + pad, dy + 36.0, dw - 2.0 * pad, 1.0, rgba(OORANGE, 0.35));
    text(&mut c, &f.din, dx + pad, dy + 82.0, 42.0, "Conjunto de Cordas Lento", OTEXT, Al::L, 0.3);
    text(&mut c, &f.narrow, dx + pad, dy + 104.0, 12.0, "Camas e texturas  ·  por Nasca  ·  macros: Brilho, Ataque, Corpo", ODIM, Al::L, 0.6);
    text(&mut c, &f.din, dx + dw - pad, dy + 104.0, 15.0, "042 / 318", OORANGE, Al::R, 1.0);
    // wave and spectrum
    let (gy, gh) = (dy + 128.0, 80.0);
    text(&mut c, &f.narrow, dx + pad, gy - 3.0, 9.5, "ONDA", ODIM, Al::L, 1.6);
    draw_wave(&mut c, dx + pad, gy + 2.0, 190.0, gh);
    text(&mut c, &f.narrow, dx + 240.0, gy - 3.0, 9.5, "ESPECTRO", ODIM, Al::L, 1.6);
    draw_bars(&mut c, dx + 240.0, gy + 2.0, dw - 240.0 - pad, gh, 48, 40);
    // the last touched macro
    let my = dy + dh - 26.0;
    c.fill_rect(dx + pad, my - 20.0, dw - 2.0 * pad, 1.0, rgba(OORANGE, 0.35));
    text(&mut c, &f.narrow, dx + pad, my + 2.0, 12.5, "BRILHO", OTEXT, Al::L, 1.6);
    let (bx, bw) = (dx + pad + 78.0, dw - 2.0 * pad - 78.0 - 70.0);
    c.fill_rrect(bx, my - 8.0, bw, 8.0, 2.0, &solid(0x24160c));
    c.fill_rrect(bx, my - 8.0, bw * 0.62, 8.0, 2.0, &lin(my - 8.0, my, &[(0.0, 0xffb070), (1.0, 0xe0500c)]));
    text(&mut c, &f.din, dx + dw - pad, my + 2.0, 15.0, "62 %", OTEXT, Al::R, 0.5);
    lcd_glass(&mut c, dx, dy, dw, dh);

    // preset keys (right column)
    let kx = 928.0;
    silk(&mut c, &f.bold, kx + 54.0, 106.0, 9.5, "PRESET", Al::C, 1.6);
    key(&mut c, &f, kx, 114.0, 50.0, 40.0, "", false, 12.0);
    key(&mut c, &f, kx + 58.0, 114.0, 50.0, 40.0, "", false, 12.0);
    tri(&mut c, kx + 25.0, 134.0, 7.0, false, 0xe8e8ec);
    tri(&mut c, kx + 83.0, 134.0, 7.0, true, 0xe8e8ec);
    silk(&mut c, &f.bold, kx + 54.0, 186.0, 9.5, "BANCO", Al::C, 1.6);
    key(&mut c, &f, kx, 194.0, 50.0, 40.0, "", false, 12.0);
    key(&mut c, &f, kx + 58.0, 194.0, 50.0, 40.0, "", false, 12.0);
    tri(&mut c, kx + 25.0, 214.0, 7.0, false, 0xe8e8ec);
    tri(&mut c, kx + 83.0, 214.0, 7.0, true, 0xe8e8ec);
    key(&mut c, &f, kx, 262.0, 108.0, 24.0, "BUSCAR", false, 10.5);
    // EDITAR: the big key, the only lit one
    key(&mut c, &f, kx, 304.0, 108.0, 58.0, "EDITAR", true, 15.0);

    // ---- macros
    let (gx, gy2, gw, gh2) = (l - 20.0, 392.0, r - l + 40.0, 150.0);
    group(&mut c, &f, gx, gy2, gw, gh2, "MACROS");
    let names = ["Brilho", "Ataque", "Corpo", "Movimento", "Espaço", "Drive", "Largura", "Soltura"];
    let vals = [0.62, 0.28, 0.55, 0.4, 0.7, 0.12, 0.8, 0.45];
    let pitch = gw / 8.0;
    for i in 0..8 {
        let cx = gx + pitch * (i as f32 + 0.5);
        labelled_knob(&mut c, &f, cx, gy2 + 62.0, 52, vals[i], names[i]);
        silk(&mut c, &f.narrow, cx, gy2 + 62.0 + 26.0 + 36.0, 9.0, &format!("{}", i + 1), Al::C, 0.0);
    }
    c
}

fn tabs(c: &mut Canvas, f: &Fonts, active: usize) {
    let names = ["ADD", "SUB", "PAD", "ENVELOPES · LFO", "FILTROS", "EFEITOS"];
    let widths = [92.0, 92.0, 92.0, 186.0, 118.0, 118.0];
    let mut x = 64.0;
    for (i, n) in names.iter().enumerate() {
        key(c, f, x, 84.0, widths[i], 34.0, n, i == active, 11.5);
        x += widths[i] + 10.0;
    }
}

fn editor_header(c: &mut Canvas, f: &Fonts, w: f32, building: bool) {
    title(c, f, 64.0, 52.0, 26.0, false);
    // the preset name, small display
    lcd(c, 292.0, 24.0, 330.0, 36.0);
    text(c, &f.narrow, 304.0, 40.0, 9.0, "PRESET", ODIM, Al::L, 1.4);
    text(c, &f.din, 304.0 + 52.0, 50.0, 19.0, "Conjunto de Cordas Lento", OTEXT, Al::L, 0.2);
    if building {
        c.fill_circle(610.0, 42.0, 3.0, &solid(0xffc24a));
    }
    lcd_glass(c, 292.0, 24.0, 330.0, 36.0);
    labelled_knob_small(c, f, 690.0, 41.0, 0.78, "Volume");
    labelled_knob_small(c, f, 820.0, 41.0, 0.5, "Pan");
    key(c, f, w - 64.0 - 108.0, 28.0, 108.0, 32.0, "VOLTAR", false, 11.5);
}

fn labelled_knob_small(c: &mut Canvas, f: &Fonts, cx: f32, cy: f32, v: f32, label: &str) {
    // small knob, label to its right
    knob(c, cx, cy, 30, v);
    silk(c, &f.narrow, cx + 30.0, cy + 4.0, 10.5, &label.to_uppercase(), Al::L, 0.9);
}

/// a row of `n` knobs in a group; returns the group's right edge
#[allow(clippy::too_many_arguments)]
fn knob_group(c: &mut Canvas, f: &Fonts, x: f32, y: f32, title: &str, items: &[(&str, f32)], pitch: f32, h: f32) -> f32 {
    let w = pitch * items.len() as f32 + 8.0;
    group(c, f, x, y, w, h, title);
    for (i, (n, v)) in items.iter().enumerate() {
        labelled_knob(c, f, x + 4.0 + pitch * (i as f32 + 0.5), y + 58.0, 42, *v, n);
    }
    x + w
}

fn selector(c: &mut Canvas, f: &Fonts, x: f32, y: f32, w: f32, items: &[&str], sel: usize) {
    let n = items.len() as f32;
    let iw = (w - (n - 1.0) * 6.0) / n;
    for (i, t) in items.iter().enumerate() {
        key(c, f, x + i as f32 * (iw + 6.0), y, iw, 26.0, t, i == sel, 9.5);
    }
}

fn editor_add() -> Canvas {
    let (w, h) = (1100.0, 744.0);
    let fonts = load();
    let f = fonts.get();
    let mut c = Canvas::new(w, h, S);
    chassis(&mut c, w, h);
    editor_header(&mut c, &f, w, false);
    tabs(&mut c, &f, 0);

    // voices column
    let top = 146.0;
    silk(&mut c, &f.bold, 98.0, top - 8.0, 9.5, "VOZ", Al::C, 1.6);
    for i in 0..8 {
        let y = top + i as f32 * 34.5;
        key(&mut c, &f, 64.0, y, 68.0, 28.0, &format!("{}", i + 1), i == 0, 13.0);
        if i < 4 {
            led(&mut c, 148.0, y + 14.0, true);
        } else {
            led(&mut c, 148.0, y + 14.0, i == 4);
        }
    }
    // big display: oscillator
    let (dx, dy, dw, dh) = (176.0, top, 560.0, 276.0);
    lcd(&mut c, dx, dy, dw, dh);
    text(&mut c, &f.narrow, dx + 16.0, dy + 24.0, 11.5, "VOZ 1  ·  OSCILADOR", OORANGE, Al::L, 1.6);
    text(&mut c, &f.narrow, dx + dw - 16.0, dy + 24.0, 11.5, "SENO + 24 HARMÔNICAS  ·  UNÍSSONO 7", ODIM, Al::R, 1.6);
    c.fill_rect(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, rgba(OORANGE, 0.35));
    text(&mut c, &f.narrow, dx + 16.0, dy + 52.0, 9.5, "FORMA DE ONDA", ODIM, Al::L, 1.6);
    draw_wave(&mut c, dx + 16.0, dy + 58.0, dw - 32.0, 96.0);
    text(&mut c, &f.narrow, dx + 16.0, dy + 176.0, 9.5, "HARMÔNICAS  1 – 64", ODIM, Al::L, 1.6);
    draw_bars(&mut c, dx + 16.0, dy + 182.0, dw - 32.0, 72.0, 64, 24);
    lcd_glass(&mut c, dx, dy, dw, dh);

    // right column: the amplitude envelope of the voice on a small display + unison
    let (ex, ey, ew, eh) = (772.0, top, 264.0, 118.0);
    lcd(&mut c, ex, ey, ew, eh);
    text(&mut c, &f.narrow, ex + 12.0, ey + 20.0, 10.5, "VOZ 1  ·  ENVELOPE DE AMP.", OORANGE, Al::L, 1.4);
    grid(&mut c, ex + 12.0, ey + 30.0, ew - 24.0, eh - 44.0, 8, 3);
    let (px, py, pw, ph) = (ex + 12.0, ey + 30.0, ew - 24.0, eh - 44.0);
    let env = [(0.0, 1.0), (0.07, 0.0), (0.22, 0.62), (0.58, 0.46), (0.68, 0.46), (1.0, 1.0)];
    let pts: Vec<(f32, f32)> = env.iter().map(|&(t, v)| (px + pw * t, py + ph * v)).collect();
    polyline(&mut c, &pts, 4.0, rgba(OORANGE, 0.2));
    polyline(&mut c, &pts, 1.8, Rgba::hex(0xffb070));
    for p in &pts[1..5] {
        c.fill_circle(p.0, p.1, 3.0, &solid(0xffffff));
    }
    lcd_glass(&mut c, ex, ey, ew, eh);
    knob_group(&mut c, &f, 772.0, top + 146.0, "UNÍSSONO", &[("Vozes", 0.28), ("Espalhar", 0.5), ("Estéreo", 0.72), ("Vibrato", 0.2)], 64.0, 130.0);
    let _ = top;

    // rows of groups
    let gy = 446.0;
    let gh = 124.0;
    let x1 = knob_group(&mut c, &f, 64.0, gy, "OSCILADOR", &[("Base", 0.18), ("Par. base", 0.5), ("Modulação", 0.3), ("Waveshape", 0.0), ("Filtro osc.", 0.4)], 72.0, gh);
    let gx2 = x1 + 14.0;
    group(&mut c, &f, gx2, gy, 360.0, gh, "MODULAÇÃO ENTRE VOZES");
    selector(&mut c, &f, gx2 + 14.0, gy + 20.0, 332.0, &["OFF", "MORPH", "RING", "PM", "FM"], 4);
    for (i, (n, v)) in [("Origem", 0.15), ("Volume", 0.45), ("Detune", 0.5), ("Amortec.", 0.3)].iter().enumerate() {
        labelled_knob(&mut c, &f, gx2 + 14.0 + 44.0 + 83.0 * i as f32 - 12.0 + 12.0, gy + 76.0, 38, *v, n);
    }
    let gx3 = gx2 + 360.0 + 14.0;
    knob_group(&mut c, &f, gx3, gy, "AMPLITUDE", &[("Volume", 0.7), ("Pan", 0.5), ("Atraso", 0.0)], 64.0, gh);

    // second row: pitch, LFO, filter
    let gy2 = gy + gh + 16.0;
    let x4 = knob_group(&mut c, &f, 64.0, gy2, "AFINAÇÃO", &[("Detune", 0.5), ("Oitava", 0.5), ("Fixa", 0.0), ("Sens. vel.", 0.6)], 72.0, gh);
    let x5 = knob_group(&mut c, &f, x4 + 14.0, gy2, "LFO DA VOZ", &[("Freq.", 0.35), ("Intens.", 0.2), ("Atraso", 0.1), ("Aleatório", 0.0)], 72.0, gh);
    knob_group(&mut c, &f, x5 + 14.0, gy2, "FILTRO DA VOZ", &[("Corte", 0.72), ("Resson.", 0.3), ("Seguir tecla", 0.5), ("Env.", 0.4)], 72.0, gh);
    c
}

fn editor_pad() -> Canvas {
    let (w, h) = (1100.0, 744.0);
    let fonts = load();
    let f = fonts.get();
    let mut c = Canvas::new(w, h, S);
    chassis(&mut c, w, h);
    editor_header(&mut c, &f, w, true);
    tabs(&mut c, &f, 2);
    let top = 146.0;
    // mode column
    silk(&mut c, &f.bold, 98.0, top - 8.0, 9.5, "MODO", Al::C, 1.6);
    for (i, n) in ["BANDA", "DISCRETO", "CONTÍNUO"].iter().enumerate() {
        key(&mut c, &f, 64.0, top + i as f32 * 46.0, 92.0, 38.0, n, i == 0, 10.5);
    }
    silk(&mut c, &f.bold, 110.0, top + 160.0, 9.5, "RESSONÂNCIA", Al::C, 1.2);
    key(&mut c, &f, 64.0, top + 170.0, 92.0, 30.0, "LIGADA", false, 10.5);

    // display: harmonic profile + build progress
    let (dx, dy, dw, dh) = (176.0, top, 560.0, 276.0);
    lcd(&mut c, dx, dy, dw, dh);
    text(&mut c, &f.narrow, dx + 16.0, dy + 24.0, 11.5, "PAD  ·  PERFIL HARMÔNICO", OORANGE, Al::L, 1.6);
    text(&mut c, &f.narrow, dx + dw - 16.0, dy + 24.0, 11.5, "AMOSTRA 2^18  ·  8 OITAVAS", ODIM, Al::R, 1.6);
    c.fill_rect(dx + 16.0, dy + 33.0, dw - 32.0, 1.0, rgba(OORANGE, 0.35));
    let (gx, gy, gw, gh) = (dx + 16.0, dy + 48.0, dw - 32.0, 118.0);
    grid(&mut c, gx, gy, gw, gh, 16, 4);
    let nh = 32;
    let pitch = gw / nh as f32;
    for k in 0..nh {
        let a = harm(k + 1) * (1.0 - 0.012 * k as f32);
        let cx = gx + pitch * (k as f32 + 0.5);
        let bw = pitch * (0.5 + 0.09 * k as f32 * 0.3).min(2.2);
        let top_y = gy + gh - a * gh;
        // bell of the bandwidth
        c.fill_polygon(&[(cx - bw, gy + gh), (cx - bw * 0.35, top_y + (gy + gh - top_y) * 0.4), (cx, top_y), (cx + bw * 0.35, top_y + (gy + gh - top_y) * 0.4), (cx + bw, gy + gh)], &Paint::Solid(rgba(OORANGE, 0.28)));
        c.fill_rect(cx - 0.9, top_y, 1.8, gy + gh - top_y, Rgba::hex(0xffb070));
        c.fill_circle(cx, top_y, 2.0, &solid(0xffffff));
    }
    text(&mut c, &f.narrow, gx, gy - 3.0, 9.5, "HARMÔNICAS E LARGURA DE BANDA", ODIM, Al::L, 1.6);
    // loading state
    let ly = dy + 186.0;
    c.fill_rrect(dx + 12.0, ly - 10.0, dw - 24.0, 78.0, 5.0, &solid(0x1a0f08));
    c.stroke_rrect(dx + 12.5, ly - 9.5, dw - 25.0, 77.0, 5.0, 1.0, &Paint::Solid(rgba(OORANGE, 0.55)));
    // a spinner
    c.arc(dx + 30.0, ly + 5.0, 22.0, 20.0, 80.0, 3.0, Cap::Round, rgba(0xffb070, 1.0));
    c.arc(dx + 30.0, ly + 5.0, 22.0, 100.0, 250.0, 3.0, Cap::Round, rgba(OORANGE, 0.18));
    text(&mut c, &f.bold, dx + 66.0, ly + 8.0, 13.0, "CONSTRUINDO TABELAS", OTEXT, Al::L, 1.4);
    text(&mut c, &f.din, dx + dw - 28.0, ly + 8.0, 15.0, "37 / 64   58 %", OORANGE, Al::R, 0.8);
    let (cells, done) = (64usize, 37usize);
    let (cx0, cw) = (dx + 66.0, dw - 66.0 - 28.0);
    let step = cw / cells as f32;
    for i in 0..cells {
        let x = cx0 + step * i as f32;
        if i < done {
            c.fill_rect(x, ly + 18.0, step - 1.6, 14.0, Rgba::hex(if i % 8 == 7 { 0xffd08a } else { 0xff7a1c }));
        } else if i == done {
            c.fill_rect(x, ly + 18.0, step - 1.6, 14.0, Rgba::hex(0xffffff));
        } else {
            c.fill_rect(x, ly + 18.0, step - 1.6, 14.0, Rgba::hex(0x33241a));
        }
    }
    text(&mut c, &f.narrow, cx0, ly + 48.0, 10.0, "O SOM ANTERIOR CONTINUA TOCANDO ATÉ A TABELA ESTAR PRONTA  ·  RESTAM ~ 1,8 s", ODIM, Al::L, 1.0);
    lcd_glass(&mut c, dx, dy, dw, dh);

    // right: status display and the BUILD key
    let (ex, ey, ew, eh) = (772.0, top, 264.0, 118.0);
    lcd(&mut c, ex, ey, ew, eh);
    text(&mut c, &f.narrow, ex + 12.0, ey + 20.0, 10.5, "ESTADO DA TABELA", OORANGE, Al::L, 1.4);
    text(&mut c, &f.din, ex + 12.0, ey + 58.0, 28.0, "Construindo", OTEXT, Al::L, 0.3);
    text(&mut c, &f.narrow, ex + 12.0, ey + 80.0, 10.5, "OITAVA 5 DE 8  ·  4 NÚCLEOS", ODIM, Al::L, 1.0);
    text(&mut c, &f.narrow, ex + 12.0, ey + 98.0, 10.5, "TAMANHO TOTAL  ≈ 128 MB", ODIM, Al::L, 1.0);
    lcd_glass(&mut c, ex, ey, ew, eh);
    key(&mut c, &f, 772.0, top + 134.0, 126.0, 40.0, "CONSTRUIR", true, 12.0);
    key(&mut c, &f, 910.0, top + 134.0, 126.0, 40.0, "CANCELAR", false, 12.0);
    for (i, t) in ["MUDAR O PERFIL RECONSTRÓI AS TABELAS", "SOZINHO, EM SEGUNDO PLANO,", "SEM TRAVAR O TECLADO."].iter().enumerate() {
        silk(&mut c, &f.narrow, 772.0, top + 200.0 + 14.0 * i as f32, 9.5, t, Al::L, 0.8);
    }

    let gy = 446.0;
    let gh = 124.0;
    let x1 = knob_group(&mut c, &f, 64.0, gy, "PERFIL", &[("Largura", 0.4), ("Escala", 0.5), ("Posição", 0.3), ("Base", 0.2), ("Expansão", 0.0)], 78.0, gh);
    group(&mut c, &f, x1 + 14.0, gy, 308.0, gh, "QUALIDADE");
    key(&mut c, &f, x1 + 14.0 + 14.0, gy + 16.0, 280.0, 26.0, "TAMANHO DA AMOSTRA  2^18", false, 9.5);
    for (i, (n, v)) in [("Oitavas", 0.7), ("Amostras/oit.", 0.4), ("Nota base", 0.5)].iter().enumerate() {
        labelled_knob(&mut c, &f, x1 + 14.0 + 54.0 + 100.0 * i as f32, gy + 76.0, 38, *v, n);
    }
    let x3 = x1 + 14.0 + 308.0 + 14.0;
    knob_group(&mut c, &f, x3, gy, "AMPLITUDE", &[("Volume", 0.7), ("Pan", 0.5)], 64.0, gh);

    let gy2 = gy + gh + 16.0;
    let x4 = knob_group(&mut c, &f, 64.0, gy2, "AFINAÇÃO", &[("Detune", 0.5), ("Oitava", 0.5), ("Fixa", 0.0), ("Sens. vel.", 0.6)], 72.0, gh);
    let x5 = knob_group(&mut c, &f, x4 + 14.0, gy2, "LFO", &[("Freq.", 0.35), ("Intens.", 0.2), ("Atraso", 0.1), ("Aleatório", 0.0)], 72.0, gh);
    knob_group(&mut c, &f, x5 + 14.0, gy2, "FILTRO", &[("Corte", 0.72), ("Resson.", 0.3), ("Seguir tecla", 0.5), ("Env.", 0.4)], 72.0, gh);
    c
}

// ---- fonts ---------------------------------------------------------------------------------------------------------

struct Data {
    reg: Vec<u8>,
    bold: Vec<u8>,
    narrow: Vec<u8>,
    din: Vec<u8>,
}

fn load() -> Data {
    let rd = |n: &str| std::fs::read(format!("/System/Library/Fonts/Supplemental/{n}")).unwrap_or_else(|_| panic!("{n}"));
    Data { reg: rd("Arial.ttf"), bold: rd("Arial Bold.ttf"), narrow: rd("Arial Narrow Bold.ttf"), din: rd("DIN Alternate Bold.ttf") }
}

impl Data {
    fn get(&self) -> Fonts<'_> {
        Fonts {
            reg: Face::parse(&self.reg, 0).expect("face"),
            bold: Face::parse(&self.bold, 0).expect("face"),
            narrow: Face::parse(&self.narrow, 0).expect("face"),
            din: Face::parse(&self.din, 0).expect("face"),
        }
    }
}

fn main() {
    let dir = std::env::var("LM_ZYN_DIR").unwrap_or_else(|_| format!("{}/Desktop/zyn-mockup", std::env::var("HOME").unwrap_or_default()));
    std::fs::create_dir_all(&dir).expect("dir");
    for (name, c) in [("zyn-1-simples", simple()), ("zyn-2-editor-add", editor_add()), ("zyn-3-editor-pad", editor_pad())] {
        let p = format!("{dir}/{name}.png");
        c.save_png(&p);
        println!("saved {p}");
    }
}
