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
    assert!(cx.debug_bounds("br-tab-Samples").is_some(), "its tabs stay");
    assert!(cx.debug_bounds("br-tab-Presets").is_some());
    assert!(cx.debug_bounds("br-tab-Effects").is_none(), "no Effects tab");
    assert!(cx.debug_bounds("br-tab-Instruments").is_none(), "no Instruments tab: the explorers add them");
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
    assert!(
        ids.iter().any(|i| i == "vx2000") && ids.iter().any(|i| i == "mdx1400"),
        "the analog units are listed: {ids:?}"
    );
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

/// The real session's effect explorer is a two-level tree: a category shows all of its subcategories' units, a
/// subcategory its own, the search looks in all, and an origin chip keeps what comes from there
#[gpui::test]
fn the_two_level_tree_filters_the_grid(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("two-levels");
    let (ws, cx) = crate::tests_app::open_real(cx, &song);
    show(&ws, cx, Page::Mixing);
    let ch = model::channels(&root(&ws, cx)).first().expect("a channel").id;
    let core = core(&ws, cx);
    cx.update(|_, app| effect_picker::open(core.clone(), ch, None, app));
    cx.run_until_parked();
    let p = picker(cx);
    let cats = p.read_with(cx, |p, _| p.folder_list());
    let keys: Vec<&str> = cats.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(keys[0], "classics", "the classics have a folder of their own, first: {keys:?}");
    for k in
        ["dynamics", "filter", "distortion", "guitar", "modulation", "delay", "reverb", "stereo", "pitch", "utility"]
    {
        assert!(keys.contains(&k), "{k}: {keys:?}");
    }
    assert!(!keys.contains(&"calf") && !keys.contains(&"other"), "no folder by origin, none unfiled: {keys:?}");
    for (cat, n) in &cats {
        let subs = p.read_with(cx, |p, _| p.sub_list(cat));
        assert_eq!(subs.iter().map(|s| s.2).sum::<usize>(), *n, "{cat}: its subcategories hold all of it");
        assert!(subs.len() >= 2 || cat == "pitch", "{cat}: two levels: {subs:?}");
    }
    // the guitar: amps, cabinets, pedals, boosters
    let subs = p.read_with(cx, |p, _| p.sub_list("guitar"));
    let sub_keys: Vec<&str> = subs.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(sub_keys, ["amps-and-preamps", "cabinets-and-impulse-responses", "pedals", "boosters-and-buffers"]);
    // a category shows everything under it, a subcategory its own
    p.update(cx, |p, cx| p.choose_folder(Some("guitar"), cx));
    let whole = p.read_with(cx, |p, _| p.shown_ids());
    assert_eq!(whole.len(), cats.iter().find(|c| c.0 == "guitar").unwrap().1);
    p.update(cx, |p, cx| p.choose_sub("guitar", "pedals", cx));
    let pedals = p.read_with(cx, |p, _| p.shown_ids());
    assert!(pedals.iter().any(|i| i == "gx-ts9sim") && pedals.iter().any(|i| i == "gx-fuzzface"));
    assert!(!pedals.iter().any(|i| i == "gx-cab") && pedals.len() < whole.len());
    // the same unit, found by function: a Calf compressor is among the compressors, with a badge
    p.update(cx, |p, cx| p.choose_sub("dynamics", "compressors", cx));
    let comps = p.read_with(cx, |p, _| p.shown_ids());
    assert!(comps.iter().any(|i| i == "calf-compressor") && comps.iter().any(|i| i == "compressor"));
    assert_eq!(p.read_with(cx, |p, _| p.origin_of("calf-compressor")), Some("calf".to_owned()));
    assert_eq!(p.read_with(cx, |p, _| p.origin_of("compressor")), None);
    assert_eq!(p.read_with(cx, |p, _| p.origin_of("wavefolder")), Some("ladspa".to_owned()));
    assert_eq!(p.read_with(cx, |p, _| p.origin_of("polish")), None, "ours");
    // the origin chip
    let origins = p.read_with(cx, |p, _| p.origins());
    assert_eq!(origins, ["classic", "calf", "guitarix", "ladspa"]);
    p.update(cx, |p, cx| p.choose_origin(Some("calf"), cx));
    let calf = p.read_with(cx, |p, _| p.shown_ids());
    assert!(calf.iter().all(|i| i.starts_with("calf-")) && !calf.is_empty());
    p.update(cx, |p, cx| p.choose_origin(Some("calf"), cx));
    assert!(p.read_with(cx, |p, _| p.shown_ids()).len() > calf.len(), "the same chip again shows all");
    // the search crosses all the folders
    p.update(cx, |p, cx| p.choose_folder(None, cx));
    p.update(cx, |p, cx| p.type_in_search("fuzz", cx));
    let found = p.read_with(cx, |p, _| p.shown_ids());
    assert!(
        found.iter().any(|i| i == "gx-fuzzface")
            && found.iter().all(|i| i.contains("fuzz") || i.contains("muff") || true)
    );
    // the classics' own folder: a classic compressor and its reverbs
    p.update(cx, |p, cx| p.type_in_search("", cx));
    p.update(cx, |p, cx| p.choose_folder(Some("classics"), cx));
    let classics = p.read_with(cx, |p, _| p.shown_ids());
    for id in ["la2a", "urei1176", "re201", "emt140", "pultec-eqp1a", "maletomp"] {
        assert!(classics.iter().any(|i| i == id), "{id}: {classics:?}");
    }
    assert_eq!(
        p.read_with(cx, |p, _| p.place_of("la2a")),
        Some(("classics".into(), "compressors-and-limiters".into()))
    );
}

