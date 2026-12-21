//! Draws a mastering plugin's panel into a `lm_gl_core::Scene` (phase F9, copied from the channel strip's `paint.rs` and
//! made generic): sections, knobs, faders, switches and choices, with the value text. Geometry comes from the layout
//! (`specs.rs`); the values from the instance.
//!
//! Layers (draw order): 1 section boxes, 2 control shapes, 3 text. Text uses the font of `text.rs`.

use lm_gl_core::{Atlas, Bounds, ContentMask, Corners, Edges, Quad, Rgba, Scene};

use crate::engine::Kind;
use crate::meter::{self, Frame};
use crate::ui::panel::{self, Control, Layout, MeterKind, Rect, Widget, FADER_TRACK_PX};
use crate::ui::text::{draw_label, Font, Label};

const ORDER_SECTION: u32 = 1;
const ORDER_SHAPE: u32 = 2;
const ORDER_TEXT: u32 = 3;

const SECTION_FILL: Rgba = Rgba::new(0.15, 0.15, 0.18, 1.0);
const SECTION_BORDER: Rgba = Rgba::new(0.27, 0.27, 0.32, 1.0);
const TITLE: Rgba = Rgba::new(0.96, 0.74, 0.30, 1.0);
const LABEL: Rgba = Rgba::new(0.78, 0.78, 0.82, 1.0);
const VALUE: Rgba = Rgba::new(0.95, 0.95, 0.97, 1.0);
const DIM: Rgba = Rgba::new(0.50, 0.50, 0.56, 1.0);
const KNOB_BODY: Rgba = Rgba::new(0.23, 0.23, 0.27, 1.0);
const KNOB_EDGE: Rgba = Rgba::new(0.40, 0.40, 0.46, 1.0);
const RING_OFF: Rgba = Rgba::new(0.30, 0.30, 0.35, 1.0);
const RING_ON: Rgba = Rgba::new(0.96, 0.62, 0.22, 1.0);
const POINTER: Rgba = Rgba::new(0.98, 0.98, 0.98, 1.0);
const TRACK: Rgba = Rgba::new(0.09, 0.09, 0.11, 1.0);
const FADER_LIT: Rgba = Rgba::new(0.22, 0.56, 0.86, 1.0);
const CAP: Rgba = Rgba::new(0.85, 0.85, 0.88, 1.0);
const SWITCH_OFF: Rgba = Rgba::new(0.22, 0.22, 0.25, 1.0);
const SWITCH_ON: Rgba = Rgba::new(0.96, 0.62, 0.22, 1.0);
const SWITCH_TEXT_ON: Rgba = Rgba::new(0.10, 0.10, 0.12, 1.0);
const CHOICE_FILL: Rgba = Rgba::new(0.11, 0.11, 0.13, 1.0);
const METER_OFF: Rgba = Rgba::new(0.09, 0.09, 0.11, 1.0);
const GREEN: Rgba = Rgba::new(0.20, 0.72, 0.35, 1.0);
const AMBER: Rgba = Rgba::new(0.95, 0.72, 0.20, 1.0);
const RED: Rgba = Rgba::new(0.90, 0.25, 0.22, 1.0);
const GR_FILL: Rgba = Rgba::new(0.96, 0.62, 0.22, 1.0);

/// Smallest text size drawn, in device pixels
pub const MIN_PX: f32 = 9.0;
const LABEL_PX: f32 = 11.0;
const VALUE_PX: f32 = 11.0;
const TITLE_PX: f32 = 13.0;
const HEADER_PX: f32 = 16.0;

