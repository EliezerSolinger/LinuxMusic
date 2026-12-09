//! GTK's packing, as Calf's `gui_controls.cpp` uses it: `GtkVBox`/`GtkHBox` (spacing, homogeneous, the box's own
//! `expand` and `fill`, which Calf applies to every child), `GtkTable` (spacing, per-child `attach-*`, `pad-*`,
//! `expand-*`, `fill-*`), `GtkAlignment`, Calf's frame and notebook, and the natural size each Calf widget asks for
//! (`size_request` in `ctl_*.cpp`, the style's thicknesses in `gtk.rc.in`). A tree is made from a unit's XML
//! ([`build`]), asked for its natural size ([`request`]) and then given the room it has ([`allocate`]); the window
//! takes exactly its natural size, so extra room only exists where a row is narrower than the widest one, as in
//! Calf's own windows.
//!
//! All lengths are Calf's pixels (a GTK window at 96 dpi, the screenshots'): the face scales the result.

use super::params::Unit;
use super::xml::Node;

// ---- text, in Calf's fonts (`Sans`, the style's 7 and 8 points) -----------------------------------------------------

/// The pixel size of a point size at 96 dpi
pub const fn pt(points: f32) -> f32 {
    points * 4.0 / 3.0
}

/// Calf's label font: Sans 7
pub const LABEL_PX: f32 = pt(7.0);
/// Frame, tab, combo and button text: Sans 8
pub const TEXT_PX: f32 = pt(8.0);

/// Helvetica's advance widths for the printable ASCII (thousandths of an em), from space on
const ADVANCE: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556,
    556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584,
];

/// The width of a text at `px`: Helvetica's advances widened by 12 % (Calf draws in DejaVu Sans, which is that much
/// wider)
pub fn text_w(s: &str, px: f32) -> f32 {
    let em: f32 = s
        .chars()
        .map(|c| match c as u32 {
            32..=126 => f32::from(ADVANCE[c as usize - 32]),
            _ => 556.0,
        })
        .sum::<f32>()
        / 1000.0;
    em * px * 1.12
}

/// A line of text at `px` (Pango's line height of DejaVu Sans)
pub fn line_h(px: f32) -> f32 {
    (px * 1.164).ceil()
}

/// The width Pango reserves for `n` characters (`gtk_label_set_width_chars`): the font's approximate character width
pub fn chars_w(n: usize, px: f32) -> f32 {
    (n as f32 * px * 0.62).round()
}

// ---- the tree ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    VBox,
    HBox,
    Table,
    Frame,
    Align,
    Notebook,
    Leaf,
}

/// One widget with its natural size and where it lands
#[derive(Clone, Debug)]
pub struct L {
    pub node: Node,
    pub kind: Kind,
    pub kids: Vec<L>,
    /// The natural size
    pub req: (f32, f32),
    /// The allocation: x, y, w, h in Calf's pixels, from the window's content corner
    pub rect: (f32, f32, f32, f32),
}

impl L {
    pub fn tag(&self) -> &str {
        &self.node.tag
    }
}

/// Calf's per-widget style numbers (`gtk.rc.in`)
pub const FRAME_X: f32 = 6.0;
pub const FRAME_Y: f32 = 6.0;
pub const NOTEBOOK_X: f32 = 12.0;
pub const NOTEBOOK_Y: f32 = 8.0;
pub const TAB_H: f32 = 19.0;

/// A unit's tree from its XML
pub fn build(node: &Node, unit: &Unit) -> L {
    let kind = match node.tag.as_str() {
        "vbox" => Kind::VBox,
        "hbox" => Kind::HBox,
        "table" => Kind::Table,
        "frame" => Kind::Frame,
        "align" => Kind::Align,
        "notebook" => Kind::Notebook,
        _ => Kind::Leaf,
    };
    let kids = if kind == Kind::Leaf { Vec::new() } else { node.children.iter().map(|c| build(c, unit)).collect() };
    let mut l = L {
        node: Node { children: Vec::new(), ..node.clone() },
        kind,
        kids,
        req: (0.0, 0.0),
        rect: (0.0, 0.0, 0.0, 0.0),
    };
    if kind == Kind::Leaf {
        l.req = leaf_request(&l.node, unit);
    }
    l
}

