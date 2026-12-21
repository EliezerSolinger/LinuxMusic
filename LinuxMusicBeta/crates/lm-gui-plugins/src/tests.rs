//! One headless test per panel (I-22, "pronto quando"): the panel opens on the fake core with the real plugin's
//! schema, every control is moved by the gestures a user makes (drag, Shift drag, wheel, double click and typing,
//! middle click, the menu, clicks on buttons and LEDs), the parameter or field is checked in the fake core's tree
//! after each, one drag is one undo step, and every control is a valid MIDI mapping target and, for a parameter, an
//! automation lane (I-21).

use std::time::Duration;

use gpui::{
    AppContext, Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px,
};
use lm_plugin::Descriptor;
use lm_port::{CorePort, EditOp, Label, NodeId, PathStep, Ref, Value};
use lm_port_fake::{Config, FakePort, RealPlugin};

use crate::panel::PluginPanel;
use crate::spec::{Bind, Kind, Target};
use crate::widgets::Range;
use crate::{PortHost, panels};

struct Host {
    port: FakePort,
    gestures: crate::Gestures,
    errors: Vec<lm_port::Error>,
}

impl PortHost for Host {
    fn port(&self) -> &dyn CorePort {
        &self.port
    }
    fn port_mut(&mut self) -> &mut dyn CorePort {
        &mut self.port
    }
    fn gestures_and_port(&mut self) -> (&mut dyn CorePort, &mut crate::Gestures) {
        (&mut self.port, &mut self.gestures)
    }
    fn settle(&mut self, outcome: crate::Outcome) {
        if let crate::Outcome::Failed(e) = outcome {
            self.errors.push(e);
        }
    }
    fn import(&mut self, path: std::path::PathBuf) -> lm_port::Pending<lm_port::Resource> {
        self.port.import(path)
    }
}

/// The fake core with the real plugins, and the node of the first `plugin` (an effect the demo lacks is inserted)
fn host(plugins: &[(&Descriptor, bool)], plugin: &str) -> (FakePort, NodeId) {
    let real =
        plugins.iter().map(|(d, instrument)| RealPlugin { schema: d.schema(), instrument: *instrument }).collect();
    let mut port = FakePort::with_plugins(Config { tracks: 6, slow_delay: None, slow_track: usize::MAX }, real)
        .expect("the demo with the real plugins");
    let node = find_plugin(port.root(), plugin).unwrap_or_else(|| insert_effect(&mut port, plugin));
    (port, node)
}

fn find_plugin(root: &Value, plugin: &str) -> Option<NodeId> {
    let mut found = None;
    root.walk(&mut |_, v| {
        if found.is_none() && v.get("plugin").and_then(Value::as_text) == Some(plugin) {
            found = v.get("id").and_then(Value::as_text).and_then(|s| NodeId::parse(s).ok());
        }
    });
    found
}

fn insert_effect(port: &mut FakePort, plugin: &str) -> NodeId {
    let channel = port
        .root()
        .get("mixer")
        .and_then(|m| m.get("channels"))
        .and_then(|c| c.at(0))
        .and_then(|c| c.get("id"))
        .and_then(Value::as_text)
        .and_then(|s| NodeId::parse(s).ok())
        .expect("the demo has channels");
    let node = Value::object([("plugin", Value::text(plugin)), ("state", Value::empty_object())]);
    let op = EditOp::Insert { temp: 1, parent: Ref::Id(channel), list: "inserts".into(), index: 0, node };
    let applied = port.apply(Label::new("test"), vec![op]).ok().expect("the effect is inserted");
    applied.created[0].1
}

struct Opened<'a> {
    host: Entity<Host>,
    panel: Entity<PluginPanel<Host>>,
    cx: &'a mut VisualTestContext,
    node: NodeId,
}

fn open<'a>(cx: &'a mut TestAppContext, plugins: &[(&Descriptor, bool)], plugin: &str) -> Opened<'a> {
    let (port, node) = host(plugins, plugin);
    let host = cx.new(|_| Host { port, gestures: Default::default(), errors: Vec::new() });
    // a unit with no panel of its own opens its rack face (as the rack does)
    let spec = panels::spec(plugin).or_else(|| crate::rack_face(plugin)).expect("the plugin has a panel");
    let h = host.clone();
    let (panel, vcx) = cx.add_window_view(move |_, cx| PluginPanel::new(h, node, spec, cx));
    vcx.run_until_parked();
    Opened { host, panel, cx: vcx, node }
}

fn leak(s: String) -> &'static str {
    lm_port::intern(&s)
}