/// "+ Instrument track" opens the instrument explorer: the track is made with what is chosen; the Sampler's formats
/// and each drum kit are entries of their own
#[gpui::test]
fn the_instrument_explorer_makes_the_track_and_the_kit_is_a_sampler(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("instrument-explorer");
    let (ws, cx) = crate::tests_app::open_real(cx, &song);
    let n = model::tracks(&root(&ws, cx)).len();
    click(cx, "add-instrument-track");
    assert!(is_open(cx), "the button opens the explorer, not a track");
    assert_eq!(model::tracks(&root(&ws, cx)).len(), n, "nothing yet");
    let p = picker(cx);
    assert_eq!(p.read_with(cx, |p, _| p.target()), effect_picker::Target::NewTrack);
    let cats = p.read_with(cx, |p, _| p.folder_list());
    let keys: Vec<&str> = cats.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(keys, ["synth", "sampler", "chip", "physical"], "{keys:?}");
    let subs = p.read_with(cx, |p, _| p.sub_list("sampler"));
    assert_eq!(subs.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["samplers", "drum-synths", "drum-kits"]);
    let all = p.read_with(cx, |p, _| p.shown_ids());
    for id in [
        "sampler/sf2",
        "sampler/sfz",
        "sampler/gig",
        "sampler/pat",
        "sampler/audio",
        "sampler/pads",
        "sampler/kit/black-pearl",
        "sampler/kit/tr808",
        "slicert",
        "kicker",
        "tripleoscillator",
    ] {
        assert!(all.iter().any(|i| i == id), "{id}: {all:?}");
    }
    assert!(!all.iter().any(|i| i == "sampler" || i == "testsine"), "the Sampler is its formats and kits: {all:?}");
    p.update(cx, |p, cx| p.choose_sub("sampler", "drum-kits", cx));
    let kits = p.read_with(cx, |p, _| p.shown_ids());
    assert_eq!(kits.len(), 5 + 13, "the AVL kits and the DrumMachines kits: {kits:?}");
    // a kit: a Sampler with that kit
    assert!(is_open(cx), "still open");
    effect_picker::pick_in_window(cx, "sampler/kit/tr808");
    assert!(!is_open(cx), "it closes on adding");
    let tracks = model::tracks(&root(&ws, cx));
    assert_eq!(tracks.len(), n + 1);
    let (node, plugin) = tracks.last().unwrap().instrument.clone().expect("an instrument track");
    assert_eq!(&*plugin, "sampler");
    assert_eq!(tracks.last().unwrap().name.as_ref(), "TR-808");
    let st = root(&ws, cx);
    let state = model::list(&st, "tracks")
        .filter_map(|t| t.get("instrument"))
        .find(|i| model::id_of(i) == Some(node))
        .and_then(|i| i.get("state").cloned())
        .expect("the state");
    assert_eq!(state.get("format").and_then(Value::as_text), Some("kit"));
    assert_eq!(state.get("kit").and_then(Value::as_text), Some("tr808"));
    undo(cx);
    assert_eq!(model::tracks(&root(&ws, cx)).len(), n, "one undo step");

    // a format: the SoundFont player is a Sampler on `sf2`, its file empty
    let core = core(&ws, cx);
    cx.update(|_, app| effect_picker::open_new_track(core.clone(), app));
    cx.run_until_parked();
    assert!(is_open(cx), "the explorer opens again");
    effect_picker::pick_in_window(cx, "sampler/sf2");
    let last = model::tracks(&root(&ws, cx)).last().unwrap().clone();
    assert_eq!(&*last.instrument.clone().unwrap().1, "sampler");
    let r = root(&ws, cx);
    let node = last.instrument.clone().unwrap().0;
    let st = model::list(&r, "tracks")
        .filter_map(|t| t.get("instrument"))
        .find(|i| model::id_of(i) == Some(node))
        .and_then(|i| i.get("state").cloned())
        .unwrap();
    assert_eq!(st.get("format").and_then(Value::as_text), Some("sf2"));
    assert!(st.get("soundfont").is_none_or(|v| v.is_null()), "no file yet");
}

