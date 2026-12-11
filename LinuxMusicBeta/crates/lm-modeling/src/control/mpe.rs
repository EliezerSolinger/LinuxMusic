//! The table of sounding notes: which element each host note id sounds on, and the MPE per-note expression
//! (bend, pressure, timbre) it has now, so `NoteExpression` events reach the right element (section 2.5).
//! Plus the identity router of key-based instruments (piano, keyboards).

use crate::element::{GestureHint, NoteId, Placement, ReleaseAction, RouteCtx, Router};
use crate::stage::ContinuousControl;

/// Member channels of a controller: channels `0..16` (MIDI 1 to 16).
pub const CHANNELS: usize = 16;

/// What a per-note expression changes (the plugin maps the host's expression onto this).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expr {
    /// Pitch bend of the note, semitones.
    Bend,
    /// Pressure, `0..=1`.
    Pressure,
    /// Timbre (CC74), `0..=1`; 0.5 is the middle.
    Timbre,
}

/// The most a note's bend is taken to, semitones either way.
pub const MAX_BEND: f32 = 120.0;

/// One sounding note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteSlot {
    /// The host's note id.
    pub id: NoteId,
    /// The channel it started on (0 for a plain channel, else an MPE member). A channel's own pitch bend bends the
    /// notes started on it.
    pub channel: u8,
    /// The element it sounds on.
    pub element: u8,
    /// Its key.
    pub key: u8,
    /// Its pitch without bend, Hz.
    pub base_hz: f32,
    /// Its continuous controls now.
    pub control: ContinuousControl,
}

impl NoteSlot {
    /// The pitch with the note's bend, Hz.
    pub fn hz(&self) -> f32 {
        self.base_hz * libm::exp2f(self.control.bend_semitones / 12.0)
    }
}

/// A fixed-capacity table of sounding notes (no allocation after `new`).
#[derive(Clone, Debug)]
pub struct NoteTable {
    slots: Vec<NoteSlot>,
    cap: usize,
    dropped: u64,
}

impl NoteTable {
    /// A table for `capacity` notes at once.
    pub fn new(capacity: usize) -> Self {
        Self { slots: Vec::with_capacity(capacity), cap: capacity, dropped: 0 }
    }

    /// Notes sounding.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// True with none.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Notes refused for lack of room.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// A note starts. An id already there is replaced. Returns `false` when full (counted as dropped): the caller
    /// must then not follow the note, or its element and key would be out of step with the table.
    pub fn insert(&mut self, id: NoteId, channel: u8, element: u8, key: u8, base_hz: f32) -> bool {
        let slot = NoteSlot { id, channel, element, key, base_hz, control: ContinuousControl::default() };
        if let Some(s) = self.slots.iter_mut().find(|s| s.id == id) {
            *s = slot;
            return true;
        }
        if self.slots.len() >= self.cap {
            self.dropped += 1;
            return false;
        }
        self.slots.push(slot);
        true
    }

    /// The note, if it sounds.
    pub fn get(&self, id: NoteId) -> Option<&NoteSlot> {
        self.slots.iter().find(|s| s.id == id)
    }

    /// The newest note on an element, if any.
    pub fn on_element(&self, element: u8) -> Option<&NoteSlot> {
        self.slots.iter().rev().find(|s| s.element == element)
    }

    /// The note ends; returns it.
    pub fn remove(&mut self, id: NoteId) -> Option<NoteSlot> {
        let i = self.slots.iter().position(|s| s.id == id)?;
        Some(self.slots.remove(i))
    }

    /// Take the newest note out (to end every note one by one without allocating).
    pub fn pop(&mut self) -> Option<NoteSlot> {
        self.slots.pop()
    }

    /// The sounding notes, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &NoteSlot> {
        self.slots.iter()
    }

    /// Forget every note.
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// Bit set of the elements with a note.
    pub fn sounding(&self) -> u128 {
        self.slots.iter().fold(0, |m, s| m | (1u128 << (s.element & 127)))
    }

    /// A per-note expression: stores it and returns the element and its controls to forward. Non-finite values and
    /// unknown notes give `None`.
    pub fn express(&mut self, id: NoteId, e: Expr, value: f32) -> Option<(u8, ContinuousControl)> {
        if !value.is_finite() {
            return None;
        }
        let s = self.slots.iter_mut().find(|s| s.id == id)?;
        match e {
            Expr::Bend => s.control.bend_semitones = value.clamp(-MAX_BEND, MAX_BEND),
            Expr::Pressure => s.control.pressure = value.clamp(0.0, 1.0),
            Expr::Timbre => s.control.timbre = value.clamp(0.0, 1.0),
        }
        Some((s.element, s.control))
    }
}