impl Opened<'_> {
    fn state(&mut self) -> Value {
        let node = self.node;
        self.host.read_with(self.cx, |h, _| h.port.find(node).and_then(|n| n.get("state").cloned()).unwrap_or_default())
    }

    fn param(&mut self, key: &str) -> f64 {
        let key = key.to_owned();
        self.panel.read_with(self.cx, |p, cx| p.param(&key, cx))
    }

    /// The value in the tree itself (not the panel's reading)
    fn stored_param(&mut self, key: &str) -> Option<f64> {
        self.state().get("params").and_then(|p| p.get(key)).and_then(Value::as_real)
    }

    fn field(&mut self, key: &str) -> Value {
        let key = key.to_owned();
        self.panel.read_with(self.cx, |p, cx| p.field(&key, cx))
    }

    fn center(&mut self, id: &'static str) -> Point<Pixels> {
        self.cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is drawn")).center()
    }

    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(20));
        self.cx.run_until_parked();
    }

    fn drag(&mut self, id: &'static str, dy: f32, m: Modifiers) {
        let p = self.center(id);
        self.cx.simulate_mouse_move(p, None, Modifiers::none());
        // Shift at the press would carry the value (F-CTL-006): it is pressed during the drag
        self.cx.simulate_mouse_down(p, MouseButton::Left, Modifiers::none());
        for k in 1..=10 {
            let f = k as f32 / 10.0;
            self.cx.simulate_mouse_move(point(p.x, p.y + px(dy * f)), MouseButton::Left, m);
        }
        self.cx.simulate_mouse_up(point(p.x, p.y + px(dy)), MouseButton::Left, m);
        self.settle();
    }

    fn click(&mut self, id: &'static str, button: MouseButton) {
        let p = self.center(id);
        self.cx.simulate_mouse_move(p, None, Modifiers::none());
        self.cx.simulate_mouse_down(p, button, Modifiers::none());
        self.cx.simulate_mouse_up(p, button, Modifiers::none());
        self.settle();
    }

    fn wheel(&mut self, id: &'static str, up: bool, m: Modifiers) {
        let p = self.center(id);
        self.cx.simulate_mouse_move(p, None, Modifiers::none());
        self.cx.simulate_event(ScrollEvent {
            position: p,
            delta: ScrollDelta::Lines(point(0.0, if up { 1.0 } else { -1.0 })),
            modifiers: m,
            ..Default::default()
        });
        self.settle();
    }

    fn double_click(&mut self, id: &'static str) {
        let p = self.center(id);
        self.cx.simulate_mouse_move(p, None, Modifiers::none());
        self.cx.simulate_mouse_down(p, MouseButton::Left, Modifiers::none());
        self.cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
        self.cx.simulate_event(gpui::MouseDownEvent {
            button: MouseButton::Left,
            position: p,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        self.cx.simulate_event(gpui::MouseUpEvent {
            button: MouseButton::Left,
            position: p,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
        self.settle();
    }

    fn undo(&mut self) {
        self.host.update(self.cx, |h, _| {
            let _ = h.port.undo();
        });
        self.settle();
    }
}

/// Moves every control of a panel with every gesture and checks the tree after each
fn exercise(o: &mut Opened<'_>) {
    let spec = o.panel.read_with(o.cx, |p, _| p.spec());
    let schema = o.host.read_with(o.cx, |h, _| h.port.plugin_schema(spec.plugin)).expect("the schema");
    let b = o.cx.debug_bounds(leak(format!("panel-{}", spec.plugin))).expect("the panel is drawn");
    assert_eq!((b.size.width, b.size.height), (px(spec.size.0), px(spec.size.1)), "the legacy size");

    // the push buttons that reshape a graph must have something to change: every graph starts as a ramp
    for f in &schema.fields {
        if let lm_port::FieldKind::List(inner) = &f.kind
            && matches!(**inner, lm_port::FieldKind::Real { .. })
            && let Some(len) = f.default.as_ref().map(Value::len).filter(|n| *n > 1)
            && spec.controls.iter().any(|c| matches!(&c.kind, Kind::Graph(g) if g.field == f.key))
        {
            let ramp = Value::list((0..len).map(|i| Value::real(i as f64 / len as f64 * 1.8 - 0.9).unwrap()));
            set_field(o, f.key, ramp);
        }
    }
    for (i, c) in spec.controls.iter().enumerate() {
        let id = c.id;
        if let Some(v) = c.view {
            o.panel.update(o.cx, |p, cx| p.set_view(v, cx));
            o.settle();
        }
        if c.is_decoration() {
            // the skin, a dark box or a meter: drawn only, nothing to move
            continue;
        }
        if let Some((p, on)) = c.when {
            set_param(o, p, if on { 1.0 } else { 0.0 });
        }
        if let Some((f, key)) = c.only {
            set_field(o, f, Value::text(key));
        }
        if let Some((f, hidden)) = c.unless
            && let Some(lm_port::FieldKind::Choice(keys)) = schema.find_field(f).map(|x| &x.kind)
            && let Some(other) = keys.iter().find(|k| **k != hidden)
        {
            set_field(o, f, Value::text(*other));
        }
        let view_bind = match &c.kind {
            Kind::Button(b) => Some(b.bind),
            Kind::Toggle(t) => Some(t.bind),
            _ => None,
        };
        if let Some(Bind::Local { .. } | Bind::LocalStep { .. }) = view_bind {
            // a switch of the panel's own state: nothing in the plugin's state moves
            let before = o.state();
            o.click(id, MouseButton::Left);
            assert_eq!(o.state(), before, "{id}: the panel's own switch is not saved in the plugin");
            continue;
        }
        if let Some(Bind::View(n)) = view_bind {
            // a view selector: panel-local, nothing in the plugin's state
            let before = o.state();
            o.click(id, MouseButton::Left);
            assert_eq!(o.panel.read_with(o.cx, |p, _| p.view()), n, "{id}: selects view {n}");
            assert_eq!(o.state(), before, "{id}: the view is not saved in the plugin");
            continue;
        }
        let open_bind = match &c.kind {
            Kind::Button(b) => matches!(b.bind, Bind::Open { .. }),
            Kind::Toggle(t) => matches!(t.bind, Bind::Open { .. }),
            _ => false,
        };
        if open_bind {
            // asks for a file with the system's dialog: not driven here
            continue;
        }
        if let Kind::Readout(_) | Kind::List(_) = &c.kind {
            // a text, or a list the core fills: nothing to move here
            continue;
        }
        let bind = match &c.kind {
            Kind::Button(b) => Some(b.bind),
            Kind::Toggle(t) => Some(t.bind),
            _ => None,
        };
        if let Some(Bind::Press(_)) = bind {
            // a push button changes several things in one step, with no model of its own
            let before = o.state();
            o.click(id, MouseButton::Left);
            if matches!(c.kind, Kind::Button(_)) {
                assert_ne!(o.state(), before, "{id}: the press changes the state");
            }
            if o.state() != before {
                o.undo();
                assert_eq!(o.state(), before, "{id}: in one undo step");
            }
            continue;
        }
        if let Some(Bind::Action { .. }) = bind {
            // runs an action in the core (the analysis of a sample): no field of its own to check here
            o.click(id, MouseButton::Left);
            learn_and_forget(o, i, id);
            continue;
        }
        // the control is a mapping target and the schema has its key (I-21: every control is mappable)
        match c.target() {
            Target::Param(k) => {
                let p = schema.find_param(k).unwrap_or_else(|| panic!("{id}: {k} is a parameter of the schema"));
                assert!(p.automatable, "{id}: {k} is automatable");
            }
            Target::Field(k) => assert!(schema.find_field(k).is_some(), "{id}: {k} is a field of the schema"),
        }
        if let Kind::Graph(_) | Kind::Surface(_) = &c.kind {
            // a graph is drawn, not set to a value: no menu in the legacy, nothing a controller could move
        } else if let Kind::TextEdit(_) = &c.kind {
            // a text has no menu and no number to map
        } else {
            learn_and_forget(o, i, id);
        }

        match &c.kind {
            Kind::Knob(k) if k.choices.is_some() => {
                // a knob over a choice field: dragging up walks the keys, the wheel steps one
                let keys = k.choices.unwrap();
                let key = k.param;
                o.click(id, MouseButton::Middle);
                let def = o.field(key);
                o.drag(id, -400.0, Modifiers::none());
                assert_eq!(o.field(key).as_text(), keys.last().copied(), "{id}: dragged to the last key");
                o.wheel(id, false, Modifiers::none());
                assert_eq!(o.field(key).as_text(), Some(keys[keys.len() - 2]), "{id}: wheel");
                o.click(id, MouseButton::Middle);
                assert_eq!(o.field(key), def, "{id}: middle click resets");
            }
            Kind::Knob(k) if k.real_field => {
                // a knob over a real field: drag (one undo step), the wheel, the middle button, a typed value
                let key = k.param;
                o.click(id, MouseButton::Middle);
                let def = o.field(key);
                let (lo, hi) = match schema.find_field(key).map(|f| &f.kind) {
                    Some(lm_port::FieldKind::Real { min, max }) => (*min, *max),
                    _ => panic!("{id}: {key} is a real field of the schema"),
                };
                set_field(o, key, Value::real(lo + (hi - lo) / 2.0).unwrap());
                let start = o.field(key).as_real().unwrap();
                o.drag(id, 100.0, Modifiers::none());
                let low = o.field(key).as_real().unwrap();
                assert!(low < start && low >= lo, "{id}: dragged down");
                o.undo();
                assert_eq!(o.field(key).as_real(), Some(start), "{id}: one undo step per drag");
                o.drag(id, -50.0, Modifiers::none());
                let high = o.field(key).as_real().unwrap();
                assert!(high > start && high <= hi, "{id}: dragged up");
                o.wheel(id, false, Modifiers::none());
                assert!(o.field(key).as_real().unwrap() < high, "{id}: the wheel steps it");
                o.click(id, MouseButton::Middle);
                assert_eq!(o.field(key), def, "{id}: middle click resets");
                o.double_click(id);
                assert!(o.cx.debug_bounds("value-entry").is_some(), "{id}: the value entry opens");
                for _ in 0..12 {
                    o.cx.simulate_keystrokes("backspace");
                }
                let typed = crate::widgets::qt_number(lo + (hi - lo) * 0.25);
                for ch in typed.chars() {
                    o.cx.simulate_keystrokes(&ch.to_string());
                }
                o.cx.simulate_keystrokes("enter");
                o.settle();
                let got = o.field(key).as_real().unwrap();
                assert!((got - (lo + (hi - lo) * 0.25)).abs() < 0.01 * (hi - lo), "{id}: typed value {got}");
            }
            Kind::Knob(k) if k.int_field => {
                // a knob over an int field: dragging up raises it, the wheel steps it, the middle button resets
                let key = k.param;
                o.click(id, MouseButton::Middle);
                let def = o.field(key);
                // from the middle of its range, so a drag both ways moves it (a default at the minimum cannot go down)
                let (lo, hi) = match schema.find_field(key).map(|f| &f.kind) {
                    Some(lm_port::FieldKind::Int { min, max }) => (*min, *max),
                    _ => panic!("{id}: {key} is an int field of the schema"),
                };
                set_field(o, key, Value::int((lo + hi) / 2));
                let start = o.field(key).as_int().unwrap();
                o.drag(id, 100.0, Modifiers::none());
                let low = o.field(key).as_int().unwrap();
                assert!(low < start, "{id}: dragged down");
                o.drag(id, -50.0, Modifiers::none());
                assert!(o.field(key).as_int().unwrap() > low, "{id}: dragged up");
                o.click(id, MouseButton::Middle);
                assert_eq!(o.field(key), def, "{id}: middle click resets");
            }
            Kind::Knob(k) => {
                let key = k.param;
                let p = schema.find_param(key).unwrap().clone();
                let r = Range { min: p.min, max: p.max, step: k.step, center: k.center.unwrap_or(p.min), log: k.log };
                // from the middle, so a drag both ways moves it
                set_param(o, key, r.fit(r.min + r.span() / 2.0));
                let before = o.param(key);
                // drag up 100 px: 40 % of the range (0.4 % a pixel), one undo step
                let mut left = 0.0;
                let mut expect = before;
                for _ in 0..10 {
                    expect = r.drag(expect, -10.0, false, &mut left);
                }
                assert_ne!(expect, before, "{id}: the drag moves it");
                o.drag(id, -100.0, Modifiers::none());
                assert_eq!(o.stored_param(key), Some(expect), "{id}: drag up");
                let written =
                    o.host.read_with(o.cx, |h, _| h.port.last_param_write().map(|(n, k, v)| (n, k.to_owned(), v)));
                assert_eq!(written, Some((o.node, key.to_owned(), expect as f32)), "{id}: the live write");
                o.undo();
                assert_eq!(o.param(key), before, "{id}: one undo step per drag");
                // Shift: four times slower
                let mut left = 0.0;
                let mut slow = before;
                for _ in 0..10 {
                    slow = r.drag(slow, 4.0, true, &mut left);
                }
                o.drag(id, 40.0, Modifiers::shift());
                assert_eq!(o.param(key), slow, "{id}: Shift drag");
                // the wheel: one notch of 100 the sweep, Shift 10
                let v = o.param(key);
                o.wheel(id, true, Modifiers::none());
                assert_eq!(o.param(key), r.wheel(v, true, 100.0), "{id}: wheel");
                let v = o.param(key);
                o.wheel(id, false, Modifiers::shift());
                assert_eq!(o.param(key), r.wheel(v, false, 10.0), "{id}: Shift wheel");
                // the middle button: the default
                o.click(id, MouseButton::Middle);
                // the tree stores a param as f32: the reset is compared in that precision
                assert_eq!(o.param(key) as f32, p.def as f32, "{id}: middle click resets");
                // double click and type a value
                o.double_click(id);
                assert!(o.cx.debug_bounds("value-entry").is_some(), "{id}: the value entry opens");
                let quarter = r.fit(r.min + r.span() * 0.25);
                let typed = if k.volume { "-6".to_string() } else { crate::widgets::qt_number(quarter) };
                for _ in 0..12 {
                    o.cx.simulate_keystrokes("backspace");
                }
                for ch in typed.chars() {
                    o.cx.simulate_keystrokes(&ch.to_string());
                }
                o.cx.simulate_keystrokes("enter");
                o.settle();
                // the text is what was typed (qt_number rounds the quarter to its digits)
                let want = if k.volume {
                    r.fit(10f64.powf(-6.0 / 20.0) * k.zero_dbfs)
                } else {
                    r.fit(typed.parse::<f64>().expect("a typed number"))
                };
                assert!((o.param(key) - want).abs() < 1e-9, "{id}: typed {typed}: {} vs {want}", o.param(key));
                // the menu: reset
                o.click(id, MouseButton::Right);
                assert!(o.cx.debug_bounds("control-menu").is_some(), "{id}: the menu opens");
                o.click("menu-reset", MouseButton::Left);
                assert_eq!(o.param(key) as f32, p.def as f32, "{id}: menu reset");
                // the menu: add the automation lane, then it offers to remove it
                o.click(id, MouseButton::Right);
                o.click("menu-add-lane", MouseButton::Left);
                o.click(id, MouseButton::Right);
                assert!(o.cx.debug_bounds("menu-remove-lane").is_some(), "{id}: the lane exists");
                o.click("menu-remove-lane", MouseButton::Left);
                if let Some(sync) = k.sync {
                    // the menu has the notes: a note syncs it; moving the knob turns the sync off again
                    o.click(id, MouseButton::Right);
                    o.click("menu-sync-1/4", MouseButton::Left);
                    assert_eq!(o.field(sync).as_text(), Some("1/4"), "{id}: the menu syncs it to a quarter note");
                    o.drag(id, -30.0, Modifiers::none());
                    assert_eq!(o.field(sync).as_text(), Some("off"), "{id}: moving it turns the sync off");
                }
            }
            Kind::Button(b) => check_bind(o, id, b.bind),
            Kind::Led(l) => check_bind(o, id, l.bind),
            Kind::Toggle(t) => check_bind(o, id, t.bind),
            Kind::Graph(g) => {
                // draw a line across the graph: one gesture, one undo step
                let before = o.field(g.field);
                let b = o.cx.debug_bounds(id).expect("the graph is drawn");
                // edge to edge: the cursor is kept inside the graph's 2-pixel border, so the line covers every sample
                let (x0, y0) = (b.origin.x, b.origin.y);
                let (x1, y1) = (b.origin.x + b.size.width - px(1.0), b.origin.y + b.size.height - px(1.0));
                o.cx.simulate_mouse_move(point(x0, y0), None, Modifiers::none());
                o.cx.simulate_mouse_down(point(x0, y0), MouseButton::Left, Modifiers::none());
                for k in 1..=10 {
                    let f = k as f32 / 10.0;
                    o.cx.simulate_mouse_move(
                        point(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f),
                        MouseButton::Left,
                        Modifiers::none(),
                    );
                }
                o.cx.simulate_mouse_up(point(x1, y1), MouseButton::Left, Modifiers::none());
                o.settle();
                let after = o.field(g.field);
                assert_ne!(after, before, "{id}: drawing changes the samples");
                let first = after.at(0).and_then(Value::as_real).unwrap();
                let shown = g.length_param.map_or(g.length, |p| {
                    if schema.find_param(p).is_some() {
                        o.param(p).round() as usize
                    } else {
                        o.field(p).as_int().unwrap_or(g.length as i64) as usize
                    }
                });
                let last = after.at(shown - 1).and_then(Value::as_real).unwrap();
                assert!(first > last, "{id}: the line goes down, {first} to {last}");
                o.undo();
                assert_eq!(o.field(g.field), before, "{id}: one undo step");
            }
            Kind::Combo(cb) => {
                // the list opens under the box; a click on the last choice selects it
                o.click(id, MouseButton::Left);
                assert!(o.cx.debug_bounds("combo-list").is_some(), "{id}: the list opens");
                let last = cb.items.last().unwrap().key;
                o.click(leak(format!("choice-{last}")), MouseButton::Left);
                assert_eq!(o.field(cb.field).as_text(), Some(last), "{id}: selects {last}");
                // the wheel up goes to the previous choice
                o.wheel(id, true, Modifiers::none());
                let prev = cb.items[cb.items.len() - 2].key;
                assert_eq!(o.field(cb.field).as_text(), Some(prev), "{id}: wheel");
                o.click(id, MouseButton::Middle);
                let def = schema.find_field(cb.field).and_then(|f| f.default.clone());
                assert_eq!(Some(o.field(cb.field)), def, "{id}: middle click resets");
            }
            Kind::Lcd(l) => {
                let key = l.param;
                let before = o.param(key);
                o.wheel(id, true, Modifiers::none());
                assert!(o.param(key) > before || before == schema.find_param(key).unwrap().max, "{id}: wheel");
            }
            Kind::Fader(f) => {
                let key = f.param;
                let p = schema.find_param(key).unwrap().clone();
                // from the middle, so both ways move it
                set_param(o, key, if f.linear { p.max / 2.0 } else { (p.min + p.max) / 2.0 });
                let before = o.param(key);
                // a click above the knob moves its center there: one gesture, one undo step
                o.drag(id, -20.0, Modifiers::none());
                assert!(o.param(key) > before, "{id}: dragged up raises it");
                o.undo();
                assert_eq!(o.param(key), before, "{id}: one undo step per drag");
                // the wheel: a dB a notch
                o.wheel(id, true, Modifiers::none());
                assert!(o.param(key) > before, "{id}: wheel up");
                o.click(id, MouseButton::Middle);
                assert_eq!(o.param(key), p.def, "{id}: middle click resets");
            }
            Kind::Slider(sl) => {
                let key = sl.param;
                let p = schema.find_param(key).unwrap().clone();
                // from the middle, so both ways move it; the drag goes to the track's other end
                set_param(o, key, (p.min + p.max) / 2.0);
                let before = o.param(key);
                let dy = (sl.b - sl.a) / 4.0;
                o.drag(id, dy, Modifiers::none());
                assert_ne!(o.param(key), before, "{id}: the drag moves it");
                o.undo();
                assert_eq!(o.param(key), before, "{id}: one undo step per drag");
                o.click(id, MouseButton::Middle);
                assert_eq!(o.param(key), p.def, "{id}: middle click resets");
            }
            Kind::Surface(s) => {
                // a handle is dragged: one gesture, one undo step, a parameter it moves changed
                let handles = o.panel.read_with(o.cx, |p, cx| p.surface_handles(i, cx));
                if let Some(h) = handles.first() {
                    let reads: Vec<(&str, f64)> = s.reads.iter().map(|k| (*k, o.param(k))).collect();
                    let b = o.cx.debug_bounds(id).expect("the surface is drawn");
                    let from = point(b.origin.x + px(h.x), b.origin.y + px(h.y));
                    let to = point(b.origin.x + px(h.x + 12.0), b.origin.y + px(h.y - 12.0));
                    o.cx.simulate_mouse_move(from, None, Modifiers::none());
                    o.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
                    for k in 1..=6 {
                        let f = k as f32 / 6.0;
                        o.cx.simulate_mouse_move(
                            point(from.x + (to.x - from.x) * f, from.y + (to.y - from.y) * f),
                            MouseButton::Left,
                            Modifiers::none(),
                        );
                    }
                    o.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
                    o.settle();
                    let after: Vec<(&str, f64)> = s.reads.iter().map(|k| (*k, o.param(k))).collect();
                    assert_ne!(after, reads, "{id}: dragging a handle moves a parameter");
                    o.undo();
                    let undone: Vec<(&str, f64)> = s.reads.iter().map(|k| (*k, o.param(k))).collect();
                    assert_eq!(undone, reads, "{id}: one undo step");
                }
            }
            Kind::Readout(_) | Kind::List(_) => {}
            Kind::TextEdit(t) => {
                // click it, type: the field of the selected view changes a key at a time, Backspace takes it back
                let field = t.fields[0];
                o.click(id, MouseButton::Left);
                let before = o.field(field);
                o.cx.simulate_keystrokes("1");
                let typed = format!("{}1", before.as_text().unwrap_or(""));
                assert_eq!(o.field(field).as_text(), Some(typed.as_str()), "{id}: typed");
                o.cx.simulate_keystrokes("backspace");
                assert_eq!(o.field(field), before, "{id}: backspace");
            }
        }
    }
}

/// MIDI learn from the control's menu, a controller moves: the project has the mapping to this control; then the
/// menu forgets it
fn learn_and_forget(o: &mut Opened<'_>, i: usize, id: &'static str) {
    o.click(id, MouseButton::Right);
    assert!(o.cx.debug_bounds("menu-midi-learn").is_some(), "{id}: a right click opens the menu with MIDI learn");
    o.click("menu-midi-learn", MouseButton::Left);
    let target = o.panel.read_with(o.cx, |p, _| p.map_target(i));
    o.host.update(o.cx, |h, _| h.port.midi_in("", 0, lm_port::MidiMessage::Cc { number: (i % 120) as u8 }, 64));
    o.settle();
    let learned = o.host.read_with(o.cx, |h, _| {
        h.port.mappings(lm_port::MapScope::Project).into_iter().filter(|m| m.target == target).count()
    });
    assert_eq!(learned, 1, "{id}: MIDI learn maps it");
    o.click(id, MouseButton::Right);
    o.click("menu-midi-forget", MouseButton::Left);
    let left = o.host.read_with(o.cx, |h, _| {
        h.port.mappings(lm_port::MapScope::Project).into_iter().filter(|m| m.target == target).count()
    });
    assert_eq!(left, 0, "{id}: the mapping is removed");
}

fn set_field(o: &mut Opened<'_>, key: &str, v: Value) {
    let op = EditOp::Set { id: Ref::Id(o.node), path: vec![PathStep::key("state"), PathStep::key(key)], value: v };
    o.host.update(o.cx, |h, cx| {
        let _ = h.port.apply(Label::new("test"), vec![op]);
        cx.notify();
    });
    o.settle();
}

fn set_param(o: &mut Opened<'_>, key: &str, v: f64) {
    let node = o.node;
    let op = EditOp::Set {
        id: Ref::Id(node),
        path: vec![PathStep::key("state"), PathStep::key("params"), PathStep::key(key)],
        value: Value::real(v).unwrap(),
    };
    o.host.update(o.cx, |h, cx| {
        let _ = h.port.apply(Label::new("test"), vec![op]);
        cx.notify();
    });
    o.settle();
}

fn check_bind(o: &mut Opened<'_>, id: &'static str, bind: Bind) {
    match bind {
        Bind::Choice { field, key } => {
            o.click(id, MouseButton::Left);
            assert_eq!(o.field(field).as_text(), Some(key), "{id}: selects {key}");
        }
        Bind::Step { param, value } => {
            o.click(id, MouseButton::Left);
            assert_eq!(o.param(param), value, "{id}: selects {value}");
        }
        Bind::Switch { param } => {
            let before = o.param(param);
            o.click(id, MouseButton::Left);
            assert_eq!(o.param(param), 1.0 - before, "{id}: toggles");
            o.click(id, MouseButton::Left);
            assert_eq!(o.param(param), before, "{id}: toggles back");
        }
        Bind::Flag { field } => {
            let before = o.field(field).as_bool() == Some(true);
            o.click(id, MouseButton::Left);
            assert_eq!(o.field(field).as_bool(), Some(!before), "{id}: toggles");
        }
        Bind::Momentary { param } => {
            o.click(id, MouseButton::Left);
            assert_eq!(o.param(param), 0.0, "{id}: back to 0 when released");
        }
        Bind::Local { key, .. } | Bind::LocalStep { key, .. } => {
            // the panel's own switch: no plugin field or parameter moves; the picture's pause is the panel's
            let before = o.panel.read_with(o.cx, |p, _| p.local(key));
            o.click(id, MouseButton::Left);
            assert_ne!(o.panel.read_with(o.cx, |p, _| p.local(key)), before, "{id}: changes {key}");
        }
        Bind::Press(_) | Bind::View(_) | Bind::Open { .. } | Bind::Action { .. } => {}
    }
}

#[gpui::test]
fn tripleoscillator(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_tripleoscillator::DESCRIPTOR, true)], "tripleoscillator");
    exercise(&mut o);
}