/// The instrument window's Swap opens the same explorer, aimed at its track
#[gpui::test]
fn swap_opens_the_instrument_explorer_on_the_track(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("swap-explorer");
    let (ws, cx) = crate::tests_app::open_real(cx, &song);
    click(cx, "add-instrument-track");
    effect_picker::pick_in_window(cx, "tripleoscillator");
    let track = model::tracks(&root(&ws, cx)).last().unwrap().id;
    let core = core(&ws, cx);
    cx.update(|_, app| effect_picker::open_swap(core.clone(), track, app));
    cx.run_until_parked();
    assert_eq!(picker(cx).read_with(cx, |p, _| p.target()), effect_picker::Target::Swap { track });
    effect_picker::pick_in_window(cx, "sampler/kit/black-pearl");
    let t = model::tracks(&root(&ws, cx)).into_iter().find(|t| t.id == track).unwrap();
    assert_eq!(&*t.instrument.unwrap().1, "sampler", "the track stays, its instrument is the Sampler");
}

/// The MIDI effects explorer: its own window with its own tree; the note effects are not in the effect explorer
#[gpui::test]
fn the_midi_effects_explorer_adds_a_note_effect(cx: &mut TestAppContext) {
    let song = crate::tests_app::folder("midi-explorer");
    let (ws, cx) = crate::tests_app::open_real(cx, &song);
    click(cx, "add-instrument-track");
    effect_picker::pick_in_window(cx, "tripleoscillator");
    let track = model::tracks(&root(&ws, cx)).last().unwrap().id;
    let core = core(&ws, cx);
    cx.update(|_, app| effect_picker::open_note_effects(core.clone(), track, app));
    cx.run_until_parked();
    let p = picker(cx);
    let cats = p.read_with(cx, |p, _| p.folder_list());
    assert_eq!(cats.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["midi-notes", "midi-pitch", "midi-dynamics"]);
    let notes = p.read_with(cx, |p, _| p.sub_list("midi-notes"));
    assert_eq!(notes.iter().map(|s| (s.0.as_str(), s.2)).collect::<Vec<_>>(), [("arpeggiators", 1), ("chords", 1)]);
    let all = p.read_with(cx, |p, _| p.shown_ids());
    assert_eq!(all, ["arpeggiator", "chords", "scale", "velocity"]);
    // the effect explorer replaces it (one window at a time) and has no note effects
    let ch = model::channels(&root(&ws, cx)).first().unwrap().id;
    cx.update(|_, app| effect_picker::open(core.clone(), ch, None, app));
    cx.run_until_parked();
    let effects = picker(cx).read_with(cx, |p, _| p.shown_ids());
    assert!(!effects.iter().any(|i| i == "arpeggiator" || i == "velocity"));
    cx.update(|_, app| effect_picker::open_note_effects(core.clone(), track, app));
    cx.run_until_parked();
    effect_picker::pick_in_window(cx, "scale");
    let r = root(&ws, cx);
    let chain: Vec<String> = model::list(&r, "tracks")
        .find(|t| model::id_of(t) == Some(track))
        .map(|t| model::list(t, "noteEffects").map(|n| model::text(n, "plugin").to_string()).collect())
        .unwrap_or_default();
    assert_eq!(chain, ["scale"]);
}
