//! The analog desk's channel module, a 4000 G: from the top, the meter bridge, input, dynamics, filters, EQ, sends,
//! the small fader, pan with CUT and SOLO, the big fader (decisoes-autonomas.md, "Mesa 4000 G (07/12): tela").
//!
//! Every size is in design units times `self.u`, the page's scale: the whole channel is `DESIGN_H` tall at 1.0, the
//! height a 1080p window gives the page, and the desk shrinks with the window rather than scrolling vertically.
//! The keys are the ones of I-23 (docs/interfaces.md).

use gpui::{AnyElement, Context, Div, MouseButton, MouseDownEvent, ScrollEvent, SharedString, Stateful, div, prelude::*, px};
use lm_port::{EditOp, NodeId, Value};

use super::{Knob, MixingPage, PAN, Scale, Target, knob, meter_mode, meter_sides};
use crate::model::{self, ChannelKind, ChannelView};
use crate::pages::desk::{self, rgb};
use crate::pages::ssl::{self, Cap, needle_step, pal};
use crate::ui::tr;
use crate::view;

/// The channel's height in design units: what the page has in a 1920x1080 window. The window's own title bar takes
/// about 28 px (a native one) and the page's top padding 8, the transport bar and the tabs `CHROME_H` (90): 954 px
/// on macOS, about 920 on a Linux desktop with its top panel; 940 is the design height, and the big fader takes
/// the rest (`FIXED_H` is what the other sections take)
pub const DESIGN_H: f32 = 940.0;
/// What the sections of a channel take, in design units: the big fader gets the rest of `DESIGN_H`
pub const FIXED_H: f32 = 693.0;
/// A strip's width in design units, and the width inside its borders
pub const STRIP_W: f32 = 92.0;
pub const INNER_W: f32 = 86.0;
/// The knob's cap diameter, and the small ones (the sends)
pub(super) const D: f32 = 18.0;
const D_SMALL: f32 = 13.0;
/// The fixed section on the right: the bus compressor, the VCA masters, the master fader, the monitoring
pub const MASTER_W: f32 = 372.0;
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
pub const C_REL: Knob = knob("dynamics", "compRelease", "RELEASE", "Compressor release", 0, Scale::Lin(0.0, 1.0), 0.5, "");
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

