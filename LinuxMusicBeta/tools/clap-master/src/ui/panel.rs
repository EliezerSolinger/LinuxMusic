//! The panel of a mastering plugin's window (phase F9 of `docs/plano-nucleo-gl-independente.md`, copied from the channel
//! strip's `panel.rs` and made generic): where each parameter sits in the window, and how mouse input turns into
//! parameter changes.
//!
//! Pure: no X, no GL. The window's event pump (`gui.rs`) turns X events into [`Input`] and applies the returned
//! [`Action`]s to the instance (`set_value`, then the CLAP output event and `request_flush`). The tests call the same
//! [`Panel::handle`], so they exercise the path the X events take.
//!
//! The layout is a list of lines; each line is a row of sections, and each section is a grid of controls (row, column,
//! width in columns). Sections of one line share its height. The places and labels come from `specs.rs`, read from the
//! project's own panels (`crates/lm-gui-plugins/src/panels/`) for their grouping and labels only.
//!
//! Controls: knobs (drag up/down, Shift for fine, wheel, double-click resets), faders (drag, same rules), switches
//! (click toggles), choices (click cycles, wheel steps). Every change is a `Begin`, `Set`, `End` gesture.

use crate::engine::{Kind, ParamDef, MAX_PARAMS};

/// Pitch of one control column, in design pixels (the window scales the whole layout by one factor)
pub const COL: f32 = 96.0;
/// Height of a knob, switch or choice cell (label on top, value text at the bottom)
pub const CELL_H: f32 = 92.0;
/// Height of a fader cell (label, track, value text)
pub const FADER_H: f32 = 200.0;
/// Track length of a fader, in pixels (the cap moves over it)
pub const FADER_TRACK_PX: f32 = 146.0;
/// Pixels of vertical drag for a knob's full range
pub const KNOB_RANGE_PX: f32 = 150.0;
/// Shift makes a drag this many times finer
const FINE: f32 = 0.1;
/// One wheel notch, as a fraction of the range (Shift: a fine notch)
const WHEEL_STEP: f64 = 0.02;
/// Two presses on the same control closer than this (ms) are a double-click
const DOUBLE_CLICK_MS: u32 = 400;
/// Inner margin of a section, the section title's height, the gap between sections and lines, the outer margin
const MARGIN: f32 = 10.0;
const TITLE_H: f32 = 30.0;
const GAP: f32 = 10.0;
/// Where the lines start (below the header line), and the narrowest window (the header needs it)
const TOP: f32 = 40.0;
const MIN_WIDTH: f32 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

/// What a control is. A choice carries its names (its index is the parameter's value)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Widget {
    Knob,
    Fader,
    Switch,
    Choice(&'static [&'static str]),
}

/// How a knob or fader maps its position to the value: linear, or logarithmic (for frequencies and times; only where
/// the range is above zero)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Lin,
    Log,
}

#[derive(Clone, Debug)]
pub struct Control {
    pub id: usize,
    pub widget: Widget,
    pub scale: Scale,
    pub label: &'static str,
    pub rect: Rect,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: &'static str,
    pub rect: Rect,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub title: &'static str,
    pub width: f32,
    pub height: f32,
    pub sections: Vec<Section>,
    pub controls: Vec<Control>,
    /// Live meters (bottom section of the SSL bus compressor, the limiter and the maximizer); empty for the others
    pub meters: Vec<MeterArea>,
}

/// What a meter area shows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterKind {
    /// One gain-reduction bar (0 to 20 dB, drawn from the right)
    Gr,
    /// Input and output level bars, and the gain-reduction bar (the maximizer)
    InOutGr,
}

#[derive(Clone, Copy, Debug)]
pub struct MeterArea {
    pub kind: MeterKind,
    pub rect: Rect,
}

impl MeterKind {
    /// Height of the area's content
    fn height(self) -> f32 {
        match self {
            MeterKind::Gr => 44.0,
            MeterKind::InOutGr => 112.0,
        }
    }
}

/// Adds a full-width section at the bottom of `l` (title `title`) holding one meter area of `kind`
pub fn add_meter_section(l: &mut Layout, title: &'static str, kind: MeterKind) {
    let y = l.height - MARGIN + GAP;
    let w = l.width - 2.0 * MARGIN;
    let h = TITLE_H + kind.height() + MARGIN;
    l.sections.push(Section { title, rect: Rect { x: MARGIN, y, w, h } });
    l.meters.push(MeterArea { kind, rect: Rect { x: 2.0 * MARGIN, y: y + TITLE_H, w: w - 2.0 * MARGIN, h: kind.height() } });
    l.height = y + h + MARGIN;
}

