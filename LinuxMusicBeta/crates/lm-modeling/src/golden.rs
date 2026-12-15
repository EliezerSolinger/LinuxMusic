//! The golden-render harness (docs/lm-modeling-architecture.md 3.5).
//!
//! A model renders a fixed phrase; the result is reduced to a [`GoldenRecord`] (the model's `revision`, an exact
//! hash of the samples and a 16-band spectral fingerprint) and compared with the record stored in a golden file.
//! The policy keeps the sound honest:
//!
//! * same revision, same sound: pass; same revision, different sound: **fail**, even with `LM_BLESS=1` (the model
//!   changed without saying so);
//! * higher revision than the golden: fail until re-blessed with `LM_BLESS=1`, which writes the new golden;
//! * lower revision than the golden: fail (the revision never goes back);
//! * no golden file: fail until blessed.
//!
//! "Same sound" is an equal sample hash, or a spectral fingerprint within [`DEFAULT_TOLERANCE_DB`] (so a 1-ulp
//! difference between CPUs does not break CI while any audible change does).

use std::path::Path;

use crate::chain::{ChainOps, ChainOut};

/// Environment variable that re-blesses goldens.
pub const BLESS_ENV: &str = "LM_BLESS";
/// Largest per-band difference, in dB, still considered the same sound.
pub const DEFAULT_TOLERANCE_DB: f32 = 0.01;
/// Bands of the spectral fingerprint.
pub const BANDS: usize = 16;

/// One event of a phrase.
#[derive(Clone, Copy, Debug)]
pub enum PhraseEvent<G> {
    /// Start a note.
    On {
        /// Element (string, key).
        element: usize,
        /// Pitch in Hz.
        hz: f32,
        /// The exciter gesture.
        gesture: G,
    },
    /// Release a note.
    Off {
        /// Element.
        element: usize,
        /// Release velocity.
        velocity: f32,
    },
}

/// A phrase: events at frame positions (any order; stable for equal frames) and a total length.
#[derive(Clone, Debug)]
pub struct Phrase<G> {
    /// `(frame, event)` pairs.
    pub events: Vec<(usize, PhraseEvent<G>)>,
    /// Frames to render.
    pub frames: usize,
}

/// Render a phrase through a chain, in host blocks of `block` frames (events are applied exactly at their frame:
/// a block is cut at each event). Mono pickup output; the chain should have been built at the same rate that is
/// passed to [`record`].
pub fn render_phrase<C: ChainOps>(chain: &mut C, phrase: &Phrase<C::Gesture>, block: usize) -> Vec<f32> {
    let block = block.max(1);
    let mut out = vec![0.0f32; phrase.frames];
    let mut events: Vec<&(usize, PhraseEvent<C::Gesture>)> = phrase.events.iter().collect();
    events.sort_by_key(|e| e.0);
    let mut next = 0;
    let mut pos = 0;
    while pos < phrase.frames {
        while next < events.len() && events[next].0 <= pos {
            match events[next].1 {
                PhraseEvent::On { element, hz, gesture } => chain.note_on(element, hz, &gesture),
                PhraseEvent::Off { element, velocity } => chain.note_off(element, velocity),
            }
            next += 1;
        }
        let mut end = (pos + block).min(phrase.frames);
        if let Some(e) = events.get(next) {
            end = end.min(e.0.max(pos + 1));
        }
        chain.render(&mut ChainOut { pickup: &mut out[pos..end], mics: &mut [] });
        pos = end;
    }
    out
}

/// What the golden file stores about a render.
#[derive(Clone, Debug, PartialEq)]
pub struct GoldenRecord {
    /// Revision of the model preset.
    pub revision: u16,
    /// Number of frames.
    pub frames: usize,
    /// FNV-1a 64 of the sample bit patterns (negative zero folded to zero).
    pub hash: u64,
    /// Band energies in dB (re 1, floor -120), log-spaced 40 Hz to 16 kHz.
    pub bands: [f32; BANDS],
}

