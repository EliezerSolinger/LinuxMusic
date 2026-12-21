//! The channel strip's panel (phase F9): where each of the 40 parameters sits in the window, and how mouse input
//! turns into parameter changes.
//!
//! Pure: no X, no GL. The window's event pump (`gui.rs`) turns X events into [`Input`] and applies the returned
//! [`Action`]s to the instance (`set_value`, then the CLAP output event and `request_flush`). The tests call the
//! same [`Panel::handle`], so they exercise the path the X events take.
//!
//! Sections follow the app's strip (`crates/lm-gui/src/pages/mixing/ssl.rs`, read for labels and grouping only):
//! INPUT, FILTERS, EQUALISER (four bands: fader for the gain, knob for the frequency, knob or switch for Q or bell),
//! COMPRESSOR, GATE and OUTPUT (the live level meter); the compressor and the gate also hold a gain-reduction bar.
//!
//! Controls: knobs (drag up/down, Shift for fine, wheel, double-click resets), faders (drag, same rules), switches
//! (click toggles), choices (click cycles, wheel steps). Every change is a `Begin`, `Set`, `End` gesture.

use crate::params::{self, Kind, PARAMS, PARAM_COUNT};

/// Pitch of one control column, in design pixels (the window scales the whole layout by one factor)
const COL: f32 = 96.0;
/// Height of a knob, switch or choice cell (label on top, value text at the bottom)
const CELL_H: f32 = 92.0;
/// Height of a fader cell (label, track, value text)
const FADER_H: f32 = 200.0;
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
/// Space around the content of a section, and the title height
const MARGIN: f32 = 10.0;
const TITLE_H: f32 = 30.0;
/// Where the panels start (below the header line)
const TOP: f32 = 40.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widget {
    Knob,
    Fader,
    Switch,
    Choice,
}

#[derive(Clone, Debug)]
pub struct Control {
    pub id: usize,
    pub widget: Widget,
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
    pub width: f32,
    pub height: f32,
    pub sections: Vec<Section>,
    pub controls: Vec<Control>,
    /// The output meter's area (two bars, L and R, with a dB scale)
    pub meter: Rect,
    /// The compressor's gain-reduction bar (0 to 20 dB, from the right), with its label and scale around it
    pub gr_comp: Rect,
    /// The gate's gain-reduction bar
    pub gr_gate: Rect,
}