/// The part of a router that differs between instruments (docs/lm-modeling-architecture.md 2.3, the `FingeringPolicy`
/// hook): which element a note sounds on and at which fret or position. A bass or guitar fingering (string and
/// fret for a key, with the hand's position as state) is a policy; keys are the identity. Wrap a policy in
/// [`Fingered`] to get the [`Router`] the synth uses.
pub trait FingeringPolicy: Send + 'static {
    /// Choose (element, fret or position) for a key given what is sounding. `None`: the key has no place.
    fn place(&mut self, key: u8, vel: f32, ctx: &RouteCtx) -> Option<Placement>;
}

/// A router whose placement is a [`FingeringPolicy`]. A note's release is a damp (the default of every instrument
/// so far); a router that needs a hammer-off or a let-ring implements [`Router`] itself.
#[derive(Clone, Copy, Debug)]
pub struct Fingered<P: FingeringPolicy> {
    /// The policy.
    pub policy: P,
}

impl<P: FingeringPolicy> Router for Fingered<P> {
    fn route(&mut self, key: u8, vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        self.policy.place(key, vel, ctx)
    }

    fn release(&mut self, _id: NoteId) -> ReleaseAction {
        ReleaseAction::Damp
    }
}

/// The router of key-based instruments: key `first + i` sounds on element `i`, for `count` keys.
#[derive(Clone, Copy, Debug)]
pub struct IdentityRouter {
    /// The first key.
    pub first: u8,
    /// How many keys (elements).
    pub count: u8,
}

impl FingeringPolicy for IdentityRouter {
    fn place(&mut self, key: u8, _vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        let i = key.checked_sub(self.first).filter(|i| *i < self.count)?;
        let hint = if ctx.articulation == crate::control::Articulation::Muted.index() {
            GestureHint::Muted
        } else {
            GestureHint::Strike
        };
        Some(Placement { element: i, fret: 0.0, gesture_hint: hint })
    }
}

impl Router for IdentityRouter {
    fn route(&mut self, key: u8, vel: f32, ctx: &RouteCtx) -> Option<Placement> {
        self.place(key, vel, ctx)
    }

    fn release(&mut self, _id: NoteId) -> ReleaseAction {
        ReleaseAction::Damp
    }
}

/// Which element each MPE member channel names, for a string controller: it sends each string on a channel of its
/// own, so a note's channel says its string. Channels not named here name nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StringChannels {
    element: [Option<u8>; CHANNELS],
}

impl StringChannels {
    /// From `(channel, element)` pairs. `None` when a channel is above 15 or named twice, or an element is named by
    /// two channels.
    pub fn from_pairs(pairs: &[(u8, u8)]) -> Option<Self> {
        let mut element = [None; CHANNELS];
        for (i, &(channel, string)) in pairs.iter().enumerate() {
            let slot = element.get_mut(usize::from(channel))?;
            if slot.is_some() || pairs[..i].iter().any(|&(_, s)| s == string) {
                return None;
            }
            *slot = Some(string);
        }
        Some(Self { element })
    }