/// One control in a section's grid: its parameter, widget, label, cell (row, column) and width in columns
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub id: usize,
    pub widget: Widget,
    pub scale: Scale,
    pub label: &'static str,
    pub row: usize,
    pub col: usize,
    pub span: usize,
}

/// A section: its title and its controls
#[derive(Clone, Copy, Debug)]
pub struct SectionSpec {
    pub title: &'static str,
    pub items: &'static [Item],
}

/// Height of a grid row: a row with a fader is a fader row
fn item_h(i: &Item) -> f32 {
    if i.widget == Widget::Fader { FADER_H } else { CELL_H }
}

/// Builds the layout of a window from its lines. Sections of a line share the line's height; each row of a section is as
/// tall as its tallest control.
pub fn build(title: &'static str, lines: &[&[SectionSpec]]) -> Layout {
    let mut sections = Vec::new();
    let mut controls = Vec::new();
    let mut y = TOP;
    let mut width: f32 = 0.0;
    for line in lines {
        // each section's rows and content size
        let mut prepared = Vec::new();
        let mut line_h: f32 = 0.0;
        for s in line.iter() {
            let cols = s.items.iter().map(|i| i.col + i.span).max().unwrap_or(1).max(1);
            let rows = s.items.iter().map(|i| i.row + 1).max().unwrap_or(1);
            let mut row_h = vec![0.0f32; rows];
            for i in s.items {
                row_h[i.row] = row_h[i.row].max(item_h(i));
            }
            let content_h: f32 = row_h.iter().sum();
            let h = TITLE_H + content_h + MARGIN;
            line_h = line_h.max(h);
            prepared.push((s, cols, row_h, cols as f32 * COL + 2.0 * MARGIN));
        }
        let mut x = MARGIN;
        for (s, _cols, row_h, w) in prepared {
            sections.push(Section { title: s.title, rect: Rect { x, y, w, h: line_h } });
            let (cx, cy) = (x + MARGIN, y + TITLE_H);
            for i in s.items {
                let top: f32 = row_h[..i.row].iter().sum();
                controls.push(Control {
                    id: i.id,
                    widget: i.widget,
                    scale: i.scale,
                    label: i.label,
                    rect: Rect { x: cx + i.col as f32 * COL, y: cy + top, w: i.span as f32 * COL, h: row_h[i.row] },
                });
            }
            x += w + GAP;
        }
        width = width.max(x);
        y += line_h + GAP;
    }
    // the header (title and the help line) needs this much width
    let width = (width + MARGIN - GAP).max(MIN_WIDTH);
    let height = y - GAP + MARGIN;
    Layout { title, width, height, sections, controls, meters: Vec::new() }
}

/// Whether a scale is logarithmic for this parameter (it must have a range above zero)
fn log_ok(def: &ParamDef, scale: Scale) -> bool {
    scale == Scale::Log && def.min > 0.0 && def.max > def.min
}

/// Knob or fader position (0..1) of a value, on the control's scale
pub fn value_to_pos(def: &ParamDef, scale: Scale, value: f64) -> f64 {
    if log_ok(def, scale) {
        (value / def.min).ln() / (def.max / def.min).ln()
    } else {
        (value - def.min) / (def.max - def.min)
    }
}

