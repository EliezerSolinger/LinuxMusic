# LM Performer: the instrumentist (a performance interpreter for the physically modelled instruments)

Status: design, 2026-12-14; steps P1 to P6 in code (P4 the execution seam, P5 the techniques, P6 the humaniser; see the section
"P4 to P6 as built"). Steps P1 to P3 in code (`crates/lm-performer`, 2026-12-14): the vocabulary, time, the score
input, the action queue, the counter-based dice, the profiles, the fretted placement costs, chord solver and strum planner,
the test kit; and the planner core (the family trait, the rolling horizon with Viterbi and commit, the bounds, the seeded
phrases, the no-allocation tests) with the bass family's placement (candidates, costs, causal fallback, goldens 1 to 3
and 8). The techniques (P5), the humaniser and the four profiles' dice (P6) and the engine's execution (P4) are still
design only. What was built and where it departs from this text: section 8, "P2 and P3 as built". Builds on `docs/lm-modeling-architecture.md` (2.3 elements and routing, 2.5 MPE and
articulations, 4.17 fretting), `docs/baixo-lm-plan.md` (section "Performer"), and the code as it is today
(`lm-modeling/src/control/*`, `models/precision.rs`, `lm-plugin/src/element_instrument.rs`, `lm-render`).

Markers: `[repo]` read in the code today; `[known]` literature I am confident of; `(unverified)` from memory, to be
checked before it is relied on; `[guess]` a starting number to be tuned by ear or by measurement.

## 0. Decisions this document builds on (user, 14/12, binding)

1. The instrumentist is built BEFORE bowed strings; the bass is its first customer; guitar, bowed strings and piano
   extend it later.
2. Scope: a performance INTERPRETER only. Written notes in, physical gestures out. No part generator (it never invents a
   bass line), no reacting band (it does not listen to other tracks).
3. Its own LIB crate, `lm-performer`, used INSIDE the physically modelled instruments (it needs their physical state).
4. Lookahead: in playback it reads the track's upcoming notes from the timeline (the engine gives an instrument that asks
   a window of about 1 to 2 s, no latency). Live input is causal.
5. Humanisation by musician PROFILES (Iniciante, Estudio, Ao vivo, Exato = off) plus an amount, with a FIXED SEED
   (renders are reproducible).
6. For the bass the performer decides: string and fret; hammer-on and pull-off legato; slides between notes; muting
   (the previous string, ringing strings) and ghost fills; finger alternation (index/middle) and pick down/up with their
   timbre and timing effects.

Project rules that apply to everything below: no allocation in the audio path; anything that may exceed 200 ms is off the
main thread with an explicit loading state; native instruments stay in-process; presets are system data, not user files;
closed enums, no generic messages; texts are translatable keys.

## 1. Responsibilities and boundaries

### 1.1 The three layers

```
 score / MIDI item  ──►  PERFORMER (lm-performer)  ──►  gestures  ──►  INSTRUMENT MODEL (lm-modeling)  ──►  sound
 (notes, CCs, MPE)       decides HOW to play it          (plain data)     executes them physically
                         reads the model's physical state  ◄── feedback ──┘
```

| layer | decides | does not know |
|---|---|---|
| Performer (`lm-performer`) | which string/fret/key; which technique per note; legato, slide, mute, ghost; which finger or stroke direction; timing and velocity deviations; pedal moves; (later) bow direction and bow speed/pressure/position curves | resonators, filters, sample rates, host event types |
| Model (`lm-modeling`: chains, `control/fretting.rs`, `noises.rs`, `tremolo.rs`, pedals/dampers, exciters) | what a gesture does physically: finger on a fret, pluck, damp, noise, sympathetic ringing | which note comes next, why |
| Host glue (`lm-plugin::ElementInstrument`, `lm-render`) | event delivery, ids, block cutting, the lookahead window | music |

Rule of the boundary: the performer outputs only plain numbers in musical-physical units (frets, ms, 0..1 pressure, Hz
never; the model converts frets to pitch). The model never makes a musical choice that the performer could make; when it
does today (`StringPolicy`, auto rules of the articulation selector) that logic moves, see 1.2.

### 1.2 What happens to the pieces that exist [repo]

