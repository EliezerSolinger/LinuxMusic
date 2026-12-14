//! Dead-spot infrastructure: extra loss at the fretted end per fret (off by default).
//!
//! A dead spot is a fret where a partial of the note sits at a structural resonance of the neck: the neck's
//! conductance there takes energy from the string and the note dies early (Fleischer & Zwicker 1998; Fleischer
//! 1999 "Dead Spots of Electric Basses I", 2000 "II"; the decay time is inversely related to the neck's
//! conductance at the fret). The neck's modes have fixed frequencies; the fret sets how strongly each mode couples
//! (its mode shape at that fret). So the table is per neck mode: a frequency, a quality, and a depth for each fret.
//! The fretted end then has a notch of `depth` at each mode frequency: a partial that lands there loses that share
//! of its wave at every bounce. The notch is `1 - depth * bandpass` with a unit-peak bandpass, which is passive
//! for `depth` in `0 ..= 1` (the magnitude is `sqrt(((1 - d)^2 + x^2) / (1 + x^2)) <= 1`).
//!
//! Nothing here is enabled unless a table is given in [`StringParams::dead_spots`](super::StringParams): no real
//! bass was measured. [`FLEISCHER_STYLE_EXAMPLE`] is only data showing the shape of the thing.

use crate::numeric::flush64;

/// Highest fret a table has an entry for (index 0 is the open string).
pub const MAX_FRET: usize = 24;
/// Most neck modes in a table.
pub const MAX_NECK_MODES: usize = 4;

/// One neck mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NeckMode {
    /// Frequency, Hz.
    pub hz: f32,
    /// Quality factor of the loss notch (`hz / bandwidth`).
    pub q: f32,
    /// Notch depth `0 ..= 1` at each fret (index 0 open string).
    pub depth: [f32; MAX_FRET + 1],
}

impl NeckMode {
    /// A mode with no effect.
    pub const NONE: NeckMode = NeckMode { hz: 0.0, q: 10.0, depth: [0.0; MAX_FRET + 1] };
}

/// Per-fret extra-loss table of a neck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeadSpotTable {
    /// Name of the neck it describes.
    pub name: &'static str,
    /// The modes (only the first `modes_used` count).
    pub modes: [NeckMode; MAX_NECK_MODES],
    /// How many entries of `modes` are used.
    pub modes_used: u8,
}

const fn bump(centre: usize, peak: f32, width: f32) -> [f32; MAX_FRET + 1] {
    let mut d = [0.0; MAX_FRET + 1];
    let mut i = 0;
    while i <= MAX_FRET {
        let x = (i as f32 - centre as f32) / width;
        // a bump of 1 / (1 + x^4) (no exp in a const fn), cut to nothing beyond three widths
        if x < 3.0 && x > -3.0 {
            d[i] = peak / (1.0 + x * x * x * x);
        }
        i += 1;
    }
    d
}

/// **Illustrative data only, not a measurement of any bass and not enabled anywhere.** The shape follows what
/// Fleischer reports qualitatively: a few neck modes (the first bending modes lie roughly in the low hundreds of
/// Hz **[guess]**) and, per fret, a coupling that is large at some frets and small at others, so the dead spot sits
/// at a few frets (the 6th to 8th for the first mode here **[guess]**). The numbers are made up to exercise the
/// machinery.
pub static FLEISCHER_STYLE_EXAMPLE: DeadSpotTable = DeadSpotTable {
    name: "Fleischer-style example (illustrative, not measured)",
    modes: [
        NeckMode { hz: 165.0, q: 14.0, depth: bump(7, 0.55, 1.5) },
        NeckMode { hz: 330.0, q: 18.0, depth: bump(11, 0.35, 1.5) },
        NeckMode::NONE,
        NeckMode::NONE,
    ],
    modes_used: 2,
};

/// A direct-form-I bandpass (RBJ, constant 0 dB peak) in `f64`.
#[derive(Clone, Copy, Debug, Default)]
struct Bp {
    depth: f64,
    b0: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

/// The fretted end's neck absorber: the notches of one fret. Bypassed exactly while no mode has depth.
#[derive(Clone, Copy, Debug)]
pub struct EndAbsorber {
    bp: [Bp; MAX_NECK_MODES],
    n: usize,
}

impl EndAbsorber {
    /// Off.
    pub const fn off() -> Self {
        Self { bp: [Bp { depth: 0.0, b0: 0.0, a1: 0.0, a2: 0.0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }; MAX_NECK_MODES], n: 0 }
    }

    /// True while a notch is active.
    pub fn is_on(&self) -> bool {
        self.n > 0
    }

    /// Set the notches for `fret` of `table` (`None` or no depth: off); keeps the filters' state for a fret
    /// change. The total depth is limited to 1 (passivity).
    pub fn set(&mut self, table: Option<&DeadSpotTable>, fret: u8, fs: f64) {
        let Some(t) = table else {
            self.n = 0;
            return;
        };
        let fret = (fret as usize).min(MAX_FRET);
        let mut n = 0;
        let mut total = 0.0f64;
        for m in t.modes.iter().take((t.modes_used as usize).min(MAX_NECK_MODES)) {
            let d = f64::from(m.depth[fret]).clamp(0.0, 1.0);
            if d < 1e-4 || f64::from(m.hz) <= 0.0 || f64::from(m.hz) >= 0.45 * fs {
                continue;
            }
            let w0 = core::f64::consts::TAU * f64::from(m.hz) / fs;
            let alpha = libm::sin(w0) / (2.0 * f64::from(m.q).max(0.5));
            let a0 = 1.0 + alpha;
            let prev = self.bp[n];
            self.bp[n] = Bp { depth: d, b0: alpha / a0, a1: -2.0 * libm::cos(w0) / a0, a2: (1.0 - alpha) / a0, ..prev };
            total += d;
            n += 1;
        }
        if total > 1.0 {
            for b in &mut self.bp[..n] {
                b.depth /= total;
            }
        }
        if n == 0 {
            // forget the old state: the next fret starts clean
            self.bp = Self::off().bp;
        }
        self.n = n;
    }

    /// Silence the filters.
    pub fn reset(&mut self) {
        let n = self.n;
        for b in &mut self.bp {
            b.x1 = 0.0;
            b.x2 = 0.0;
            b.y1 = 0.0;
            b.y2 = 0.0;
        }
        self.n = n;
    }

    /// One sample: `x - sum depth_i bandpass_i(x)`. Never call it while off (the caller bypasses).
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let xd = f64::from(x);
        let mut out = xd;
        for b in &mut self.bp[..self.n] {
            // bandpass: (alpha, 0, -alpha) / (1 + alpha, -2 cos, 1 - alpha)
            let y = flush64(b.b0 * (xd - b.x2) - b.a1 * b.y1 - b.a2 * b.y2);
            b.x2 = b.x1;
            b.x1 = xd;
            b.y2 = b.y1;
            b.y1 = y;
            out -= b.depth * y;
        }
        out as f32
    }
}
