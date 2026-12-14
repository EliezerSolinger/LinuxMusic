//! A MOCKUP of the front panel of "Baixo LM" (docs/baixo-lm-plan.md, study B.2; architecture 7.1), for approval: not
//! wired to the plugin. Pictures at 2x in `$LM_FRONT_DIR` (else ~/Desktop/baixo-lm-audicao/front-mockup):
//! `baixo-lm-front-{ptbr,en}.png` and `baixo-lm-front-{ptbr,en}-hotspots.png` (the pots on the drawing shown as hot spots).

use lm_gui_plugins::instruments::precision_bass;
use lm_gui_plugins::rackkit::{KnobKind, RackKnob, draw_knob, gradient_rect, round_rect};
use lm_gui_plugins::raster::{Canvas, Cap, Paint, Rgba};
use ttf_parser::{Face, OutlineBuilder};

const W: f32 = 1000.0;
const H: f32 = 630.0;
const S: f32 = 2.0;

// the program's instrument-window palette (widgets::theme)
const PANEL: u32 = 0x262b30;
const EDGE: u32 = 0x3f4750;
const TEXT: u32 = 0xd1d8e4;
const DIM: u32 = 0x6d7686;
const GREEN: u32 = 0x1de276;
const GREEN_DEEP: u32 = 0x17793b;
const FIELD: u32 = 0x101213;

