//! Baixo LM (`lm_plugins_modeling::bass`): the instrument's own face, as the approved front says (docs/baixo-lm-plan.md,
//! "Front, approved rules"; the mockup in ~/Desktop/baixo-lm-audicao/front-mockup).
//!
//! The drawing of the selected model is the centre of the face (the instruments' drawings, [`crate::instruments`]),
//! shown across the whole width and cropped to its own height. Its own knobs turn on the drawing (a drag up or down,
//! the wheel) and its own switches flip on it; only the knobs the model has are shown ([`bass::knobs_of`]). The
//! fretboard is on the drawing: a press on a string at a fret plays that note (the plugin's track,
//! [`crate::spec::Control::notes`]) until the release. The pluck position is a marker on the strings between the end
//! of the neck and the bridge: a press there moves the grip to that point, and a drag moves it on along the strings.
//! The marker is the parameter `pluck_at` (a fraction of the string's length from the bridge, live), a normal
//! parameter drag: glided, automated and MIDI-learned like the knobs. Its label gives the distance in millimetres.
//!
//! Under the drawing, the options are segmented buttons, one row per choice (one click chooses): the instrument's,
//! the hand's and the room's, then the performer's, which is shown but not yet wired to the sound (dimmed, "em
//! breve", not interactive). The model is the one dropdown (its models that do not sound yet are dimmed). A model that
//! does not sound yet cannot be chosen.
//!
//! The MIDI settings (the articulation's CC number and the keyswitches' first key) are behind a gear in the header: its
//! popover (view [`MIDI_VIEW`]) holds the two integer fields as knobs, a note name for the keyswitch, and the keys it
//! plays with the first key moved under the strings as the plugin moves it.
//!
//! The pictures for the review (`lm-rack-face-dev`'s `baixo_lm_face`) come from [`picture`], which draws what the
//! face draws without a window; the texts of the segmented buttons and of the marker come from [`surface_texts`].

use std::sync::LazyLock;

use lm_modeling::models::precision::{Build, StringLayout};
use lm_plugins_modeling::bass::{self, AVAILABLE_MODELS, MODELS};
use lm_port::Value;

use crate::instruments::{
    Board, BoardKnob, BoardSwitch, KnobLook, hofner_500_1, ibanez_sr506, jazz_bass, jazz_bass_v, precision_bass,
    stingray,
};
use crate::rackkit_instruments::{Gloss, Layer, Mask, Metal, Path, knob_top, metal_with, plastic};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{
    Bind, ComboItem, Control, Kind, NotesFn, PanelSpec, StaticText, SurfText, SurfaceCx, SurfaceHandle, SurfaceSpec,
    Text, ToggleSpec,
};
use crate::widgets::{self, KnobStyle, Range as KnobRange};

/// The plugin's id
pub const ID: &str = bass::ID;

/// The panel's size: 1000 wide; the stage with the drawing, and the bands of options under it
pub const W: f32 = 1000.0;
pub const H: f32 = 708.0;
/// The top of the stage, and its height: the drawings are 360 px high with their nut on the middle line, and the stage
/// shows each one centred, so the empty space above and below is cut to what the drawings need
pub const STAGE_Y: f32 = 70.0;
pub const STAGE_H: f32 = 344.0;
const LAYER_H: f32 = 360.0;
/// The drawing's offset in the stage (its own layer is 360 px high)
const LAYER_DY: f32 = (STAGE_H - LAYER_H) / 2.0;

// the bands of options under the stage: two columns, each its sections
const BAND_Y: f32 = 426.0;
const BAND_Y2: f32 = 592.0;
const COL_X: [f32; 2] = [24.0, 506.0];
const COL_W: f32 = 470.0;
/// The width of a row's label; the segmented buttons take the rest of the column
const LABEL_W: f32 = 136.0;
const SEG_H: f32 = 24.0;
const SEG_GAP: f32 = 4.0;
const ROW: f32 = 34.0;
/// The tag of a surface that draws the dimmed performer's buttons (the others are the choice groups' indexes)
const DIM_TAG: u32 = 100;

// the instrument window's palette (the mockup's), and the segmented buttons'
const PANEL_FILL: u32 = 0x1b1f24;
const STAGE_FILL: u32 = 0x14181c;
const DIM: u32 = 0x6d7686;
const LABEL: u32 = 0x9aa4b2;
const HEAD: u32 = 0xe6ebf2;
const TITLE: u32 = 0xf1f4f9;
const GREEN: u32 = 0x1de276;
const ON_FILL: u32 = 0x17633f;
const ON_TEXT: u32 = 0xffffff;
const OFF_FILL: u32 = 0x252c33;
const OFF_EDGE: u32 = 0x3a4450;
const OFF_TEXT: u32 = 0xb9c2cf;
const DIM_FILL: u32 = 0x1f2429;
const DIM_EDGE: u32 = 0x2e353d;
const DIM_ON_FILL: u32 = 0x2b333b;
const DIM_ON_EDGE: u32 = 0x4a5563;
const DIM_TEXT: u32 = 0x66707d;
const DIM_ON_TEXT: u32 = 0x8d98a6;

/// The drawing of a model: its picture and its geometry (the drawing's `render` and `board`)
#[derive(Clone, Copy, Debug)]
pub struct Drawing {
    pub model: &'static str,
    pub render: fn(f32) -> Layer,
    pub board: fn() -> Board,
}

/// The drawings of the models that sound (the ones in [`AVAILABLE_MODELS`])
pub static DRAWINGS: [Drawing; 6] = [
    Drawing { model: "precision", render: precision_bass::render, board: precision_bass::board },
    Drawing { model: "jazz", render: jazz_bass::render, board: jazz_bass::board },
    Drawing { model: "stingray", render: stingray::render, board: stingray::board },
    Drawing { model: "hofner", render: hofner_500_1::render, board: hofner_500_1::board },
    Drawing { model: "jazz_v", render: jazz_bass_v::render, board: jazz_bass_v::board },
    Drawing { model: "sr506", render: ibanez_sr506::render, board: ibanez_sr506::board },
];

/// The model a state's `model` names, when it has a drawing; the Precision otherwise (as the plugin plays it)
pub fn model_of(model: Option<&str>) -> &'static str {
    let key = model.unwrap_or("precision");
    AVAILABLE_MODELS.iter().copied().find(|m| *m == key).unwrap_or(AVAILABLE_MODELS[0])
}

/// The drawing of a model key (see [`model_of`])
pub fn drawing_of(model: &str) -> &'static Drawing {
    let key = model_of(Some(model));
    DRAWINGS.iter().find(|d| d.model == key).unwrap_or(&DRAWINGS[0])
}

/// The string layout of a model in a tuning: the open keys (low first) and the frets, as the plugin builds them
pub fn layout_of(model: &str, tuning: &str) -> StringLayout {
    Build { tuning: bass::tuning_value(tuning), ..Build::of(bass::bass_model(model)) }.layout()
}

/// Where a fret's wire is from the nut, in millimetres: the 12th-root rule on the scale (fret 0 is the nut)
pub fn fret_mm(scale_mm: f32, fret: u8) -> f32 {
    scale_mm * (1.0 - 2f32.powf(-f32::from(fret) / 12.0))
}

/// How far past the nut (towards the headstock) an open string is played, millimetres
const OPEN_ZONE_MM: f32 = 24.0;
/// How near a string a press must be, millimetres from its line
const STRING_REACH_MM: f32 = 8.0;

/// The MIDI key a press at the layer point (`x`, `y`) plays on a drawing: the string nearest the point, and the fret
/// whose cell it is (the cell between the wire behind the finger and the wire at the point); the headstock side of
/// the nut is the open string. `None` off the neck, or past the last fret
pub fn key_at(board: &Board, layout: &StringLayout, x: f32, y: f32) -> Option<u8> {
    let k = board.k;
    let (xm, ym) = ((x - board.nut.0) / k, (y - board.nut.1) / k);
    if xm < -OPEN_ZONE_MM {
        return None;
    }
    let fret = if xm < 0.0 {
        0
    } else {
        // the first wire at or past the point closes the cell the point is in
        (1..=layout.frets).find(|&n| xm <= fret_mm(board.scale_mm, n))?
    };
    let f = (xm / board.scale_mm).clamp(0.0, 1.0);
    let count = board.strings.len().min(layout.count);
    let (string, dist) = (0..count)
        .map(|s| {
            let (n, b) = board.strings[s];
            (s, (ym - (n + (b - n) * f)).abs())
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    if dist > STRING_REACH_MM {
        return None;
    }
    Some((layout.open[string] + i32::from(fret)) as u8)
}

/// The key a press on the face plays: the model and the tuning of the state, through [`key_at`]. The point is local to
/// the stage's fretboard, whose drawing is [`LAYER_DY`] down
pub fn notes_at(field: &dyn Fn(&str) -> Value, x: f32, y: f32) -> Option<u8> {
    let model = model_of(field("model").as_text());
    let tuning = field("tuning").as_text().unwrap_or("standard").to_owned();
    let board = (drawing_of(model).board)();
    key_at(&board, &layout_of(model, &tuning), x, y - LAYER_DY)
}

/// The model a face shows and binds: the one that sounds (the requested one when it has a drawing, the Precision
/// otherwise, as the plugin plays it). A knob or a switch is shown for it, not for the model the state asks for
fn active_model(field: &dyn Fn(&str) -> Value) -> &'static str {
    model_of(field("model").as_text())
}

/// A layer's height on the panel: the stage's offset of its y
fn panel_y(layer_y: f32) -> f32 {
    STAGE_Y + LAYER_DY + layer_y
}

/// The name of a knob of a model (the Jazz's and the Höfner's two volumes are the neck's and the bridge's)
fn knob_text(model: &str, param: &str) -> &'static str {
    match (param, model) {
        ("volume", "jazz" | "jazz_v" | "hofner") => "Neck volume",
        ("volume_2", _) => "Bridge volume",
        ("volume", _) => "Volume",
        ("tone", _) => "Tone (bass)",
        ("balance", _) => "Balance",
        ("bass", _) => "Bass",
        ("mid", _) => "Middle (bass)",
        ("treble", _) => "Treble",
        _ => "Knob",
    }
}