/// The text a `<label>` shows: its `text`, else the parameter's name
pub fn label_text(n: &Node, unit: &Unit) -> String {
    match n.attr("text") {
        Some(t) => t.to_owned(),
        None => n.attr("param").and_then(|p| unit.param(p)).map_or_else(String::new, |p| p.name.clone()),
    }
}

fn slider_w(size: i32) -> f32 {
    if size >= 2 { 36.0 } else { 25.0 }
}

/// The natural size of a widget with no children (`size_request`)
fn leaf_request(n: &Node, unit: &Unit) -> (f32, f32) {
    let size = n.int("size", 2);
    match n.tag.as_str() {
        "label" => (text_w(&label_text(n, unit), LABEL_PX), line_h(LABEL_PX)),
        "value" => {
            let chars = if n.attr("width").is_some() {
                n.int("width", 0) as usize
            } else {
                n.attr("param").and_then(|p| unit.param(p)).map_or(8, |p| p.char_count())
            };
            (chars_w(chars, LABEL_PX), line_h(LABEL_PX))
        }
        // the knob is as large as its picture
        "knob" => match size {
            1 => (25.0, 25.0),
            3 => (62.0, 62.0),
            4 => (84.0, 84.0),
            5 => (120.0, 120.0),
            _ => (50.0, 50.0),
        },
        // the style's thicknesses: `*CalfToggle*_0*`, `_1`, `_2`
        "toggle" => match size {
            0 => (24.0, 24.0),
            1 => (32.0, 30.0),
            _ => (60.0, 50.0),
        },
        "tap" => (77.0, 77.0),
        "led" => {
            if n.int("size", 1) != 0 {
                (24.0, 18.0)
            } else {
                (19.0, 14.0)
            }
        }
        "vumeter" => (n.int("width", 80) as f32, n.int("height", 18) as f32),
        "meterscale" => (40.0, 8.0 + 4.0 * if n.int("dots", 0) == 3 { 2.0 } else { 1.0 }),
        "hscale" => {
            let w = if n.attr("width").is_some() { n.int("width", 200) as f32 } else { size as f32 * 100.0 };
            (w, slider_w(size) + 16.0)
        }
        "vscale" => {
            let h = if n.attr("height").is_some() { n.int("height", 200) as f32 } else { size as f32 * 100.0 };
            (slider_w(size), h)
        }
        "combo" => {
            let w = n
                .attr("param")
                .and_then(|p| unit.param(p))
                .map_or(40.0, |p| p.choices.iter().map(|c| text_w(c, TEXT_PX)).fold(0.0, f32::max));
            // the text, the arrow (13) and the style's thickness on both sides, and the button's borders
            (w + 13.0 + 2.0 * 4.0 + 12.0, 29.0)
        }
        "button" => {
            let t = n.attr("param").and_then(|p| unit.param(p)).map_or("", |p| p.name.as_str());
            (text_w(t, TEXT_PX) + 20.0 + 8.0, line_h(TEXT_PX) + 12.0 + 6.0)
        }
        "line-graph" => (n.int("width", 40) as f32, n.int("height", 40) as f32),
        "phase-graph" => {
            let s = n.int("size", 40) as f32;
            (s, s)
        }
        "tuner" | "pattern" => (n.int("width", 40) as f32, n.int("height", 40) as f32),
        "tube" => (72.0, 120.0),
        "keyboard" => ((n.int("octaves", 4) * 7 + 1) as f32 * 10.0, 50.0),
        "curve" => (n.int("width", 200) as f32, n.int("height", 100) as f32),
        "check" | "radio" => {
            let t = n.attr("param").and_then(|p| unit.param(p)).map_or("", |p| p.name.as_str());
            (text_w(t, TEXT_PX) + 24.0, line_h(TEXT_PX) + 8.0)
        }
        "entry" | "filechooser" => (n.int("width", 120) as f32, 24.0),
        "listview" => (n.int("width", 300) as f32, n.int("height", 120) as f32),
        _ => (0.0, 0.0),
    }
}

