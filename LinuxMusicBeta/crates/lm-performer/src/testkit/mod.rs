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
}

impl Kind {
    /// Every kind, in declaration order.
    pub const ALL: [Kind; 8] =
        [Kind::Press, Kind::Lift, Kind::Pluck, Kind::Mute, Kind::Hammer, Kind::Pull, Kind::Slide, Kind::Vibrato];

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
        let element = next()?
            .strip_prefix('s')
            .and_then(|e| e.parse::<u8>().ok())
            .ok_or(DumpError::Element)?;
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
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(DumpLine::parse)
        .collect()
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
        assert_eq!(DumpLine::parse("1 s0 - SLAP 1"), Err(DumpError::Kind));
        assert_eq!(DumpLine::parse("1 s0 - PLUCK loud"), Err(DumpError::Value));
        assert_eq!(DumpLine::parse("1 s0 - PLUCK 1 extra"), Err(DumpError::Fields));
    }
}
