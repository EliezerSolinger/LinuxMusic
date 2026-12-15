//! The transport as a piece of gear (design 03, redone 09/12 to match the desk): the remote of lit keys, ONE display
//! window of dark glass with the position (its format chosen in one click), a smaller clock, the state, the tempo
//! (drag = one gesture, wheel = 1 BPM, double click to type, right click for the menu), the signature and lit
//! annunciators (punch, pre-roll, count-in, metronome, automation mode, transposition (P-37), the dropouts when
//! there are some), then the CPU and output LED meters and the monitor key. It is the workspace's, over both pages.
//! Everything through the port: the song's fields as `EditOp`s on the root, the transport as actions.

use gpui::{AnyElement, Context, IntoElement, MouseButton, MouseDownEvent, ScrollEvent, Window, div, prelude::*, px};
use gpui_component::input::{Input, InputEvent, InputState};
use lm_gui_plugins::Gesture;
use lm_port::{EditOp, HostTime, Label, Position, ROOT, Value};

use super::gear::{
    Glyph, chip, glass_legend, glass_rule, led_meter, seg_text, tip_text, transport_key, window_frame, word_key,
};
use super::ssl::{pal, panel_bg};
use crate::keymap;
use crate::model;
use crate::screens::piano_roll::kit::{MenuItem, popup, tip};
use crate::ui::{tr, trf};
use crate::view;
use crate::workspace::Workspace;

/// The transposition annunciator's lamp
const TRANSPOSE_LED: u32 = 0x6cb4ff;

/// The big display's formats (design 03, item 5)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DisplayFormat {
    #[default]
    Bars,
    Time,
    Samples,
    Timecode,
}

impl DisplayFormat {
    pub fn next(self) -> Self {
        match self {
            DisplayFormat::Bars => DisplayFormat::Time,
            DisplayFormat::Time => DisplayFormat::Samples,
            DisplayFormat::Samples => DisplayFormat::Timecode,
            DisplayFormat::Timecode => DisplayFormat::Bars,
        }
    }
}

/// The tempo's drag gesture
pub struct TempoDrag {
    pub start_y: f32,
    pub start_bpm: f64,
    pub gesture: Gesture,
}

fn bpm_text(bpm: f64) -> Value {
    Value::text(format!("{:.2}", bpm.clamp(20.0, 400.0)).trim_end_matches('0').trim_end_matches('.').to_string())
}

fn first_bpm(root: &Value) -> f64 {
    model::list(root, "tempoMap")
        .next()
        .and_then(|p| p.get("bpm"))
        .and_then(Value::as_text)
        .and_then(|t| t.parse().ok())
        .unwrap_or(120.0)
}

/// The first tempo point's bpm, as an edit of the root (the map's first point)
fn tempo_op(bpm: f64) -> EditOp {
    EditOp::Set {
        id: lm_port::Ref::Id(ROOT),
        path: vec![lm_port::PathStep::key("tempoMap"), lm_port::PathStep::Index(0), lm_port::PathStep::key("bpm")],
        value: bpm_text(bpm),
    }
}

pub fn set_song(ws: &mut Workspace, path: &[&str], v: Value, cx: &mut Context<Workspace>) {
    let op = EditOp::set(ROOT, path, v);
    ws.core.update(cx, |core, _| {
        core.report(|pt| pt.apply(Label::new("Transport"), vec![op]));
    });
    cx.notify();
}

pub fn toggle_loop(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let on = model::song(ws.core.read(cx).port().root()).loop_on;
    set_song(ws, &["transport", "loop", "on"], Value::bool(!on), cx);
}

/// The next value of the bars chips (pre-roll, count-in): off, 1, 2, 4 bars, off again
fn next_bars(now: impl Into<i64>) -> i64 {
    match now.into() {
        0 => 1,
        1 => 2,
        2..=3 => 4,
        _ => 0,
    }
}

pub fn toggle_metronome(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let on = model::song(ws.core.read(cx).port().root()).metronome;
    set_song(ws, &["transport", "metronome", "on"], Value::bool(!on), cx);
}

