//! The fretted family (bass and guitar share it: the same left and right hands). Step P1 holds the pieces that move
//! from `lm-modeling::control`: the placement costs ([`cost`]), the chord solver ([`chord`]) and the strum planner
//! ([`strum`]). The planner (horizon, techniques, actions) comes with steps P2 to P5.

pub mod action;
pub mod bass;
pub mod body;
pub mod chord;
pub mod cost;
pub mod snapshot;
pub mod strum;
pub mod technique;

/// The most strings a setup can have: the string sets are `u32` masks. A setup with more open strings is cut to this
/// many (the extra ones are ignored), in every build: the masks never shift by 32 or more.
pub const MAX_STRINGS: usize = 32;

/// The physical setup of a fretted instrument: the open strings' keys (index 0 the lowest string), the capo, the last
/// fret, and the hand's span (frets from the window's lowest to its highest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrettedSetup<'a> {
    /// The open strings' MIDI keys, index 0 the lowest. At most [`MAX_STRINGS`] are used; the rest are ignored.
    pub open: &'a [u8],
    /// The capo's fret (0 for none); fret numbers count from it.
    pub capo: u8,
    /// The last fret (21 on a guitar, 20 on a bass).
    pub frets: u8,
    /// The hand's span in frets (4 or 5 in practice).
    pub span: u8,
}

impl FrettedSetup<'_> {
    /// Number of strings in use: the open strings, saturated at [`MAX_STRINGS`].
    pub fn strings(&self) -> usize {
        self.open.len().min(MAX_STRINGS)
    }

    /// The fret of `key` on string `s` counted from the capo, `None` when out of the fret range.
    pub fn rel(&self, s: usize, key: u8) -> Option<u8> {
        let base = i32::from(self.open[s]) + i32::from(self.capo);
        let f = i32::from(key) - base;
        (0..=i32::from(self.frets)).contains(&f).then_some(f as u8)
    }

    /// Bit set of the strings that can sound `key` at some fret (open or fretted, from the capo). Bit `s` is string `s`
    /// (at most 32 strings, see [`MAX_STRINGS`]).
    pub fn strings_for(&self, key: u8) -> u32 {
        (0..self.strings()).filter(|&s| self.rel(s, key).is_some()).fold(0, |m, s| m | (1u32 << s))
    }
}

/// Where one key of a chord was placed: the string (element index) and the fret counted from the capo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    /// The string, index 0 the lowest.
    pub string: u8,
    /// The fret counted from the capo (0 = open).
    pub fret: u8,
}

/// The owned geometry of a fretted instrument: a `Copy` setup a family can hold (the borrowed [`FrettedSetup`] is made
/// from it on each call). Strings beyond [`MAX_STRINGS`] are cut, as in [`FrettedSetup::strings`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrettedGeometry {
    /// The open strings' keys, index 0 the lowest; only the first `strings` are used.
    pub open: [u8; MAX_STRINGS],
    /// Number of strings in use.
    pub strings: u8,
    /// The capo's fret (0 for none).
    pub capo: u8,
    /// The last fret.
    pub frets: u8,
    /// The hand's span in frets (the most the hand may cover; the physical limit of a position is `physical_span`).
    pub span: u8,
    /// The distance from the nut of fret `n`, millimetres, for `n` below [`FRET_TABLE`]: `scale * (1 - 2^(-n/12))`, computed
    /// once when the geometry is made (the scale length is private: change it with [`FrettedGeometry::with_scale_mm`]).
    fret_mm: [f32; FRET_TABLE],
    /// The scale length in millimetres (a 34-inch bass by default).
    scale_mm: f32,
    /// The reach the span cache was made for, and the span of each window for it (see [`FrettedGeometry::cache_reach`]).
    cached_reach: f32,
    span_cache: [u8; FRET_TABLE],
}

/// The frets whose distance from the nut is tabled (a bass has 20 or 24; a capo adds to the count).
pub const FRET_TABLE: usize = 64;

/// The default scale length (34 inches).
pub const DEFAULT_SCALE_MM: f32 = 864.0;

impl FrettedGeometry {
    /// The geometry of `open` (index 0 the lowest), at most [`MAX_STRINGS`] of them.
    pub fn new(open: &[u8], capo: u8, frets: u8, span: u8) -> Self {
        let mut o = [0u8; MAX_STRINGS];
        let n = open.len().min(MAX_STRINGS);
        o[..n].copy_from_slice(&open[..n]);
        let mut g = Self {
            open: o,
            strings: n as u8,
            capo,
            frets,
            span: span.max(1),
            fret_mm: [0.0; FRET_TABLE],
            scale_mm: DEFAULT_SCALE_MM,
            cached_reach: f32::NAN,
            span_cache: [0; FRET_TABLE],
        };
        g.fill_table();
        g
    }

