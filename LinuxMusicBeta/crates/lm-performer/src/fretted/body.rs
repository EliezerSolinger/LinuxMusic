//! The execution seam of a fretted body (docs/lm-performer-architecture.md section 2.4): what the performer's actions do to
//! a physical model. The model implements [`FrettedBody`]; `lm-modeling`'s `PrecisionChain` is the first implementation
//! (it lives outside this leaf crate). [`execute`] maps one action of the plan to one call, in the plan's order.

use crate::action::Action;
use crate::fretted::action::{Damper, FrettedAction, Pluck, VibratoKind};
use crate::fretted::snapshot::FrettedSnapshot;
use crate::vocab::{Curve, Finger};

/// The calls a fretted body accepts (section 2.4). Pitch is the model's business: the performer says the string and the
/// fret; the body converts (the performer never works in Hz).
pub trait FrettedBody {
    /// A finger lands on `fret` of `string`.
    fn press(&mut self, string: usize, fret: u8, pressure: f32, finger: u8);
    /// The finger leaves `string`, to a light touch of `rest_pressure` (0 is a full lift) over `release_ms`.
    fn lift(&mut self, string: usize, rest_pressure: f32, release_ms: f32);
    /// The string is set in motion.
    fn pluck(&mut self, string: usize, how: &Pluck, velocity: f32, position: f32);
    /// The string is re-terminated at `to_fret` without re-exciting it (a hammer-on).
    fn hammer(&mut self, string: usize, to_fret: u8, force: f32);
    /// A pull-off to `to_fret`: the finger plucks the string sideways.
    fn pull(&mut self, string: usize, to_fret: u8, flick: f32);
    /// The hand moves along a ringing string.
    fn slide(&mut self, string: usize, from: f32, to: f32, ms: f32, curve: Curve, pressure: f32);
    /// The string is damped by `by`.
    fn mute(&mut self, string: usize, by: Damper, amount: f32, ramp_ms: f32);
    /// A vibrato on the note of `string`.
    fn vibrato(&mut self, string: usize, kind: VibratoKind, depth: f32, rate_per_beat: f32, onset_ms: f32);
    /// The length of a beat in samples at the music now playing, told before the actions that have a rate per beat (a vibrato,
    /// a tremolo) so the body can turn it into time. The default ignores it.
    fn set_beat(&mut self, _beat_samples: f32) {}
    /// The hand travels with no string involved (a hint for the noise model; the default ignores it).
    fn hand_move(&mut self, _anchor: u8, _ms: f32) {}
    /// Read the body's state into `out` (once per GRID piece).
    fn snapshot(&self, out: &mut FrettedSnapshot);
}

/// Perform one action on a body. Returns `false` for an action the body has no call for (the hand move, which is a
/// hint).
pub fn execute<B: FrettedBody>(body: &mut B, a: &Action<FrettedAction>) -> bool {
    let s = usize::from(a.element);
    match a.kind {
        FrettedAction::Pluck { how, velocity, position } => body.pluck(s, &how, velocity, position),
        FrettedAction::Mute { by, amount, ramp_ms } => body.mute(s, by, amount, ramp_ms),
        FrettedAction::Press { fret, pressure, finger } => body.press(s, fret, pressure, finger),
        FrettedAction::Lift { rest_pressure, release_ms } => body.lift(s, rest_pressure, release_ms),
        FrettedAction::Slide { from, to, ms, curve, pressure } => body.slide(s, from, to, ms, curve, pressure),
        FrettedAction::Hammer { to_fret, force } => body.hammer(s, to_fret, force),
        FrettedAction::Pull { to_fret, flick } => body.pull(s, to_fret, flick),
        FrettedAction::Vibrato { kind, depth, rate_per_beat, onset_ms } => {
            body.vibrato(s, kind, depth, rate_per_beat, onset_ms)
        }
        FrettedAction::HandMove { anchor, ms } => {
            body.hand_move(anchor, ms);
            return false;
        }
    }
    true
}

