//! The "Add effect" window (screens/effect_picker.rs): it opens from the rack's button, lists the folders, the search
//! filters across them, adding inserts the effect in the channel in one undo step and closes, "Replace with" keeps the
//! place, and the window goes with its channel. The side browser no longer offers the effects.

use gpui::TestAppContext;
use lm_port::{EditOp, Ref};

use super::*;
use crate::screens::effect_picker::{self, EffectPicker};

fn picker(cx: &mut VisualTestContext) -> Entity<EffectPicker> {
    cx.update(|_, app| effect_picker::current(app)).expect("the window is open").0
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, app| effect_picker::current(app).is_some_and(|(_, h)| h.update(app, |_, _, _| ()).is_ok()))
}

fn add_selected(cx: &mut VisualTestContext) {
    effect_picker::add_selected_in_window(cx);
}

/// A plugin of the fake port that is an effect with no face of its own (its card in the rack has the LED)
const PLAIN: &str = "limiter";

#[gpui::test]
fn the_button_opens_one_window_that_lists_folders_and_filters(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    let ch = some_channel(&ws, cx);
    open_screen(&ws, cx, Screen::Effect, Some(ch));
    assert!(!is_open(cx));
    click(cx, "ef-add");
    assert!(is_open(cx), "the button opens the window");
    let first = picker(cx);
    // one at a time: the button again focuses the same window
    click(cx, "ef-add");
    assert_eq!(picker(cx), first, "the same window");

    let folders = first.read_with(cx, |p, _| p.folder_list());
    assert!(folders.iter().any(|(k, n)| k == "dynamics" && *n >= 2), "a folder for the dynamics: {folders:?}");
    let all = first.read_with(cx, |p, _| p.shown_ids());
    assert_eq!(all.len(), folders.iter().map(|f| f.1).sum::<usize>(), "All holds every folder's units");
    assert!(all.iter().any(|i| i == "compressor") && all.iter().any(|i| i == PLAIN));

    // the pictures are drawn off the main thread, in the order of the cards, and a unit without a face has none
    cx.run_until_parked();
    let ready = cx.update(|_, app| effect_picker::pictures_ready(app));
    assert!(ready.contains("compressor"), "the compressor's faceplate is drawn: {ready:?}");
    assert!(!ready.contains(PLAIN), "a unit without a face has no picture");

    // a folder shows its own units
    first.update(cx, |p, cx| p.choose_folder(Some("dynamics"), cx));
    let dynamics = first.read_with(cx, |p, _| p.shown_ids());
    assert!(dynamics.iter().any(|i| i == "compressor") && dynamics.len() < all.len());

    // the search looks in every folder, ignoring case
    first.update(cx, |p, cx| p.type_in_search("LIMIT", cx));
    assert_eq!(first.read_with(cx, |p, _| p.shown_ids()), vec![PLAIN.to_owned()]);
    first.update(cx, |p, cx| p.type_in_search("zzzz", cx));
    assert!(first.read_with(cx, |p, _| p.shown_ids()).is_empty());
    first.update(cx, |p, cx| p.type_in_search("", cx));
    assert_eq!(first.read_with(cx, |p, _| p.shown_ids()), dynamics, "the folder is back with the empty search");
}

#[gpui::test]
fn the_arrows_walk_the_cards(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    let ch = some_channel(&ws, cx);
    open_screen(&ws, cx, Screen::Effect, Some(ch));
    click(cx, "ef-add");
    let p = picker(cx);
    let ids = p.read_with(cx, |p, _| p.shown_ids());
    assert_eq!(p.read_with(cx, |p, _| p.selected_id()), Some(ids[0].clone()), "the first is selected");
    p.update(cx, |p, cx| p.arrow(1, cx));
    assert_eq!(p.read_with(cx, |p, _| p.selected_id()), Some(ids[1].clone()));
    p.update(cx, |p, cx| p.arrow(3, cx));
    assert_eq!(p.read_with(cx, |p, _| p.selected_id()), Some(ids[4].clone()), "a row down");
    p.update(cx, |p, cx| p.arrow(-100, cx));
    assert_eq!(p.read_with(cx, |p, _| p.selected_id()), Some(ids[0].clone()), "it stops at the first");
}