/// Builds the scene for a window of `width` x `height` pixels.
pub fn build_scene<A: Atlas>(
    layout: &Layout,
    kind: Kind,
    values: &[f64],
    frame: &Frame,
    font: &Font,
    atlas: &mut A,
    width: f32,
    height: f32,
    scale: f32,
) -> Result<Scene, String> {
    let mut scene = Scene::new();
    let clip = ContentMask { bounds: Bounds::new(0.0, 0.0, width, height) };
    let mut t = Painter { font, atlas, scene: &mut scene, clip: clip.bounds, kind, s: scale };
    // from here on every coordinate is in design pixels; the Painter scales it to the window
    let width = width / scale;

    t.text(10.0, 26.0, HEADER_PX, layout.title, TITLE, Align::Left)?;
    t.text(width - 10.0, 26.0, LABEL_PX, "click, drag, wheel. Shift = fine. Double-click resets.", DIM, Align::Right)?;

    for s in &layout.sections {
        t.rect(s.rect, ORDER_SECTION, SECTION_FILL, 6.0, Some((SECTION_BORDER, 1.0)));
        t.text(s.rect.x + 10.0, s.rect.y + 20.0, TITLE_PX, s.title, TITLE, Align::Left)?;
    }
    for c in &layout.controls {
        let v = values[c.id];
        match c.widget {
            Widget::Knob => t.knob(c, v)?,
            Widget::Fader => t.fader(c, v)?,
            Widget::Switch => t.switch(c, v)?,
            Widget::Choice(names) => t.choice(c, v, names)?,
        }
    }
    for m in &layout.meters {
        match m.kind {
            MeterKind::Gr => {
                let gr = frame.gr[0].max(frame.gr[1]);
                t.gr_bar(Rect { x: m.rect.x + 50.0, y: m.rect.y + 4.0, w: m.rect.w - 50.0 - 60.0, h: 14.0 }, gr, "GR")?;
            }
            MeterKind::InOutGr => {
                let x = m.rect.x + 50.0;
                let w = m.rect.w - 50.0 - 60.0;
                let (i_in, i_out) = (frame.in_peak[0].max(frame.in_peak[1]), frame.out_peak[0].max(frame.out_peak[1]));
                t.level_bar(Rect { x, y: m.rect.y, w, h: 16.0 }, "IN", i_in, m.rect.x + m.rect.w)?;
                t.level_bar(Rect { x, y: m.rect.y + 22.0, w, h: 16.0 }, "OUT", i_out, m.rect.x + m.rect.w)?;
                for (k, v) in meter::LEVEL_MARKS.iter().enumerate() {
                    let mx = x + w * k as f32 / (meter::LEVEL_MARKS.len() - 1) as f32;
                    let (align, text) = match k {
                        0 => (Align::Left, format!("{v:.0}")),
                        n if n == meter::LEVEL_MARKS.len() - 1 => (Align::Right, "0 dB".to_string()),
                        _ => (Align::Center, format!("{v:.0}")),
                    };
                    t.text(mx, m.rect.y + 52.0, 9.0, &text, DIM, align)?;
                }
                t.gr_bar(Rect { x, y: m.rect.y + 70.0, w, h: 14.0 }, frame.gr[0], "GR")?;
            }
        }
    }
    drop(t);
    scene.finish();
    Ok(scene)
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

struct Painter<'a, A: Atlas> {
    font: &'a Font,
    atlas: &'a mut A,
    scene: &'a mut Scene,
    clip: Bounds,
    kind: Kind,
    /// Device pixels per design pixel
    s: f32,
}