#[gpui::test]
fn kicker(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::kicker::DESCRIPTOR, true)], "kicker");
    exercise(&mut o);
}

#[gpui::test]
fn cmtorgan(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::cmt_organ::DESCRIPTOR, true)], "cmtorgan");
    exercise(&mut o);
}

fn effect(cx: &mut TestAppContext, d: &'static Descriptor) {
    let mut o = open(cx, &[(d, false)], d.id);
    exercise(&mut o);
}

#[gpui::test]
fn lb302(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::lb302::DESCRIPTOR, true)], "lb302");
    exercise(&mut o);
}

#[gpui::test]
fn sid(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_sid::DESCRIPTOR, true)], "sid");
    exercise(&mut o);
}

#[gpui::test]
fn organic(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::organic::DESCRIPTOR, true)], "organic");
    exercise(&mut o);
}

#[gpui::test]
fn sfxr(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::sfxr::DESCRIPTOR, true)], "sfxr");
    exercise(&mut o);
}

#[gpui::test]
fn nes(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::nes::DESCRIPTOR, true)], "nes");
    exercise(&mut o);
}

#[gpui::test]
fn freeboy(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_freeboy::DESCRIPTOR, true)], "freeboy");
    exercise(&mut o);
}

#[gpui::test]
fn opulenz(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_opulenz::DESCRIPTOR, true)], "opulenz");
    exercise(&mut o);
}