/// The name a choice shows in the face (the schema's keys are the plugin's; these are the words)
fn choice_text(field: &str, key: &str) -> &'static str {
    match (field, key) {
        ("model", "precision") => "Precision",
        ("model", "jazz") => "Jazz Bass",
        ("model", "stingray") => "StingRay",
        ("model", "hofner") => "Höfner 500/1",
        ("model", "upright") => "Upright bass",
        ("model", "guitarron") => "Guitarrón",
        ("model", "siodoni") => "Siodoni 2",
        ("model", "jazz_v") => "Jazz Bass V",
        ("model", "sr506") => "Ibanez SR506",
        ("strings", "stock") => "Factory",
        ("strings", "roundwound") => "Roundwound",
        ("strings", "flatwound") => "Flatwound",
        ("gauge", "light") | ("hand_firmness", "light") | ("vibrato", "light") => "Light",
        ("gauge", "medium") | ("vibrato", "medium") => "Medium",
        ("gauge", "heavy") => "Heavy",
        ("tuning", "standard") => "Standard tuning",
        ("tuning", "drop_d") => "Drop D",
        ("tuning", "one_step_down") => "One step down",
        ("string_age", "new") => "New",
        ("string_age", "used") => "Used",
        ("string_age", "old") => "Old",
        ("technique", "finger") => "Finger",
        ("technique", "pick") => "Pick",
        ("technique", "slap") => "Slap",
        ("technique", "muted") => "Muted",
        ("hand_firmness", "normal") => "Normal",
        ("hand_firmness", "firm") => "Firm",
        ("vibrato", "none") => "None",
        ("vibrato", "strong") | ("stage_feedback", "strong") => "Strong",
        ("playing_noises", "clean") => "Clean",
        ("playing_noises", "subtle") => "Subtle",
        ("playing_noises", "natural") => "Natural",
        ("stage_feedback", "off") => "Off",
        ("stage_feedback", "soft") => "Soft",
        ("performer_profile", "beginner") => "Beginner",
        ("performer_profile", "studio") => "Studio",
        ("performer_profile", "live") => "Live",
        ("performer_profile", "exact") => "Exact",
        _ => "",
    }
}

/// The choices of a choice field, in the schema's order (the face's segmented buttons and its dropdown list them)
fn choices_of(field: &str) -> &'static [&'static str] {
    match field {
        "strings" => &bass::STRING_SETS,
        "gauge" => &bass::GAUGES,
        "tuning" => &bass::TUNINGS,
        "string_age" => &bass::STRING_AGES,
        "technique" => &bass::TECHNIQUES,
        "hand_firmness" => &bass::HAND_FIRMNESS,
        "vibrato" => &bass::VIBRATOS,
        "playing_noises" => &bass::PLAYING_NOISES,
        "stage_feedback" => &bass::STAGE_FEEDBACK,
        "performer_profile" => &bass::PERFORMER_PROFILES,
        _ => &[],
    }
}

/// The items of a select: the schema's choices, in the schema's order
fn items(field: &'static str, keys: &'static [&'static str]) -> Vec<ComboItem> {
    keys.iter().map(|&k| ComboItem { key: k, text: Text::new(choice_text(field, k)), icon: None }).collect()
}

/// The models that do not sound yet: listed, dimmed as "em breve", and not chosen
static UNAVAILABLE: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| MODELS.iter().copied().filter(|m| !AVAILABLE_MODELS.contains(m)).collect());

/// The stage's surface: its background, then the model's drawing (the drawing's own knobs and switches are under the
/// controls drawn over it)
fn draw_stage(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::hex(STAGE_FILL));
    let model = model_of((cx.field)("model").as_text());
    (drawing_of(model).render)(c.scale).draw_on(c, 0.0, LAYER_DY);
}

/// Nothing to draw: the fretboard only plays notes (the drawing is under it)
fn draw_nothing(_: &mut Canvas, _: &SurfaceCx<'_>) {}

/// A knob's pointer: 0 is the minimum, at -135 degrees (seven o'clock); the whole travel is 270 degrees
fn knob_angle(unit: f64) -> f32 {
    -135.0 + 270.0 * unit as f32
}

/// The knob of `param` that a model's drawing shows
fn knob_of(model: &str, param: &str) -> Option<BoardKnob> {
    (drawing_of(model).board)().knobs.into_iter().find(|k| k.param == param)
}

/// A knob of a model, drawn on the drawing at its place, turned to its value: the kit's knob top, or the Höfner's
/// dome. The surface's `tag` is the model's number in [`AVAILABLE_MODELS`]
fn draw_knob(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let model = AVAILABLE_MODELS[(cx.tag as usize).min(AVAILABLE_MODELS.len() - 1)];
    let Some(knob) = knob_of(model, cx.primary) else { return };
    let centre = (cx.w / 2.0, cx.h / 2.0);
    let angle = knob_angle(cx.unit(cx.primary));
    let mut layer = Layer::new(cx.w, cx.h, c.scale);
    match knob.look {
        KnobLook::Top(top) => knob_top(&mut layer, top, centre, knob.r, angle),
        KnobLook::Hofner => hofner_knob(&mut layer, centre, knob.r, angle),
    }
    layer.draw_on(c, 0.0, 0.0);
}

/// The Höfner's control knob: an ivory ring round a gold dome, its pointer turned to the value
fn hofner_knob(layer: &mut Layer, centre: (f32, f32), r: f32, angle: f32) {
    let ring = Mask::from_path(&Path::circle(centre.0, centre.1, r), layer.scale);
    plastic(layer, &ring, 0xe9e0c4, 2.2, Gloss::SATIN);
    let dome = Mask::from_path(&Path::circle(centre.0, centre.1, r * 0.74), layer.scale);
    metal_with(layer, &dome, Metal::Gold, 3.2, 1.2, 0.8);
    let a = angle.to_radians();
    let point = |d: f32| (centre.0 + a.sin() * r * d, centre.1 - a.cos() * r * d);
    layer.line(point(0.1), point(0.62), 1.4, Rgba::alpha(60, 40, 8, 160));
}

/// A slide switch's half: a ring that lights when the switch is on that side, centred in its 8 px hot square (the
/// two halves are 8.2 px apart on the drawing, so the squares only touch)
fn draw_switch(c: &mut Canvas, on: bool) {
    // (drawn only where the switch is: the drawing shows its position, and the ring marks the choice in effect)
    if on {
        c.arc(0.5, 0.5, 7.0, 0.0, 360.0, 1.4, Cap::Round, Rgba::hex(GREEN));
    }
}

/// A knob's hot spot: its centre is the handle; a drag up turns it up over the whole travel in 160 px, and the
/// wheel turns it (the surface's `wheel`)
fn knob_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn knob_drag(cx: &SurfaceCx<'_>, _handle: usize, _x: f32, y: f32) -> Vec<(&'static str, f64)> {
    let (lo, hi) = (cx.range)(cx.primary);
    let base = (cx.base)(cx.primary);
    let v = base + f64::from(cx.press.1 - y) * (hi - lo) / 160.0;
    vec![(cx.primary, (v.clamp(lo, hi) * 10.0).round() / 10.0)]
}

/// A surface spec: no handles, no drag and no wheel unless given
fn surface_spec(
    w: f32,
    h: f32,
    primary: &'static str,
    reads: &'static [&'static str],
    field_reads: &'static [&'static str],
    draw: fn(&mut Canvas, &SurfaceCx<'_>),
    tag: u32,
) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary,
        reads,
        field_reads,
        draw,
        texts: None,
        handles: None,
        drag: None,
        grab: f32::INFINITY,
        set_on_press: false,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        tag,
        markers: None,
    }
}

/// A control at `x`, `y` with a name and nothing else set
fn control(id: &'static str, x: f32, y: f32, kind: Kind, name: &'static str) -> Control {
    Control {
        id,
        x,
        y,
        kind,
        name: Text::new(name),
        tip: Text::EMPTY,
        view: None,
        when: None,
        unless: None,
        only: None,
        notes: None,
        only_by: None,
    }
}

fn text(x: f32, y: f32, px: f32, key: &'static str, color: u32) -> StaticText {
    StaticText { x, y, px, text: Text::new(key), color, view: None }
}

/// A text of a surface: its baseline at `y` (or centred on `x`)
fn surf_text(x: f32, y: f32, px: f32, s: String, color: u32, centered: bool) -> SurfText {
    SurfText { x, y, px, text: s, color, centered }
}

// ---- the pluck marker -----------------------------------------------------------------------------------------------

/// The layer x of the bridge: the saddle, at the end of the scale
fn bridge_x(board: &Board) -> f32 {
    board.nut.0 + board.scale_mm * board.k
}

/// The layer x of a `pluck_at` value: its fraction of the string's length from the bridge, on the model's own scale
/// and saddle
pub fn pluck_x(board: &Board, at: f32) -> f32 {
    bridge_x(board) - at * board.scale_mm * board.k
}

/// The `pluck_at` value at the layer's `x`: the fraction of the scale from the bridge, held in the parameter's range
pub fn pluck_at_x(board: &Board, x: f32) -> f64 {
    let (lo, hi) = bass::PLUCK_AT_RANGE;
    f64::from((bridge_x(board) - x) / (board.scale_mm * board.k)).clamp(f64::from(lo), f64::from(hi))
}

/// The plucking distance from the bridge in millimetres (the value times the model's scale length)
pub fn pluck_mm(board: &Board, at: f32) -> u32 {
    (at * board.scale_mm).round().max(0.0) as u32
}

/// The `pluck_at` the marker shows: the parameter's value in the surface's context
fn pluck_value(cx: &SurfaceCx<'_>) -> f32 {
    (cx.param)("pluck_at") as f32
}

/// The strings' band on the layer: its top and bottom (the strings' lines and a margin each side)
fn band(board: &Board) -> (f32, f32) {
    let reach = board.strings.iter().map(|&(n, b)| n.abs().max(b.abs())).fold(0.0, f32::max) * board.k + 9.0;
    (board.nut.1 - reach, board.nut.1 + reach)
}

/// The marker's own surface on a model's layer: its origin and size (the label above the strings, the strings' band
/// and the bridge's end). Its left edge is the far end of the parameter's range
fn pluck_frame(model: &str) -> (f32, f32, f32, f32) {
    let board = (drawing_of(model).board)();
    let (top, bottom) = band(&board);
    let x0 = pluck_x(&board, bass::PLUCK_AT_RANGE.1) - 12.0;
    let x1 = bridge_x(&board) + 12.0;
    let y0 = top - 44.0;
    (x0, y0, x1 - x0, bottom + 12.0 - y0)
}

