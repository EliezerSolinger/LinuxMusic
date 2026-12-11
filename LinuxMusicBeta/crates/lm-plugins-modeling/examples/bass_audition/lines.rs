//! The lines of the bass audition: our own compositions in classic idioms (walking blues, Motown groove, funk pops,
//! ballad whole notes, single notes and dynamics). No existing bass line is transcribed here.
//!
//! A note is a MIDI note, a start and a length in beats, a velocity (0 to 1) and an articulation. The tempo is the
//! line's own; the free-time lines use 60 bpm, so their beats are seconds.

/// The articulation of a note: the value of the instruments' articulation lane (CC32)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Art {
    Fingerstyle,
    Slap,
    Muted,
}

impl Art {
    /// The CC32 value that selects the articulation (0 fingerstyle, 60 slap, 100 muted: the shell's lane)
    pub fn cc(self) -> u8 {
        match self {
            Art::Fingerstyle => 0,
            Art::Slap => 60,
            Art::Muted => 100,
        }
    }
}

/// One note of a line
#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub midi: u8,
    pub beat: f64,
    pub len: f64,
    pub vel: f32,
    pub art: Art,
}

/// A line to render: its file, tempo, notes, the seconds rendered after the last note, and what to listen for
pub struct Line {
    pub file: &'static str,
    pub title: &'static str,
    pub bpm: f64,
    pub notes: Vec<Note>,
    pub tail_s: f64,
    pub listen: &'static str,
}

fn f(midi: u8, beat: f64, len: f64, vel: f32) -> Note {
    Note { midi, beat, len, vel, art: Art::Fingerstyle }
}

/// A bar of sixteenths: `(sixteenth, midi, articulation, velocity, length in sixteenths)`, placed at `bar`
fn bar16(out: &mut Vec<Note>, bar: usize, pattern: &[(u8, u8, Art, f32, u8)]) {
    for &(idx, midi, art, vel, len) in pattern {
        out.push(Note {
            midi,
            beat: bar as f64 * 4.0 + f64::from(idx) * 0.25,
            len: f64::from(len) * 0.25,
            vel,
            art,
        });
    }
}

const F: Art = Art::Fingerstyle;
const S: Art = Art::Slap;
const M: Art = Art::Muted;

/// 12-bar blues in E: a quarter-note walk, the root on the one, a walk through the chord and an approach into the
/// next root. Chords: E7 (bars 1 to 4, 7, 8, 11), A7 (5, 6, 10), B7 (9, 12)
fn walking_blues() -> Vec<Note> {
    const WALK: [[u8; 4]; 12] = [
        [40, 44, 47, 46], // 1  E7
        [40, 47, 44, 42], // 2  E7
        [40, 43, 47, 44], // 3  E7
        [40, 42, 44, 45], // 4  E7, approach to A
        [45, 49, 52, 51], // 5  A7
        [45, 48, 49, 52], // 6  A7
        [40, 44, 47, 46], // 7  E7
        [40, 42, 44, 46], // 8  E7, approach to B
        [47, 51, 54, 53], // 9  B7
        [45, 49, 52, 51], // 10 A7
        [40, 44, 47, 46], // 11 E7
        [47, 51, 54, 52], // 12 B7, back to E
    ];
    let mut v = Vec::new();
    for (bar, walk) in WALK.iter().enumerate() {
        for (i, &midi) in walk.iter().enumerate() {
            let vel = if i == 0 { 0.9 } else { 0.7 };
            v.push(f(midi, (bar * 4 + i) as f64, 1.0, vel));
        }
    }
    v
}