    /// Fix the physical reach the per-window spans are read for: the span of every window from 0 to the last fret is
    /// computed once here (a family calls it when its profile is set), so a decision reads a table, not a loop.
    pub fn cache_reach(&mut self, reach_mm: f32) {
        self.cached_reach = reach_mm;
        for lo in 0..FRET_TABLE {
            self.span_cache[lo] = self.physical_span_uncached(lo as u8, reach_mm);
        }
    }

    /// The scale length of the geometry, millimetres.
    pub fn scale_mm(&self) -> f32 {
        self.scale_mm
    }

    /// The same geometry on a scale of `mm` (the fret table is rebuilt).
    pub fn with_scale_mm(mut self, mm: f32) -> Self {
        self.scale_mm = mm;
        self.fill_table();
        // the spans of a cached reach depend on the scale: recompute them for the same reach
        if self.cached_reach.is_finite() {
            let r = self.cached_reach;
            self.cache_reach(r);
        }
        self
    }

    fn fill_table(&mut self) {
        for (n, d) in self.fret_mm.iter_mut().enumerate() {
            *d = self.scale_mm * (1.0 - 2.0f32.powf(-(n as f32) / 12.0));
        }
    }

    /// The distance of fret `n` (counted from the nut) from the nut, in millimetres: from the table, or computed past it.
    fn dist_mm(&self, n: u32) -> f32 {
        match self.fret_mm.get(n as usize) {
            Some(d) => *d,
            None => self.scale_mm * (1.0 - 2.0f32.powf(-(n as f32) / 12.0)),
        }
    }

    /// The most frets a hand can cover from fret `lo` (counted from the capo) without stretching beyond `reach_mm`: the
    /// largest `k` up to `span` with the distance from `lo` to `lo + k` at most `reach_mm`, and at least one. This is the
    /// HARD limit of section 4.2: a candidate window never covers more. The fret spacing is the geometry's scale length.
    pub fn physical_span(&self, lo: u8, reach_mm: f32) -> u8 {
        if reach_mm == self.cached_reach && usize::from(lo) < FRET_TABLE {
            return self.span_cache[usize::from(lo)];
        }
        self.physical_span_uncached(lo, reach_mm)
    }

    fn physical_span_uncached(&self, lo: u8, reach_mm: f32) -> u8 {
        let base = u32::from(self.capo) + u32::from(lo);
        let mut k = 1u8;
        while k < self.span && u32::from(lo) + u32::from(k) < u32::from(self.frets) {
            let d = self.dist_mm(base + u32::from(k) + 1) - self.dist_mm(base);
            if d > reach_mm {
                break;
            }
            k += 1;
        }
        k
    }

    /// The borrowed setup the placement functions take.
    pub fn setup(&self) -> FrettedSetup<'_> {
        FrettedSetup {
            open: &self.open[..usize::from(self.strings)],
            capo: self.capo,
            frets: self.frets,
            span: self.span,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fretted::strum::{Direction, StrumConfig, StrumPluck, plan};

    #[test]
    fn more_than_32_strings_saturate_in_every_build() {
        let open = vec![40u8; 40];
        let setup = FrettedSetup { open: &open, capo: 0, frets: 20, span: 4 };
        assert_eq!(setup.strings(), MAX_STRINGS, "the setup is cut to the mask width");
        // no shift reaches 32 bits: the masks hold the first 32 strings only
        assert_eq!(setup.strings_for(40), u32::MAX);
        assert_eq!(setup.rel(31, 40), Some(0));
        // the strum planner ignores the rest and never shifts by 32
        let mut out = [StrumPluck { string: 0, offset_s: 0.0, velocity: 0.0, muted: false }; 40];
        let cfg = StrumConfig { ghost: true, ..StrumConfig::default() };
        let n = plan(&cfg, Direction::Down, 40, u32::MAX, 0.8, &mut out);
        assert_eq!(n, 32, "at most 32 strings are planned");
        assert!(out[..n].iter().all(|p| usize::from(p.string) < MAX_STRINGS));
        let n = plan(&cfg, Direction::Up, 40, 0, 0.8, &mut out);
        assert_eq!(n, 32, "a ghost stroke grazes every string of the 32");
    }

    #[test]
    fn a_setup_of_normal_size_is_unchanged() {
        let open = [28u8, 33, 38, 43];
        let setup = FrettedSetup { open: &open, capo: 0, frets: 20, span: 4 };
        assert_eq!(setup.strings(), 4);
        // key 33: string 0 at fret 5 and string 1 open
        assert_eq!(setup.strings_for(33), 0b0011);
    }
}
