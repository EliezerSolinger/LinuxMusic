//! Test support: the plan dump, the text format of the golden plans (section 7.1).
//!
//! One line per decision or action, `at element note KIND value`:
//!
//! ```text
//! 24000 s0 n00000000000000ab PLUCK 0.8
//! 24500 s0 n00000000000000ac HAMMER 0.74
//! ```
//!
//! `at` is the timeline sample, `s<element>` the element, `n<hex>` the note (`-` for none), `KIND` a closed token and
//! `value` a number written with Rust's shortest round-trip form, so [`parse`] gives back exactly what was written.
//! The golden files of a family are these lines; a change of weights shows as a diff of them.

use std::fmt;

use crate::action::Action;
use crate::core::Performer;
use crate::core::rng::{Dice, Stream};
use crate::family::Family;
use crate::score::{ExprSummary, ScoreNote, Window};
use crate::time::SampleTime;
use crate::vocab::NoteRef;

/// The closed set of kinds a dump line can carry (the names of the family actions, upper case).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The left hand lands on a fret.
    Press,
    /// The left hand leaves a string.
    Lift,
    /// The right hand plucks.
    Pluck,
    /// A string is damped.
    Mute,
    /// A hammer-on: the string is re-terminated, not re-excited.
    Hammer,
    /// A pull-off.
    Pull,
    /// A slide along a ringing string.
    Slide,
    /// A vibrato.
    Vibrato,
    /// A slap with the thumb.
    Slap,
    /// A pop.
    Pop,
    /// A tremolo-picked note.
    Tremolo,
    /// A dead (ghost) pluck into a damped string.
    Dead,
}

impl Kind {
    /// Every kind, in declaration order.
    pub const ALL: [Kind; 12] = [
        Kind::Press,
        Kind::Lift,
        Kind::Pluck,
        Kind::Mute,
        Kind::Hammer,
        Kind::Pull,
        Kind::Slide,
        Kind::Vibrato,
        Kind::Slap,
        Kind::Pop,
        Kind::Tremolo,
        Kind::Dead,
    ];

    /// The token of the kind in a dump.
    pub const fn token(self) -> &'static str {
        match self {
            Kind::Press => "PRESS",
            Kind::Lift => "LIFT",
            Kind::Pluck => "PLUCK",
            Kind::Mute => "MUTE",
            Kind::Hammer => "HAMMER",
            Kind::Pull => "PULL",
            Kind::Slide => "SLIDE",
            Kind::Vibrato => "VIBRATO",
            Kind::Slap => "SLAP",
            Kind::Pop => "POP",
            Kind::Tremolo => "TREMOLO",
            Kind::Dead => "DEAD",
        }
    }

    fn from_token(t: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.token() == t)
    }
}

/// One line of a dump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DumpLine {
    /// The timeline sample.
    pub at: SampleTime,
    /// The element (string or key index).
    pub element: u8,
    /// The written note, `None` for a live note.
    pub note: Option<NoteRef>,
    /// What happens.
    pub kind: Kind,
    /// The number of the gesture (a velocity, a fret, a pressure, ...).
    pub value: f32,
}

/// Why a dump line did not parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DumpError {
    /// Not four or five fields, or a field is missing.
    Fields,
    /// The time is not an integer.
    At,
    /// The element is not `s<number>`.
    Element,
    /// The note is not `-` or `n<hex>`.
    Note,
    /// The kind is not one of [`Kind::ALL`].
    Kind,
    /// The value is not a number.
    Value,
}

impl fmt::Display for DumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            DumpError::Fields => "wrong number of fields",
            DumpError::At => "bad time",
            DumpError::Element => "bad element",
            DumpError::Note => "bad note",
            DumpError::Kind => "unknown kind",
            DumpError::Value => "bad value",
        };
        f.write_str(what)
    }
}

impl DumpLine {
    /// The line in the dump format (no line break).
    pub fn format(&self) -> String {
        let note = match self.note {
            Some(n) => format!("n{:016x}", n.0),
            None => "-".to_string(),
        };
        format!("{} s{} {} {} {}", self.at, self.element, note, self.kind.token(), self.value)
    }

    /// Read one line of the dump format.
    pub fn parse(line: &str) -> Result<DumpLine, DumpError> {
        let mut it = line.split_whitespace();
        let mut next = || it.next().ok_or(DumpError::Fields);
        let at = next()?.parse::<SampleTime>().map_err(|_| DumpError::At)?;
        let element = next()?.strip_prefix('s').and_then(|e| e.parse::<u8>().ok()).ok_or(DumpError::Element)?;
        let note_field = next()?;
        let note = if note_field == "-" {
            None
        } else {
            let hex = note_field.strip_prefix('n').ok_or(DumpError::Note)?;
            Some(NoteRef(u64::from_str_radix(hex, 16).map_err(|_| DumpError::Note)?))
        };
        let kind = Kind::from_token(next()?).ok_or(DumpError::Kind)?;
        let value = next()?.parse::<f32>().map_err(|_| DumpError::Value)?;
        if it.next().is_some() {
            return Err(DumpError::Fields);
        }
        Ok(DumpLine { at, element, note, kind, value })
    }
}

/// The whole dump: one line per entry, each ended by a line break.
pub fn format(lines: &[DumpLine]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.format());
        out.push('\n');
    }
    out
}

/// Read a whole dump; blank lines and lines starting with `#` (comments) are skipped.
pub fn parse(text: &str) -> Result<Vec<DumpLine>, DumpError> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(DumpLine::parse).collect()
}

// ---- the phrases and the runner (section 7.2) ------------------------------------------------------------------------