/// Motown-style groove in A: root (A1), fifth (E2) and octave (A2) on the sixteenths, a four-bar phrase played twice,
/// the second time with the octave and the fifth moved at the end
fn motown_groove() -> Vec<Note> {
    const FIRST: &[(u8, u8, Art, f32, u8)] = &[
        (0, 33, F, 0.95, 3),
        (3, 33, F, 0.55, 1),
        (4, 40, F, 0.80, 2),
        (6, 45, F, 0.70, 1),
        (8, 33, F, 0.90, 2),
        (10, 40, F, 0.60, 1),
        (11, 33, F, 0.50, 1),
        (12, 43, F, 0.85, 2),
        (14, 40, F, 0.70, 1),
        (15, 38, F, 0.60, 1),
    ];
    const END: &[(u8, u8, Art, f32, u8)] = &[
        (0, 33, F, 0.95, 3),
        (3, 33, F, 0.55, 1),
        (4, 40, F, 0.80, 2),
        (6, 45, F, 0.70, 1),
        (8, 33, F, 0.90, 2),
        (10, 40, F, 0.60, 1),
        (11, 33, F, 0.50, 1),
        (12, 45, F, 0.85, 2),
        (14, 40, F, 0.70, 1),
        (15, 40, F, 0.65, 1),
    ];
    let mut v = Vec::new();
    for bar in 0..8 {
        // the phrase is four bars: the fourth one ends it, and the second time through it ends the same way
        let pattern = if bar % 4 == 3 { END } else { FIRST };
        bar16(&mut v, bar, pattern);
    }
    v
}

/// Funk octave pops in E: sixteenth-note slaps on E2 and E3, E1 one octave down (bent, see the README), with the
/// ghost notes between them muted and quiet
fn funk_octaves() -> Vec<Note> {
    const POPS: &[(u8, u8, Art, f32, u8)] = &[
        (0, 40, S, 0.95, 1),
        (2, 40, M, 0.18, 1),
        (3, 52, S, 0.80, 1),
        (4, 40, S, 0.90, 1),
        (6, 40, M, 0.20, 1),
        (7, 28, S, 0.85, 1),
        (8, 40, S, 0.95, 1),
        (10, 40, M, 0.18, 1),
        (11, 52, S, 0.75, 1),
        (12, 40, S, 0.90, 1),
        (13, 40, M, 0.20, 1),
        (14, 52, S, 0.85, 1),
        (15, 40, M, 0.25, 1),
    ];
    const TURN: &[(u8, u8, Art, f32, u8)] = &[
        (0, 40, S, 0.95, 1),
        (2, 40, M, 0.18, 1),
        (3, 52, S, 0.80, 1),
        (4, 40, S, 0.90, 1),
        (6, 40, M, 0.20, 1),
        (7, 28, S, 0.85, 1),
        (8, 40, S, 0.95, 1),
        (10, 40, M, 0.18, 1),
        (11, 52, S, 0.75, 1),
        (12, 40, S, 0.90, 1),
        (13, 40, M, 0.20, 1),
        (14, 45, S, 0.85, 1),
        (15, 40, M, 0.25, 1),
    ];
    let mut v = Vec::new();
    for (bar, pattern) in [POPS, POPS, TURN, POPS].iter().enumerate() {
        bar16(&mut v, bar, pattern);
    }
    v
}

/// Ballad in C, Am, F, G: whole and half notes with the roots, the fifths and the thirds, nine bars so the last one
/// is a whole C, for the sustain and the decay after each note-off
fn ballad() -> Vec<Note> {
    vec![
        f(36, 0.0, 4.0, 0.80),  // bar 1  C
        f(36, 4.0, 2.0, 0.75),  // bar 2  C
        f(43, 6.0, 2.0, 0.70),  // bar 2  G
        f(33, 8.0, 4.0, 0.80),  // bar 3  Am
        f(33, 12.0, 2.0, 0.70), // bar 4  Am
        f(40, 14.0, 2.0, 0.70), // bar 4  E
        f(29, 16.0, 4.0, 0.80), // bar 5  F
        f(29, 20.0, 2.0, 0.75), // bar 6  F
        f(36, 22.0, 2.0, 0.75), // bar 6  C
        f(31, 24.0, 4.0, 0.85), // bar 7  G
        f(31, 28.0, 4.0, 0.80), // bar 8  G
        f(36, 32.0, 4.0, 0.60), // bar 9  C
    ]
}

