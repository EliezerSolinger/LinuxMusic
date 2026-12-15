//! The face of Baixo LM for each model that sounds (`lm_gui_plugins::panels::baixo_lm`), at 2x, for review: one picture
//! per model in `$LM_FACE_DIR` (else ~/Desktop/baixo-lm-audicao/face), `baixo-lm-face-<model>.png`.
//!
//! The raster is what the face's surfaces draw ([`picture`]); the combos and the texts are drawn here from the panel's
//! own spec with the same words (the window draws them with GPUI). The defaults are the plugin's: the pots at their
//! schema values, the choices at their defaults.

use lm_gui_plugins::panels::baixo_lm::{self, PANEL, State, choice_words, picture, surface_texts};
use lm_gui_plugins::raster::{Canvas, Rgba};
use lm_gui_plugins::spec::Kind;
use lm_gui_plugins::widgets;
use lm_port::Value;
use ttf_parser::{Face, OutlineBuilder};

const S: f32 = 2.0;
const TEXT: u32 = 0xd1d8e4;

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
}

fn advance(face: &Face, ch: char, scale: f32) -> f32 {
    face.glyph_index(ch).and_then(|g| face.glyph_hor_advance(g)).map_or(0.0, f32::from) * scale
}

fn text_w(face: &Face, s: &str, px: f32) -> f32 {
    let sc = px / f32::from(face.units_per_em());
    s.chars().map(|c| advance(face, c, sc)).sum::<f32>()
}

/// Draws `s` with its baseline at `baseline` (logical px), in `color`; the glyphs are sampled four by four
fn text(c: &mut Canvas, face: &Face, x: f32, baseline: f32, px: f32, s: &str, color: u32, al: Al) {
    let sc = px / f32::from(face.units_per_em());
    let total = text_w(face, s, px);
    let mut pen = if al == Al::C { x - total / 2.0 } else { x };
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
                                let (fx, fy) =
                                    (xx as f32 + (sx2 as f32 + 0.5) / 4.0, yy as f32 + (sy as f32 + 0.5) / 4.0);
                                if winding(&cs, fx, fy) != 0 {
                                    hit += 1;
                                }
                            }
                        }
                        if hit > 0 && xx >= 0 && yy >= 0 {
                            c.fill_rect(
                                xx as f32 / sx,
                                yy as f32 / sx,
                                1.0 / sx,
                                1.0 / sx,
                                Rgba { a: hit as f32 / 16.0, ..col },
                            );
                        }
                    }
                }
            }
        }
        pen += a;
    }
}

// ---- the state of a picture ----------------------------------------------------------------------------------

/// The plugin's schema defaults for the pots, and the choices' defaults, with the model given
fn state_of(model: &str) -> (impl Fn(&str) -> f64, impl Fn(&str) -> Value) {
    let pots = |p: &str| match p {
        "bass" | "mid" | "treble" | "balance" => 5.0,
        "performer_amount" => 0.5,
        "pluck_at" => 0.09,
        _ => 10.0,
    };
    let model = model.to_owned();
    let field = move |f: &str| match f {
        "model" => Value::text(model.clone()),
        "tuning" => Value::text("standard"),
        "strings" => Value::text("stock"),
        "gauge" => Value::text("medium"),
        "string_age" => Value::text("new"),
        "technique" => Value::text("finger"),
        "hand_firmness" => Value::text("normal"),
        "vibrato" => Value::text("none"),
        "playing_noises" => Value::text("subtle"),
        "stage_feedback" => Value::text("off"),
        "articulation_cc" => Value::int(32),
        "keyswitch_base" => Value::int(22),
        "pickup_select" => Value::text("rhythm"),
        "bass_switch" => Value::text("off"),
        "performer_profile" => Value::text("studio"),
        "performer_ornaments" => Value::text("none"),
        _ => Value::default(),
    };
    (pots, field)
}

fn main() {
    lm_gui_plugins::set_language("pt-BR");
    let dir = std::env::var("LM_FACE_DIR")
        .unwrap_or_else(|_| format!("{}/Desktop/baixo-lm-audicao/face", std::env::var("HOME").unwrap_or_default()));
    std::fs::create_dir_all(&dir).expect("dir");
    let font_reg = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf").expect("Arial");
    let font_bold = std::fs::read("/System/Library/Fonts/Supplemental/Arial Bold.ttf").expect("Arial Bold");
    let reg = Face::parse(&font_reg, 0).expect("face");
    let bold = Face::parse(&font_bold, 0).expect("face");

    // the faces of the models, then the MIDI popover open on the Precision (its own picture)
    let pictures =
        baixo_lm::DRAWINGS.iter().map(|d| (d.model, 0u8)).chain(std::iter::once(("precision", baixo_lm::MIDI_VIEW)));
    for (model, view) in pictures {
        let (pots, field) = state_of(model);
        let state = State { value: &pots, field: &field, view };
        let mut c = picture(S, &state);

        // the labels, as the panel puts them (their top at y: the baseline a font size under it)
        for l in &PANEL.labels {
            let color = l.color;
            let px = l.px;
            let face = if px >= 20.0 { &bold } else { &reg };
            text(&mut c, face, l.x, l.y + px * 0.8, px, &l.text.show(), color, Al::L);
        }
        // the texts of the surfaces (the segmented buttons, the marker's label, the performer's words), at their baselines
        for (x, y, t) in surface_texts(&state) {
            let face = if t.px >= 20.0 { &bold } else { &reg };
            let al = if t.centered { Al::C } else { Al::L };
            text(&mut c, face, x + t.x, y + t.y, t.px, &t.text, t.color, al);
        }
        // the dropdowns: the shared combo box (its frame, its arrow), and its value's words in it
        for ctl in &PANEL.controls {
            let Kind::Combo(cb) = &ctl.kind else { continue };
            let value = field(cb.field);
            let key = value.as_text().unwrap_or("");
            let shown = cb
                .items
                .iter()
                .find(|i| i.key == key)
                .map_or_else(|| choice_words(cb.field, key).to_owned(), |i| i.text.show());
            let mut box_ = Canvas::new(cb.w, widgets::COMBO_HEIGHT, S);
            widgets::draw_combo(&mut box_, cb.w, None, false);
            c.composite(&box_, ctl.x, ctl.y);
            text(&mut c, &reg, ctl.x + 5.0, ctl.y + 15.0, 12.0, &shown, TEXT, Al::L);
        }

        let tag = if view == 0 { model.to_owned() } else { "midi".to_owned() };
        let name = format!("{dir}/baixo-lm-face-{tag}.png");
        c.save_png(&name);
        println!("saved {name}");
    }
}
