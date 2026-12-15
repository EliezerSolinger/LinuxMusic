//! The technique layer of the fretted hands (docs/lm-performer-architecture.md section 4.4): which gesture a committed note
//! gets. Legato (hammer-on and pull-off), slides, the muting of strings, ghost notes, the finger alternation and the pick
//! stroke. Everything here is a pure function of the notes, the previous note's record, the profile's dice and (for the
//! tactical checks only) the body's snapshot.

use crate::core::humanize::Humaniser;
use crate::family::Step;
use crate::fretted::Placed;
use crate::fretted::bass::BassHabits;
use crate::fretted::snapshot::FrettedSnapshot;
use crate::score::ScoreNote;
use crate::time::SampleTime;
use crate::vocab::{Direction, NoteRef};

/// A written note at or below this velocity is a ghost: a dead pluck into a damped string (section 4.4 item 2).
pub const GHOST_VELOCITY: f32 = 0.12;

/// A pull or hammer from a string quieter than this (dB) is not taken: a nearly dead string cannot be pulled off (item 3).
pub const DEAD_SOURCE_DB: f32 = -50.0;

/// The velocity of a dead ghost pluck (a ghost fill), `[guess]`.
pub const GHOST_FILL_VELOCITY: f32 = 0.2;

/// The most frets a hammer or a pull spans (section 4.2).
pub const LEGATO_MAX_FRETS: u8 = 4;

/// What the link between two notes on one string is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Not linked: the second note is plucked.
    None,
    /// A hammer-on: the string is re-terminated higher, not re-excited.
    Hammer,
    /// A pull-off: the string is re-terminated lower, plucked sideways.
    Pull,
    /// A slide: the hand moves along the ringing string, the second note is not plucked.
    Slide,
}

/// The record of the previous committed note, read by the next note's technique.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Prev {
    /// There is a previous single note (a chord does not link).
    pub valid: bool,
    /// Its identity (the actions it owns carry it).
    pub id: NoteRef,
    /// Its key (the octave rule of the slap and the pop reads it).
    pub key: u8,
    /// Its string.
    pub string: u8,
    /// Its fret.
    pub fret: u8,
    /// Its written start.
    pub start: SampleTime,
    /// Its written end.
    pub end: SampleTime,
    /// Its written velocity.
    pub velocity: f32,
    /// The note still sounds (a live note is held until its note-off; a timeline note is always taken as held).
    pub held: bool,
    /// Its finger is still owed a lift: the decision of the note after it (its link) said the finger stays down.
    pub lift_pending: bool,
}

impl Prev {
    /// The record of a note played on `p`.
    pub fn of(n: &ScoreNote, p: Placed) -> Prev {
        Prev {
            valid: true,
            id: n.id,
            key: n.key,
            held: true,
            string: p.string,
            fret: p.fret,
            start: n.start,
            end: n.start + SampleTime::from(n.len),
            velocity: n.velocity,
            lift_pending: false,
        }
    }
}

/// The link of a note `n` (played at `to`) to the previous note `prev`: the rules of section 4.4 item 3, with the written
/// overlap always linked and a short unwritten gap linked with the profile's probability (a dice draw keyed by the note).
/// The same inputs always give the same link, so the note before can decide its own lift the same way.
pub fn link(hum: &Humaniser, h: &BassHabits, prev: &Prev, n: &ScoreNote, to: Placed) -> Link {
    if !prev.valid || to.string != prev.string {
        return Link::None;
    }
    let df = to.fret.abs_diff(prev.fret);
    if df == 0 || n.velocity > h.legato_loud * prev.velocity {
        return Link::None;
    }
    let overlap = prev.end > n.start;
    let gap = n.start - prev.end;
    // the unwritten gap is in beats of the note's tempo (the same at any tempo, property 11)
    let gap_limit = (h.legato_gap * n.beat_len as f32) as SampleTime;
    if !overlap && !(gap <= gap_limit && hum.legato_roll(n)) {
        return Link::None;
    }
    if df <= LEGATO_MAX_FRETS {
        if to.fret > prev.fret { Link::Hammer } else { Link::Pull }
    } else if overlap {
        Link::Slide
    } else {
        Link::None
    }
}