/// The finger of a press or a pluck as the index (0), middle (1), ring (2) or thumb (3).
pub fn finger_index(f: Finger) -> u8 {
    f as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;
    use crate::fretted::snapshot::AUDIBLE_DB;
    use crate::vocab::NoteRef;

    /// Records the calls in order.
    #[derive(Default)]
    struct Recorder {
        calls: Vec<String>,
        energy: FrettedSnapshot,
    }

    impl FrettedBody for Recorder {
        fn press(&mut self, string: usize, fret: u8, _: f32, finger: u8) {
            self.calls.push(format!("press {string} {fret} {finger}"));
        }
        fn lift(&mut self, string: usize, rest: f32, ms: f32) {
            self.calls.push(format!("lift {string} {rest} {ms}"));
        }
        fn pluck(&mut self, string: usize, how: &Pluck, v: f32, _: f32) {
            let w = match how {
                Pluck::Finger { which } => format!("finger {}", finger_index(*which)),
                _ => "other".into(),
            };
            self.calls.push(format!("pluck {string} {w} {v}"));
        }
        fn hammer(&mut self, string: usize, to: u8, _: f32) {
            self.calls.push(format!("hammer {string} {to}"));
        }
        fn pull(&mut self, string: usize, to: u8, _: f32) {
            self.calls.push(format!("pull {string} {to}"));
        }
        fn slide(&mut self, string: usize, from: f32, to: f32, _: f32, _: Curve, _: f32) {
            self.calls.push(format!("slide {string} {from} {to}"));
        }
        fn mute(&mut self, string: usize, _: Damper, _: f32, _: f32) {
            self.calls.push(format!("mute {string}"));
        }
        fn vibrato(&mut self, string: usize, _: VibratoKind, _: f32, _: f32, _: f32) {
            self.calls.push(format!("vibrato {string}"));
        }
        fn snapshot(&self, out: &mut FrettedSnapshot) {
            *out = self.energy;
        }
    }

    fn act(element: u8, kind: FrettedAction) -> Action<FrettedAction> {
        Action { at: 0, element, note: Some(NoteRef(1)), kind }
    }

    #[test]
    fn every_action_maps_to_its_call_in_order() {
        let mut r = Recorder::default();
        let plan = [
            act(2, FrettedAction::Press { fret: 3, pressure: 1.0, finger: 1 }),
            act(2, FrettedAction::Pluck { how: Pluck::Finger { which: Finger::Middle }, velocity: 0.7, position: 0.1 }),
            act(2, FrettedAction::Lift { rest_pressure: 0.0, release_ms: 0.0 }),
            act(1, FrettedAction::Hammer { to_fret: 5, force: 0.6 }),
            act(1, FrettedAction::Pull { to_fret: 2, flick: 0.4 }),
            act(0, FrettedAction::Mute { by: Damper::RightThumb, amount: 1.0, ramp_ms: 3.0 }),
        ];
        for a in &plan {
            assert!(execute(&mut r, a));
        }
        assert_eq!(
            r.calls,
            vec!["press 2 3 1", "pluck 2 finger 1 0.7", "lift 2 0 0", "hammer 1 5", "pull 1 2", "mute 0",]
        );
        assert!(!execute(&mut r, &act(0, FrettedAction::HandMove { anchor: 4, ms: 10.0 })));
    }

    #[test]
    fn the_snapshot_says_which_strings_ring() {
        let s = FrettedSnapshot::from_sounding(0b0101);
        assert_eq!(s.sounding(), 0b0101);
        assert!(s.energy(0) > AUDIBLE_DB && s.energy(1) < AUDIBLE_DB);
        assert_eq!(FrettedSnapshot::default().sounding(), 0);
        let r = Recorder { energy: s, ..Default::default() };
        let mut out = FrettedSnapshot::default();
        r.snapshot(&mut out);
        assert_eq!(out.sounding(), 0b0101);
    }
}
