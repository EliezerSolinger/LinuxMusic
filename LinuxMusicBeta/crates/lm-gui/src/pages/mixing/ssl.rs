//! The analog desk's channel module, a 4000 G: from the top, the meter bridge, input, dynamics, filters, EQ, sends,
//! the small fader, pan with CUT and SOLO, the big fader (decisoes-autonomas.md, "Mesa 4000 G (07/12): tela").
//!
//! Every size is in design units times `self.u`, the page's scale: the whole channel is `DESIGN_H` tall at 1.0, the
//! height a 1080p window gives the page, and the desk shrinks with the window rather than scrolling vertically.
//! The keys are the ones of I-23 (docs/interfaces.md).

use gpui::{
    AnyElement, Context, Div, MouseButton, MouseDownEvent, ScrollEvent, SharedString, Stateful, div, prelude::*, px,
};
use lm_port::{EditOp, NodeId, Value};

use super::{IMAGE_PAN, IMAGE_WIDTH, Knob, MixingPage, PAN, Scale, Target, knob, meter_mode, meter_sides};
use crate::model::{self, ChannelKind, ChannelView};
use crate::pages::desk::{self, rgb};
use crate::pages::ssl::{self, Cap, needle_step, pal};
use crate::screens::piano_roll::kit::tip;
use crate::ui::tr;
use crate::view;

/// The channel's height in design units: what the page has in a 1920x1080 window. The window's own title bar takes
/// about 28 px (a native one) and the page's top padding 8, the transport bar, the tabs and the menu bar `chrome_h` (106): 954 px
/// on macOS, about 920 on a Linux desktop with its top panel; 940 is the design height, and the big fader takes
/// the rest (`FIXED_H` is what the other sections take)
pub const DESIGN_H: f32 = 940.0;
/// A strip's width in design units, and the width inside its borders: two columns of knobs, as the module
pub const STRIP_W: f32 = 70.0;
pub const INNER_W: f32 = 66.0;
/// The knob's cap diameter, and the small ones (the sends)
pub(super) const D: f32 = 18.0;
const D_SMALL: f32 = 13.0;
/// A knob's box, and the x of the two columns of knobs
const BOX: f32 = D + 9.0;
const COL: [f32; 2] = [1.0, INNER_W - BOX - 1.0];
// the sections' heights, in design units
const BRIDGE_H: f32 = 10.0 + VU_H + 8.0;
const VU_H: f32 = 34.0;
const INPUT_H: f32 = 31.0;
const TITLE_H: f32 = 9.0;
const DYN_H: f32 = 200.0;
const FILTERS_H: f32 = 90.0;
const EQ_H: f32 = 213.0;
const SEND_PITCH: f32 = 17.5;
const SENDS_H: f32 = 3.0 * SEND_PITCH + D_SMALL + 9.0;
const SMALL_H: f32 = 40.0;
const SOLO_H: f32 = 17.0;
/// The row of the strip's switches under SOLO and CUT: STEREO, TOL and LINK
const SWITCH_H: f32 = 11.0;
const VCA_H: f32 = 13.0 + 2.0;
const NAME_H: f32 = 14.0;
/// The transformer's coil on the strip, in design units (its box)
const COIL_W: f32 = 9.0;
const COIL_H: f32 = 14.0;
/// The coil's cell in the input section: the room between the gain knob's box and the phase switch, with its caption
const COIL_X: f32 = BOX + 1.5;
const COIL_Y: f32 = 3.5;
/// What the sections of a channel take, in design units: the big fader gets the rest of `DESIGN_H` (eleven sections
/// with a gap of 2 between them, 3 of padding at each end)
pub const FIXED_H: f32 = 6.0
    + 10.0 * 2.0
    + SWITCH_H
    + BRIDGE_H
    + INPUT_H
    + (TITLE_H + DYN_H)
    + (TITLE_H + FILTERS_H)
    + (TITLE_H + EQ_H)
    + (TITLE_H + SENDS_H)
    + SMALL_H
    + SOLO_H
    + VCA_H
    + NAME_H;
/// The fixed section on the right: the bus compressor, the VCA masters, the master fader, the monitoring
pub const MASTER_W: f32 = 374.0;
/// The smallest and the largest scale: below, the text is unreadable; above, the desk has no more use for the room
pub const MIN_U: f32 = 0.55;
pub const MAX_U: f32 = 1.5;

// --- the 4000 G's controls (I-23) ----------------------------------------------------------------------------

pub const TUBE_DRIVE: Knob = super::GAIN;
pub const HPF_K: Knob = knob("filters", "highPass", "HPF", "High-pass", 0, Scale::Log(16.0, 350.0), 16.0, "Hz");
pub const LPF_K: Knob = knob("filters", "lowPass", "LPF", "Low-pass", 0, Scale::Log(3000.0, 22000.0), 22000.0, "Hz");
pub const MONO_BASS: Knob = knob("filters", "monoBass", "MONO BASS", "Mono bass", 0, Scale::Lin(0.0, 100.0), 0.0, "%");
pub const MONO_FREQ: Knob =
    knob("filters", "monoBassFrequency", "FREQ", "Mono bass frequency", 0, Scale::Log(20.0, 500.0), 120.0, "Hz");
pub const HPF_IN: &[&str] = &["rack", "filters", "highPassIn"];
pub const LPF_IN: &[&str] = &["rack", "filters", "lowPassIn"];
pub const SPLIT: &[&str] = &["rack", "filters", "split"];
pub const PRE_EQ: &[&str] = &["rack", "dynamics", "preEq"];
pub const EQ_IN: &[&str] = &["rack", "eq", "on"];
pub const DYN_IN: &[&str] = &["rack", "dynamics", "on"];

pub const C_THRESH: Knob =
    knob("dynamics", "compAmount", "THRESHOLD", "Compressor threshold", 0, Scale::Lin(0.0, 1.0), 0.0, "");
pub const C_RATIO: Knob = knob("dynamics", "compRatio", "RATIO", "Compressor ratio", 0, Scale::Lin(0.0, 1.0), 0.0, "");
pub const C_REL: Knob =
    knob("dynamics", "compRelease", "RELEASE", "Compressor release", 0, Scale::Lin(0.0, 1.0), 0.5, "");
pub const C_FAST: &[&str] = &["rack", "dynamics", "compFast"];
pub const G_RANGE: Knob = knob("dynamics", "gateRange", "RANGE", "Gate range", 0, Scale::Lin(0.0, 40.0), 0.0, "dB");
pub const G_THRESH: Knob =
    knob("dynamics", "gateThreshold", "THRESHOLD", "Gate threshold", 0, Scale::Lin(-30.0, 10.0), -10.0, "dB");
pub const G_REL: Knob = knob("dynamics", "gateRelease", "RELEASE", "Gate release", 0, Scale::Log(0.1, 4.0), 0.3, "s");
pub const G_FAST: &[&str] = &["rack", "dynamics", "gateFast"];
pub const G_EXP: &[&str] = &["rack", "dynamics", "gateExpander"];

/// An EQ knob: `key` of `rack.eq`, with the range of the series (G: ±18 dB, E: ±15 dB)
fn eq_gain(key: &'static str, label: &'static str, name: &'static str, black: bool) -> Knob {
    let r = if black { 15.0 } else { 18.0 };
    knob("eq", key, label, name, 0, Scale::Lin(-r, r), 0.0, "dB")
}
const HF_F: Knob = knob("eq", "hfFreq", "FREQ", "EQ high frequency", 0, Scale::Log(1500.0, 16000.0), 8000.0, "Hz");
const HMF_F: Knob = knob("eq", "hmfFreq", "FREQ", "EQ high mid frequency", 0, Scale::Log(600.0, 7000.0), 3000.0, "Hz");
const HMF_Q: Knob = knob("eq", "hmfQ", "Q", "EQ high mid Q", 0, Scale::Lin(0.5, 2.5), 1.0, "");
const LMF_F: Knob = knob("eq", "lmfFreq", "FREQ", "EQ low mid frequency", 0, Scale::Log(200.0, 2500.0), 1000.0, "Hz");
const LMF_Q: Knob = knob("eq", "lmfQ", "Q", "EQ low mid Q", 0, Scale::Lin(0.5, 2.5), 1.0, "");
const LF_F: Knob = knob("eq", "lfFreq", "FREQ", "EQ low frequency", 0, Scale::Log(30.0, 450.0), 100.0, "Hz");
const HF_BELL: &[&str] = &["rack", "eq", "hfBell"];
const HMF_X3: &[&str] = &["rack", "eq", "hmfX3"];
const LMF_D3: &[&str] = &["rack", "eq", "lmfDiv3"];
const LF_BELL: &[&str] = &["rack", "eq", "lfBell"];

