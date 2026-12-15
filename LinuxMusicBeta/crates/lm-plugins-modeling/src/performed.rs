//! The performer inside Baixo LM (docs/lm-performer-architecture.md 2.6, 5.4): the bass plays like a bassist.
//!
//! [`Performed`] owns a `Performer<BassFamily>` and everything between it and the host: the copy of the engine's window
//! (converted into the performer's own types, in storage sized once), the clock, the gestures the performer queued, and
//! the binding of the host's notes to the plan. The synth ([`crate::bass::BassSynth`]) gives it the window of each
//! block, its live notes, and the pieces of the render; the gestures go to the chain through `FrettedBody`.
//!
//! # Time and determinism
//!
//! The planner runs on the audio thread, on a grid of [`GRID`] samples of the synth's own clock (the samples it has
//! rendered since it was built), never at a block's edge: the notes decided at a grid step, the body's snapshot they read
//! and the window they see do not depend on how the host cut its blocks, so a render is the same bit for bit at any block
//! size (the window must reach the horizon of the notes it decides, two beats after the guard of 250 ms: the 4 s the synth
//! asks for, the most the engine gives, holds it down to about 40 bpm; the spec is in milliseconds, so below that the
//! decisions see less than their horizon and the plan may then depend on the block size).
//!
//! The render of a piece is cut at the grid and at every action the performer has queued, so a gesture lands on its own
//! sample.
//!
//! # The host's notes
//!
//! * a note of the track (its `NoteOn` carries an origin): the plan has it, or will have it within a few milliseconds
//!   (after a seek the look-behind is replayed first). The host's event only binds it to the plan: the note table
//!   follows it (expressions, bends, its off) and the gestures come from the plan at their own times. A note the plan
//!   does not give within [`PENDING_MS`] is played live;
//! * a live note (no origin): the causal path of the performer, at once;
//! * a keyswitch note is consumed by the selector, as it is without a performer; the performer reads the keyswitches and
//!   the technique CC of the window itself, for the notes of the track.

use lm_modeling::control::Articulation;
use lm_modeling::models::precision::{ARTICULATIONS, PrecisionChain, StringLayout};
use lm_performer::action::Action;
use lm_performer::core::profile::Ornaments;
use lm_performer::core::profile::Profile;
use lm_performer::fretted::FrettedGeometry;
use lm_performer::fretted::action::Damper;
use lm_performer::fretted::action::{FrettedAction, Pluck};
use lm_performer::fretted::bass::{BassFamily, REST_TOUCH};
use lm_performer::fretted::body::{FrettedBody, execute};
use lm_performer::fretted::snapshot::FrettedSnapshot;
use lm_performer::{
    Amount, ArticulationLane, ExprSummary, NoteRef, Performer, ProfileId, SampleTime, ScoreMidi, ScoreNote, Window,
};
use lm_render::{BEND_PRESSURE, BEND_TIMBRE, BEND_TUNING, LookaheadSpec, NoteId, NoteKey, UpNote, Upcoming};

use lm_plugin::element_instrument::{ElementNote, ElementOut, ElementSynth};

use crate::synth::ModelSynth;
use lm_modeling::models::precision::Precision;

/// The planner's grid, samples of the synth's clock: the decisions are made at its steps
pub const GRID: usize = 32;

/// How long after its start a note of the track waits for its plan before it is played live, ms
pub const PENDING_MS: f32 = 60.0;

/// What Baixo LM asks of the engine: the planner needs the commit guard (250 ms) and a horizon of two beats (3 s at 40
/// bpm) beyond it, and a seek replays up to 128 notes behind it
pub const SPEC: LookaheadSpec = LookaheadSpec { ahead_ms: 4_000, behind_ms: 2_000, max_notes: 256, max_midi: 64 };

/// The plan's identities of the notes sounded recently (to bind a host note to a gesture that already played)
const SOUNDED: usize = 64;

/// The notes waiting for their plan
const PENDING: usize = 64;

/// What the instrument's fields say of the performer
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub profile: ProfileId,
    pub amount: Amount,
    pub ornaments: Ornaments,
    pub seed: u64,
    /// The plucking technique the instrument is set to
    pub technique: Articulation,
    /// Where the right hand plucks, a fraction of the string from the bridge
    pub pluck_at: f32,
}