#[gpui::test]
fn bitcrush(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::bitcrush::DESCRIPTOR);
}

#[gpui::test]
fn bassbooster(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::bass_booster::DESCRIPTOR);
}

#[gpui::test]
fn reverbsc(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::reverb_sc::DESCRIPTOR);
}

#[gpui::test]
fn flanger(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::flanger::DESCRIPTOR);
}

#[gpui::test]
fn amplifier(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::amplifier::DESCRIPTOR);
}

#[gpui::test]
fn stereomatrix(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::stereo_matrix::DESCRIPTOR);
}

#[gpui::test]
fn dualfilter(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::dual_filter::DESCRIPTOR);
}

#[gpui::test]
fn the_value_float_shows_after_700_ms(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_tripleoscillator::DESCRIPTOR, true)], "tripleoscillator");
    let p = o.center("vol1");
    o.cx.simulate_mouse_move(p, None, Modifiers::none());
    o.cx.executor().advance_clock(Duration::from_millis(300));
    o.cx.run_until_parked();
    assert!(o.cx.debug_bounds("value-float").is_none(), "not before 700 ms");
    o.cx.executor().advance_clock(Duration::from_millis(500));
    o.cx.run_until_parked();
    assert!(o.cx.debug_bounds("value-float").is_some(), "after 700 ms");
    o.cx.executor().advance_clock(Duration::from_millis(2100));
    o.cx.run_until_parked();
    assert!(o.cx.debug_bounds("value-float").is_none(), "gone after 2 s");
}

