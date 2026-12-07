//! The dynamics section of a channel whose compressor is not the console's own: the controls of that model, in the
//! space the section has (at most three knobs and the speed as a button). The legends are the models' own; the keys
//! are the same for every model (I-23.4), only what they mean changes.

use gpui::{AnyElement, Context, Div, MouseButton, SharedString, Stateful, prelude::*};
use lm_port::Value;

use super::ssl::{D, caps};
use super::{COMPRESSOR_SPEEDS, Knob, MixingPage, Scale, knob};
use crate::model::{self, ChannelView};
use crate::pages::ssl::{self, Cap, pal};

const fn k(key: &'static str, name: &'static str) -> Knob {
    knob("dynamics", key, "", name, 0, Scale::Lin(0.0, 1.0), 0.0, "")
}
const AMOUNT: Knob = k("compAmount", "Compressor input");
const RATIO: Knob = k("compRatio", "Compressor ratio");
const RELEASE: Knob = knob("dynamics", "compRelease", "", "Compressor release", 0, Scale::Lin(0.0, 1.0), 0.5, "");

/// The knobs a model has, with their legends, and the legend of its speed button (None: no such button)
fn set(model: &str) -> (Vec<(Knob, &'static str)>, &'static str) {
    match model {
        "api2500" => (vec![(AMOUNT, "THRESH"), (RATIO, "RATIO"), (RELEASE, "RELEASE")], "ATTACK"),
        "dbx160" => (vec![(AMOUNT, "THRESHOLD"), (RATIO, "RATIO")], "ATTACK"),
        "urei1176" => (vec![(AMOUNT, "INPUT"), (RATIO, "RATIO"), (RELEASE, "RELEASE")], "ATTACK"),
        "la2a" => (vec![(AMOUNT, "PEAK RED"), (RATIO, "COMP/LIM"), (RELEASE, "RELEASE")], "ATTACK"),
        "fairchild670" => (vec![(AMOUNT, "INPUT"), (RATIO, "THRESHOLD"), (RELEASE, "TIME CST")], "ATTACK"),
        "gates-sta-level" => (vec![(AMOUNT, "INPUT"), (RATIO, "RATIO"), (RELEASE, "RELEASE")], "MODE"),
        "altec436" => (vec![(AMOUNT, "INPUT"), (RATIO, "THRESHOLD"), (RELEASE, "RELEASE")], "ATTACK"),
        "rca-ba6a" => (vec![(AMOUNT, "INPUT"), (RATIO, "RATIO"), (RELEASE, "RELEASE")], "TIME"),
        _ => (vec![(AMOUNT, "INPUT"), (RATIO, "RATIO"), (RELEASE, "RELEASE")], "ATTACK"),
    }
}

pub fn controls(page: &MixingPage, ch: &ChannelView, model: &str, cx: &Context<MixingPage>) -> Vec<AnyElement> {
    set(model)
        .0
        .into_iter()
        .map(|(k, label)| page.s_knob(ch, k, Cap::Solid(caps::DYN), label, D, false, true, cx).into_any_element())
        .collect()
}

/// The speed (attack, mode or time) as a button that goes to the next one on a click
pub fn speed_button(page: &MixingPage, ch: &ChannelView, model: &str, cx: &Context<MixingPage>) -> Stateful<Div> {
    let id = ch.id;
    let now = model::at(&ch.rack, &["dynamics", "compSpeed"]).and_then(Value::as_text).unwrap_or("norm").to_string();
    let label = format!("{} {}", set(model).1, now.to_uppercase());
    ssl::sbutton(SharedString::from(format!("cspeed-{}", id.number)), label, true, pal::LED_AMBER, 34.0, 16.0, page.u)
        .debug_selector(move || format!("cspeed-{}", id.number))
        .on_click(cx.listener(move |p, _, _, cx| p.next_choice(id, "dynamics", "compSpeed", COMPRESSOR_SPEEDS, &now, cx)))
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
}