/// Hash of the samples.
pub fn hash_samples(x: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in x {
        let v = if v == 0.0 { 0.0f32 } else { v };
        for b in v.to_bits().to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// In-place radix-2 FFT (`re.len()` a power of two), f64, `libm` trigonometry.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * core::f64::consts::PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (libm::sin(ang * k as f64), libm::cos(ang * k as f64));
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// The 16-band fingerprint: Hann-windowed whole-render spectrum, power summed in log-spaced bands, in dB.
pub fn band_fingerprint(x: &[f32], rate_hz: f32) -> [f32; BANDS] {
    let n = x.len().next_power_of_two().clamp(1024, 1 << 18);
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    let m = x.len().min(n);
    for (i, v) in x.iter().take(m).enumerate() {
        let w = 0.5 - 0.5 * libm::cos(2.0 * core::f64::consts::PI * i as f64 / m.max(2) as f64);
        re[i] = f64::from(*v) * w;
    }
    fft(&mut re, &mut im);
    let (lo, hi) = (40.0f64, 16_000.0f64.min(f64::from(rate_hz) * 0.45));
    let step = libm::pow(hi / lo, 1.0 / BANDS as f64);
    let mut out = [-120.0f32; BANDS];
    for (b, o) in out.iter_mut().enumerate() {
        let f0 = lo * libm::pow(step, b as f64);
        let f1 = f0 * step;
        let k0 = (f0 * n as f64 / f64::from(rate_hz)).floor() as usize;
        let k1 = ((f1 * n as f64 / f64::from(rate_hz)).floor() as usize).max(k0 + 1).min(n / 2);
        let mut p = 0.0;
        for k in k0..k1 {
            p += re[k] * re[k] + im[k] * im[k];
        }
        p /= (m.max(1) * m.max(1)) as f64;
        *o = (10.0 * libm::log10(p + 1e-12)).max(-120.0) as f32;
    }
    out
}

/// Reduce a render to its record.
pub fn record(revision: u16, samples: &[f32], rate_hz: f32) -> GoldenRecord {
    GoldenRecord {
        revision,
        frames: samples.len(),
        hash: hash_samples(samples),
        bands: band_fingerprint(samples, rate_hz),
    }
}

impl GoldenRecord {
    /// Largest per-band difference in dB.
    pub fn distance_db(&self, other: &Self) -> f32 {
        self.bands.iter().zip(&other.bands).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    /// Same sound: equal hash, or equal length and spectral distance within `tol_db`.
    pub fn same_sound(&self, other: &Self, tol_db: f32) -> bool {
        self.frames == other.frames && (self.hash == other.hash || self.distance_db(other) <= tol_db)
    }

    /// The golden file text.
    pub fn to_text(&self) -> String {
        let bands: Vec<String> = self.bands.iter().map(|b| format!("{b:.4}")).collect();
        format!(
            "revision={}\nframes={}\nhash={:016x}\nbands={}\n",
            self.revision,
            self.frames,
            self.hash,
            bands.join(",")
        )
    }

    /// Parse the golden file text.
    pub fn parse(s: &str) -> Option<Self> {
        let (mut rev, mut frames, mut hash, mut bands) = (None, None, None, None);
        for line in s.lines() {
            let (k, v) = line.split_once('=')?;
            match k {
                "revision" => rev = v.parse().ok(),
                "frames" => frames = v.parse().ok(),
                "hash" => hash = u64::from_str_radix(v, 16).ok(),
                "bands" => {
                    let b: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                    bands = <[f32; BANDS]>::try_from(b).ok();
                }
                _ => {}
            }
        }
        Some(Self { revision: rev?, frames: frames?, hash: hash?, bands: bands? })
    }
}

/// What the harness decided.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// Matches the golden.
    Match,
    /// Write the new record (blessing accepted).
    Bless,
    /// Failure, with the message for the developer.
    Fail(String),
}

/// The pure policy (see the module doc): no files, no environment.
pub fn decide(golden: Option<&GoldenRecord>, new: &GoldenRecord, bless: bool, tol_db: f32) -> Verdict {
    let Some(g) = golden else {
        return if bless {
            Verdict::Bless
        } else {
            Verdict::Fail(format!("no golden render yet (revision {}): run once with {BLESS_ENV}=1", new.revision))
        };
    };
    if new.revision < g.revision {
        return Verdict::Fail(format!("the revision went back: {} < golden {}", new.revision, g.revision));
    }
    let same = new.same_sound(g, tol_db);
    if new.revision == g.revision {
        return if same {
            Verdict::Match
        } else {
            Verdict::Fail(format!(
                "the sound changed but the revision is still {}: bump `revision`, then re-bless with {BLESS_ENV}=1 \
                 (spectral distance {:.3} dB, frames {} vs {})",
                g.revision,
                new.distance_db(g),
                new.frames,
                g.frames
            ))
        };
    }
    if bless {
        Verdict::Bless
    } else {
        Verdict::Fail(format!(
            "the revision is {} and the golden is at {}: re-bless with {BLESS_ENV}=1 (sound {})",
            new.revision,
            g.revision,
            if same { "unchanged" } else { "changed" }
        ))
    }
}

/// Check a render against `dir/<key>.golden`. With `LM_BLESS=1` writes the golden when the policy allows.
pub fn check_golden(dir: &Path, key: &str, revision: u16, samples: &[f32], rate_hz: f32) -> Result<(), String> {
    check_golden_with(dir, key, revision, samples, rate_hz, std::env::var_os(BLESS_ENV).is_some_and(|v| v == "1"))
}

/// [`check_golden`] with the blessing decided by the caller.
pub fn check_golden_with(
    dir: &Path,
    key: &str,
    revision: u16,
    samples: &[f32],
    rate_hz: f32,
    bless: bool,
) -> Result<(), String> {
    if samples.iter().any(|v| !v.is_finite()) {
        return Err(format!("{key}: the render has non-finite samples"));
    }
    let path = dir.join(format!("{key}.golden"));
    let new = record(revision, samples, rate_hz);
    let old = match std::fs::read_to_string(&path) {
        Ok(t) => Some(GoldenRecord::parse(&t).ok_or_else(|| format!("{key}: unreadable golden {}", path.display()))?),
        Err(_) => None,
    };
    match decide(old.as_ref(), &new, bless, DEFAULT_TOLERANCE_DB) {
        Verdict::Match => Ok(()),
        Verdict::Bless => {
            std::fs::create_dir_all(dir).map_err(|e| format!("{key}: {e}"))?;
            // a re-bless records how far the sound moved and from which revision (the size of the move is the evidence the
            // change was only the intended one)
            let mut text = new.to_text();
            if let Some(o) = &old {
                text.push_str(&format!("from_revision={}\ndelta_db={:.3}\n", o.revision, new.distance_db(o)));
            }
            std::fs::write(&path, text).map_err(|e| format!("{key}: {e}"))
        }
        Verdict::Fail(m) => Err(format!("{key}: {m}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain::test_stages::{Hit, TestChain, params};
    use crate::rate::SampleRate;

    fn rec(rev: u16, x: &[f32]) -> GoldenRecord {
        record(rev, x, 48_000.0)
    }
    fn tone(f: f32, n: usize, a: f32) -> Vec<f32> {
        (0..n).map(|i| a * libm::sinf(2.0 * core::f32::consts::PI * f * i as f32 / 48_000.0)).collect()
    }

    #[test]
    fn record_roundtrips_through_text() {
        let r = rec(7, &tone(440.0, 4800, 0.5));
        assert_eq!(GoldenRecord::parse(&r.to_text()).map(|p| p.hash), Some(r.hash));
        let p = GoldenRecord::parse(&r.to_text()).unwrap();
        assert_eq!((p.revision, p.frames), (7, 4800));
        assert!(p.distance_db(&r) < 1e-3);
        assert!(GoldenRecord::parse("garbage").is_none());
    }

    #[test]
    fn hash_is_deterministic_and_sensitive_to_one_ulp() {
        let a = tone(220.0, 1000, 0.3);
        let mut b = a.clone();
        assert_eq!(hash_samples(&a), hash_samples(&b));
        b[500] = f32::from_bits(b[500].to_bits() + 1);
        assert_ne!(hash_samples(&a), hash_samples(&b));
        assert_eq!(hash_samples(&[0.0]), hash_samples(&[-0.0]));
    }

    #[test]
    fn fingerprint_finds_the_band_of_a_tone_and_the_level() {
        let b = band_fingerprint(&tone(1000.0, 16_384, 0.5), 48_000.0);
        let peak = b.iter().cloned().fold(f32::MIN, f32::max);
        let i = b.iter().position(|v| *v == peak).unwrap();
        // 40 Hz .. 16 kHz over 16 bands: 1 kHz falls in band 8 (a factor 1.45 per band: 40 * 1.45^8 = 782..1135)
        assert_eq!(i, 8, "{b:?}");
        assert!(b[0] < peak - 40.0);
        // louder by 6 dB moves every band by 6 dB
        let b2 = band_fingerprint(&tone(1000.0, 16_384, 1.0), 48_000.0);
        assert!((b2[8] - b[8] - 6.02).abs() < 0.05);
    }

    #[test]
    fn policy_covers_every_case() {
        let x = tone(300.0, 4800, 0.4);
        let y = tone(300.0, 4800, 0.5); // 1.9 dB louder
        let g = rec(1, &x);
        let same = rec(1, &x);
        let changed = rec(1, &y);
        let bumped_same = rec(2, &x);
        let bumped_changed = rec(2, &y);
        let tol = DEFAULT_TOLERANCE_DB;
        assert_eq!(decide(Some(&g), &same, false, tol), Verdict::Match);
        assert_eq!(decide(Some(&g), &same, true, tol), Verdict::Match, "blessing an unchanged sound is a no-op");
        for bless in [false, true] {
            assert!(
                matches!(decide(Some(&g), &changed, bless, tol), Verdict::Fail(m) if m.contains("bump")),
                "bless={bless}"
            );
        }
        assert!(matches!(decide(Some(&g), &bumped_changed, false, tol), Verdict::Fail(m) if m.contains("re-bless")));
        assert_eq!(decide(Some(&g), &bumped_changed, true, tol), Verdict::Bless);
        assert_eq!(decide(Some(&g), &bumped_same, true, tol), Verdict::Bless);
        assert!(matches!(decide(Some(&rec(3, &x)), &g, true, tol), Verdict::Fail(m) if m.contains("went back")));
        assert!(matches!(decide(None, &g, false, tol), Verdict::Fail(m) if m.contains("no golden")));
        assert_eq!(decide(None, &g, true, tol), Verdict::Bless);
    }

    #[test]
    fn a_length_change_is_a_sound_change() {
        let a = rec(1, &tone(300.0, 4800, 0.4));
        let b = rec(1, &tone(300.0, 4801, 0.4));
        assert!(!a.same_sound(&b, 100.0));
    }

    #[test]
    fn the_tolerance_absorbs_a_ulp_but_not_a_gain_change() {
        let x = tone(300.0, 4800, 0.4);
        let mut y = x.clone();
        y[100] = f32::from_bits(y[100].to_bits() + 1);
        let (a, b) = (rec(1, &x), rec(1, &y));
        assert_ne!(a.hash, b.hash);
        assert!(a.same_sound(&b, DEFAULT_TOLERANCE_DB));
        let loud: Vec<f32> = x.iter().map(|v| v * 1.01).collect(); // +0.086 dB
        assert!(!a.same_sound(&rec(1, &loud), DEFAULT_TOLERANCE_DB));
    }

    #[test]
    fn files_are_written_only_when_the_policy_allows() {
        let dir = std::env::temp_dir().join(format!("lm-golden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let x = tone(300.0, 4800, 0.4);
        let y = tone(300.0, 4800, 0.5);
        assert!(check_golden_with(&dir, "m", 1, &x, 48_000.0, false).is_err(), "no golden, no bless");
        assert!(check_golden_with(&dir, "m", 1, &x, 48_000.0, true).is_ok());
        assert!(check_golden_with(&dir, "m", 1, &x, 48_000.0, false).is_ok());
        assert!(check_golden_with(&dir, "m", 1, &y, 48_000.0, true).is_err(), "bless cannot hide a change");
        assert!(check_golden_with(&dir, "m", 1, &x, 48_000.0, false).is_ok(), "the golden is untouched");
        assert!(check_golden_with(&dir, "m", 2, &y, 48_000.0, false).is_err());
        assert!(check_golden_with(&dir, "m", 2, &y, 48_000.0, true).is_ok());
        assert!(check_golden_with(&dir, "m", 2, &y, 48_000.0, false).is_ok());
        assert!(check_golden_with(&dir, "m", 2, &[f32::NAN], 48_000.0, true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_phrase_applies_events_at_their_frame_whatever_the_block_size() {
        let phrase = Phrase {
            events: vec![
                (100, PhraseEvent::On { element: 0, hz: 110.0, gesture: Hit { velocity: 0.5 } }),
                (10, PhraseEvent::On { element: 0, hz: 110.0, gesture: Hit { velocity: 1.0 } }),
                (300, PhraseEvent::Off { element: 0, velocity: 0.0 }),
            ],
            frames: 500,
        };
        let go = |block: usize| {
            let mut c = TestChain::new(&params(1, 0.0), SampleRate::new(48_000.0));
            render_phrase(&mut c, &phrase, block)
        };
        let a = go(64);
        assert_eq!((a[10], a[100]), (1.0, 0.5));
        assert_eq!(a.iter().filter(|v| **v != 0.0).count(), 2);
        assert_eq!(a, go(7));
        assert_eq!(a, go(500));
        assert_eq!(a.len(), 500);
    }
}
