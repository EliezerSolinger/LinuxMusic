//! The tremolo bridge (control/tremolo.rs): arm to tension to pitch, friction, the driver.

use lm_modeling::control::tremolo::*;
use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::{SampleRate, Stage};
const FS: f32 = 48_000.0;
/// Every string at 70 N (a common set), the standard guitar: E2 A2 D3 G3 B3 E4, scale 648 mm
const SCALE: f32 = 0.648;
const TENSION: f32 = 70.0;

fn guitar() -> Vec<TremoloString> {
    [82.41, 110.0, 146.83, 196.0, 246.94, 329.63]
        .iter()
        .map(|&f| TremoloString::from_tension(f, SCALE, TENSION, 1.0))
        .collect()
}

fn bridge() -> TremoloBridge {
    TremoloBridge::new(guitar(), TremoloConfig::default(), FS)
}

/// Settle the arm at `pos` (the arm's motion and the friction both come to rest)
fn settle(b: &mut TremoloBridge, pos: f32) {
    b.set_arm(pos);
    b.advance(FS as usize * 2);
}

#[test]
fn mersenne_tension_is_recovered_from_the_density() {
    let s = TremoloString::from_tension(82.41, SCALE, TENSION, 1.0);
    assert!((s.tension_n() - TENSION).abs() < 1e-3);
    assert!(s.linear_density_kg_m > 5.5e-3 && s.linear_density_kg_m < 6.5e-3, "E2 wound-class density");
}

#[test]
fn no_arm_no_change() {
    let mut b = bridge();
    b.advance(1000);
    for i in 0..6 {
        assert_eq!(b.pitch_hz(i), guitar()[i].open_hz);
        assert_eq!(b.cents(i), 0.0);
    }
}

#[test]
fn dive_and_raise_curves_are_monotone() {
    let mut b = bridge();
    let mut last = [f32::NEG_INFINITY; 6];
    // from a full dive to a full raise: each string's pitch only rises
    for step in 0..=40 {
        let pos = -1.0 + 2.0 * step as f32 / 40.0;
        settle(&mut b, pos);
        for (i, l) in last.iter_mut().enumerate() {
            let c = b.cents(i);
            assert!(c >= *l - 1e-3, "string {i} at arm {pos}: {c} after {l}");
            *l = c;
        }
    }
    settle(&mut b, -1.0);
    assert!(b.cents(0) < 0.0, "a dive pulls the pitch down");
    settle(&mut b, 1.0);
    assert!(b.cents(0) > 0.0, "a raise lifts it");
}

#[test]
fn low_strings_move_more_than_high_ones_for_the_same_arm() {
    // physics: for one block travel and equal tensions, the ratio change goes as 1 / f^2 (dT/T = (E/rho) mu delta
    // / (2 T L) with mu / T = 1 / (2 L f)^2 ... so the relative change is ~ 1 / (L^3 f^2)): E2 against E4 about
    // 18 times in cents at the default travel
    let mut b = bridge();
    settle(&mut b, -1.0);
    let low = b.cents(0);
    let high = b.cents(5);
    assert!(low.abs() > 4.0 * high.abs(), "E2 {low} cents, E4 {high} cents");
    assert!(low > -260.0 && low < -150.0, "a full dive on E2 is about two semitones: {low}");
    // monotone in frequency
    let all: Vec<f32> = (0..6).map(|i| b.cents(i)).collect();
    assert!(all.windows(2).all(|w| w[0].abs() > w[1].abs()), "low detunes first: {all:?}");
}

#[test]
fn a_fretted_note_moves_more_in_cents_than_the_open_string() {
    // the same string at fret 12 (sounding half the length): more cents, the stiffer shorter string
    let mut b = bridge();
    settle(&mut b, -1.0);
    let open = b.cents(0);
    b.set_base(0, 82.41 * 2.0);
    let fretted = b.cents(0);
    assert!(fretted.abs() > open.abs(), "open {open} fretted {fretted}");
}

#[test]
fn the_block_returns_to_zero_within_the_friction_band() {
    let mut b = bridge();
    settle(&mut b, -1.0);
    assert!(b.cents(0) < -150.0);
    // release: the arm comes back to rest; the block rests within the friction band of zero
    settle(&mut b, 0.0);
    let tol = b.config().friction;
    assert!(b.block().abs() <= tol + 1e-6, "block {} within {tol}", b.block());
    // the residual pitch is what the band allows: about 4 cents on the low E at the default friction
    let residual = b.cents(0).abs();
    assert!(residual < 6.0, "residual {residual} cents");
}