    /// The element a channel names, if it names one.
    pub fn element_of(&self, channel: u8) -> Option<u8> {
        self.element.get(usize::from(channel)).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_land_on_the_notes_element_and_clamp() {
        let mut t = NoteTable::new(4);
        assert!(t.insert(NoteId(1), 0, 3, 60, 261.63));
        assert!(t.insert(NoteId(2), 0, 5, 62, 293.66));
        let (el, c) = t.express(NoteId(2), Expr::Pressure, 0.7).unwrap();
        assert_eq!((el, c.pressure, c.timbre), (5, 0.7, 0.5));
        let (_, c) = t.express(NoteId(2), Expr::Timbre, 9.0).unwrap();
        assert_eq!(c.timbre, 1.0);
        let (el, c) = t.express(NoteId(1), Expr::Bend, 12.0).unwrap();
        assert_eq!((el, c.bend_semitones), (3, 12.0));
        assert!((t.get(NoteId(1)).unwrap().hz() - 523.26).abs() < 0.01, "an octave up");
        assert!(t.express(NoteId(9), Expr::Bend, 1.0).is_none(), "unknown note");
        assert!(t.express(NoteId(1), Expr::Bend, f32::NAN).is_none(), "non finite");
        assert_eq!(t.sounding(), (1 << 3) | (1 << 5));
    }

    #[test]
    fn the_table_never_grows_past_its_capacity() {
        let mut t = NoteTable::new(2);
        assert!(t.insert(NoteId(1), 0, 0, 40, 82.4) && t.insert(NoteId(2), 0, 1, 45, 110.0));
        assert!(!t.insert(NoteId(3), 0, 2, 50, 146.8));
        assert_eq!((t.len(), t.dropped()), (2, 1));
        assert!(t.insert(NoteId(1), 0, 0, 40, 82.4), "an id again replaces, never fills");
        assert_eq!(t.remove(NoteId(2)).unwrap().element, 1);
        assert!(t.insert(NoteId(3), 0, 2, 50, 146.8));
        assert_eq!(t.on_element(2).unwrap().id, NoteId(3));
        t.clear();
        assert!(t.is_empty());
    }

    #[test]
    fn identity_router_maps_keys_to_elements() {
        let mut r = IdentityRouter { first: 21, count: 88 };
        let ctx = RouteCtx::default();
        assert_eq!(r.route(21, 0.5, &ctx).unwrap().element, 0);
        assert_eq!(r.route(108, 0.5, &ctx).unwrap().element, 87);
        assert!(r.route(20, 0.5, &ctx).is_none() && r.route(109, 0.5, &ctx).is_none());
        assert_eq!(r.release(NoteId(1)), ReleaseAction::Damp);
    }

    #[test]
    fn a_new_note_starts_with_its_controls_at_neutral() {
        let neutral = ContinuousControl::default();
        assert_eq!((neutral.pressure, neutral.timbre, neutral.bend_semitones), (0.0, 0.5, 0.0));
        let mut t = NoteTable::new(1);
        assert!(t.insert(NoteId(1), 0, 0, 60, 261.63));
        assert_eq!(t.get(NoteId(1)).unwrap().control, neutral, "timbre 0.5, the middle, as the MPE controls say");
    }

    /// Always the same element and fret: a policy that is not a fingering, to see what the wrapper passes on
    struct Fixed(u8, f32);

    impl FingeringPolicy for Fixed {
        fn place(&mut self, _key: u8, _vel: f32, _ctx: &RouteCtx) -> Option<Placement> {
            Some(Placement { element: self.0, fret: self.1, gesture_hint: GestureHint::Strike })
        }
    }

    #[test]
    fn a_fingering_policy_places_the_note_through_the_router_hook() {
        let ctx = RouteCtx::default();
        let mut r = Fingered { policy: Fixed(3, 5.0) };
        let p = r.route(40, 0.5, &ctx).unwrap();
        assert_eq!((p.element, p.fret), (3, 5.0));
        assert_eq!(r.release(NoteId(1)), ReleaseAction::Damp);
        // keys are the identity policy: the wrapped identity router places exactly as the router itself
        let mut keys = Fingered { policy: IdentityRouter { first: 21, count: 88 } };
        let mut direct = IdentityRouter { first: 21, count: 88 };
        for key in 0..=127u8 {
            assert_eq!(keys.route(key, 0.5, &ctx), direct.route(key, 0.5, &ctx), "key {key}");
        }
    }

    #[test]
    fn a_channel_names_its_string() {
        let m = StringChannels::from_pairs(&[(1, 0), (2, 1), (15, 5)]).unwrap();
        assert_eq!((m.element_of(1), m.element_of(2), m.element_of(15)), (Some(0), Some(1), Some(5)));
        assert_eq!(m.element_of(3), None, "an unnamed channel names nothing");
        assert_eq!(m.element_of(0), None);
        assert_eq!(m.element_of(200), None, "out of range, no panic");
        assert!(StringChannels::from_pairs(&[(16, 0)]).is_none(), "above the 16 channels");
        assert!(StringChannels::from_pairs(&[(1, 0), (1, 2)]).is_none(), "a channel named twice");
        assert!(StringChannels::from_pairs(&[(1, 0), (2, 0)]).is_none(), "a string named by two channels");
    }
}
