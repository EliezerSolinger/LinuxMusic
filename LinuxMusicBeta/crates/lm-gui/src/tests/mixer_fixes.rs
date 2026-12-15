//! The mixer's visual fixes from the audit (docs/mixagem-auditoria.md), in the running window: a return has its own
//! heading and no sends, an empty rack has its add button, the faders print their level in dB, and a long channel
//! name is readable in full by its tooltip (checked in the shots).

use super::*;

/// A return draws no sends (its heading is "RETURN"); a mix channel draws its four
#[gpui::test]
fn returns_have_their_own_heading_and_no_sends(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let chs = model::channels(&root(&ws, cx));
    let ret = chs.iter().find(|c| c.kind == ChannelKind::Return).expect("the demo project has a return").id;
    let mix = chs.iter().find(|c| c.kind == ChannelKind::Normal).expect("a mix channel").id;
    assert!(drawn(cx, &format!("fx-{}-1", mix.number)), "a mix channel shows its sends");
    assert!(!drawn(cx, &format!("fx-{}-1", ret.number)), "a return shows no send rows");
    assert!(!drawn(cx, &format!("sendpre-{}-1", ret.number)), "a return shows no PRE buttons");
}

/// Each channel's fader prints its level in dB (the readout is drawn beside the VCA button, or alone on the master)
#[gpui::test]
fn faders_print_their_level_in_db(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let id = some_channel(&ws, cx);
    assert!(drawn(cx, &format!("fader-db-{}", id.number)), "the channel's fader has its dB readout");
}

/// An empty rack has the add button in its own area, besides the footer's
#[gpui::test]
fn an_empty_rack_has_its_add_button(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    show(&ws, cx, Page::Mixing);
    let empty = model::channels(&root(&ws, cx))
        .into_iter()
        .find(|c| c.kind == ChannelKind::Normal && c.inserts.is_empty())
        .expect("a channel without inserts");
    select_strip(&ws, cx, empty.id);
    assert!(drawn(cx, "ef-add-empty"), "the empty rack has its add button");
    assert!(drawn(cx, "ef-add"), "the footer's add button stays");
}