#[gpui::test]
fn shift_drag_carries_a_value_to_another_knob(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_tripleoscillator::DESCRIPTOR, true)], "tripleoscillator");
    set_param(&mut o, "fineL1", 37.0);
    let from = o.center("fineL1");
    let to = o.center("fineR1");
    o.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::shift());
    o.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::shift());
    o.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::shift());
    o.settle();
    assert_eq!(o.param("fineR1"), 37.0);
    assert_eq!(o.param("fineL1"), 37.0);
}

#[gpui::test]
fn midi_binding_asks_the_host(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_tripleoscillator::DESCRIPTOR, true)], "tripleoscillator");
    let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = got.clone();
    let panel = o.panel.clone();
    let _sub =
        o.cx.update(|_, cx| cx.subscribe(&panel, move |_, e: &crate::PanelEvent, _| sink.borrow_mut().push(e.clone())));
    o.click("pan2", MouseButton::Right);
    o.click("menu-midi-binding", MouseButton::Left);
    let node = o.node;
    assert_eq!(
        *got.borrow(),
        vec![crate::PanelEvent::OpenBinding(lm_port::MapTarget::Param {
            node: lm_port::NodeRef::Id(node),
            key: "pan2".into()
        })]
    );
}

#[gpui::test]
fn copy_and_paste_a_value(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_tripleoscillator::DESCRIPTOR, true)], "tripleoscillator");
    set_param(&mut o, "phase1", 90.0);
    o.click("phase1", MouseButton::Right);
    o.click("menu-copy", MouseButton::Left);
    o.click("phase2", MouseButton::Right);
    o.click("menu-paste", MouseButton::Left);
    assert_eq!(o.param("phase2"), 90.0);
}

#[gpui::test]
fn the_panel_follows_the_tree(cx: &mut TestAppContext) {
    // an undo, another client or the automation changes the tree: the panel reads it, it keeps no copy
    let mut o = open(cx, &[(&lm_plugins_tripleoscillator::DESCRIPTOR, true)], "tripleoscillator");
    set_param(&mut o, "coarse3", 7.0);
    assert_eq!(o.param("coarse3"), 7.0);
    o.undo();
    assert_eq!(o.param("coarse3"), -24.0);
}

#[gpui::test]
fn dynamicsprocessor(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::dynamics_processor::DESCRIPTOR);
}

#[gpui::test]
fn waveshaper(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::wave_shaper::DESCRIPTOR);
}

#[gpui::test]
fn lomm(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::lomm::DESCRIPTOR);
}

#[gpui::test]
fn multitapecho(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::multitap_echo::DESCRIPTOR);
}

#[gpui::test]
fn granularpitchshifter(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::granular_pitch_shifter::DESCRIPTOR);
}

#[gpui::test]
fn frequencyshifter(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::frequency_shifter::DESCRIPTOR);
}