/// The value of a knob or fader position (0..1), normalized to the parameter's range
pub fn pos_to_value(def: &ParamDef, scale: Scale, pos: f64) -> f64 {
    let p = pos.clamp(0.0, 1.0);
    let v = if log_ok(def, scale) { def.min * (def.max / def.min).powf(p) } else { def.min + p * (def.max - def.min) };
    v.clamp(def.min, def.max)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// A button press at (x, y) in window pixels, at `time_ms` (the X event's time)
    Press { x: f32, y: f32, time_ms: u32, shift: bool },
    Motion { x: f32, y: f32, shift: bool },
    Release { x: f32, y: f32 },
    /// A wheel notch (X buttons 4 and 5)
    Wheel { x: f32, y: f32, up: bool, shift: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// A gesture starts on this parameter (the host records automation from here)
    Begin(usize),
    /// The parameter takes this value (already normalized to its range)
    Set(usize, f64),
    /// The gesture ends
    End(usize),
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    id: usize,
    start_y: f32,
    start_pos: f64,
}

pub struct Panel {
    pub kind: Kind,
    pub layout: Layout,
    /// Device pixels per design pixel (the layout is in design pixels; the mouse is in device pixels)
    ui_scale: f32,
    /// The parameters of the plugin (ranges, defaults)
    table: &'static [ParamDef],
    drag: Option<Drag>,
    last_press: Option<(usize, u32)>,
}

impl Panel {
    pub fn new(kind: Kind) -> Self {
        Self { kind, layout: crate::ui::specs::layout(kind), ui_scale: 1.0, table: kind.params(), drag: None, last_press: None }
    }

    /// Sets the scale of the window (device pixels per design pixel); the mouse input is divided by it
    pub fn set_ui_scale(&mut self, s: f32) {
        if s.is_finite() && s > 0.0 {
            self.ui_scale = s;
        }
    }

    pub fn ui_scale(&self) -> f32 {
        self.ui_scale
    }

    /// The control under (x, y), if any (design pixels)
    pub fn control_at(&self, x: f32, y: f32) -> Option<&Control> {
        self.layout.controls.iter().find(|c| c.rect.contains(x, y))
    }

    /// The parameter the mouse is dragging, if any
    pub fn dragging(&self) -> Option<usize> {
        self.drag.map(|d| d.id)
    }

    /// Handles one mouse input. `values` are the current parameter values (the host's and the window's are the same:
    /// the window keeps no value of its own). Returns the actions to apply, in order.
    pub fn handle(&mut self, input: Input, values: &[f64]) -> Vec<Action> {
        // device pixels to design pixels, so the hit areas and the drag distances follow the scale
        let k = 1.0 / self.ui_scale;
        let input = match input {
            Input::Press { x, y, time_ms, shift } => Input::Press { x: x * k, y: y * k, time_ms, shift },
            Input::Motion { x, y, shift } => Input::Motion { x: x * k, y: y * k, shift },
            Input::Release { x, y } => Input::Release { x: x * k, y: y * k },
            Input::Wheel { x, y, up, shift } => Input::Wheel { x: x * k, y: y * k, up, shift },
        };
        match input {
            Input::Press { x, y, time_ms, shift: _ } => self.press(x, y, time_ms, values),
            Input::Motion { x, y, shift } => self.motion(x, y, shift, values),
            Input::Release { .. } => self.release(),
            Input::Wheel { x, y, up, shift } => self.wheel(x, y, up, shift, values),
        }
    }

    fn press(&mut self, x: f32, y: f32, time_ms: u32, values: &[f64]) -> Vec<Action> {
        // a release that never came (the pointer left the window): end that gesture first
        let mut out = self.release();
        let Some(c) = self.control_at(x, y).cloned() else { return out };
        match c.widget {
            Widget::Switch => {
                let v = values[c.id];
                out.extend([Action::Begin(c.id), Action::Set(c.id, 1.0 - v.round()), Action::End(c.id)]);
            }
            Widget::Choice(names) => {
                out.extend([Action::Begin(c.id), Action::Set(c.id, next_choice(names.len(), values[c.id], 1)), Action::End(c.id)]);
            }
            Widget::Knob | Widget::Fader => {
                let double = matches!(self.last_press, Some((id, t)) if id == c.id && time_ms.wrapping_sub(t) < DOUBLE_CLICK_MS);
                if double {
                    self.last_press = None;
                    out.extend([Action::Begin(c.id), Action::Set(c.id, self.table[c.id].default), Action::End(c.id)]);
                } else {
                    self.last_press = Some((c.id, time_ms));
                    let start_pos = value_to_pos(&self.table[c.id], c.scale, values[c.id]);
                    self.drag = Some(Drag { id: c.id, start_y: y, start_pos });
                    out.push(Action::Begin(c.id));
                }
            }
        }
        out
    }

    fn motion(&mut self, _x: f32, y: f32, shift: bool, values: &[f64]) -> Vec<Action> {
        let Some(d) = self.drag else { return Vec::new() };
        let scale = if shift { FINE } else { 1.0 };
        let (range, sc) = match self.control_of(d.id) {
            Some(c) => (if c.widget == Widget::Fader { FADER_TRACK_PX } else { KNOB_RANGE_PX }, c.scale),
            None => (KNOB_RANGE_PX, Scale::Lin),
        };
        let pos = d.start_pos + f64::from((d.start_y - y) * scale / range);
        let value = pos_to_value(&self.table[d.id], sc, pos);
        if (value - values[d.id]).abs() > 1e-12 {
            vec![Action::Set(d.id, value)]
        } else {
            Vec::new()
        }
    }

    fn release(&mut self) -> Vec<Action> {
        match self.drag.take() {
            Some(d) => vec![Action::End(d.id)],
            None => Vec::new(),
        }
    }

    fn wheel(&mut self, x: f32, y: f32, up: bool, shift: bool, values: &[f64]) -> Vec<Action> {
        let Some(c) = self.control_at(x, y).cloned() else { return Vec::new() };
        let value = match c.widget {
            Widget::Switch => 1.0 - values[c.id].round(),
            Widget::Choice(names) => next_choice(names.len(), values[c.id], if up { -1 } else { 1 }),
            Widget::Knob | Widget::Fader => {
                let step = WHEEL_STEP * if shift { FINE as f64 } else { 1.0 };
                let def = &self.table[c.id];
                let pos = value_to_pos(def, c.scale, values[c.id]) + if up { step } else { -step };
                pos_to_value(def, c.scale, pos)
            }
        };
        vec![Action::Begin(c.id), Action::Set(c.id, value), Action::End(c.id)]
    }

    fn control_of(&self, id: usize) -> Option<&Control> {
        self.layout.controls.iter().find(|c| c.id == id)
    }
}

/// The next value of a stepped choice (`step` = 1 or -1), wrapping around its `n` names
fn next_choice(n: usize, value: f64, step: i64) -> f64 {
    let n = n.max(1) as i64;
    let cur = value.round() as i64;
    (cur + step).rem_euclid(n) as f64
}

/// Smallest scale a resize may reach (the interface at 60% of its design size)
pub const MIN_SCALE: f32 = 0.6;
/// Largest window side accepted, in pixels
pub const MAX_SIDE: u32 = 4096;
/// Share of the screen's height and width a new window may take
pub const SCREEN_H_SHARE: f32 = 0.90;
pub const SCREEN_W_SHARE: f32 = 0.98;

/// The uniform scale that makes a `design` interface fit a `w` x `h` window (the aspect ratio is kept; the
/// limiting side decides)
pub fn fit_scale(design: (u32, u32), w: u32, h: u32) -> f32 {
    (w as f32 / design.0 as f32).min(h as f32 / design.1 as f32)
}

/// The default window size: the design size, or smaller (same aspect ratio) so that it takes at most 90% of the
/// screen's height and 98% of its width
pub fn size_for_screen(design: (u32, u32), screen: (u32, u32)) -> (u32, u32) {
    let s = (SCREEN_H_SHARE * screen.1 as f32 / design.1 as f32)
        .min(SCREEN_W_SHARE * screen.0 as f32 / design.0 as f32)
        .min(1.0);
    size_at(design, s)
}

/// The window size of the design at scale `s`
pub fn size_at(design: (u32, u32), s: f32) -> (u32, u32) {
    ((design.0 as f32 * s).round().max(1.0) as u32, (design.1 as f32 * s).round().max(1.0) as u32)
}

/// The size nearest to a requested `w` x `h` that keeps the aspect ratio, is not below `MIN_SCALE` and fits `MAX_SIDE`
pub fn adjust_size(design: (u32, u32), w: u32, h: u32) -> (u32, u32) {
    let max_s = (MAX_SIDE as f32 / design.0 as f32).min(MAX_SIDE as f32 / design.1 as f32);
    // rounding to whole pixels can move the limiting side by one pixel: repeat until the size is stable
    let mut size = size_at(design, fit_scale(design, w, h).clamp(MIN_SCALE, max_s));
    for _ in 0..4 {
        let next = size_at(design, fit_scale(design, size.0, size.1).clamp(MIN_SCALE, max_s));
        if next == size {
            break;
        }
        size = next;
    }
    size
}

/// Whether two controls of the layout overlap (the layout test checks there are none)
pub fn any_overlap(layout: &Layout) -> Option<(usize, usize)> {
    for (i, a) in layout.controls.iter().enumerate() {
        for b in layout.controls.iter().skip(i + 1) {
            if a.rect.overlaps(&b.rect) {
                return Some((a.id, b.id));
            }
        }
    }
    None
}

/// Every control's parameter id is below the plugin's count (checked by the layout tests)
pub fn ids_in_range(layout: &Layout, count: usize) -> bool {
    layout.controls.iter().all(|c| c.id < count && c.id < MAX_PARAMS)
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    fn ratio(d: (u32, u32), w: u32, h: u32) -> f32 {
        (w as f32 / h as f32) / (d.0 as f32 / d.1 as f32)
    }

    #[test]
    fn default_size_fits_the_screen_and_keeps_the_ratio() {
        for kind in [Kind::Ssl, Kind::Pultec, Kind::Limiter, Kind::Maximizer, Kind::Master] {
            let d = crate::ui::specs::default_size(kind);
            assert_eq!(size_for_screen(d, (3840, 2160)), d);
            let (w, h) = size_for_screen(d, (1366, 768));
            assert!(h as f32 <= 0.9 * 768.0 + 1.0 && w as f32 <= 0.98 * 1366.0 + 1.0, "{kind:?} {w}x{h}");
            assert!((ratio(d, w, h) - 1.0).abs() < 0.02, "{kind:?}");
        }
        let d = (2000, 1000);
        let (w, h) = size_for_screen(d, (1000, 2000));
        assert!(w as f32 <= 0.98 * 1000.0 + 1.0 && (ratio(d, w, h) - 1.0).abs() < 0.01);
    }

    #[test]
    fn adjust_size_keeps_the_ratio_and_the_minimum() {
        for kind in [Kind::Ssl, Kind::Limiter, Kind::Maximizer] {
            let d = crate::ui::specs::default_size(kind);
            for (w, h) in [(800, 500), (1000, 900), (300, 300), (5000, 100), (d.0, d.1)] {
                let (aw, ah) = adjust_size(d, w, h);
                assert!((ratio(d, aw, ah) - 1.0).abs() < 0.02, "{kind:?} {w}x{h} -> {aw}x{ah}");
                assert!(aw as f32 >= d.0 as f32 * MIN_SCALE - 1.0 && ah as f32 >= d.1 as f32 * MIN_SCALE - 1.0);
                assert!(aw <= MAX_SIDE && ah <= MAX_SIDE);
            }
            assert_eq!(adjust_size(d, d.0, d.1), d);
            let once = adjust_size(d, 777, 555);
            assert_eq!(adjust_size(d, once.0, once.1), once);
        }
    }

    #[test]
    fn hit_test_and_drag_follow_the_scale() {
        for kind in [Kind::Ssl, Kind::Limiter, Kind::Master] {
            let mut p = Panel::new(kind);
            p.set_ui_scale(0.7);
            let c = p.layout.controls.iter().find(|c| c.widget == Widget::Knob).unwrap().clone();
            let n = kind.params().len();
            let values: Vec<f64> = kind.params().iter().map(|d| d.default).collect();
            assert_eq!(values.len(), n);
            let (cx, cy) = ((c.rect.x + c.rect.w / 2.0) * 0.7, (c.rect.y + c.rect.h / 2.0) * 0.7);
            let a = p.handle(Input::Press { x: cx, y: cy, time_ms: 0, shift: false }, &values);
            assert_eq!(a, vec![Action::Begin(c.id)], "{kind:?}");
            let moved = p.handle(Input::Motion { x: cx, y: cy - 40.0, shift: false }, &values);
            let Some(Action::Set(_, v)) = moved.first().copied() else { panic!("no change") };
            let mut q = Panel::new(kind);
            q.handle(Input::Press { x: cx / 0.7, y: cy / 0.7, time_ms: 0, shift: false }, &values);
            let m1 = q.handle(Input::Motion { x: cx / 0.7, y: cy / 0.7 - 40.0 / 0.7, shift: false }, &values);
            let Some(Action::Set(_, v1)) = m1.first().copied() else { panic!("no change") };
            assert!((v - v1).abs() < 1e-9, "{kind:?}: same drag in design pixels");
            p.handle(Input::Release { x: 0.0, y: 0.0 }, &values);
            // just inside and just outside the control's left edge, in device pixels
            assert!(p.handle(Input::Press { x: (c.rect.x + 1.0) * 0.7, y: (c.rect.y + 1.0) * 0.7, time_ms: 10_000, shift: false }, &values).contains(&Action::Begin(c.id)));
            p.handle(Input::Release { x: 0.0, y: 0.0 }, &values);
            assert!(!p.handle(Input::Press { x: (c.rect.x - 2.0) * 0.7, y: (c.rect.y + 1.0) * 0.7, time_ms: 20_000, shift: false }, &values).contains(&Action::Begin(c.id)));
        }
    }
}