/// The small fader (the input's monitoring level) and the VCA group of a channel; the FX sends and their PRE
pub const SMALL_FADER: &str = "monitor";
pub const VCA_KEY: &str = "vca";
pub const FX_SEND: [&str; 4] = ["fx1", "fx2", "fx3", "fx4"];
pub const FX_PRE: [&[&str]; 4] = [&["fxPre1"], &["fxPre2"], &["fxPre3"], &["fxPre4"]];
pub const VCA_MASTERS: [&str; 8] = ["vca1", "vca2", "vca3", "vca4", "vca5", "vca6", "vca7", "vca8"];
pub const VCA_MUTES: [&[&str]; 8] = [
    &["vcaMute1"],
    &["vcaMute2"],
    &["vcaMute3"],
    &["vcaMute4"],
    &["vcaMute5"],
    &["vcaMute6"],
    &["vcaMute7"],
    &["vcaMute8"],
];

/// The knob colors of the module, by function, as on a G series module: the compressor and the filters grey, the
/// expander/gate green, the line trim blue, the EQ pink, green, blue and black from the top (black with a colored
/// band on the E series)
pub(super) mod caps {
    use super::pal;
    pub const INPUT: u32 = pal::BLUE;
    pub const DYN: u32 = pal::WHITE;
    pub const GATE: u32 = pal::GREEN;
    pub const FILTER: u32 = pal::WHITE;
    pub const SEND: u32 = pal::WHITE;
    pub const PAN: u32 = pal::BLACK;
    pub const HF: u32 = pal::PINK;
    pub const HMF: u32 = pal::GREEN;
    pub const LMF: u32 = pal::BLUE;
    pub const LF: u32 = pal::BLACK;
}

/// A section's sheet: its controls and legends at their own places, in design units, as printed on the panel
struct Sheet {
    u: f32,
    kids: Vec<AnyElement>,
}

impl Sheet {
    fn new(u: f32) -> Self {
        Sheet { u, kids: Vec::new() }
    }

    fn put(&mut self, x: f32, y: f32, el: impl IntoElement) {
        self.kids.push(div().absolute().left(px(x * self.u)).top(px(y * self.u)).child(el).into_any_element());
    }

    /// A legend centered in `w` at (x, y); `bold` for the names of a section's parts
    fn legend(&mut self, x: f32, y: f32, w: f32, text: impl Into<SharedString>, bold: bool) {
        let text: SharedString = text.into();
        let size = if text.chars().count() > 7 { 4.9 } else { 5.6 };
        let l = ssl::legend(text, size, self.u).w(px(w * self.u));
        let l = if bold { l.font_weight(gpui::FontWeight::BOLD) } else { l.font_weight(gpui::FontWeight::MEDIUM) };
        self.put(x, y, l);
    }

    /// The numbers printed at the ends of the scale of the knob whose box is at (x, y): `low` at the left end,
    /// `high` at the right one
    fn ends(&mut self, x: f32, y: f32, low: &'static str, high: &'static str) {
        for (text, dx) in [(low, -1.5), (high, BOX - 10.5)] {
            if text.is_empty() {
                continue;
            }
            let l = div()
                .w(px(12.0 * self.u))
                .h(px(6.0 * self.u))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(4.6 * self.u))
                .line_height(px(6.0 * self.u))
                .text_color(rgb(pal::LEGEND))
                .child(text);
            self.put(x + dx, y + BOX - 5.5, l);
        }
    }

    /// A printed line through the points, in design units
    fn path(&mut self, points: Vec<(f32, f32)>) {
        let u = self.u;
        let line = gpui::canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let mut pb = gpui::PathBuilder::stroke(px(0.9));
                for (i, (x, y)) in points.iter().enumerate() {
                    let p = gpui::point(b.origin.x + px(x * u), b.origin.y + px(y * u));
                    if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
                }
                if let Ok(p) = pb.build() {
                    window.paint_path(p, rgb(pal::LINE));
                }
            },
        )
        .size(px(1.0));
        self.put(0.0, 0.0, line);
    }

    fn build(self, h: f32) -> Div {
        div().relative().flex_none().w(px(INNER_W * self.u)).h(px(h * self.u)).children(self.kids)
    }
}

fn flag_at(ch: &ChannelView, path: &[&str]) -> Option<bool> {
    model::at(&ch.rack, &path[1..]).and_then(Value::as_bool)
}

impl MixingPage {
    /// The scale of this frame's desk: the design height against the height the page has
    pub(super) fn ssl_scale(page_h: f32) -> f32 {
        (page_h / DESIGN_H).clamp(MIN_U, MAX_U)
    }

    /// The analog desk's scale now
    pub fn scale(&self) -> f32 {
        self.u
    }

    /// A strip's width on screen
    pub(super) fn strip_w(&self) -> f32 {
        STRIP_W * self.u
    }

    /// An interactive knob of the module: drag (Shift fine), wheel, double click or middle button for the default,
    /// right button for the menu
    #[allow(clippy::too_many_arguments)]
    pub(super) fn s_knob(
        &self,
        ch: &ChannelView,
        k: Knob,
        cap: Cap,
        label: &'static str,
        d: f32,
        bipolar: bool,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let t = Target::Knob(ch.id, k);
        let travel = self.travel_of(&t, cx);
        let face = ssl::knob_cell(cap, tr(label), travel, d, self.u, enabled, bipolar);
        self.bind_knob(face, ch.id, t, k, travel, cx)
    }