#[gpui::test]
fn bitinvader(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::bit_invader::DESCRIPTOR, true)], "bitinvader");
    exercise(&mut o);
}

#[gpui::test]
fn crossovereq(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::crossover_eq::DESCRIPTOR);
}

#[gpui::test]
fn delay(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::delay::DESCRIPTOR);
}

#[gpui::test]
fn la2a(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::la2a::DESCRIPTOR);
}

#[gpui::test]
fn urei1176(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::urei1176::DESCRIPTOR);
}

#[gpui::test]
fn neve33609(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::neve33609::DESCRIPTOR);
}

#[gpui::test]
fn gates_sta_level(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::gates_sta_level::DESCRIPTOR);
}

#[gpui::test]
fn altec436(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::altec436::DESCRIPTOR);
}

#[gpui::test]
fn rca_ba6a(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::rca_ba6a::DESCRIPTOR);
}

#[gpui::test]
fn manley_slam(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::manley_slam::DESCRIPTOR);
}

#[gpui::test]
fn bad_hg2(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::bad_hg2::DESCRIPTOR);
}

#[gpui::test]
fn bad_hg2ms(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::bad_hg2ms::DESCRIPTOR);
}

#[gpui::test]
fn bad_hg2_plugin(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::bad_hg2_plugin::DESCRIPTOR);
}

#[gpui::test]
fn fairchild670(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::fairchild670::DESCRIPTOR);
}

#[gpui::test]
fn dbx160x(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::dbx160x::DESCRIPTOR);
}

#[gpui::test]
fn dbx166xl(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::dbx_xl::xl166::DESCRIPTOR);
}

#[gpui::test]
fn dbx266xl(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::dbx_xl::xl266::DESCRIPTOR);
}

#[gpui::test]
fn pultec_eqp1a(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::pultec_eqp1a::DESCRIPTOR);
}

#[gpui::test]
fn pultec_meq5(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::pultec_meq5::DESCRIPTOR);
}

#[gpui::test]
fn api560(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::api560::DESCRIPTOR);
}

#[gpui::test]
fn api550a(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::api550a::DESCRIPTOR);
}

#[gpui::test]
fn api550b(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::api550b::DESCRIPTOR);
}

#[gpui::test]
fn ssl_bus_comp(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::ssl_bus_comp::DESCRIPTOR);
}

#[gpui::test]
fn api2500(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::api2500::DESCRIPTOR);
}

#[gpui::test]
fn neve1073(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::neve1073::DESCRIPTOR);
}

#[gpui::test]
fn neve1084(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::neve1084::DESCRIPTOR);
}

#[gpui::test]
fn dbx231(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::dbx231::DESCRIPTOR);
}

#[gpui::test]
fn re201(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::re201::DESCRIPTOR);
}

#[gpui::test]
fn pultec_eqh2(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::pultec_eqh2::DESCRIPTOR);
}

#[gpui::test]
fn pultec_hlf3c(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::pultec_hlf3c::DESCRIPTOR);
}

#[gpui::test]
fn emt140(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::emt140::DESCRIPTOR);
}

#[gpui::test]
fn fender6g15(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::fender6g15::DESCRIPTOR);
}

#[gpui::test]
fn memoryman(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::memoryman::DESCRIPTOR);
}

#[gpui::test]
fn vx2000(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::vx2000::DESCRIPTOR);
}

#[gpui::test]
fn mdx1400(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::mdx1400::DESCRIPTOR);
}

#[gpui::test]
fn distressor(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_analog::distressor::DESCRIPTOR);
}

#[gpui::test]
fn oscilloscope(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::oscilloscope::DESCRIPTOR);
}

#[gpui::test]
fn vectorscope(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::vectorscope::DESCRIPTOR);
}

#[gpui::test]
fn spectrumanalyzer(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::spectrum_analyzer::DESCRIPTOR);
}

#[gpui::test]
fn slewdistortion(cx: &mut TestAppContext) {
    effect(cx, &lm_plugins_effects::slew_distortion::DESCRIPTOR);
}

#[gpui::test]
fn sampler(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_sampler::DESCRIPTOR, true)], "sampler");
    exercise(&mut o);
}

#[gpui::test]
fn watsyn(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::watsyn::DESCRIPTOR, true)], "watsyn");
    exercise(&mut o);
}

#[gpui::test]
fn vibed(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::vibed::DESCRIPTOR, true)], "vibed");
    exercise(&mut o);
}

#[gpui::test]
fn monstro(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::monstro::DESCRIPTOR, true)], "monstro");
    exercise(&mut o);
}

#[gpui::test]
fn eq(cx: &mut TestAppContext) {
    let d = &lm_plugins_effects::eq::DESCRIPTOR;
    let mut o = open(cx, &[(d, false)], d.id);
    exercise(&mut o);
    // moving a band's knob, then its fader, turns the band on
    for (id, drag) in [("peak2Freq", -20.0), ("peak2Bw", -20.0), ("peak2Gain", -10.0)] {
        set_param(&mut o, "peak2Active", 0.0);
        o.drag(id, drag, Modifiers::none());
        assert_eq!(o.param("peak2Active"), 1.0, "{id}: moving it turns the band on");
    }
    // the mouse over a handle shows its info box (the surface's hovered handle)
    let curve =
        o.panel.read_with(o.cx, |p, _| p.spec().controls.iter().position(|c| c.id == "curve")).expect("the curve");
    let handles = o.panel.read_with(o.cx, |p, cx| p.surface_handles(curve, cx));
    let b = o.cx.debug_bounds("curve").expect("the curve is drawn");
    let at = point(b.origin.x + px(handles[2].x), b.origin.y + px(handles[2].y));
    o.cx.simulate_mouse_move(at, None, Modifiers::none());
    o.settle();
    assert_eq!(o.panel.read_with(o.cx, |p, _| p.hovered_handle()), Some((curve, 2)), "the hovered handle");
}

#[gpui::test]
fn juicy_limiter(cx: &mut TestAppContext) {
    let d = &lm_plugins_effects::juicy_limiter::DESCRIPTOR;
    let mut o = open(cx, &[(d, false)], d.id);
    exercise(&mut o);
}

/// The limiter's screen pauses with a click on it and resumes with its button: the panel's own switch, not a change of
/// the plugin's state
#[gpui::test]
fn juicy_limiter_screen_pauses(cx: &mut TestAppContext) {
    let d = &lm_plugins_effects::juicy_limiter::DESCRIPTOR;
    let mut o = open(cx, &[(d, false)], d.id);
    let paused = |o: &Opened<'_>| o.panel.read_with(o.cx, |p, _| p.local(crate::spec::PAUSE));
    assert_eq!(paused(&o), None, "the screen runs at first");
    let before = o.state();
    o.click("pause-screen", MouseButton::Left);
    assert_eq!(paused(&o), Some(1.0), "a click on the screen pauses it");
    o.click("pause", MouseButton::Left);
    assert_eq!(paused(&o), Some(0.0), "the pause button resumes it");
    assert_eq!(o.state(), before, "the pause is not saved in the plugin");
}

#[gpui::test]
fn juicy_compressor(cx: &mut TestAppContext) {
    let d = &lm_plugins_effects::juicy_compressor::DESCRIPTOR;
    let mut o = open(cx, &[(d, false)], d.id);
    exercise(&mut o);
}