/// The marker's words: "Toque: NN mm da ponte", NN the plucking distance from the bridge
fn pluck_label(board: &Board, at: f32) -> String {
    Text::n("Pluck: %1 mm from the bridge", pluck_mm(board, at)).show()
}

/// A label's pill width for its words (the pixels a character takes at the label's size, and its padding)
fn label_width(words: &str) -> f32 {
    6.6 * words.chars().count() as f32 + 14.0
}

/// A label's centre, kept inside the surface of width `w` so its words are never cut at the frame's edge
fn label_x(w: f32, x: f32, half: f32) -> f32 {
    x.clamp(half + 2.0, (w - half - 2.0).max(half + 2.0))
}

/// The marker: a line across the strings at the plucking place, a grip on it, and the label above (drawn in the
/// surface's own coordinates; the surface's `tag` is the model's number)
fn draw_pluck(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let model = AVAILABLE_MODELS[(cx.tag as usize).min(AVAILABLE_MODELS.len() - 1)];
    let board = (drawing_of(model).board)();
    let (x0, y0, _, _) = pluck_frame(model);
    let (top, bottom) = band(&board);
    let at = pluck_value(cx);
    let x = pluck_x(&board, at) - x0;
    let (top, bottom) = (top - y0, bottom - y0);
    let mid = (top + bottom) / 2.0;
    // the label's backing: a dark pill under its words, so they read on the pickguards too
    let words = pluck_label(&board, at);
    let w = label_width(&words);
    let lx = label_x(cx.w, x, w / 2.0);
    c.fill_rrect(lx - w / 2.0, top - 28.0, w, 19.0, 9.5, &Paint::Solid(Rgba::alpha(20, 24, 28, 225)));
    c.line((x, top - 6.0), (x, bottom + 6.0), 2.0, Cap::Round, &Paint::Solid(Rgba::alpha(241, 244, 249, 190)));
    c.fill_rrect(x - 7.0, mid - 12.0, 14.0, 24.0, 5.0, &Paint::Solid(Rgba::hex(0x2b323b)));
    c.stroke_rrect(x - 6.5, mid - 11.5, 13.0, 23.0, 5.0, 1.0, &Paint::Solid(Rgba::hex(GREEN)));
    for d in [-5.0f32, 0.0, 5.0] {
        c.line((x - 4.0, mid + d), (x + 4.0, mid + d), 1.0, Cap::Round, &Paint::Solid(Rgba::hex(DIM)));
    }
}

/// The marker's label: "Toque: NN mm da ponte", above the strings
fn pluck_texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    let model = AVAILABLE_MODELS[(cx.tag as usize).min(AVAILABLE_MODELS.len() - 1)];
    let board = (drawing_of(model).board)();
    let (x0, y0, _, _) = pluck_frame(model);
    let (top, _) = band(&board);
    let at = pluck_value(cx);
    let words = pluck_label(&board, at);
    let x = label_x(cx.w, pluck_x(&board, at) - x0, label_width(&words) / 2.0);
    vec![surf_text(x, top - 16.0 - y0, 11.0, words, TITLE, true)]
}

/// The marker's handle: its grip, on the plucking place (surface-local)
fn pluck_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let model = AVAILABLE_MODELS[(cx.tag as usize).min(AVAILABLE_MODELS.len() - 1)];
    let board = (drawing_of(model).board)();
    let (x0, y0, _, _) = pluck_frame(model);
    let (top, bottom) = band(&board);
    let x = pluck_x(&board, pluck_value(cx)) - x0;
    vec![SurfaceHandle { x, y: (top + bottom) / 2.0 - y0 }]
}

/// The marker's drag writes the `pluck_at` parameter, a normal parameter drag (glided, automated and MIDI-learned like
/// the knobs): the fraction of the string from the bridge at the point the grip is dragged to, held in the range. The
/// point is surface-local
fn pluck_drag(cx: &SurfaceCx<'_>, _handle: usize, x: f32, _y: f32) -> Vec<(&'static str, f64)> {
    let model = AVAILABLE_MODELS[(cx.tag as usize).min(AVAILABLE_MODELS.len() - 1)];
    let board = (drawing_of(model).board)();
    let (x0, _, _, _) = pluck_frame(model);
    vec![("pluck_at", pluck_at_x(&board, x + x0))]
}

/// Nothing is drawn by a hot spot that only takes a press (the marker and the segmented buttons draw themselves)
fn draw_nothing_toggle(_: &mut Canvas, _: bool) {}

// ---- the segmented buttons ------------------------------------------------------------------------------------------

/// The choice fields that are segmented buttons in the bands (a surface's tag is its index here)
const GROUPS: [&str; 9] = [
    "strings",
    "gauge",
    "tuning",
    "string_age",
    "technique",
    "hand_firmness",
    "vibrato",
    "playing_noises",
    "stage_feedback",
];

/// The field a segmented surface shows, and whether it is the dimmed performer's (not yet wired)
fn group_of(tag: u32) -> (&'static str, bool) {
    if tag >= DIM_TAG { ("performer_profile", true) } else { (GROUPS[(tag as usize).min(GROUPS.len() - 1)], false) }
}

/// Each button's place in a row of `n` buttons `w` wide: its left and its width
fn segment_rects(w: f32, n: usize) -> Vec<(f32, f32)> {
    let seg = (w - SEG_GAP * (n as f32 - 1.0)) / n as f32;
    (0..n).map(|i| (i as f32 * (seg + SEG_GAP), seg)).collect()
}

/// The segmented buttons of a row: each choice in its button, the chosen one lit (the dimmed ones are not chosen)
fn draw_segments(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (field, dim) = group_of(cx.tag);
    let keys = choices_of(field);
    let held = (cx.field)(field);
    for (i, (x, w)) in segment_rects(cx.w, keys.len()).into_iter().enumerate() {
        let lit = held.as_text() == Some(keys[i]);
        let (fill, edge) = match (dim, lit) {
            (false, true) => (ON_FILL, GREEN),
            (false, false) => (OFF_FILL, OFF_EDGE),
            (true, true) => (DIM_ON_FILL, DIM_ON_EDGE),
            (true, false) => (DIM_FILL, DIM_EDGE),
        };
        c.fill_rrect(x, 0.0, w, cx.h, 4.0, &Paint::Solid(Rgba::hex(fill)));
        c.stroke_rrect(x + 0.5, 0.5, w - 1.0, cx.h - 1.0, 4.0, 1.0, &Paint::Solid(Rgba::hex(edge)));
    }
}

/// The words of a row's buttons, centred in them
fn segment_texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    let (field, dim) = group_of(cx.tag);
    let keys = choices_of(field);
    let held = (cx.field)(field);
    let px = if dim { 12.0 } else { 11.0 };
    segment_rects(cx.w, keys.len())
        .into_iter()
        .enumerate()
        .map(|(i, (x, w))| {
            let lit = held.as_text() == Some(keys[i]);
            let color = match (dim, lit) {
                (false, true) => ON_TEXT,
                (false, false) => OFF_TEXT,
                (true, true) => DIM_ON_TEXT,
                (true, false) => DIM_TEXT,
            };
            surf_text(
                x + w / 2.0,
                cx.h / 2.0 + px * 0.36,
                px,
                Text::new(choice_text(field, keys[i])).show(),
                color,
                true,
            )
        })
        .collect()
}

/// A row of choice buttons: its label at the left, its buttons in the column's rest. A row of two to four choices is a
/// group of adjacent buttons; each button is a transparent hot spot over the drawn one (a press chooses its key)
fn segmented(
    controls: &mut Vec<Control>,
    labels: &mut Vec<StaticText>,
    field: &'static str,
    name: &'static str,
    x: f32,
    y: f32,
    tag: u32,
) {
    let keys = choices_of(field);
    let w = COL_W - LABEL_W;
    labels.push(text(x, y + 6.0, 11.0, name, LABEL));
    let reads: &'static [&'static str] = Box::leak(Box::new([field]));
    let mut spec = surface_spec(w, SEG_H, "", &[], reads, draw_segments, tag);
    spec.texts = Some(segment_texts);
    let row_id: &'static str = lm_port::intern(&format!("baixo-lm-row-{field}"));
    controls.push(control(row_id, x + LABEL_W, y, Kind::Surface(spec), name));
    for (i, (dx, sw)) in segment_rects(w, keys.len()).into_iter().enumerate() {
        let key = keys[i];
        let id: &'static str = lm_port::intern(&format!("baixo-lm-{field}-{key}"));
        let toggle = ToggleSpec { bind: Bind::Choice { field, key }, w: sw, h: SEG_H, draw: draw_nothing_toggle };
        controls.push(control(id, x + LABEL_W + dx, y, Kind::Toggle(toggle), name));
    }
}

// ---- the performer (not yet wired: dimmed, "em breve", not interactive) ---------------------------------------------

/// The "em breve" badge's pill
fn draw_badge(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rrect(0.0, 0.0, cx.w, cx.h, cx.h / 2.0, &Paint::Solid(Rgba::hex(0x2a2f36)));
    c.stroke_rrect(0.5, 0.5, cx.w - 1.0, cx.h - 1.0, cx.h / 2.0, 1.0, &Paint::Solid(Rgba::hex(0x4a5560)));
}

fn badge_texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    vec![surf_text(cx.w / 2.0, cx.h / 2.0 + 3.5, 10.0, Text::new("Coming soon").show(), 0xc7ced9, true)]
}

/// The amount's unit from its field (`performer_amount`, 0 to 1; half when it holds none)
fn amount_unit(cx: &SurfaceCx<'_>) -> f32 {
    (cx.field)("performer_amount").as_real().unwrap_or(0.5).clamp(0.0, 1.0) as f32
}