/// The window's size with the default layout (the design size, scale 1)
pub fn default_size() -> (u32, u32) {
    let l = layout();
    (l.width.ceil() as u32, l.height.ceil() as u32)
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

/// One control as placed in its section, relative to the section's content origin
struct Spec {
    id: usize,
    widget: Widget,
    label: &'static str,
    x: f32,
    y: f32,
    w: f32,
}

fn knob(id: usize, label: &'static str, x: f32, y: f32) -> Spec {
    Spec { id, widget: Widget::Knob, label, x, y, w: COL }
}
fn switch(id: usize, label: &'static str, x: f32, y: f32) -> Spec {
    Spec { id, widget: Widget::Switch, label, x, y, w: COL }
}
fn choice(id: usize, label: &'static str, x: f32, y: f32, w: f32) -> Spec {
    Spec { id, widget: Widget::Choice, label, x, y, w }
}
fn fader(id: usize, label: &'static str, x: f32, y: f32) -> Spec {
    Spec { id, widget: Widget::Fader, label, x, y, w: COL }
}

fn spec_h(s: &Spec) -> f32 {
    if s.widget == Widget::Fader { FADER_H } else { CELL_H }
}

/// Places a section at (x, y): its controls are laid out in its content area, and its size follows them
fn section(sections: &mut Vec<Section>, controls: &mut Vec<Control>, title: &'static str, x: f32, y: f32, specs: Vec<Spec>) {
    let content_w = specs.iter().map(|s| s.x + s.w).fold(0.0, f32::max);
    let content_h = specs.iter().map(|s| s.y + spec_h(s)).fold(0.0, f32::max);
    sections.push(Section {
        title,
        rect: Rect { x, y, w: content_w + 2.0 * MARGIN, h: TITLE_H + content_h + MARGIN },
    });
    let (cx, cy) = (x + MARGIN, y + TITLE_H);
    for s in specs {
        controls.push(Control {
            id: s.id,
            widget: s.widget,
            label: s.label,
            rect: Rect { x: cx + s.x, y: cy + s.y, w: s.w, h: spec_h(&s) },
        });
    }
}

/// The panel. Built once; the sizes and positions do not change while the window is open.
pub fn layout() -> Layout {
    use params::id::*;
    let mut sections = Vec::new();
    let mut controls = Vec::new();

    // row 1, left: INPUT (308 wide)
    section(
        &mut sections,
        &mut controls,
        "INPUT",
        10.0,
        TOP,
        vec![
            knob(GAIN, "GAIN", 0.0, 0.0),
            choice(DRIVE, "DRIVE", COL, 0.0, 2.0 * COL),
            switch(PAD, "PAD -20", 0.0, CELL_H),
            switch(REALISTIC, "REALISTIC", COL, CELL_H),
        ],
    );
    // row 1, middle: FILTERS (404 wide)
    section(
        &mut sections,
        &mut controls,
        "FILTERS",
        328.0,
        TOP,
        vec![
            knob(HIGH_PASS, "HPF", 0.0, 0.0),
            switch(HIGH_PASS_IN, "HPF IN", COL, 0.0),
            knob(LOW_PASS, "LPF", 2.0 * COL, 0.0),
            switch(LOW_PASS_IN, "LPF IN", 3.0 * COL, 0.0),
            knob(MONO_BASS, "MONO BASS", 0.0, CELL_H),
            knob(MONO_BASS_FREQUENCY, "BASS FREQ", COL, CELL_H),
            switch(PRE_EQ, "PRE EQ", 2.0 * COL, CELL_H),
            switch(SPLIT, "SPLIT", 3.0 * COL, CELL_H),
        ],
    );
    // right: EQUALISER (404 wide, 624 tall): IN and SERIES on top, then four bands as columns HF, HMF, LMF, LF
    section(
        &mut sections,
        &mut controls,
        "EQUALISER",
        742.0,
        TOP,
        vec![
            switch(EQ_ON, "EQ IN", 0.0, 0.0),
            choice(EQ_SERIES, "SERIES", COL, 0.0, 2.0 * COL),
            fader(HF_GAIN, "HF GAIN", 0.0, CELL_H),
            knob(HF_FREQUENCY, "HF FREQ", 0.0, FADER_H + CELL_H),
            switch(HF_BELL, "BELL", 0.0, FADER_H + 2.0 * CELL_H),
            fader(HMF_GAIN, "HMF GAIN", COL, CELL_H),
            knob(HMF_FREQUENCY, "HMF FREQ", COL, FADER_H + CELL_H),
            knob(HMF_Q, "Q", COL, FADER_H + 2.0 * CELL_H),
            switch(HMF_X3, "X3", COL, FADER_H + 3.0 * CELL_H),
            fader(LMF_GAIN, "LMF GAIN", 2.0 * COL, CELL_H),
            knob(LMF_FREQUENCY, "LMF FREQ", 2.0 * COL, FADER_H + CELL_H),
            knob(LMF_Q, "Q", 2.0 * COL, FADER_H + 2.0 * CELL_H),
            switch(LMF_DIV3, "/3", 2.0 * COL, FADER_H + 3.0 * CELL_H),
            fader(LF_GAIN, "LF GAIN", 3.0 * COL, CELL_H),
            knob(LF_FREQUENCY, "LF FREQ", 3.0 * COL, FADER_H + CELL_H),
            switch(LF_BELL, "BELL", 3.0 * COL, FADER_H + 2.0 * CELL_H),
        ],
    );
    // row 2, left: COMPRESSOR and GATE (308 wide each), below INPUT and FILTERS
    let row1_bottom = sections.iter().filter(|s| s.rect.y < FADER_H && s.rect.x < 700.0).map(|s| s.rect.y + s.rect.h).fold(0.0, f32::max);
    let row2 = row1_bottom + MARGIN;
    section(
        &mut sections,
        &mut controls,
        "COMPRESSOR",
        10.0,
        row2,
        vec![
            knob(COMP_AMOUNT, "THRESHOLD", 0.0, 0.0),
            knob(COMP_RATIO, "RATIO", COL, 0.0),
            knob(COMP_RELEASE, "RELEASE", 2.0 * COL, 0.0),
            choice(COMP_MODEL, "MODEL", 0.0, CELL_H, 2.0 * COL),
            choice(COMP_SPEED, "SPEED", 2.0 * COL, CELL_H, COL),
            switch(COMP_FAST, "F ATT", 0.0, 2.0 * CELL_H),
        ],
    );
    section(
        &mut sections,
        &mut controls,
        "GATE",
        328.0,
        row2,
        vec![
            knob(GATE_THRESHOLD, "THRESHOLD", 0.0, 0.0),
            knob(GATE_RANGE, "RANGE", COL, 0.0),
            knob(GATE_RELEASE, "RELEASE", 2.0 * COL, 0.0),
            choice(GATE_MODE, "MODE", 0.0, CELL_H, 2.0 * COL),
            switch(GATE_FAST, "F ATT", 2.0 * COL, CELL_H),
            switch(GATE_EXPANDER, "EXPAND", 0.0, 2.0 * CELL_H),
        ],
    );
    // the gain-reduction bars sit in the free lower half of the last row of the COMPRESSOR and GATE sections (their
    // F ATT and EXPAND switches take the first column only), so the window does not grow
    let mut gr_rects = Vec::new();
    for title in ["COMPRESSOR", "GATE"] {
        let s = sections.iter().find(|s| s.title == title).expect("section");
        let (cx, cy) = (s.rect.x + MARGIN, s.rect.y + TITLE_H);
        gr_rects.push(Rect { x: cx + COL + 4.0, y: cy + 2.0 * CELL_H + 34.0, w: 2.0 * COL - 8.0, h: 14.0 });
    }
    // row 3: OUTPUT (722 wide, 130 tall): the level meter, no parameters
    let row2_bottom = sections.iter().filter(|s| s.rect.x < 700.0 && s.rect.y >= row2 - 0.5).map(|s| s.rect.y + s.rect.h).fold(0.0, f32::max);
    let row3 = row2_bottom + MARGIN;
    let meter_h = 84.0;
    let output_h = TITLE_H + meter_h + MARGIN;
    sections.push(Section { title: "OUTPUT", rect: Rect { x: 10.0, y: row3, w: 722.0, h: output_h } });
    let meter = Rect { x: 20.0, y: row3 + TITLE_H, w: 700.0, h: meter_h };

    let width = sections.iter().map(|s| s.rect.x + s.rect.w).fold(0.0, f32::max) + MARGIN;
    let height = sections.iter().map(|s| s.rect.y + s.rect.h).fold(0.0, f32::max) + MARGIN;
    Layout { width, height, sections, controls, meter, gr_comp: gr_rects[0], gr_gate: gr_rects[1] }
}

/// Whether a parameter is shown on a logarithmic scale (frequencies and times, as the app's knobs are)
pub fn is_log(id: usize) -> bool {
    matches!(PARAMS[id].unit, "Hz" | "s")
}

/// Knob or fader position (0..1) of a value
pub fn value_to_pos(id: usize, value: f64) -> f64 {
    let d = &PARAMS[id];
    if is_log(id) {
        (value / d.min).ln() / (d.max / d.min).ln()
    } else {
        (value - d.min) / (d.max - d.min)
    }
}

/// The value of a knob or fader position (0..1), normalized to the parameter's range
pub fn pos_to_value(id: usize, pos: f64) -> f64 {
    let d = &PARAMS[id];
    let p = pos.clamp(0.0, 1.0);
    let v = if is_log(id) { d.min * (d.max / d.min).powf(p) } else { d.min + p * (d.max - d.min) };
    params::normalize(id, v)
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
    pub layout: Layout,
    /// Device pixels per design pixel (the layout is in design pixels; the mouse is in device pixels)
    ui_scale: f32,
    drag: Option<Drag>,
    last_press: Option<(usize, u32)>,
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}

impl Panel {
    pub fn new() -> Self {
        Self { layout: layout(), ui_scale: 1.0, drag: None, last_press: None }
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

    /// Handles one mouse input. `values` are the current parameter values (the host's and the window's are the
    /// same: the window keeps no value of its own). Returns the actions to apply, in order.
    pub fn handle(&mut self, input: Input, values: &[f64; PARAM_COUNT]) -> Vec<Action> {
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

    fn press(&mut self, x: f32, y: f32, time_ms: u32, values: &[f64; PARAM_COUNT]) -> Vec<Action> {
        // a release that never came (the pointer left the window): end that gesture first
        let mut out = self.release();
        let Some(c) = self.control_at(x, y).cloned() else { return out };
        match c.widget {
            Widget::Switch => {
                let v = values[c.id];
                out.extend([Action::Begin(c.id), Action::Set(c.id, 1.0 - v.round()), Action::End(c.id)]);
            }
            Widget::Choice => {
                out.extend([Action::Begin(c.id), Action::Set(c.id, next_choice(c.id, values[c.id], 1)), Action::End(c.id)]);
            }
            Widget::Knob | Widget::Fader => {
                let double = matches!(self.last_press, Some((id, t)) if id == c.id && time_ms.wrapping_sub(t) < DOUBLE_CLICK_MS);
                if double {
                    self.last_press = None;
                    out.extend([Action::Begin(c.id), Action::Set(c.id, PARAMS[c.id].default), Action::End(c.id)]);
                } else {
                    self.last_press = Some((c.id, time_ms));
                    self.drag = Some(Drag { id: c.id, start_y: y, start_pos: value_to_pos(c.id, values[c.id]) });
                    out.push(Action::Begin(c.id));
                }
            }
        }
        out
    }

    fn motion(&mut self, _x: f32, y: f32, shift: bool, values: &[f64; PARAM_COUNT]) -> Vec<Action> {
        let Some(d) = self.drag else { return Vec::new() };
        let scale = if shift { FINE } else { 1.0 };
        let range = match self.widget_of(d.id) {
            Widget::Fader => FADER_TRACK_PX,
            _ => KNOB_RANGE_PX,
        };
        let pos = d.start_pos + f64::from((d.start_y - y) * scale / range);
        let value = pos_to_value(d.id, pos);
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

    fn wheel(&mut self, x: f32, y: f32, up: bool, shift: bool, values: &[f64; PARAM_COUNT]) -> Vec<Action> {
        let Some(c) = self.control_at(x, y).cloned() else { return Vec::new() };
        let value = match c.widget {
            Widget::Switch => 1.0 - values[c.id].round(),
            Widget::Choice => next_choice(c.id, values[c.id], if up { -1 } else { 1 }),
            Widget::Knob | Widget::Fader => {
                let step = WHEEL_STEP * if shift { FINE as f64 } else { 1.0 };
                let pos = value_to_pos(c.id, values[c.id]) + if up { step } else { -step };
                pos_to_value(c.id, pos)
            }
        };
        vec![Action::Begin(c.id), Action::Set(c.id, value), Action::End(c.id)]
    }

    fn widget_of(&self, id: usize) -> Widget {
        self.layout.controls.iter().find(|c| c.id == id).map_or(Widget::Knob, |c| c.widget)
    }
}

/// The next value of a stepped parameter (`step` = 1 or -1), wrapping around its choices
fn next_choice(id: usize, value: f64, step: i64) -> f64 {
    let n = match PARAMS[id].kind {
        Kind::Choice(names) => names.len() as i64,
        _ => 2,
    };
    let cur = value.round() as i64;
    (cur + step).rem_euclid(n) as f64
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ratio(d: (u32, u32), w: u32, h: u32) -> f32 {
        (w as f32 / h as f32) / (d.0 as f32 / d.1 as f32)
    }

    #[test]
    fn default_size_fits_the_screen_and_keeps_the_ratio() {
        let d = default_size();
        // a big screen: the design size, unchanged
        assert_eq!(size_for_screen(d, (1920, 1080)), d);
        // 1366x768: at most 90% of the height and 98% of the width
        let (w, h) = size_for_screen(d, (1366, 768));
        assert!(h as f32 <= 0.9 * 768.0 + 1.0 && w as f32 <= 0.98 * 1366.0 + 1.0, "{w}x{h}");
        assert!(w < d.0 && h < d.1);
        assert!((ratio(d, w, h) - 1.0).abs() < 0.01);
        // a screen narrower than tall: the width decides
        let (w, h) = size_for_screen(d, (800, 1200));
        assert!(w as f32 <= 0.98 * 800.0 + 1.0);
        assert!((ratio(d, w, h) - 1.0).abs() < 0.01);
    }

    #[test]
    fn adjust_size_keeps_the_ratio_and_the_minimum() {
        let d = default_size();
        for (w, h) in [(800, 500), (1000, 900), (300, 300), (5000, 100), (d.0, d.1), (d.0 * 2, d.1 / 2)] {
            let (aw, ah) = adjust_size(d, w, h);
            assert!((ratio(d, aw, ah) - 1.0).abs() < 0.01, "{w}x{h} -> {aw}x{ah}");
            assert!(aw as f32 >= d.0 as f32 * MIN_SCALE - 1.0 && ah as f32 >= d.1 as f32 * MIN_SCALE - 1.0);
            assert!(aw <= MAX_SIDE && ah <= MAX_SIDE);
        }
        assert_eq!(adjust_size(d, d.0, d.1), d);
        // the limiting side decides: a wide request is cut by its height
        let (aw, ah) = adjust_size(d, 5000, d.1 * 7 / 10);
        assert!(ah <= d.1 * 7 / 10 + 1 && aw < 5000);
        // adjusting twice changes nothing
        let once = adjust_size(d, 777, 555);
        assert_eq!(adjust_size(d, once.0, once.1), once);
    }

    #[test]
    fn fit_scale_is_the_limiting_side() {
        let d = (1000, 500);
        assert!((fit_scale(d, 500, 500) - 0.5).abs() < 1e-6);
        assert!((fit_scale(d, 2000, 600) - 1.2).abs() < 1e-6);
    }

    #[test]
    fn hit_test_follows_the_scale() {
        use params::id::HIGH_PASS;
        let mut p = Panel::new();
        p.set_ui_scale(0.7);
        let c = p.layout.controls.iter().find(|c| c.id == HIGH_PASS).unwrap().rect;
        let (cx, cy) = ((c.x + c.w / 2.0) * 0.7, (c.y + c.h / 2.0) * 0.7);
        let values = [0.0; PARAM_COUNT];
        let a = p.handle(Input::Press { x: cx, y: cy, time_ms: 0, shift: false }, &values);
        assert_eq!(a, vec![Action::Begin(HIGH_PASS)]);
        // a drag of 40 device pixels = 40/0.7 design pixels
        let moved = p.handle(Input::Motion { x: cx, y: cy - 40.0, shift: false }, &values);
        let Some(Action::Set(_, v)) = moved.first().copied() else { panic!("no change") };
        let mut q = Panel::new();
        q.handle(Input::Press { x: cx / 0.7, y: cy / 0.7, time_ms: 0, shift: false }, &values);
        let moved1 = q.handle(Input::Motion { x: cx / 0.7, y: cy / 0.7 - 40.0 / 0.7, shift: false }, &values);
        let Some(Action::Set(_, v1)) = moved1.first().copied() else { panic!("no change") };
        assert!((v - v1).abs() < 1e-9, "same drag in design pixels");
        // the same device point at scale 1 is another place (the control is not there)
        p.handle(Input::Release { x: 0.0, y: 0.0 }, &values);
        let mut unscaled = Panel::new();
        let a = unscaled.handle(Input::Press { x: cx, y: cy, time_ms: 0, shift: false }, &values);
        assert_ne!(a, vec![Action::Begin(HIGH_PASS)]);
        // the edge of the control, just inside and just outside, in device pixels
        let mut e = Panel::new();
        e.set_ui_scale(0.7);
        assert!(e.handle(Input::Press { x: (c.x + 1.0) * 0.7, y: (c.y + 1.0) * 0.7, time_ms: 0, shift: false }, &values).contains(&Action::Begin(HIGH_PASS)));
        e.handle(Input::Release { x: 0.0, y: 0.0 }, &values);
        assert!(!e.handle(Input::Press { x: (c.x - 2.0) * 0.7, y: (c.y + 1.0) * 0.7, time_ms: 0, shift: false }, &values).contains(&Action::Begin(HIGH_PASS)));
    }

    #[test]
    fn log_mapping_round_trips() {
        for id in [params::id::HIGH_PASS, params::id::LOW_PASS, params::id::GATE_RELEASE] {
            for p in [0.0, 0.25, 0.5, 0.9, 1.0] {
                let v = pos_to_value(id, p);
                assert!((value_to_pos(id, v) - p).abs() < 1e-9, "id {id} pos {p}");
            }
        }
    }
}