    /// The gestures of a knob on any face
    pub(super) fn bind_knob(
        &self,
        face: impl IntoElement,
        id: NodeId,
        t: Target,
        k: Knob,
        travel: f64,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let sel = format!("rk-{}-{}-{}", id.number, if k.sec.is_empty() { "ch" } else { k.sec }, k.key);
        let s2 = sel.clone();
        let (t1, t2, t3, t4) = (t.clone(), t.clone(), t.clone(), t);
        div()
            .id(SharedString::from(sel))
            .debug_selector(move || s2.clone())
            .role(gpui::Role::Slider)
            .aria_label(SharedString::from(tr(k.name)))
            .aria_numeric_value(travel)
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(1.0)
            .child(face)
            .cursor_ns_resize()
            .on_scroll(cx.listener(move |p, ev: &ScrollEvent, _, cx| p.wheel_knob(t4.clone(), ev, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, ev, w, cx| p.press(t1.clone(), 160.0 * p.u, id, ev, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |p, ev, w, cx| p.press(t2.clone(), 160.0 * p.u, id, ev, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |p, ev, w, cx| p.press(t3.clone(), 160.0 * p.u, id, ev, w, cx)),
            )
    }

    /// A small button with its LED, on a boolean of the rack (path starting with `rack`) or of the channel
    #[allow(clippy::too_many_arguments)]
    pub(super) fn s_switch(
        &self,
        ch: &ChannelView,
        tag: &'static str,
        label: &'static str,
        path: &'static [&'static str],
        led: u32,
        w: f32,
        h: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = ch.id;
        let on = if path[0] == "rack" {
            flag_at(ch, path).unwrap_or(false)
        } else {
            match path[0] {
                "mono" => ch.mono,
                "phaseInvert" => ch.phase_invert,
                "swap" => ch.swap,
                "mute" => ch.mute,
                "solo" => ch.solo,
                other => self
                    .core
                    .read(cx)
                    .port()
                    .find(id)
                    .and_then(|n| n.get(other).and_then(Value::as_bool))
                    .unwrap_or(false),
            }
        };
        ssl::sbutton(SharedString::from(format!("{tag}-{}", id.number)), tr(label), on, led, w, h, self.u)
            .debug_selector(move || format!("{tag}-{}", id.number))
            .on_mouse_down(MouseButton::Right, self.switch_menu(id, path, cx))
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, path, on, cx)))
    }

    fn s_row(&self) -> Div {
        div().w(px(INNER_W * self.u)).flex().justify_center()
    }

    /// The VU of a channel: the needle with its ballistics
    pub(super) fn s_vu(&self, ch: &ChannelView, w: f32, h: f32) -> Div {
        let u = self.u;
        let pos = self.needles.get(&ch.id).map_or(0.0, |n| n.0.max(n.1));
        div()
            .relative()
            .w(px(w * u))
            .h(px(h * u))
            .child(ssl::vu_face(pos, ssl::vu_position(0.0), ssl::vu_ticks(), w * u, h * u, u, false))
            .children(ssl::vu_numbers(
                &[
                    (ssl::vu_position(-20.0), "20", false),
                    (ssl::vu_position(-7.0), "7", false),
                    (ssl::vu_position(-3.0), "3", false),
                    (ssl::vu_position(0.0), "0", false),
                    (ssl::vu_position(3.0), "3", true),
                ],
                w * u,
                h * u,
                u,
                4.2,
                false,
            ))
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(h * u * 0.50))
                    .w(px(w * u))
                    .flex()
                    .justify_center()
                    .text_size(px(5.5 * u))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(0x1c1408))
                    .child("VU"),
            )
    }

    /// A knob of the module without its legend (the sheet prints it)
    fn s_bare(&self, ch: &ChannelView, k: Knob, cap: Cap, bipolar: bool, cx: &Context<Self>) -> Stateful<Div> {
        let t = Target::Knob(ch.id, k);
        let travel = self.travel_of(&t, cx);
        self.bind_knob(ssl::knob_face(cap, travel, D, self.u, true, bipolar, 11), ch.id, t, k, travel, cx)
    }

    /// A knob in a column of the sheet (0 the left one, 1 the right one) at `y`, its legend printed under it
    #[allow(clippy::too_many_arguments)]
    fn s_put(
        &self,
        sheet: &mut Sheet,
        ch: &ChannelView,
        k: Knob,
        cap: Cap,
        label: &'static str,
        col: usize,
        y: f32,
        bipolar: bool,
        cx: &Context<Self>,
    ) {
        self.s_put_legend(sheet, ch, k, cap, label, col, y, bipolar, None, cx);
    }

    /// As `s_put`, with the legend at `legend_dy` below the knob's top (None: the default place)
    #[allow(clippy::too_many_arguments)]
    fn s_put_legend(
        &self,
        sheet: &mut Sheet,
        ch: &ChannelView,
        k: Knob,
        cap: Cap,
        label: &'static str,
        col: usize,
        y: f32,
        bipolar: bool,
        legend_dy: Option<f32>,
        cx: &Context<Self>,
    ) {
        let x = COL[col];
        sheet.put(x, y, self.s_bare(ch, k, cap, bipolar, cx));
        if !label.is_empty() {
            // the legend goes under the numbers of the scale's ends; a single letter (Q) sits between them
            let dy = legend_dy.unwrap_or(if label.chars().count() > 1 { BOX - 0.5 } else { BOX - 4.5 });
            sheet.legend(x - 4.0, y + dy, BOX + 8.0, label, false);
        }
    }

    // --- sections --------------------------------------------------------------------------------------------

    /// The input: the gain (the line trim's blue cap), the phase button and the stage's model with its lamp
    fn s_input(&self, ch: &ChannelView, sat: f32, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let gain_model = model::at(&ch.rack, &["tube", "model"]).and_then(Value::as_text).unwrap_or("4558").to_string();
        let tube = gain_model.starts_with("12a");
        let realistic = model::at(&ch.rack, &["tube", "realistic"]).and_then(Value::as_bool).unwrap_or(false);
        let heat = if realistic { pal::LED_RED } else { pal::LED_AMBER };
        // the stage's small label; a lamp only when the stage is a tube (a click on it swaps the light and the real tube)
        let stage = div()
            .id(SharedString::from(format!("sat-{}", id.number)))
            .debug_selector(move || format!("sat-{}", id.number))
            .w(px(30.0 * u))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(1.5 * u))
            .when(tube, |d| d.child(ssl::lamp(0.25 + 0.75 * sat, heat, 6.0, u)))
            .child(ssl::legend(super::choice_name("model", &gain_model), 5.2, u))
            .when(tube, |d| {
                d.cursor_pointer().on_click(
                    cx.listener(move |p, _, _, cx| p.toggle(id, &["rack", "tube", "realistic"], realistic, cx)),
                )
            });
        let mut s = Sheet::new(u);
        s.legend(-2.0, -2.0, 16.0, "GAIN", true);
        self.s_put(&mut s, ch, TUBE_DRIVE, Cap::Solid(caps::INPUT), "", 0, 4.0, false, cx);
        s.ends(COL[0], 4.0, "-", "+");
        // the transformer's coil, in its own cell between the gain and the input's switches (both kinds of channel),
        // captioned under it
        s.put(COIL_X, COIL_Y, self.s_coil(ch, cx));
        s.legend(COIL_X, COIL_Y + COIL_H + 1.5, COIL_W, "TRAFO", false);
        if ch.stereo {
            // The stereo module's input section (SL 611S): the phase of each input, MONO L and MONO R, M/S; the
            // stage's label goes up to the title's line
            s.put(COL[1] - 2.5, -3.5, stage);
            let x = [COL[1] - 3.0, COL[1] + 12.5];
            let sw = |tag, label, path, led| self.s_switch(ch, tag, label, path, led, 14.5, 7.0, cx);
            s.put(x[0], 3.5, sw("phasel", "\u{d8}L", &["phaseLeft"], pal::LED_AMBER));
            s.put(x[1], 3.5, sw("phaser", "\u{d8}R", &["phaseRight"], pal::LED_AMBER));
            s.legend(x[0], 11.0, 30.0, "MONO", false);
            s.put(x[0], 15.5, sw("monol", "L", &["monoLeft"], pal::LED_AMBER));
            s.put(x[1], 15.5, sw("monor", "R", &["monoRight"], pal::LED_AMBER));
            s.put(x[0], 23.5, sw("ms", "M/S", &["ms"], pal::LED_GREEN));
            return s.build(INPUT_H);
        }
        s.put(
            COL[1] + 1.5,
            1.5,
            self.s_switch(ch, "phase", "\u{d8}", &["phaseInvert"], pal::LED_AMBER, 24.0, 10.0, cx),
        );
        // a lit lamp beside the phase button while the phase is inverted (the button alone is too like PAD)
        s.put(COL[1] + 27.0, 4.0, ssl::lamp(if ch.phase_invert { 1.0 } else { 0.0 }, pal::LED_AMBER, 4.0, u));
        // the input's PAD (-20 dB before the stage) and its +48 V (the lamp of the phantom power), under the phase button
        s.put(
            COL[1] - 0.5,
            13.5,
            self.s_switch(ch, "pad", "PAD", &["rack", "tube", "pad"], pal::LED_AMBER, 12.5, 8.5, cx),
        );
        s.put(
            COL[1] + 13.5,
            13.5,
            self.s_switch(ch, "phantom", "+48V", &["rack", "tube", "phantom"], pal::LED_RED, 14.0, 8.5, cx),
        );
        s.put(COL[1] - 1.5, 23.5, stage);
        s.build(INPUT_H)
    }

    /// The dynamics as on the module: RATIO, THRESHOLD and RELEASE of the compressor staggered in two columns, then
    /// THRESHOLD, RANGE and RELEASE of the expander/gate, the two LED columns, and "DYNAMICS to" CH IN (before the
    /// EQ) or CH OUT (after it)
    fn s_dynamics(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let model_key = model::at(&ch.rack, &["dynamics", "compModel"]).and_then(Value::as_text).unwrap_or("ssl");
        let ssl_model = model_key == "ssl";
        let r = self.readings.get(&id).cloned().unwrap_or_default();
        let mut s = Sheet::new(u);
        let white = Cap::Solid(caps::DYN);
        let green = Cap::Solid(caps::GATE);
        if ssl_model {
            // the legends sit under the scale's ends (BOX + 1), so no two prints share a line
            self.s_put_legend(&mut s, ch, C_RATIO, white, "RATIO", 0, 0.0, false, Some(BOX + 1.0), cx);
            s.ends(COL[0], 0.0, "1", "\u{221e}");
            self.s_put_legend(&mut s, ch, C_THRESH, white, "THRESHOLD", 1, 17.0, false, Some(BOX + 1.0), cx);
            s.ends(COL[1], 17.0, "+10", "-20");
            self.s_put_legend(&mut s, ch, C_REL, white, "RELEASE", 0, 46.0, false, Some(BOX + 1.0), cx);
            s.ends(COL[0], 46.0, ".1", "4");
            s.put(COL[1] + 1.5, 3.0, self.s_switch(ch, "cfast", "F ATT", C_FAST, pal::LED_AMBER, 24.0, 10.0, cx));
        } else {
            // another model's own controls, in the same three places
            for ((k, label), (col, y)) in
                super::ssl_models::knobs(model_key).into_iter().zip([(0, 0.0), (1, 17.0), (0, 46.0)])
            {
                self.s_put(&mut s, ch, k, white, label, col, y, false, cx);
            }
            s.put(COL[1] - 1.0, 3.0, super::ssl_models::speed_button(self, ch, model_key, cx));
        }
        s.legend(0.0, 36.5, 36.0, "COMPRESS", true);
        // the line the panel draws between the compressor and the expander, past the legends of the left column
        s.path(vec![(33.0, 74.0), (37.0, 54.5), (INNER_W, 54.5)]);
        self.s_put_legend(&mut s, ch, G_THRESH, green, "THRESHOLD", 1, 62.0, false, Some(BOX + 1.0), cx);
        s.ends(COL[1], 62.0, "-30", "+10");
        self.s_put_legend(&mut s, ch, G_RANGE, green, "RANGE", 0, 86.0, false, Some(BOX + 1.0), cx);
        s.ends(COL[0], 86.0, "0", "40");
        self.s_put_legend(&mut s, ch, G_REL, green, "RELEASE", 0, 130.0, false, Some(BOX + 1.0), cx);
        s.ends(COL[0], 130.0, ".1", "4");
        s.legend(0.0, 122.0, 30.0, "EXPAND", true);
        // GATE: the gate when lit, the 2:1 expander when not
        let exp = flag_at(ch, G_EXP).unwrap_or(false);
        s.put(
            COL[1] + 1.5,
            99.0,
            ssl::sbutton(
                SharedString::from(format!("gexp-{}", id.number)),
                "GATE",
                !exp,
                pal::LED_AMBER,
                24.0,
                10.0,
                u,
            )
            .debug_selector(move || format!("gexp-{}", id.number))
            .on_mouse_down(MouseButton::Right, self.switch_menu(id, G_EXP, cx))
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, G_EXP, exp, cx))),
        );
        // the two LED columns: the compressor's (yellow, red at the top) and the gate's (green), 20 14 10 6 3 dB
        let steps = [20.0f32, 14.0, 10.0, 6.0, 3.0];
        // the scale's numbers at the legibility size of the panel's other printed numbers, a row each
        for (i, db) in steps.iter().enumerate() {
            let y = 112.0 + 6.2 * i as f32;
            let comp_on = r.comp_gr >= *db - 1.5;
            let gate_on = r.gate_gr >= *db - 1.5;
            let comp_color = if i < 2 { pal::LED_RED } else { pal::LED_AMBER };
            s.put(COL[1] + 3.0, y, ssl::lamp(if comp_on { 1.0 } else { 0.0 }, comp_color, 4.0, u));
            s.put(
                COL[1] + 8.0,
                y - 2.0,
                ssl::legend(format!("{db:.0}"), 6.6, u).w(px(11.0 * u)).font_weight(gpui::FontWeight::BOLD),
            );
            s.put(COL[1] + 20.0, y, ssl::lamp(if gate_on { 1.0 } else { 0.0 }, pal::LED_GREEN, 4.0, u));
        }
        // the bracket that ties the gate's LEDs to its column
        s.path(vec![(COL[1] + 24.5, 114.0), (COL[1] + 27.0, 114.0), (COL[1] + 27.0, 137.0), (COL[1] + 24.5, 137.0)]);
        s.put(COL[1] + 1.5, 146.0, self.s_switch(ch, "gfast", "F ATT", G_FAST, pal::LED_AMBER, 24.0, 10.0, cx));
        // DYNAMICS to: CH IN puts the section before the EQ, CH OUT after it; neither lit, it is out
        let on = flag_at(ch, DYN_IN).unwrap_or(false);
        let pre = flag_at(ch, PRE_EQ).unwrap_or(false);
        s.legend(0.0, 167.0, INNER_W, "DYNAMICS to", false);
        s.path(vec![(8.0, 176.0), (8.0, 170.5), (18.0, 170.5)]);
        s.path(vec![(INNER_W - 8.0, 176.0), (INNER_W - 8.0, 170.5), (INNER_W - 18.0, 170.5)]);
        let route = |tag: &'static str, lines: [&'static str; 2], lit: bool, to_pre: bool| {
            ssl::route_button(SharedString::from(format!("{tag}-{}", id.number)), lines, lit, pal::LED_GREEN, 20.0, u)
                .debug_selector(move || format!("{tag}-{}", id.number))
                .on_click(cx.listener(move |p, _, _, cx| {
                    let ops = if lit {
                        vec![EditOp::set(id, DYN_IN, Value::bool(false))]
                    } else {
                        vec![EditOp::set(id, DYN_IN, Value::bool(true)), EditOp::set(id, PRE_EQ, Value::bool(to_pre))]
                    };
                    p.apply("Dynamics routing", ops, cx);
                }))
        };
        s.put(
            10.0,
            175.0,
            route("preeq", ["CH", "IN"], on && pre, true)
                .on_mouse_down(MouseButton::Right, self.switch_menu(id, PRE_EQ, cx)),
        );
        s.put(
            36.0,
            175.0,
            route("dynin", ["CH", "OUT"], on && !pre, false)
                .on_mouse_down(MouseButton::Right, self.switch_menu(id, DYN_IN, cx)),
        );
        div().flex().flex_col().items_center().child(ssl::section("DYNAMICS", INNER_W, u)).child(s.build(DYN_H))
    }

    /// The filters: the low-pass at the top right, the high-pass under it at the left, SPLIT; each one's legend is
    /// its IN button. Under them, the mono bass and its frequency
    fn s_filters(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let cap = Cap::Solid(caps::FILTER);
        let mut s = Sheet::new(u);
        self.s_put(&mut s, ch, LPF_K, cap, "", 1, 0.0, false, cx);
        s.ends(COL[1], 0.0, "3", "22");
        s.put(COL[1] + 1.5, 28.5, self.s_switch(ch, "lpfin", "LPF", LPF_IN, pal::LED_AMBER, 24.0, 10.0, cx));
        self.s_put(&mut s, ch, HPF_K, cap, "", 0, 10.0, false, cx);
        s.ends(COL[0], 10.0, "16", "350");
        s.put(COL[0] + 1.5, 38.5, self.s_switch(ch, "hpfin", "HPF", HPF_IN, pal::LED_AMBER, 24.0, 10.0, cx));
        s.put(COL[1] + 1.5, 41.0, self.s_switch(ch, "split", "SPLIT", SPLIT, pal::LED_AMBER, 24.0, 10.0, cx));
        // (the mono bass sums the two sides under its frequency: only a stereo module has it; a mono channel has
        // one side, and a blank panel there)
        if ch.stereo {
            self.s_put(&mut s, ch, MONO_BASS, cap, "MONO BASS", 0, 51.0, false, cx);
            s.ends(COL[0], 51.0, "0", "100");
            self.s_put(&mut s, ch, MONO_FREQ, cap, "Hz", 1, 55.0, false, cx);
            s.ends(COL[1], 55.0, "20", "500");
        }
        div().flex().flex_col().items_center().child(ssl::section("FILTERS", INNER_W, u)).child(s.build(FILTERS_H))
    }

    /// The equaliser as on the module: the gains and the Qs down the left column, the frequencies down the right
    /// one, staggered; x3 at the top and ÷3 at the bottom (BELL in their places on the E series), IN in the middle
    fn s_eq(&self, ch: &ChannelView, clip: bool, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let black = model::at(&ch.rack, &["eq", "series"]).and_then(Value::as_text) == Some("e");
        let cap = |c: u32| Cap::eq(c, black);
        let mut s = Sheet::new(u);
        let top = 5.0;
        let band = |s: &mut Sheet, name: &'static str, y: f32| s.legend(0.0, top + y - 5.0, 14.0, name, true);
        let y = |n: f32| top + n;
        let gain = |s: &mut Sheet, yy: f32| s.ends(COL[0], yy, "-", "+");
        band(&mut s, "HF", 0.0);
        self.s_put(&mut s, ch, eq_gain("hfGain", "HF", "EQ high gain", black), cap(caps::HF), "", 0, y(0.0), true, cx);
        gain(&mut s, y(0.0));
        self.s_put(&mut s, ch, HF_F, cap(caps::HF), "kHz", 1, y(17.0), false, cx);
        s.ends(COL[1], y(17.0), "1.5", "16");
        band(&mut s, "HMF", 34.0);
        self.s_put(
            &mut s,
            ch,
            eq_gain("hmfGain", "HMF", "EQ high mid gain", black),
            cap(caps::HMF),
            "",
            0,
            y(34.0),
            true,
            cx,
        );
        gain(&mut s, y(34.0));
        self.s_put(&mut s, ch, HMF_F, cap(caps::HMF), "kHz", 1, y(51.0), false, cx);
        s.ends(COL[1], y(51.0), ".6", "7");
        self.s_put(&mut s, ch, HMF_Q, cap(caps::HMF), "Q", 0, y(68.0), false, cx);
        band(&mut s, "LMF", 102.0);
        self.s_put(
            &mut s,
            ch,
            eq_gain("lmfGain", "LMF", "EQ low mid gain", black),
            cap(caps::LMF),
            "",
            0,
            y(102.0),
            true,
            cx,
        );
        gain(&mut s, y(102.0));
        self.s_put(&mut s, ch, LMF_F, cap(caps::LMF), "kHz", 1, y(119.0), false, cx);
        s.ends(COL[1], y(119.0), ".2", "2.5");
        self.s_put(&mut s, ch, LMF_Q, cap(caps::LMF), "Q", 0, y(136.0), false, cx);
        self.s_put(&mut s, ch, LF_F, cap(caps::LF), "Hz", 1, y(153.0), false, cx);
        s.ends(COL[1], y(153.0), "30", "450");
        band(&mut s, "LF", 170.0);
        self.s_put(&mut s, ch, eq_gain("lfGain", "LF", "EQ low gain", black), cap(caps::LF), "", 0, y(170.0), true, cx);
        gain(&mut s, y(170.0));
        // the bell shapes printed at the two ends of each Q: broad at the left, narrow at the right
        for qy in [y(68.0), y(136.0)] {
            let by = qy + BOX + 1.5;
            s.path(vec![
                (COL[0] - 0.5, by + 3.0),
                (COL[0] + 1.5, by + 2.0),
                (COL[0] + 3.5, by),
                (COL[0] + 5.5, by + 2.0),
                (COL[0] + 7.5, by + 3.0),
            ]);
            let nx = COL[0] + BOX - 5.5;
            s.path(vec![
                (nx - 1.5, by + 3.0),
                (nx + 1.0, by + 2.6),
                (nx + 2.0, by),
                (nx + 3.0, by + 2.6),
                (nx + 5.5, by + 3.0),
            ]);
        }
        let bx = COL[1] + 1.5;
        let edge = INNER_W - 0.5;
        if black {
            s.put(bx, y(2.0), self.s_switch(ch, "hfbell", "BELL", HF_BELL, pal::LED_AMBER, 24.0, 10.0, cx));
            s.put(bx, y(186.0), self.s_switch(ch, "lfbell", "BELL", LF_BELL, pal::LED_AMBER, 24.0, 10.0, cx));
        } else {
            s.put(bx, y(2.0), self.s_switch(ch, "hmfx3", "x 3", HMF_X3, pal::LED_AMBER, 24.0, 10.0, cx));
            s.put(bx, y(186.0), self.s_switch(ch, "lmfd3", "\u{f7} 3", LMF_D3, pal::LED_AMBER, 24.0, 10.0, cx));
            // the lines that tie x3 to the HMF frequency and ÷3 to the LMF one, down the panel's right edge
            s.path(vec![(bx + 24.0, y(7.0)), (edge, y(7.0)), (edge, y(64.5)), (edge - 2.5, y(64.5))]);
            s.path(vec![(bx + 24.0, y(191.0)), (edge, y(191.0)), (edge, y(132.5)), (edge - 2.5, y(132.5))]);
        }
        // where the module has the insert's PRE and IN: the equaliser's IN, and the series (E lit: the black knobs)
        s.put(bx, y(86.5), self.s_switch(ch, "eqin", "IN", EQ_IN, pal::LED_RED, 24.0, 10.0, cx));
        s.put(
            bx,
            y(98.5),
            ssl::sbutton(SharedString::from(format!("eqser-{}", id.number)), "E", black, pal::LED_AMBER, 24.0, 10.0, u)
                .debug_selector(move || format!("eqser-{}", id.number))
                .on_click(
                    cx.listener(move |p, _, _, cx| p.set_choice(id, "eq", "series", if black { "g" } else { "e" }, cx)),
                ),
        );
        // OVERLOAD, at the foot of the section
        s.legend(COL[1] - 6.0, y(200.0), 28.0, "OVERLOAD", false);
        s.put(COL[1] + 22.5, y(201.5), ssl::lamp(if clip { 1.0 } else { 0.0 }, pal::LED_RED, 4.0, u));
        div().flex().flex_col().items_center().child(ssl::section("EQUALISER", INNER_W, u)).child(s.build(EQ_H))
    }

    /// FX 1 to 4 down one column, as the module's sends: a knob each (the channel's `fx1`..`fx4`, a gain on the
    /// fader's law), its number and its PRE beside it
    fn s_sends(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let is_return = ch.kind == ChannelKind::Return;
        if is_return {
            // a return has no sends of its own (they are the channels' sends that reach it): its own heading and
            // what it is, in place of the four send rows
            let mut s = Sheet::new(u);
            s.legend(0.0, 6.0, INNER_W, tr("Receives the sends"), false);
            s.legend(0.0, 14.0, INNER_W, tr("of the channels"), false);
            return div()
                .flex()
                .flex_col()
                .items_center()
                .child(ssl::section(tr("RETURN"), INNER_W, u))
                .child(s.build(SENDS_H));
        }
        let mut s = Sheet::new(u);
        for i in 0..4 {
            let y = SEND_PITCH * i as f32;
            let key = FX_SEND[i];
            let t = Target::Fader(id, key);
            let travel = self.travel_of(&t, cx);
            let sel = format!("fx-{}-{}", id.number, i + 1);
            let s2 = sel.clone();
            let mut knob = div().id(SharedString::from(sel)).debug_selector(move || s2.clone()).child(ssl::knob_face(
                Cap::Solid(caps::SEND),
                travel,
                D_SMALL,
                u,
                !is_return,
                false,
                7,
            ));
            if !is_return {
                let (t1, t2, t3, t4) = (t.clone(), t.clone(), t.clone(), t);
                knob = knob
                    .cursor_ns_resize()
                    .on_scroll(cx.listener(move |p, ev: &ScrollEvent, _, cx| p.wheel_knob(t4.clone(), ev, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, ev, w, cx| p.press(t1.clone(), 160.0 * p.u, id, ev, w, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |p, ev, w, cx| p.press(t2.clone(), 160.0 * p.u, id, ev, w, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |p, ev, w, cx| p.press(t3.clone(), 160.0 * p.u, id, ev, w, cx)),
                    );
            }
            let path = FX_PRE[i];
            let pre = self
                .core
                .read(cx)
                .port()
                .find(id)
                .and_then(|n| n.get(path[0]).and_then(Value::as_bool))
                .unwrap_or(false);
            let pre_btn = ssl::sbutton(
                SharedString::from(format!("sendpre-{}-{}", id.number, i + 1)),
                "PRE",
                pre,
                pal::LED_AMBER,
                24.0,
                10.0,
                u,
            )
            .debug_selector(move || format!("sendpre-{}-{}", id.number, i + 1));
            let pre_btn = if is_return {
                pre_btn.opacity(0.45)
            } else {
                pre_btn
                    .on_mouse_down(MouseButton::Right, self.switch_menu(id, path, cx))
                    .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, path, pre, cx)))
            };
            s.legend(0.0, y - 1.0, 8.0, format!("{}", i + 1), true);
            s.put(6.0, y, knob);
            // the line from the send to its PRE, as printed
            s.path(vec![(28.0, y + 11.0), (COL[1] + 1.5, y + 11.0)]);
            s.put(COL[1] + 1.5, y + 6.0, pre_btn);
        }
        div().flex().flex_col().items_center().child(ssl::section("FX SENDS", INNER_W, u)).child(s.build(SENDS_H))
    }

    /// The small fader (the monitoring of the input while recording) with its scale, and the pan at its right
    fn s_small_fader(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let t = Target::Fader(id, SMALL_FADER);
        let travel = self.travel_of(&t, cx);
        let hh = SMALL_H * u;
        let grab = hh - 22.0 * u;
        let (t1, t2, t3) = (t.clone(), t.clone(), t);
        let f = div()
            .id(SharedString::from(format!("small-{}", id.number)))
            .debug_selector(move || format!("small-{}", id.number))
            .h(px(hh))
            .w(px(20.0 * u))
            .cursor_ns_resize()
            .child(ssl::fader(travel, hh, 20.0 * u, u, false))
            .on_scroll(cx.listener(move |p, ev: &ScrollEvent, _, cx| p.wheel_small(id, ev, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev, w, cx| p.press(t1.clone(), grab, id, ev, w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |p, ev, w, cx| p.press(t2.clone(), grab, id, ev, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |p, ev, w, cx| p.press(t3.clone(), grab, id, ev, w, cx)),
            );
        let mut s = Sheet::new(u);
        s.put(0.0, 0.0, ssl::fader_scale(hh, u, false));
        s.put(16.0, 0.0, f);
        self.s_put(&mut s, ch, PAN, Cap::Solid(caps::PAN), "", 1, 5.0, true, cx);
        s.ends(COL[1], 5.0, "L", "R");
        s.legend(COL[1] + 7.5, 1.0, 12.0, "C", false);
        s.build(SMALL_H)
    }

    /// The stereo module's IMAGE section (SL 611S), where the mono module has its small fader: BAL (the balance of
    /// the two sides), IMAGE WIDTH (stereo, mono at the middle, reverse) and IMAGE PAN, over IN, EXTRA WIDE and
    /// FILTER
    fn s_image(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let mut s = Sheet::new(u);
        let knobs = [(PAN, "BAL", caps::PAN, 0.0), (IMAGE_WIDTH, "WIDTH", caps::FILTER, 22.5), (IMAGE_PAN, "PAN", caps::PAN, 45.0)];
        for (k, label, cap, x) in knobs {
            let t = Target::Knob(ch.id, k);
            let travel = self.travel_of(&t, cx);
            let face = ssl::knob_face(Cap::Solid(cap), travel, D_SMALL, u, true, true, 7);
            s.put(x + 1.0, 6.0, self.bind_knob(face, ch.id, t, k, travel, cx));
            s.legend(x - 1.0, 0.0, D_SMALL + 13.0, label, false);
        }
        s.legend(22.0, 26.0, 9.0, "ST", false);
        s.legend(38.0, 26.0, 10.0, "REV", false);
        let sw = |tag, label, path, led, w| self.s_switch(ch, tag, label, path, led, w, 8.5, cx);
        // (EXTRA WIDE and FILTER, shortened to fit their caps)
        s.put(0.0, 31.0, sw("imagein", "IN", &["imageIn"], pal::LED_GREEN, 13.0));
        s.put(14.5, 31.0, sw("imagewide", "X WIDE", &["imageWide"], pal::LED_AMBER, 28.0));
        s.put(44.0, 31.0, sw("imagefilter", "FILT", &["imageFilter"], pal::LED_AMBER, 20.0));
        s.build(SMALL_H)
    }

    /// The effects as LEDs (EffectLeds): the engine's silenced one is red, a bypassed one dark
    fn s_effect_leds(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let slots: Vec<desk::Slot> = {
            let meters = &self.core.read(cx).port().telemetry().meters;
            ch.inserts
                .iter()
                .map(|i| {
                    if meters.get(&i.id).is_some_and(|m| m.dead) {
                        desk::Slot::Corrupted
                    } else if i.bypass {
                        desk::Slot::Off
                    } else {
                        desk::Slot::On
                    }
                })
                .collect()
        };
        let inserts: Vec<NodeId> = ch.inserts.iter().map(|i| i.id).collect();
        self.effect_leds(ch, slots, inserts, cx)
    }

    /// The transformer as a small coil (the glyph of the transformer: two coils of humps with the core between them,
    /// the leads at the top and the foot), next to the gain: lit when the transformer is in, dim when it is out
    fn s_coil(&self, ch: &ChannelView, cx: &Context<Self>) -> Stateful<Div> {
        let u = self.u;
        let id = ch.id;
        let path: &'static [&'static str] = &["rack", "transformer", "on"];
        let on = flag_at(ch, path).unwrap_or(false);
        let color = if on { pal::LED_AMBER } else { pal::LEGEND_DIM };
        let bw = COIL_W / 3.0;
        let r = bw / 2.0;
        let mut lines: Vec<Vec<(f32, f32)>> = Vec::new();
        // the primary's humps go up from its line, the secondary's go down from its own
        for (base, dir) in [(5.0_f32, -1.0_f32), (9.0, 1.0)] {
            for k in 0..3 {
                let cx_k = bw * k as f32 + r;
                lines.push(
                    (0..=8)
                        .map(|i| {
                            let t = std::f32::consts::PI * i as f32 / 8.0;
                            (cx_k - r * t.cos(), base + dir * r * t.sin())
                        })
                        .collect(),
                );
            }
        }
        // the core, two lines across the coils, and the leads through the middle hump
        lines.push(vec![(0.0, 6.3), (COIL_W, 6.3)]);
        lines.push(vec![(0.0, 7.7), (COIL_W, 7.7)]);
        lines.push(vec![(COIL_W / 2.0, 0.5), (COIL_W / 2.0, 5.0 - r)]);
        lines.push(vec![(COIL_W / 2.0, 9.0 + r), (COIL_W / 2.0, COIL_H - 0.5)]);
        let glyph = gpui::canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                for line in &lines {
                    let mut pb = gpui::PathBuilder::stroke(px(1.1));
                    for (i, (x, y)) in line.iter().enumerate() {
                        let p = gpui::point(b.origin.x + px(x * u), b.origin.y + px(y * u));
                        if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
                    }
                    if let Ok(p) = pb.build() {
                        window.paint_path(p, rgb(color));
                    }
                }
            },
        )
        .size_full();
        div()
            .id(SharedString::from(format!("xfmr-{}", id.number)))
            .debug_selector(move || format!("xfmr-{}", id.number))
            .w(px(COIL_W * u))
            .h(px(COIL_H * u))
            .cursor_pointer()
            .child(glyph)
            .tooltip(tip("Transformer"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, self.switch_menu(id, path, cx))
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, path, on, cx)))
    }

    /// The strip's switches under SOLO and CUT: STEREO (the channel is a stereo one or a mono one), TOL (the
    /// tolerances of the strip) and LINK (its fader joins or leaves the VCA group of the selection)
    fn s_switch_row(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let stereo = ch.stereo;
        let tol_path: &'static [&'static str] = &["rack", "tolerance", "on"];
        let tol = flag_at(ch, tol_path).unwrap_or(true);
        let linked =
            self.core.read(cx).port().find(id).and_then(|n| n.get(VCA_KEY).and_then(Value::as_int)).unwrap_or(0) > 0;
        let stereo_btn = ssl::sbutton(
            SharedString::from(format!("stereo-{}", id.number)),
            tr("ST"),
            stereo,
            pal::LED_AMBER,
            20.0,
            SWITCH_H,
            u,
        )
        .debug_selector(move || format!("stereo-{}", id.number))
        .tooltip(tip("Stereo"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |p, _, _, cx| p.set_stereo(id, !stereo, cx)));
        let tol_btn = ssl::sbutton(
            SharedString::from(format!("tol-{}", id.number)),
            tr("TOL"),
            tol,
            pal::LED_AMBER,
            20.0,
            SWITCH_H,
            u,
        )
        .debug_selector(move || format!("tol-{}", id.number))
        .tooltip(tip("Tolerance"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, self.switch_menu(id, tol_path, cx))
        .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, tol_path, tol, cx)));
        // the link works on the selection: the strip's own mouse down must not select this one alone
        let link_btn = ssl::sbutton(
            SharedString::from(format!("link-{}", id.number)),
            tr("LINK"),
            linked,
            pal::LED_AMBER,
            22.0,
            SWITCH_H,
            u,
        )
        .debug_selector(move || format!("link-{}", id.number))
        .tooltip(tip("Link"))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|p, _, _, cx| p.link_selected(cx)));
        self.s_row().gap(px(2.0 * u)).child(stereo_btn).child(tol_btn).child(link_btn)
    }

    /// SOLO and CUT, big, side by side over the big fader as on the module
    fn s_solo_cut(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let (mute, solo) = (ch.mute, ch.solo);
        let big = |key: &'static str, text: &'static str, on: bool, lit: u32, field: &'static [&'static str]| {
            ssl::big_button(SharedString::from(format!("{key}-{}", id.number)), tr(text), on, lit, 31.0, SOLO_H, u)
                .debug_selector(move || format!("{key}-{}", id.number))
                .on_mouse_down(MouseButton::Right, self.switch_menu(id, field, cx))
                .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, field, on, cx)))
        };
        self.s_row().gap(px(2.0 * u)).child(big("solo", "SOLO", solo, 0xe8b820, &["solo"])).child(big(
            "mute",
            "CUT",
            mute,
            0xe0352c,
            &["mute"],
        ))
    }

    /// The big fader with the group selector (VCA 1 to 8) over it and the scale beside it; `h` is the fader's
    /// height in pixels
    pub(super) fn s_big_fader(&self, ch: &ChannelView, with_vca: bool, h: f32, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let travel = view::gain_to_travel(ch.volume);
        let grab = h - 30.0 * u;
        let group =
            self.core.read(cx).port().find(id).and_then(|n| n.get(VCA_KEY).and_then(Value::as_int)).unwrap_or(0);
        let vca_btn = ssl::sbutton(
            SharedString::from(format!("vca-{}", id.number)),
            if group == 0 { tr("VCA").to_string() } else { format!("VCA {group}") },
            group > 0,
            pal::LED_AMBER,
            36.0,
            13.0,
            u,
        )
        .debug_selector(move || format!("vca-{}", id.number))
        .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| {
            let back = crate::keymap::holds("Mixing", "mix.vca.previous", &ev.modifiers());
            let next = if back { (group + 8) % 9 } else { (group + 1) % 9 };
            p.apply("VCA group", vec![EditOp::set(id, &[VCA_KEY], Value::int(next))], cx);
        }))
        .on_mouse_down(MouseButton::Right, self.switch_menu(id, &["vca"], cx));
        let fader = div()
            .id(SharedString::from(format!("fader-{}", id.number)))
            .debug_selector(move || format!("fader-{}", id.number))
            .role(gpui::Role::Slider)
            .aria_label(SharedString::from(format!("{} {}", tr("Volume"), ch.name)))
            .aria_numeric_value(view::gain_to_db(ch.volume).max(-60.0))
            .h(px(h))
            .w(px(30.0 * u))
            .cursor_ns_resize()
            .child(ssl::fader(travel, h, 30.0 * u, u, true))
            .on_scroll(cx.listener(move |p, ev: &ScrollEvent, _, cx| p.wheel_fader(id, ev, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, ev, w, cx| p.press(Target::Fader(id, "volume"), grab, id, ev, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |p, ev, w, cx| p.press(Target::Fader(id, "volume"), grab, id, ev, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |p, ev, w, cx| p.press(Target::Fader(id, "volume"), grab, id, ev, w, cx)),
            );
        // the level in dB, printed beside the VCA button (the master has none: its readout stands alone)
        let db = div()
            .id(SharedString::from(format!("fader-db-{}", id.number)))
            .debug_selector(move || format!("fader-db-{}", id.number))
            .h(px(8.0 * u))
            .text_size(px(6.0 * u))
            .line_height(px(8.0 * u))
            .text_color(rgb(pal::LEGEND))
            .child(view::format_db(view::gain_to_db(ch.volume)));
        let top = div().flex().items_center().gap(px(2.0 * u)).when(with_vca, |d| d.child(vca_btn)).child(db);
        div().flex().flex_col().items_center().child(top).child(
            div()
                .flex()
                .justify_center()
                .gap(px(2.0 * u))
                .mt(px(2.0 * u))
                .child(ssl::fader_scale(h, u, true))
                .child(fader),
        )
    }

    /// One channel of the analog desk
    pub(super) fn ssl_strip(
        &self,
        ch: &ChannelView,
        number: Option<usize>,
        chs: &[ChannelView],
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let u = self.u;
        let id = ch.id;
        let active = self.selected == Some(id) || self.multi.contains(&id);
        let group = ch.output.and_then(|o| chs.iter().find(|c| c.id == o && c.kind == ChannelKind::Group));
        let r = self.readings.get(&id).cloned().unwrap_or_default();
        let is_return = ch.kind == ChannelKind::Return;
        let renaming = self.renaming.as_ref().filter(|(rid, ..)| *rid == id).map(|(_, s, _)| s.clone());
        let mode = meter_mode(self.core.read(cx));
        let peak = self.peaks.get(&id).copied().unwrap_or(-100.0);
        // the selected channel's route to this one (MixerView::updateMixerChannel), small, over the meter
        let selected = self.selected.and_then(|s| chs.iter().find(|c| c.id == s)).filter(|s| s.id != id);
        let send_from_selected = selected.and_then(|s| s.sends.iter().find(|x| x.to == id && x.source.is_none()));
        let receives = selected.is_some_and(|s| ch.output == Some(s.id) || ch.sends.iter().any(|x| x.to == s.id));
        let loops = selected.is_none_or(|s| super::leads_to(chs, id, s.id));
        let route = div()
            .w(px(INNER_W * u))
            .h(px(10.0 * u))
            .flex()
            .items_center()
            .justify_between()
            .child(if receives {
                desk::receive_arrow().into_any_element()
            } else if loops {
                div().into_any_element()
            } else {
                desk::send_button(SharedString::from(format!("send-{}", id.number)), send_from_selected.is_some())
                    .debug_selector(move || format!("send-{}", id.number))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |p, _, _, cx| p.toggle_send(id, cx)))
                    .into_any_element()
            })
            .children(send_from_selected.map(|s| {
                let t = Target::Send(s.id);
                let travel = self.travel_of(&t, cx);
                let from = selected.map_or(id, |s| s.id);
                let (t1, t2) = (t.clone(), t);
                let (sid, pre) = (s.id, s.pre);
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0 * u))
                    .child(
                        div()
                            .id(SharedString::from(format!("sendknob-{}", id.number)))
                            .debug_selector(move || format!("sendknob-{}", id.number))
                            .cursor_ns_resize()
                            .child(desk::plain_knob(travel, 12.0 * u))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, ev, w, cx| p.press(t1.clone(), 160.0 * p.u, from, ev, w, cx)),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |p, ev, w, cx| p.press(t2.clone(), 160.0 * p.u, from, ev, w, cx)),
                            ),
                    )
                    .child(
                        ssl::sbutton(
                            SharedString::from(format!("sendpre-{}", id.number)),
                            "PRE",
                            pre,
                            pal::LED_AMBER,
                            16.0,
                            12.0,
                            u,
                        )
                        .debug_selector(move || format!("sendpre-{}", id.number))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |p, _, _, cx| p.toggle(sid, &["pre"], pre, cx))),
                    )
            }))
            .child(div().children(number.filter(|_| !is_return).map(|n| {
                div()
                    .px(px(2.0 * u))
                    .text_size(px(7.5 * u))
                    .font_family("Menlo")
                    .text_color(rgb(pal::LEGEND))
                    .child(format!("{:02}", n % 100))
            })));
        let peak_text = if peak <= -60.0 { "-inf".to_string() } else { format!("{:.1}", peak + mode.offset()) };
        let peak_red = mode.over(peak + mode.offset());
        let bridge = div().flex().flex_col().items_center().child(route).child(self.s_vu(ch, INNER_W, VU_H)).child(
            div()
                .id(SharedString::from(format!("peak-{}", id.number)))
                .debug_selector(move || format!("peak-{}", id.number))
                .h(px(8.0 * u))
                .text_size(px(6.0 * u))
                .line_height(px(8.0 * u))
                .text_color(rgb(if peak_red { 0xff5040 } else { pal::LEGEND }))
                .cursor_pointer()
                .child(peak_text)
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.peaks.insert(id, -100.0);
                    cx.notify();
                })),
        );
        let name: AnyElement = match renaming {
            Some(state) => div()
                .w(px(INNER_W * u))
                .text_size(px(9.0 * u))
                .child(crate::ui::text_entry(gpui_component::input::Input::new(&state)))
                .into_any_element(),
            None => div()
                .id(SharedString::from(format!("name-{}", id.number)))
                .debug_selector(move || format!("name-{}", id.number))
                .w(px(INNER_W * u))
                .h(px(NAME_H * u))
                .px(px(2.0 * u))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(1.5 * u))
                .bg(rgb(0xe6e7e2))
                .border_1()
                .border_color(rgb(pal::SHADOW))
                // a long name wraps to two lines, smaller, instead of being cut; the tooltip has the full name
                .text_size(px(if ch.name.chars().count() > 10 { 6.4 * u } else { 7.5 * u }))
                .line_height(px(if ch.name.chars().count() > 10 { 6.8 * u } else { 8.5 * u }))
                .text_color(rgb(pal::INK))
                .text_center()
                .child(super::elide(&ch.name, 24))
                // the full name, when the strip's scribble strip cuts it
                .tooltip(crate::pages::gear::tip_text(ch.name.to_string()))
                .into_any_element(),
        };
        let collapsed = self.collapsed.contains(&id);
        let config = div()
            .id(SharedString::from(format!("config-{}", id.number)))
            .debug_selector(move || format!("config-{}", id.number))
            .absolute()
            .right(px(2.0 * u))
            .top(px(2.0 * u))
            .size(px(9.0 * u))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(1.5 * u))
            .border_1()
            .border_color(rgb(pal::SHADOW))
            .bg(rgb(0xe0e1dd))
            .text_size(px(7.0 * u))
            .line_height(px(7.0 * u))
            .text_color(rgb(pal::INK))
            .cursor_pointer()
            .child("\u{2699}")
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |p, _, _, cx| {
                p.select(id, false, cx);
                p.config = if p.config == Some(id) { None } else { Some(id) };
                cx.notify();
            }));
        div()
            .id(SharedString::from(format!("strip-{}", id.number)))
            .debug_selector(move || format!("strip-{}", id.number))
            .relative()
            .flex_none()
            .w(px(STRIP_W * u))
            .h_full()
            .px(px((STRIP_W - INNER_W) / 2.0 * u))
            .py(px(3.0 * u))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0 * u))
            .bg(ssl::panel_bg())
            .border_r_1()
            .border_color(rgb(pal::SHADOW))
            .when(active, |d| d.border_t_2().border_color(rgb(0x2f7de0)))
            .when(ch.mute, |d| d.opacity(0.82))
            .children(group.map(|g| {
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(px(3.0 * u))
                    .h_full()
                    .bg(rgb(g.color.unwrap_or(pal::LEGEND)))
            }))
            .children(ch.color.map(|c| div().absolute().left(px(0.)).top(px(0.)).w_full().h(px(3.0 * u)).bg(rgb(c))))
            .when(ch.kind == ChannelKind::Group, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("group-{}", id.number)))
                        .debug_selector(move || format!("group-{}", id.number))
                        .absolute()
                        .left(px(3.))
                        .top(px(3.))
                        .child(desk::group_marker(collapsed))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if !p.collapsed.remove(&id) {
                                p.collapsed.insert(id);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(div().absolute().left(px(0.)).top(px(0.)).w(px(1.0)).h_full().bg(gpui::rgba(0xffffff14)))
            .child(config)
            .child(bridge)
            .child(self.s_input(ch, r.sat, cx))
            .child(self.s_dynamics(ch, cx))
            .child(self.s_filters(ch, cx))
            .child(self.s_eq(ch, r.clip, cx))
            .child(self.s_sends(ch, cx))
            .child(if ch.stereo { self.s_image(ch, cx) } else { self.s_small_fader(ch, cx) })
            .child(self.s_solo_cut(ch, cx))
            .child(self.s_switch_row(ch, cx))
            .child(
                // the effects as LEDs, in the room at the right of the big fader
                div()
                    .relative()
                    .w(px(INNER_W * u))
                    .flex()
                    .justify_center()
                    .rounded(px(1.5 * u))
                    .bg(gpui::rgba(0x00000038))
                    .child(self.s_big_fader(ch, true, self.fader_h, cx))
                    .child(
                        div()
                            .absolute()
                            .right(px(1.0 * u))
                            .top(px((VCA_H + 8.0) * u))
                            .child(self.s_effect_leds(ch, cx)),
                    ),
            )
            .child(name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, ev: &MouseDownEvent, w, cx| {
                    w.focus(&p.focus, cx);
                    if super::fires("mix.channel.rename", ev.button, ev.click_count, &ev.modifiers) {
                        return p.start_rename(id, w, cx);
                    }
                    p.select(id, super::holds("mix.channel.multi", &ev.modifiers), cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |p, ev: &MouseDownEvent, _, cx| {
                    p.select(id, false, cx);
                    p.menu = Some((super::Menu::Strip(id), ev.position));
                    cx.notify();
                }),
            )
    }

    fn wheel_small(&mut self, id: NodeId, ev: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let dy = ev.delta.pixel_delta(px(16.0)).y.as_f32();
        if dy == 0.0 {
            return;
        }
        let t = Target::Fader(id, SMALL_FADER);
        let travel = self.travel_of(&t, cx) + if dy > 0.0 { 0.01 } else { -0.01 };
        self.set_travel(&t, travel, "Fader", cx);
    }

    /// Moves the VU needles toward what the meters read now (the mode of the PEAK / RMS / VU / K button decides what
    /// the meters read; 0 VU sits at -18 dBFS, or at the K meter's own zero)
    pub(super) fn update_needles(&mut self, chs: &[ChannelView], cx: &Context<Self>) {
        let now = std::time::Instant::now();
        let dt = self.last_frame.map_or(0.016, |t| now.duration_since(t).as_secs_f32()).clamp(0.001, 0.25);
        self.last_frame = Some(now);
        let core = self.core.read(cx);
        let mode = meter_mode(core);
        let zero = if mode.offset() == 0.0 { 18.0 } else { mode.offset() };
        let peak = mode == view::MeterMode::Peak;
        let reading = |fill: f32| {
            if fill <= 0.0 { 0.0 } else { ssl::vu_position(-60.0 + 60.0 * fill + zero).min(1.08) }
        };
        let mut next = std::collections::HashMap::new();
        for c in chs {
            let [l, r] = meter_sides(core, c.id, mode);
            let (pl, pr) = self.needles.get(&c.id).copied().unwrap_or((0.0, 0.0));
            next.insert(c.id, (needle_step(pl, reading(l), dt, peak), needle_step(pr, reading(r), dt, peak)));
        }
        let bus = chs
            .iter()
            .find(|c| c.kind == ChannelKind::Master)
            .and_then(|m| self.readings.get(&m.id))
            .map_or(0.0, |r| r.bus_gr);
        self.gr_needle += (bus - self.gr_needle) * (1.0 - (-dt / 0.05).exp());
        self.needles = next;
    }
}
