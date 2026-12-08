//! The center section of the analog desk, fixed at the right: two big VUs, the series G bus compressor with its
//! stepped switches and the gain reduction needle, the monitoring, the eight VCA masters and the master fader.

use gpui::{Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, div, prelude::*, px};
use lm_port::Value;

use super::ssl::{MASTER_W, VCA_MASTERS, VCA_MUTES};
use super::{B_ATK, B_RATIO, B_REL, Knob, MAKE, MixingPage, THR, Target};
use crate::model::{self, ChannelView};
use crate::pages::desk::{self, rgb};
use crate::pages::ssl::{self, Cap, pal};
use crate::ui::tr;
use crate::view;

const ATTACK_LABELS: &[&str] = &[".1", ".3", "1", "3", "10", "30"];
const RELEASE_LABELS: &[&str] = &[".1", ".3", ".6", "1.2", "Auto"];
const RATIO_LABELS: &[&str] = &["2", "4", "10"];

impl MixingPage {
    /// A stepped rotary on a knob's key: the face shows the steps, the gestures are the knob's
    fn s_steps(
        &self,
        ch: &ChannelView,
        k: Knob,
        labels: &'static [&'static str],
        title: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = ch.id;
        let u = self.u;
        let t = Target::Knob(id, k);
        let travel = self.travel_of(&t, cx);
        let index = (travel * (labels.len() as f64 - 1.0)).round() as usize;
        let face = div()
            .flex()
            .flex_col()
            .items_center()
            .child(ssl::step_switch(Cap::Solid(pal::WHITE), labels, index, 20.0, u))
            .child(ssl::legend(title, 6.0, u).mt(px(-3.0 * u)));
        self.bind_knob(face, id, t, k, travel, cx)
    }

    /// The master's analog section: its panel, with the strip's selection and menus
    pub(super) fn ssl_master(&self, ch: &ChannelView, cx: &Context<Self>) -> Stateful<Div> {
        let u = self.u;
        let id = ch.id;
        let core = self.core.read(cx);
        let (l, r) = self.needles.get(&id).copied().unwrap_or((0.0, 0.0));
        let reading = self.readings.get(&id).cloned().unwrap_or_default();
        let prefs = core.port().preferences();
        let mon = |k: &str| model::at(prefs, &["monitor", k]).and_then(Value::as_bool).unwrap_or(false);
        let (dim, cut, mono, side) = (mon("dim"), mon("cut"), mon("mono"), mon("side"));
        let comp_in = model::at(&ch.rack, &["dynamics", "on"]).and_then(Value::as_bool).unwrap_or(false);
        let w = MASTER_W;
        let left_w = 176.0;
        let a_w = 184.0;

        let vu = |label: &'static str, pos: f32| {
            div()
                .relative()
                .w(px(90.0 * u))
                .h(px(68.0 * u))
                .child(ssl::vu_face(pos, ssl::vu_position(0.0), ssl::vu_ticks(), 90.0 * u, 68.0 * u, u, false))
                .children(ssl::vu_numbers(
                    &[
                        (ssl::vu_position(-20.0), "20", false),
                        (ssl::vu_position(-10.0), "10", false),
                        (ssl::vu_position(-7.0), "7", false),
                        (ssl::vu_position(-5.0), "5", false),
                        (ssl::vu_position(-3.0), "3", false),
                        (ssl::vu_position(-1.0), "1", false),
                        (ssl::vu_position(0.0), "0", false),
                        (ssl::vu_position(1.0), "1", true),
                        (ssl::vu_position(3.0), "3", true),
                    ],
                    90.0 * u,
                    68.0 * u,
                    u,
                    5.0,
                    false,
                ))
                .child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(37.0 * u))
                        .w(px(90.0 * u))
                        .flex()
                        .justify_center()
                        .text_size(px(8.5 * u))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(0x1c1408))
                        .child("VU"),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(6.0 * u))
                        .top(px(50.0 * u))
                        .text_size(px(6.5 * u))
                        .text_color(rgb(0x1c1408))
                        .child(label),
                )
        };
        // the gain reduction: 0 at the right, 20 dB at the left, the needle resting at 0
        let pos = |r: f32| 1.0 - (r.clamp(0.0, 20.0) / 20.0).sqrt();
        let gr_ticks: Vec<f32> = [0.0f32, 2.0, 4.0, 6.0, 8.0, 10.0, 14.0, 20.0].iter().map(|d| pos(*d)).collect();
        // the compressor's meter: a dark face, the needle resting at 0 on the right
        let gr = div()
            .relative()
            .w(px(120.0 * u))
            .h(px(62.0 * u))
            .child(ssl::vu_face(pos(self.gr_needle), 1.0, gr_ticks, 120.0 * u, 62.0 * u, u, true))
            .children(ssl::vu_numbers(
                &[
                    (pos(20.0), "20", false),
                    (pos(14.0), "14", false),
                    (pos(8.0), "8", false),
                    (pos(4.0), "4", false),
                    (pos(0.0), "0", false),
                ],
                120.0 * u,
                62.0 * u,
                u,
                5.5,
                true,
            ))
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(33.0 * u))
                    .w(px(120.0 * u))
                    .flex()
                    .justify_center()
                    .text_size(px(8.0 * u))
                    .text_color(rgb(0xe8e8e2))
                    .child("dB"),
            );
        // IN: a big square button, lit when the compressor is in
        let in_btn = ssl::big_button("master-comp-in", tr("IN"), comp_in, 0xe0352c, 30.0, 30.0, u)
            .debug_selector(|| "master-comp-in".into())
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, &["rack", "dynamics", "on"], comp_in, cx)));
        let cell = |el: gpui::AnyElement| div().w(px(80.0 * u)).flex().justify_center().items_center().child(el);
        let comp = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0 * u))
            .child(gr)
            .child(
                div()
                    .flex()
                    .child(cell(
                        self.s_knob(ch, THR, Cap::Solid(pal::WHITE), "THRESHOLD", 22.0, true, true, cx)
                            .into_any_element(),
                    ))
                    .child(cell(
                        self.s_knob(ch, MAKE, Cap::Solid(pal::WHITE), "MAKE-UP", 22.0, false, true, cx)
                            .into_any_element(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .child(cell(self.s_steps(ch, B_ATK, ATTACK_LABELS, "ATTACK-ms", cx).into_any_element()))
                    .child(cell(self.s_steps(ch, B_REL, RELEASE_LABELS, "RELEASE-S", cx).into_any_element())),
            )
            .child(
                div()
                    .flex()
                    .child(cell(self.s_steps(ch, B_RATIO, RATIO_LABELS, "RATIO", cx).into_any_element()))
                    .child(cell(in_btn.into_any_element())),
            )
            // the legend under the section, between two lines, as printed on the panel
            .child(
                div()
                    .w(px(left_w * u))
                    .flex()
                    .items_center()
                    .gap(px(3.0 * u))
                    .child(div().flex_1().h(px(1.0)).bg(rgb(pal::LINE)))
                    .child(ssl::legend("STEREO BUS COMPRESSOR", 6.0, u))
                    .child(div().flex_1().h(px(1.0)).bg(rgb(pal::LINE))),
            );

        // the monitoring, as on the master module: the big MONITOR knob, and under it the column of buttons beside
        // the master fader
        let monitor_t = self.travel_of(&Target::Monitor, cx);
        let monitor_knob = div()
            .relative()
            .w(px(70.0 * u))
            .h(px(62.0 * u))
            .child(
                div()
                    .id("monitor-level")
                    .debug_selector(|| "monitor-level".into())
                    .absolute()
                    .left(px((35.0 - ssl::knob_box(34.0) / 2.0) * u))
                    .top(px(6.0 * u))
                    .cursor_ns_resize()
                    .child(ssl::knob_face(Cap::Solid(pal::BLACK), monitor_t, 34.0, u, true, false, 11))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, ev, w, cx| p.press(Target::Monitor, 160.0 * p.u, id, ev, w, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |p, ev, w, cx| p.press(Target::Monitor, 160.0 * p.u, id, ev, w, cx)),
                    ),
            )
            .children([(0.0f32, "0"), (0.5, "5"), (1.0, "10")].map(|(t, text)| {
                let a = ((t - 0.5) * 270.0).to_radians();
                let (x, y) = (35.0 + a.sin() * 27.0, 6.0 + ssl::knob_box(34.0) / 2.0 - a.cos() * 27.0);
                div()
                    .absolute()
                    .left(px((x - 7.0) * u))
                    .top(px((y - 4.0) * u))
                    .w(px(14.0 * u))
                    .flex()
                    .justify_center()
                    .text_size(px(6.0 * u))
                    .line_height(px(8.0 * u))
                    .text_color(rgb(pal::LEGEND))
                    .child(text)
            }))
            .child(
                div().absolute().left(px(0.)).top(px(52.0 * u)).w(px(70.0 * u)).child(ssl::legend("MONITOR", 6.5, u)),
            );
        let mbtn = |key: &'static str, text: &'static str, on: bool, lit: u32| {
            ssl::big_button(SharedString::from(format!("master-{key}")), tr(text), on, lit, 34.0, 22.0, u)
                .debug_selector(move || format!("master-{key}"))
        };
        let matrix = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0 * u))
            .child(mbtn("mono", "MONO", mono, 0xe8b820).on_click(cx.listener(move |p, _, _, cx| {
                p.set_monitor(&["mono"], Value::bool(!mono), cx);
                if !mono {
                    p.set_monitor(&["side"], Value::bool(false), cx);
                }
            })))
            .child(mbtn("side", "SIDE", side, 0xe8b820).on_click(cx.listener(move |p, _, _, cx| {
                p.set_monitor(&["side"], Value::bool(!side), cx);
                if !side {
                    p.set_monitor(&["mono"], Value::bool(false), cx);
                }
            })))
            .child(ssl::legend("MONITOR MATRIX", 5.0, u))
            .child(div().h(px(3.0 * u)))
            .child(
                mbtn("dim", "DIM", dim, 0xe8b820)
                    .on_click(cx.listener(move |p, _, _, cx| p.set_monitor(&["dim"], Value::bool(!dim), cx))),
            )
            .child(
                mbtn("cut", "CUT", cut, 0xe0352c)
                    .on_click(cx.listener(move |p, _, _, cx| p.set_monitor(&["cut"], Value::bool(!cut), cx))),
            )
            .child(ssl::legend("MONITORS", 5.0, u));
        // the analyzers where the console has its screen: a dark inset at the top of the group faders' column
        let analyzers = div()
            .w(px(left_w * u))
            .p(px(3.0 * u))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0 * u))
            .rounded(px(3.0 * u))
            .bg(rgb(0x0c0d0e))
            .border_1()
            .border_color(rgb(pal::SHADOW))
            .child(desk::goniometer(reading.gonio.clone(), (left_w - 6.0) * u))
            .child(desk::correlation(reading.correlation, (left_w - 6.0) * u))
            .child(self.loudness_readout(&reading, (left_w - 6.0) * u, cx));

        // the eight VCA group faders (a gain on the fader law each, and a cut), in the faders' row
        let fh = self.master_fader_h;
        let node = core.port().find(id);
        let vca = div().flex().gap(px(2.0 * u)).children((0..8).map(|i| {
            let key = VCA_MASTERS[i];
            let t = Target::Fader(id, key);
            let travel = self.travel_of(&t, cx);
            let grab = fh - 22.0 * u;
            let muted = node.as_ref().and_then(|n| n.get(VCA_MUTES[i][0]).and_then(Value::as_bool)).unwrap_or(false);
            let path = VCA_MUTES[i];
            let (t1, t2, t3) = (t.clone(), t.clone(), t);
            let f = div()
                .id(SharedString::from(format!("vcam-{}", i + 1)))
                .debug_selector(move || format!("vcam-{}", i + 1))
                .h(px(fh))
                .w(px(20.0 * u))
                .rounded(px(1.5 * u))
                .bg(gpui::rgba(0x00000038))
                .cursor_ns_resize()
                .child(ssl::fader(travel, fh, 20.0 * u, u, false))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, ev, w, cx| p.press(t1.clone(), grab, id, ev, w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |p, ev, w, cx| p.press(t2.clone(), grab, id, ev, w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |p, ev, w, cx| p.press(t3.clone(), grab, id, ev, w, cx)),
                );
            let mute = ssl::sbutton(
                SharedString::from(format!("vcamute-{}", i + 1)),
                "CUT",
                muted,
                pal::LED_RED,
                20.0,
                11.0,
                u,
            )
            .debug_selector(move || format!("vcamute-{}", i + 1))
            .on_mouse_down(MouseButton::Right, self.switch_menu(id, path, cx))
            .on_click(cx.listener(move |p, _, _, cx| p.toggle(id, path, muted, cx)));
            div().flex().flex_col().items_center().gap(px(2.0 * u)).child(mute).child(f).child(
                div()
                    .w(px(20.0 * u))
                    .h(px(14.0 * u))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(1.5 * u))
                    .bg(rgb(0xe6e7e2))
                    .text_size(px(8.0 * u))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(pal::INK))
                    .child(format!("{}", i + 1)),
            )
        }));
        let config = div()
            .id("master-config")
            .debug_selector(|| "master-config".into())
            .px(px(4.0 * u))
            .h(px(11.0 * u))
            .flex()
            .items_center()
            .rounded(px(1.5 * u))
            .border_1()
            .border_color(rgb(pal::SHADOW))
            .bg(rgb(0xe0e1dd))
            .text_size(px(6.5 * u))
            .text_color(rgb(pal::INK))
            .cursor_pointer()
            .child(format!("\u{2699} {}", tr("CONFIG")))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |p, _, _, cx| {
                p.select(id, false, cx);
                p.config = if p.config == Some(id) { None } else { Some(id) };
                cx.notify();
            }));
        // the left column: the analyzers at the top, the group faders at the foot
        let left = div()
            .w(px(left_w * u))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .child(analyzers)
            .child(div().flex_1())
            .child(
                div()
                    .w(px(left_w * u))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ssl::section("VCA GROUPS", 120.0, u))
                    .child(config),
            )
            .child(div().h(px(2.0 * u)))
            .child(vca);
        // the right column, the master module: the meters, the compressor, the monitor knob, and at the foot the
        // master fader with the monitoring buttons beside it
        let master_fader = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0 * u))
            .child(div().rounded(px(1.5 * u)).bg(gpui::rgba(0x00000038)).child(self.s_big_fader(ch, false, fh, cx)))
            .child(
                div()
                    .w(px(60.0 * u))
                    .h(px(14.0 * u))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(1.5 * u))
                    .bg(rgb(0xe6e7e2))
                    .text_size(px(7.5 * u))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(pal::INK))
                    .child("MASTER"),
            );
        let right = div()
            .w(px(a_w * u))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0 * u))
            .child(div().flex().gap(px(2.0 * u)).child(vu("L", l)).child(vu("R", r)))
            .child(comp)
            .child(div().flex_1())
            .child(
                div()
                    .w(px(a_w * u))
                    .flex()
                    .items_end()
                    .justify_center()
                    .gap(px(10.0 * u))
                    .child(master_fader)
                    .child(div().flex().flex_col().items_center().gap(px(6.0 * u)).child(monitor_knob).child(matrix)),
            );
        div()
            .id(SharedString::from(format!("strip-{}", id.number)))
            .debug_selector(move || format!("strip-{}", id.number))
            .flex_none()
            .overflow_hidden()
            .w(px(w * u))
            .h_full()
            .p(px(4.0 * u))
            .flex()
            .gap(px(4.0 * u))
            .bg(ssl::panel_bg())
            .border_l_2()
            .border_color(rgb(pal::SHADOW))
            .child(left)
            .child(right)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _: &MouseDownEvent, w, cx| {
                    w.focus(&p.focus, cx);
                    p.select(id, false, cx)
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
}

#[allow(dead_code)]
fn _unused() {
    let _ = view::gain_to_travel;
}