#[gpui::test]
fn compressor(cx: &mut TestAppContext) {
    let d = &lm_plugins_effects::compressor::DESCRIPTOR;
    let mut o = open(cx, &[(d, false)], d.id);
    exercise(&mut o);
    // the wheel over the bare graph changes its dB range: up lowers it by 3, down raises it, from 3 to 96
    let graph =
        o.panel.read_with(o.cx, |p, _| p.spec().controls.iter().position(|c| c.id == "graph")).expect("the graph");
    let b = o.cx.debug_bounds("graph").expect("the graph is drawn");
    let at = point(b.origin.x + px(8.0), b.origin.y + px(8.0));
    let scroll = |o: &mut Opened<'_>, up: bool| {
        o.cx.simulate_mouse_move(at, None, Modifiers::none());
        o.cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0.0, if up { 1.0 } else { -1.0 })),
            ..Default::default()
        });
        o.settle();
    };
    assert_eq!(o.panel.read_with(o.cx, |p, _| p.surface_zoom(graph)), 36.0, "the range starts at 36 dB");
    scroll(&mut o, true);
    assert_eq!(o.panel.read_with(o.cx, |p, _| p.surface_zoom(graph)), 33.0, "wheel up: 3 dB less");
    scroll(&mut o, false);
    scroll(&mut o, false);
    assert_eq!(o.panel.read_with(o.cx, |p, _| p.surface_zoom(graph)), 39.0, "wheel down: 3 dB more");
}

/// Every Guitarix unit's panel, opened on the real unit's schema and exercised control by control
#[gpui::test]
fn guitarix(cx: &mut TestAppContext) {
    assert_eq!(lm_plugins_guitarix::ALL.len(), crate::panels::guitarix::ids().len(), "a panel for each unit");
    for (_, d) in lm_plugins_guitarix::ALL {
        let mut o = open(cx, &[(d, false)], d.id);
        exercise(&mut o);
    }
}

#[gpui::test]
fn xpressive(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::xpressive::DESCRIPTOR, true)], "xpressive");
    exercise(&mut o);
}

#[gpui::test]
fn ampandir(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_ampandir::DESCRIPTOR, true)], "ampandir");
    exercise(&mut o);
}

#[gpui::test]
fn amplifikation(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_amplifikation::DESCRIPTOR, true)], "amplifikation");
    exercise(&mut o);
}

/// The levers pick their keys by thirds, and the IR button shows only on EXT
#[gpui::test]
fn the_amplifikation_levers_pick_named_keys(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_amplifikation::DESCRIPTOR, true)], "amplifikation");
    assert!(o.cx.debug_bounds("ir").is_none(), "the IR button hides while the cabinet is INT");
    for (id, field, key) in [
        ("channel-lead", "channel", "lead"),
        ("channel-rhythm", "channel", "rhythm"),
        ("cabinet-ext", "cabinet", "ext"),
    ] {
        o.click(id, MouseButton::Left);
        assert_eq!(o.field(field).as_text(), Some(key), "{id}");
    }
    assert!(o.cx.debug_bounds("ir").is_some(), "the IR button shows on EXT");
    o.click("cabinet-off", MouseButton::Left);
    assert!(o.cx.debug_bounds("ir").is_none(), "and hides again");
}

#[gpui::test]
fn slicert(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::slicert::DESCRIPTOR, true)], "slicert");
    exercise(&mut o);
}

fn slices_of(o: &mut Opened<'_>) -> Vec<f64> {
    o.field("slices").items().filter_map(Value::as_real).collect()
}

#[gpui::test]
fn the_slice_points_are_added_moved_and_removed_on_the_wave(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::slicert::DESCRIPTOR, true)], "slicert");
    let ends = Value::list([0.0, 1.0].map(|v| Value::real(v).unwrap()));
    set_field(&mut o, "slices", ends);
    let b = o.cx.debug_bounds("wave").expect("the wave is drawn");
    let at = |f: f32| point(b.origin.x + px(f * 515.0), b.center().y);
    let near = |a: &[f64], want: &[f64]| a.len() == want.len() && a.iter().zip(want).all(|(x, y)| (x - y).abs() < 0.01);
    // a press on an empty place adds a point there
    o.cx.simulate_mouse_move(at(0.5), None, Modifiers::none());
    o.cx.simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    o.cx.simulate_mouse_up(at(0.5), MouseButton::Left, Modifiers::none());
    o.settle();
    assert!(near(&slices_of(&mut o), &[0.0, 0.5, 1.0]), "{:?}", slices_of(&mut o));
    // a drag moves it, one undo step
    o.cx.simulate_mouse_move(at(0.5), None, Modifiers::none());
    o.cx.simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    for k in 1..=5 {
        o.cx.simulate_mouse_move(at(0.5 + 0.05 * k as f32), MouseButton::Left, Modifiers::none());
    }
    o.cx.simulate_mouse_up(at(0.75), MouseButton::Left, Modifiers::none());
    o.settle();
    assert!(near(&slices_of(&mut o), &[0.0, 0.75, 1.0]), "{:?}", slices_of(&mut o));
    o.undo();
    assert!(near(&slices_of(&mut o), &[0.0, 0.5, 1.0]), "one drag is one undo step: {:?}", slices_of(&mut o));
    // a point does not pass its neighbour
    o.cx.simulate_mouse_move(at(0.5), None, Modifiers::none());
    o.cx.simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    o.cx.simulate_mouse_move(at(0.99), MouseButton::Left, Modifiers::none());
    o.cx.simulate_mouse_up(at(0.99), MouseButton::Left, Modifiers::none());
    o.settle();
    let s = slices_of(&mut o);
    assert!(s.len() == 3 && s[1] <= 1.0 && s[1] >= s[0], "{s:?}");
    // the ends stay, and the right button removes a point
    o.cx.simulate_mouse_move(at(0.0), None, Modifiers::none());
    o.cx.simulate_mouse_down(at(0.0), MouseButton::Right, Modifiers::none());
    o.cx.simulate_mouse_up(at(0.0), MouseButton::Right, Modifiers::none());
    o.settle();
    assert_eq!(slices_of(&mut o).len(), 3, "an end is not removed");
    let x = s[1] as f32;
    o.cx.simulate_mouse_move(at(x), None, Modifiers::none());
    o.cx.simulate_mouse_down(at(x), MouseButton::Right, Modifiers::none());
    o.cx.simulate_mouse_up(at(x), MouseButton::Right, Modifiers::none());
    o.settle();
    assert!(near(&slices_of(&mut o), &[0.0, 1.0]), "{:?}", slices_of(&mut o));
}

#[gpui::test]
fn mallets(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_stk::DESCRIPTOR, true)], "mallets");
    exercise(&mut o);
}