/// Every open string, then frets 5, 7 and 12 on each string, each held 2 s at 0.8 and then the same at 0.4; a half
/// second of rest between notes. Free time: 60 bpm, a beat is a second
fn single_notes() -> Vec<Note> {
    const OPEN: [u8; 4] = [28, 33, 38, 43]; // E1 A1 D2 G2
    let mut v = Vec::new();
    let mut beat = 0.0;
    for vel in [0.8_f32, 0.4] {
        for open in OPEN {
            for fret in [0_u8, 5, 7, 12] {
                v.push(f(open + fret, beat, 2.0, vel));
                beat += 2.5;
            }
        }
    }
    v
}

/// The open E1 struck at six velocities, held 2 s with a 1.5 s rest between strikes. Free time: 60 bpm
fn dynamics_e1() -> Vec<Note> {
    [0.1_f32, 0.3, 0.5, 0.7, 0.9, 1.0]
        .iter()
        .enumerate()
        .map(|(i, &vel)| f(28, i as f64 * 3.5, 2.0, vel))
        .collect()
}

/// All the lines, in the order of the folder's listing
pub fn all() -> Vec<Line> {
    vec![
        Line {
            file: "walking_blues_E.wav",
            title: "12-bar walking blues in E",
            bpm: 120.0,
            notes: walking_blues(),
            tail_s: 3.0,
            listen: "Quarter-note walk: the root on the one, the approach notes into each change (bars 4, 8, 12). \
                     Listen for an even attack on every quarter and a level that holds across the twelve bars.",
        },
        Line {
            file: "motown_groove_A.wav",
            title: "Motown-style groove in A, 4 bars x 2",
            bpm: 100.0,
            notes: motown_groove(),
            tail_s: 3.0,
            listen: "Root, fifth and octave on the sixteenths, the A1 bent down from the test keyboard (see README). \
                     Listen for the low-velocity 16ths (0.5 to 0.6) sitting under the accents and for the bar 4 and 8 \
                     endings.",
        },
        Line {
            file: "funk_octaves_E.wav",
            title: "Funk octave pops in E with ghost notes, 4 bars",
            bpm: 104.0,
            notes: funk_octaves(),
            tail_s: 3.0,
            listen: "Slap pops (CC32 = 60) on E1, E2 and E3, muted ghosts (CC32 = 100, velocity 0.2) between them. \
                     Listen for the difference between a pop and a ghost, and for the bar 3 variation.",
        },
        Line {
            file: "ballad_whole_notes.wav",
            title: "Ballad, whole and half notes C, Am, F, G at 70 bpm",
            bpm: 70.0,
            notes: ballad(),
            tail_s: 6.0,
            listen: "Long held notes and the decay after each note-off (6 s tail after the last C). Listen for the \
                     sustain of the whole notes, the change of pitch between chords and how the decay ends.",
        },
        Line {
            file: "single_notes.wav",
            title: "Open strings and frets 5, 7, 12 on each string, 2 s each, at 0.8 then 0.4",
            bpm: 60.0,
            notes: single_notes(),
            tail_s: 3.0,
            listen: "Evaluation: every string at the same velocity, pitch and tone. Check the sixteen pitches in each \
                     set and whether the 0.4 set is the same sound, quieter.",
        },
        Line {
            file: "dynamics_E1.wav",
            title: "Open E1 at velocities 0.1, 0.3, 0.5, 0.7, 0.9, 1.0",
            bpm: 60.0,
            notes: dynamics_e1(),
            tail_s: 3.0,
            listen: "The same note six times, getting louder. Listen for a smooth rise in level and for any change \
                     of timbre with the velocity.",
        },
    ]
}
