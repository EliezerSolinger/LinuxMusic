//! What a generated face remembers about each of its widgets. A surface's draw function is a plain `fn` (no closure),
//! so each widget gets a number (the surface's `tag`) that names its description here; the description is leaked,
//! as the faces' own data is (a face lives as long as the program).

use std::sync::{LazyLock, RwLock};

use super::params::{Param, Unit};

/// A static text of a face, in the face's pixels: its baseline, left or centred
#[derive(Clone, Debug)]
pub struct Txt {
    pub x: f32,
    pub y: f32,
    pub px: f32,
    pub text: String,
    pub color: u32,
    pub centered: bool,
}

/// What the backdrop paints: all in Calf's pixels of the window (`x`, `y`: from its top-left corner, the ears
/// included), multiplied by the face's scale `k` and moved down by the face's `dy`
#[derive(Clone, Debug, Default)]
pub struct Backdrop {
    /// The window's natural size
    pub window: (f32, f32),
    /// The face's height in pixels, and how far down the content starts (the face is a whole number of rack
    /// units, so the window's own height is centred in it)
    pub face_h: f32,
    pub dy: f32,
    /// The ears' width
    pub ear: f32,
    pub frames: Vec<(f32, f32, f32, f32, String)>,
    /// The bodies of notebooks (x, y, w, h of the notebook; the tab bar included)
    pub notebooks: Vec<(f32, f32, f32, f32)>,
    /// The LCD screens of graphs and combos' hosts: (x, y, w, h, kind)
    pub screens: Vec<(f32, f32, f32, f32, ScreenKind)>,
    /// Meter scales: (x, y, w, h, the markers 0..1, dots, position)
    pub scales: Vec<(f32, f32, f32, f32, Vec<f64>, i32, i32)>,
    /// Toggles drawn fixed (the bypass the rack owns): (x, y, w, h, the picture's name, on)
    pub fixed: Vec<(f32, f32, f32, f32, String, bool)>,
    pub texts: Vec<Txt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKind {
    /// The empty LCD with Calf's frequency grid
    Frequency,
    /// The empty LCD with level lines
    Level,
    /// A plain screen
    Plain,
}

/// One widget
#[derive(Clone, Debug)]
pub enum Wk {
    Backdrop(Backdrop),
    /// Texts only (a notebook page's labels, shown with the page)
    Texts(Vec<Txt>),
    Knob {
        param: &'static Param,
        size: i32,
        ty: i32,
        ticks: Vec<f64>,
    },
    Value {
        param: &'static Param,
        /// The live frame's index when the parameter is an output of the unit (a display value Calf computes)
        idx: Option<usize>,
    },
    Toggle {
        param: &'static Param,
        icon: Option<String>,
        size: i32,
    },
    /// A toggle on a choice field of two keys: on when the field holds the second
    ChoiceToggle {
        field: &'static str,
        keys: Vec<&'static str>,
        icon: Option<String>,
        size: i32,
    },
    /// A toggle on a boolean field of the port
    FlagToggle {
        field: &'static str,
        icon: Option<String>,
        size: i32,
    },
    Led {
        idx: Option<usize>,
        mode: i32,
    },
    Vu {
        idx: Option<usize>,
        mode: i32,
        hold: f32,
        falloff: f32,
        position: i32,
    },
    Slider {
        param: &'static Param,
        horiz: bool,
        size: i32,
        inverted: bool,
    },
    /// The tabs of a notebook: its choice field (or a panel view), its labels and the choice keys
    Tabs {
        field: Option<&'static str>,
        labels: Vec<String>,
        keys: Vec<&'static str>,
    },
    Tap,
    Button {
        label: String,
    },
    Combo,
    Screen {
        kind: ScreenKind,
        graph: Option<GraphKind>,
    },
}

/// What a graph draws from the unit (a hook per unit: [`super::graphs`]): the function that builds its scene from the
/// surface's parameters, fields and live frame
#[derive(Clone, Copy, Debug)]
pub struct GraphKind(pub fn(&crate::spec::SurfaceCx<'_>, &Wd) -> super::graphs::Scene);

#[derive(Clone, Debug)]
pub struct Wd {
    pub kind: Wk,
    /// The face's scale
    pub k: f32,
    /// The widget's natural size
    pub w: f32,
    pub h: f32,
    pub unit: &'static Unit,
}

static REG: LazyLock<RwLock<Vec<&'static Wd>>> = LazyLock::new(|| RwLock::new(Vec::new()));

/// Registers a widget: its number is the surface's tag
pub fn add(wd: Wd) -> u32 {
    let mut reg = REG.write().unwrap_or_else(|e| e.into_inner());
    reg.push(Box::leak(Box::new(wd)));
    (reg.len() - 1) as u32
}

pub fn get(tag: u32) -> &'static Wd {
    let reg = REG.read().unwrap_or_else(|e| e.into_inner());
    reg[tag as usize & 0x00ff_ffff]
}