pub fn toggle_punch(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let on = model::song(ws.core.read(cx).port().root()).punch_on;
    set_song(ws, &["transport", "punch", "on"], Value::bool(!on), cx);
}

/// Arms (or disarms) the selected track, as REAPER's Ctrl+Alt+R: with no track selected, nothing happens
pub fn arm_selected(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let target = {
        let root = ws.core.read(cx).port().root();
        let selected = ws.composition.read(cx).selected_track(root);
        selected.and_then(|id| model::tracks(root).into_iter().find(|t| t.id == id)).map(|t| (t.id, t.armed))
    };
    let Some((id, armed)) = target else { return };
    let op = EditOp::set(id, &["armed"], Value::bool(!armed));
    ws.core.update(cx, |core, _| {
        core.report(|pt| pt.apply(Label::new("Arm"), vec![op]));
    });
    cx.notify();
}

/// Stopped: count-in and record; playing: punch in, and again to punch out (F-REC-006); with nothing armed, the
/// selected item's track is armed (F-REC-021)
pub fn record(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let track = {
        let root = ws.core.read(cx).port().root();
        ws.composition.read(cx).selected_track(root)
    };
    let param = track.map_or(Value::NULL, |t| Value::text(t.to_string()));
    ws.core.update(cx, |core, _| {
        core.report(|pt| pt.run_action("transport.record".into(), param));
    });
    cx.notify();
}

/// Tap Tempo (F-JAN-023): the tempo from the taps, written to the tempo map's first point
pub fn tap_tempo(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let now = ws.tap_clock.elapsed().as_secs_f64();
    if let Some(bpm) = ws.tap.tap(now) {
        let bpm = (bpm * 100.0).round() / 100.0;
        ws.core.update(cx, |core, _| {
            core.report(|pt| pt.apply(Label::new("Tempo"), vec![tempo_op(bpm)]));
        });
    }
    cx.notify();
}

/// The signature's numerator and denominator, as the first point of the tempo map has them
pub fn set_signature(ws: &mut Workspace, numerator: i64, denominator: i64, cx: &mut Context<Workspace>) {
    let (n, d) = clamp_signature(numerator, denominator);
    let op = EditOp::Set {
        id: lm_port::Ref::Id(ROOT),
        path: vec![lm_port::PathStep::key("tempoMap"), lm_port::PathStep::Index(0), lm_port::PathStep::key("timeSig")],
        value: Value::list([Value::int(n), Value::int(d)]),
    };
    ws.core.update(cx, |core, _| {
        core.report(|pt| pt.apply(Label::new("Time signature"), vec![op]));
    });
    cx.notify();
}

/// A valid signature: 1 to 32 beats of a power of two from 1 to 32
pub fn clamp_signature(numerator: i64, denominator: i64) -> (i64, i64) {
    let d = [1, 2, 4, 8, 16, 32].into_iter().min_by_key(|p| (p - denominator).abs()).unwrap_or(4);
    (numerator.clamp(1, 32), d)
}

/// The next denominator up or down the powers of two
pub fn step_denominator(d: i64, up: bool) -> i64 {
    if up { (d * 2).min(32) } else { (d / 2).max(1) }
}

/// Mutes or unmutes the master channel (F-JAN-049, F-MIX-015)
pub fn toggle_master_mute(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let master =
        model::channels(ws.core.read(cx).port().root()).into_iter().find(|c| c.kind == model::ChannelKind::Master);
    let Some(m) = master else { return };
    let op = EditOp::set(m.id, &["mute"], Value::bool(!m.mute));
    ws.core.update(cx, |core, _| {
        core.report(|pt| pt.apply(Label::new("Mute"), vec![op]));
    });
    cx.notify();
}

/// The tempo, as a number written by the user or a step: one undo step
pub fn set_bpm(ws: &mut Workspace, bpm: f64, cx: &mut Context<Workspace>) {
    let bpm = (bpm.clamp(20.0, 400.0) * 100.0).round() / 100.0;
    ws.core.update(cx, |core, _| {
        core.report(|pt| pt.apply(Label::new("Tempo"), vec![tempo_op(bpm)]));
    });
    cx.notify();
}

