//! The lookahead through the compiler (docs/lm-performer-architecture.md 5.5, 5.6.5): an instrument that asks for it
//! is shown the window; a note effect before it takes the window away (its notes are not the items' notes); one that
//! did not ask is untouched

mod common;

use common::*;
use lm_state::Value;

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