/// The dimmed amount knob: a dark dome with its pointer at the amount
fn draw_amount(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (cx0, cy0, r) = (20.0f32, 20.0f32, 15.0f32);
    c.fill_circle(cx0, cy0, r, &Paint::Solid(Rgba::hex(0x252b32)));
    c.arc(cx0 - r, cy0 - r, 2.0 * r, 0.0, 360.0, 1.5, Cap::Round, Rgba::hex(0x4a5560));
    let a = knob_angle(f64::from(amount_unit(cx))).to_radians();
    c.line(
        (cx0, cy0),
        (cx0 + a.sin() * r * 0.7, cy0 - a.cos() * r * 0.7),
        2.0,
        Cap::Round,
        &Paint::Solid(Rgba::hex(0x5f6b7a)),
    );
}

fn amount_texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    let shown = format!("{:.0} %", f64::from(amount_unit(cx)) * 100.0);
    vec![surf_text(46.0, 25.0, 12.0, shown, DIM_ON_TEXT, false)]
}

/// The dimmed ornaments switch: a pill with its knob at the off side and the words
fn draw_ornaments(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rrect(0.0, 3.0, 38.0, 18.0, 9.0, &Paint::Solid(Rgba::hex(0x252b32)));
    c.stroke_rrect(0.5, 3.5, 37.0, 17.0, 9.0, 1.0, &Paint::Solid(Rgba::hex(0x3a4450)));
    c.fill_circle(12.0, 12.0, 7.0, &Paint::Solid(Rgba::hex(0x4a5560)));
    let _ = cx;
}

fn ornaments_texts(_: &SurfaceCx<'_>) -> Vec<SurfText> {
    vec![surf_text(48.0, 16.5, 11.0, Text::new("Ornaments").show(), DIM_ON_TEXT, false)]
}

// ---- the MIDI settings (the gear and its popover) --------------------------------------------------------------------

/// The view of the MIDI popover: the gear opens it (`Bind::View`), its close button shuts it. Its controls are the only
/// ones with this view, so the face shows them only while it is open
pub const MIDI_VIEW: u8 = 1;
/// The gear's place (the header's right, after the model's select) and its size
const GEAR_X: f32 = 712.0;
const GEAR_Y: f32 = 28.0;
const GEAR_S: f32 = 28.0;
/// The popover's place and size: under the header, over the drawing's top right
const POP_X: f32 = 548.0;
const POP_Y: f32 = 64.0;
const POP_W: f32 = 440.0;
const POP_H: f32 = 214.0;
/// The close button, in the popover's own coordinates
const CLOSE_X: f32 = POP_W - 108.0;
const CLOSE_Y: f32 = POP_H - 34.0;
const CLOSE_W: f32 = 88.0;
const CLOSE_H: f32 = 26.0;
/// The fields the popover shows and binds
const MIDI_FIELDS: &[&str] = &["articulation_cc", "keyswitch_base", "model", "tuning"];

/// The range of an integer field from the schema (the knob's travel, the wheel's and the entry's)
pub fn int_range(field: &str) -> (i64, i64) {
    (bass::DESCRIPTOR.schemas)().first().and_then(|s| s.fields.iter().find(|f| f.key == field)).map_or((0, 127), |f| {
        match &f.kind {
            lm_port::FieldKind::Int { min, max } => (*min, *max),
            _ => (0, 127),
        }
    })
}

/// The note name of a MIDI key, with middle C (60) the C4 (28 is the E1, the lowest string of a standard bass)
pub fn midi_name(key: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[usize::from(key % 12)], i32::from(key / 12) - 1)
}

/// The keyswitches of a model in a tuning, as the plugin plays them: the first key is the base, moved down under the
/// model's lowest string when it would be on top of the keys (the plugin's rule), and the five keys from there. Returns
/// the first key that plays, the last one, and whether the base was moved
pub fn keyswitches_of(model: &str, tuning: &str, base: i64) -> (u8, u8, bool) {
    let cap = layout_of(model, tuning).lowest_key().saturating_sub(5);
    let asked = base.clamp(0, 127) as u8;
    let first = asked.min(cap);
    (first, first + 4, first != asked)
}

/// The gear: a dark square with a cog, lit while the popover is open
fn draw_gear(c: &mut Canvas, on: bool) {
    let (fill, edge, ink) = if on { (ON_FILL, GREEN, ON_TEXT) } else { (OFF_FILL, OFF_EDGE, OFF_TEXT) };
    c.fill_rrect(0.0, 0.0, GEAR_S, GEAR_S, 4.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(0.5, 0.5, GEAR_S - 1.0, GEAR_S - 1.0, 4.0, 1.0, &Paint::Solid(Rgba::hex(edge)));
    let (mx, my) = (GEAR_S / 2.0, GEAR_S / 2.0);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let (dx, dy) = (a.cos(), a.sin());
        c.line(
            (mx + dx * 7.0, my + dy * 7.0),
            (mx + dx * 10.0, my + dy * 10.0),
            3.0,
            Cap::Round,
            &Paint::Solid(Rgba::hex(ink)),
        );
    }
    c.arc(mx - 6.0, my - 6.0, 12.0, 0.0, 360.0, 2.0, Cap::Round, Rgba::hex(ink));
}

/// The popover's backdrop and its close button's look (the knobs are drawn by the window over it; its words by
/// [`popover_texts`])
fn draw_popover(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rrect(0.0, 0.0, cx.w, cx.h, 8.0, &Paint::Solid(Rgba::hex(0x20262d)));
    c.stroke_rrect(0.5, 0.5, cx.w - 1.0, cx.h - 1.0, 8.0, 1.0, &Paint::Solid(Rgba::hex(OFF_EDGE)));
    c.fill_rrect(CLOSE_X, CLOSE_Y, CLOSE_W, CLOSE_H, 4.0, &Paint::Solid(Rgba::hex(OFF_FILL)));
    c.stroke_rrect(
        CLOSE_X + 0.5,
        CLOSE_Y + 0.5,
        CLOSE_W - 1.0,
        CLOSE_H - 1.0,
        4.0,
        1.0,
        &Paint::Solid(Rgba::hex(OFF_EDGE)),
    );
}

/// The popover's words: its title, the CC number, the first keyswitch (the requested one, by name and number), the keys
/// it plays, and when the plugin moved the first key, where it is; then the close button's word
fn popover_texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    let model = active_model(cx.field);
    let tuning = (cx.field)("tuning").as_text().unwrap_or("standard").to_owned();
    let cc = (cx.field)("articulation_cc").as_int().unwrap_or(32);
    let base = (cx.field)("keyswitch_base").as_int().unwrap_or(22).clamp(0, 127);
    let (first, last, moved) = keyswitches_of(model, &tuning, base);
    let named = |k: u8| format!("{} ({k})", midi_name(k));
    let mut out = vec![
        surf_text(20.0, 28.0, 13.0, Text::new("Configure MIDI").show(), TITLE, false),
        surf_text(20.0, 62.0, 11.0, Text::new("Articulation CC").show(), LABEL, false),
        surf_text(60.0, 92.0, 15.0, format!("CC {cc}"), TITLE, false),
        surf_text(20.0, 120.0, 11.0, Text::new("First keyswitch").show(), LABEL, false),
        surf_text(60.0, 146.0, 15.0, named(base as u8), TITLE, false),
        surf_text(
            60.0,
            165.0,
            11.0,
            Text::new("Keys: %1 to %2").show().replace("%1", &named(first)).replace("%2", &named(last)),
            DIM_ON_TEXT,
            false,
        ),
    ];
    if moved {
        let words = Text::new("Moved under the strings: %1").show().replace("%1", &named(first));
        out.push(surf_text(60.0, 183.0, 10.0, words, LABEL, false));
    }
    out.push(surf_text(
        CLOSE_X + CLOSE_W / 2.0,
        CLOSE_Y + CLOSE_H / 2.0 + 4.0,
        11.0,
        Text::new("Close").show(),
        OFF_TEXT,
        true,
    ));
    out
}

/// An integer field's knob on the popover: the window turns it (drag, wheel, typing, one undo step) and writes the field
fn int_knob(field: &'static str, x: f32, y: f32, name: &'static str) -> Control {
    let mut c = crate::spec::knob(field, x, y, KnobStyle::Dark28, 1.0, name, "", "");
    if let Kind::Knob(k) = &mut c.kind {
        k.int_field = true;
    }
    c.id = lm_port::intern(&format!("baixo-lm-midi-{field}"));
    c.tip = Text::new(name);
    c.view = Some(MIDI_VIEW);
    c
}

// ---- the panel ------------------------------------------------------------------------------------------------------

/// The hot spots of one switch: one on each half, each selecting its choice (the ring is drawn on its half)
fn switch_controls(model: &'static str, sw: &BoardSwitch, controls: &mut Vec<Control>) {
    for (key, at) in [(sw.low_key, sw.low), (sw.high_key, sw.high)] {
        let id: &'static str = lm_port::intern(&format!("baixo-lm-{model}-{}-{key}", sw.field));
        let spec = ToggleSpec { bind: Bind::Choice { field: sw.field, key }, w: 8.0, h: 8.0, draw: draw_switch };
        let mut c = control(id, at.0 - 4.0, panel_y(at.1) - 4.0, Kind::Toggle(spec), "Switch");
        c.only = Some(("model", model));
        c.only_by = Some(active_model);
        controls.push(c);
    }
}

