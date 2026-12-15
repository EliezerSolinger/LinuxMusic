//! The Zyn face as a scene: the prims to draw, the texts, and the places the mouse acts on, built from the plugin's
//! state ([`Doc`]) and the face's own view state ([`UiState`]). Rebuilt on every frame (it is cheap); what is drawn is
//! cached per prim by the view.

use lm_port::Value;

use super::art::{ODIM, OORANGE, OTEXT, Prim, SCALE_MARGIN, WHITE, What};
use super::doc::{self, Doc};
use crate::i18n::tr;

pub const W: f32 = 1100.0;
pub const H: f32 = 744.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Add,
    Sub,
    Pad,
    Env,
    Filters,
    Effects,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Add, Tab::Sub, Tab::Pad, Tab::Env, Tab::Filters, Tab::Effects];
}

/// What the face remembers of itself (not saved in the plugin)
#[derive(Clone, Debug)]
pub struct UiState {
    pub editing: bool,
    pub tab: Tab,
    pub voice: usize,
    pub item: usize,
    pub env_owner: usize,
    pub env_kind: usize,
    pub filter_owner: usize,
    pub slot: usize,
    pub last_macro: usize,
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            editing: false,
            tab: Tab::Add,
            voice: 0,
            item: 0,
            env_owner: 0,
            env_kind: 0,
            filter_owner: 0,
            slot: 0,
            last_macro: 0,
        }
    }
}

/// What a control writes: one of the part's parameters (live, by `param_write`) or a field of the state by its path
#[derive(Clone, Debug, PartialEq)]
pub enum Tgt {
    Param(&'static str),
    Path(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ui {
    Edit,
    Back,
    Tab(Tab),
    Voice(usize),
    Item(usize),
    EnvOwner(usize),
    EnvKind(usize),
    FilterOwner(usize),
    Slot(usize),
}

/// What the face asks of the window that hosts it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ev {
    /// The next (+1) or previous (-1) preset of the instrument's list
    Preset(i32),
    /// A bank is a page of sixteen presets
    Bank(i32),
    /// The presets of the browser
    Browse,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Knob {
        t: Tgt,
        lo: f64,
        hi: f64,
        int: bool,
        def: f64,
    },
    Set {
        t: Tgt,
        v: Value,
    },
    Toggle {
        t: Tgt,
    },
    Ui(Ui),
    Event(Ev),
    /// A list of numbers drawn as bars: a press or a drag sets the bar under it
    Bars {
        path: String,
        n: usize,
        hi: f64,
        centered: bool,
    },
    /// A point of a free envelope, dragged
    Point {
        path: String,
        i: usize,
    },
    Cancel,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub act: Act,
    /// The name in the undo step and the value's text
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Al {
    L,
    C,
    R,
}

#[derive(Clone, Debug)]
pub struct Txt {
    pub x: f32,
    /// The baseline
    pub y: f32,
    pub px: f32,
    pub text: String,
    pub color: u32,
    pub al: Al,
    pub bold: bool,
}

/// What the PAD's build shows now
#[derive(Clone, Debug, Default)]
pub struct Building {
    pub active: bool,
    pub progress: Option<f32>,
    pub cancellable: bool,
}

#[derive(Debug, Default)]
pub struct Scene {
    pub prims: Vec<Prim>,
    pub texts: Vec<Txt>,
    pub hits: Vec<Hit>,
}

pub struct B<'a> {
    pub s: Scene,
    pub d: &'a Doc,
    pub u: &'a UiState,
    pub building: &'a Building,
    /// The spinner's turn, degrees
    pub phase: f32,
}

// ---- the drawing helpers --------------------------------------------------------------------------------------------

impl B<'_> {
    pub fn p(&mut self, x: f32, y: f32, w: f32, h: f32, what: What) {
        self.s.prims.push(Prim::new(x, y, w, h, what));
    }

    pub fn text(&mut self, x: f32, y: f32, px: f32, s: impl Into<String>, color: u32, al: Al, bold: bool) {
        self.s.texts.push(Txt { x, y, px, text: s.into(), color, al, bold });
    }

    /// Silk-screened text, white on the chassis
    pub fn silk(&mut self, x: f32, y: f32, px: f32, s: &str, al: Al) {
        self.text(x, y, px, s.to_uppercase(), WHITE, al, true);
    }

    pub fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, name: &str, act: Act) {
        self.s.hits.push(Hit { x, y, w, h, act, name: name.to_owned() });
    }

    pub fn group(&mut self, x: f32, y: f32, w: f32, h: f32, title: &'static str) {
        let t = tr(title).to_owned();
        let gap = t.chars().count() as f32 * 7.6;
        self.p(x - 1.0, y - 1.0, w + 2.0, h + 2.0, What::Group { gap });
        self.silk(x + 16.0, y + 4.0, 10.0, &t, Al::L);
    }

