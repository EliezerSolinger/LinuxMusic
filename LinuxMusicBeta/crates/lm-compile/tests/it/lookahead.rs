//! The lookahead through the compiler (docs/lm-performer-architecture.md 5.5, 5.6.5): an instrument that asks for it
//! is shown the window; a note effect before it takes the window away (its notes are not the items' notes); one that
//! did not ask is untouched

use crate::common;

use std::any::Any;

use common::*;
use lm_base::Result;
use lm_doc::{Document, Port, Ports};
use lm_plugin::{BuildContext, Descriptor, PluginKind, Registry, TestHints, Velocity};
use lm_render::{LookaheadSpec, ProcessContext, Processor};
use lm_state::{FieldSpec, NodeId, NodeSchema, Value};

/// Plays a track with `instrument` and one MIDI item of four notes; `effects` are note effects, bypassed or not.
/// Gives, over the blocks rendered: (blocks that had a window, notes seen ahead at most, note-ons, origins)
fn run(instrument: &str, effects: &[bool]) -> (usize, usize, usize, usize) {
    let plugins = plugins();
    let mut doc = new_doc(&plugins);
    let t = add_track(&mut doc, Some(plugin(instrument, Value::empty_object())));
    let it = add_item(&mut doc, t, "midi", 0, 3840);
    edit(&mut doc, |e| {
        for k in 0..4 {
            e.add_note(it, note(60 + k, i64::from(k) * 480, 240, 0.8))?;
        }
        for (i, bypass) in effects.iter().enumerate() {
            let fx = e.insert(t, "noteEffects", i, plugin("nfx", Value::object([("mode", Value::int(0))])))?;
            if *bypass {
                e.set(fx, &[k("bypass")], Value::bool(true))?;
            }
        }
        Ok(())
    });
    let mut h = Harness::new(&plugins);
    h.settle(doc.root());
    LOOKED.lock().unwrap().clear();
    h.play();
    h.render(2 * 48_000 / BLOCK);
    let seen = std::mem::take(&mut *LOOKED.lock().unwrap());
    (
        seen.iter().filter(|s| s.0).count(),
        seen.iter().map(|s| s.1).max().unwrap_or(0),
        seen.iter().map(|s| s.2).sum(),
        seen.iter().map(|s| s.3).sum(),
    )
}

// The probe's record is shared: one test, in order
#[test]
fn the_compiler_gives_the_window_to_an_instrument_that_asked_unless_a_note_effect_comes_before_it() {
    // Asked, nothing before it: a window in every block, the four notes ahead, every note-on with its origin
    let (windows, ahead, ons, origins) = run("looker", &[]);
    assert!(windows > 100, "{windows}");
    assert_eq!(ahead, 4);
    assert_eq!((ons, origins), (4, 4));

    // A note effect before it: no window, and the note-ons have no origin (they still play)
    let (windows, ahead, ons, origins) = run("looker", &[false]);
    assert_eq!((windows, ahead, origins), (0, 0, 0));
    assert_eq!(ons, 4);

    // A bypassed effect is not in the chain: the window is back
    let (windows, ahead, ons, origins) = run("looker", &[true]);
    assert!(windows > 100);
    assert_eq!((ahead, ons, origins), (4, 4, 4));

    // An instrument that did not ask: nothing, and nothing to pay (the probe never sees a window)
    let (windows, _, _, origins) = run("dc", &[]);
    assert_eq!((windows, origins), (0, 0));
}

// ---------------------------------------------------------------------------------------------------------------
// A swap to a processor with another spec (audit 5): the program takes the spec of the processor that is installed,
// so a processor that stops asking gets no window, and one that asks for less gets less

/// What each switch was shown while the transport played: (its own `ahead` ms, the ahead window's note count or
/// `None` for no window). A processor that is being replaced goes on in its tail, with no window: its records are
/// told apart by their `ahead` ms
static SWITCHED: std::sync::Mutex<Vec<(u32, Option<usize>)>> = std::sync::Mutex::new(Vec::new());

/// An instrument whose lookahead is its state's: `ahead` ms (0: it does not ask). Its build reads the state, so a
/// change of `ahead` is a new processor the compiler swaps in
struct Switch {
    ahead_ms: u32,
}