// ---- table ----------------------------------------------------------------------------------------------------------

struct Cell {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    pad: (f32, f32),
    expand: (bool, bool),
    fill: (bool, bool),
}

fn cell_of(k: &L) -> Cell {
    let n = &k.node;
    let shrink = (n.int("shrink-x", 0) != 0, n.int("shrink-y", 0) != 0);
    Cell {
        x: n.int("attach-x", 0).max(0) as usize,
        y: n.int("attach-y", 0).max(0) as usize,
        w: n.int("attach-w", 1).max(1) as usize,
        h: n.int("attach-h", 1).max(1) as usize,
        pad: (n.int("pad-x", 2) as f32, n.int("pad-y", 2) as f32),
        expand: (n.int("expand-x", i32::from(!shrink.0)) != 0, n.int("expand-y", i32::from(!shrink.1)) != 0),
        fill: (n.int("fill-x", i32::from(!shrink.0)) != 0, n.int("fill-y", i32::from(!shrink.1)) != 0),
    }
}

/// The sizes of the table's columns (or rows) for what the children ask: GTK's passes 1 and 3, then homogeneity
fn table_axis(
    kids: &[L],
    cells: &[Cell],
    count: usize,
    spacing: f32,
    homogeneous: bool,
    axis: usize,
) -> (Vec<f32>, Vec<bool>) {
    let mut size = vec![0.0f32; count];
    let mut expand = vec![false; count];
    let start = |c: &Cell| if axis == 0 { c.x } else { c.y };
    let span = |c: &Cell| if axis == 0 { c.w } else { c.h };
    let need = |k: &L, c: &Cell| if axis == 0 { k.req.0 + 2.0 * c.pad.0 } else { k.req.1 + 2.0 * c.pad.1 };
    let wants = |c: &Cell| if axis == 0 { c.expand.0 } else { c.expand.1 };
    for (k, c) in kids.iter().zip(cells) {
        if span(c) == 1 {
            size[start(c)] = size[start(c)].max(need(k, c));
            expand[start(c)] |= wants(c);
        }
    }
    for (k, c) in kids.iter().zip(cells) {
        let (s, n) = (start(c), span(c));
        if n > 1 {
            let have: f32 = size[s..s + n].iter().sum::<f32>() + spacing * (n as f32 - 1.0);
            let want = need(k, c);
            if want > have {
                let add = (want - have) / n as f32;
                for v in &mut size[s..s + n] {
                    *v += add;
                }
            }
            if wants(c) && !expand[s..s + n].iter().any(|e| *e) {
                for e in &mut expand[s..s + n] {
                    *e = true;
                }
            }
        }
    }
    if homogeneous {
        let m = size.iter().copied().fold(0.0, f32::max);
        size.iter_mut().for_each(|v| *v = m);
    }
    (size, expand)
}

fn table_dims(l: &L, cells: &[Cell]) -> (usize, usize) {
    let cols = cells.iter().map(|c| c.x + c.w).max().unwrap_or(0).max(l.node.int("cols", 1).max(0) as usize);
    let rows = cells.iter().map(|c| c.y + c.h).max().unwrap_or(0).max(l.node.int("rows", 1).max(0) as usize);
    (cols, rows)
}

// ---- request ----------------------------------------------------------------------------------------------------------

