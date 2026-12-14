//! Articulations: a small closed enum per family, chosen by three sources with a fixed priority (section 2.5):
//!
//! 1. **keyswitch notes**, outside the playable range, at `keyswitch_base + offset` (a const offset table per model);
//! 2. a **CC lane** (CC32 by default **[guess]**), value ranges mapped to articulations;
//! 3. **automatic rules**, used only while nothing explicit has been chosen: legato overlap gives a hammer-on or a
//!    pull-off (the string is not re-excited), a ghost note (velocity below 0.12) gives a muted pluck, and a fast
//!    same-key repetition alternates the plucking finger (a humaniser, not an articulation).
//!
//! An explicit choice (keyswitch or CC, whichever came last: the keyswitch note ranks after a CC at the same
//! sample, so it wins a tie) stays until the other source changes it; it always beats the automatic rules.
//! "Legato overlap" is the causal reading **[guess]**: a note starting while another is still held, and within
//! [`AutoRules::legato_window_s`] of the last note-on; the doc's "overlap shorter than N ms" cannot be known at the
//! note-on.

use crate::element::GestureHint;

/// What a note is played with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Articulation {
    /// Plucked with the fingers.
    Fingerstyle,
    /// Plucked with a pick.
    Pick,
    /// Palm muted.
    PalmMute,
    /// Slapped (bass).
    Slap,
    /// Popped (bass).
    Pop,
    /// Natural harmonic.
    Harmonic,
    /// Hammer-on: legato up.
    HammerOn,
    /// Pull-off: legato down.
    PullOff,
    /// Slide: legato, the pitch glides.
    Slide,
    /// Ghost / dead note.
    Muted,
    /// Bowed.
    Bow,
    /// Tremolo.
    Tremolo,
    /// Roll.
    Roll,
}

impl Articulation {
    /// Every articulation, in declaration order.
    pub const ALL: [Articulation; 13] = [
        Articulation::Fingerstyle,
        Articulation::Pick,
        Articulation::PalmMute,
        Articulation::Slap,
        Articulation::Pop,
        Articulation::Harmonic,
        Articulation::HammerOn,
        Articulation::PullOff,
        Articulation::Slide,
        Articulation::Muted,
        Articulation::Bow,
        Articulation::Tremolo,
        Articulation::Roll,
    ];

    /// The bit of this articulation in an [`ArticulationSet`].
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    /// The small integer a model's router reads in [`crate::RouteCtx::articulation`].
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// The gesture a note of this articulation gets when chosen explicitly.
    pub const fn hint(self) -> GestureHint {
        match self {
            Articulation::HammerOn | Articulation::PullOff | Articulation::Slide => GestureHint::Legato,
            Articulation::Muted => GestureHint::Muted,
            _ => GestureHint::Strike,
        }
    }
}

/// A bit set of articulations; each model declares which exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArticulationSet(pub u32);

impl ArticulationSet {
    /// The empty set.
    pub const EMPTY: Self = Self(0);

    /// The set of these articulations.
    pub const fn of(list: &[Articulation]) -> Self {
        let mut bits = 0;
        let mut i = 0;
        while i < list.len() {
            bits |= list[i].bit();
            i += 1;
        }
        Self(bits)
    }

    /// Whether `a` is in the set.
    pub const fn contains(self, a: Articulation) -> bool {
        self.0 & a.bit() != 0
    }
}

/// What a model declares about its articulations (a const per model).
#[derive(Clone, Copy, Debug)]
pub struct ArticulationMap {
    /// The articulations the model has.
    pub available: ArticulationSet,
    /// The one played when nothing else applies.
    pub default: Articulation,
    /// Keyswitches: (offset from the keyswitch base key, articulation). The panel shows them.
    pub keyswitches: &'static [(u8, Articulation)],
    /// CC lane ranges: (first value, last value, articulation), inclusive.
    pub ranges: &'static [(u8, u8, Articulation)],
    /// Whether a fast same-key repetition alternates the plucking finger (bass).
    pub alternate_fingers: bool,
}

impl ArticulationMap {
    /// A map with a default and nothing else (an instrument with one way of playing: a piano).
    pub const fn single(default: Articulation) -> Self {
        Self {
            available: ArticulationSet::of(&[default]),
            default,
            keyswitches: &[],
            ranges: &[],
            alternate_fingers: false,
        }
    }
}

/// The thresholds of the automatic rules. **[guess]** values from the doc, to be tuned by ear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoRules {
    /// A note below this velocity is a ghost note (0.12).
    pub ghost_velocity: f32,
    /// A note starting while another is held, this soon after the last note-on, is legato.
    pub legato_window_s: f32,
    /// The same key again within this time alternates the finger (0.09 s).
    pub repeat_s: f32,
}

impl Default for AutoRules {
    fn default() -> Self {
        Self { ghost_velocity: 0.12, legato_window_s: 0.25, repeat_s: 0.09 }
    }
}

