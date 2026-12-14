//! The fretted family (bass and guitar share it: the same left and right hands). Step P1 holds the pieces that move
//! from `lm-modeling::control`: the placement costs ([`cost`]), the chord solver ([`chord`]) and the strum planner
//! ([`strum`]). The planner (horizon, techniques, actions) comes with steps P2 to P5.

pub mod chord;
pub mod cost;
pub mod strum;

/// The physical setup of a fretted instrument: the open strings' keys (index 0 the lowest string), the capo, the last
/// fret, and the hand's span (frets from the window's lowest to its highest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrettedSetup<'a> {
    /// The open strings' MIDI keys, index 0 the lowest. At most 32 strings (the masks hold 32 bits).
    pub open: &'a [u8],
    /// The capo's fret (0 for none); fret numbers count from it.
    pub capo: u8,
    /// The last fret (21 on a guitar, 20 on a bass).
    pub frets: u8,
    /// The hand's span in frets (4 or 5 in practice).
    pub span: u8,
}

impl FrettedSetup<'_> {
    /// Number of strings.
    pub fn strings(&self) -> usize {
        self.open.len()
    }

    /// The fret of `key` on string `s` counted from the capo, `None` when out of the fret range.
    pub fn rel(&self, s: usize, key: u8) -> Option<u8> {
        let base = i32::from(self.open[s]) + i32::from(self.capo);
        let f = i32::from(key) - base;
        (0..=i32::from(self.frets)).contains(&f).then_some(f as u8)
    }

    /// Bit set of the strings that can sound `key` at some fret (open or fretted, from the capo).
    pub fn strings_for(&self, key: u8) -> u32 {
        (0..self.strings()).filter(|&s| self.rel(s, key).is_some()).fold(0, |m, s| m | (1 << s))
    }
}

/// Where one key of a chord was placed: the string (element index) and the fret counted from the capo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The string, index 0 the lowest.
    pub string: u8,
    /// The fret counted from the capo (0 = open).
    pub fret: u8,
}
