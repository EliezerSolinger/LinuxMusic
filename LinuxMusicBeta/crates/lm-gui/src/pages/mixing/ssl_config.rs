//! "Configure the channel": everything the channel has that a 4000 G does not, one button away on the strip: the gain
//! stage's model and DRIVE, the tube, the compressor model, the gate's mode, the EQ series (G or E), the
//! transformer, the tolerance, the width, the trim, mono, swap sides, the effects' insert points, the color and the
//! output. A return also says which FX n it is. The master's own (stereo width, mono bass, air, the drive, the PRE
//! faders) the same way.

use gpui::{AnyElement, Context, Div, MouseButton, SharedString, Stateful, div, prelude::*, px};
use lm_port::{EditOp, Value};

use super::ssl::{D, caps};
use super::{
    AIR, CH_WIDTH, COMPRESSOR_MODELS, GAIN, GAIN_MODELS, GATE_MODES, INSERT_POINTS, M_BASS, M_FREQ, MixingPage, TRIM,
    Target, WIDTH, choice_name, leads_to, point_name,
};
use crate::model::{self, ChannelKind, ChannelView};
use crate::pages::desk::rgb;
use crate::pages::ssl::{self, Cap, pal};
use crate::ui::tr;
use crate::view;

/// The EQ series: the G (colored knobs, the default) or the E (black knobs)
pub const EQ_SERIES: &[&str] = &["g", "e"];

impl MixingPage {
    /// A chip of the panel: a labelled choice, lit when it is the one in use
    fn chip(&self, id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
        let id: SharedString = id.into();
        let sel = id.to_string();
        div()
            .id(id)
            .debug_selector(move || sel.clone())
            .px(px(5.0))
            .h(px(15.0))
            .flex()
            .items_center()
            .rounded(px(2.0))
            .border_1()
            .border_color(rgb(pal::SHADOW))
            .bg(rgb(if on { 0xf0c04a } else { 0xe4e5e2 }))
            .text_size(px(8.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(pal::INK))
            .cursor_pointer()
            .child(label.into())
    }

    fn chips_choice(
        &self,
        ch: &ChannelView,
        sec: &'static str,
        key: &'static str,
        choices: &'static [&'static str],
        cx: &Context<Self>,
    ) -> Div {
        let id = ch.id;
        let now = model::at(&ch.rack, &[sec, key]).and_then(Value::as_text).unwrap_or(choices[0]).to_string();
        div().flex().flex_wrap().gap(px(3.0)).children(choices.iter().map(|c| {
            let c: &'static str = c;
            let label = if key == "series" { c.to_uppercase() } else { choice_name(key, c) };
            self.chip(format!("cfg-{}-{sec}-{key}-{c}", id.number), label, c == now)
                .on_click(cx.listener(move |p, _, _, cx| p.set_choice(id, sec, key, c, cx)))
        }))
    }