/// A note of the track whose plan has not come yet
#[derive(Clone, Copy, Debug)]
struct Pending {
    note: ElementNote,
    id: NoteRef,
    /// The sample at which it is played live if no plan came
    deadline: SampleTime,
}

/// A note of the performer in the note table
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    id: NoteId,
    /// A live note: its note-off is the player's release, played by the performer
    live: bool,
}

/// The performer of one Baixo LM, and its plumbing
pub struct Performed {
    performer: Performer<BassFamily>,
    settings: Settings,
    lane: ArticulationLane,
    rate: f32,
    // the window of the block, in the performer's types (storage sized at build, never grown)
    behind: Vec<ScoreNote>,
    ahead: Vec<ScoreNote>,
    midi: Vec<ScoreMidi>,
    window: Option<Meta>,
    /// The timeline sample at the start of the next piece
    now: SampleTime,
    /// Samples rendered since the build: the planner's grid
    clock: u64,
    /// The beat's length at the last note the performer decided, samples
    beat: f32,
    /// The notes of the performer in the note table
    held: Vec<Held>,
    pending: Vec<Pending>,
    sounded: [(NoteRef, u8); SOUNDED],
    sounded_at: usize,
    snap: FrettedSnapshot,
}

#[derive(Clone, Copy, Debug)]
struct Meta {
    from: SampleTime,
    generation: u32,
    lap: u32,
    truncated: bool,
}

impl std::fmt::Debug for Performed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Performed").field("settings", &self.settings).field("now", &self.now).finish_non_exhaustive()
    }
}

/// The geometry of a layout as the performer plays it
fn geometry(layout: &StringLayout) -> FrettedGeometry {
    let mut open = [0u8; 6];
    for (o, k) in open.iter_mut().zip(&layout.open[..layout.count]) {
        *o = (*k).clamp(0, 127) as u8;
    }
    FrettedGeometry::new(&open[..layout.count], 0, layout.frets, 5).with_scale_mm(layout.scale_m * 1000.0)
}

