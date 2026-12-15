//! The instrument and effect explorers list their plugins in local mode and over the network (client and server): the
//! lists come from the core's registry through the port, which in remote mode answers later than the window opens.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use lm_port::CorePort;
use lm_session::{LocalPort, Session, SessionConfig};

use super::remote_flows::{Hosted, open_client, temp, wait_for};
use crate::core::Core;
use crate::model::{self, ChannelKind};
use crate::screens::effect_picker::{self, EffectPicker};

fn picker(cx: &mut VisualTestContext) -> Entity<EffectPicker> {
    wait_for(cx, "the explorer", |cx| cx.update(|_, app| effect_picker::current(app)).is_some());
    cx.update(|_, app| effect_picker::current(app)).expect("open").0
}

/// What the open explorer lists, once the core's answers came
fn listed(cx: &mut VisualTestContext, p: &Entity<EffectPicker>, want: &[&str]) -> Vec<String> {
    wait_for(cx, &format!("the explorer to list {want:?}"), |cx| {
        let ids = p.read_with(cx, |p, _| p.shown_ids());
        want.iter().all(|w| ids.iter().any(|i| i == w))
    });
    p.read_with(cx, |p, _| p.shown_ids())
}

fn check(cx: &mut VisualTestContext, core: &Entity<Core>) {
    cx.update(|_, app| effect_picker::open_new_track(core.clone(), app));
    let p = picker(cx);
    let ids = listed(cx, &p, &["tripleoscillator", "baixo-lm", "zyn"]);
    assert!(ids.len() > 5, "the instrument explorer lists the instruments: {ids:?}");
    // (the folders are the core's own, two levels: they come with its listings, after the plugins)
    let folders = p.read_with(cx, |p, _| p.folder_list());
    assert!(folders.len() >= 2, "the instrument explorer has the core's folders: {folders:?}");

    // the effects explorer (it replaces the open window)
    let root = core.read_with(cx, |c, _| c.port().root().clone());
    let channel = model::channels(&root).iter().find(|c| c.kind != ChannelKind::Master).expect("a channel").id;
    cx.update(|_, app| effect_picker::open(core.clone(), channel, None, app));
    wait_for(cx, "the effect explorer", |cx| {
        cx.update(|_, app| effect_picker::current(app)).is_some_and(|(e, _)| e != p)
    });
    let p = picker(cx);
    let ids = listed(cx, &p, &["compressor"]);
    assert!(ids.len() > 5, "the effect explorer lists the effects: {ids:?}");
}

#[gpui::test]
fn the_instrument_explorer_lists_in_remote_mode(cx: &mut TestAppContext) {
    let root = temp("explorer");
    let host = Hosted::start(&root, &root.join("projects"));
    let (_ws, core, cx) = open_client(cx, &host);
    check(cx, &core);
}

#[gpui::test]
fn the_instrument_explorer_lists_in_local_mode(cx: &mut TestAppContext) {
    let song: PathBuf = super::folder("explorer-local");
    let (ws, cx) = super::open_real(cx, &song);
    let core = ws.read_with(cx, |ws, _| ws.core.clone());
    check(cx, &core);
}