impl<A: Atlas> Painter<'_, A> {
    fn rect(&mut self, r: Rect, order: u32, fill: Rgba, radius: f32, border: Option<(Rgba, f32)>) {
        let (border_color, bw) = border.unwrap_or((fill, 0.0));
        self.scene.quads.push(Quad {
            order,
            bounds: Bounds::new(r.x * self.s, r.y * self.s, r.w * self.s, r.h * self.s),
            content_mask: ContentMask { bounds: self.clip },
            background: lm_gl_core::Background::Solid(fill),
            border_color,
            corner_radii: Corners::all(radius * self.s),
            border_widths: Edges { top: bw * self.s, right: bw * self.s, bottom: bw * self.s, left: bw * self.s },
            ..Default::default()
        });
    }

    /// A dot (a small disc) centred on (cx, cy)
    fn dot(&mut self, cx: f32, cy: f32, d: f32, color: Rgba) {
        self.rect(Rect { x: cx - d / 2.0, y: cy - d / 2.0, w: d, h: d }, ORDER_SHAPE, color, d / 2.0, None);
    }

    /// Text at `baseline`; `x` is the left edge, the centre or the right edge, by `align`. Returns the width.
    fn text(&mut self, x: f32, baseline: f32, px: f32, text: &str, color: Rgba, align: Align) -> Result<f32, String> {
        let px = (px * self.s).max(MIN_PX);
        self.text_dev(x * self.s, baseline * self.s, px, text, color, align)
    }

    /// As `text`, in device pixels
    fn text_dev(&mut self, x: f32, baseline: f32, px: f32, text: &str, color: Rgba, align: Align) -> Result<f32, String> {
        let w = self.font.text_width(text, px);
        let left = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let label = Label { text, px, x: left, baseline, color };
        draw_label(self.font, self.atlas, self.scene, &label, ORDER_TEXT, self.clip).map_err(|e| format!("text: {e}"))
    }

    /// Text shrunk (and cut, if still too wide) to fit `max_w`, centred on `cx`
    fn fit_text(&mut self, cx: f32, baseline: f32, px_max: f32, text: &str, max_w: f32, color: Rgba) -> Result<(), String> {
        // device pixels from here: never below MIN_PX, shrunk (and then cut) to fit
        let max_w = max_w * self.s;
        let mut px = (px_max * self.s).max(MIN_PX);
        while px > MIN_PX && self.font.text_width(text, px) > max_w {
            px -= 0.5;
        }
        let mut s = text.to_string();
        while self.font.text_width(&s, px) > max_w && s.len() > 1 {
            s.pop();
        }
        self.text_dev(cx * self.s, baseline * self.s, px, &s, color, Align::Center).map(|_| ())
    }

    /// The value text of a knob or fader: the host's own text (`value_text`)
    fn value_of(&self, c: &Control, v: f64) -> String {
        crate::value_text(self.kind, c.id, v)
    }

    fn knob(&mut self, c: &Control, v: f64) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        let (kx, ky) = (cx, r.y + 46.0);
        let def = &self.kind.params()[c.id];
        let pos = panel::value_to_pos(def, c.scale, v).clamp(0.0, 1.0);
        // ring of 17 dots over the 270 degree sweep, lit up to the value
        for i in 0..=16 {
            let p = i as f64 / 16.0;
            let (dx, dy) = polar(kx, ky, 25.0, p);
            let lit = p <= pos + 1e-9;
            self.dot(dx, dy, 4.0, if lit { RING_ON } else { RING_OFF });
        }
        self.rect(Rect { x: kx - 20.0, y: ky - 20.0, w: 40.0, h: 40.0 }, ORDER_SHAPE, KNOB_BODY, 20.0, Some((KNOB_EDGE, 1.0)));
        let (px_, py_) = polar(kx, ky, 13.0, pos);
        self.dot(px_, py_, 4.0, POINTER);
        let text = self.value_of(c, v);
        self.fit_text(cx, r.y + 88.0, VALUE_PX, &text, r.w - 4.0, VALUE)
    }

    fn fader(&mut self, c: &Control, v: f64) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        let top = r.y + 24.0;
        let bottom = top + FADER_TRACK_PX;
        self.rect(Rect { x: cx - 7.0, y: top, w: 14.0, h: FADER_TRACK_PX }, ORDER_SHAPE, TRACK, 3.0, None);
        let def = &self.kind.params()[c.id];
        let pos = panel::value_to_pos(def, c.scale, v).clamp(0.0, 1.0) as f32;
        let cap_y = bottom - pos * FADER_TRACK_PX;
        self.rect(Rect { x: cx - 3.0, y: cap_y, w: 6.0, h: bottom - cap_y }, ORDER_SHAPE, FADER_LIT, 2.0, None);
        self.rect(Rect { x: cx - 16.0, y: cap_y - 6.0, w: 32.0, h: 12.0 }, ORDER_SHAPE, CAP, 3.0, None);
        let text = self.value_of(c, v);
        self.fit_text(cx, r.y + 190.0, VALUE_PX, &text, r.w - 4.0, VALUE)
    }

    fn switch(&mut self, c: &Control, v: f64) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        let on = v >= 0.5;
        let box_r = Rect { x: cx - 28.0, y: r.y + 24.0, w: 56.0, h: 22.0 };
        self.rect(box_r, ORDER_SHAPE, if on { SWITCH_ON } else { SWITCH_OFF }, 4.0, Some((KNOB_EDGE, 1.0)));
        let (text, color) = if on { ("on", SWITCH_TEXT_ON) } else { ("off", DIM) };
        self.text(cx, r.y + 40.0, VALUE_PX, text, color, Align::Center).map(|_| ())
    }

    fn choice(&mut self, c: &Control, v: f64, names: &[&str]) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        self.rect(Rect { x: r.x + 4.0, y: r.y + 24.0, w: r.w - 8.0, h: 22.0 }, ORDER_SHAPE, CHOICE_FILL, 3.0, Some((SECTION_BORDER, 1.0)));
        let k = (v.round().max(0.0) as usize).min(names.len().max(1) - 1);
        let text = names.get(k).copied().unwrap_or("");
        self.fit_text(cx, r.y + 40.0, VALUE_PX, text, r.w - 16.0, VALUE)
    }

    /// One level bar (peak, held and falling), with its name on the left and the dB reading at `right`
    fn level_bar(&mut self, bar: Rect, name: &str, db: f32, right: f32) -> Result<(), String> {
        self.text(bar.x - 50.0, bar.y + 12.0, 9.0, name, LABEL, Align::Left)?;
        self.rect(bar, ORDER_SHAPE, METER_OFF, 3.0, Some((SECTION_BORDER, 1.0)));
        let (x0, w) = (bar.x + 1.0, bar.w - 2.0);
        let pos = meter::level_pos(db);
        let (amber_at, red_at) = (meter::level_pos(-12.0), meter::level_pos(-3.0));
        let mut from = 0.0f32;
        for (to, color) in [(amber_at, GREEN), (red_at, AMBER), (1.0, RED)] {
            let hi = pos.min(to);
            if hi > from {
                self.rect(Rect { x: x0 + w * from, y: bar.y + 1.0, w: w * (hi - from), h: bar.h - 2.0 }, ORDER_SHAPE, color, 0.0, None);
            }
            from = from.max(to);
        }
        let txt = if db <= meter::FLOOR_DB + 0.01 { "-inf".to_string() } else { format!("{db:.1}") };
        self.text(right, bar.y + 12.0, 10.0, &txt, VALUE, Align::Right).map(|_| ())
    }

    /// A gain-reduction bar: 0 dB at the right edge, 20 dB at the left, filled from the right. The label is to its
    /// left, the scale under it and the reading above its right end.
    fn gr_bar(&mut self, bar: Rect, gr_db: f32, label: &str) -> Result<(), String> {
        self.text(bar.x - 50.0, bar.y + 12.0, 9.0, label, LABEL, Align::Left)?;
        self.rect(bar, ORDER_SHAPE, METER_OFF, 3.0, Some((SECTION_BORDER, 1.0)));
        let w = (bar.w - 2.0) * meter::gr_fraction(gr_db);
        if w > 0.5 {
            self.rect(Rect { x: bar.x + bar.w - 1.0 - w, y: bar.y + 1.0, w, h: bar.h - 2.0 }, ORDER_SHAPE, GR_FILL, 0.0, None);
        }
        for k in 0..=4 {
            let db = 20 - 5 * k;
            let x = bar.x + bar.w * k as f32 / 4.0;
            let align = match k {
                0 => Align::Left,
                4 => Align::Right,
                _ => Align::Center,
            };
            self.text(x, bar.y + 27.0, 9.0, &format!("{db}"), DIM, align)?;
        }
        self.text(bar.x + bar.w + 56.0, bar.y + 12.0, 10.0, &format!("{gr_db:.1} dB"), VALUE, Align::Right).map(|_| ())
    }
}

/// The point at `p` (0..1) along a knob's 270 degree sweep, from the lower left (p = 0) to the lower right (p = 1),
/// at radius `r` around (cx, cy). Screen y grows downwards.
fn polar(cx: f32, cy: f32, r: f32, p: f64) -> (f32, f32) {
    let angle = (-135.0 + 270.0 * p).to_radians() as f32;
    (cx + r * angle.sin(), cy - r * angle.cos())
}