/// Written notes from `(start, key, length)` triples in beats, at `beat_len` samples per beat (4/4). Note `i` gets the
/// identity `NoteRef(i + 1)`, velocity 0.8 and lap 0.
pub fn notes_from_beats(spec: &[(f32, u8, f32)], beat_len: u32) -> Vec<ScoreNote> {
    spec.iter()
        .enumerate()
        .map(|(i, &(start, key, len))| ScoreNote {
            id: NoteRef(i as u64 + 1),
            lap: 0,
            start: (f64::from(start) * f64::from(beat_len)).round() as SampleTime,
            len: (f64::from(len) * f64::from(beat_len)).round() as u32,
            key,
            channel: 0,
            velocity: 0.8,
            beat_pos: start % 4.0,
            beat_len,
            bar_beats: 4,
            bend: ExprSummary::default(),
        })
        .collect()
}

/// A uniform number in `[0, 1)` for purpose `sub` of note `id` (the phrase stream).
fn unit_of(d: &Dice, id: NoteRef, sub: u8) -> f64 {
    (d.bits(id, Stream::Phrase, sub, 0) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

/// A seeded phrase of `count` notes between the keys `lo` and `hi`: a stepwise line (steps of up to seven semitones),
/// rhythms of quarters, eighths and sixteenths, and a fifth of the notes written overlapping by half their length (a legato). The same seed
/// always gives the same phrase; the dice are the performer's own counter-based ones on a stream of their own.
pub fn seeded_phrase(seed: u64, count: usize, lo: u8, hi: u8, beat_len: u32) -> Vec<ScoreNote> {
    let d = Dice::new(seed);
    let mut key = i32::from(lo) + (i32::from(hi) - i32::from(lo)) / 2;
    let mut t = 0.0f32;
    let mut spec = Vec::with_capacity(count);
    for i in 0..count {
        let id = NoteRef(i as u64 + 1);
        let step = (unit_of(&d, id, 1) * 15.0 - 7.0) as i32;
        key = (key + step).clamp(i32::from(lo), i32::from(hi));
        let len = [0.25f32, 0.5, 1.0][(d.bits(id, Stream::Phrase, 2, 0) % 3) as usize];
        let overlap = unit_of(&d, id, 3) < 0.2;
        spec.push((t, key as u8, if overlap { len * 1.5 } else { len }));
        t += len;
    }
    notes_from_beats(&spec, beat_len)
}

/// Run a performer over a whole phrase in blocks of `block` samples, as an engine would: each block gives the window
/// (the whole phrase ahead, no look-behind, generation 0) and the performer decides what is due. Returns every action in
/// time order.
pub fn run<F: Family>(
    perf: &mut Performer<F>,
    notes: &[ScoreNote],
    snap: &F::Snapshot,
    block: SampleTime,
) -> Vec<Action<F::Action>> {
    let last = notes.iter().map(|n| n.start).max().unwrap_or(0);
    let mut from: SampleTime = 0;
    loop {
        let w = Window { from, behind: &[], ahead: notes, midi: &[], generation: 0, lap: 0, truncated: false };
        perf.feed(&w, from + block, snap);
        if from + block > last {
            break;
        }
        from += block;
    }
    let mut out = Vec::new();
    while let Some(a) = perf.pop_due(SampleTime::MAX) {
        out.push(a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<DumpLine> {
        vec![
            DumpLine { at: 24_000, element: 0, note: Some(NoteRef(0xab)), kind: Kind::Pluck, value: 0.8 },
            DumpLine { at: 24_500, element: 0, note: Some(NoteRef(0xac)), kind: Kind::Hammer, value: 0.74 },
            DumpLine { at: -480, element: 3, note: None, kind: Kind::Mute, value: 0.1 },
            DumpLine { at: 1, element: 255, note: Some(NoteRef(u64::MAX)), kind: Kind::Vibrato, value: 1.0e-7 },
        ]
    }

    #[test]
    fn every_line_round_trips_exactly() {
        for line in sample() {
            assert_eq!(DumpLine::parse(&line.format()), Ok(line), "{}", line.format());
        }
    }

    #[test]
    fn a_whole_dump_round_trips_and_skips_comments() {
        let lines = sample();
        let text = format!("# the golden phrase 1\n\n{}", format(&lines));
        assert_eq!(parse(&text), Ok(lines.clone()));
        assert_eq!(parse(&format(&lines)).unwrap(), lines);
    }

    #[test]
    fn every_kind_has_its_token_back() {
        for k in Kind::ALL {
            assert_eq!(Kind::from_token(k.token()), Some(k));
        }
    }

    #[test]
    fn the_written_form_is_the_documented_one() {
        let l = DumpLine { at: 24_000, element: 0, note: Some(NoteRef(0xab)), kind: Kind::Pluck, value: 0.8 };
        assert_eq!(l.format(), "24000 s0 n00000000000000ab PLUCK 0.8");
    }

    #[test]
    fn bad_lines_say_what_is_wrong() {
        assert_eq!(DumpLine::parse("1 s0 - PLUCK"), Err(DumpError::Fields));
        assert_eq!(DumpLine::parse("x s0 - PLUCK 1"), Err(DumpError::At));
        assert_eq!(DumpLine::parse("1 0 - PLUCK 1"), Err(DumpError::Element));
        assert_eq!(DumpLine::parse("1 s0 12 PLUCK 1"), Err(DumpError::Note));
        assert_eq!(DumpLine::parse("1 s0 - STRUM 1"), Err(DumpError::Kind));
        assert_eq!(DumpLine::parse("1 s0 - PLUCK loud"), Err(DumpError::Value));
        assert_eq!(DumpLine::parse("1 s0 - PLUCK 1 extra"), Err(DumpError::Fields));
    }
}