/// The face's panel: the stage (the drawing, the pluck marker, the knobs and switches, the fretboard), the bands of
/// options under it, and the model's dropdown
pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let mut labels = vec![
        text(24.0, 30.0, 24.0, "Baixo LM", TITLE),
        text(24.0, 58.0, 11.0, "Electric bass with physical modelling", DIM),
        text(420.0, 12.0, 10.0, "Model", DIM),
    ];

    // the drawing: the stage's whole width, from the top of the stage
    let stage = surface_spec(W, STAGE_H, "", &[], &["model"], draw_stage, 0);
    controls.push(control("baixo-lm-stage", 0.0, STAGE_Y, Kind::Surface(stage), "Baixo LM"));

    // the fretboard: a press on the drawing plays the note under it, until the release; the marker and the knobs are
    // drawn after it (and so take the press where they are)
    let neck = surface_spec(W, STAGE_H, "", &[], &["model", "tuning"], draw_nothing, 0);
    let mut fretboard = control("baixo-lm-fretboard", 0.0, STAGE_Y, Kind::Surface(neck), "Fretboard");
    fretboard.notes = Some(notes_at as NotesFn);
    controls.push(fretboard);

    // each model's own pluck marker, switches and knobs, shown for that model only
    for (i, &model) in AVAILABLE_MODELS.iter().enumerate() {
        let (x0, y0, w, h) = pluck_frame(model);
        let mut marker = surface_spec(w, h, "pluck_at", &["pluck_at"], &[], draw_pluck, i as u32);
        marker.texts = Some(pluck_texts);
        marker.handles = Some(pluck_handles);
        marker.drag = Some(pluck_drag);
        marker.wheel = true;
        marker.set_on_press = true;
        let id: &'static str = lm_port::intern(&format!("baixo-lm-{model}-pluck"));
        let mut c = control(id, x0, panel_y(y0), Kind::Surface(marker), "Pluck");
        c.only = Some(("model", model));
        c.only_by = Some(active_model);
        controls.push(c);
        for knob in (drawing_of(model).board)().knobs {
            let margin = 1.0;
            let size = 2.0 * (knob.r + margin);
            let id: &'static str = lm_port::intern(&format!("baixo-lm-{model}-{}", knob.param));
            let reads: &'static [&'static str] = Box::leak(Box::new([knob.param]));
            let mut spec = surface_spec(size, size, knob.param, reads, &[], draw_knob, i as u32);
            spec.handles = Some(knob_handles);
            spec.drag = Some(knob_drag);
            spec.wheel = true;
            let mut c = control(
                id,
                knob.c.0 - size / 2.0,
                panel_y(knob.c.1) - size / 2.0,
                Kind::Surface(spec),
                knob_text(model, knob.param),
            );
            c.only = Some(("model", model));
            c.only_by = Some(active_model);
            controls.push(c);
        }
        // the switches after the knobs: where a knob's square and a switch's square share a corner, the switch (which
        // lies outside the knob's round body) takes the press
        for sw in (drawing_of(model).board)().switches {
            switch_controls(model, &sw, &mut controls);
        }
    }

    // the model: a select in the header, its models that do not sound yet dimmed
    let mut model = crate::spec::combo("model", 420.0, 28.0, 280.0, "Model", items("model", &MODELS[..]));
    if let Kind::Combo(cb) = &mut model.kind {
        cb.disabled = UNAVAILABLE.as_slice();
    }
    controls.push(model);
    // the MIDI settings' gear, after the model's select (its popover is at the end of the panel)
    let mut gear = control(
        "baixo-lm-midi-open",
        GEAR_X,
        GEAR_Y,
        Kind::Toggle(ToggleSpec { bind: Bind::View(MIDI_VIEW), w: GEAR_S, h: GEAR_S, draw: draw_gear }),
        "Configure MIDI",
    );
    gear.tip = Text::new("Configure MIDI");
    controls.push(gear);

    // the instrument's and the hand's, the room's, then the performer's: headings, and the rows of each
    let heads = [(0usize, BAND_Y, "Instrument"), (1, BAND_Y, "Hand"), (0, BAND_Y2, "Room"), (1, BAND_Y2, "Performer")];
    for (col, y, key) in heads {
        labels.push(text(COL_X[col], y, 12.0, key, HEAD));
    }
    let row = |band_y: f32, i: usize| band_y + 24.0 + i as f32 * ROW;
    segmented(&mut controls, &mut labels, "strings", "Strings", COL_X[0], row(BAND_Y, 0), 0);
    segmented(&mut controls, &mut labels, "gauge", "Gauge", COL_X[0], row(BAND_Y, 1), 1);
    segmented(&mut controls, &mut labels, "tuning", "Tuning", COL_X[0], row(BAND_Y, 2), 2);
    segmented(&mut controls, &mut labels, "string_age", "String age", COL_X[0], row(BAND_Y, 3), 3);
    segmented(&mut controls, &mut labels, "technique", "Technique", COL_X[1], row(BAND_Y, 0), 4);
    segmented(&mut controls, &mut labels, "hand_firmness", "Fretting firmness", COL_X[1], row(BAND_Y, 1), 5);
    segmented(&mut controls, &mut labels, "vibrato", "Vibrato", COL_X[1], row(BAND_Y, 2), 6);
    segmented(&mut controls, &mut labels, "playing_noises", "Playing noises", COL_X[0], row(BAND_Y2, 0), 7);
    segmented(&mut controls, &mut labels, "stage_feedback", "Amp feedback", COL_X[0], row(BAND_Y2, 1), 8);

    // the performer: shown, dimmed, "em breve", and not interactive (its profile, amount and ornaments are not wired)
    let badge_x = COL_X[1] + 112.0;
    let mut badge = surface_spec(84.0, 18.0, "", &[], &[], draw_badge, DIM_TAG);
    badge.texts = Some(badge_texts);
    controls.push(control("baixo-lm-performer-badge", badge_x, BAND_Y2 - 2.0, Kind::Surface(badge), "Coming soon"));
    let profile_y = row(BAND_Y2, 0);
    labels.push(text(COL_X[1], profile_y + 10.0, 11.0, "Profile", LABEL));
    let reads: &'static [&'static str] = Box::leak(Box::new(["performer_profile"]));
    let mut profile = surface_spec(COL_W - LABEL_W, 34.0, "", &[], reads, draw_segments, DIM_TAG);
    profile.texts = Some(segment_texts);
    controls.push(control(
        "baixo-lm-performer-profile",
        COL_X[1] + LABEL_W,
        profile_y,
        Kind::Surface(profile),
        "Profile",
    ));
    let amount_y = profile_y + 34.0 + 10.0;
    labels.push(text(COL_X[1], amount_y + 12.0, 11.0, "Amount", LABEL));
    let mut amount = surface_spec(110.0, 40.0, "", &[], &["performer_amount"], draw_amount, DIM_TAG);
    amount.texts = Some(amount_texts);
    controls.push(control("baixo-lm-performer-amount", COL_X[1] + LABEL_W, amount_y, Kind::Surface(amount), "Amount"));
    let mut ornaments = surface_spec(170.0, 24.0, "", &[], &["performer_ornaments"], draw_ornaments, DIM_TAG);
    ornaments.texts = Some(ornaments_texts);
    controls.push(control(
        "baixo-lm-performer-ornaments",
        COL_X[1] + LABEL_W + 124.0,
        amount_y + 8.0,
        Kind::Surface(ornaments),
        "Ornaments",
    ));

    // the MIDI popover, last (drawn over the rest): its backdrop and words, the two integer fields as knobs, and the
    // close button (view 0 again). Shown only in its view
    let mut back = surface_spec(POP_W, POP_H, "", &[], MIDI_FIELDS, draw_popover, 0);
    back.texts = Some(popover_texts);
    let mut popover = control("baixo-lm-midi-popover", POP_X, POP_Y, Kind::Surface(back), "Configure MIDI");
    popover.view = Some(MIDI_VIEW);
    controls.push(popover);
    controls.push(int_knob("articulation_cc", POP_X + 20.0, POP_Y + 72.0, "Articulation CC"));
    controls.push(int_knob("keyswitch_base", POP_X + 20.0, POP_Y + 130.0, "First keyswitch"));
    let mut close = control(
        "baixo-lm-midi-close",
        POP_X + CLOSE_X,
        POP_Y + CLOSE_Y,
        Kind::Toggle(ToggleSpec { bind: Bind::View(0), w: CLOSE_W, h: CLOSE_H, draw: draw_nothing_toggle }),
        "Close",
    );
    close.view = Some(MIDI_VIEW);
    controls.push(close);

    PanelSpec {
        plugin: ID,
        size: (W, H),
        background: None,
        view_backgrounds: &[],
        fill: PANEL_FILL,
        controls,
        labels,
        file_drop: None,
    }
});

/// What the face's pictures need of a state: the parameters' values and the choice fields' values
pub struct State<'a> {
    pub value: &'a dyn Fn(&str) -> f64,
    pub field: &'a dyn Fn(&str) -> Value,
    /// The panel's view (the MIDI popover is [`MIDI_VIEW`]): the views' controls are drawn only in theirs
    pub view: u8,
}

impl std::fmt::Debug for State<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("State")
    }
}

/// Whether a control is shown for the state (its `only`, as the window decides it)
fn shown(c: &Control, state: &State<'_>) -> bool {
    c.view.is_none_or(|v| v == state.view)
        && c.only.is_none_or(|(f, k)| match c.only_by {
            Some(key) => key(state.field) == k,
            None => (state.field)(f).as_text() == Some(k),
        })
}

/// The surface's context for the pictures: the state's values, no live frame, no drag
fn with_cx<R>(s: &SurfaceSpec, state: &State<'_>, f: impl FnOnce(&SurfaceCx<'_>) -> R) -> R {
    let range = |_: &str| (0.0, 10.0);
    let sc = SurfaceCx {
        w: s.w,
        h: s.h,
        param: state.value,
        field: state.field,
        frame: &[],
        active: None,
        range: &range,
        peaks: None,
        window: (0.0, 1.0),
        rate: 48_000.0,
        primary: s.primary,
        tag: s.tag,
        zoom: 0.0,
        history: &[],
        press: (0.0, 0.0),
        base: state.value,
        hover: None,
        bypass: false,
        local: &|_| None,
        dragging: None,
    };
    f(&sc)
}

/// The face's raster as the surfaces draw it at the state's values: the stage with the model's drawing, its marker,
/// knobs and switches, the segmented buttons and the performer's section. The combos and the texts are drawn by the
/// window (GPUI); the pictures leave them out and the picture tool adds them with [`surface_texts`] and the labels
pub fn picture(scale: f32, state: &State<'_>) -> Canvas {
    let mut out = Canvas::new(W, H, scale);
    out.fill_rect(0.0, 0.0, W, H, Rgba::hex(PANEL_FILL));
    for c in PANEL.controls.iter() {
        if !shown(c, state) {
            continue;
        }
        match &c.kind {
            Kind::Surface(s) if c.notes.is_none() => {
                let mut cv = Canvas::new(s.w, s.h, scale);
                with_cx(s, state, |sc| (s.draw)(&mut cv, sc));
                out.composite(&cv, c.x, c.y);
            }
            Kind::Toggle(t) => {
                let on = match t.bind {
                    Bind::Choice { field, key } => (state.field)(field).as_text() == Some(key),
                    Bind::View(n) => state.view == n,
                    _ => false,
                };
                let mut cv = Canvas::new(t.w, t.h, scale);
                (t.draw)(&mut cv, on);
                out.composite(&cv, c.x, c.y);
            }
            Kind::Knob(k) if k.int_field => {
                // an integer field's knob: its pointer at the field's value over the schema's travel
                let (lo, hi) = int_range(k.param);
                let range = KnobRange { min: lo as f64, max: hi as f64, step: 1.0, center: lo as f64, log: false };
                let v = (state.field)(k.param).as_int().unwrap_or(lo) as f64;
                let (w, h) = c.size();
                let mut cv = Canvas::new(w, h, scale);
                widgets::draw_knob(&mut cv, &k.style, range.angle(v), range.angle(range.center), true);
                out.composite(&cv, c.x, c.y);
            }
            _ => {}
        }
    }
    out
}