struct Lang {
    file: &'static str,
    title_sub: &'static str,
    model: &'static str,
    strings: &'static str,
    models: [&'static str; 5],
    soon: &'static str,
    technique: &'static str,
    techs: [&'static str; 4],
    keyswitch: &'static str,
    g_instrument: &'static str,
    g_hand: &'static str,
    g_extras: &'static str,
    volume: &'static str,
    tone: &'static str,
    age: &'static str,
    position: &'static str,
    firmness: &'static str,
    vibrato: &'static str,
    noises: &'static str,
    feedback: &'static str,
    off: &'static str,
    new: &'static str,
    old: &'static str,
    bridge: &'static str,
    neck: &'static str,
    hot_note: &'static str,
    on_bass: &'static str,
}

const PT: Lang = Lang {
    file: "ptbr",
    title_sub: "Baixo elétrico de 4 cordas, captador split-coil",
    model: "MODELO",
    strings: "CORDAS",
    models: ["Precision", "Jazz", "Stingray", "Vertical", "Guitarrón"],
    soon: "em breve",
    technique: "TÉCNICA",
    techs: ["Dedo", "Palheta", "Slap", "Abafado"],
    keyswitch: "também por keyswitch e CC",
    g_instrument: "INSTRUMENTO",
    g_hand: "MÃO",
    g_extras: "AMBIENTE",
    volume: "Volume",
    tone: "Tom",
    age: "Idade da corda",
    position: "Posição do toque",
    firmness: "Firmeza da mão",
    vibrato: "Vibrato",
    noises: "Ruídos de execução",
    feedback: "Realimentação do amp",
    off: "desligada",
    new: "nova",
    old: "velha",
    bridge: "ponte",
    neck: "braço",
    hot_note: "Os botões do baixo também giram direto no desenho",
    on_bass: "no baixo",
};

const EN: Lang = Lang {
    file: "en",
    title_sub: "Four-string electric bass, split-coil pickup",
    model: "MODEL",
    strings: "STRINGS",
    models: ["Precision", "Jazz", "Stingray", "Upright", "Guitarrón"],
    soon: "coming soon",
    technique: "TECHNIQUE",
    techs: ["Finger", "Pick", "Slap", "Muted"],
    keyswitch: "also by keyswitch and CC",
    g_instrument: "INSTRUMENT",
    g_hand: "HAND",
    g_extras: "ROOM",
    volume: "Volume",
    tone: "Tone",
    age: "String age",
    position: "Plucking position",
    firmness: "Fretting firmness",
    vibrato: "Vibrato",
    noises: "Playing noises",
    feedback: "Amp feedback",
    off: "off",
    new: "new",
    old: "old",
    bridge: "bridge",
    neck: "neck",
    hot_note: "The bass's own knobs also turn right on the drawing",
    on_bass: "on the bass",
};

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

struct Fonts<'a> {
    reg: Face<'a>,
    bold: Face<'a>,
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

// ---- the panel -----------------------------------------------------------------------------------------------

fn rgba(c: u32, a: f32) -> Rgba {
    Rgba { a, ..Rgba::hex(c) }
}

fn solid(c: u32) -> Paint {
    Paint::Solid(Rgba::hex(c))
}

struct Pots {
    vol: (f32, f32),
    tone: (f32, f32),
}

fn pots() -> Pots {
    // the drawing's knobs (precision_bass::draw): origin (14, 180) of the layer, 0.84 px per mm, body at 782 mm
    let at = |mm: f32, y: f32| (14.0 + (227.0 + 555.0 + mm) * 0.84, STAGE_Y + 180.0 + y * 0.84);
    Pots { vol: at(248.0, 112.0), tone: at(301.0, 121.0) }
}

const STAGE_Y: f32 = 70.0;

fn chip(c: &mut Canvas, f: &Fonts, x: f32, y: f32, w: f32, h: f32, label: &str, selected: bool, dim: bool) {
    if selected {
        c.fill_rrect(x, y, w, h, 6.0, &solid(0x15381f));
        c.stroke_rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 6.0, 1.2, &solid(GREEN));
        text(c, &f.bold, x + w / 2.0, y + h / 2.0 + 4.0, 12.0, label, 0xeafff2, Al::C, 0.0);
    } else {
        c.fill_rrect(x, y, w, h, 6.0, &solid(FIELD));
        c.stroke_rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 6.0, 1.0, &solid(EDGE));
        text(c, &f.reg, x + w / 2.0, y + h / 2.0 + 4.0, 12.0, label, if dim { 0x4f5764 } else { TEXT }, Al::C, 0.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn knob(c: &mut Canvas, cx: f32, cy: f32, d: u8, value: f32, enabled: bool) {
    let k = RackKnob::new(KnobKind::Ribbed, d, 0x16191c, 0xf2f4f8);
    let (kw, kh) = k.size();
    let mut kc = Canvas::new(kw, kh, c.scale);
    draw_knob(&mut kc, k, (value * 270.0 - 135.0) as i32, enabled);
    // the value's ring: a track and the lit part
    let ring = f32::from(d) + 11.0;
    c.arc(cx - ring / 2.0, cy - ring / 2.0, ring, 225.0, -270.0, 2.5, Cap::Round, rgba(0x000000, 0.5));
    c.arc(cx - ring / 2.0, cy - ring / 2.0, ring, 225.0, -270.0 * value, 2.5, Cap::Round, rgba(GREEN, if enabled { 0.95 } else { 0.3 }));
    c.composite(&kc, cx - kw / 2.0, cy - kh / 2.0);
}

#[allow(clippy::too_many_arguments)]
fn labelled_knob(c: &mut Canvas, f: &Fonts, cx: f32, top: f32, label: &str, value: f32, ends: Option<(&str, &str)>, colw: f32) {
    let d = 40u8;
    let cy = top + 30.0;
    knob(c, cx, cy, d, value, true);
    if let Some((lo, hi)) = ends {
        text(c, &f.reg, cx - 21.0, cy + 31.0, 8.5, lo, DIM, Al::C, 0.3);
        text(c, &f.reg, cx + 21.0, cy + 31.0, 8.5, hi, DIM, Al::C, 0.3);
    }
    let lines = wrap(&f.reg, label, 11.0, colw - 6.0);
    let y0 = cy + 46.0;
    for (i, l) in lines.iter().enumerate() {
        text(c, &f.reg, cx, y0 + 12.5 * i as f32, 11.0, l, TEXT, Al::C, 0.0);
    }
}

fn draw(l: &Lang, hot: bool) -> Canvas {
    let font_reg = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf").expect("Arial");
    let font_bold = std::fs::read("/System/Library/Fonts/Supplemental/Arial Bold.ttf").expect("Arial Bold");
    let f = Fonts { reg: Face::parse(&font_reg, 0).expect("face"), bold: Face::parse(&font_bold, 0).expect("face") };
    let mut c = Canvas::new(W, H, S);

    // window body
    gradient_rect(&mut c, 0.0, 0.0, W, H, Rgba::hex(0x1c2126), Rgba::hex(0x121518));

    // ---- header: the model's name, the model selector, the variation selector
    text(&mut c, &f.reg, 24.0, 21.0, 9.5, "BAIXO LM", GREEN, Al::L, 2.2);
    text(&mut c, &f.bold, 24.0, 44.0, 23.0, "Precision", 0xf1f4f9, Al::L, 0.0);
    let pw = text_w(&f.bold, "Precision", 23.0, 0.0);
    text(&mut c, &f.reg, 24.0 + pw + 9.0, 44.0, 23.0, "1957", DIM, Al::L, 0.0);
    text(&mut c, &f.reg, 24.0, 60.0, 10.5, l.title_sub, DIM, Al::L, 0.0);

    let hx = 392.0;
    text(&mut c, &f.reg, hx, 21.0, 9.5, l.model, DIM, Al::L, 1.6);
    let mut x = hx;
    for (i, name) in l.models.iter().enumerate() {
        let w = text_w(&f.reg, name, 12.0, 0.0) + 22.0;
        chip(&mut c, &f, x, 28.0, w, 26.0, name, i == 0, i > 0);
        x += w + 6.0;
    }
    // variation selector
    let vx = 784.0;
    text(&mut c, &f.reg, vx, 21.0, 9.5, l.strings, DIM, Al::L, 1.6);
    c.fill_rrect(vx, 28.0, 192.0, 26.0, 6.0, &solid(FIELD));
    c.stroke_rrect(vx + 0.5, 28.5, 191.0, 25.0, 6.0, 1.0, &solid(EDGE));
    c.fill_rrect(vx + 2.0, 30.0, 94.0, 22.0, 4.5, &solid(0x15381f));
    c.stroke_rrect(vx + 2.5, 30.5, 93.0, 21.0, 4.5, 1.2, &solid(GREEN));
    text(&mut c, &f.bold, vx + 49.0, 45.0, 11.5, "Roundwound", 0xeafff2, Al::C, 0.0);
    text(&mut c, &f.reg, vx + 145.0, 45.0, 11.5, "Flatwound", TEXT, Al::C, 0.0);

    // ---- the stage: the drawing large
    let (sx, sy, sw, sh) = (16.0, STAGE_Y - 4.0, W - 32.0, 368.0);
    c.fill_rrect(sx, sy, sw, sh, 12.0, &solid(0x0c0e10));
    c.fill_rrect(
        sx,
        sy,
        sw,
        sh,
        12.0,
        &Paint::Radial { cx: 520.0, cy: sy + sh * 0.5, radius: 560.0, stops: vec![(0.0, Rgba::hex(0x2e353c)), (0.55, Rgba::hex(0x1c2126)), (1.0, Rgba::hex(0x111417))] },
    );
    c.stroke_rrect(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, 12.0, 1.0, &solid(0x2c333a));
    let bass = precision_bass::render(S).to_canvas();
    c.composite(&bass, 0.0, STAGE_Y);

    if hot {
        let p = pots();
        for (pt, name, off) in [(p.vol, l.volume, (-64.0, 52.0)), (p.tone, l.tone, (-14.0, 58.0))] {
            // glow, ring, leader and tag
            c.fill_circle(
                pt.0,
                pt.1,
                27.0,
                &Paint::Radial { cx: pt.0, cy: pt.1, radius: 27.0, stops: vec![(0.0, rgba(GREEN, 0.0)), (0.5, rgba(GREEN, 0.0)), (0.62, rgba(GREEN, 0.34)), (1.0, rgba(GREEN, 0.0))] },
            );
            c.arc(pt.0 - 15.0, pt.1 - 15.0, 30.0, 0.0, 360.0, 1.8, Cap::Round, rgba(GREEN, 0.95));
            let tw = text_w(&f.bold, name, 11.0, 0.0) + 24.0;
            let (tx, ty) = (pt.0 + off.0, pt.1 + off.1);
            c.line((pt.0, pt.1 + 15.0), (tx + tw / 2.0, ty), 1.3, Cap::Round, &Paint::Solid(rgba(GREEN, 0.8)));
            c.fill_rrect(tx, ty, tw, 20.0, 10.0, &solid(0x15381f));
            c.stroke_rrect(tx + 0.5, ty + 0.5, tw - 1.0, 19.0, 10.0, 1.2, &solid(GREEN));
            c.fill_circle(tx + 10.0, ty + 10.0, 2.6, &solid(GREEN));
            text(&mut c, &f.bold, tx + 17.0, ty + 14.0, 11.0, name, 0xeafff2, Al::L, 0.0);
        }
        text(&mut c, &f.reg, 40.0, STAGE_Y + 345.0, 10.5, l.hot_note, GREEN, Al::L, 0.0);
        c.fill_circle(30.0, STAGE_Y + 342.0, 3.0, &solid(GREEN));
    }

    // ---- the control strip
    let (ty, th) = (STAGE_Y + 372.0, 164.0);
    c.fill_rrect(16.0, ty, W - 32.0, th, 12.0, &solid(PANEL));
    c.fill_rrect(16.0, ty, W - 32.0, th * 0.5, 12.0, &Paint::Linear { x0: 0.0, y0: ty, x1: 0.0, y1: ty + th * 0.5, stops: vec![(0.0, rgba(0xffffff, 0.05)), (1.0, rgba(0xffffff, 0.0))] });
    c.stroke_rrect(16.5, ty + 0.5, W - 33.0, th - 1.0, 12.0, 1.0, &solid(EDGE));

    // technique: a 2x2 segmented choice
    let tx = 36.0;
    text(&mut c, &f.reg, tx, ty + 24.0, 9.5, l.technique, DIM, Al::L, 1.6);
    for (i, name) in l.techs.iter().enumerate() {
        let (col, row) = ((i % 2) as f32, (i / 2) as f32);
        chip(&mut c, &f, tx + col * 108.0, ty + 34.0 + row * 42.0, 100.0, 34.0, name, i == 0, false);
    }
    text(&mut c, &f.reg, tx, ty + 132.0, 9.5, l.keyswitch, DIM, Al::L, 0.0);

    // knob groups
    let colw = 80.0;
    let groups: [(&str, usize); 3] = [(l.g_instrument, 3), (l.g_hand, 3), (l.g_extras, 2)];
    let gx0 = 268.0;
    let gap = 24.0;
    let mut x = gx0;
    let top = ty + 34.0;
    let mut cols = Vec::new();
    for (gi, (name, n)) in groups.iter().enumerate() {
        let w = colw * *n as f32;
        text(&mut c, &f.reg, x + 4.0, ty + 24.0, 9.5, name, DIM, Al::L, 1.6);
        c.fill_rect(x + 4.0 + text_w(&f.reg, name, 9.5, 1.6) + 8.0, ty + 20.5, w - text_w(&f.reg, name, 9.5, 1.6) - 12.0, 1.0, rgba(EDGE, 0.8));
        for i in 0..*n {
            cols.push(x + colw * (i as f32 + 0.5));
        }
        x += w;
        if gi < 2 {
            x += gap;
        }
    }
    let mut cx = cols.into_iter();
    let mut next = || cx.next().unwrap_or(0.0);
    let (vx, tnx) = (next(), next());
    labelled_knob(&mut c, &f, vx, top, l.volume, 0.8, None, colw);
    labelled_knob(&mut c, &f, tnx, top, l.tone, 0.65, None, colw);
    labelled_knob(&mut c, &f, next(), top, l.age, 0.22, Some((l.new, l.old)), colw);
    labelled_knob(&mut c, &f, next(), top, l.position, 0.5, Some((l.bridge, l.neck)), colw);
    labelled_knob(&mut c, &f, next(), top, l.firmness, 0.55, None, colw);
    labelled_knob(&mut c, &f, next(), top, l.vibrato, 0.2, None, colw);
    labelled_knob(&mut c, &f, next(), top, l.noises, 0.4, None, colw);
    // the amp's feedback: a switch, off by default (the amount appears when it is on)
    let fx = next();
    let (sw_w, sw_h) = (46.0, 24.0);
    let (sx0, sy0) = (fx - sw_w / 2.0, top + 30.0 - sw_h / 2.0);
    c.fill_rrect(sx0, sy0, sw_w, sw_h, 12.0, &solid(0x0b0d0f));
    c.stroke_rrect(sx0 + 0.5, sy0 + 0.5, sw_w - 1.0, sw_h - 1.0, 12.0, 1.0, &solid(EDGE));
    c.fill_circle(sx0 + 12.0, sy0 + sw_h / 2.0, 8.5, &Paint::Radial { cx: sx0 + 9.0, cy: sy0 + 8.0, radius: 14.0, stops: vec![(0.0, Rgba::hex(0xc9ced6)), (1.0, Rgba::hex(0x6b727c))] });
    text(&mut c, &f.reg, sx0 + 31.0, sy0 + 16.0, 8.5, "OFF", DIM, Al::C, 0.6);
    let lines = wrap(&f.reg, l.feedback, 11.0, colw - 2.0);
    for (i, ln) in lines.iter().enumerate() {
        text(&mut c, &f.reg, fx, top + 76.0 + 12.5 * i as f32, 11.0, ln, TEXT, Al::C, 0.0);
    }
    text(&mut c, &f.reg, fx, top + 76.0 + 12.5 * lines.len() as f32 + 1.0, 9.0, l.off, DIM, Al::C, 0.0);

    if hot {
        // the strip's Volume and Tone are the same pots as the bass's: marked with the same green
        for x in [vx, tnx] {
            c.arc(x - 29.0, top + 30.0 - 29.0, 58.0, 0.0, 360.0, 1.4, Cap::Round, rgba(GREEN, 0.55));
        }
        for x in [vx, tnx] {
            c.fill_circle(x - 22.0, top + 91.0, 2.4, &solid(GREEN));
            text(&mut c, &f.reg, x - 16.0, top + 94.0, 9.0, l.on_bass, GREEN, Al::L, 0.2);
        }
    }
    let _ = round_rect;
    c
}

fn main() {
    let dir = std::env::var("LM_FRONT_DIR").unwrap_or_else(|_| format!("{}/Desktop/baixo-lm-audicao/front-mockup", std::env::var("HOME").unwrap_or_default()));
    std::fs::create_dir_all(&dir).expect("dir");
    for l in [&PT, &EN] {
        for hot in [false, true] {
            let name = if hot { format!("{dir}/baixo-lm-front-{}-hotspots.png", l.file) } else { format!("{dir}/baixo-lm-front-{}.png", l.file) };
            draw(l, hot).save_png(&name);
            println!("saved {name}");
        }
    }
}