    fn led_toggle(
        &self,
        id: lm_port::NodeId,
        tag: &'static str,
        label: &'static str,
        path: &'static [&'static str],
        on: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.chip(format!("cfg-{tag}"), format!("{} {}", if on { "\u{25cf}" } else { "\u{25cb}" }, tr(label)), on)
            .on_mouse_down(MouseButton::Right, self.switch_menu(id, path, cx))
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, path, on, cx)))
    }

    fn cfg_title(text: &'static str) -> Div {
        div()
            .mt(px(6.0))
            .mb(px(2.0))
            .text_size(px(8.0))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(pal::LEGEND_DIM))
            .child(tr(text))
    }

    /// The panel of the channel being configured, floating over the desk; None when none is open
    pub(super) fn ssl_config(&self, chs: &[ChannelView], cx: &Context<Self>) -> Option<AnyElement> {
        let id = self.config?;
        let ch = chs.iter().find(|c| c.id == id)?;
        let master = ch.kind == ChannelKind::Master;
        let flag =
            |sec: &str, key: &str, def: bool| model::at(&ch.rack, &[sec, key]).and_then(Value::as_bool).unwrap_or(def);
        let (xfmr, tol, realistic) =
            (flag("transformer", "on", false), flag("tolerance", "on", true), flag("tube", "realistic", false));
        let knob = |k, cap, label, bip| self.s_knob(ch, k, cap, label, D, bip, true, cx);
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(Self::cfg_title("Gain stage"))
            .child(self.chips_choice(ch, "tube", "model", GAIN_MODELS, cx));
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(knob(GAIN, Cap::Solid(caps::INPUT), "DRIVE", false))
                .child(self.led_toggle(
                    id,
                    "tube-real",
                    "Realistic tube",
                    &["rack", "tube", "realistic"],
                    realistic,
                    cx,
                ))
                .child(self.led_toggle(id, "xfmr", "Transformer", &["rack", "transformer", "on"], xfmr, cx)),
        );
        if master {
            body = body
                .child(Self::cfg_title("Stereo"))
                .child(
                    div()
                        .flex()
                        .child(knob(WIDTH, Cap::Solid(pal::GREY), "WIDTH", false))
                        .child(knob(M_BASS, Cap::Solid(pal::GREY), "BASS", false))
                        .child(knob(M_FREQ, Cap::Solid(pal::GREY), "FREQ", false))
                        .child(knob(AIR, Cap::Solid(pal::GREY), "AIR", true)),
                )
                .child(Self::cfg_title("PRE faders"))
                .child(self.pre_faders_panel(ch, cx))
                // for the whole desk: the sound of its VCAs (the faders' and the VCA compressors' gain cells) and its noise
                .child(Self::cfg_title("Desk"))
                .child({
                    let root = self.core.read(cx).port().root().clone();
                    let chip = |key: &'static str, label: &'static str| {
                        let on = model::at(&root, &["mixer", key]).and_then(Value::as_bool).unwrap_or(false);
                        self.chip(
                            format!("cfg-desk-{key}"),
                            format!("{} {}", if on { "\u{25cf}" } else { "\u{25cb}" }, tr(label)),
                            on,
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            let op = EditOp::Set {
                                id: lm_port::Ref::Id(lm_port::ROOT),
                                path: vec![lm_port::PathStep::key("mixer"), lm_port::PathStep::key(key)],
                                value: Value::bool(!on),
                            };
                            p.apply(label, vec![op], cx);
                        }))
                    };
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(3.0))
                        .child(chip("vca", "VCA sound"))
                        .child(chip("noise", "Desk noise"))
                });
        } else {
            body = body
                .child(Self::cfg_title("Compressor model"))
                .child(self.chips_choice(ch, "dynamics", "compModel", COMPRESSOR_MODELS, cx))
                .child(Self::cfg_title("Gate mode"))
                .child(self.chips_choice(ch, "dynamics", "gateMode", GATE_MODES, cx))
                .child(Self::cfg_title("EQ series"))
                .child(self.chips_choice(ch, "eq", "series", EQ_SERIES, cx))
                // the buttons the series in use does not have on its panel: BELL on the G, x3 and ÷3 on the E
                .child({
                    let flag = |key: &str| model::at(&ch.rack, &["eq", key]).and_then(Value::as_bool).unwrap_or(false);
                    let e = model::at(&ch.rack, &["eq", "series"]).and_then(Value::as_text) == Some("e");
                    let row = div().flex().flex_wrap().gap(px(3.0)).mt(px(3.0));
                    if e {
                        row.child(self.led_toggle(
                            id,
                            "eq-hmfx3",
                            "HMF \u{d7}3",
                            &["rack", "eq", "hmfX3"],
                            flag("hmfX3"),
                            cx,
                        ))
                        .child(self.led_toggle(
                            id,
                            "eq-lmfd3",
                            "LMF \u{f7}3",
                            &["rack", "eq", "lmfDiv3"],
                            flag("lmfDiv3"),
                            cx,
                        ))
                    } else {
                        row.child(self.led_toggle(
                            id,
                            "eq-hfbell",
                            "HF BELL",
                            &["rack", "eq", "hfBell"],
                            flag("hfBell"),
                            cx,
                        ))
                        .child(self.led_toggle(
                            id,
                            "eq-lfbell",
                            "LF BELL",
                            &["rack", "eq", "lfBell"],
                            flag("lfBell"),
                            cx,
                        ))
                    }
                })
                .child(Self::cfg_title("Channel"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(knob(TRIM, Cap::Solid(pal::GREY), "TRIM", true))
                        .child(knob(CH_WIDTH, Cap::Solid(pal::GREY), "WIDTH", false))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(3.0))
                                .w(px(120.0))
                                .child({
                                    let stereo = ch.stereo;
                                    self.chip(
                                        "cfg-stereo".to_string(),
                                        format!("{} {}", if stereo { "\u{25cf}" } else { "\u{25cb}" }, tr("Stereo")),
                                        stereo,
                                    )
                                    .on_click(cx.listener(move |p, _, _, cx| p.set_stereo(id, !stereo, cx)))
                                })
                                .child(self.led_toggle(id, "swap", "Swap sides", &["swap"], ch.swap, cx))
                                .child(self.led_toggle(id, "tol", "Tolerance", &["rack", "tolerance", "on"], tol, cx)),
                        ),
                );
            if ch.kind == ChannelKind::Return {
                // which FX n this return is: the channels' fx1..fx4 sends go to the return with the same number
                let now =
                    self.core.read(cx).port().find(id).and_then(|n| n.get("fx").and_then(Value::as_int)).unwrap_or(0);
                body = body.child(Self::cfg_title("Return for")).child(div().flex().gap(px(3.0)).children(
                    (0..=4i64).map(|n| {
                        self.chip(
                            format!("cfg-fx-{n}"),
                            if n == 0 { tr("None").to_string() } else { format!("FX {n}") },
                            n == now,
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.apply("FX return", vec![EditOp::set(id, &["fx"], Value::int(n))], cx)
                        }))
                    }),
                ));
            }
            // the effects' points in the strip
            if !ch.inserts.is_empty() {
                body = body.child(Self::cfg_title("Insert point"));
                for ins in &ch.inserts {
                    let (iid, point) = (ins.id, ins.point.to_string());
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(90.0))
                                    .text_size(px(9.0))
                                    .text_color(rgb(pal::LEGEND))
                                    .child(super::effect_name(&ins.plugin)),
                            )
                            .child(
                                self.chip(format!("cfg-point-{}", iid.number), tr(point_name(&point)), false).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        let i = INSERT_POINTS
                                            .iter()
                                            .position(|x| *x == point)
                                            .map_or(0, |i| (i + 1) % INSERT_POINTS.len());
                                        p.apply(
                                            "Insert point",
                                            vec![EditOp::set(iid, &["point"], Value::text(INSERT_POINTS[i]))],
                                            cx,
                                        );
                                    }),
                                ),
                            ),
                    );
                }
            }
            body = body.child(Self::cfg_title("Color")).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(self.chip("cfg-color-reset", tr("Reset"), ch.color.is_none()).on_click(cx.listener(
                        move |p, _, _, cx| p.apply("Color", vec![EditOp::set(id, &["color"], Value::NULL)], cx),
                    )))
                    .child(crate::ui::color::grid(
                        "cfg-color",
                        ch.color,
                        12.0,
                        12,
                        cx,
                        move |p: &mut Self, color, _, cx| {
                            p.apply(
                                "Color",
                                vec![EditOp::set(id, &["color"], Value::text(format!("#{color:06x}")))],
                                cx,
                            );
                        },
                    )),
            );
            body = body.child(Self::cfg_title("Output")).child(div().flex().flex_wrap().gap(px(3.0)).children(
                chs.iter().filter(|c| c.id != id && !leads_to(chs, c.id, id)).map(|to| {
                    let tid = to.id;
                    self.chip(format!("cfg-output-{}", tid.number), to.name.to_string(), ch.output == Some(tid))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.apply("Output", vec![EditOp::set(id, &["output"], Value::text(tid.to_string()))], cx)
                        }))
                }),
            ));
        }
        Some(
            div()
                .id("ssl-config")
                .debug_selector(|| "ssl-config".into())
                .mx(px(6.0))
                .mb(px(4.0))
                .max_h(px(430.0))
                .overflow_y_scroll()
                .p(px(6.0))
                .rounded(px(5.0))
                .bg(ssl::panel_bg())
                .border_1()
                .border_color(rgb(pal::SHADOW))
                .shadow_lg()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(pal::LEGEND))
                                .child(format!("{}: {}", tr("Configure channel"), ch.name)),
                        )
                        .child(self.chip("cfg-close", "\u{d7}", false).on_click(cx.listener(|p, _, _, cx| {
                            p.config = None;
                            cx.notify();
                        }))),
                )
                .child(body)
                .into_any_element(),
        )
    }

    /// The master's PRE faders (L and R) with their LINK
    fn pre_faders_panel(&self, ch: &ChannelView, cx: &Context<Self>) -> Div {
        let id = ch.id;
        let (l, r, link) = ch.pre;
        let h = 110.0;
        let one = |key: &'static str, gain: f64| {
            div()
                .id(SharedString::from(format!("{key}-{}", id.number)))
                .debug_selector(move || key.to_string())
                .h(px(h))
                .w(px(26.0))
                .cursor_ns_resize()
                .child(ssl::fader(view::gain_to_travel(gain), h, 26.0, 1.0, false))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, ev, w, cx| p.press(Target::Fader(id, key), h - 20.0, id, ev, w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |p, ev, w, cx| p.press(Target::Fader(id, key), h - 20.0, id, ev, w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |p, ev, w, cx| p.press(Target::Fader(id, key), h - 20.0, id, ev, w, cx)),
                )
        };
        div().flex().items_center().gap(px(8.0)).child(one("preLeft", l)).child(one("preRight", r)).child(
            self.chip("pre-link", format!("{} {}", if link { "\u{25cf}" } else { "\u{25cb}" }, tr("LINK")), link)
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.apply("Link", vec![EditOp::set(id, &["preLink"], Value::bool(!link))], cx)
                })),
        )
    }
}