#[gpui::test]
fn adding_inserts_the_effect_in_one_undo_step_and_closes(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    let ch = some_channel(&ws, cx);
    open_screen(&ws, cx, Screen::Effect, Some(ch));
    let before = channel(&ws, cx, ch).inserts;
    click(cx, "ef-add");
    picker(cx).update(cx, |p, cx| p.choose(PLAIN, cx));
    add_selected(cx);
    let after = channel(&ws, cx, ch).inserts;
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(&*after.last().unwrap().plugin, PLAIN, "at the end of the chain");
    assert!(!is_open(cx), "the window closes on adding");
    undo(cx);
    assert_eq!(channel(&ws, cx, ch).inserts.len(), before.len(), "one undo step");
}

#[gpui::test]
fn replace_keeps_the_place(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    let chs = model::channels(&root(&ws, cx));
    let ch = chs.iter().find(|c| c.inserts.len() >= 2).expect("a channel with two inserts").clone();
    open_screen(&ws, cx, Screen::Effect, Some(ch.id));
    let target = ch.inserts[0].clone();
    let core = core(&ws, cx);
    cx.update(|_, app| effect_picker::open(core, ch.id, Some(target.id), app));
    cx.run_until_parked();
    let p = picker(cx);
    assert_eq!(p.read_with(cx, |p, _| p.replacing()), Some(target.id));
    p.update(cx, |p, cx| p.choose(PLAIN, cx));
    add_selected(cx);
    let after = channel(&ws, cx, ch.id).inserts;
    assert_eq!(after.len(), ch.inserts.len(), "the same number of effects");
    assert_eq!(&*after[0].plugin, PLAIN, "in the same place");
    assert!(after.iter().all(|x| x.id != target.id), "the old one is gone");
    assert_eq!(after[1].id, ch.inserts[1].id, "the others stay");
    undo(cx);
    assert_eq!(channel(&ws, cx, ch.id).inserts[0].id, target.id, "one undo step brings it back");
}

#[gpui::test]
fn the_window_goes_with_its_channel(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    let ch = some_channel(&ws, cx);
    open_screen(&ws, cx, Screen::Effect, Some(ch));
    click(cx, "ef-add");
    assert!(is_open(cx));
    let core = core(&ws, cx);
    core.update(cx, |c, _| {
        let p = c.port_mut().apply(lm_port::Label::new("Remove a channel"), vec![EditOp::Remove { id: Ref::Id(ch) }]);
        let _ = c.settle(p);
    });
    cx.run_until_parked();
    // (the window draws once more to notice it)
    effect_picker::redraw(cx);
    assert!(!is_open(cx), "its channel is gone");
}

#[gpui::test]
fn the_browser_no_longer_lists_the_effects(cx: &mut TestAppContext) {
    let (ws, cx) = open(cx);
    open_screen(&ws, cx, Screen::Browser, None);
    assert!(cx.debug_bounds("br-tab-Instruments").is_some(), "its other pages stay");
    assert!(cx.debug_bounds("br-tab-Samples").is_some());
    assert!(cx.debug_bounds("br-tab-Effects").is_none(), "no Effects page");
}

/// Every effect the real session lists, added through the window to a channel of the Mixing page (which draws the
/// rack with it) and removed again: none may take the program down. (The user's crash: adding a Behringer-style unit.)
#[gpui::test]
fn every_effect_of_the_real_session_can_be_added_and_drawn_in_the_rack(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("every-effect");
    let (ws, cx) = crate::tests_app::open_real(cx, &song);
    show(&ws, cx, Page::Mixing);
    let ch = model::channels(&root(&ws, cx)).first().expect("a channel").id;
    let core = core(&ws, cx);
    select_strip(&ws, cx, ch);
    cx.update(|_, app| effect_picker::open(core.clone(), ch, None, app));
    cx.run_until_parked();
    let ids = picker(cx).read_with(cx, |p, _| p.shown_ids());
    assert!(ids.iter().any(|i| i == "vx2000") && ids.iter().any(|i| i == "mdx1400"), "the analog units are listed: {ids:?}");
    for id in ids {
        eprintln!("adding {id}");
        if !is_open(cx) {
            cx.update(|_, app| effect_picker::open(core.clone(), ch, None, app));
            cx.run_until_parked();
        }
        picker(cx).update(cx, |p, cx| p.choose(&id, cx));
        add_selected(cx);
        settle(cx);
        cx.update(|window, _| window.refresh());
        settle(cx);
        let added = channel(&ws, cx, ch).inserts.last().cloned().unwrap_or_else(|| panic!("{id}: not added"));
        assert_eq!(&*added.plugin, id.as_str());
        core.update(cx, |c, _| {
            let p = c
                .port_mut()
                .apply(lm_port::Label::new("Remove an effect"), vec![EditOp::Remove { id: Ref::Id(added.id) }]);
            let _ = c.settle(p);
        });
        settle(cx);
    }
}