/// The presets of the instrument window (the arrows, the list) come over the network too: the arrow loads the next
/// one as an edit once the core's Presets page has answered
#[gpui::test]
fn the_instrument_presets_load_in_remote_mode(cx: &mut TestAppContext) {
    use lm_port::{EditOp, Label, Ref, Value};

    use crate::screens::Screen;

    let root = temp("presets");
    let host = Hosted::start(&root, &root.join("projects"));
    let (ws, core, cx) = open_client(cx, &host);
    let instrument = Value::object([("plugin", Value::text("tripleoscillator")), ("state", Value::empty_object())]);
    let node = Value::object([("name", Value::text("Triple")), ("instrument", instrument)]);
    let index = core.read_with(cx, |c, _| model::tracks(c.port().root()).len());
    let op = EditOp::Insert { temp: 0, parent: Ref::Id(lm_port::ROOT), list: "tracks".into(), index, node };
    core.update(cx, |c, _| {
        let _ = c.port_mut().apply(Label::new("Add instrument track"), vec![op]);
    });
    wait_for(cx, "the track", |cx| core.read_with(cx, |c, _| !model::tracks(c.port().root()).is_empty()));
    let track = core.read_with(cx, |c, _| model::tracks(c.port().root()).last().expect("the track").id);
    ws.update_in(cx, |ws, window, cx| ws.open(Screen::Instrument, Some(track), window, cx));
    cx.run_until_parked();
    // a preset of the user's own (Save), then the parameter moved, then the arrow: the preset comes back
    let (inst, _) = core
        .read_with(cx, |c, _| model::tracks(c.port().root()).into_iter().find(|t| t.id == track))
        .and_then(|t| t.instrument)
        .expect("the instrument");
    let param =
        core.read_with(cx, |c, _| c.port().plugin_schema("tripleoscillator").expect("a schema").params[0].clone());
    let path =
        |p: &str| vec![lm_port::PathStep::key("state"), lm_port::PathStep::key("params"), lm_port::PathStep::key(p)];
    let value_of = |cx: &mut VisualTestContext| -> Option<f64> {
        core.read_with(cx, |c, _| {
            let t = model::tracks(c.port().root()).into_iter().find(|t| t.id == track)?;
            c.port().find(t.instrument?.0)?.at_path(&path(param.key))?.as_real()
        })
    };
    let click = |cx: &mut VisualTestContext, sel: &'static str| {
        let at = cx.debug_bounds(sel).expect("drawn").center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    };
    click(cx, "iw-save");
    // (the command waits for the core's list of presets, then saves)
    wait_for(cx, "the save", |cx| cx.update(|_, app| crate::screens::instrument::preset_name(inst, app)).is_some());
    cx.run_until_parked();
    let saved = value_of(cx).unwrap_or(param.def);
    let moved = if saved < param.max { param.max } else { param.min };
    let op = EditOp::Set { id: Ref::Id(inst), path: path(param.key), value: Value::real(moved).unwrap() };
    core.update(cx, |c, _| {
        let _ = c.port_mut().apply(Label::new("Move"), vec![op]);
    });
    wait_for(cx, "the move", |cx| value_of(cx) == Some(moved));
    // (the save went to the server: the arrow finds it once the page answers)
    click(cx, "iw-preset-next");
    wait_for(cx, "the preset to load", |cx| (value_of(cx).unwrap_or(param.def) - saved).abs() < 1e-9);
}

/// The audio devices over the network: the list asked of the core comes back to who waited for it (it used to be
/// dropped, and the settings' audio page stayed empty)
#[gpui::test]
fn the_devices_list_comes_over_the_network(cx: &mut TestAppContext) {
    let root = temp("devices");
    let host = Hosted::start(&root, &root.join("projects"));
    let (_ws, core, cx) = open_client(cx, &host);
    let id = match core.update(cx, |c, _| c.devices()) {
        lm_port::Pending::Waiting(id) => id,
        lm_port::Pending::Ready(r) => panic!("a remote core answers later: {:?}", r.map(|d| d.len())),
    };
    let mut answer = None;
    wait_for(cx, "the devices", |cx| {
        answer = core.update(cx, |c, _| c.take_devices(id));
        answer.is_some()
    });
    assert!(answer.unwrap().is_ok(), "the server lists its devices");
    assert_eq!(core.update(cx, |c, _| c.waiting_requests()), 0, "nothing stays waiting");
}

/// The value laws of the parameters over the network (the automation lanes draw and edit with them): a plugin's
/// parameter is linear over its schema's range, a channel's fader the gain law, the pan its own
#[gpui::test]
fn the_parameter_laws_are_known_in_remote_mode(cx: &mut TestAppContext) {
    use lm_port::{EditOp, Label, RangeScale, Ref, Value};

    let root = temp("laws");
    let host = Hosted::start(&root, &root.join("projects"));
    let (_ws, core, cx) = open_client(cx, &host);
    let instrument = Value::object([("plugin", Value::text("tripleoscillator")), ("state", Value::empty_object())]);
    let node = Value::object([("name", Value::text("Triple")), ("instrument", instrument)]);
    let op = EditOp::Insert { temp: 0, parent: Ref::Id(lm_port::ROOT), list: "tracks".into(), index: 0, node };
    core.update(cx, |c, _| {
        let _ = c.port_mut().apply(Label::new("Add instrument track"), vec![op]);
    });
    wait_for(cx, "the track", |cx| core.read_with(cx, |c, _| !model::tracks(c.port().root()).is_empty()));
    let (inst, channel, spec) = core.read_with(cx, |c, _| {
        let t = model::tracks(c.port().root()).into_iter().next().unwrap();
        let spec = c.port().plugin_schema("tripleoscillator").unwrap().params[0].clone();
        let ch = model::channels(c.port().root()).into_iter().find(|ch| ch.kind == ChannelKind::Master).unwrap();
        (t.instrument.unwrap().0, ch.id, spec)
    });
    core.read_with(cx, |c, _| {
        let p = c.port();
        let r = p.param_range(inst, spec.key).expect("a plugin's parameter has a law");
        assert!((f64::from(r.min) - spec.min).abs() < 1e-3 && (f64::from(r.max) - spec.max).abs() < 1e-3);
        let v = p.param_range(channel, "volume").expect("the fader's law");
        assert_eq!(v.scale, RangeScale::Gain);
        let pan = p.param_range(channel, "pan").expect("the pan's law");
        assert_eq!((pan.min, pan.max), (-1.0, 1.0));
    });
}