/// The identity of a note of the track: the item and the note's number in it (never the lap)
fn note_ref(k: &NoteKey) -> NoteRef {
    let mut z = k.item ^ u64::from(k.n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    NoteRef(z ^ (z >> 31))
}

fn is_pluck(a: &FrettedAction) -> bool {
    matches!(
        a,
        FrettedAction::Pluck { .. }
            | FrettedAction::Hammer { .. }
            | FrettedAction::Pull { .. }
            | FrettedAction::Slide { .. }
    )
}

impl Performed {
    /// The performer of a build (allocates: off the audio thread). `keyswitch_base` and `cc` are the articulation source
    pub fn new(layout: &StringLayout, rate: f32, settings: Settings, keyswitch_base: u8, cc: u8) -> Self {
        let mut performer = Performer::new(
            geometry(layout),
            *Profile::system(settings.profile),
            settings.amount,
            settings.ornaments,
            rate,
            settings.seed,
        );
        let lane = ArticulationLane {
            cc,
            keyswitch_base,
            keyswitches: ARTICULATIONS.keyswitches,
            ranges: ARTICULATIONS.ranges,
            default: settings.technique,
        };
        performer.set_lane(Some(lane));
        performer.set_technique(settings.technique);
        performer.set_pluck_position(settings.pluck_at);
        let cap = usize::from(SPEC.max_notes);
        Self {
            performer,
            settings,
            lane,
            rate,
            behind: Vec::with_capacity(cap),
            ahead: Vec::with_capacity(cap),
            midi: Vec::with_capacity(2 * usize::from(SPEC.max_midi) + 2 * cap),
            window: None,
            now: 0,
            clock: 0,
            beat: 0.0,
            held: Vec::with_capacity(crate::synth::MAX_NOTES),
            pending: Vec::with_capacity(PENDING),
            sounded: [(NoteRef(0), 0); SOUNDED],
            sounded_at: 0,
            snap: FrettedSnapshot::default(),
        }
    }

    /// The settings in force
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The performer (tests: its counters)
    pub fn performer(&self) -> &Performer<BassFamily> {
        &self.performer
    }

    /// The profile, the amount, the ornaments and the plucking position from now on (the notes decided from now on hear
    /// them, section 3.2). The seed, the rate and the geometry are the build's
    pub fn apply(&mut self, s: &Settings) {
        self.performer.set_seed(s.seed);
        self.performer.set_profile(*Profile::system(s.profile));
        self.performer.set_amount(s.amount);
        self.performer.set_ornaments(s.ornaments);
        self.performer.set_pluck_position(s.pluck_at);
        self.lane.default = s.technique;
        self.performer.set_lane(Some(self.lane));
        self.settings = *s;
    }

    /// The plucking position moved (the parameter): the notes decided from now on pluck there
    pub fn set_pluck_at(&mut self, at: f32) {
        self.settings.pluck_at = at;
        self.performer.set_pluck_position(at);
    }

    /// The keyswitch base and the CC of the articulation source changed
    pub fn set_source(&mut self, base: u8, cc: u8) {
        self.lane.keyswitch_base = base;
        self.lane.cc = cc;
        self.performer.set_lane(Some(self.lane));
    }

    /// Takes over what `old` keeps across a rebuild: the performer's plan and hand, the clock, the notes, the window.
    /// The settings of `self` are the new ones and are applied to the performer it takes
    pub fn adopt(&mut self, old: &mut Performed) {
        std::mem::swap(&mut self.performer, &mut old.performer);
        std::mem::swap(&mut self.behind, &mut old.behind);
        std::mem::swap(&mut self.ahead, &mut old.ahead);
        std::mem::swap(&mut self.midi, &mut old.midi);
        std::mem::swap(&mut self.held, &mut old.held);
        std::mem::swap(&mut self.pending, &mut old.pending);
        self.sounded = old.sounded;
        self.sounded_at = old.sounded_at;
        self.window = old.window;
        self.now = old.now;
        self.clock = old.clock;
        self.beat = old.beat;
        let s = self.settings;
        self.apply(&s);
    }

    /// Whether the performer has a window (a transport that plays and a track whose notes reach the synth unchanged)
    pub fn has_window(&self) -> bool {
        self.window.is_some()
    }

    /// The timeline sample at the start of the next piece
    pub fn now(&self) -> SampleTime {
        self.now
    }

    fn is_keyswitch(&self, key: u8) -> bool {
        key >= self.lane.keyswitch_base
            && self
                .lane
                .keyswitches
                .iter()
                .any(|(off, _)| u16::from(self.lane.keyswitch_base) + u16::from(*off) == u16::from(key))
    }

    fn score_note(n: &UpNote) -> ScoreNote {
        ScoreNote {
            id: note_ref(&n.origin),
            lap: n.origin.lap,
            start: n.start,
            len: n.len,
            key: n.key,
            channel: n.channel,
            velocity: n.velocity,
            beat_pos: n.beat_pos,
            beat_len: n.beat_len,
            bar_beats: n.bar_beats,
            bend: ExprSummary {
                tuning: n.bend & BEND_TUNING != 0,
                pressure: n.bend & BEND_PRESSURE != 0,
                timbre: n.bend & BEND_TIMBRE != 0,
                max_semitones: 0.0,
            },
        }
    }

    /// The window of the block about to be processed. A new generation (the music jumped or was edited) voids the plan
    pub fn take_window(&mut self, w: &Upcoming<'_>) {
        self.behind.clear();
        self.ahead.clear();
        self.midi.clear();
        let take = |list: &mut Vec<ScoreNote>, midi: &mut Vec<ScoreMidi>, notes: &[UpNote], lane: &ArticulationLane| {
            for n in notes {
                let ks = n.key >= lane.keyswitch_base
                    && lane
                        .keyswitches
                        .iter()
                        .any(|(off, _)| u16::from(lane.keyswitch_base) + u16::from(*off) == u16::from(n.key));
                if ks {
                    // a keyswitch is a message to the performer, not a note it plays
                    if midi.len() < midi.capacity() {
                        midi.push(ScoreMidi { at: n.start, bytes: [0x90, n.key, 100] });
                    }
                } else if list.len() < list.capacity() {
                    list.push(Self::score_note(n));
                }
            }
        };
        let lane = self.lane;
        take(&mut self.behind, &mut self.midi, w.behind, &lane);
        take(&mut self.ahead, &mut self.midi, w.ahead, &lane);
        for m in w.midi {
            if m.bytes[0] & 0xF0 == 0xB0 && m.bytes[1] == lane.cc && self.midi.len() < self.midi.capacity() {
                self.midi.push(ScoreMidi { at: m.at, bytes: m.bytes });
            }
        }
        // by time; a keyswitch ranks after a control change at the same sample (it wins a tie, as in the selector)
        self.midi.sort_unstable_by_key(|m| (m.at, m.bytes[0] & 0xF0 == 0x90));
        let jumped = self.window.is_none_or(|m| m.generation != w.generation);
        if jumped {
            self.void_plan();
        }
        self.window = Some(Meta { from: w.block_start, generation: w.generation, lap: w.lap, truncated: w.truncated });
        self.now = w.block_start;
    }

    /// The window is gone (the transport stopped, or a note effect comes before the synth): what was planned is void
    pub fn drop_window(&mut self) {
        if self.window.take().is_some() {
            self.void_plan();
        }
    }

    fn void_plan(&mut self) {
        self.performer.clear_queue();
        self.pending.clear();
        self.sounded = [(NoteRef(0), 0); SOUNDED];
        self.sounded_at = 0;
    }

    /// The beat's length at note `id` of the window, samples
    fn beat_of(&self, id: Option<NoteRef>) -> Option<f32> {
        let id = id?;
        self.ahead.iter().chain(&self.behind).find(|n| n.id == id).map(|n| n.beat_len as f32)
    }

    /// The string a note of the track was given: by a gesture that sounded, or one that is queued
    fn element_of(&self, id: NoteRef) -> Option<u8> {
        if let Some((_, e)) = self.sounded.iter().find(|(r, _)| *r == id) {
            return Some(*e);
        }
        self.performer.pending().find(|a| a.note == Some(id) && is_pluck(&a.kind)).map(|a| a.element)
    }

    /// Runs the planner for the grid step now: the notes whose commit time is before the next step are decided, their
    /// gestures queued
    fn decide(&mut self, chain: &PrecisionChain) {
        let Some(m) = self.window else { return };
        let block_end = self.now + GRID as SampleTime;
        let w = Window {
            from: m.from,
            behind: &self.behind,
            ahead: &self.ahead,
            midi: &self.midi,
            lap: m.lap,
            generation: m.generation,
            truncated: m.truncated,
        };
        if self.performer.is_due(&w, block_end) {
            chain.snapshot(&mut self.snap);
            self.performer.feed(&w, block_end, &self.snap);
        }
    }

    fn remember(&mut self, id: NoteRef, element: u8) {
        self.sounded[self.sounded_at] = (id, element);
        self.sounded_at = (self.sounded_at + 1) % SOUNDED;
    }

    /// One gesture of the plan, on the chain; a note of the track that was waiting for it is bound now. Returns the string
    /// of a gesture that starts a note
    fn execute(&mut self, inner: &mut ModelSynth<Precision>, a: &Action<FrettedAction>) -> Option<u8> {
        let chain = inner.chain_mut();
        if matches!(a.kind, FrettedAction::Vibrato { .. } | FrettedAction::Pluck { how: Pluck::Tremolo { .. }, .. })
            && let Some(b) = self.beat_of(a.note)
        {
            self.beat = b;
        }
        if self.beat > 0.0 {
            chain.set_beat(self.beat);
        }
        execute(chain, a);
        if !is_pluck(&a.kind) {
            return None;
        }
        if let Some(id) = a.note {
            self.remember(id, a.element);
            if let Some(i) = self.pending.iter().position(|p| p.id == id) {
                let p = self.pending.remove(i);
                if inner.register_performed(&p.note, a.element) {
                    self.held.push(Held { id: p.note.id, live: false });
                }
            }
        }
        Some(a.element)
    }

    /// Every gesture due at or before `upto`, in order; the string of the last one that started a note
    fn fire(&mut self, inner: &mut ModelSynth<Precision>, upto: SampleTime) -> Option<u8> {
        let mut started = None;
        while let Some(a) = self.performer.pop_due(upto) {
            if let Some(e) = self.execute(inner, &a) {
                started = Some(e);
            }
        }
        started
    }

    // ---- the host's notes ----

    /// A live note: the causal path, at once. Returns whether the host follows the note (false: no room for it)
    pub fn live_note_on(&mut self, inner: &mut ModelSynth<Precision>, note: &ElementNote) -> bool {
        self.fire(inner, self.now);
        let technique = inner.selector().current();
        self.performer.set_technique(technique);
        inner.chain().snapshot(&mut self.snap);
        // the live gestures already queued (a chord's middle finger plucks a few milliseconds late): the new note's is
        // the one that is not among them
        let mut before = [(0 as SampleTime, 0u8); 32];
        let mut n_before = 0;
        for a in self.performer.pending().filter(|a| a.note.is_none() && is_pluck(&a.kind)) {
            if n_before < before.len() {
                before[n_before] = (a.at, a.element);
                n_before += 1;
            }
        }
        if !self.performer.live_note_on(note.key, note.velocity, self.now, &self.snap) {
            // out of the instrument's range: nothing sounds, and the note's off finds nothing
            return true;
        }
        let mut element = self.fire(inner, self.now);
        if element.is_none() {
            element = self
                .performer
                .pending()
                .filter(|a| a.note.is_none() && is_pluck(&a.kind))
                .find(|a| !before[..n_before].contains(&(a.at, a.element)))
                .map(|a| a.element);
        }
        match element {
            Some(element) => {
                let ok = inner.register_performed(note, element);
                if ok {
                    self.held.push(Held { id: note.id, live: true });
                }
                ok
            }
            None => true,
        }
    }

    /// A note of the track: bound to its plan, or waiting for it
    pub fn planned_note_on(&mut self, inner: &mut ModelSynth<Precision>, note: &ElementNote, origin: &NoteKey) -> bool {
        let id = note_ref(origin);
        match self.element_of(id) {
            Some(e) => {
                let ok = inner.register_performed(note, e);
                if ok {
                    self.held.push(Held { id: note.id, live: false });
                }
                ok
            }
            None => {
                if self.pending.len() < self.pending.capacity() {
                    let deadline = self.now + (PENDING_MS * self.rate / 1000.0) as SampleTime;
                    self.pending.push(Pending { note: *note, id, deadline });
                    true
                } else {
                    self.live_note_on(inner, note)
                }
            }
        }
    }

    /// A note of the performer ends. Returns whether it was the performer's
    pub fn note_off(&mut self, inner: &mut ModelSynth<Precision>, id: NoteId) -> bool {
        if let Some(i) = self.pending.iter().position(|p| p.note.id == id) {
            self.pending.remove(i);
            return true;
        }
        let Some(i) = self.held.iter().position(|h| h.id == id) else { return false };
        let h = self.held.remove(i);
        if let Some(slot) = inner.forget_performed(id)
            && h.live
        {
            // the player's release: the finger lifts, and the profile damps the string
            self.performer.live_note_off(slot.key, self.now);
            self.fire(inner, self.now);
        }
        true
    }

    /// Every note ends (a stop, a locate, a loop wrap): the strings the performer holds are lifted and damped. What the
    /// plan still has queued stays (the loop's next lap is in it); a locate voids it with the new generation
    pub fn release_all(&mut self, inner: &mut ModelSynth<Precision>) {
        self.pending.clear();
        let held = std::mem::take(&mut self.held);
        for h in &held {
            if let Some(slot) = inner.forget_performed(h.id) {
                let chain = inner.chain_mut();
                let el = usize::from(slot.element);
                chain.lift(el, REST_TOUCH, 0.0);
                chain.mute(el, Damper::RightThumb, 1.0, 4.0);
            }
        }
        self.held = held;
        self.held.clear();
    }

    /// Silence now: the plan is void
    pub fn sound_off(&mut self) {
        self.held.clear();
        self.pending.clear();
        self.performer.clear_queue();
    }

    // ---- the render ----

    /// Renders one piece of the host's block: on the planner's grid it decides, and the render is cut at every gesture
    /// the plan has, so each lands on its own sample
    pub fn render(&mut self, inner: &mut ModelSynth<Precision>, out: &mut ElementOut<'_, '_>) {
        let total = out.frames();
        let mut at = 0usize;
        while at < total {
            if self.clock % GRID as u64 == 0 {
                self.decide(inner.chain());
            }
            // a note of the track whose plan never came is played live
            while let Some(i) = self.pending.iter().position(|p| p.deadline <= self.now) {
                let p = self.pending.remove(i);
                self.live_note_on(inner, &p.note);
            }
            self.fire(inner, self.now);
            // (without a window nothing is decided: the piece is cut only where a gesture is due)
            let mut end = total;
            if self.window.is_some() {
                end = end.min(at + GRID - (self.clock % GRID as u64) as usize);
            }
            if let Some(t) = self.performer.next_at()
                && t > self.now
            {
                end = end.min(at + (t - self.now).min(total as SampleTime) as usize);
            }
            let n = end - at;
            inner.render(&mut out.part(at, n));
            self.now += n as SampleTime;
            self.clock += n as u64;
            at = end;
        }
    }
}