/// The tempo as the user types it: a number, with a comma or a point for the decimals
pub fn parse_bpm(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|b| b.is_finite())
}

/// Double click on the tempo: a text field in its place, Enter applies, losing the focus cancels
pub fn type_tempo(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let bpm = first_bpm(ws.core.read(cx).port().root());
    let input = cx.new(|cx| InputState::new(window, cx).default_value(format!("{bpm}")));
    input.update(cx, |i, cx| i.focus(window, cx));
    let sub = cx.subscribe(&input, |ws, st, ev: &InputEvent, cx| match ev {
        InputEvent::PressEnter { .. } => {
            let text = st.read(cx).value().to_string();
            if let Some(b) = parse_bpm(&text) {
                set_bpm(ws, b, cx);
            }
            ws.tempo_input = None;
            cx.notify();
        }
        InputEvent::Blur => {
            ws.tempo_input = None;
            cx.notify();
        }
        _ => {}
    });
    ws.tempo_input = Some((input, sub));
    cx.notify();
}

pub fn begin_tempo(ws: &mut Workspace, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Workspace>) {
    if ev.click_count == 2 {
        type_tempo(ws, window, cx);
        return;
    }
    let start_bpm = first_bpm(ws.core.read(cx).port().root());
    let gesture = ws.core.update(cx, |core, _| core.begin_gesture(Label::new("Tempo")));
    ws.tempo_drag = Some(TempoDrag { start_y: ev.position.y.as_f32(), start_bpm, gesture });
}

pub fn drag_tempo(ws: &mut Workspace, y: f32, fine: bool, cx: &mut Context<Workspace>) {
    let Some(d) = &ws.tempo_drag else { return };
    let bpm = ((d.start_bpm - (y - d.start_y) as f64 * if fine { 0.05 } else { 0.5 }) * 100.0).round() / 100.0;
    ws.core.update(cx, |core, _| core.gesture_apply(ws.tempo_drag.as_ref().unwrap().gesture, vec![tempo_op(bpm)]));
    cx.notify();
}

pub fn end_tempo(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if let Some(d) = ws.tempo_drag.take() {
        ws.core.update(cx, |core, _| core.gesture_commit(d.gesture));
        cx.notify();
    }
}

/// The state's word in the display and the color of its glass: stopped, paused, playing, recording, count-in
fn state_of(
    position: Position,
    tele_pre_roll: bool,
    tele_counting_in: bool,
    paused: bool,
) -> (&'static str, u32, Option<u32>) {
    if tele_pre_roll {
        ("Pre-roll", pal::LED_AMBER, Some(pal::LED_AMBER))
    } else if tele_counting_in {
        ("Count-in", pal::LED_AMBER, Some(pal::LED_AMBER))
    } else if position.recording {
        ("Recording", pal::LED_RED, Some(pal::LED_RED))
    } else if position.playing {
        ("Playing", pal::LED_GREEN, Some(pal::LED_GREEN))
    } else if paused {
        ("Paused", pal::LED_GREEN, None)
    } else {
        ("Stopped", pal::LED_GREEN, None)
    }
}