/// The texts of the surfaces the state shows, at their places on the panel (the picture tool draws them with a font;
/// the window draws the same from the surfaces' texts): each with its x, its baseline and its text
pub fn surface_texts(state: &State<'_>) -> Vec<(f32, f32, SurfText)> {
    // the shown controls in drawing order: a text under a later surface of a view (the popover's backdrop) is hidden by
    // it, as the window draws it
    let shown_controls: Vec<&Control> = PANEL.controls.iter().filter(|c| shown(c, state)).collect();
    let mut out = Vec::new();
    for (i, c) in shown_controls.iter().enumerate() {
        if let Kind::Surface(s) = &c.kind {
            if let Some(tf) = s.texts {
                for t in with_cx(s, state, |sc| tf(sc)) {
                    let (ax, ay) = (c.x + t.x, c.y + t.y);
                    let covered = shown_controls[i + 1..].iter().any(|o| {
                        let (w, h) = o.size();
                        o.view.is_some()
                            && matches!(o.kind, Kind::Surface(_))
                            && ax >= o.x
                            && ax <= o.x + w
                            && ay >= o.y
                            && ay <= o.y + h
                    });
                    if !covered {
                        out.push((c.x, c.y, t));
                    }
                }
            }
        }
    }
    out
}

/// The text a choice of a select shows, for the pictures (the window's are the same words)
pub fn choice_words(field: &str, key: &str) -> &'static str {
    choice_text(field, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{ComboSpec, Kind};
    use lm_plugins_modeling::bass::{
        GAUGES, HAND_FIRMNESS, PERFORMER_PROFILES, PLAYING_NOISES, STAGE_FEEDBACK, STRING_AGES, STRING_SETS,
        TECHNIQUES, TUNINGS, VIBRATOS, knobs_of,
    };

    /// The one select of a field
    fn select(field: &str) -> &'static ComboSpec {
        let found: Vec<&ComboSpec> = PANEL
            .controls
            .iter()
            .filter_map(|c| match &c.kind {
                Kind::Combo(cb) if cb.field == field => Some(cb),
                _ => None,
            })
            .collect();
        assert_eq!(found.len(), 1, "one select for {field}");
        found[0]
    }

    /// The choices of a field as its segmented buttons bind them: (key, control), in the order of the row
    fn segments(field: &str) -> Vec<(&'static str, &'static Control)> {
        PANEL
            .controls
            .iter()
            .filter_map(|c| match &c.kind {
                Kind::Toggle(ToggleSpec { bind: Bind::Choice { field: f, key }, .. }) if *f == field => Some((*key, c)),
                _ => None,
            })
            .collect()
    }

    /// The rectangle of a control on the panel
    fn rect(c: &Control) -> (f32, f32, f32, f32) {
        let (w, h) = c.size();
        (c.x, c.y, c.x + w, c.y + h)
    }

    fn overlaps(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
        a.0 < b.2 - 0.01 && b.0 < a.2 - 0.01 && a.1 < b.3 - 0.01 && b.1 < a.3 - 0.01
    }

    #[test]
    fn each_available_model_has_its_drawing_and_shows_exactly_its_knobs() {
        for model in AVAILABLE_MODELS {
            let mut drawn: Vec<&str> = (drawing_of(model).board)().knobs.iter().map(|k| k.param).collect();
            let mut want = knobs_of(model).to_vec();
            drawn.sort();
            want.sort();
            assert_eq!(drawn, want, "{model}: the drawing's knobs are the model's");
            // the hot spots with a value are the knobs and the pluck marker (the parameter its drag writes)
            want.push("pluck_at");
            want.sort();
            let mut hot: Vec<&str> = PANEL
                .controls
                .iter()
                .filter(|c| c.only == Some(("model", model)))
                .filter_map(|c| match &c.kind {
                    Kind::Surface(s) if s.handles.is_some() && !s.primary.is_empty() => Some(s.primary),
                    _ => None,
                })
                .collect();
            hot.sort();
            assert_eq!(hot, want, "{model}: the hot spots are the knobs and the marker");
        }
    }

    #[test]
    fn the_knobs_and_switches_sit_on_the_stage() {
        for c in PANEL.controls.iter().filter(|c| c.only.is_some()) {
            let (w, h) = c.size();
            assert!(c.x >= 0.0 && c.x + w <= W, "{}: across the panel", c.id);
            assert!(c.y >= STAGE_Y && c.y + h <= STAGE_Y + STAGE_H, "{}: on the stage", c.id);
        }
    }

    #[test]
    fn the_drawing_is_cropped_to_its_own_height_inside_the_stage() {
        // the drawing's content is within the stage for every model: its top and bottom are inside the 312 px
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            let (top, bottom) = band(&board);
            assert!(panel_y(top - 44.0) >= STAGE_Y, "{model}: the marker's label is on the stage");
            assert!(panel_y(bottom + 12.0) <= STAGE_Y + STAGE_H, "{model}: the strings are on the stage");
        }
    }

    #[test]
    fn each_choice_of_four_or_fewer_is_a_segmented_row_bound_to_its_field() {
        let want: [(&str, &[&str]); 10] = [
            ("strings", &STRING_SETS[..]),
            ("gauge", &GAUGES[..]),
            ("tuning", &TUNINGS[..]),
            ("string_age", &STRING_AGES[..]),
            ("technique", &TECHNIQUES[..]),
            ("hand_firmness", &HAND_FIRMNESS[..]),
            ("vibrato", &VIBRATOS[..]),
            ("playing_noises", &PLAYING_NOISES[..]),
            ("stage_feedback", &STAGE_FEEDBACK[..]),
            ("performer_profile", &PERFORMER_PROFILES[..]),
        ];
        for (field, keys) in want {
            assert!(keys.len() <= 4, "{field}: a segmented row has at most four choices");
            assert!(
                PANEL.controls.iter().all(|c| !matches!(&c.kind, Kind::Combo(cb) if cb.field == field)),
                "{field}: no dropdown"
            );
            if field == "performer_profile" {
                // the performer is shown, not interactive: no binding (see the performer test)
                continue;
            }
            let got: Vec<&str> = segments(field).iter().map(|(k, _)| *k).collect();
            assert_eq!(got, keys.to_vec(), "{field}: one button per choice, in the schema's order");
            for (key, c) in segments(field) {
                assert!(!choice_text(field, key).is_empty(), "{field}/{key}: a name in pt-BR");
                assert!(c.only.is_none(), "{field}/{key}: shown in every model");
            }
        }
    }

    #[test]
    fn the_segmented_buttons_of_a_row_are_adjacent_and_within_the_bands() {
        for field in GROUPS {
            let buttons = segments(field);
            for pair in buttons.windows(2) {
                let (a, b) = (rect(pair[0].1), rect(pair[1].1));
                assert!((a.1 - b.1).abs() < 0.01, "{field}: one row");
                assert!((b.0 - a.2 - SEG_GAP).abs() < 0.01, "{field}: adjacent, {SEG_GAP} px apart");
            }
            for (_, c) in buttons {
                assert!(c.y >= BAND_Y && c.y + SEG_H <= H, "{field}: in the band");
            }
        }
    }

    #[test]
    fn the_model_stays_a_dropdown_and_the_models_that_do_not_sound_are_dimmed() {
        let cb = select("model");
        let items: Vec<&str> = cb.items.iter().map(|i| i.key).collect();
        assert_eq!(items, MODELS.to_vec(), "every model is listed");
        for model in MODELS {
            let available = AVAILABLE_MODELS.contains(&model);
            assert_eq!(cb.disabled.contains(&model), !available, "{model}: dimmed exactly when not available");
        }
        assert_eq!(cb.disabled.len() + AVAILABLE_MODELS.len(), MODELS.len());
    }

    #[test]
    fn each_choice_has_a_name_in_pt_br() {
        for (field, keys) in [("performer_profile", &PERFORMER_PROFILES[..]), ("strings", &STRING_SETS[..])] {
            for key in keys {
                assert!(!choice_text(field, key).is_empty(), "{field}/{key}: a name");
            }
        }
        for item in &select("model").items {
            assert!(!item.text.key.is_empty(), "model/{}: a name in pt-BR", item.key);
        }
    }

    #[test]
    fn the_pluck_marker_maps_x_to_the_parameter_and_back_on_every_model() {
        let (lo, hi) = (f64::from(bass::PLUCK_AT_RANGE.0), f64::from(bass::PLUCK_AT_RANGE.1));
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            // the parameter's value -> the place on the strings -> the value again, across the range
            for at in [0.02f32, 0.05, 0.09, 0.15, 0.22, 0.30] {
                let back = pluck_at_x(&board, pluck_x(&board, at));
                assert!((back - f64::from(at)).abs() < 1e-4, "{model}: {at} comes back as {back}");
            }
            // and the place -> the value -> the place, every point from the bridge to the far end of the range
            let (far, near) = (pluck_x(&board, bass::PLUCK_AT_RANGE.1), pluck_x(&board, bass::PLUCK_AT_RANGE.0));
            let mut x = far;
            while x <= near {
                let at = pluck_at_x(&board, x);
                assert!((lo..=hi).contains(&at), "{model}: {x} is in the range ({at})");
                assert!((pluck_x(&board, at as f32) - x).abs() < 1e-2, "{model}: {x} maps to its own place");
                x += 1.0;
            }
            // a larger value is farther from the bridge (a smaller x): the grip moves the way the string is plucked
            assert!(
                pluck_x(&board, 0.30) < pluck_x(&board, 0.09) && pluck_x(&board, 0.09) < pluck_x(&board, 0.02),
                "{model}: order"
            );
            // past the bridge the value is the range's bottom, past the far end its top
            assert_eq!(pluck_at_x(&board, bridge_x(&board) + 50.0), lo, "{model}: past the bridge");
            assert_eq!(pluck_at_x(&board, pluck_x(&board, 0.9)), hi, "{model}: past the far end");
        }
    }

    #[test]
    fn the_pluck_label_gives_the_distance_from_the_bridge_in_millimetres() {
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            for at in [0.02f32, 0.09, 0.30] {
                let mm = pluck_mm(&board, at);
                assert_eq!(mm, (at * board.scale_mm).round() as u32, "{model}: {at} of the scale");
                assert!(pluck_label(&board, at).contains(&format!("{mm} mm")), "{model}: the label gives the distance");
            }
        }
    }

    #[test]
    fn the_marker_frame_holds_the_whole_range_and_the_label_stays_in_it() {
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            let (x0, _, w, _) = pluck_frame(model);
            for at in [bass::PLUCK_AT_RANGE.0, bass::PLUCK_AT_RANGE.1] {
                let x = pluck_x(&board, at) - x0;
                assert!((0.0..=w).contains(&x), "{model}: the grip at {at} is in the frame");
            }
            // the label at the bridge end is kept inside the frame (its half width from each side)
            let words = pluck_label(&board, bass::PLUCK_AT_RANGE.0);
            let half = label_width(&words) / 2.0;
            let lx = label_x(w, pluck_x(&board, bass::PLUCK_AT_RANGE.0) - x0, half);
            assert!(lx - half >= 0.0 && lx + half <= w, "{model}: the label fits the frame");
        }
    }

    #[test]
    fn the_marker_drag_writes_the_pluck_at_parameter_as_it_moves() {
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            let (x0, _, w, _) = pluck_frame(model);
            let marker = PANEL
                .controls
                .iter()
                .find(|c| c.id == lm_port::intern(&format!("baixo-lm-{model}-pluck")))
                .expect("the marker");
            let Kind::Surface(m) = &marker.kind else { panic!("{model}: the marker is a surface") };
            assert_eq!(m.primary, "pluck_at", "{model}: the marker is the pluck_at parameter");
            assert!(m.handles.is_some() && m.drag.is_some(), "{model}: a parameter drag, no field drag");
            let state_field = |k: &str| if k == "model" { Value::text(model) } else { Value::default() };
            let value = |k: &str| if k == "pluck_at" { 0.09 } else { 0.0 };
            let state = State { value: &value, field: &state_field, view: 0 };
            let drag = m.drag.expect("a drag");
            let mut x = 0.0;
            while x <= w {
                let written = with_cx(m, &state, |sc| drag(sc, 0, x, 0.0));
                assert_eq!(written, vec![("pluck_at", pluck_at_x(&board, x + x0))], "{model}: at {x}");
                x += 3.0;
            }
            // a grip dropped at a place writes the value of that place
            let written = with_cx(m, &state, |sc| drag(sc, 0, pluck_x(&board, 0.12) - x0, 0.0));
            assert!((written[0].1 - 0.12).abs() < 1e-4, "{model}: 0.12 is where it is dropped");
        }
    }

    #[test]
    fn every_parameter_and_field_of_schema_v7_is_bound_by_the_face() {
        let schema = (bass::DESCRIPTOR.schemas)();
        let s = &schema[0];
        assert_eq!(s.version, 7, "the face is the schema v7");
        // each parameter is the primary (the MIDI target and the drag) of a control on some model
        let primaries: Vec<&str> = PANEL
            .controls
            .iter()
            .filter_map(|c| match &c.kind {
                Kind::Surface(s) => Some(s.primary),
                _ => None,
            })
            .collect();
        for p in &s.params {
            assert!(primaries.contains(&p.key), "{}: a control turns it", p.key);
        }
        // each choice field is bound by a segment, a select, a switch, or read by a surface of the face
        let mut bound: Vec<&str> = Vec::new();
        for c in &PANEL.controls {
            match &c.kind {
                Kind::Toggle(ToggleSpec { bind: Bind::Choice { field, .. } | Bind::Flag { field }, .. }) => {
                    bound.push(*field)
                }
                Kind::Combo(cb) => bound.push(cb.field),
                Kind::Knob(k) if k.int_field => bound.push(k.param),
                Kind::Surface(sp) => bound.extend(sp.field_reads.iter().copied()),
                _ => {}
            }
        }
        let unbound: Vec<&str> = s.fields.iter().map(|f| f.key).filter(|k| !bound.contains(k)).collect();
        assert!(unbound.is_empty(), "every field of the face is bound: {unbound:?}");
    }

    /// The fields the popover reads, as the caller sets them (the value closure is the pots', unused here)
    fn midi_state(
        model: &'static str,
        tuning: &'static str,
        cc: i64,
        base: i64,
    ) -> (impl Fn(&str) -> f64, impl Fn(&str) -> Value) {
        let field = move |k: &str| match k {
            "model" => Value::text(model),
            "tuning" => Value::text(tuning),
            "articulation_cc" => Value::int(cc),
            "keyswitch_base" => Value::int(base),
            _ => Value::default(),
        };
        (|_: &str| 0.0, field)
    }

    #[test]
    fn the_midi_integers_are_knobs_with_the_schema_range_behind_the_gear() {
        for field in ["articulation_cc", "keyswitch_base"] {
            assert_eq!(int_range(field), (0, 127), "{field}: the schema's range");
            let k = PANEL
                .controls
                .iter()
                .find(|c| matches!(&c.kind, Kind::Knob(k) if k.int_field && k.param == field))
                .unwrap_or_else(|| panic!("{field}: a knob turns it"));
            assert_eq!(k.view, Some(MIDI_VIEW), "{field}: on the popover only");
        }
        // the gear opens the popover (its view), and the close button shuts it
        let gear = PANEL.controls.iter().find(|c| c.id == "baixo-lm-midi-open").expect("the gear");
        assert!(
            matches!(&gear.kind, Kind::Toggle(t) if matches!(t.bind, Bind::View(MIDI_VIEW))),
            "the gear opens the view"
        );
        assert!(gear.view.is_none(), "the gear is always there");
        let close = PANEL.controls.iter().find(|c| c.id == "baixo-lm-midi-close").expect("the close button");
        assert!(matches!(&close.kind, Kind::Toggle(t) if matches!(t.bind, Bind::View(0))), "the close shuts the view");
        assert_eq!(close.view, Some(MIDI_VIEW));
        // the popover is in its view only: the stage and the bands are in every view
        for c in PANEL.controls.iter().filter(|c| c.view.is_some()) {
            assert_eq!(c.view, Some(MIDI_VIEW), "{}: the popover's view", c.id);
        }
    }

    #[test]
    fn the_popover_shows_only_when_open_and_the_knobs_fit_inside_it() {
        let (value, field) = midi_state("precision", "standard", 32, 22);
        let open = State { value: &value, field: &field, view: MIDI_VIEW };
        let shut = State { value: &value, field: &field, view: 0 };
        let texts = |s: &State<'_>| surface_texts(s).into_iter().map(|(_, _, t)| t.text).collect::<Vec<String>>();
        assert!(texts(&open).iter().any(|t| t == "CC 32"), "the CC is written: {:?}", texts(&open));
        assert!(!texts(&shut).iter().any(|t| t == "CC 32"), "the popover is shut in view 0");
        // the stage's own words under the popover are hidden by it (the pluck marker's label is not drawn over it)
        assert!(
            !texts(&open).iter().any(|t| t.contains(" mm ")),
            "the marker's label is under the popover: {:?}",
            texts(&open)
        );
        assert!(texts(&shut).iter().any(|t| t.contains(" mm ")), "the marker's label is in view 0");
        for c in PANEL.controls.iter().filter(|c| c.view == Some(MIDI_VIEW)) {
            let (w, h) = c.size();
            assert!(
                c.x >= POP_X - 0.01 && c.x + w <= POP_X + POP_W + 0.01 && c.y + h <= POP_Y + POP_H + 0.01,
                "{}: in the popover",
                c.id
            );
        }
    }

    #[test]
    fn the_keyswitch_names_and_their_effective_range() {
        assert_eq!(midi_name(26), "D1");
        assert_eq!(midi_name(28), "E1");
        assert_eq!(midi_name(22), "A#0");
        assert_eq!(midi_name(60), "C4");
        // a standard precision: the lowest key is the E1, so the first key is the base (22 to 26 are under it)
        assert_eq!(keyswitches_of("precision", "standard", 22), (22, 26, false));
        // a drop D (the D1 open) moves the base down, to stay under the lowest string
        let (first, last, moved) = keyswitches_of("precision", "drop_d", 26);
        assert!(
            moved && first < 26 && last < layout_of("precision", "drop_d").lowest_key(),
            "drop D moves the base under the strings: {first}..{last}"
        );
        // on every model and tuning the keys sit under the lowest string, and an unmoved base is the one asked
        for model in AVAILABLE_MODELS {
            for tuning in TUNINGS {
                let lowest = layout_of(model, tuning).lowest_key();
                for base in [0i64, 22, 26, 40, 127] {
                    let (first, last, moved) = keyswitches_of(model, tuning, base);
                    assert!(last < lowest, "{model}/{tuning}: the keys are under the strings");
                    assert_eq!(moved, first != base.clamp(0, 127) as u8, "{model}/{tuning}: moved is the shift");
                    assert_eq!(last, first + 4, "{model}/{tuning}: five keys");
                }
            }
        }
    }

    #[test]
    fn the_popover_writes_the_keyswitch_name_and_the_range_it_plays() {
        let (value, field) = midi_state("precision", "drop_d", 32, 26);
        let open = State { value: &value, field: &field, view: MIDI_VIEW };
        let texts: Vec<String> = surface_texts(&open).into_iter().map(|(_, _, t)| t.text).collect();
        assert!(texts.iter().any(|t| t == "D1 (26)"), "the base by name: {texts:?}");
        let (first, _, moved) = keyswitches_of("precision", "drop_d", 26);
        assert!(moved, "drop D moves the base");
        // the words are the template's own, in the language the tests run in, filled as the face fills them
        let keys = Text::new("Keys: %1 to %2")
            .show()
            .replace("%1", &format!("{} ({first})", midi_name(first)))
            .replace("%2", &format!("{} ({})", midi_name(first + 4), first + 4));
        assert!(texts.contains(&keys), "the keys it plays: {keys} in {texts:?}");
        let moved =
            Text::new("Moved under the strings: %1").show().replace("%1", &format!("{} ({first})", midi_name(first)));
        assert!(texts.contains(&moved), "the move is said: {moved} in {texts:?}");
    }

    #[test]
    fn no_two_hot_spots_of_a_model_overlap() {
        // The hot spots are rectangles (the window hit-tests them so). Three pairs may share a corner, each checked by
        // its own rule: two knobs (their round bodies must not touch: the test below), a knob and a switch (the switch's
        // centre is outside the knob's round body, and the switch is listed after the knob so it takes the corner), and
        // the marker, which is the strings' band under the knobs and switches by design. Every other pair must not overlap.
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            let knob_ids: Vec<String> = board.knobs.iter().map(|k| format!("baixo-lm-{model}-{}", k.param)).collect();
            let hot: Vec<(&str, bool, (f32, f32, f32, f32))> = PANEL
                .controls
                .iter()
                .filter(|c| c.only.is_none_or(|(_, m)| m == model))
                .filter(|c| !c.id.ends_with("-pluck"))
                .filter(|c| match &c.kind {
                    Kind::Toggle(_) => true,
                    Kind::Surface(s) => s.handles.is_some(),
                    _ => false,
                })
                .map(|c| (c.id, knob_ids.iter().any(|k| k == c.id), rect(c)))
                .collect();
            for i in 0..hot.len() {
                for j in i + 1..hot.len() {
                    let (a, b) = (&hot[i], &hot[j]);
                    if !overlaps(a.2, b.2) {
                        continue;
                    }
                    let switch = if a.1 && !b.1 && !b.0.ends_with("-pluck") {
                        Some(b)
                    } else if b.1 && !a.1 && !a.0.ends_with("-pluck") {
                        Some(a)
                    } else {
                        None
                    };
                    if a.1 && b.1 {
                        continue; // two knobs: the round bodies, below
                    }
                    // the two positions of one switch (a slider's halves, 8.2 px apart on the drawing) may share a corner
                    if a.0.rsplit_once('-').map(|x| x.0) == b.0.rsplit_once('-').map(|x| x.0)
                        && (a.0.contains("bass_switch") || a.0.contains("pickup_select"))
                    {
                        continue;
                    }
                    if let Some(sw) = switch {
                        let knob = if sw.0 == a.0 { b } else { a };
                        let k = board.knobs.iter().find(|k| knob.0.ends_with(k.param)).expect("the knob");
                        let (sx, sy) = ((sw.2.0 + sw.2.2) / 2.0, (sw.2.1 + sw.2.3) / 2.0);
                        let (kx, ky) = (k.c.0, panel_y(k.c.1));
                        let d = ((sx - kx).powi(2) + (sy - ky).powi(2)).sqrt();
                        assert!(d > k.r, "{model}: the switch {} is outside the knob {}'s body", sw.0, knob.0);
                        continue;
                    }
                    assert!(!overlaps(a.2, b.2), "{model}: {} and {} overlap", a.0, b.0);
                }
            }
        }
    }

    #[test]
    fn the_knobs_round_bodies_do_not_overlap() {
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            for (i, a) in board.knobs.iter().enumerate() {
                for b in &board.knobs[i + 1..] {
                    let d = ((a.c.0 - b.c.0).powi(2) + (a.c.1 - b.c.1).powi(2)).sqrt();
                    assert!(d >= a.r + b.r, "{model}: the knobs {} and {} touch", a.param, b.param);
                }
            }
        }
    }

    #[test]
    fn the_performer_section_is_shown_dimmed_and_not_interactive() {
        for c in PANEL.controls.iter().filter(|c| c.id.starts_with("baixo-lm-performer")) {
            match &c.kind {
                Kind::Surface(s) => {
                    assert!(s.handles.is_none() && s.drag.is_none() && !s.wheel, "{}: not interactive", c.id);
                    assert!(c.notes.is_none(), "{}: no notes", c.id);
                }
                _ => panic!("{}: the performer is drawn, not a control", c.id),
            }
        }
        // no control binds a performer field, and the section is the one of the performer
        let bound = PANEL.controls.iter().any(|c| match &c.kind {
            Kind::Toggle(t) => {
                matches!(t.bind, Bind::Choice { field, .. } | Bind::Flag { field } if field.starts_with("performer"))
            }
            _ => false,
        });
        assert!(!bound, "no performer field is bound");
        assert!(PANEL.labels.iter().any(|l| l.text.key == "Performer"), "the performer's heading");
    }

    #[test]
    fn the_scale_is_the_twelfth_root_rule() {
        assert_eq!(fret_mm(864.0, 0), 0.0);
        assert!((fret_mm(864.0, 12) - 432.0).abs() < 1e-3, "the octave is the middle of the string");
        // (the drawing's own note: fret 20 is at 592 mm)
        assert!((fret_mm(864.0, 20) - 591.9).abs() < 0.2, "the twentieth fret: {}", fret_mm(864.0, 20));
    }

    /// The layer point of the middle of `fret`'s cell on string `s` (fret 0: the open string, the headstock side)
    fn point_on(board: &Board, s: usize, fret: u8) -> (f32, f32) {
        let xm =
            if fret == 0 { -10.0 } else { (fret_mm(board.scale_mm, fret - 1) + fret_mm(board.scale_mm, fret)) / 2.0 };
        let (n, b) = board.strings[s];
        let row = n + (b - n) * xm / board.scale_mm;
        (board.nut.0 + xm * board.k, board.nut.1 + row * board.k)
    }

    #[test]
    fn a_press_plays_the_fret_under_it_on_each_model_and_tuning() {
        // model, tuning, the open keys low first, the top fret (the plugin's, in standard, drop D and one step down)
        let cases: [(&str, &str, &[u8], u8); 9] = [
            ("precision", "standard", &[28, 33, 38, 43], 20),
            ("precision", "drop_d", &[26, 33, 38, 43], 20),
            ("precision", "one_step_down", &[26, 31, 36, 41], 20),
            ("jazz_v", "standard", &[23, 28, 33, 38, 43], 20),
            ("jazz_v", "drop_d", &[23, 26, 33, 38, 43], 20),
            ("jazz_v", "one_step_down", &[21, 26, 31, 36, 41], 20),
            ("sr506", "standard", &[23, 28, 33, 38, 43, 48], 24),
            ("sr506", "drop_d", &[23, 26, 33, 38, 43, 48], 24),
            ("sr506", "one_step_down", &[21, 26, 31, 36, 41, 46], 24),
        ];
        for (model, tuning, open, top) in cases {
            let board = (drawing_of(model).board)();
            let layout = layout_of(model, tuning);
            assert_eq!(layout.frets, top, "{model}: the frets");
            let got: Vec<u8> = (0..open.len()).map(|s| layout.open[s] as u8).collect();
            assert_eq!(got, open, "{model}/{tuning}: the open strings");
            for (s, &o) in open.iter().enumerate() {
                for fret in [0, 1, 12, top] {
                    let (x, y) = point_on(&board, s, fret);
                    assert_eq!(
                        key_at(&board, &layout, x, y),
                        Some(o + fret),
                        "{model}/{tuning}: string {s}, fret {fret}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_press_off_the_neck_plays_nothing() {
        let board = (drawing_of("precision").board)();
        let layout = layout_of("precision", "standard");
        let (x, y) = point_on(&board, 1, 5);
        assert!(key_at(&board, &layout, x, y).is_some());
        // beyond the last fret, behind the headstock, and far from every string
        let past = board.nut.0 + (fret_mm(board.scale_mm, 20) + 40.0) * board.k;
        assert_eq!(key_at(&board, &layout, past, y), None, "past the last fret");
        assert_eq!(key_at(&board, &layout, board.nut.0 - 60.0 * board.k, y), None, "behind the headstock");
        assert_eq!(key_at(&board, &layout, x, y + 60.0 * board.k), None, "off the strings");
    }

    #[test]
    fn a_saved_unavailable_model_shows_and_binds_the_model_that_sounds() {
        // a state that asks for a model with no drawing: the Precision sounds, so its knobs are the ones shown
        let asked = |k: &str| if k == "model" { Value::text("upright") } else { Value::default() };
        assert_eq!(active_model(&asked), "precision");
        let shown_knobs: Vec<&str> = PANEL
            .controls
            .iter()
            .filter(|c| {
                c.only.is_some_and(|(_, m)| m == "precision") && c.only_by.is_some_and(|f| f(&asked) == "precision")
            })
            .filter_map(|c| match &c.kind {
                Kind::Surface(s) if s.handles.is_some() && !s.primary.is_empty() => Some(s.primary),
                _ => None,
            })
            .collect();
        // the marker (the pluck_at hot spot, drawn first) and the Precision's knobs
        let mut want = vec!["pluck_at"];
        want.extend(knobs_of("precision").iter().copied());
        assert_eq!(shown_knobs, want);
        // and a model with a drawing is its own
        let jazz = |k: &str| if k == "model" { Value::text("jazz_v") } else { Value::default() };
        assert_eq!(active_model(&jazz), "jazz_v");
    }

    #[test]
    fn each_drawing_has_as_many_strings_as_the_plugin() {
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            assert_eq!(board.strings.len(), layout_of(model, "standard").count, "{model}");
        }
    }

    #[test]
    fn the_switch_rings_are_on_the_switches_of_each_model() {
        // a switch's two hot spots are centred on its two halves, the points the drawing gives
        for model in AVAILABLE_MODELS {
            let board = (drawing_of(model).board)();
            for sw in &board.switches {
                for (key, at) in [(sw.low_key, sw.low), (sw.high_key, sw.high)] {
                    let c = PANEL
                        .controls
                        .iter()
                        .find(|c| c.id == lm_port::intern(&format!("baixo-lm-{model}-{}-{key}", sw.field)))
                        .expect("the switch's hot spot");
                    let (w, h) = c.size();
                    assert!(
                        (c.x + w / 2.0 - at.0).abs() < 0.01 && (c.y + h / 2.0 - panel_y(at.1)).abs() < 0.01,
                        "{model}/{key}"
                    );
                }
            }
        }
    }
}