/// Baixo LM's face: for every model that sounds its drawing is shown with its own knobs and no others, and a drag on
/// one of them turns it (the parameter moves in the tree, one undo step), so the knobs on the drawing are real controls
#[gpui::test]
fn baixo_lm(cx: &mut TestAppContext) {
    use lm_plugins_modeling::bass::{self, AVAILABLE_MODELS};
    for model in AVAILABLE_MODELS {
        let mut o = open(cx, &[(&bass::DESCRIPTOR, true)], "baixo-lm");
        set_field(&mut o, "model", Value::text(model));
        assert!(o.cx.debug_bounds(leak(format!("panel-{}", bass::ID))).is_some(), "{model}: the face is drawn");
        let knobs = bass::knobs_of(model);
        for param in knobs {
            o.center(leak(format!("baixo-lm-{model}-{param}")));
        }
        // a knob of another model is not drawn
        let other = AVAILABLE_MODELS.iter().find(|m| **m != model).copied().unwrap_or(model);
        for param in bass::knobs_of(other).iter().filter(|p| !knobs.contains(p)) {
            assert!(o.cx.debug_bounds(leak(format!("baixo-lm-{model}-{param}"))).is_none(), "{model}: no {param} knob");
        }
        // a drag down on the volume turns it down (it starts at full, 10)
        let before = o.param("volume");
        o.drag(leak(format!("baixo-lm-{model}-volume")), 40.0, Modifiers::none());
        let after = o.param("volume");
        assert!(after < before, "{model}: a drag down turns the volume down ({before} -> {after})");
        assert_eq!(o.stored_param("volume"), Some(after), "{model}: the tree holds the value");
    }
    // a saved state that asks for a model with no drawing: the Precision sounds, and its knobs are the ones on the face
    let mut o = open(cx, &[(&bass::DESCRIPTOR, true)], "baixo-lm");
    set_field(&mut o, "model", Value::text("upright"));
    o.center(leak(format!("baixo-lm-precision-volume")));
    assert!(o.cx.debug_bounds(leak(format!("baixo-lm-jazz_v-volume"))).is_none(), "upright shows no Jazz V knob");
}

/// A preview note is always released: on the mouse-up anywhere in the window, on a move with no button (the pointer
/// left the window), and when the window loses the focus. The fake core's note is the panel's own record
#[gpui::test]
fn baixo_lm_note_is_released(cx: &mut TestAppContext) {
    use lm_plugins_modeling::bass;
    let mut o = open(cx, &[(&bass::DESCRIPTOR, true)], "baixo-lm");
    // the centre of the stage is on the neck (fret 9, the middle string)
    let at = o.center("baixo-lm-fretboard");
    let far = point(px(40.0), px(600.0));

    // a press plays a note and the release anywhere ends it
    o.cx.simulate_mouse_move(at, None, Modifiers::none());
    o.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    o.settle();
    assert!(o.panel.read_with(o.cx, |p, _| p.held_note()).is_some(), "the press plays a note");
    o.cx.simulate_mouse_up(far, MouseButton::Left, Modifiers::none());
    o.settle();
    assert!(o.panel.read_with(o.cx, |p, _| p.held_note()).is_none(), "the release anywhere ends it");

    // the pointer leaves the window with the button down, and comes back with none: the note ends
    o.cx.simulate_mouse_move(at, None, Modifiers::none());
    o.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    o.settle();
    assert!(o.panel.read_with(o.cx, |p, _| p.held_note()).is_some());
    o.cx.simulate_mouse_move(far, None, Modifiers::none());
    o.settle();
    assert!(o.panel.read_with(o.cx, |p, _| p.held_note()).is_none(), "a move with no button ends it");

    // the window loses the focus while the note sounds: it ends
    o.cx.simulate_mouse_move(at, None, Modifiers::none());
    o.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    o.settle();
    assert!(o.panel.read_with(o.cx, |p, _| p.held_note()).is_some());
    // (the test window must be the active one for the blur to reach it)
    o.cx.update(|window, _| window.activate_window());
    o.settle();
    o.cx.deactivate_window();
    o.settle();
    assert!(o.panel.read_with(o.cx, |p, _| p.held_note()).is_none(), "losing the focus ends it");
}

/// The picture cache against real faces: a face's static controls are drawn once and then hit on every frame
/// (the cache is never smaller than what a frame shows), the working set is measured per face, and a closed
/// panel hands all its pictures back
#[gpui::test]
fn the_picture_cache_holds_the_working_set_of_big_faces(cx: &mut TestAppContext) {
    use lm_plugins_modeling::bass;
    let limiter = &lm_plugins_effects::juicy_limiter::DESCRIPTOR;
    let compressor = &lm_plugins_effects::juicy_compressor::DESCRIPTOR;
    let faces: Vec<(&str, &Descriptor, bool, &str)> = vec![
        ("juicy-limiter", limiter, false, limiter.id),
        ("juicy-compressor", compressor, false, compressor.id),
        ("baixo-lm", &bass::DESCRIPTOR, true, "baixo-lm"),
    ];
    let mut report = Vec::new();
    for (name, d, instrument, id) in faces {
        let mut o = open(cx, &[(d, instrument)], id);
        // frames: a notify and the clock moving, as the panel's own animation does
        for _ in 0..30 {
            let panel = o.panel.clone();
            o.cx.update(|_, cx| panel.update(cx, |_, cx| cx.notify()));
            o.settle();
        }
        let (warm, _) = o.panel.read_with(o.cx, |p, _| p.image_cache_stats());
        for _ in 0..30 {
            let panel = o.panel.clone();
            o.cx.update(|_, cx| panel.update(cx, |_, cx| cx.notify()));
            o.settle();
        }
        let (after, held) = o.panel.read_with(o.cx, |p, _| p.image_cache_stats());
        let (hits, misses) = (after.hits - warm.hits, after.misses - warm.misses);
        let rate = hits as f64 / (hits + misses).max(1) as f64;
        report.push(format!(
            "{name}: working set {:.2} MB, held {:.2} MB, {:.1} % hits over 30 frames ({misses} drawn)",
            after.working_set as f64 / 1_048_576.0,
            held as f64 / 1_048_576.0,
            rate * 100.0
        ));
        assert!(rate >= 0.95, "{name}: {misses} pictures drawn again over 30 frames");
        assert!(held <= crate::image_cache::CEILING, "{name}: holds {held} bytes");
        // closing the panel hands every picture back (its release is what the entity's `on_release` runs)
        let before = o.cx.update(|_, cx| crate::image_cache::orphan_bytes(cx));
        let panel = o.panel.clone();
        o.cx.update(|_, cx| panel.update(cx, |p, cx| p.release_pictures(cx)));
        let after_close = o.cx.update(|_, cx| crate::image_cache::orphan_bytes(cx));
        assert!(after_close >= before + held, "{name}: closing hands {held} bytes to the atlas's drop list");
    }
    eprintln!("working sets:\n{}", report.join("\n"));
}

/// B3: a `Styled` knob turned through its range draws one picture, not one per degree (`LM_KNOB_SPRITE=0` brings the
/// per-degree pictures back; run with `--nocapture` to see the counts)
#[gpui::test]
fn a_styled_knob_turns_without_new_images(cx: &mut TestAppContext) {
    let mut o = open(cx, &[(&lm_plugins_instruments::kicker::DESCRIPTOR, true)], "kicker");
    o.cx.update(|window, _| window.refresh());
    o.settle();
    let before = crate::panel::IMAGES_RASTERIZED.with(|n| n.get());
    let t = std::time::Instant::now();
    for i in 0..=150 {
        set_param(&mut o, "gain", 0.1 + 4.9 * i as f64 / 150.0);
    }
    let made = crate::panel::IMAGES_RASTERIZED.with(|n| n.get()) - before;
    eprintln!("KNOB-SWEEP: 151 values of one knob, {made} images rasterized, {:?}", t.elapsed());
    if std::env::var("LM_KNOB_SPRITE").map_or(true, |v| v != "0") {
        assert!(made <= 2, "{made} images for a turning knob");
    } else {
        assert!(made >= 100, "{made} images");
    }
}