/// What the selector needs to know about a note-on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteFacts {
    /// The key.
    pub key: u8,
    /// Velocity, `0..=1`.
    pub velocity: f32,
    /// Another note is held right now.
    pub overlaps_held: bool,
    /// The time of the note-on, seconds of the instrument's own clock.
    pub now_s: f64,
}

/// What the selector decides for a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolution {
    /// The articulation of the note.
    pub articulation: Articulation,
    /// How the exciter should behave.
    pub hint: GestureHint,
    /// The plucking finger alternated (index/middle): the model shifts the contact slightly.
    pub alternate_finger: bool,
}

/// The state of the articulation choice of one instrument.
#[derive(Clone, Copy, Debug)]
pub struct ArticulationSelector {
    map: &'static ArticulationMap,
    base: u8,
    cc: u8,
    rules: AutoRules,
    explicit: Option<Articulation>,
    /// The articulation of a note with no keyswitch or CC choice (the map's default unless the player set another)
    default: Articulation,
    last_key: Option<u8>,
    last_on_s: f64,
    finger: bool,
}

impl ArticulationSelector {
    /// A selector for a map, with the keyswitch base key and the CC number.
    pub fn new(map: &'static ArticulationMap, keyswitch_base: u8, cc: u8) -> Self {
        Self {
            map,
            base: keyswitch_base,
            cc,
            rules: AutoRules::default(),
            explicit: None,
            default: map.default,
            last_key: None,
            last_on_s: f64::NEG_INFINITY,
            finger: false,
        }
    }

    /// Replace the automatic rules' thresholds.
    pub fn with_rules(mut self, rules: AutoRules) -> Self {
        self.rules = rules;
        self
    }

    /// Change the keyswitch base key.
    pub fn set_base(&mut self, base: u8) {
        self.base = base;
    }

    /// Change the CC number of the lane.
    pub fn set_cc(&mut self, cc: u8) {
        self.cc = cc;
    }

    /// Whether `key` is a keyswitch of this model (such a note is never played).
    pub fn is_keyswitch(&self, key: u8) -> bool {
        key >= self.base
            && self.map.keyswitches.iter().any(|(off, _)| u16::from(self.base) + u16::from(*off) == u16::from(key))
    }

    /// A key went down: if it is a keyswitch the articulation changes and `true` is returned (the note is consumed).
    pub fn key_switch(&mut self, key: u8) -> bool {
        for (off, a) in self.map.keyswitches {
            if u16::from(self.base) + u16::from(*off) == u16::from(key) {
                self.explicit = Some(*a);
                return true;
            }
        }
        false
    }

    /// A control change: if it is the lane's CC and its value falls in a range, the articulation changes; returns
    /// whether the message was the lane's.
    pub fn control_change(&mut self, cc: u8, value: u8) -> bool {
        if cc != self.cc {
            return false;
        }
        for (lo, hi, a) in self.map.ranges {
            if value >= *lo && value <= *hi {
                self.explicit = Some(*a);
                break;
            }
        }
        true
    }

    /// Hand the choice back to the automatic rules.
    /// Sets the articulation of a note nobody chose (a setting of the instrument). One the map does not have is
    /// ignored
    pub fn set_default(&mut self, a: Articulation) {
        if self.map.available.contains(a) {
            self.default = a;
        }
    }

    /// The articulation of a note nobody chose
    pub fn default_articulation(&self) -> Articulation {
        self.default
    }

    pub fn clear(&mut self) {
        self.explicit = None;
    }

    /// The articulation chosen explicitly, if any.
    pub fn explicit(&self) -> Option<Articulation> {
        self.explicit
    }

    /// The articulation notes get now, without the automatic rules.
    pub fn current(&self) -> Articulation {
        self.explicit.unwrap_or(self.default)
    }

    /// Decide for a note-on and remember it for the next one's rules.
    pub fn resolve(&mut self, n: &NoteFacts) -> Resolution {
        let since = n.now_s - self.last_on_s;
        let previous = self.last_key;
        self.last_key = Some(n.key);
        self.last_on_s = n.now_s;
        if let Some(a) = self.explicit {
            return Resolution { articulation: a, hint: a.hint(), alternate_finger: false };
        }
        let has = |a: Articulation| self.map.available.contains(a);
        if n.overlaps_held && since <= f64::from(self.rules.legato_window_s) {
            let up = previous.is_none_or(|p| n.key >= p);
            let a = if up { Articulation::HammerOn } else { Articulation::PullOff };
            if has(a) {
                return Resolution { articulation: a, hint: GestureHint::Legato, alternate_finger: false };
            }
        }
        if n.velocity < self.rules.ghost_velocity && has(Articulation::Muted) {
            return Resolution { articulation: Articulation::Muted, hint: GestureHint::Muted, alternate_finger: false };
        }
        let mut alternate = false;
        if self.map.alternate_fingers && previous == Some(n.key) && since < f64::from(self.rules.repeat_s) {
            self.finger = !self.finger;
            alternate = self.finger;
        }
        Resolution { articulation: self.default, hint: GestureHint::Strike, alternate_finger: alternate }
    }