/// The causal legato of a live note (section 4.6): a note on the same string, one to four frets from the previous live note,
/// within `window` samples of it (the previous note is taken to still be held). No written overlap exists for a live note.
pub fn link_live(_hum: &Humaniser, h: &BassHabits, prev: &Prev, n: &ScoreNote, to: Placed, window: SampleTime) -> Link {
    // a finger that has left its string (the note-off) cannot hammer on: the causal legato needs the note still held
    if !prev.valid || !prev.held || to.string != prev.string {
        return Link::None;
    }
    let df = to.fret.abs_diff(prev.fret);
    if !(1..=LEGATO_MAX_FRETS).contains(&df) || n.start - prev.start > window {
        return Link::None;
    }
    if n.velocity > h.legato_loud * prev.velocity {
        return Link::None;
    }
    if to.fret > prev.fret { Link::Hammer } else { Link::Pull }
}

/// Whether a hammer or a pull may be taken from `string`: the body's snapshot says the source still rings. A nearly dead
/// source turns the legato into a plain pluck (section 4.4 item 3, the tactical check).
pub fn source_alive(snap: &FrettedSnapshot, string: u8) -> bool {
    !snap.reported || snap.energy(usize::from(string)) >= DEAD_SOURCE_DB
}

/// The slap or the pop of a note when the technique asks for slap (section 4.4 item 7, the rules of this step): a POP on an
/// octave above or below the previous note (12 or 24 semitones) or on a high note (the twelfth fret or higher); a SLAP with
/// the thumb on the two lowest strings or on the downbeat of a bar; otherwise `None` (a finger plucks), except for a live note,
/// which the thumb slaps.
pub fn slap_or_pop(
    n: &ScoreNote,
    prev: &Prev,
    string: u8,
    fret: u8,
    live: bool,
) -> Option<crate::fretted::action::Pluck> {
    use crate::fretted::action::Pluck;
    let octave = prev.valid && matches!((i16::from(n.key) - i16::from(prev.key)).abs(), 12 | 24);
    if octave || fret >= 12 {
        return Some(Pluck::Pop);
    }
    let bar = f32::from(n.bar_beats.max(1));
    let b = n.beat_pos.rem_euclid(bar);
    // (a live note has no bar position: the downbeat rule is the score's)
    let downbeat = !live && b.fract() < 1e-3 && b.floor() == 0.0;
    // a live note is asked for slap by the player (there is no score to read a style from): the thumb slaps it
    if string <= 1 || downbeat || live { Some(Pluck::Slap) } else { None }
}

/// The pick stroke of a note from its metric position (section 4.4 item 7): a long interval (`ioi_beats` at least 0.75 of a
/// beat) strikes down; a shorter one alternates down on the beat and up on the off-beat, by the eighth grid.
pub fn pick_dir(beat_pos: f32, ioi_beats: f32) -> Direction {
    if ioi_beats >= 0.75 {
        return Direction::Down;
    }
    let eighth = (beat_pos * 2.0).rem_euclid(2.0);
    if eighth < 1.0 { Direction::Down } else { Direction::Up }
}