/// The transport as a piece of gear (09/12): the remote with its lit keys, one display window with the position, the
/// time, the tempo, the signature and the lit annunciators, the two LED meters and the monitor key
pub fn render(ws: &Workspace, position: Position, cx: &Context<Workspace>) -> impl IntoElement {
    let port = ws.core.read(cx).port();
    let root = port.root();
    let tele = port.telemetry();
    let map = model::tempo_map(root);
    let song = model::song(root);
    let rate = model::sample_rate(root);
    let samples = position.at(HostTime::now());
    let tick = map.tick_at(samples as i64);
    let format = |f: DisplayFormat| match f {
        DisplayFormat::Bars => view::format_bbt(&map, tick),
        DisplayFormat::Time => view::format_clock(samples, rate),
        DisplayFormat::Samples => format!("{:>10}", samples.max(0.0) as i64),
        DisplayFormat::Timecode => view::format_timecode(samples, rate),
    };
    let format_name = |f: DisplayFormat| match f {
        DisplayFormat::Bars => tr("Bars"),
        DisplayFormat::Time => tr("Time"),
        DisplayFormat::Samples => tr("Samples"),
        DisplayFormat::Timecode => tr("Timecode"),
    };
    // Stopped where it was left (the stop behaviour "stay"): paused
    let paused = !position.playing
        && !position.recording
        && samples > 0.0
        && port.preferences().get("interface").and_then(|i| i.get("stopBehavior")).and_then(Value::as_text)
            == Some("stay");
    let (word, digits, edge) = state_of(position, tele.pre_roll, tele.counting_in, paused);
    let bpm = first_bpm(root);
    let sig = map.time_signature_at(tick);
    let other = if ws.display_format == DisplayFormat::Bars { DisplayFormat::Time } else { DisplayFormat::Bars };
    let master = model::channels(root).into_iter().find(|c| c.kind == model::ChannelKind::Master);
    let master_muted = master.as_ref().is_some_and(|m| m.mute);
    let out_level = master.as_ref().map_or(0.0, |m| ws.core.read(cx).meter(m.id));
    let (sig_n, sig_d) = (sig.numerator() as i64, sig.denominator() as i64);
    let sig_open = ws.sig_editor;
    let (loop_on, punch_on, metro, count_in, pre_roll, transpose) =
        (song.loop_on, song.punch_on, song.metronome, song.count_in, song.pre_roll, song.transpose);
    let auto =
        model::at(root, &["transport", "automationMode"]).and_then(Value::as_text).unwrap_or("lanes").to_string();
    let (auto_word, auto_help, auto_led) = match auto.as_str() {
        "off" => ("Off", "Auto: Off", pal::LED_AMBER),
        "read" => ("Read", "Auto: Read", pal::LED_GREEN),
        "touch" => ("Touch", "Auto: Touch", pal::LED_AMBER),
        "latch" => ("Latch", "Auto: Latch", pal::LED_AMBER),
        "write" => ("Write", "Auto: Write", pal::LED_RED),
        _ => ("Lanes", "Auto: Lanes", pal::LED_GREEN),
    };
    let rearm = !tele.hand_won.is_empty();
    let me = cx.entity().downgrade();
    let amber = pal::LED_AMBER;
    let run = |id: &'static str, param: Value| {
        cx.listener(move |ws, _: &gpui::ClickEvent, _, cx| {
            let param = param.clone();
            ws.core.update(cx, |core, _| {
                core.report(|pt| pt.run_action(id.into(), param));
            });
            cx.notify();
        })
    };

    // the remote
    let remote = div()
        .flex()
        .flex_row()
        .gap(px(3.))
        .child(
            transport_key("rew", Glyph::Rewind, None)
                .debug_selector(|| "rew".into())
                .tooltip(tip("Rewind"))
                .on_click(run("transport.locate", Value::int(0))),
        )
        .child(
            transport_key("stop", Glyph::Stop, None)
                .debug_selector(|| "stop".into())
                .tooltip(tip("Stop"))
                .on_click(run("transport.stop", Value::NULL)),
        )
        .child(
            transport_key("play", Glyph::Play, (position.playing && !position.recording).then_some(pal::GREEN))
                .debug_selector(|| "play".into())
                .tooltip(tip("Play"))
                .on_click(run("transport.play", Value::NULL)),
        )
        .child(
            transport_key("rec", Glyph::Record, position.recording.then_some(pal::RED))
                .debug_selector(|| "rec".into())
                .tooltip(tip("Record"))
                .on_click(cx.listener(|ws, _, _, cx| record(ws, cx))),
        )
        .child(
            transport_key("loop", Glyph::Loop, loop_on.then_some(pal::ORANGE))
                .debug_selector(|| "loop".into())
                .tooltip(tip("Loop"))
                .on_click(cx.listener(|ws, _, _, cx| toggle_loop(ws, cx))),
        );

    // the position, big: a click changes its format
    let position_col = div()
        .id("lcd")
        .debug_selector(|| "lcd".into())
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(1.))
        .cursor_pointer()
        .tooltip(tip("Position: click to change the format"))
        .child(seg_text(&format(ws.display_format), 22.0, digits))
        .child(
            div()
                .flex()
                .justify_between()
                .child(glass_legend(format_name(ws.display_format).to_uppercase(), digits))
                .child(glass_legend(tr(word).to_uppercase(), digits)),
        )
        .on_click(cx.listener(|ws, _, _, cx| {
            ws.display_format = ws.display_format.next();
            cx.notify();
        }));
    let time_col = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(2.))
        .child(seg_text(&format(other), 13.0, digits))
        .child(glass_legend(format_name(other).to_uppercase(), digits));

    // the tempo: drag it, wheel, double click to type, right click for the menu
    let tempo_value = match &ws.tempo_input {
        Some((input, _)) => div()
            .w(px(84.))
            .debug_selector(|| "tempo-input".into())
            .child(crate::ui::text_entry(Input::new(input)))
            .into_any_element(),
        None => div()
            .id("tempo")
            .debug_selector(|| "tempo".into())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.))
            .cursor_ns_resize()
            .tooltip(tip("Tempo: drag or wheel; double click to type; right click for more"))
            .child(seg_text(&format!("{bpm:.2}"), 16.0, if ws.tempo_drag.is_some() { 0xffffff } else { amber }))
            .child(glass_legend(tr("Tempo").to_uppercase(), amber))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|ws, ev: &MouseDownEvent, window, cx| begin_tempo(ws, ev, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|ws, ev: &MouseDownEvent, _, cx| {
                    ws.tempo_menu = if ws.tempo_menu.is_some() { None } else { Some(ev.position) };
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(|ws, ev: &ScrollEvent, _, cx| {
                let d = ev.delta.pixel_delta(px(16.0)).y.as_f32();
                let coarse = keymap::wheel("Transport", "transport.tempo_wheel_coarse", &ev.modifiers);
                let step = if coarse { 10.0 } else { 1.0 };
                let bpm = first_bpm(ws.core.read(cx).port().root()) + d.signum() as f64 * step;
                set_bpm(ws, bpm, cx);
            }))
            .into_any_element(),
    };
    let tap = word_key("tap", tr("Tap").to_uppercase(), ws.tap.count() > 0, amber, 28.0, 16.0)
        .debug_selector(|| "tap".into())
        .tooltip(tip("Tap Tempo"))
        .on_click(cx.listener(|ws, _, _, cx| tap_tempo(ws, cx)));

    // the signature: its value, or in its place the steppers of the numerator and the denominator
    let step_key = |id: &'static str, label: &'static str| {
        word_key(id, label, false, amber, 13.0, 11.0).debug_selector(move || id.to_string())
    };
    let signature = if sig_open {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(
                                step_key("sig-n-", "-")
                                    .on_click(cx.listener(move |ws, _, _, cx| set_signature(ws, sig_n - 1, sig_d, cx))),
                            )
                            .child(div().w(px(16.)).child(seg_text(&sig_n.to_string(), 10.0, amber)))
                            .child(
                                step_key("sig-n+", "+")
                                    .on_click(cx.listener(move |ws, _, _, cx| set_signature(ws, sig_n + 1, sig_d, cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(step_key("sig-d-", "-").on_click(cx.listener(move |ws, _, _, cx| {
                                set_signature(ws, sig_n, step_denominator(sig_d, false), cx)
                            })))
                            .child(div().w(px(16.)).child(seg_text(&sig_d.to_string(), 10.0, amber)))
                            .child(step_key("sig-d+", "+").on_click(cx.listener(move |ws, _, _, cx| {
                                set_signature(ws, sig_n, step_denominator(sig_d, true), cx)
                            }))),
                    ),
            )
            .child(word_key("sig", "OK", true, amber, 20.0, 16.0).debug_selector(|| "sig".into()).on_click(
                cx.listener(|ws, _, _, cx| {
                    ws.sig_editor = false;
                    cx.notify();
                }),
            ))
            .into_any_element()
    } else {
        div()
            .id("sig")
            .debug_selector(|| "sig".into())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.))
            .cursor_pointer()
            .tooltip(tip("Time signature"))
            .child(seg_text(&format!("{sig_n}/{sig_d}"), 16.0, amber))
            .child(glass_legend(tr("Sig").to_uppercase(), amber))
            .on_click(cx.listener(|ws, _, _, cx| {
                ws.sig_editor = true;
                cx.notify();
            }))
            .into_any_element()
    };

    // the annunciators: each lit while its state is on, each one a click away from changing
    let mut chips: Vec<AnyElement> = vec![
        chip("punch", tr("Punch").to_uppercase(), None, punch_on, pal::LED_RED)
            .debug_selector(|| "punch".into())
            .tooltip(tip("Punch"))
            .on_click(
                cx.listener(move |ws, _, _, cx| {
                    set_song(ws, &["transport", "punch", "on"], Value::bool(!punch_on), cx)
                }),
            )
            .into_any_element(),
        chip("preroll", tr("Pre-roll").to_uppercase(), Some(pre_roll.to_string()), pre_roll > 0, amber)
            .debug_selector(|| "preroll".into())
            .tooltip(tip_text(trf("Pre-roll {0}", &[&pre_roll])))
            .on_click(cx.listener(move |ws, _, _, cx| {
                set_song(ws, &["transport", "preRoll", "bars"], Value::int(next_bars(pre_roll)), cx)
            }))
            .into_any_element(),
        chip("countin", tr("Count-in").to_uppercase(), Some(count_in.to_string()), count_in > 0, amber)
            .debug_selector(|| "countin".into())
            .tooltip(tip_text(trf("Count-in {0}", &[&count_in])))
            .on_click(cx.listener(move |ws, _, _, cx| {
                set_song(ws, &["transport", "metronome", "countIn"], Value::int(next_bars(count_in)), cx)
            }))
            .into_any_element(),
        chip("metro", tr("Metro").to_uppercase(), None, metro, pal::LED_GREEN)
            .debug_selector(|| "metro".into())
            .tooltip(tip("Metronome"))
            .on_click(
                cx.listener(move |ws, _, _, cx| {
                    set_song(ws, &["transport", "metronome", "on"], Value::bool(!metro), cx)
                }),
            )
            .into_any_element(),
        // the global automation button (I-21.5): "Lanes" lets each lane use its own mode
        chip("automation", tr("Auto").to_uppercase(), Some(tr(auto_word).to_uppercase()), auto != "lanes", auto_led)
            .debug_selector(|| "automation-mode".into())
            .tooltip(tip(auto_help))
            .on_click(cx.listener({
                let now = auto.clone();
                move |ws, _, _, cx| {
                    let next = match now.as_str() {
                        "lanes" => "off",
                        "off" => "read",
                        "read" => "touch",
                        "touch" => "latch",
                        "latch" => "write",
                        _ => "lanes",
                    };
                    set_song(ws, &["transport", "automationMode"], Value::text(next), cx)
                }
            }))
            .into_any_element(),
        // the global transposition (P-37): click up, Alt+click down, double click back to 0
        chip("transpose", tr("Transp").to_uppercase(), Some(format!("{transpose:+}")), transpose != 0, TRANSPOSE_LED)
            .debug_selector(|| "transpose".into())
            .tooltip(tip_text(trf("Transpose {0}", &[&format!("{transpose:+}")])))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, ev: &MouseDownEvent, _, cx| {
                    let reset = keymap::fires(
                        "Transport",
                        "transport.transpose_reset",
                        ev.button,
                        ev.click_count,
                        &ev.modifiers,
                    );
                    let v = if reset {
                        0
                    } else if keymap::holds("Transport", "transport.transpose_down", &ev.modifiers) {
                        transpose - 1
                    } else {
                        transpose + 1
                    };
                    set_song(ws, &["transport", "transpose"], Value::int(v.clamp(-12, 12)), cx);
                }),
            )
            .into_any_element(),
    ];
    // the hand won somewhere: re-arm every lane back to its curve
    if rearm {
        chips.push(
            chip("rearm", tr("Re-arm").to_uppercase(), None, true, amber)
                .debug_selector(|| "rearm-all".into())
                .on_click(cx.listener(|ws, _, _, cx| {
                    ws.core.update(cx, |core, _| {
                        core.report(|pt| pt.run_action("automation.rearm".into(), Value::empty_object()));
                    });
                    cx.notify();
                }))
                .into_any_element(),
        );
    }
    // the dropouts show only when there were some
    if tele.xruns > 0 {
        chips.push(
            chip("xruns", "XRUNS", Some(tele.xruns.to_string()), true, pal::LED_RED)
                .debug_selector(|| "xruns".into())
                .tooltip(tip_text(trf("xruns {0}", &[&tele.xruns])))
                .into_any_element(),
        );
    }
    let columns = if chips.len() > 6 { 4 } else { 3 };
    let annunciators = div().flex().flex_row().flex_wrap().w(px(70. * columns as f32)).gap_y(px(2.)).children(chips);

    let display = window_frame(
        edge,
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .child(position_col)
            .child(time_col)
            .child(glass_rule())
            .child(div().flex().items_center().gap(px(6.)).child(tempo_value).child(tap))
            .child(glass_rule())
            .child(signature)
            .child(glass_rule())
            .child(annunciators),
    );

    let meters = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(led_meter("cpu", tr("CPU"), "CPU load", tele.load))
        .child(led_meter("out", tr("OUT"), "Output level", out_level))
        .child(
            transport_key(
                "master-mute",
                if master_muted { Glyph::SpeakerOff } else { Glyph::Speaker },
                master_muted.then_some(pal::RED),
            )
            .debug_selector(|| "master-mute".into())
            .tooltip(tip("Mute the master"))
            .on_click(cx.listener(|ws, _, _, cx| toggle_master_mute(ws, cx))),
        );

    div()
        .h(px(view::TRANSPORT_H))
        .flex()
        .flex_row()
        .items_center()
        .px(px(12.))
        .bg(panel_bg())
        .child(remote)
        .child(div().flex_1())
        .child(display)
        .child(div().flex_1())
        .child(meters)
        .children(ws.tempo_menu.map(|at| {
            let (e1, e2) = (me.clone(), me);
            popup(
                "tempo-menu",
                at,
                vec![
                    MenuItem::new(tr("Type the tempo"), false),
                    MenuItem::new("120", false),
                    MenuItem::new(tr("Tap Tempo"), false),
                ],
                move |i, window, cx| {
                    let _ = e1.update(cx, |ws, cx| {
                        ws.tempo_menu = None;
                        match i {
                            0 => type_tempo(ws, window, cx),
                            1 => set_bpm(ws, 120.0, cx),
                            _ => tap_tempo(ws, cx),
                        }
                        cx.notify();
                    });
                },
                move |_, cx| {
                    let _ = e2.update(cx, |ws, cx| {
                        ws.tempo_menu = None;
                        cx.notify();
                    });
                },
            )
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_is_kept_valid() {
        assert_eq!(clamp_signature(0, 4), (1, 4));
        assert_eq!(clamp_signature(40, 4), (32, 4));
        assert_eq!(clamp_signature(7, 7), (7, 8));
        assert_eq!(clamp_signature(3, 100), (3, 32));
    }

    #[test]
    fn the_denominator_steps_along_the_powers_of_two() {
        assert_eq!(step_denominator(4, true), 8);
        assert_eq!(step_denominator(4, false), 2);
        assert_eq!(step_denominator(32, true), 32);
        assert_eq!(step_denominator(1, false), 1);
    }
}