    /// Forget the notes (transport stop, all sound off); the explicit choice stays.
    pub fn reset_notes(&mut self) {
        self.last_key = None;
        self.last_on_s = f64::NEG_INFINITY;
        self.finger = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static BASS: ArticulationMap = ArticulationMap {
        available: ArticulationSet::of(&[
            Articulation::Fingerstyle,
            Articulation::Slap,
            Articulation::Muted,
            Articulation::HammerOn,
            Articulation::PullOff,
        ]),
        default: Articulation::Fingerstyle,
        keyswitches: &[(0, Articulation::Fingerstyle), (1, Articulation::Slap)],
        ranges: &[(0, 63, Articulation::Fingerstyle), (64, 127, Articulation::Slap)],
        alternate_fingers: true,
    };

    fn on(key: u8, velocity: f32, overlaps_held: bool, now_s: f64) -> NoteFacts {
        NoteFacts { key, velocity, overlaps_held, now_s }
    }

    #[test]
    fn keyswitch_and_cc_choose_explicitly_and_the_last_one_wins() {
        let mut s = ArticulationSelector::new(&BASS, 24, 32);
        assert_eq!(s.current(), Articulation::Fingerstyle);
        assert!(s.is_keyswitch(25) && !s.is_keyswitch(26) && !s.is_keyswitch(23));
        assert!(s.key_switch(25));
        assert_eq!(s.current(), Articulation::Slap);
        assert!(!s.key_switch(40), "a playable key is not a keyswitch");
        assert!(s.control_change(32, 10));
        assert_eq!(s.current(), Articulation::Fingerstyle);
        assert!(s.control_change(32, 100));
        assert_eq!(s.current(), Articulation::Slap);
        assert!(!s.control_change(33, 0), "another CC is not the lane");
        s.set_base(30);
        s.set_cc(20);
        assert!(s.key_switch(30));
        assert!(s.control_change(20, 0));
        assert_eq!(s.current(), Articulation::Fingerstyle);
    }

    #[test]
    fn an_explicit_choice_beats_the_automatic_rules() {
        let mut s = ArticulationSelector::new(&BASS, 24, 32);
        s.key_switch(25);
        let r = s.resolve(&on(40, 0.05, false, 0.0));
        assert_eq!((r.articulation, r.hint), (Articulation::Slap, GestureHint::Strike), "no ghost over a keyswitch");
        s.clear();
        let r = s.resolve(&on(40, 0.05, false, 1.0));
        assert_eq!((r.articulation, r.hint), (Articulation::Muted, GestureHint::Muted));
    }

    #[test]
    fn legato_overlap_gives_hammer_on_up_and_pull_off_down_without_reexciting() {
        let mut s = ArticulationSelector::new(&BASS, 24, 32);
        s.resolve(&on(40, 0.8, false, 0.0));
        let up = s.resolve(&on(42, 0.8, true, 0.1));
        assert_eq!((up.articulation, up.hint), (Articulation::HammerOn, GestureHint::Legato));
        let down = s.resolve(&on(40, 0.8, true, 0.2));
        assert_eq!((down.articulation, down.hint), (Articulation::PullOff, GestureHint::Legato));
        // not held: a normal note; held but too late: a normal note
        assert_eq!(s.resolve(&on(45, 0.8, false, 0.3)).hint, GestureHint::Strike);
        assert_eq!(s.resolve(&on(47, 0.8, true, 5.0)).hint, GestureHint::Strike);
    }

    #[test]
    fn fast_repetition_alternates_the_finger() {
        let mut s = ArticulationSelector::new(&BASS, 24, 32);
        assert!(!s.resolve(&on(40, 0.8, false, 0.0)).alternate_finger);
        assert!(s.resolve(&on(40, 0.8, false, 0.05)).alternate_finger);
        assert!(!s.resolve(&on(40, 0.8, false, 0.10)).alternate_finger);
        assert!(!s.resolve(&on(40, 0.8, false, 1.0)).alternate_finger, "too slow to alternate");
    }

    #[test]
    fn a_map_without_the_articulation_never_picks_it() {
        static PIANO: ArticulationMap = ArticulationMap::single(Articulation::Pick);
        let mut s = ArticulationSelector::new(&PIANO, 24, 32);
        s.resolve(&on(60, 0.5, false, 0.0));
        let r = s.resolve(&on(62, 0.05, true, 0.05));
        assert_eq!((r.articulation, r.hint), (Articulation::Pick, GestureHint::Strike));
    }

    #[test]
    fn sets_are_const_and_exact() {
        const S: ArticulationSet = ArticulationSet::of(&[Articulation::Bow, Articulation::Roll]);
        assert!(S.contains(Articulation::Bow) && S.contains(Articulation::Roll) && !S.contains(Articulation::Pick));
        assert_eq!(Articulation::ALL.len(), 13);
        for (i, a) in Articulation::ALL.iter().enumerate() {
            assert_eq!(a.index() as usize, i);
        }
    }
}