    pub fn lcd(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.p(x - 8.0, y - 8.0, w + 16.0, h + 16.0, What::Lcd);
    }

    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.p(x - 8.0, y - 8.0, w + 16.0, h + 16.0, What::Glass);
    }

    pub fn led(&mut self, x: f32, y: f32, on: bool, act: Option<(&str, Act)>) {
        self.p(x - 11.0, y - 11.0, 22.0, 22.0, What::Led { on });
        if let Some((n, a)) = act {
            self.hit(x - 11.0, y - 11.0, 22.0, 22.0, n, a);
        }
    }

    /// A knob at its centre, its label under it
    pub fn knob(&mut self, cx: f32, cy: f32, d: u8, v: f32, label: &'static str, act: Option<Act>) {
        let (x, y, side) = Prim::knob_box(cx, cy, d);
        self.p(x, y, side, side, What::Knob { d, v });
        self.silk(cx, cy + f32::from(d) / 2.0 + 21.0, 10.5, tr(label), Al::C);
        if let Some(a) = act {
            let r = f32::from(d) + SCALE_MARGIN;
            self.hit(cx - r / 2.0, cy - r / 2.0, r, r, label, a);
        }
    }

    /// A knob on a field of the state: its range and the way it counts
    #[allow(clippy::too_many_arguments)]
    pub fn kp(&mut self, cx: f32, cy: f32, d: u8, label: &'static str, path: &str, lo: f64, hi: f64, int: bool) {
        let v = self.d.real(path);
        let def =
            doc::default_at(path).and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64))).unwrap_or(lo);
        let t = if hi > lo { ((v - lo) / (hi - lo)) as f32 } else { 0.0 };
        let act = Act::Knob { t: Tgt::Path(path.to_owned()), lo, hi, int, def };
        self.knob(cx, cy, d, t, label, Some(act));
    }

    /// A key: a rounded black button with its label; `act` runs on a click
    #[allow(clippy::too_many_arguments)]
    pub fn key(&mut self, x: f32, y: f32, w: f32, h: f32, label: &'static str, on: bool, px: f32, act: Option<Act>) {
        self.p(x - 2.0, y - 2.0, w + 4.0, h + 5.0, What::Key { on, arrow: None, dim: act.is_none() });
        let l = tr(label);
        self.text(
            x + w / 2.0,
            y + h / 2.0 + px * 0.36 - 1.0,
            px,
            l.to_uppercase(),
            if on { 0xffffff } else { 0xc8c8cc },
            Al::C,
            true,
        );
        if let Some(a) = act {
            self.hit(x, y, w, h, label, a);
        }
    }

    pub fn arrow_key(&mut self, x: f32, y: f32, w: f32, h: f32, right: bool, name: &str, act: Act) {
        self.p(x - 2.0, y - 2.0, w + 4.0, h + 5.0, What::Key { on: false, arrow: Some(right), dim: false });
        self.hit(x, y, w, h, name, act);
    }

    /// A row of keys that choose a value of a path
    pub fn selector(&mut self, x: f32, y: f32, w: f32, items: &[(&'static str, Value)], path: &str, now: &Value) {
        let n = items.len() as f32;
        let iw = (w - (n - 1.0) * 6.0) / n;
        for (i, (label, v)) in items.iter().enumerate() {
            let on = same(v, now);
            self.key(
                x + i as f32 * (iw + 6.0),
                y,
                iw,
                26.0,
                label,
                on,
                9.5,
                Some(Act::Set { t: Tgt::Path(path.to_owned()), v: v.clone() }),
            );
        }
    }

    /// A key that flips a flag of the state
    pub fn flag(&mut self, x: f32, y: f32, w: f32, h: f32, label: &'static str, path: &str) {
        let on = self.d.flag(path);
        self.key(x, y, w, h, label, on, 9.5, Some(Act::Toggle { t: Tgt::Path(path.to_owned()) }));
    }

    pub fn rule(&mut self, x: f32, y: f32, w: f32) {
        self.p(x, y, w, 1.0, What::Rule { light: false });
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_text(), b.as_text()) {
        (Some(x), Some(y)) => x == y,
        _ => a.as_int() == b.as_int() && a.as_int().is_some(),
    }
}

pub fn macro_name(d: &Doc, i: usize) -> String {
    let n = d.text(&format!("macros.{i}.name"));
    if n.is_empty() { format!("{} {}", tr("Macro"), i + 1) } else { n }
}

/// The path of the item being edited
pub fn item(u: &UiState) -> String {
    format!("items.{}", u.item)
}

pub fn finish(mut b: B<'_>) -> Scene {
    // the glass of each display is drawn last by the layouts; nothing else to settle
    let _ = (&mut b, ODIM, OORANGE, OTEXT);
    b.s
}