/// The natural size of `l` (its children's first)
pub fn request(l: &mut L) {
    for k in &mut l.kids {
        request(k);
    }
    match l.kind {
        Kind::Leaf => {}
        Kind::VBox | Kind::HBox => {
            let spacing = l.node.int("spacing", 2) as f32;
            let homog = l.node.int("homogeneous", 0) >= 1;
            let horiz = l.kind == Kind::HBox;
            let n = l.kids.len() as f32;
            let main = |k: &L| if horiz { k.req.0 } else { k.req.1 };
            let cross = |k: &L| if horiz { k.req.1 } else { k.req.0 };
            let sum =
                if homog { l.kids.iter().map(main).fold(0.0, f32::max) * n } else { l.kids.iter().map(main).sum() };
            let main_len = sum + spacing * (n - 1.0).max(0.0);
            let cross_len = l.kids.iter().map(cross).fold(0.0, f32::max);
            l.req = if horiz { (main_len, cross_len) } else { (cross_len, main_len) };
        }
        Kind::Table => {
            let cells: Vec<Cell> = l.kids.iter().map(cell_of).collect();
            let (cols, rows) = table_dims(l, &cells);
            let homog = l.node.int("homogeneous", 0) > 0;
            let sx = l.node.int("spacing-x", 2) as f32;
            let sy = l.node.int("spacing-y", 2) as f32;
            let (cw, _) = table_axis(&l.kids, &cells, cols, sx, homog, 0);
            let (rh, _) = table_axis(&l.kids, &cells, rows, sy, homog, 1);
            l.req = (
                cw.iter().sum::<f32>() + sx * (cols as f32 - 1.0).max(0.0),
                rh.iter().sum::<f32>() + sy * (rows as f32 - 1.0).max(0.0),
            );
        }
        Kind::Align => {
            l.req = l.kids.first().map_or((0.0, 0.0), |k| k.req);
        }
        Kind::Frame => {
            let label = l.node.attr("label").unwrap_or("");
            let top = line_h(TEXT_PX).max(FRAME_Y);
            let child = l.kids.first().map_or((0.0, 0.0), |k| k.req);
            let w = (child.0 + 2.0 * FRAME_X).max(text_w(label, TEXT_PX) + 2.0 * FRAME_X).max(40.0);
            l.req = (w, (child.1 + top + FRAME_Y).max(40.0));
        }
        Kind::Notebook => {
            let tabs: f32 =
                l.kids.iter().map(|k| text_w(k.node.attr("page").unwrap_or(""), TEXT_PX) + 2.0 * NOTEBOOK_X).sum();
            let (pw, ph) = l.kids.iter().fold((0.0f32, 0.0f32), |a, k| (a.0.max(k.req.0), a.1.max(k.req.1)));
            l.req = (tabs.max(pw + 2.0 * NOTEBOOK_X), TAB_H + 2.0 * NOTEBOOK_Y + ph + 2.0 * NOTEBOOK_Y);
        }
    }
}

// ---- allocate ---------------------------------------------------------------------------------------------------------

/// Gives `l` the room `x, y, w, h` and lays its children in it
pub fn allocate(l: &mut L, x: f32, y: f32, w: f32, h: f32) {
    l.rect = (x, y, w, h);
    match l.kind {
        Kind::Leaf => {}
        Kind::VBox | Kind::HBox => allocate_box(l, x, y, w, h),
        Kind::Table => allocate_table(l, x, y, w, h),
        Kind::Align => {
            let (ax, ay) = (l.node.float("align-x", 0.5), l.node.float("align-y", 0.5));
            let (sx, sy) = (l.node.float("scale-x", 0.0), l.node.float("scale-y", 0.0));
            if let Some(k) = l.kids.first_mut() {
                let cw = k.req.0 + (w - k.req.0).max(0.0) * sx;
                let ch = k.req.1 + (h - k.req.1).max(0.0) * sy;
                allocate(k, x + (w - cw) * ax, y + (h - ch) * ay, cw, ch);
            }
        }
        Kind::Frame => {
            let top = line_h(TEXT_PX).max(FRAME_Y);
            if let Some(k) = l.kids.first_mut() {
                allocate(k, x + FRAME_X, y + top, w - 2.0 * FRAME_X, h - top - FRAME_Y);
            }
        }
        Kind::Notebook => {
            let (px, py) = (x + NOTEBOOK_X, y + TAB_H + 2.0 * NOTEBOOK_Y + NOTEBOOK_Y);
            let (pw, ph) = (w - 2.0 * NOTEBOOK_X, h - (TAB_H + 2.0 * NOTEBOOK_Y) - 2.0 * NOTEBOOK_Y);
            for k in &mut l.kids {
                allocate(k, px, py, pw, ph);
            }
        }
    }
}