impl Processor for Switch {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        if cx.transport.playing {
            let window = cx.upcoming.map(|u| u.ahead.len());
            SWITCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((self.ahead_ms, window));
        }
    }

    fn lookahead(&self) -> Option<LookaheadSpec> {
        (self.ahead_ms > 0).then_some(LookaheadSpec {
            ahead_ms: self.ahead_ms,
            behind_ms: 0,
            max_notes: 512,
            max_midi: 8,
        })
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn switch_build(state: &Value, _: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let ahead_ms = state.get("ahead").and_then(Value::as_int).unwrap_or(0).clamp(0, 4_000) as u32;
    Ok(Box::new(Switch { ahead_ms }))
}

fn switch_schemas() -> Vec<NodeSchema> {
    vec![NodeSchema::new("plugin:switch", 1).field(FieldSpec::int("ahead", 0, 4_000, 0))]
}

fn switch_ports(_: &Value) -> Ports {
    Ports { outputs: vec![Port::new("main", 2)], sidechains: vec![] }
}

static SWITCH: Descriptor = Descriptor {
    id: "switch",
    name: "test.switch",
    kind: PluginKind::Instrument,
    schemas: switch_schemas,
    ports: switch_ports,
    velocity: Velocity::Ignored,
    display: None,
    build: switch_build,
    tests: TestHints::new(),
};

fn switch_plugin(ahead_ms: i64) -> Value {
    plugin("switch", Value::object([("ahead", Value::int(ahead_ms))]))
}

fn set_ahead(doc: &mut Document, track: NodeId, ahead_ms: i64) {
    edit(doc, |e| {
        e.set(track, &[k("instrument"), k("state"), k("ahead")], Value::int(ahead_ms))?;
        Ok(())
    });
}

/// Renders `blocks` and returns what the processor with `ahead` ms was shown
fn shown(h: &mut Harness, ahead: u32, blocks: usize) -> Vec<Option<usize>> {
    SWITCHED.lock().unwrap().clear();
    h.render(blocks);
    let all = std::mem::take(&mut *SWITCHED.lock().unwrap());
    all.into_iter().filter(|(a, _)| *a == ahead).map(|(_, w)| w).collect()
}

#[test]
fn a_swap_to_a_processor_with_another_spec_runs_with_that_spec() {
    let plugins = Registry::new(&[&DC, &SWITCH]).expect("registry");
    let mut doc = new_doc(&plugins);
    let t = add_track(&mut doc, Some(switch_plugin(1_500)));
    // 200 notes 120 ticks apart (3000 samples): the item runs for about 12 s, the phases below for 2 s each
    let it = add_item(&mut doc, t, "midi", 0, 30_000);
    edit(&mut doc, |e| {
        for k in 0..200i64 {
            e.add_note(it, note(60 + k % 12, k * 120, 120, 0.8))?;
        }
        Ok(())
    });
    let mut h = Harness::new(&plugins);
    h.settle(doc.root());
    h.play();
    let two_seconds = 2 * 48_000 / BLOCK;

    // Asks for 1.5 s (24 notes at this spacing): windows of that many notes
    let long = shown(&mut h, 1_500, two_seconds);
    let most = long.iter().flatten().copied().max().unwrap_or(0);
    assert!(!long.is_empty() && long.iter().all(|w| w.is_some()), "{long:?}");
    assert!(most >= 20, "1.5 s holds {most} notes");

    // Stops asking: the new processor gets no window at all, and nothing of the old spec comes back
    set_ahead(&mut doc, t, 0);
    h.settle(doc.root());
    let none = shown(&mut h, 0, two_seconds);
    assert!(!none.is_empty() && none.iter().all(|w| w.is_none()), "a processor that stops asking: {none:?}");

    // Asks again for 300 ms (about 4 notes): windows of that size, not the 1.5 s one
    set_ahead(&mut doc, t, 300);
    h.settle(doc.root());
    let short = shown(&mut h, 300, two_seconds);
    assert!(!short.is_empty() && short.iter().all(|w| w.is_some()), "{short:?}");
    let short = short.iter().flatten().copied().max().unwrap_or(0);
    assert!((3..=5).contains(&short), "300 ms holds {short} notes");
}