#[test]
fn with_no_friction_the_block_returns_exactly() {
    let cfg = TremoloConfig { friction: 0.0, ..TremoloConfig::default() };
    let mut b = TremoloBridge::new(guitar(), cfg, FS);
    settle(&mut b, -0.7);
    settle(&mut b, 0.0);
    assert!(b.block().abs() < 1e-6, "block {}", b.block());
    assert!(b.cents(0).abs() < 1e-3);
}

#[test]
fn the_friction_holds_the_block_while_the_arm_moves_inside_the_band() {
    let mut b = bridge();
    settle(&mut b, -0.5);
    let held = b.block();
    // a small move, inside the band: the block does not follow
    settle(&mut b, -0.5 + 0.01);
    assert!((b.block() - held).abs() < 1e-6, "held {held} now {}", b.block());
}

#[test]
fn a_string_slack_at_the_limit_stays_finite() {
    // a huge displacement on a short fretted string: the tension change is clamped, no NaN
    let mut b = TremoloBridge::new(guitar(), TremoloConfig { full_travel_m: 5.0e-3, ..TremoloConfig::default() }, FS);
    b.set_base(0, 82.41 * 2.0f32.powf(21.0 / 12.0));
    settle(&mut b, -1.0);
    let hz = b.pitch_hz(0);
    assert!(hz.is_finite() && hz > 0.0, "pitch {hz}");
}

#[test]
fn drive_pushes_a_changed_pitch_only() {
    let p = StringParams {
        pitch_hz: 82.41,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.648,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    let mut w = Waveguide::new(&p, SampleRate::new(FS));
    let mut b = bridge();
    let open = b.drive(0, &mut w);
    assert!((open - 82.41).abs() < 1e-3, "the open pitch first");
    settle(&mut b, -1.0);
    let dived = b.drive(0, &mut w);
    assert!(dived < open, "the drive follows the dive: {dived} < {open}");
    assert_eq!(b.drive(0, &mut w), dived, "no change, no new pitch");
}

fn waveguide_82() -> Waveguide {
    let p = StringParams {
        pitch_hz: 82.41,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.648,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    Waveguide::new(&p, SampleRate::new(FS))
}

#[test]
fn drive_out_of_range_string_is_ignored_not_a_panic() {
    // the audit's crash: the last-pitch table was indexed before the pitch guard
    let mut b = bridge();
    let mut w = waveguide_82();
    assert_eq!(b.drive(6, &mut w), 0.0, "no such string: no pitch");
    assert_eq!(b.drive(usize::MAX, &mut w), 0.0);
    assert_eq!(b.pitch_hz(99), 0.0);
    assert_eq!(b.cents(99), 0.0);
    b.set_base(99, 100.0); // ignored
    b.set_base(usize::MAX, 100.0);
}

/// A non-monotone arm path (the command changes every 512 samples, up and down, across the friction band), rendered
/// with frames of `chunk` samples. Returns the block and every string's cents at each 512-sample point.
fn render(chunk: usize) -> Vec<(f32, [f32; 6])> {
    const EVENT: usize = 512;
    const POINTS: usize = 60;
    let targets = [0.9f32, -0.3, 0.45, -0.95, 0.12, -0.2, 0.8, 0.05, -0.6, 0.3];
    let mut b = bridge();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let end = EVENT * POINTS;
    while pos < end {
        if pos % EVENT == 0 {
            b.set_arm(targets[(pos / EVENT) % targets.len()]);
        }
        let next = (pos / EVENT + 1) * EVENT;
        let n = chunk.min(next - pos);
        b.advance(n);
        pos += n;
        if pos % EVENT == 0 {
            let mut c = [0.0f32; 6];
            for (i, ci) in c.iter_mut().enumerate() {
                *ci = b.cents(i);
            }
            out.push((b.block(), c));
        }
    }
    out
}

#[test]
fn friction_does_not_depend_on_frame_chunking() {
    let reference = render(512);
    // the friction actually moves on this path (not a trivially constant block)
    let moved = reference.windows(2).any(|w| (w[0].0 - w[1].0).abs() > 0.01);
    assert!(moved, "the test path must move the block");
    for chunk in [1usize, 37, 64, 512] {
        assert_eq!(render(chunk), reference, "chunk size {chunk} differs from 512");
    }
}