fn allocate_box(l: &mut L, x: f32, y: f32, w: f32, h: f32) {
    let horiz = l.kind == Kind::HBox;
    let spacing = l.node.int("spacing", 2) as f32;
    let homog = l.node.int("homogeneous", 0) >= 1;
    // Calf adds every child with the box's own `expand` and `fill`
    let expand = l.node.int("expand", 1) != 0;
    let fill = l.node.int("fill", 1) != 0;
    let n = l.kids.len();
    if n == 0 {
        return;
    }
    let total = if horiz { w } else { h };
    let avail = total - spacing * (n as f32 - 1.0);
    let main = |k: &L| if horiz { k.req.0 } else { k.req.1 };
    let sizes: Vec<f32> = if homog {
        vec![(avail / n as f32).floor(); n]
    } else {
        let natural: f32 = l.kids.iter().map(main).sum();
        let extra = (avail - natural).max(0.0);
        let share = if expand { extra / n as f32 } else { 0.0 };
        l.kids.iter().map(|k| main(k) + share).collect()
    };
    let mut pos = if horiz { x } else { y };
    for (k, slot) in l.kids.iter_mut().zip(sizes) {
        let len = if fill { slot } else { main(k) };
        let off = if fill { 0.0 } else { (slot - len) / 2.0 };
        if horiz {
            allocate(k, pos + off, y, len, h);
        } else {
            allocate(k, x, pos + off, w, len);
        }
        pos += slot + spacing;
    }
}

fn allocate_table(l: &mut L, x: f32, y: f32, w: f32, h: f32) {
    let cells: Vec<Cell> = l.kids.iter().map(cell_of).collect();
    let (cols, rows) = table_dims(l, &cells);
    let homog = l.node.int("homogeneous", 0) > 0;
    let sx = l.node.int("spacing-x", 2) as f32;
    let sy = l.node.int("spacing-y", 2) as f32;
    let (mut cw, ce) = table_axis(&l.kids, &cells, cols, sx, homog, 0);
    let (mut rh, re) = table_axis(&l.kids, &cells, rows, sy, homog, 1);
    for (sizes, expand, spacing, total) in [(&mut cw, &ce, sx, w), (&mut rh, &re, sy, h)] {
        let n = sizes.len();
        let real = total - spacing * (n as f32 - 1.0).max(0.0);
        if homog {
            let each = (real / n as f32).floor();
            sizes.iter_mut().for_each(|v| *v = each);
        } else {
            let natural: f32 = sizes.iter().sum();
            let count = expand.iter().filter(|e| **e).count();
            if real > natural && count > 0 {
                let extra = real - natural;
                for (v, e) in sizes.iter_mut().zip(expand.iter()) {
                    if *e {
                        *v += (extra / count as f32).floor();
                    }
                }
            }
        }
    }
    let starts = |sizes: &[f32], spacing: f32, origin: f32| -> Vec<f32> {
        let mut at = origin;
        sizes
            .iter()
            .map(|s| {
                let here = at;
                at += s + spacing;
                here
            })
            .collect()
    };
    let (cx0, ry0) = (starts(&cw, sx, x), starts(&rh, sy, y));
    for (k, c) in l.kids.iter_mut().zip(&cells) {
        let width = cw[c.x..c.x + c.w].iter().sum::<f32>() + sx * (c.w as f32 - 1.0) - 2.0 * c.pad.0;
        let height = rh[c.y..c.y + c.h].iter().sum::<f32>() + sy * (c.h as f32 - 1.0) - 2.0 * c.pad.1;
        let kw = if c.fill.0 { width } else { k.req.0.min(width) };
        let kh = if c.fill.1 { height } else { k.req.1.min(height) };
        let kx = cx0[c.x] + c.pad.0 + if c.fill.0 { 0.0 } else { (width - kw) / 2.0 };
        let ky = ry0[c.y] + c.pad.1 + if c.fill.1 { 0.0 } else { (height - kh) / 2.0 };
        allocate(k, kx, ky, kw, kh);
    }
}

/// The window's content for a unit: the tree asked for its size and given exactly that
pub fn natural(unit: &Unit, root: &Node) -> L {
    let mut l = build(root, unit);
    request(&mut l);
    let (w, h) = l.req;
    allocate(&mut l, 0.0, 0.0, w, h);
    l
}
