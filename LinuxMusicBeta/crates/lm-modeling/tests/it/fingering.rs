//! The fingering policy of a fretted instrument (control/fingering.rs): chord shapes, the hand's position, drops.

use lm_modeling::Placement;
use lm_modeling::control::{Fingering, FingeringPolicy};
use lm_modeling::element::RouteCtx;
/// Standard tuning, MIDI keys E2 A2 D3 G3 B3 E4 (index 0 the low E), 21 frets, no capo
const STD6: [u8; 6] = [40, 45, 50, 55, 59, 64];

fn guitar() -> Fingering<6> {
    Fingering::new(STD6, 0, 21)
}

/// The frets of a chord placement, string 0 first; `x` for a string not sounded
fn shape(out: &[Option<Placement>], strings: usize) -> Vec<String> {
    (0..strings)
        .map(|s| match out.iter().flatten().find(|p| p.element as usize == s) {
            Some(p) => format!("{}", p.fret as u32),
            None => "x".to_string(),
        })
        .collect()
}

/// The fingering of a chord given as keys, as the frets on each string
fn play_chord(f: &mut Fingering<6>, keys: &[u8]) -> Vec<String> {
    let mut out = vec![None; keys.len()];
    f.place_chord(keys, &RouteCtx::default(), &mut out);
    assert!(out.iter().all(Option::is_some), "every key of the chord is placed: {out:?}");
    shape(&out, 6)
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn open_e_major_is_022100() {
    // E2 B2 E3 G#3 B3 E4
    let mut f = guitar();
    assert_eq!(play_chord(&mut f, &[40, 47, 52, 56, 59, 64]), s(&["0", "2", "2", "1", "0", "0"]));
}

#[test]
fn open_a_major_is_x02220() {
    // A2 E3 A3 C#4 E4
    let mut f = guitar();
    assert_eq!(play_chord(&mut f, &[45, 52, 57, 61, 64]), s(&["x", "0", "2", "2", "2", "0"]));
}

#[test]
fn open_c_major_is_x32010() {
    // C3 E3 G3 C4 E4
    let mut f = guitar();
    assert_eq!(play_chord(&mut f, &[48, 52, 55, 60, 64]), s(&["x", "3", "2", "0", "1", "0"]));
}

#[test]
fn open_g_major_is_320003() {
    // G2 B2 D3 G3 B3 G4
    let mut f = guitar();
    assert_eq!(play_chord(&mut f, &[43, 47, 50, 55, 59, 67]), s(&["3", "2", "0", "0", "0", "3"]));
}

#[test]
fn barre_f_major_is_133211() {
    // F2 C3 F3 A3 C4 F4: the barre at the first fret, every string forced
    let mut f = guitar();
    assert_eq!(play_chord(&mut f, &[41, 48, 53, 57, 60, 65]), s(&["1", "3", "3", "2", "1", "1"]));
    assert!(f.position() <= 1, "the frets 1 to 3 fit a window at the nut: the hand does not move past it");
}

#[test]
fn two_notes_never_share_a_string() {
    let mut f = guitar();
    let mut out = [None, None];
    // A2 twice: the open A string and fret 5 of the low E string (two strings, not one)
    f.place_chord(&[45, 45], &RouteCtx::default(), &mut out);
    let (a, b) = (out[0].unwrap().element, out[1].unwrap().element);
    assert_ne!(a, b);
}

#[test]
fn an_impossible_voicing_drops_the_fewest_notes() {
    // 7 keys on 6 strings: one has to go; the chord keeps 6 placed notes on distinct strings
    let mut f = guitar();
    let keys = [40, 45, 50, 55, 59, 64, 66];
    let mut out = vec![None; keys.len()];
    f.place_chord(&keys, &RouteCtx::default(), &mut out);
    let placed: Vec<_> = out.iter().flatten().collect();
    assert_eq!(placed.len(), 6, "exactly one dropped: {out:?}");
    let mut strings: Vec<u8> = placed.iter().map(|p| p.element).collect();
    strings.sort_unstable();
    strings.dedup();
    assert_eq!(strings.len(), 6, "distinct strings");
}

#[test]
fn a_span_too_wide_for_the_hand_drops_the_far_note() {
    // F2 is only fret 1 of the low E; E5 is only frets 12 to 21 (high E 12, B 17, G 21): fret 1 and fret 12
    // cannot share a 4-fret hand, so one of the two is dropped
    let mut f = guitar();
    let mut out = [None, None];
    f.place_chord(&[41, 76], &RouteCtx::default(), &mut out);
    assert_eq!(out.iter().flatten().count(), 1, "one note is dropped: {out:?}");
}

#[test]
fn a_single_note_stays_in_the_hand_position() {
    // the hand is at fret 5 (window 5 to 9); D4 (62) is on the G string at fret 7, the only place in the window
    let mut f = guitar();
    f.set_position(5);
    let ctx = RouteCtx { since_last_note_s: 1.0, ..RouteCtx::default() };
    let p = f.place(62, 0.7, &ctx).unwrap();
    assert_eq!((p.element, p.fret), (3, 7.0), "G string, fret 7");
    assert_eq!(f.position(), 5, "the hand did not move");
}

#[test]
fn a_melody_stays_in_one_position() {
    // a short phrase in the fifth position: every note within one window, the hand moves at most once
    let mut f = guitar();
    let phrase = [57u8, 59, 60, 62, 64, 62, 60, 59, 57];
    let mut moves = 0;
    let mut last = f.position();
    let mut frets = Vec::new();
    for (i, &k) in phrase.iter().enumerate() {
        let ctx = RouteCtx { since_last_note_s: if i == 0 { 1.0 } else { 0.3 }, ..RouteCtx::default() };
        let p = f.place(k, 0.7, &ctx).expect("placed");
        frets.push(p.fret);
        if f.position() != last {
            moves += 1;
            last = f.position();
        }
    }
    let fretted: Vec<f32> = frets.iter().copied().filter(|&x| x > 0.0).collect();
    let span = fretted.iter().fold(0.0f32, |a, &x| a.max(x)) - fretted.iter().fold(f32::INFINITY, |a, &x| a.min(x));
    assert!(span <= 4.0, "one window: frets {frets:?}");
    assert!(moves <= 1, "the hand moved {moves} times: {frets:?}");
}

#[test]
fn open_strings_are_preferred_in_low_positions() {
    // E4 at the nut: the open high E, not fret 5 of the B string
    let mut f = guitar();
    let ctx = RouteCtx { since_last_note_s: 1.0, ..RouteCtx::default() };
    let p = f.place(64, 0.7, &ctx).unwrap();
    assert_eq!((p.element, p.fret), (5, 0.0));
}

#[test]
fn a_chord_group_forbids_its_strings_to_later_notes_within_the_window() {
    let mut f = guitar();
    let ctx_now = RouteCtx { since_last_note_s: 0.0, ..RouteCtx::default() };
    let a = f.place(52, 0.7, &ctx_now).unwrap(); // E3: the D string at fret 2 (the only place in the window)
    assert_eq!(a.element, 2);
    // E2 (40) is the open low E: it would be free anyway; A2 (45) is the open A string, forbidden only if taken
    let b = f.place(45, 0.7, &ctx_now).unwrap();
    assert_eq!(b.element, 1, "the A string, open");
    // a second E3 in the same group cannot take the D string again: fret 2 of the A string would be needed
    let c = f.place(52, 0.7, &ctx_now);
    assert!(c.is_none() || c.unwrap().element != 2, "the group's D string is not reused");
}

#[test]
fn strings_for_reports_the_strings_that_can_sound_a_key() {
    let f = guitar();
    // E4 (64): only the high E at fret 0 among the open strings, the B string at fret 5, ...
    let m = f.strings_for(64);
    assert_ne!(m & (1 << 5), 0, "the high E");
    assert_ne!(m & (1 << 4), 0, "the B string at fret 5");
    assert_eq!(m & (1 << 0), 0, "not the low E: 24 frets away");
}
