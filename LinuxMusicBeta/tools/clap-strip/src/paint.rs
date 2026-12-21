//! Draws the channel strip's panel into a `lm_gl_core::Scene` (phase F9): sections, knobs, faders, switches, choices,
//! the live meters (output level, gain reduction) and the value text. Geometry comes from `panel::layout()`; the values from the instance.
//!
//! Layers (draw order): 1 section boxes, 2 control shapes, 3 text. Text uses the font of `text.rs`.

use lm_gl_core::{Atlas, Bounds, ContentMask, Corners, Edges, Quad, Rgba, Scene};

use crate::panel::{self, Control, Layout, Rect, Widget, FADER_TRACK_PX};
use crate::meter::{self, Frame};
use crate::params::{value_text, PARAM_COUNT};
use crate::text::{draw_label, Font, Label};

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
const RMS_LINE: Rgba = Rgba::new(0.95, 0.97, 1.0, 1.0);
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
    values: &[f64; PARAM_COUNT],
    frame: &Frame,
    font: &Font,
    atlas: &mut A,
    width: f32,
    height: f32,
    scale: f32,
) -> Result<Scene, String> {
    let mut scene = Scene::new();
    let clip = ContentMask { bounds: Bounds::new(0.0, 0.0, width, height) };
    let mut t = Painter { font, atlas, scene: &mut scene, clip: clip.bounds, s: scale };
    // from here on every coordinate is in design pixels; the Painter scales it to the window
    let width = width / scale;

    t.text(10.0, 26.0, HEADER_PX, "LM CHANNEL STRIP", TITLE, Align::Left)?;
    t.text(
        width - 10.0,
        26.0,
        LABEL_PX,
        "click, drag, wheel. Shift = fine. Double-click resets.",
        DIM,
        Align::Right,
    )?;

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
            Widget::Choice => t.choice(c, v)?,
        }
    }
    t.meter(layout.meter, frame)?;
    t.gr_bar(layout.gr_comp, frame.gr[0], "COMP GR")?;
    t.gr_bar(layout.gr_gate, frame.gr[1], "GATE GR")?;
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

    fn knob(&mut self, c: &Control, v: f64) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        let (kx, ky) = (cx, r.y + 46.0);
        let pos = panel::value_to_pos(c.id, v).clamp(0.0, 1.0);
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
        self.fit_text(cx, r.y + 88.0, VALUE_PX, &value_text(c.id, v), r.w - 4.0, VALUE)
    }

    fn fader(&mut self, c: &Control, v: f64) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        let top = r.y + 24.0;
        let bottom = top + FADER_TRACK_PX;
        self.rect(Rect { x: cx - 7.0, y: top, w: 14.0, h: FADER_TRACK_PX }, ORDER_SHAPE, TRACK, 3.0, None);
        let pos = panel::value_to_pos(c.id, v).clamp(0.0, 1.0) as f32;
        let cap_y = bottom - pos * FADER_TRACK_PX;
        self.rect(Rect { x: cx - 3.0, y: cap_y, w: 6.0, h: bottom - cap_y }, ORDER_SHAPE, FADER_LIT, 2.0, None);
        self.rect(Rect { x: cx - 16.0, y: cap_y - 6.0, w: 32.0, h: 12.0 }, ORDER_SHAPE, CAP, 3.0, None);
        self.fit_text(cx, r.y + 190.0, VALUE_PX, &value_text(c.id, v), r.w - 4.0, VALUE)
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

    fn choice(&mut self, c: &Control, v: f64) -> Result<(), String> {
        let r = c.rect;
        let cx = r.x + r.w / 2.0;
        self.fit_text(cx, r.y + 11.0, LABEL_PX, c.label, r.w - 4.0, LABEL)?;
        self.rect(Rect { x: r.x + 4.0, y: r.y + 24.0, w: r.w - 8.0, h: 22.0 }, ORDER_SHAPE, CHOICE_FILL, 3.0, Some((SECTION_BORDER, 1.0)));
        let text = value_text(c.id, v);
        self.fit_text(cx, r.y + 40.0, VALUE_PX, &text, r.w - 16.0, VALUE)
    }

    /// The output meter: two bars (L, R) with a dB scale. The bar is the peak (held 300 ms, falling 20 dB/s), the thin
    /// line inside it is the RMS. Green to -12 dBFS, amber to -3, red above.
    fn meter(&mut self, m: Rect, f: &Frame) -> Result<(), String> {
        let bar_x = m.x + 24.0;
        let bar_w = m.w - 24.0 - 56.0;
        for (k, name) in ["L", "R"].iter().enumerate() {
            let y = m.y + k as f32 * 24.0;
            self.text(m.x, y + 13.0, LABEL_PX, name, LABEL, Align::Left)?;
            let bar = Rect { x: bar_x, y, w: bar_w, h: 18.0 };
            self.rect(bar, ORDER_SHAPE, METER_OFF, 3.0, Some((SECTION_BORDER, 1.0)));
            self.level_fill(bar, meter::level_pos(f.out_peak[k]), 1.0);
            // RMS: a thin bright line in the middle of the bar
            let rms_w = (bar_w - 2.0) * meter::level_pos(f.out_rms[k]);
            if rms_w > 0.5 {
                self.rect(Rect { x: bar_x + 1.0, y: y + 7.0, w: rms_w, h: 4.0 }, ORDER_SHAPE, RMS_LINE, 0.0, None);
            }
            let txt = if f.out_peak[k] <= meter::FLOOR_DB + 0.01 { "-inf".to_string() } else { format!("{:.1}", f.out_peak[k]) };
            self.text(m.x + m.w, y + 13.0, LABEL_PX, &txt, VALUE, Align::Right)?;
        }
        for (k, v) in meter::LEVEL_MARKS.iter().enumerate() {
            let x = bar_x + bar_w * k as f32 / (meter::LEVEL_MARKS.len() - 1) as f32;
            let (align, text) = match k {
                0 => (Align::Left, format!("{v:.0}")),
                n if n == meter::LEVEL_MARKS.len() - 1 => (Align::Right, "0 dB".to_string()),
                _ => (Align::Center, format!("{v:.0}")),
            };
            self.text(x, m.y + 60.0, LABEL_PX, &text, DIM, align)?;
        }
        self.text(m.x, m.y + 78.0, LABEL_PX, "peak (bar, hold 300 ms, fall 20 dB/s) and RMS (thin line), dBFS", DIM, Align::Left)
            .map(|_| ())
    }

    /// Fills `bar` from the left to `pos` (0..1 of its width) in the level colours (green, amber from -12 dBFS, red
    /// from -3 dBFS), `alpha` scaling the colours
    fn level_fill(&mut self, bar: Rect, pos: f32, alpha: f32) {
        let (x0, w) = (bar.x + 1.0, bar.w - 2.0);
        let amber_at = meter::level_pos(-12.0);
        let red_at = meter::level_pos(-3.0);
        let mut from = 0.0f32;
        for (to, color) in [(amber_at, GREEN), (red_at, AMBER), (1.0, RED)] {
            let hi = pos.min(to);
            if hi > from {
                let c = Rgba::new(color.r * alpha, color.g * alpha, color.b * alpha, 1.0);
                self.rect(Rect { x: x0 + w * from, y: bar.y + 1.0, w: w * (hi - from), h: bar.h - 2.0 }, ORDER_SHAPE, c, 0.0, None);
            }
            from = from.max(to);
        }
    }

    /// A gain-reduction bar: 0 dB at the right edge, 20 dB at the left, filled from the right. `bar` is the bar's own
    /// area; the label is above its left end, the reading above its right end and the scale under it.
    fn gr_bar(&mut self, bar: Rect, gr_db: f32, label: &str) -> Result<(), String> {
        self.text(bar.x, bar.y - 4.0, 9.0, label, LABEL, Align::Left)?;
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
        self.text(bar.x + bar.w, bar.y - 4.0, 9.0, &format!("{gr_db:.1} dB"), VALUE, Align::Right).map(|_| ())
    }
}

/// The point at `p` (0..1) along a knob's 270 degree sweep, from the lower left (p = 0) to the lower right (p = 1),
/// at radius `r` around (cx, cy). Screen y grows downwards.
fn polar(cx: f32, cy: f32, r: f32, p: f64) -> (f32, f32) {
    let angle = (-135.0 + 270.0 * p).to_radians() as f32;
    (cx + r * angle.sin(), cy - r * angle.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_runs_from_lower_left_over_the_top_to_lower_right() {
        let (x0, y0) = polar(0.0, 0.0, 10.0, 0.0);
        let (x1, y1) = polar(0.0, 0.0, 10.0, 0.5);
        let (x2, y2) = polar(0.0, 0.0, 10.0, 1.0);
        assert!(x0 < 0.0 && y0 > 0.0, "start is lower left");
        assert!(x1.abs() < 1e-4 && y1 < 0.0, "middle is at the top");
        assert!(x2 > 0.0 && y2 > 0.0, "end is lower right");
    }
}