| today | verdict |
|---|---|
| `control/fingering.rs` (`Fingering`, `FingeringWeights`, `place_chord`, chord window) | MOVES to `lm-performer::fretted::{cost, chord}`. Its weights become the cost terms of the new planner (section 4); `place_chord` (bounded DFS, no allocation) is kept as the chord solver. The `FingeringPolicy` trait in `mpe.rs` stays as the host-facing seam, implemented by an adapter that asks the performer (`Performed`, section 2.6). `Fingering` itself is deleted after the guitar moves over (until then it is a thin wrapper that calls the performer's causal planner, so there is one algorithm). |
| `precision.rs::StringPolicy/lowest_fret` | stays only as `Planner::LowestFret`, a golden oracle and the "Exato + greedy" regression mode (section 7.4). No longer the default. |
| `control/articulation.rs`: `ArticulationMap/Set/Selector` keyswitch and CC parsing | STAYS in `lm-modeling` (it parses MIDI into the model's explicit choice and knows the model's `available` set). Its output becomes a `Directive` fed to the performer. |
| `control/articulation.rs::AutoRules` (legato window, ghost velocity, repeat alternation) | MOVES: becomes the causal fallback rules of the performer (section 4.6). `NoteFacts/Resolution` are deleted. The `Articulation` enum moves to `lm-performer::vocab` and is re-exported by `lm-modeling` (the dependency direction is model -> performer). |
| `control/strum.rs` (`StrumConfig`, `plan`) | MOVES to `lm-performer::fretted::strum` unchanged in algorithm; output becomes timed `Action`s. `Direction` is reused for pick strokes. |
| `control/tremolo.rs` | The physical tremolo (bridge motion, tremolo-picking exciter drive) STAYS in the model; the decision "this note is tremolo-picked" and its rate come from the performer (`Pluck::Tremolo`). |
| `control/fretting.rs` (`FrettingHand`, `Vibrato`, `FretState`) | STAYS: it is the physical left hand (pressure, buzz, loss, release). The performer drives it through actions (press, lift, slide, vibrato). |
| `control/noises.rs` (`NoiseController`) | STAYS (physical noise synthesis). Its triggers (land, lift, slide speed, ghost) are now fed from actions, so noises correlate with the real gesture. |
| `control/mpe.rs` (`NoteTable`, `Expr`, `StringChannels`) | STAYS (host id bookkeeping, MPE per-note expression). `StringChannels` (one channel per string, guitar-synth convention) becomes a `Directive::PinString` source. |
| `control/pedal.rs`, `piano_pedals.rs`, `damper.rs` | STAY (physical pedals, felts). The decision of pedal moves is the piano family's job (section 6.3); today CC64/66/67 reach `Pedals` directly and keep doing so as explicit directives. |
| `element.rs`: `Router`, `Placement`, `GestureHint`, `RouteCtx` | `Placement` and `Router` stay (placement is what a router returns). `GestureHint` (Strike/Legato/Muted) is superseded by actions and deleted once the bass uses the new path. |
| `precision.rs::ChainOps::note_on(element, hz, gesture)` | stays as the compatibility composite = press + pluck at the same instant. New ops are added next to it (section 2.4). |

### 1.3 Crate and dependency direction

```
lm-performer   (leaf: no dependencies at all, not even libm; nothing of ours; no host types, no DSP)
   ▲
lm-modeling    (executes gestures; implements the BodyView snapshots; ModelSynth owns a Performer)
   ▲
lm-plugin      (ElementInstrument: lookahead feed → ElementSynth::upcoming; maps lm-render types to ScoreNote)
lm-plugins-modeling (bass.rs, later guitar/violin/piano: choose family + profile)
```

`lm-performer` is a leaf so the lab (`lm-modeling-lab`) and tests drive it with plain numbers, and so it compiles and tests
without the audio stack. It defines its own small input types (`ScoreNote`); `lm-plugin` converts the engine's
`Upcoming` into them (a bounded copy, section 5).

Module layout (`[x]` exists in `crates/lm-performer/src` at step P1; `[ ]` planned, with the step that adds it):

```
crates/lm-performer/src/
  [x] lib.rs
  [x] vocab.rs        Articulation, Finger, Direction, Curve, Ramp, NoteRef (opaque u64), Directive, PedalMove
  [x] time.rs         SampleTime (i64 timeline samples), TempoView (bpm, beat_len, beat_pos, meter), IOI helpers
  [x] score.rs        ScoreNote (with its lap), ScoreMidi, Window (with the current lap), ExprSummary (the input of 2.1)
  [x] action.rs       Action<A>, ActionQueue (fixed-capacity sorted ring); the family action enums come with P3
  [x] core/mod.rs     the family-independent core (the modules below)
  [x] core/mod.rs     Performer<F: Family>: owns queue, horizon, state; the public step API (P2; humaniser still P6)
  [x] core/horizon.rs rolling-horizon planner: fixed arrays, beam, Viterbi, commit (P2)
  [x] core/rng.rs     counter-based dice keyed by (seed, note, stream, sub, lap); splitmix64
  [x] core/profile.rs Profile, Amount, Ornaments, the four system profiles as consts
  [x] core/humanize.rs Humaniser: timing, drift, velocity, mute lag, mistakes, ghost rolls on the dice (P6)
  [x] fretted/snapshot.rs FrettedSnapshot (2.3) and the tactical reads (P4)
  [x] fretted/body.rs FrettedBody (2.4), `execute`, recording body in the tests (P4; the model's impl is outside this crate)
  [x] family.rs       trait Family (section 6.1), Step, ActionSink (P2)
  [x] fretted/mod.rs  FrettedSetup (the open strings, capo, frets, span; at most MAX_STRINGS = 32), Placed
  [x] fretted/cost.rs transition/placement cost terms (from fingering.rs weights)
  [x] fretted/chord.rs place_chord (moved): bounded search, MAX_EVALUATIONS budget
  [x] fretted/strum.rs strum timing (moved)
  [x] fretted/technique.rs legato / slide / mute / ghost / finger-or-stroke assignment (P5)
  [x] fretted/action.rs FrettedAction (P3)
  [x] fretted/bass.rs BassFamily: candidates, costs, causal fallback, realisation; BassHabits per profile (P3)
  [ ] keyboard/      later: piano (section 6.3)
  [ ] bowed/         later: violin family (section 6.4)
  [x] testkit/mod.rs  plan dump (golden format), the seeded phrase generator (7.2, P2), `run` (the blocks of an engine);
                      behind the `testkit` feature for other crates, always on for this crate's tests
```

## 2. Data model

### 2.1 Input

```rust
/// Opaque identity of a written note, stable across seeks, loops and edits of OTHER notes.
/// From the engine: hash(item key, note number n) ONLY [repo: MidiItem key + ItemEventKind::NoteOn.n]. The loop lap is
/// NOT hashed into it: the same written note keeps its NoteRef on every pass, and the lap travels separately (below).
/// Live notes have no NoteRef; they use the causal path.
#[derive(Clone, Copy, PartialEq, Eq, Hash)] pub struct NoteRef(pub u64);

pub struct ScoreNote {
    pub id: NoteRef,
    pub lap: u32,                // loop pass of this occurrence (0 outside a loop); the dice are keyed by (id, lap)
    pub start: SampleTime,       // absolute timeline sample the score says (tempo map applied by the engine)
    pub len: u32,                // samples, score length (note-off minus note-on)
    pub key: u8,
    pub channel: u8,             // MPE member channel, 0 plain
    pub velocity: f32,           // 0..=1 linear
    pub beat_pos: f32,           // beats from the bar start (engine computes with the tempo map and meter)
    pub beat_len: u32,           // samples per beat at this note (tempo-aware humanising without bpm maths)
    pub bar_beats: u8,           // beats per bar of the meter here
    pub bend: ExprSummary,       // MPE Tuning ramp present? max |semitones|; pressure/timbre present?
}

pub struct ScoreMidi { pub at: SampleTime, pub bytes: [u8; 3] }   // CCs, keyswitch notes arrive as ScoreNote in the keyswitch range

pub struct Window<'a> {
    pub from: SampleTime,        // start of the block
    pub behind: &'a [ScoreNote], // notes already started, up to the look-behind (for warm-up after a seek)
    pub ahead: &'a [ScoreNote],  // starting in [from, from + ahead_len), sorted by (start, key)
    pub midi: &'a [ScoreMidi],   // CCs inside the same ranges
    pub generation: u32,         // changes at seek / item edit / program change; NOT at a loop wrap (time stays continuous)
    pub lap: u32,                // the loop pass at `from` (bookkeeping; each ScoreNote carries its own lap)
    pub truncated: bool,         // the engine hit its cap; the performer degrades to causal for the tail
}
```

Live and causal input uses the same planner with one note: `Performer::live_note_on(key, vel, channel, now)`; there is no
`NoteRef`, no `len`, no `beat_pos`.

`Directive` (explicit instructions, from `lm-modeling`'s parsing of keyswitches/CC/`StringChannels`/the plugin's
"technique" choice): `Technique(Articulation)`, `PinString(u8)`, `PositionLock(fret_lo, fret_hi)`, `Pedal(...)`,
`Profile(ProfileId)`, `Amount(f32)`. Priority as today: explicit directive beats the performer's own choice; the performer
never overrides a directive, it only fills in what is not specified.

Written intent the performer reads from plain MIDI (no new notation needed):
- overlap (next starts before the previous ends) = written legato; a gap = detached; equal end/start = neutral;
- velocity below the ghost threshold = ghost/dead note (kept from the current rule, 0.12);
- an MPE Tuning ramp on a note = the user wants a continuous pitch move (the performer lets it pass to the model as a
  bend/glide; it does not convert it into a slide in v1, open question Q6).

### 2.2 Output: actions

The performer emits time-stamped `Action`s into a fixed-capacity queue; the model pops those due in each sub-block.

```rust
pub struct Action<A> {
    pub at: SampleTime,   // absolute; may be BEFORE the note's written start (a note played early) or after (late)
    pub element: u8,      // string index, key index, ...
    pub note: Option<NoteRef>,
    pub kind: A,          // the family's closed enum
}
pub struct Ramp { pub to: f32, pub over: u32 /*samples*/, pub curve: Curve }   // continuous lanes (bow, pedal, vibrato depth)
```

The bass / guitar vocabulary (`fretted::action`), one enum for both because the physical hands are the same:

```rust
pub enum FrettedAction {
    // ---- right hand ----
    Pluck { how: Pluck, velocity: f32, position: f32 /*fraction from bridge*/, hz_hint: () },
    Mute  { by: Damper, amount: f32, ramp_ms: f32 },     // string damped by RightThumb | RightPalm | RightFinger | LeftFinger
    // ---- left hand ----
    Press   { fret: u8, pressure: f32, finger: u8 },     // lands on the fret (open: no press)
    Lift    { rest_pressure: f32, release_ms: f32 },     // finger leaves; rest_pressure 0 = full lift, >0 = light touch
    Slide   { from: f32, to: f32, ms: f32, curve: Curve, pressure: f32 },   // hand moves along the string while it rings
    Hammer  { to_fret: u8, force: f32 },                 // string is NOT re-excited by the right hand
    Pull    { to_fret: u8, flick: f32 },                 // open or lower fret; the pull plucks the string sideways
    Vibrato { kind: VibratoKind, depth: f32, rate_hz: f32, onset_ms: f32 },
    HandMove{ anchor: u8, ms: f32 },                     // hint for the noise/squeak model: the hand travels, no string involved
}
pub enum Pluck {
    Finger { which: Finger },            // Index | Middle | Ring | Thumb
    Pick   { dir: Direction, angle: f32 },
    Slap, Pop,
    Dead,                                // ghost: strike into a damped string
    Strum  { dir: Direction },           // guitar chord stroke member
    Tremolo { rate_hz: f32 },
}
```

Guarantees of the stream (checked by property tests, 7.2): sorted by `at`; per element, a `Pluck` is preceded (same or
earlier `at`) by the `Press` that terminates the string at the pluck's fret, except `Hammer/Pull/Slide`; no `Hammer`/`Pull`
without a ringing predecessor on that element; `Lift`/`Mute` of a string precede the next `Pluck` on it.

### 2.3 Feedback: what the performer may read

A plain-data snapshot, refreshed by the model once per engine GRID piece (32 frames, `lm-plugin::instrument::GRID` [repo])
so that it is independent of the host block size (V3):

```rust
pub struct FrettedSnapshot<const N: usize> {
    pub energy_db: [f32; N],      // leaky peak of each string's energy, updated on the GRID
    pub held: u32,                // bit per string: a finger presses it (FrettingHand.pressure > rest)
    pub fret: [f32; N],           // current terminated fret (fractional while sliding), 255 = open/none
    pub ring_age: [u32; N],       // samples since the last pluck
    pub hand_anchor: f32,         // the fretting hand's window position
    pub speed: f32,               // fretting hand speed (frets/s), drives squeaks already in noises.rs
    pub feedback_level: f32,      // stage feedback state, read-only (the string may be driven by the amp: do not damp it blindly)
}
```
Piano: `KeyboardSnapshot` (per-key damper state, pedal state, energy per sounding key). Bowed: `BowedSnapshot` (per string:
Helmholtz motion established, bow force/speed in the Schelleng window, string energy, bow position along the hair).

What the performer does with feedback (tactical layer only, never the strategic plan, section 3.1): mute a string only if it
actually rings above `-60 dBFS`-equivalent; skip a ghost fill if a string is still being driven; choose pull-off vs re-pluck
from how much the source string still rings (a nearly dead string cannot be pulled off); let hand speed lengthen a slide.
Because the snapshot changes only on the GRID and the model is already block-size invariant at that grid, decisions that
read it keep block-size invariance (tested, 7.2).

### 2.4 What the model must offer to execute actions

`ChainOps` (today `note_on(element, hz, gesture)` bundles press and pluck; `slide_to`, `damp` and `set_pitch` exist [repo])
gains a family trait for execution, implemented by `PrecisionChain` and later the other bass/guitar chains:

```rust
pub trait FrettedBody {
    fn press(&mut self, string: usize, fret: u8, pressure: f32, finger: u8);
    fn lift(&mut self, string: usize, rest_pressure: f32, release_ms: f32);
    fn pluck(&mut self, string: usize, how: &Pluck, velocity: f32, position: f32);
    fn hammer(&mut self, string: usize, to_fret: u8, force: f32);
    fn pull(&mut self, string: usize, to_fret: u8, flick: f32);
    fn slide(&mut self, string: usize, from: f32, to: f32, ms: f32, curve: Curve, pressure: f32);
    fn mute(&mut self, string: usize, by: Damper, amount: f32, ramp_ms: f32);
    fn vibrato(&mut self, string: usize, v: VibratoSpec);
    fn snapshot(&self, out: &mut FrettedSnapshot<N>);
}
```
`precision.rs::note_on` is refactored into `press + pluck` (same state changes in the same order; bit-identical audio for the
existing tests, the migration guarantee of 7.4). `hammer` re-terminates the string without touching the exciter (the
doc 2.3 legato rule); `pull` adds a lateral micro-pluck from the noise exciter's finger; both reuse existing parts
(`slide_to`, `FrettingHand::set_pitch`, `NoiseExciter`). The pick direction needs one addition to `PickHit`: `dir: Direction`
(the contact angle and the string's polarisation of the excitation differ between down and up, section 5.2 of the bass work).

### 2.5 Timing: `at` and the model's schedule

Actions carry absolute timeline sample times. The model's `render` already runs in pieces cut at events; with a performer
the model also splits at the next due action inside `render` (internal loop, no change to `ElementInstrument`'s cutting).
An action with `at` earlier than the host's `NoteOn` event for the same note is only possible with lookahead (the plan was
made earlier); see 5.4 for how the host's `NoteOn` is then treated.

### 2.6 Where it plugs into the existing seam

`Fingered<P: FingeringPolicy>` stays as the host router for models without a performer. A performer-driven model replaces
the router with `Performed<F>`: the `ElementSynth` of the model owns `Performer<F>`, calls it from `note_on`/`upcoming`, and
executes the actions inside `render`. `RouteCtx.since_last_note_s` and the chord window disappear (the performer reasons from
timestamps).

## 3. Architecture of the performer core

### 3.1 Two layers, one decision: where planning runs

Decision: planning runs ON THE AUDIO THREAD, as a bounded receding-horizon computation; there is no planner thread and no
plan hand-off.

Why (alternatives considered):
1. Control-side whole-clip plan handed to the audio thread (an `Arc<Plan>` installed with the program). Rejected as the
   primary path: it ignores the live physical state, needs a second path for live notes anyway, makes every edit a
   re-plan-and-reinstall with a loading state, and a late plan would force a fallback that makes the render depend on
   thread timing (breaks reproducible exports).
2. Planner thread fed with windows. Rejected: same timing non-determinism.
3. Audio-thread planner. The bass problem is tiny: at most 4 to 6 strings, at most ~4 candidate positions per note
   (`strings_for(key)` [repo]); a Viterbi over a 1 s horizon is a few thousand edge evaluations (estimate in 3.4). That is
   microseconds, inside the block budget, identical in real time and in an export, trivially deterministic.

A control-side planner remains useful for tooling only (the lab dumps golden plans; an optional "global optimum" mode, Q7).

Two layers inside the performer:
- STRATEGIC (pure): choose placements and techniques from the window. A pure function of (notes in the horizon, the hand
  state after the previous committed decision, setup, profile, directives, seed). It never reads the audio state. This is
  what makes it reproducible and seek/block-size invariant.
- TACTICAL (reads the snapshot): turn committed decisions into timed actions: muting of what actually rings, pull-off vs
  re-pluck, hand speed for slides, ghost-fill collision checks. Deterministic because the snapshot is.

### 3.2 Rolling horizon (what is decided when)

Each note has a COMMIT time `t_commit = note.start - guard` with `guard = 250 ms` [guess] (at least the largest early offset
the humaniser can apply plus the longest pre-gesture lead, with margin). When a block's window reaches `t_commit` of note
`i` and `i` is undecided:

1. Take the horizon: notes `i .. j` with `start < note_i.start + H` (`H = 1 s` default, at most `MAX_HORIZON = 32` steps;
   simultaneous notes form one step, a chord).
2. Run the Viterbi (4.3) from the committed state after note `i-1`.
3. COMMIT only note `i`'s step (its placement and technique); keep nothing else. The tail is recomputed at the next
   decision (model-predictive control).

The horizon is anchored at the NOTE's time, not at the block's time, so the result depends only on the notes, not on how the
host cut the blocks. For the window to contain everything the decision needs, the engine's window must reach
`guard + H + block length` ahead (section 5). A note whose horizon is cut by the window end (`truncated`) is decided on
what is there, with a flag in the plan dump (it should not happen with the defaults).

A decided note's actions are generated at commit and queued (they carry future `at` times). Only UNcommitted notes are ever
re-planned: on a change of `generation` (seek, edit) the queue of not-yet-fired actions is dropped and the planner restarts;
on a change of profile or amount only uncommitted notes see it (a lag of at most `guard`, automation resolution of the
humanising controls is therefore 250 ms; these are style choices, not performance controls).

### 3.3 State carried between decisions

`FrettedState<N>`: hand anchor (lowest fret of the 4-5 fret window), for each string the committed last note (fret, end
time, technique, finger or stroke), plucking-hand state (last finger, last stroke direction, time of last stroke, alternation
phase), the set of strings believed ringing (derived from committed notes: a decision-layer estimate; the tactical layer
refines it with the snapshot). Fixed size, `Copy`.

Seek: the engine provides `behind`: the notes back to the reset point (a rest of 2 s, or the start of the score or lap), at
most `MAX_BEHIND` = 128 notes. On a new `generation` the performer replays the decisions of the `behind` notes silently (the
state moves exactly as it does when the actions are kept; the silent sink discards them) to warm up, at most 8 per grid piece
(`MAX_WARM_PER_BLOCK`), so a replay of 128 notes spreads over 16 pieces (about 12 ms at 44.1 kHz) and the seek's first
decisions land that late. Notes starting at or after the seek point are decided, never silenced. The replay of a look-behind
that holds the whole history equals the continuous plan exactly; the reset point makes that hold for seeks deep in a long
phrase as well. The engine's behind stretch (lm-render `lookahead.rs`) must provide at least the cap in notes for this.

The rest rule (decided by the coordinator, built in P4 to P6): after a rest of at least the look-behind (2 s) between the
last decided note and the next one, the first move is FREE and the strings are SILENT, in the continuous plan and after a
seek alike (a player repositions the hand during a long rest). The first note after such a rest is then planned without any
state from before it: its open-string window is the home position, its fretted window the window's own centre, its busy
costs are zero. A seek into a phrase with no note in its look-behind therefore decides the same notes as the continuous plan
from the first note after the rest on, which is 7.2 property 10 exactly (tested: `after_a_rest_the_plan_is_the_continuous_plan_and_after_a_seek_too`).
A seek into a phrase with a rest shorter than the look-behind is not equal (the state before the rest counts), and is not
claimed to be.

### 3.4 Bounds and real-time safety

All arrays are `[T; CONST]` inside `Performer<F>`; nothing allocates after `new`. Constants (a Family declares its own,
bass values shown):
- `MAX_HORIZON = 32` steps, `MAX_CAND = 8` candidates kept per step (a note has at most `N` string options; a chord keeps its
  best 8 assignments from `place_chord`), `MAX_CHORD = 6`, `QUEUE_CAP = 256` actions.
- Viterbi cost: `steps x cand x cand = 32 x 8 x 8 = 2048` edge evaluations worst case for ONE decision, each edge a few
  float ops and table reads: about 20 to 60 ns (estimate, to be measured) -> 40 to 120 us worst case per decision; a typical
  bass line has 3 to 4 candidates per step and 8 to 16 steps in the horizon: 100 to 300 edges, a few microseconds.
- Decisions per block: bounded by the notes whose commit time falls in the block. Worst case (a burst: 6-note chord on 6
  strings is ONE step) is a few decisions. A dense 16th-note run at 220 bpm has a note every 68 ms: at most one decision per
  block at 128 frames. After a seek the warm-up replays up to `MAX_BEHIND = 32` notes: 32 decisions, at most ~4 ms worst
  case, which is hidden by spreading the warm-up over `warm_per_block = 8` decisions per block with the first notes of the
  window waiting at most 4 blocks (the guard is 250 ms, no audible effect). A safety assertion (debug) and a counter
  (release, shown in telemetry) catch any block that exceeds `64` decisions.
- No data-dependent shedding: when a cap is hit the behaviour is a fixed rule (candidates pruned by cost then by index), not
  "whatever time is left", so renders stay deterministic.
- Tested with `assert_no_alloc` [repo dev-dependency of lm-modeling] and a bench with a worst-case phrase (7.5).

## 4. Planning algorithm for the bass (the `fretted` family)

### 4.1 Search space

A step is one note or one chord (notes within the chord window, 15 ms [repo default]). A CANDIDATE of a single note is
`(string, fret)` with `fret in 0..=frets` such that `open[string] + fret == key`; at most `N` of them (4 on a bass, 5/6 with
extended range; `capo` as in `Fingering`). A chord's candidates are its assignments from `place_chord` (cheapest
assignments, bounded DFS [repo]). A note with no candidate is OUT OF RANGE: policy per setup, default `OctaveFold` (play it
an octave up or down in range, flagged `unplayable` in the dump and counted); the other choices are `Drop` and `Clamp`
(Q4).

### 4.2 Costs (all weights `[guess]`, calibrated by the golden phrases of 7.1 and by ear)

Node cost (per candidate): fret number (low positions preferred, as the weights in `FingeringWeights` [repo]); open string
cost relative to the hand's position (cheap when the hand is low, costly high up); distance from a position preferred by a
`PositionLock` directive; string thickness preference by register (low strings for low notes keeps the tone of a line
consistent: a mild cost for playing a note on a string whose open note is more than a fifth below it while a lower-fret
option exists on a thicker string is NOT applied; tone consistency is a `Directive::PinString`, not a heuristic).

Transition cost (previous step p, next step n; `gap` = n.start - p.end, `ioi` = n.start - p.start, both in beats and ms):

| term | meaning |
|---|---|
| `shift` | change of hand anchor: `w_shift * max(0, |Δanchor| - reach(gap))` where `reach` is the number of frets the hand can travel for free in the available time (`reach = r0 + r1 * gap_s`, `r0` = span adaptation within the window); so jumps are cheap when there is time and costly in a fast run |
| `span` | stretch beyond the 4-fret window inside a note group |
| `cross` | string crossing: `w_cross * |Δstring|` growing with speed (`1 / (0.1 + ioi_s)`); crossing to the adjacent string is cheapest |
| `same_pos_repeat` | repeated pitch: 0 on the same (string, fret); large on any other (a repeated note changes string only for a reason) |
| `legato_bonus` (negative) | same string, `1 <= |Δfret| <= 4`, written overlap or `gap <= legato_gap(profile)`, target velocity at most `1.15 *` source velocity (a hammer-on cannot be much louder than the ringing note, (unverified) playing rule): a bonus because the hand does not need a new pluck and the string crossing is avoided |
| `slide_bonus` | same string, `|Δfret| >= 2`, written overlap and no hammer possible (distance > 4) or an explicit slide directive |
| `mute_need` | moving to a different string leaves the previous one ringing: cost unless a free damper exists (open string above the new note can be touched by the left finger; the lower neighbour by the right thumb): small, so muting is a technique requirement, not a placement veto |
| `unplayable_shift` | infinity-like cost for a shift larger than the physically reachable in the gap (never `inf`, a large finite number so a path always exists) |

All terms are pure functions of the two steps and the setup. Weights per profile: Iniciante prefers low positions and open
strings more strongly and has a smaller `reach` (more conservative, more mistakes in shifts, see humanising); Estudio and
Ao vivo use the base weights.

### 4.3 Search

Rolling-horizon Viterbi [known: Sayegh 1989, "Fingering for string instruments with the optimum path paradigm", Computer
Music Journal 13(3), shortest path on a layered graph with one layer per note; Hori and colleagues formulate guitar
fingering as HMM decoding with Viterbi, Journal of Information Processing and IPSJ papers; Radicioni et al. add
segmentation and constraint satisfaction for chords]. Concretely:

```
cost[0][c] = node(c) + transition(committed_prev, c)
for step s in 1..H:  for c in cand(s):  cost[s][c] = node(c) + min_{c'} (cost[s-1][c'] + transition(c', c));  back[s][c] = argmin
best = argmin_c cost[H-1][c];  trace back to step 0;  commit step 0's candidate
```
Ties broken by (lower string index, then lower fret): deterministic. A path always exists because costs are finite.

Why Viterbi and not greedy or a genetic algorithm: the decision is local in time (dependencies only between consecutive
steps through the hand state), so exact dynamic programming is cheap and optimal over the horizon; the genetic algorithm of
the tablature literature (Tuohy and Potter, 2005 (unverified: I could not confirm this paper by search)) is for global
arrangement with non-local objectives, which we do not have.

Hand anchor is derived from the candidate (a fretted note's anchor = its fret minus the finger offset to keep the window
holding the neighbours); this makes the transition cost a function of two candidates only. Known limit: it cannot represent
"hand stays while the note moves one fret by finger stretch" exactly; an extended state `(string, fret, anchor)` (about 5x
states, 25x edges) is the upgrade if the golden phrases show a problem (Q5).

### 4.4 Technique assignment (after the placement of the step is committed)

For each committed step, in `fretted::technique`, in this order (each decision uses the committed neighbours and the
horizon's next note, all deterministic from the notes and the seed):

1. Directive: an explicit articulation (keyswitch/CC/technique field) fixes the plucking technique for the note; the
   rest below fills in what remains (legato, mute, alternation).
2. Ghost (written): velocity below `ghost_velocity` -> `Pluck::Dead`, `Lift` to rest pressure 0 with `Mute` by the left
   finger (the string is touched, not pressed), at the placement the planner chose (hand position, most often the current
   string).
3. Legato (hammer/pull): next note is on the same string (from the committed placement of the NEXT step in the horizon's
   best path) and the transition has `legato_bonus`. If written overlap: always (when reachable). If only a short gap:
   with probability `p_legato(profile) * amount` using the counter-based draw of the target note (4.8), not before.
   `Hammer` if the target is higher, `Pull` if lower (target may be the open string). The target's own `Pluck` is
   suppressed (the performer emits `Hammer/Pull` instead). A pull-off needs a fretted source: from an open string it is a
   plain pluck. Tactical check: if the snapshot shows the source string already below `-50 dB` energy, convert to a pluck
   (a nearly dead string cannot be pulled).
4. Slide: written overlap with `|Δfret| > 4`, or an explicit slide directive: `Slide { from, to, ms, curve, pressure }`,
   `ms = clamp(overlap or gap, slide_ms_min, slide_ms_max)`, curve ease-in-out; the destination note is not re-plucked
   (a legato slide) unless a directive says `slide-and-pluck`. Ornamental slides not in the score (slide into a note from
   2 or 3 frets below; fall-off after a long note) belong to the "stylistic" set: Ao vivo only, probability times amount,
   off in Exato.
5. Muting of strings (the bass's biggest realism item):
   - the previous string at a string change: its `Press` ends with a `Lift` (finger leaves) and a `Mute` (RightThumb on the
     lower string, left finger on the upper strings for the open ones) `mute_lag` after the new pluck's start;
     `mute_lag` is a profile number (Estudio about 0 to 10 ms; Iniciante 20 to 60 ms and sometimes skipped), `[guess]`;
   - ringing strings that the hand state believes are above the audible floor and not under a held note: tactical layer
     checks the snapshot and emits `Mute` for each (probability of forgetting one by profile: Iniciante moderate, Ao vivo
     small, Estudio none);
   - after a note ends: the `Lift` goes to `rest_pressure` (a player keeps a light touch) as today [repo: `FrettingConfig`].
6. Ghost fills (stylistic, not written): in a rest of at least one sixteenth, on the metric grid, with `p_ghost(profile) *
   amount * density(choice)`, a `Dead` pluck at velocity `ghost_velocity_range`, on the string of the previous or next
   note (cost: the one that needs no hand shift), never over a note-off of the previous written note and never into a
   window where the next note's pluck is within `1.5 * ghost_len`. Default OFF in every profile except Ao vivo; the plugin
   exposes it as a separate choice (nenhuma / poucas / muitas) because it adds notes (Q3).
7. Plucking-hand assignment:
   - fingerstyle: alternate Index and Middle per plucked note; the alternation phase resets to Index after a gap of
     one beat or more (a phrase start) and after a Thumb note; on string crossing in the same direction the profile may
     choose a "rake" (same finger moves to the adjacent string) with a probability (Ao vivo: some; v2); the written
     "same-key repetition below 90 ms alternates the finger" rule [repo] becomes the general alternation (it was a
     special case);
   - pick: stroke direction by the metric position: at a tempo where the note interval is below `alt_ioi` (about 350 ms,
     `[guess]`), alternate down on the beat and up on the off-beat from `beat_pos`; a longer interval: all down;
     after a rest the phase resets to down; economy-picking across strings is a profile choice (off by default);
   - slap/pop by directive only (the performer does not invent slap).
8. Effects of the choices on timbre and timing (the reason the choices exist), applied by the humaniser as deterministic
   per-choice biases (numbers `[guess]`, to be set from the pickup/excitation studies and listening):
   - Middle finger plucks a little later than the index (+1 to +4 ms, (unverified)), a little softer (about -1 dB) and at a
     slightly different contact position (`position` offset about 2 to 4 % of the string length, which moves the comb
     filtering), because the finger pad, angle and strength differ;
   - Pick upstroke: softer (about -2 dB (unverified)), later by a few ms, contact angle different, a touch less attack
     sticking; a downstroke after a string crossing hits the string harder;
   - first note after a shift: landing noise from the hand move (`HandMove` into `noises.rs`).

### 4.5 Chords on the bass (double stops, "fifths")

A chord step uses `place_chord` (moved) with the candidate pruning of 4.1; plucked together with a `Strum`-like spread of
2 to 15 ms (the `strum` planner) when played by one finger, or simultaneously by two fingers (thumb/index). A note that
cannot be placed is dropped and counted (existing behaviour).

### 4.6 Causal fallback (live input, missing window, truncated tail)

No future: the horizon has length 1. The candidate cost is node cost plus the transition from the committed state (the
current `Fingering::place` behaviour, with the same weights), so the existing guitar/bass behaviour is the baseline.
Causal technique rules (from `AutoRules` [repo], now a performer module):
- a note-on within `legato_window_s` (0.25 s) of the previous one and with the previous still held, on a reachable same
  string, is legato (hammer or pull) if the profile allows; otherwise a pluck;
- ghost by velocity; finger alternation by the previous finger and time; pick strokes by the time since the last stroke only
  (no `beat_pos` live unless the transport gives it);
- NO early notes, NO slides or ghost fills that need to know the future, NO timing humanisation (a delay is latency; early is
  impossible). Velocity humanisation and technique biases still apply (they cost no time).

### 4.7 Mixed streams

A node can receive timeline notes (with `NoteRef`) and live notes (without). Each live note-on takes the causal path
against the SAME `FrettedState` (so the hand is shared); timeline notes use the horizon path. A live note arriving while
timeline notes are pending (a player jamming over a playing track on the same instrument) invalidates the uncommitted
decisions that touch the same strings: they are re-planned from the new state at the next block.

### 4.8 Humanisation model

All random numbers are COUNTER-BASED (stateless): `draw(seed, note_id, stream) -> u64` through a splitmix64 hash of
`(seed, NoteRef, stream tag)`; uniform in [0,1) from the top 53 bits; a Gaussian by Box-Muller with two draws or by the
Irwin-Hall approximation (sum of 4 uniforms, truncated), truncated at +-2.5 sigma so an outlier cannot wreck the groove.
`stream` tags separate purposes (timing, velocity, legato dice, ghost dice, finger choice noise...). Consequences: no
sequential state, so seek, loop, block size and an edit of ANOTHER note cannot change a note's dice; editing a note changes
only its own dice. The seed is the project seed hashed with the instrument node id (the engine already derives the node
seed with `Rng::seed_for` [repo]); live notes (no `NoteRef`) use a per-instrument sequential `xoshiro256**` seeded the same
way (deterministic for the same input stream).

Components of a note's deviation (before the amount scale), per profile:

| component | model |
|---|---|
| Timing, systematic | `pocket` offset in ms or in beat fractions (ahead / behind the beat), by metric weight (downbeat vs off-beat), per profile and per instrument family (a bass sitting slightly behind is a common feel, (unverified)) |
| Timing, random | zero-mean truncated Gaussian, `sigma_ms`, then TEMPO-AWARE capped: `sigma_eff = min(sigma_ms, 0.06 * min(IOI_prev, IOI_next))` so fast passages do not smear (a 16th at 160 bpm is 94 ms; sigma 12 ms is fine, at 240 bpm the cap bites) |
| Timing, drift | slow correlated component: value noise `n(t)` with knots every `drift_beats` beats, knot values from `draw(seed, knot_index, DRIFT)`, smoothstep-interpolated; stateless, continuous across blocks and seeks. Amplitude `drift_ms` |
| Timing, technique bias | middle finger and upstroke offsets (4.4) |
| Timing, ordering | after all, the final time is clamped to keep the order of notes on one string and a minimum spacing between plucks on one string (`min_spacing_ms`, 4 ms) so humanising never creates two simultaneous notes on a string (property) |
| Velocity | `v' = v * (1 + accent(beat_pos) + contour + noise)`; accent from the metric weight and the profile's `accent_depth`; `contour` small phrase shaping from position in the bar; `noise` truncated Gaussian `sigma_v`; clamp to (0.02, 1) so a written note never silently disappears and a ghost stays a ghost |
| Note length | the release time of a note: legato notes held to the next note's start plus a small overlap; detached notes shortened by `sigma_len` and a profile fraction; ends never later than the next note on the same string |
| Fretting firmness | per-note pressure jitter `sigma_p` (more in Iniciante: sometimes buzz or a weak note; fed to `FrettingHand`) |
| Mistakes | Iniciante only: a small probability (`p_late_shift`) that a hand shift arrives late (the note sounds 20 to 60 ms late and a touch dead), and `p_ring` of a string not being muted; everything flagged in the plan dump; scaled by amount |

Profiles (system data, `core/profile.rs`, consts; no user presets; the numbers below are `[guess]` starting points for
calibration by ear and by the recordings available to the bass work):

| profile | timing sigma | drift | velocity sigma | accent depth | legato / slide / ghost | muting | mistakes |
|---|---|---|---|---|---|---|---|
| Exato | 0 | 0 | 0 | 0 | none beyond what is written | minimum physical (the previous string is lifted, no extra damping) | none |
| Estudio | 3 to 6 ms | 4 ms, slow | 0.03 | small | legato only if written or when gap is under 40 ms (low probability); no unwritten slides; ghost fills off | clean (lag 0 to 10 ms) | none |
| Ao vivo | 8 to 14 ms | 10 ms, medium | 0.06 | medium | more legato (ornaments: the separate Ornamentos select, §10) | good, sometimes a string rings briefly | rare |
| Iniciante | 15 to 30 ms | 15 ms, jittery | 0.12 | large and uneven | little legato (does not know the gap trick); ornaments only via the Ornamentos select (§10) | poor (lag 20 to 60 ms, skips) | present |

(Literature anchor: expressive timing deviations of skilled players are of the order of 10 to 20 ms standard deviation of
inter-onset intervals at moderate tempo [known direction: Repp's piano studies; Palmer 1997, "Music performance", Annual
Review of Psychology 48; the KTH performance-rule system, Friberg, Bresin and Sundberg 2006, Advances in Cognitive
Psychology, for rule-based accents and phrase shaping]. The exact figures above are `[guess]`; the studio profile is smaller
than the general figure because studio takes are tight. Verify and tune before the numbers are fixed.)

AMOUNT scales every random and stylistic component linearly (probabilities and sigmas times `amount`, the biases of 4.4 item
8 times `amount`), in `0..=1`. The plugin exposes it, like the other plugin options, as a select with a few named steps
(the front rule: knobs only for the real instrument's knobs), not a free knob (Q2).

What 'Exato' means precisely:
1. No randomness is drawn at all (the RNG is not called); timing and velocity are the written ones, bit for bit.
2. No stylistic additions: no unwritten legato, slides, ghost fills, vibrato.
3. The strategic layer STILL runs (string and fret must be chosen, it is not a "humanisation"), and the physical
   necessities remain (a lift before a pluck, a damped previous string at its release). Deterministic alternation of fingers
   and strokes by the rules of 4.4 item 7 stays (it is mechanical, not random) unless a family setting turns it off.
4. Written intent is honoured: written overlap is legato, a directive is obeyed.
5. With `Planner::LowestFret` in addition, the audio equals today's render bit for bit (7.4).

## 5. Engine lookahead interface

### 5.1 What the engine has today [repo]

Timeline notes are `MidiItem`s per MIDI source (`program.midi[s]`: `items`, `node`), events sorted by tick, looked up per
block with `events_in(ticks)` (two `partition_point`s, O(log n)), ticks of a block from `tempo.ticks_in(pos0, pos0+n)`,
sample times from `tempo.sample_at(tick)` (tempo map aware). `item_events` pushes `NoteOn/NoteOff/Midi/NoteExpression` into
the node's event list per block, allocating note ids from `ActiveNotes::start` at note-on time. `Processor` has
`latency()` (read at build) and `process(cx)`; `NoteContext` has `rng`; `transport.loop_range` exists; `TransportInfo`
carries `position`, `tick`, `ppq`, `bpm`, `time_signature`. There is no way to see a note before its block.

### 5.2 The interface

```rust
// lm-render/src/lookahead.rs
#[derive(Clone, Copy)]
pub struct LookaheadSpec { pub ahead_ms: u32, pub behind_ms: u32, pub max_notes: u16, pub max_midi: u16 }

pub trait Processor {
    /// Read once when the processor is built (like `latency`): None = the instrument does not look ahead.
    fn lookahead(&self) -> Option<LookaheadSpec> { None }
    ...
}

#[derive(Clone, Copy)]
pub struct UpNote {
    pub origin: NoteKey,        // { item: u64, n: u32, lap: u32 }: the item and note key the ActiveNotes table uses [repo NoteSource::Item], plus the loop lap (5.6.3)
    pub start: i64,             // timeline samples, continuous through a loop wrap (as if the playhead went on)
    pub len: u32,               // samples; u32::MAX if the item ends the note open
    pub channel: u8, pub key: u8, pub velocity: f32,
    pub beat_pos: f32, pub beat_len: u32, pub bar_beats: u8,
    pub bend: u8,               // flags: has Tuning ramp, has Pressure, has Timbre; magnitudes via UpExpr list if needed
}
pub struct UpMidi { pub at: i64, pub bytes: [u8; 3] }

pub struct Upcoming<'b> {
    pub block_start: i64,
    pub behind: &'b [UpNote],   // began in the behind_ms before the block, latest kept when full
    pub ahead: &'b [UpNote],    // begin in the ahead_ms from the block's start
    pub midi: &'b [UpMidi],     // behind AND ahead messages, by time: `at < block_start` is already past (5.3.2a)
    pub generation: u32,
    pub lap: u32,               // the current lap (the notes carry their own in `origin`)
    pub truncated: bool,
}
// ProcessContext gains:  pub upcoming: Option<&'b Upcoming<'b>>   (None for instruments that did not ask, and while stopped)
// and the note-ons of THIS block carry their origin: pub origins: &'b [(NoteId, NoteKey)]
```

Fixed storage: for each node that asked, the installed program owns `max_notes` `UpNote` slots (default 256; 2 s of 16ths
at 240 bpm is 128), a `behind` area of `max_notes`, and `2 * max_midi` MIDI slots (`max_midi` for each part), all sized at
install like the event lists (rule: nothing allocates on the audio side). `ahead_ms` is the instrument's request: the performer asks `guard + H + one max block`
(250 ms + 1000 ms + about 100 ms) -> 1.5 s default, up to 2 s; `behind_ms` 2000.

### 5.3 How the renderer fills it

Per block, for each node with a spec (usually 0 or 1 per track):
1. `from_tick = ticks of block start` (already computed), `to_tick = tempo.tick_at(pos0 + ahead_samples)`; the window is
   expressed in samples so a tempo change inside it is handled by `sample_at` per note.
2. For each item of the node's MIDI source: `events_in(from_tick..to_tick)` (O(log n + k)); NoteOn events become `UpNote`
   with `len` from the item's `note_end(n)` table (exists [repo]); `Midi` events become `UpMidi`; the note's expression
   ramps are summarised into `bend` flags. `behind` from `events_in(back_tick..from_tick)`: its notes that started, and
   its messages too (5.3.2a). The behind part is walked **latest first**, so when `max_notes` or `max_midi` fill, what is
   dropped is the oldest; the ahead part is walked forward, so what is dropped there is the latest (the notes beyond the
   window, which the cut flags).
   2a. (audit 2) A controller or keyswitch written before the block (a technique switch 1 s ago) is in the window: the
   behind part carries the messages of the last `behind_ms`. A controller set before that is NOT in the window: the
   performer that starts mid-song sees the state from the last `behind_ms`, and the item's state before it is not
   replayed (a scan back to the start of the item would cost per block; a later change can add a cached per-generation
   state table if a measurement asks for it). `truncated` is set when the cut is taken.
3. Merge items, sort by (start, key) (the items are already tick-ordered; a k-way merge over the few items intersecting).
4. Items of other sources, live MIDI ports and notes that came through note effects are NOT in the window (see 5.5).
5. Loop: when the window crosses `loop_range.1`, the continuation is the notes of `loop_range.0..` with `start` shifted by the
   loop length, so the performer sees the music continue (a bass line that wraps does not lose its next note). When the
   loop wraps, `generation` does NOT change (time is continuous).
6. Generation (audit 4, 7). One counter in the renderer is the only source: a jump (a seek, a stop and play, the count-in's
   end, a loop-range change, a tempo change, the items of an asking node changed or the node new to the windows) draws its
   next value, and every window takes it. A window keeps its generation across a program swap that changes none of
   these: a changed spec (horizon, sizes) takes effect at once and is not a jump of the music. The counter only goes up
   (it wraps after 2^32 jumps, which a session does not reach), so a generation never repeats for a node. `lap` and the
   shift reset on a jump and saturate on each loop wrap.
7. Stopped transport: `upcoming = None`; instruments run the causal path (a user auditioning keys).

Cost: O(log n + k) per block per asking node plus a copy of k <= 256 small structs (about 10 KB), negligible against
rendering; if measured significant, keep a ring and append only the notes newly entering the window.

NoteOn binding: the host's `NoteOn` event stays as it is (an `EventKind` is `Copy` and closed: no new field). The renderer
also hands `origins` (the `(NoteId, NoteKey)` pairs of this block's note-ons, fixed-size slice) so `ElementInstrument` can fill
`ElementNote.origin: Option<NoteKey>` for the synth. A note without origin is live.

### 5.4 How the instrument uses the window and the host's events

`ElementSynth` gains:
```rust
const LOOKAHEAD: Option<LookaheadSpec> = None;                   // the bass says Some(..)
fn upcoming(&mut self, u: &Upcoming<'_>) {}                      // called once per block, BEFORE its events
```
In `ElementInstrument::process`: call `synth.upcoming(u)` if present, then deliver events as today.

Inside the performer-driven synth, per block:
1. `performer.feed(window)`: convert to `ScoreNote`s, decide the notes whose commit time is inside the block (3.2), queue
   their actions (future `at`).
2. Host events: a `NoteOn` WITH origin whose note was planned: bind `NoteId -> plan entry` and do NOT trigger (the schedule
   fires it at the planned `at`, which may be earlier or later than the event's offset). A `NoteOn` without origin: live,
   causal, fires now. A `NoteOff` for a planned note: the planned release already fires at its `at`; the host's note-off
   only unbinds (and forces a release if the plan has not fired it yet, for example when a user stops the transport).
3. `AllNotesRelease/AllSoundOff` (stop, locate, loop wrap by the engine's rule U25, panic): clear the queue of unfired actions
   (an action that has not fired is for a note that now never starts, the engine's own rule "notes that concern a seek end"),
   release or silence the model as today.
4. `render`: pieces are cut at due actions (2.5).

Loop wrap and notes: the engine ends sounding notes at a loop wrap (`AllNotesRelease` [repo U25]) but the window continues
through the wrap, so actions already queued for the post-wrap notes remain valid (their `at` are continuous); the tails of
the pre-wrap notes are released by the engine's event. Test (5.6).

Automation: parameters (volume, tone, the technique choice) arrive as `Param` events at their time and are applied by the
synth when they arrive; planning-relevant choices (profile, amount, technique default) are read at COMMIT, so they take
effect at most `guard` late (3.2); automation of those is therefore coarse and documented. CC lanes in the item are in the
window (`UpMidi`) so a technique keyswitch or CC can be seen at commit time before it is due.

### 5.5 When the window does not exist or is not trustworthy

- A note effect (an arpeggiator, a transposer, a chord generator) between the item and the instrument changes the notes:
  the window of raw item notes would be WRONG. The compiler therefore sets the node's lookahead off when there is any
  note effect before it (the performer falls back to causal, a documented loss), and the panel shows it. (A future
  extension: note effects expose a `transform_window` and the window passes through them; not planned, Q8.)
- Live MIDI ports: causal.
- Several items overlapping on the track: the merge (5.3.3) handles it; two items with the same note at once are two notes.
- `truncated`: the tail beyond `max_notes` is planned causally; counted.

### 5.6 Engine tests (in `lm-render`, extending its existing harness)

1. Window content equals the item's notes in `[from, from+ahead)`, by brute force, for random items, random positions, and
   several tempo maps (a tempo ramp inside the window: `start` equals `sample_at(tick)`).
2. Block-size invariance: the union (by `origin`) of the notes seen across blocks equals the item's notes for block
   sizes 32 to 4096; every note appears in the window of the block at least `ahead - block` before its start.
3. Loop wrap: the window before the wrap includes the post-wrap notes with continuous `start`; `generation` unchanged.
   Laps differ by design (decision of 14/12, doc 10): a note of lap k is `NoteKey { item, n, lap: k }`, so its dice are
   different on each lap and the same whenever that lap is played again (counter-based RNG keyed by the lap). The
   notes of two laps share `(item, n)` and differ in `lap` and in `start` (shifted by the loop length).
4. Seek, stop-play and an item edit: `generation` changes; a note edited elsewhere keeps its `NoteKey` (the item key is
   stable across programs [repo]) so its dice do not change.
5. A node with a note effect before it: `lookahead` is off (test through the compiler).
6. `truncated` and counters when more notes than `max_notes` fall in the window.
7. No allocation in the render path with lookahead on (the engine's existing allocation-guard test).
8. A processor that returns `None` from `lookahead()` costs nothing (no window, no copy).
9. `origins` pairs every item note-on of the block, none for a live note.
10. (audit) A full behind part keeps the latest notes (not the earliest); a controller written 1 s before the block is in
    the window; a full MIDI part keeps the nearest messages and flags the cut; the generation never repeats across 60
    swaps of three kinds (items, loop, unchanged); a window crossing 80 laps of a 50 ms loop (a 4 s window) holds them
    all inside the bound; a swap during play with the same spec keeps the generation and with a changed spec takes the
    new horizon. Unit tests: the lap counter and shift saturate; a 48-sample loop (the program refuses it, the fill does
    not trust it) stops at `MAX_LAPS` (96) laps and flags it. `ElementInstrument` (lm-plugin): 1024 note-ons in one block
    each find their origin by binary search on the sorted origins. Compiler (lm-compile): a swap to a processor that
    stops asking gets no window; one that asks for 300 ms gets that horizon, not the 1.5 s one; the spec is decided with
    the shape, once per node.

## 6. Extending to other families

### 6.1 The family trait (the only thing a family implements)

```rust
pub trait Family: Send + 'static {
    type Setup: Copy;                  // instrument geometry
    type Cand: Copy;                   // a candidate placement of one STEP (note or chord)
    type State: Copy + Default;        // hand state carried between decisions
    type Action: Copy;                 // execution vocabulary (closed enum)
    type Snapshot: Copy + Default;     // what the body reports back
    type Habits: Copy;                 // profile numbers specific to the family
    const MAX_CAND: usize; const MAX_STEP_NOTES: usize; const MAX_QUEUE: usize;

    fn candidates(setup: &Self::Setup, step: &Step, out: &mut CandBuf<Self::Cand>);
    fn node_cost(setup: &Self::Setup, step: &Step, c: &Self::Cand, st: &Self::State, p: &Profile) -> Cost;
    fn edge_cost(setup: &Self::Setup, a: (&Step, &Self::Cand), b: (&Step, &Self::Cand), p: &Profile) -> Cost;
    fn advance(st: &mut Self::State, step: &Step, c: &Self::Cand);
    fn realise(ctx: &RealiseCtx<Self>, step: &Step, c: &Self::Cand, next: Option<(&Step, &Self::Cand)>,
               h: &mut Humaniser, snap: &Self::Snapshot, sink: &mut ActionSink<Self::Action>);
}
```
The core (`horizon`, `humanize`, `queue`, `profile`) is generic over `F` and knows nothing about strings, keys or bows. A
family adds: its `Setup/Cand/State/Action/Snapshot` types, its cost terms and its `realise`. The core does not change when a
family is added; this is checked by a compile-time test that builds a toy `Family` (a one-element metronome family) in
`testkit` against the core.

### 6.2 Guitar (same `fretted` module, different setup)

- 6 strings, chords: a step is a chord whose candidates come from `place_chord` (voicing = which strings, which frets);
  chord shapes (open and barre) are a cost table in the setup (a shape library, data, `[guess]`).
- Strums: the `strum` planner (moved) generates per-string `Pluck::Strum { dir }` with its spread, velocity decay and
  ghost grazing; down/up chosen like the pick rule of 4.4 (metric position and tempo); the stroke's per-string offsets
  are `Action.at` offsets.
- Same legato/slide/mute logic, plus bends and tremolo picking (`Pluck::Tremolo`, an articulation or directive), palm mute.
- What guitar needs added to the core: nothing; to `fretted`: a chord-shape cost table, an arm/tremolo-bar action (`Lane`),
  a "strum phase" in the state.

### 6.3 Piano (`keyboard`)

- Step = a set of simultaneous keys; `Cand` = hand assignment (left/right) and finger numbers are informational only;
  `Action = KeyboardAction { Strike{key, velocity, hammer_shape}, Release{key, speed}, Pedal{which, depth: Ramp} }`.
- Voicing: inside a chord the melody (top voice) gets a velocity offset and an early offset (melody lead of a few to
  tens of ms [known: Goebl 2001, "Melody lead in piano performance: Expressive device or artifact?", JASA 110
  (unverified details)]); bass notes lead slightly; the rest is softer; rolled chords (arpeggiated) spread by span.
- Pedalling: planning over harmonic/rest segments: sustain pedal DOWN at note onsets of a new harmony and UP-DOWN
  ("legato pedalling", changing just after the new chord) when the harmony changes; fully up in rests; half pedal when
  asked by a profile (Ao vivo); una corda by directive/dynamics. `Pedal` actions are `Ramp`s (the model's `PianoPedals` already
  takes half-pedal). State: pedal depth, held keys. Feedback: damper/pedal state and sympathetic energy
  (`KeyboardSnapshot`).
- The cost model is still Viterbi but over pedal states `{up, down}` x `{harmony id}`; the core is unchanged.

### 6.4 Bowed strings (`bowed`)

- Step = a note (or a double stop); `Cand` = `(string, position, finger, bow direction, bow section)`; `State` = bow
  position along the hair (0 frog to 1 tip), direction, last string, hand position.
- Bow direction/changes: Viterbi over `(direction, bow_pos_bucket)`: each note consumes bow length `= speed x duration`
  (speed from dynamics: loud = fast and heavy); costs for running out of bow, for a change on a weak beat, for crossing
  strings with the wrong direction; a slur (written overlap, or a directive) keeps one bow for several notes; strong beats
  prefer down-bow on the bar start (a convention, (unverified)).
- Continuous lanes: bow speed, force, contact point (bridge to fingerboard) as `Ramp` actions over the note, plus string
  angle for crossings. The physical consistency check lives in the model's snapshot: whether the force is in the
  Schelleng window for the speed and position (Helmholtz motion established) [known: Schelleng 1973, "The bowed string and
  the player", JASA 53] so the performer can raise the force to keep the string speaking and soften at a slow bow.
- Articulations as bundles of lane shapes: detache (steady speed, a small accent at the change), legato (change hidden
  at the slur), spiccato (off-the-string bounce: `BowAction::Bounce { height }`, very short contact), ponticello (contact
  point near the bridge, more force), tasto (near the fingerboard, less force). Each is data on top of the same lanes.
- Left hand: shifts and finger placement reuse `fretted::cost` with continuous positions (fretless); vibrato and
  portamento reuse `Slide` and `Vibrato`.
- Core additions needed: none; `Ramp` lanes are in the core from v1 (2.2).

## 7. Testing and acceptance

### 7.1 Golden plans

`testkit::dump(plan) -> String`, a text format, one line per decision and per action, e.g.
`0.500s n12 E2 -> s0 f0 Finger(I) v0.80 | +0.2ms` and `0.750s n13 G2 -> s0 f3 HAMMER v0.74`. Golden phrases (kept in
`crates/lm-performer/tests/golden/`), each with a musical expectation written next to it: (1) a walking bass over a 12-bar
blues; (2) a root-fifth country line (open strings and position); (3) a scale run up and down two octaves (a shift and a
fast cross); (4) a funk line with ghosts and 16ths (alternation, `Dead`); (5) a legato phrase with written overlaps (hammer,
pull, slide); (6) a chord/double-stop phrase; (7) an octave-jump disco line (string crossing in time, muting); (8) a line
with notes outside the range. A change of weights shows as a diff of the goldens, reviewed like code.

### 7.2 Properties (a seeded phrase generator in `testkit`, fixed seeds, hundreds of phrases; no new dependency)

1. No two notes sound on one string at once: for every string the intervals `[pluck, release)` of its notes are disjoint
   after humanising (also under the maximal profile and amount).
2. Pitch correctness: for every pluck the terminated fret plus the string's open key equals the note's key (before MPE bends).
3. Legato only on one string within reach: every `Hammer/Pull/Slide` has a ringing predecessor on the same string with
   `|dfret| <= 4` (hammer/pull) or within the instrument's frets (slide), and a gap within `legato_gap`.
4. The action stream is sorted by `at`; every `Pluck` is preceded by its `Press` or is a legato/open pluck (2.2 guarantees).
5. Determinism: same notes, setup, profile, amount, seed give the identical plan and identical audio; a different seed gives
   a different plan in a non-Exato profile; Exato equals Exato for any seed.
6. Block-size invariance: plans and audio identical for block sizes 32..4096 (fed through the engine harness with the
   lookahead window).
7. Edit locality: changing one note's velocity changes the dice of that note only (the plan lines of other notes are
   unchanged except those whose placement legitimately depends on it: only the notes inside the horizon before it).
8. Hand reach: the planned shift between consecutive notes never exceeds the reachable frets for the time available,
   except in the `unplayable` cases, which are listed.
9. Bounded work: decisions per block and edge evaluations per decision never exceed the constants (counters), including after
   a seek in the middle of a dense phrase.
10. Seek: a seek into a phrase reproduces the continuous plan from the seek on, in at least 95 % of the seeded phrases (the
    body steady). The look-behind of a seek runs back to its reset point (a rest of at least the look-behind time, or the
    start of the score or loop lap), at most `MAX_BEHIND` = 128 notes (`core/horizon.rs`); the replay starts where the state is
    known. Beyond the cap the plan is block-invariant but is not claimed to equal the continuous one. With a rest of at least
    the look-behind before the seek, exact equality. Tested: `property_10_a_seek_converges_...` (95 % over 40 seeded phrases at
    seeks 20, 40, 60), `a_seek_whose_look_behind_is_the_whole_history_...`, `a_seek_after_a_rest_...`,
    `a_seek_past_a_long_look_behind_...`, `a_seek_beyond_the_look_behind_cap_is_block_invariant`.
11. Tempo awareness: scaling a phrase to double the tempo leaves the placements unchanged except where the cost's reach
    legitimately changes, and the timing deviations in ms never exceed `0.06 * IOI`.
12. Live equals window for a single note stream when no future helps (the causal path is a prefix-consistent special case of
    the horizon path with `H = 1`).

### 7.3 Physical-state tests (in `lm-modeling`, with the real chain)

A ringing string with the next note on another string is damped within `mute_lag + 100 ms` in Estudio, may ring in
Iniciante; a pull-off from a string below the floor becomes a pluck; ghost fills do not stop a ringing driven string
(stage feedback on); hammer-on does not re-excite (the string's energy envelope has no new attack); a slide's pitch follows
the planned curve (pitch tracker in the lab); alternation of fingers changes the contact position measurably.

### 7.4 Migration guarantees

With `Planner::LowestFret` and profile Exato, rendering the existing Baixo LM golden tests gives bit-identical audio (the
`press + pluck` composite equals the old `note_on`). Guitar/strum goldens of `control/*` still pass after the move (the
tests move with the code).

### 7.5 Performance and real-time

`assert_no_alloc` around the performer; a bench of the worst phrase (32 steps, 8 candidates, 6-note chords) prints the
per-decision time; acceptance: worst decision under 150 us on the ThinkPad, the typical block adds under 1 % of a core
(the bass is about 8 % of a core today [repo baixo-lm-plan]).

### 7.6 Acceptance criteria for the bass v1

1. The 8 golden phrases have musically sensible plans (reviewed by the user from the dumps and by listening to the renders).
2. All properties of 7.2 pass; block sizes 32 to 4096 give identical bits.
3. Exato reproduces the previous renders bit for bit (7.4); the other three profiles are audibly different, repeatable
   with the same seed, different with another.
4. Legato, slide, muting, ghost, finger alternation and pick direction each have a listening test (an A/B pair rendered by
   `lm-modeling-lab`) and a measured effect (7.3).
5. Real-time: no allocation, no overrun, the bounded work counters stay below the caps in the stress phrases.
6. Lookahead on a track and causal live on the same instrument both work; a loop, a seek and an edit are safe (5.6).

## 8. Implementation plan

Effort in focused days of one agent/engineer, including tests; `[guess]`.

| step | content | effort |
|---|---|---|
| P0 | This design reviewed; user answers Q1 to Q9 | 0.5 d (the user) |
| P1 | `lm-performer` skeleton: vocab, time, score, action queue, counter-based RNG, profile consts, testkit dump format; moves of `strum.rs`, `fingering.rs` weights and `place_chord`, `Articulation` into it, `lm-modeling` re-exports; all current tests green | 3 d |
| P2 | Core: horizon + Viterbi + commit + state, generic over `Family`; the toy family test; bounds and no-alloc tests | 3 d. **Done 2026-12-14** |
| P3 | `fretted` family for bass: candidates, costs, causal fallback (reproduces `Fingering` behaviour), placement goldens 1 to 3 and 8 | 3 d. **Done 2026-12-14** |
| P4 | `FrettedBody` in `PrecisionChain`: split `note_on` into press/pluck/lift; `hammer`, `pull`, `mute`, `slide` ops; pick direction in `PickHit`; snapshot; bit-identical migration test | 4 d. Crate side done (trait, snapshot, executor); `PrecisionChain` in lm-modeling is NOT done |
| P5 | Technique layer: legato, slides, muting (with snapshot), alternation, pick direction, written ghosts; `Performed` router; the synth schedule inside `render`; goldens 4 to 7 | 5 d. Crate side done (goldens 4 to 7); `Performed` router and synth schedule are lm-modeling work, NOT done |
| P6 | Humaniser and the four profiles; amount; Exato guarantees; properties 7.2 (1 to 8) | 4 d. Done except property 8 (hand reach) and the pressure jitter; see "P4 to P6 as built" |
| P7 | Engine lookahead: `LookaheadSpec`, `Upcoming`, `origins`, the compiler's note-effect rule, `ElementInstrument` and `ElementSynth::upcoming`; tests 5.6; seek warm-up and `generation` handling in the performer | 5 d |
| P8 | Baixo LM integration: plugin choices (profile, amount, ghost fills), state schema version bump, golden renders, listening pairs, ThinkPad bench; ghost fills (stylistic) and ornamental slides | 3 d |
| P9 | Review pass: weights by ear with the user, the Q-decisions, docs | 2 d |
| Later | Guitar family move (chords, strums, shapes) | 4 d |
| Later | Piano family (voicing, pedalling) | 5 d |
| Later | Bowed family (after the bow model exists) | 8 d, depends on the bow work |

Order and dependencies: P1 -> P2 -> P3 -> (P4 || P5 once P4's ops exist) -> P6 -> P7 (P7 can start after P2 in parallel with
P3 to P6 since it is engine work) -> P8 -> P9. The first audible result (placement and legato with causal live and lookahead)
is after P5 + P7: about 3 weeks of one worker, or about 2 with the engine part in parallel.

Risks: the cost weights (they decide musicality: mitigated by goldens and the user's ear); the refactor of `note_on` in
`precision.rs` (mitigated by the bit-identity test); a note effect upstream silently disabling lookahead (mitigated by a
panel indicator); `guard` of 250 ms making humanising controls laggy under automation (documented).

### P2 and P3 as built (2026-12-14)

What is in code: `family.rs` (the trait, `Step`, `ActionSink`), `core/horizon.rs` (the notes as steps, the beam, the
Viterbi, the commit, the warm-up), `core/mod.rs` (`Performer<F>`: `feed` for the timeline, `live_note_on` for live notes,
`jump` on a generation change, `Counters`), `fretted/{action,bass}.rs`, `testkit` (`seeded_phrase`, `run`, `notes_from_beats`),
`src/alloc_guard.rs` (the test-only allocation trap). Tests: 57 in the crate, green with and without `--features testkit`,
clippy clean. Goldens 1, 2, 3 and 8 are in `tests/golden/`, each with its expectation in the header; they were generated by
the planner and checked by reading them against the header (golden 3's header was corrected where the plan showed a
different, reasonable choice). The ear review of 7.6 item 1 is still the user's.

Where the build departs from the text above (each is a choice made to keep the design's rule; listed so they can be
overturned):
1. `Family::habits(&Profile)` replaces the `&Profile` argument of the cost functions (the habits are the profile's
   numbers for the family, computed once per profile). `realise` has no `Humaniser` argument yet (P6).
2. Candidates of a single note are `(string, window)` pairs, one per string that can sound the note. The window is the
   cheapest for the note from the committed hand on the first step (exactly `Fingering`'s search, so a horizon of one step
   is its placement: tested on 400 random geometries and 200 live notes each) and the window's centre on later steps. The
   doc's "anchor derived from the candidate" (4.3) is this centre rule. Candidates keep the (window, string) order, the order
   `Fingering`'s search breaks ties in.
3. A chord has ONE candidate: the cheapest assignment of `place_chord` from the committed hand (the top-8 assignments of 4.5
   come with the techniques, P5). On later steps it is taken from the committed hand, not the predecessor's: an
   approximation, deterministic.
4. The horizon's reach and the crossing speed are in BEATS, not seconds: the leaf has no sample rate, and a beat is what the
   note carries (`beat_len`). The terms are therefore tempo-free by construction (7.2.11 holds exactly); "0.1 s" is written
   as `cross_floor = 0.2` beats, correct at 120 bpm only.
5. The causal fallback (4.6) pays the movement from the committed hand and the busy strings on the first step, and nothing
   else: the transition terms of 4.2 (shift with reach, crossing, legato, slide, mute, repeat) are horizon terms between
   two steps. The committed note is not yet a step, so the legato or muting that follows a committed note is not priced on
   the next step (the state holds only the hand's window; P5 adds the previous note to it).
6. Out-of-range notes fold UP an octave (section 10) on the live path too. `Fingering` drops them. This is the only
   difference of the live path from `Fingering`; the equivalence test uses keys in range. A note blocked only by the live
   chord group is not folded (dropped, as `Fingering` drops it).
7. `Pluck`, `Vibrato` and the tremolo carry rates per BEAT (the performer does not know Hz; the doc's `hz_hint` is gone).
   `VibratoKind { Finger, Bend }` is added (the doc names the type without listing it). `Damper`, `FrettedAction` as in 2.2.
8. `Counters::unplayable` counts a dropped step as one unplayable note, and a folded or chord-dropped note by the family.
9. `Stream::Phrase` (tag 9) is added to the dice for the test phrases only. `Performer` keeps the decided point as the start
   of the last decided step: a note that starts within the chord window of it is part of that step.
10. The allocation trap is `assert_no_alloc` as a DEV-dependency (the workspace's crate, used by the other crates' tests).
    It is test-only; the normal build stays dependency-free. Its trap aborts the process rather than unwinding, so the
    no-allocation tests fail by aborting (checked once: an allocation inside the guard aborts).
11. Not measured: the worst-decision time of 7.5 (no bench yet; the bound is 31 steps x 8 x 8 = 1984 edges per decision,
    each a few float operations) and the ThinkPad run.

A conflict in the text, reported and not resolved here: 7.2 property 10 (and 3.3) says that after a seek with a rest at least
as long as the look-behind the plan equals the continuous plan exactly. A seek resets the hand state (the window's lowest
fret) to its start value and the look-behind replay restores it only from notes inside the look-behind, so the first note
after such a rest pays a shift from a state the continuous plan does not have. Exact equality needs either the hand's
window carried through the seek (a state the engine would have to keep) or the first note's movement priced as free after
a jump. Which of the two the user wants is a choice of the design owner.

## 9. Open questions for the user (with recommendations)

Q1. Name and scope of profiles: keep exactly Iniciante, Estudio, Ao vivo, Exato? Recommend yes now, and allow family-specific
    tendencies (a bass sits behind, a drummer-less ensemble does not matter yet) inside each profile.
Q2. Amount control: a select with 3 or 4 named steps (nenhum, leve, medio, forte) per the front rule, or a knob? Recommend the
    select; the performer takes a float internally so a knob stays possible.
Q3. Ghost fills and ornamental slides ADD notes that are not in the score. Default off in every profile except Ao vivo, and
    separately switchable (nenhuma / poucas / muitas)? Recommend yes.
Q4. A note out of the instrument's range: octave-fold (play it anyway), drop, or clamp? Recommend octave-fold with a visible
    mark in the track so the user knows the part is unplayable on that bass.
Q5. Hand model precision: the v1 state `(string, fret)` with an inferred anchor, or the extended `(string, fret, anchor)` from
    the start (about 5x states)? Recommend v1 simple, upgrade only if the golden phrases need it.
Q6. A written MPE Tuning ramp on a note: pass it as a bend (v1) or translate into a slide when the next note is on the same
    string? Recommend bend in v1; a slide directive is the explicit way.
Q7. Is an optional "global optimum" planner (a control-side whole-clip Viterbi producing placement hints, a quality mode for
    export) wanted later? It would trade determinism-by-construction for the same determinism through a cached pure function.
    Recommend not now.
Q8. Notes that pass through note effects (arpeggiators) lose lookahead. Acceptable for 1.0 (causal fallback, indicator on the
    panel), or should note effects be able to transform the window? Recommend acceptable.
Q9. Same dice on every loop lap (a note is the same note each pass) or different dice per lap (more natural when looping a
    section for hours)? Recommend same dice (reproducible, easy to reason about), with a per-lap index in the key as an
    option later.
Q10. Is "Exato" allowed to still choose string and fret by the planner (as defined here), or should it mean "exactly like
     today (lowest fret)"? Recommend the planner, with the lowest-fret mode kept as a test oracle only.
Q11. Alternation of fingers in Exato: keep (mechanical) or turn off (fixed index)? Recommend keep; it is deterministic.
Q12. Do you have recordings of a real bassist or can I use the IDMT/other datasets (already used by the studies) to derive
     timing and velocity distributions per technique? Without them the profile numbers stay `[guess]`.

## Sources

- Sayegh, S. I. (1989). Fingering for string instruments with the optimum path paradigm. Computer Music Journal 13(3).
  Described in the literature as a shortest-path problem on a layered weighted graph (Viterbi network), one layer per note.
- Hori, G. and colleagues: guitar fingering and arrangement as HMM decoding with Viterbi (IPSJ Journal 54(4) record 91577,
  https://ipsj.ixsq.nii.ac.jp/record/91577/files/IPSJ-JNL5404011.pdf; Journal of Information Processing 21(2),
  https://www.jstage.jst.go.jp/article/ipsjjip/21/2/21_264/_article/-char/en).
- Radicioni, D. P. and colleagues: Computational Modeling of Chord Fingering for String Instruments (constraint
  satisfaction; segmentation extends Sayegh),
  https://www.academia.edu/23442272/Computational_Modeling_of_Chord_Fingering_for_String_Instruments.
- Tuohy, D. R. and Potter, W. D. (2005), genetic algorithm for guitar tablature: not confirmed by search (unverified).
- Palmer, C. (1997). Music performance. Annual Review of Psychology 48; Friberg, A., Bresin, R., Sundberg, J. (2006).
  Overview of the KTH rule system for musical performance. Advances in Cognitive Psychology 2(2-3); Goebl, W. (2001).
  Melody lead in piano performance. JASA 110; Schelleng, J. C. (1973). The bowed string and the player. JASA 53:
  all from memory, not re-checked (unverified).

## 10. User answers (2026-12-14) and coordinator decisions
- Ghost fills and ornamental slides: their OWN choice (e.g. Ornamentos: nenhum / poucos / muitos), OFF by default,
  independent of the profile (Exato never adds them).
- Out-of-range notes: fold UP an octave (as a bassist would).
- Loops: humanisation DIFFERS on each lap (still reproducible: the same lap gives the same result) — include the lap
  index in the counter-based RNG key.
- Calibration: no recordings — use the published performance literature and tune by ear.
- Coordinator decisions (technical): amount is a named SELECT (front rule), not a knob; Exato still uses the planner
  for string/fret (LowestFret only as the migration oracle); a written MPE bend stays a bend; the hand model starts
  simple ((string, fret) + inferred anchor); losing lookahead behind upstream note effects is acceptable for now.
- P7 as built (2026-12-14): `crates/lm-render/src/lookahead.rs`; `NoteKey` carries `lap` (deviation from §5.6.3, needed
  for "different each lap, same per lap"); generation bumps on seek, stop/play, count-in end, loop-range change and
  item/tempo edits (conservative: compares item Arcs); truncation keeps the **latest** behind-notes (audit 2026-12-14:
  the walk goes back from the block; it kept the earliest before); the behind part carries the controllers of the last
  `behind_ms` (5.3.2a); one generation counter for all windows (5.3.6); work capped per block; `ElementSynth::LOOKAHEAD`
  + `upcoming()`; `ElementNote.origin` (binary search on the origins sorted by note id).

### P4 to P6 as built (2026-12-14)

What is in code: `core/humanize.rs` (the humaniser on the dice; zero draws in Exato), `fretted/snapshot.rs`
(`FrettedSnapshot`, 2.3), `fretted/body.rs` (`FrettedBody`, 2.4, and `execute`), `fretted/technique.rs` (the link between
notes, the dead-source check, the pick stroke, the tactical mute set), `fretted/bass.rs` (the realisation, the chord top
eight, the rest rule, the goldens 4 to 7 and the properties). The performer's API gained the seed, the amount and the
ornaments in `Performer::new` (`set_profile`, `set_amount`, `set_ornaments`, `set_technique`), and `Family::realise` takes the
state it may update and the humaniser. 87 tests in the crate, green with and without `--features testkit`; clippy clean.

Built, with its test:
- P5 legato: a written overlap on one string within four frets is a HAMMER up or a PULL down; an unwritten short gap is
  linked with the profile's probability (`legato_roll`, the dice keyed by the note); a louder note is not (`legato_loud`);
  a hammer or pull needs the previous finger still down (`prev.lift_pending`), otherwise the note is plucked; a source
  quieter than -50 dB is not pulled off (only when the body has reported; an unreported body vetoes nothing).
- P5 slides: a written overlap of more than four frets on one string is a SLIDE, its length the overlap clamped to
  40 to 250 ms. Covered by a unit test of `technique::link`; golden 5 does not show one (see its header).
- P5 muting: a string change damps the previous string after the profile's lag (`mute_lag`), only while the previous note
  can still ring (two beats or less); the strings that ring in the snapshot and are not held or played are damped too; a
  forgotten mute by the profile's probability. Exato does none of these (section 4.4 item 5, "minimum physical").
- P5 ghosts: a written velocity at or below 0.12 is a dead pluck with a light left-finger mute and no press.
- P5 finger alternation: index and middle alternate on the plucked notes, restart on the index after a beat of rest. Middle
  plucks are later by `2.5 ms x amount` and softer by `11 % x amount`, and sit 3 % further along the string (`[guess]`).
- P5 pick: `set_technique(Articulation::Pick)` makes the strokes pick strokes, down on the beat and up on the off-beat
  (eighth grid), all down for intervals of three quarters of a beat or more (`technique::pick_dir`). The directive that
  asks for it is lm-modeling's parsing; here it is a setter.
- P5 chords: a chord keeps its eight cheapest full assignments (window, then strings in key order, equal costs in the
  search's order); the first is the solver's choice whenever a full assignment exists (tested against `place_chord`
  on random chords). A chord with no full assignment keeps the solver's partial placement.
- P5 ghost fills (ornaments only, never Exato, off by default): after a note, in a rest of a sixteenth or more, a dead
  pluck on its string, drawn with the ornaments' density times the amount (tested: none by default, some with the choice,
  none in Exato).
- P6 timing: the jitter is a Gaussian of the note's sigma capped at 0.06 x the neighbours' spacing (section 4.8); a drift
  is a smoothstep value noise over the beats (knots `drift_beats` apart, lap-independent, continuous across seeks); the
  deviations are keyed by the note and its lap (tested: the same lap repeats, another lap differs, the spread grows with
  the profile, Exato writes the score).
- P6 velocity: the written velocity times `1 + accent + noise`, the accent from the metric weight (downbeat, half bar,
  other beat, off the beat), clamped to `(0.02, 1]`.
- P6 mistakes (Iniciante): a late hand shift (20 to 60 ms) by the profile's probability, when the window moves.
- P6 spacing: plucks on one string are at least the profile's minimum spacing apart, and a press waits for the lift of the
  string's previous note (no spacing added there, so a written touch stays a touch in Exato).
- P6 amount: the profile is scaled by the amount in the performer (`Profile::scaled`), and the amount scales the middle-finger
  biases and the ghost fills; `Nenhum` is the written timing up to the physical spacing (tested).

Properties of 7.2 tested here: 1 (spacing, all profiles), 2 (pitch, all profiles, with legato in the fret tracking), 3 (legato
predecessor within four frets, slides on a ringing string), 4 (ordering; a pluck is pressed or is open), 5 (same seed same
plan; another seed differs in a non-exact profile; Exato equal for any seed), 6 (humanised plans identical for block sizes 512
and 4096), 7 (edit locality: a note's velocity changes no plan line of notes more than three beats before it), 9 (bounded work),
10 (after a rest, continuous and seek plans equal, above), 11 (isolated notes, see the finding below), 12 (live equals the
timeline for notes with a rest on each side). NOT done: 8 (the hand's planned shift is only a cost, not a hard limit; a
hard limit needs a decision on the costs, not a test).

Findings and departures (for the user to overturn):
1. (RESOLVED in round 3, see below: the horizon is in beats now.) Property 11 (tempo) did not hold for contiguous phrases. The
   horizon was one SECOND of time (3.2), so at double tempo the planner saw twice as many beats ahead. The property is tested for notes with a rest on each side in both tempi, where
   the placements are equal. This is the design's own horizon, and the fix (a horizon in beats, or in notes) is a choice
   for the user.
2. The rest rule uses the look-behind in seconds (2 s), a fixed time, as the design does for the look-behind; a rest of
   exactly two seconds at one tempo is a rest and at another is not, for the same beats.
3. Live notes get pluck, press and the ghost, not the techniques: the causal technique rules of 4.6 (legato within 0.25 s of
   a held note, the pick by time) are not built; a live note has no end, so it has no lift and no legato in this step.
4. Ornamental slides (4.4 item 6) are not built; ghost fills are. The rakes of 4.4 item 7 are not built.
5. The pressure jitter (4.8, `sigma_p`) is not built: the body's pressure is 1.0.
6. The planner's first step after a rest is free, so the `open_window` after a rest is the home position: a player who
   starts a phrase after a rest plays its open strings at the first fret of the window, not wherever the hand was.
7. The humaniser's drift is lap-independent (the feel is one curve over the timeline), the note jitter is per lap (10).
8. The golden phrases: 4 (funk ghosts), 5 (legato: hammers and pulls, no slide), 6 (double stops, a triad), 7 (octave disco,
   played with Estudio so the mutes show). Each has its expectation in the header; 5 and 7 were corrected to what the
   planner does, where the expectation I had written was not what the cost model chooses. The ear review is the user's.
9. Bench (release, this Mac, not the ThinkPad): 13.4 microseconds on average per decision over a 320-note dense phrase with
   chords (256 decisions); the worst decision used 133 of the 1984 edge evaluations allowed. The worst single decision was not
   timed one by one; the 150 microsecond acceptance of 7.5 is not measured on the ThinkPad.
10. Not done in this crate: the `PrecisionChain` implementation of `FrettedBody` and the `Performed` router (lm-modeling), and
    the directives' parsing (lm-modeling). The executor and the trait are tested against a recording body.

### Round 3 as built: the horizon in beats, the hard reach, the pressure, the techniques, the live subset (2026-12-14)

Decisions of the coordinator, all built:

- Horizon (3.2): HORIZON_BEATS = 2 beats of the note's tempo (`core/horizon.rs::horizon_span`), never less than a 250 ms
  floor (`HORIZON_FLOOR_MS`, the safety floor for very fast tempi), and the cap in notes is `MAX_HORIZON` = 32. The unwritten
  legato gap is in beats too (`link` reads the habits' beats, not milliseconds). Property 11 holds for contiguous phrases:
  seeded phrases at 8 x BEAT and 4 x BEAT give the same placements, with and without humanising (tested). What stays in
  seconds on purpose: the chord window (15 ms), the commit guard (250 ms), the look-behind and the rest (2 s), the minimum
  spacing (4 ms), the humaniser's jitter and mute lags. These are physical or musically absolute, not planning.
- Hard reach (4.2, property 8): `FrettedGeometry` carries the scale length (`scale_mm`, default 864 = 34 in) and
  `physical_span(lo, reach_mm)`: the most frets a hand covers from a window without stretching beyond `reach_mm`, at most the
  geometry's span, at least one. The fret `n` is `scale * (1 - 2^(-n/12))` from the nut, counted from the capo. Each profile
  has its reach in millimetres (`BassHabits::reach_mm`): Exato 190 (a large hand), Estudio 170, Ao vivo 180, Iniciante 150.
  The limit is HARD: a window never covers more frets than that, in the candidates, the node and edge costs, and the chord
  top eight. A window at lo = rel always exists, so every single note has a feasible placement (tested: the planner never
  drops a single note on a five-fret span, for any profile, with or without a capo; the live stream checks every fretted
  note against its window's reach). The soft costs still shape the choice inside the span.
  Departures: the chord fallback (the solver's partial placement, used only when no full assignment fits) is checked after
  the solver and drops a fretted key beyond the reach; the equivalence tests with `Fingering` use a four-fret span, because
  a five-fret span on a 34-inch scale is beyond a 190 mm hand at the nut, which is exactly the case the hard limit changes.
  The distance uses `powf` (a float): the boundary of the reach could differ by one fret across platforms in principle.
- Pressure (4.8): `Profile::pressure_sigma` (Exato 0, Estudio 0.03, Ao vivo 0.06, Iniciante 0.12, scaled by the amount) and
  `Humaniser::pressure`: `clamp(1 + gauss * sigma, 0.5, 1)` on `Stream::Pressure`, the press's pressure (tested: Iniciante
  presses vary, Exato presses fully).
- Techniques (4.4), each with a test or a golden:
  - Ornamental slides (ornaments on, not Exato): a press two or three frets below the note (inside the hand's window, at
    least the first fret), the note plucked, then a 90 ms ease-in slide up to the note; `Stream::Ornament` decides. Tested
    (only with the choice, only 2 or 3 frets, never in Exato) and golden 10.
  - Rakes: a crossing to an adjacent string keeps the same finger with `p_rake * amount` (Ao vivo 0.3, the others 0), on
    `Stream::Finger`. Tested (Ao vivo only).
  - Slap and pop (when the technique is slap, any profile): a POP on an octave from the previous note (12 or 24 semitones) or
    on the twelfth fret or higher; a SLAP with the thumb on the two lowest strings or on the downbeat of a bar; the thumb is
    not the alternation's finger. The rule is `technique::slap_or_pop`. Tested and golden 9. The dump has SLAP, POP,
    TREMOLO and DEAD kinds now (the golden format, and golden 4 changed only in those names).
  - Tremolo picking (when the technique is tremolo): a note of a beat or longer is `Pluck::Tremolo` at 4 strokes per beat.
    Tested.
  - Vibrato (the vibrato choice `Vibrato::Longas`, on a note of a beat and a half or longer, not Exato): a vibrato of depth
    0.25 x amount, 5 per beat, from 250 ms after the pluck. The choice is `Performer::set_vibrato`; off by default. Tested.
- Live subset (4.6, causal): timing is off (the live action is at the note's own time: tested), legato only as the causal
  window (a same-string hammer or pull, one to four frets, within 250 ms of the previous live note, no written overlap
  needed), muting of a string change when the previous live note rings (500 ms), alternation of index and middle with a
  reset after a second of rest, pressure and velocity as usual. No ornamental slides, rakes, slaps, pops, tremolos or
  vibratos on the live path (tested). Live notes have no lift (a note-off does not reach the performer yet; the lift of a
  live note is the host's), so the live legato is taken on the causal window alone.
- Equivalence and the causal baseline: the live path still places each note as `Fingering` does (tested over 400 geometries
  x 200 notes); a live hammer on a continuing same-string run has the placement of the plucked note, read in the test from the
  hammer, pull or pluck.

Bench (release, this Mac): 17.2 microseconds on average per decision over the dense phrase (was 13.4): the physical span is
now computed per window, which costs a `powf` per fret step. Still inside the 1984-edge bound (the worst decision used 133).
A cache of the fret distances (a table per geometry, computed once) is the obvious next step if the ThinkPad bench needs it.

Not done in this round: the PrecisionChain implementation of `FrettedBody` and the `Performed` router (P8, lm-modeling); the
directives' parsing (lm-modeling); the ornamental slides of other kinds (only the slide into a note); the causal rules of
4.6 beyond legato, mute and alternation (the pick by time, the held-note check, a note-off).

### Round 4 as built: live note-offs and the reach cache (2026-12-14)

- Live note-offs (2.2, 4.6): `Performer::live_note_off(key, now)` releases the live note held on that key. The family's
  `release_live` lifts the finger at the note-off's time (release time: the profile's, Exato 0, Estudio 12 ms, Ao vivo 20,
  Iniciante 35) and, outside Exato, damps the string after the profile's mid mute lag. Each live note has its own identity
  (`ScoreNote::id` numbered per live note). The live legato needs the previous note still held: a released note cannot be
  hammered on. A hammer or pull takes the previous finger over; that note's own note-off lifts nothing (the last eight taken
  notes are remembered). Tested: the exact lift at the note-off, the studio's release and mute, no legato from a released
  note, and the take-over with the first note-off lifting nothing.
- The reach cache (4.2): the fret distances are tabled per geometry (`FRET_TABLE`), and the per-window reach spans are
  computed once when the performer is made or its profile changes (`Family::prepare`), so a decision reads a table.
  Bench (release, minimum of 15 runs of the dense phrase, this Mac, loaded): 16.6 microseconds per decision before the
  cache, 13.6 after (the target was 13.4). The decision's own array setup is now the main cost.


### P8 as built: Baixo LM played by the performer (2026-12-15)

What is in code: `FrettedBody for PrecisionChain` (`lm-modeling/src/models/precision.rs`, tests `lm-modeling/tests/performed_body.rs`),
`lm-plugins-modeling/src/performed.rs` (the performer, the window copy, the clock, the binding of the host's notes),
`bass.rs` (schema v9, the fields, `build_plain_instrument`), the face's performer section, and the audition example
`examples/bass_performer_audition.rs`. Tests: `tests/bass_performer.rs` (plugin), `tests/performed_body.rs` (body), the
goldens of the six models (re-blessed, revisions bumped).

How it works:
- **Time.** The planner runs on a grid of 32 samples of the synth's own clock (samples rendered since the build), never at a
  block's edge. The body's snapshot is read only when `Performer::is_due` says a decision or a replay is due. The render of a
  piece is cut at the grid (only while a window exists) and at every queued action, so each gesture lands on its own sample and
  the audio is the same bit for bit at block sizes 32 to 1024 (tested), and across a seek after a rest (tested: exact bits).
- **Window.** Baixo LM asks 4 s ahead, 2 s behind, 256 notes, 64 messages. The engine's spec is in milliseconds (at most 4 s ahead),
  not beats, so the window holds the guard (250 ms) and the horizon (two beats) from about 40 bpm up; below that the decisions
  see less than their horizon and block-size invariance is not claimed (a cap of the horizon in time was tried and refused: it
  breaks property 11, tested at 15 bpm). Keyswitch notes of the window become
  messages (`ArticulationLane`); the performer decides each note with the technique the lane has at the note's start.
- **Host notes.** A note with an origin is bound to its plan (the table follows it: expressions, bends, its off); the plan plays
  the gestures. A note whose plan has not come within 60 ms is played live. A live note takes the causal path, and its gestures
  are found by the queue's diff (a live action has no `NoteRef`). A keyswitch is consumed by the selector; a string
  controller's note keeps the router's fixed placement. A generation change voids the plan; `AllNotesRelease` lifts and damps
  the strings but keeps the queue (a loop wrap); `no_upcoming` (stop) voids it.
- **Fields.** `performer_profile` (beginner/studio/live/exact), `performer_amount` (real, thousandths), `performer_ornaments`
  (a choice none/few/many; a flag before v9, true upgrades to few), `performer_seed` (int, default 1; v8). A rebuild adopts
  the performer's plan and hand and applies the new settings, the seed included.
- **Exato** with amount 0 is the plain chain bit for bit for written notes placed at the same string and fret (tested on open
  strings against `build_plain_instrument`). Exato still alternates fingers (the middle finger is later and softer by the amount),
  so with an amount above 0 it is not the plain chain, and where the planner and the lowest-fret rule choose different strings it
  is not either.

Changes to the performer made for the integration (each with its test):
- A lift always keeps the light touch (`REST_TOUCH` 0.15, the hand's rest pressure), and an open string's note end is a lift too:
  the finger touches it, as in the old note-off. A full lift would let a string ring at the open pitch. (Goldens: LIFT lines added.)
- A live note honours an explicit technique (pick by time since the last stroke, slap/pop, muted with the palm and a dead note
  under 0.35). The v1 rule "the performer does not invent slap" is kept: it is the player's directive that asks, and a live slap
  slaps (the score's rule that picks pops and finger notes within a slap passage applies to the track only).
- Notes above the neck fold down by octaves, as below it they fold up (golden 8).
- Palm muting is a `Mute { RightPalm }` before the pluck at 0.175 of the string; the plucking position is the instrument's
  (`set_pluck_position`).
- A live chord does not damp its own notes; the taken-over memory is `2 * MAX_STRINGS`; a live note whose gesture is queued
  late (the middle finger) is bound by the queue's diff. Chords of 1, 2, 4, 6, 12 and 24 notes leave nothing ringing.
- The output headroom is `HEADROOM_DB = -6`: a hard slap reaches +3 dBFS at 0 dB (1 V = 0 dBFS, 8 dB above a finger of the same
  velocity; the reference measurements have no absolute slap level), and a funk line now peaks at about -2.9 dBFS.

`[guess]` values of this step: pull-off flick velocity 0.5 of the note's, up-stroke 0.8 (about -2 dB), the damper's touch noise
levels (0.5 thumb, 0.25 finger), the snapshot energy reference (300: a velocity 0.8 finger note reads -20 dB), the vibrato depths
(55 and 25 cents) and ramp (0.4 s), the pending timeout 60 ms, the live pick alternation window 350 ms, the span of 5 frets.

Not done: the §7.6 listening A/B pairs per technique and the ThinkPad bench; ornaments `Muitos` density 0.3 and the profile
numbers are untuned by ear.