/// The strings a step's tactical muting must damp: the strings that ring above the audible floor in the snapshot, are
/// not pressed, and are not part of the step (a bit mask, bit `s` = string `s`). Only the first step of a decision uses
/// the snapshot (the rest of the horizon has no ringing of its own).
pub fn ringing_to_mute(snap: &FrettedSnapshot, step: &Step, used: u32, prev_string: Option<u8>, strings: usize) -> u32 {
    let mut m = 0u32;
    let ringing = snap.sounding();
    for s in 0..strings.min(32) {
        let bit = 1u32 << s;
        if used & bit != 0 || prev_string == Some(s as u8) || snap.is_held(s) {
            continue;
        }
        if (ringing >> s) & 1 == 1 && step.first {
            m |= bit;
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::profile::{ESTUDIO, EXATO, Ornaments};
    use crate::fretted::bass::habits_of;
    use crate::testkit::notes_from_beats;

    fn hum(p: crate::core::profile::Profile) -> Humaniser {
        Humaniser::new(11, p, Ornaments::Nenhum, 1.0, 44100.0)
    }

    fn two_notes(gap_beats: f32, len_beats: f32) -> (ScoreNote, ScoreNote) {
        let v = notes_from_beats(&[(0.0, 40, len_beats), (len_beats + gap_beats, 42, 1.0)], 22050);
        (v[0], v[1])
    }

    #[test]
    fn a_written_overlap_is_a_hammer_up_and_a_pull_down() {
        let h = habits_of(&EXATO);
        let (a, b) = two_notes(-0.25, 1.0); // b starts before a ends
        let prev = Prev::of(&a, Placed { string: 2, fret: 0 });
        assert_eq!(link(&hum(EXATO), &h, &prev, &b, Placed { string: 2, fret: 2 }), Link::Hammer);
        let prev = Prev::of(&a, Placed { string: 2, fret: 4 });
        assert_eq!(link(&hum(EXATO), &h, &prev, &b, Placed { string: 2, fret: 2 }), Link::Pull);
    }

    #[test]
    fn exato_links_only_what_is_written() {
        let h = habits_of(&EXATO);
        let (a, b) = two_notes(0.25, 1.0); // a gap, not written
        let prev = Prev::of(&a, Placed { string: 2, fret: 0 });
        assert_eq!(link(&hum(EXATO), &h, &prev, &b, Placed { string: 2, fret: 2 }), Link::None);
    }

    #[test]
    fn a_short_gap_is_linked_only_with_the_profile_and_the_dice() {
        let h = habits_of(&ESTUDIO);
        let (a, b) = two_notes(0.4, 1.0); // 0.4 beat: over the studio's 0.25-beat gap
        let u = hum(ESTUDIO);
        let prev = Prev::of(&a, Placed { string: 1, fret: 0 });
        let linked = (0..400)
            .map(|i| {
                let mut n = b;
                n.id = crate::vocab::NoteRef(100 + i);
                link(&u, &h, &prev, &n, Placed { string: 1, fret: 2 })
            })
            .filter(|l| *l != Link::None)
            .count();
        // Estudio: the gap-legato is under 0.25 beat; the gap here is 0.4 beat
        assert_eq!(linked, 0, "over the profile's gap no short legato is taken");
    }

    #[test]
    fn a_big_jump_with_overlap_is_a_slide_and_a_string_change_is_never_legato() {
        let h = habits_of(&EXATO);
        let (a, b) = two_notes(-0.25, 1.0);
        let prev = Prev::of(&a, Placed { string: 2, fret: 0 });
        assert_eq!(link(&hum(EXATO), &h, &prev, &b, Placed { string: 2, fret: 7 }), Link::Slide);
        assert_eq!(link(&hum(EXATO), &h, &prev, &b, Placed { string: 3, fret: 2 }), Link::None);
    }

    #[test]
    fn a_dead_source_is_not_pulled() {
        assert!(source_alive(&FrettedSnapshot::from_sounding(0b1), 0));
        let silent = FrettedSnapshot::from_sounding(0);
        assert!(!source_alive(&silent, 0), "a body that reports silence has a dead string");
        assert!(source_alive(&FrettedSnapshot::default(), 0), "a body that has not reported vetoes nothing");
    }

    #[test]
    fn the_pick_alternates_on_the_eighth_grid_and_strikes_down_after_a_long_rest() {
        assert_eq!(pick_dir(0.0, 0.5), Direction::Down);
        assert_eq!(pick_dir(0.5, 0.5), Direction::Up);
        assert_eq!(pick_dir(1.0, 0.5), Direction::Down);
        assert_eq!(pick_dir(0.5, 1.0), Direction::Down, "a long interval is all down");
    }
}