/// The knob colors of the module, by function (the confirmed ones: the compressor, the gate and the filters are
/// white; the EQ is colored by band on the G series and black on the E series)
pub(super) mod caps {
    use super::pal;
    pub const INPUT: u32 = pal::BLUE;
    pub const DYN: u32 = pal::WHITE;
    pub const FILTER: u32 = pal::WHITE;
    pub const SEND: u32 = pal::BLACK;
    pub const PAN: u32 = pal::BLACK;
    pub const HF: u32 = pal::RED;
    pub const HMF: u32 = pal::GREEN;
    pub const LMF: u32 = pal::BLUE;
    pub const LF: u32 = pal::BROWN;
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
    pub(super) fn strip_w(&self, analog: bool) -> f32 {
        if analog { STRIP_W * self.u } else { desk::STRIP_W }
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
                other => self.core.read(cx).port().find(id).and_then(|n| n.get(other).and_then(Value::as_bool)).unwrap_or(false),
            }
        };
        ssl::sbutton(SharedString::from(format!("{tag}-{}", id.number)), tr(label), on, led, w, h, self.u)
            .debug_selector(move || format!("{tag}-{}", id.number))
            .on_mouse_down(MouseButton::Right, self.switch_menu(id, path, cx))
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, path, on, cx)))
    }

    /// The reduction LEDs of the compressor and the gate, 2.5 dB each
    fn s_reduction(&self, gr: f32, color: u32) -> Div {
        let lit = (gr.max(0.0) / 2.5).ceil().min(8.0) as usize;
        div().h(px(4.0 * self.u)).child(ssl::led_row(lit, 8, color, self.u))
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
            .child(ssl::vu_face(pos, ssl::vu_position(0.0), ssl::vu_ticks(), w * u, h * u, u))
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(h * u * 0.52))
                    .w(px(w * u))
                    .flex()
                    .justify_center()
                    .text_size(px(7.0 * u))
                    .text_color(rgb(0x282828))
                    .child("VU"),
            )
    }

    // --- sections --------------------------------------------------------------------------------------------

    fn s_input(&self, ch: &ChannelView, sat: f32, clip: bool, cx: &Context<Self>) -> Div {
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
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.0 * u))
            .child(ssl::legend(super::choice_name("model", &gain_model), 5.8, u))
            .when(tube, |d| d.child(ssl::lamp(0.25 + 0.75 * sat, heat, 8.0, u)))
            .child(ssl::lamp(if clip { 1.0 } else { 0.0 }, pal::LED_RED, 3.5, u))
            .when(tube, |d| {
                d.cursor_pointer().on_click(
                    cx.listener(move |p, _, _, cx| p.toggle(id, &["rack", "tube", "realistic"], realistic, cx)),
                )
            });
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(ssl::section(tr("INPUT"), INNER_W, u))
            .child(
                self.s_row()
                    .items_center()
                    .child(self.s_knob(ch, TUBE_DRIVE, Cap::Solid(caps::INPUT), "GAIN", D, false, true, cx))
                    .child(self.s_switch(ch, "phase", "\u{d8}", &["phaseInvert"], pal::LED_AMBER, 20.0, 18.0, cx))
                    .child(div().w(px(30.0 * u)).child(stage)),
            )
    }

    fn s_dynamics(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let model_key = model::at(&ch.rack, &["dynamics", "compModel"]).and_then(Value::as_text).unwrap_or("ssl");
        let ssl_model = model_key == "ssl";
        let comp: Vec<AnyElement> = if ssl_model {
            vec![
                self.s_knob(ch, C_RATIO, Cap::Solid(caps::DYN), "RATIO", D, false, true, cx).into_any_element(),
                self.s_knob(ch, C_THRESH, Cap::Solid(caps::DYN), "THRESHOLD", D, false, true, cx).into_any_element(),
                self.s_knob(ch, C_REL, Cap::Solid(caps::DYN), "RELEASE", D, false, true, cx).into_any_element(),
            ]
        } else {
            super::ssl_models::controls(self, ch, model_key, cx)
        };
        let r = self.readings.get(&ch.id).cloned().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(ssl::section(tr("DYNAMICS"), INNER_W, u))
            .child(self.s_row().children(comp))
            .child(
                self.s_row()
                    .gap(px(3.0 * u))
                    .items_center()
                    .when(ssl_model, |d| {
                        d.child(self.s_switch(ch, "cfast", "FAST ATT", C_FAST, pal::LED_AMBER, 26.0, 16.0, cx))
                    })
                    .when(!ssl_model, |d| d.child(super::ssl_models::speed_button(self, ch, model_key, cx)))
                    .child(self.s_switch(ch, "dynin", "IN", DYN_IN, pal::LED_GREEN, 18.0, 16.0, cx))
                    .child(self.s_switch(ch, "preeq", "PRE EQ", PRE_EQ, pal::LED_AMBER, 24.0, 16.0, cx)),
            )
            .child(self.s_reduction(r.comp_gr, pal::LED_AMBER).mt(px(1.0 * u)))
            .child(
                self.s_row()
                    .child(self.s_knob(ch, G_RANGE, Cap::Solid(caps::DYN), "RANGE", D, false, true, cx))
                    .child(self.s_knob(ch, G_THRESH, Cap::Solid(caps::DYN), "THRESHOLD", D, false, true, cx))
                    .child(self.s_knob(ch, G_REL, Cap::Solid(caps::DYN), "RELEASE", D, false, true, cx)),
            )
            .child(
                self.s_row()
                    .gap(px(3.0 * u))
                    .child(self.s_switch(ch, "gfast", "FAST ATT", G_FAST, pal::LED_AMBER, 26.0, 16.0, cx))
                    .child(self.s_switch(ch, "gexp", "EXP/GATE", G_EXP, pal::LED_AMBER, 30.0, 16.0, cx)),
            )
            .child(self.s_reduction(r.gate_gr, pal::LED_GREEN).mt(px(1.0 * u)))
    }

    fn s_filters(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let stack = div()
            .w(px(ssl::knob_box(D) * u))
            .h(px(ssl::knob_box(D) * u))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(1.0 * u))
            .child(self.s_switch(ch, "hpfin", "HPF IN", HPF_IN, pal::LED_AMBER, 26.0, 10.5, cx))
            .child(self.s_switch(ch, "lpfin", "LPF IN", LPF_IN, pal::LED_AMBER, 26.0, 10.5, cx))
            .child(self.s_switch(ch, "split", "SPLIT", SPLIT, pal::LED_AMBER, 26.0, 10.5, cx));
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(ssl::section(tr("FILTERS"), INNER_W, u))
            .child(
                self.s_row()
                    .child(self.s_knob(ch, HPF_K, Cap::Solid(caps::FILTER), "HPF", D, false, true, cx))
                    .child(self.s_knob(ch, LPF_K, Cap::Solid(caps::FILTER), "LPF", D, false, true, cx))
                    .child(stack),
            )
            .child(
                self.s_row()
                    .child(self.s_knob(ch, MONO_BASS, Cap::Solid(caps::FILTER), "MONO BASS", D, false, true, cx))
                    .child(self.s_knob(ch, MONO_FREQ, Cap::Solid(caps::FILTER), "FREQ", D, false, true, cx))
                    .child(div().w(px(ssl::knob_box(D) * u))),
            )
    }

    fn s_eq(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let black = model::at(&ch.rack, &["eq", "series"]).and_then(Value::as_text) == Some("e");
        let cap = |c: u32| Cap::eq(c, black);
        let band = |g: Knob, gl: &'static str, f: Knob, third: AnyElement, c: u32| {
            self.s_row()
                .child(self.s_knob(ch, g, cap(c), gl, D, true, true, cx))
                .child(self.s_knob(ch, f, cap(c), "FREQ", D, false, true, cx))
                .child(third)
        };
        let q = |k: Knob, c: u32| self.s_knob(ch, k, cap(c), "Q", D, false, true, cx).into_any_element();
        let sw = |tag: &'static str, label: &'static str, path: &'static [&'static str]| {
            div()
                .w(px(ssl::knob_box(D) * u))
                .h(px(ssl::knob_box(D) * u))
                .flex()
                .items_center()
                .justify_center()
                .child(self.s_switch(ch, tag, label, path, pal::LED_AMBER, 24.0, 16.0, cx))
                .into_any_element()
        };
        let small = |tag: &'static str, label: &'static str, path: &'static [&'static str]| {
            self.s_row().child(self.s_switch(ch, tag, label, path, pal::LED_AMBER, 22.0, 11.0, cx))
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(ssl::section(tr("EQ"), INNER_W, u))
            .child(self.s_row().child(self.s_switch(ch, "eqin", "EQ IN", EQ_IN, pal::LED_RED, 30.0, 14.0, cx)))
            .child(band(
                eq_gain("hfGain", "HF", "EQ high gain", black),
                "HF",
                HF_F,
                sw("hfbell", "BELL", HF_BELL),
                caps::HF,
            ))
            .child(band(
                eq_gain("hmfGain", "HMF", "EQ high mid gain", black),
                "HMF",
                HMF_F,
                q(HMF_Q, caps::HMF),
                caps::HMF,
            ))
            .child(small("hmfx3", "\u{d7}3", HMF_X3))
            .child(band(
                eq_gain("lmfGain", "LMF", "EQ low mid gain", black),
                "LMF",
                LMF_F,
                q(LMF_Q, caps::LMF),
                caps::LMF,
            ))
            .child(small("lmfd3", "\u{f7}3", LMF_D3))
            .child(band(
                eq_gain("lfGain", "LF", "EQ low gain", black),
                "LF",
                LF_F,
                sw("lfbell", "BELL", LF_BELL),
                caps::LF,
            ))
    }

    /// FX 1 to 4: a knob each (the channel's `fx1`..`fx4`, a gain on the fader's law) and a PRE under it
    fn s_sends(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let is_return = ch.kind == ChannelKind::Return;
        let cell_w = INNER_W / 4.0;
        div().flex().flex_col().items_center().child(ssl::section(tr("SENDS"), INNER_W, u)).child(
            div().w(px(INNER_W * u)).flex().children((0..4).map(|i| {
                let key = FX_SEND[i];
                let t = Target::Fader(id, key);
                let travel = self.travel_of(&t, cx);
                let sel = format!("fx-{}-{}", id.number, i + 1);
                let s2 = sel.clone();
                let label = ["FX 1", "FX 2", "FX 3", "FX 4"][i];
                let mut knob = div()
                    .id(SharedString::from(sel))
                    .debug_selector(move || s2.clone())
                    .child(ssl::knob_cell(Cap::Solid(caps::SEND), label, travel, D_SMALL, u, !is_return, false));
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
                    18.0,
                    11.0,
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
                div().w(px(cell_w * u)).flex().flex_col().items_center().child(knob).child(pre_btn)
            })),
        )
    }

    /// The small fader: the monitoring of the input while recording; the effects as LEDs beside it
    fn s_small_fader(&self, ch: &ChannelView, h: f32, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let t = Target::Fader(id, SMALL_FADER);
        let travel = self.travel_of(&t, cx);
        let hh = h * u;
        let grab = hh - 20.0 * u;
        let (t1, t2, t3) = (t.clone(), t.clone(), t);
        let f = div()
            .id(SharedString::from(format!("small-{}", id.number)))
            .debug_selector(move || format!("small-{}", id.number))
            .h(px(hh))
            .w(px(26.0 * u))
            .cursor_ns_resize()
            .child(ssl::fader(travel, hh, 26.0 * u, u, false))
            .on_scroll(cx.listener(move |p, ev: &ScrollEvent, _, cx| p.wheel_small(id, ev, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |p, ev, w, cx| p.press(t1.clone(), grab, id, ev, w, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |p, ev, w, cx| p.press(t2.clone(), grab, id, ev, w, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |p, ev, w, cx| p.press(t3.clone(), grab, id, ev, w, cx)));
        div()
            .w(px(INNER_W * u))
            .flex()
            .justify_center()
            .items_center()
            .gap(px(2.0 * u))
            .child(ssl::fader_scale(hh, u, false))
            .child(f)
            .child(
                div()
                    .w(px(15.0 * u))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(ssl::legend(tr("FX"), 5.8, u))
                    .child(self.s_effect_leds(ch, cx)),
            )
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

    fn s_pan_cut_solo(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let (mute, solo) = (ch.mute, ch.solo);
        let big = |key: &'static str, text: &'static str, on: bool, lit: u32, field: &'static [&'static str]| {
            ssl::big_button(SharedString::from(format!("{key}-{}", id.number)), tr(text), on, lit, 38.0, 22.0, u)
                .debug_selector(move || format!("{key}-{}", id.number))
                .on_mouse_down(MouseButton::Right, self.switch_menu(id, field, cx))
                .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, field, on, cx)))
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(ssl::section(tr("PAN"), INNER_W, u))
            .child(
                self.s_row()
                    .child(self.s_knob(ch, PAN, Cap::Solid(caps::PAN), "PAN", D, true, true, cx))
                    .child(div().w(px(ssl::knob_box(D) * u))),
            )
            .child(
                self.s_row()
                    .gap(px(4.0 * u))
                    .child(big("mute", "CUT", mute, 0xe0352c, &["mute"]))
                    .child(big("solo", "SOLO", solo, 0xe8b820, &["solo"])),
            )
    }

    /// The big fader with the group selector (VCA 1 to 8) over it and the scale beside it; `h` is the fader's
    /// height in pixels
    pub(super) fn s_big_fader(&self, ch: &ChannelView, with_vca: bool, h: f32, cx: &Context<Self>) -> Div {
        let u = self.u;
        let id = ch.id;
        let travel = view::gain_to_travel(ch.volume);
        let grab = h - 26.0 * u;
        let group = self.core.read(cx).port().find(id).and_then(|n| n.get(VCA_KEY).and_then(Value::as_int)).unwrap_or(0);
        let vca_btn = ssl::sbutton(
            SharedString::from(format!("vca-{}", id.number)),
            if group == 0 { tr("VCA").to_string() } else { format!("VCA {group}") },
            group > 0,
            pal::LED_AMBER,
            36.0,
            14.0,
            u,
        )
        .debug_selector(move || format!("vca-{}", id.number))
        .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, _, cx| {
            let back = ev.modifiers().shift;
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
        div()
            .flex()
            .flex_col()
            .items_center()
            .when(with_vca, |d| d.child(vca_btn))
            .child(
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
        let send_from_selected = selected.and_then(|s| s.sends.iter().find(|x| x.to == id));
        let receives = selected.is_some_and(|s| ch.output == Some(s.id) || ch.sends.iter().any(|x| x.to == s.id));
        let loops = selected.is_none_or(|s| super::leads_to(chs, id, s.id));
        let route = div()
            .w(px(INNER_W * u))
            .h(px(14.0 * u))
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
        let bridge = div()
            .flex()
            .flex_col()
            .items_center()
            .child(route)
            .child(self.s_vu(ch, INNER_W, 40.0))
            .child(
                div()
                    .id(SharedString::from(format!("peak-{}", id.number)))
                    .debug_selector(move || format!("peak-{}", id.number))
                    .h(px(9.0 * u))
                    .text_size(px(6.5 * u))
                    .line_height(px(9.0 * u))
                    .text_color(rgb(if peak_red { 0xc01818 } else { pal::LEGEND }))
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
                .h(px(15.0 * u))
                .px(px(2.0 * u))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(1.5 * u))
                .bg(rgb(0xe6e7e2))
                .border_1()
                .border_color(rgb(pal::SHADOW))
                .text_size(px(8.0 * u))
                .text_color(rgb(pal::LEGEND))
                .child(super::elide(&ch.name, 11))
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
            .text_color(rgb(pal::LEGEND))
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
                div().absolute().left(px(0.)).top(px(0.)).w(px(3.0 * u)).h_full().bg(rgb(g.color.unwrap_or(pal::LEGEND)))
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
            .child(config)
            .child(bridge)
            .child(self.s_input(ch, r.sat, r.clip, cx))
            .child(self.s_dynamics(ch, cx))
            .child(self.s_filters(ch, cx))
            .child(self.s_eq(ch, cx))
            .child(self.s_sends(ch, cx))
            .child(self.s_small_fader(ch, 46.0, cx))
            .child(self.s_pan_cut_solo(ch, cx))
            .child(self.s_big_fader(ch, true, self.fader_h, cx))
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

