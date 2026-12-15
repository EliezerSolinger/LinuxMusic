//! [`ModelSynth`]: any [`lm_modeling::Model`] as an [`lm_plugin::element_instrument::ElementSynth`].
//!
//! It is the glue of the whole path, and the only place that knows both worlds: host notes in (ids, channels,
//! expressions, CCs), the model's router choosing the element and the fret, the articulation selector (keyswitch,
//! CC lane, automatic rules), the pedals' dampers, the MPE table, and the compiled chain out to the output channels.

use std::marker::PhantomData;

use lm_modeling::control::{
    ArticulationSelector, CHANNELS, Expr, NoteFacts, NoteTable, Pedals, StringChannels, TuningGrid, key_hz_in,
};
use lm_modeling::{
    ChainOps, ChainOut, Controls, GestureHint, GestureInput, MAX_BLOCK, MAX_MICS, Model, NoteId as MNoteId, Placement,
    ReleaseAction, RouteCtx, Router, SampleRate,
};
use lm_plugin::element_instrument::{ElementNote, ElementOut, ElementSynth, MAX_LIVE};
use lm_render::{Expression, NoteId};

/// Notes followed at once: the host's limit ([`MAX_LIVE`]), so a note the host accepts always has room here
pub const MAX_NOTES: usize = MAX_LIVE;

/// The parameters every model instrument has, in index order: the general controls (section 3.4) and the output level
pub mod p {
    /// Strings new (0) to old (1)
    pub const STRINGS: usize = 0;
    /// Pickup blend
    pub const PICKUP: usize = 1;
    /// The instrument's own tone control
    pub const TONE: usize = 2;
    /// Mic distance
    pub const DISTANCE: usize = 3;
    /// Mechanical noise
    pub const NOISE: usize = 4;
    /// Output level, dB
    pub const LEVEL: usize = 5;
    /// How many
    pub const COUNT: usize = 6;
}

/// Pitch bend range of a channel's bend message (not MPE) on a model that bends, semitones **[guess]**
const GLOBAL_BEND_RANGE: f32 = 2.0;

/// A model as an element synth
pub struct ModelSynth<M: Model> {
    chain: M::Chain,
    router: M::Router,
    selector: ArticulationSelector,
    pedals: Pedals,
    notes: NoteTable,
    controls: Controls,
    /// The project's tuning grid: the pitch of every key, and what the strings' design tables are built on
    tuning: TuningGrid,
    rate: SampleRate,
    gain: f32,
    time_s: f64,
    last_on_s: f64,
    /// Elements whose key came up but whose damper is still (partly) lifted by a pedal
    pending: u128,
    /// The key each element last sounded, for the pedals
    element_key: [u8; 128],
    /// Pitch bend of each channel (not MPE), semitones: a channel's bend bends the notes started on it, and channel 0
    /// (the master) bends every note
    bend: [f32; CHANNELS],
    /// The string each channel names, when the controller is a string controller
    strings: Option<StringChannels>,
    pickup: [f32; MAX_BLOCK],
    mics: [[f32; MAX_MICS]; MAX_BLOCK],
    _model: PhantomData<M>,
}

impl<M: Model> std::fmt::Debug for ModelSynth<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelSynth").field("model", &M::KEY).field("notes", &self.notes.len()).finish_non_exhaustive()
    }
}

impl<M: Model> ModelSynth<M> {
    /// Builds the chain and the router (allocates: off the audio thread). `keyswitch_base` is the first keyswitch
    /// key, `articulation_cc` the CC lane
    pub fn new(rate: SampleRate, controls: Controls, keyswitch_base: u8, articulation_cc: u8) -> Self {
        Self::new_tuned(rate, controls, TuningGrid::EQUAL, keyswitch_base, articulation_cc)
    }

    /// As [`new`](Self::new) on the project's tuning grid (A4, temperament, stretch): the notes' pitches come from it
    /// and the chain is built on it ([`Model::build_tuned`]), so every key is a node of the strings' design tables.
    pub fn new_tuned(
        rate: SampleRate,
        controls: Controls,
        tuning: TuningGrid,
        keyswitch_base: u8,
        articulation_cc: u8,
    ) -> Self {
        let chain = M::build_tuned(rate, &controls, &tuning);
        Self::with_chain(chain, rate, controls, tuning, keyswitch_base, articulation_cc)
    }

    /// As [`new_tuned`](Self::new_tuned) with a chain the caller built (off the audio thread) from more than the
    /// general controls: a string set, a variation. The router comes from the model as usual
    pub fn with_chain(
        chain: M::Chain,
        rate: SampleRate,
        controls: Controls,
        tuning: TuningGrid,
        keyswitch_base: u8,
        articulation_cc: u8,
    ) -> Self {
        Self {
            chain,
            tuning,
            router: M::router(&controls),
            selector: ArticulationSelector::new(M::ARTICULATIONS, keyswitch_base, articulation_cc),
            pedals: Pedals::new(),
            notes: NoteTable::new(MAX_NOTES),
            controls,
            rate,
            gain: 1.0,
            time_s: 0.0,
            last_on_s: f64::NEG_INFINITY,
            pending: 0,
            element_key: [0; 128],
            bend: [0.0; CHANNELS],
            strings: None,
            pickup: [0.0; MAX_BLOCK],
            mics: [[0.0; MAX_MICS]; MAX_BLOCK],
            _model: PhantomData,
        }
    }

    /// The chain (tests)
    pub fn chain(&self) -> &M::Chain {
        &self.chain
    }

    /// The chain, mutably (tests)
    pub fn chain_mut(&mut self) -> &mut M::Chain {
        &mut self.chain
    }

    /// The pedals' state
    pub fn pedals(&self) -> &Pedals {
        &self.pedals
    }

    /// The articulation selector
    pub fn selector(&self) -> &ArticulationSelector {
        &self.selector
    }

    /// The articulation selector, mutably (the instrument's own default articulation)
    pub fn selector_mut(&mut self) -> &mut ArticulationSelector {
        &mut self.selector
    }

    /// The sounding notes
    pub fn notes(&self) -> &NoteTable {
        &self.notes
    }

    /// Sets the keyswitch base key and the CC lane (a field changed)
    pub fn set_articulation_source(&mut self, keyswitch_base: u8, cc: u8) {
        self.selector.set_base(keyswitch_base);
        self.selector.set_cc(cc);
    }

    /// Sets (or clears) the channel-to-string map of a string controller. A channel it names puts its notes on that
    /// string; the router still places the fret.
    pub fn set_string_channels(&mut self, map: Option<StringChannels>) {
        self.strings = map;
    }

    /// Replaces the router (a model whose fingering depends on the build: the tuning, the strings it has)
    pub fn set_router(&mut self, router: M::Router) {
        self.router = router;
    }

    /// Whether a channel names a string (a string controller's map): such a note is placed by the controller, not
    /// by a performer
    pub fn names_string(&self, channel: u8) -> bool {
        self.strings.and_then(|m| m.element_of(channel)).is_some_and(|e| usize::from(e) < self.chain.elements())
    }

    /// A note whose gestures something else plays (the performer drives the chain): the table follows it, so its
    /// expressions, its pitch bends and its note-off find it, but the router and the chain are not touched. `element` is
    /// the string the performer put it on. The note takes the element: the one on it is cut from the table. Returns
    /// `false` when the table has no room
    pub fn register_performed(&mut self, note: &ElementNote, element: u8) -> bool {
        if let Some(old) = self.notes.on_element(element).copied() {
            self.notes.remove(old.id);
            self.pedals.note_off(old.key);
        }
        let base_hz = key_hz_in(&self.tuning, note.key);
        if !self.notes.insert(MNoteId(note.id.0), note.channel, element, note.key, base_hz) {
            return false;
        }
        self.pedals.note_on(note.key);
        self.element_key[usize::from(element & 127)] = note.key;
        self.pending &= !(1u128 << (element & 127));
        let el = usize::from(element);
        let control = self.notes.get(MNoteId(note.id.0)).map(|s| s.control).unwrap_or_default();
        self.chain.control(el, &control);
        if self.channel_bend(note.channel) != 0.0 {
            let hz = self.hz_of(base_hz, control.bend_semitones, note.channel);
            self.chain.set_pitch(el, hz);
        }
        true
    }

    /// The note of a performer leaves the table (its note-off): the performer plays the release. Returns the slot
    pub fn forget_performed(&mut self, id: NoteId) -> Option<lm_modeling::control::NoteSlot> {
        let slot = self.notes.remove(MNoteId(id.0))?;
        self.pedals.note_off(slot.key);
        Some(slot)
    }

    /// The notes in the table leave it, each with the element it sounded on (a release of everything: the caller plays
    /// the release of each)
    pub fn drain_notes(&mut self) -> Option<lm_modeling::control::NoteSlot> {
        let slot = self.notes.pop()?;
        self.pedals.note_off(slot.key);
        Some(slot)
    }

    /// The pitch of a sounding note, Hz, with its own bend and the bend of its channel
    pub fn sounding_hz(&self, id: NoteId) -> Option<f32> {
        self.notes.get(MNoteId(id.0)).map(|s| self.hz_of(s.base_hz, s.control.bend_semitones, s.channel))
    }

    /// The channel bend a note on `channel` takes, semitones: the master's on every note, a member's on the notes
    /// started on its own channel. None of it on a model that has pedals instead of bends (pianos)
    fn channel_bend(&self, channel: u8) -> f32 {
        if M::PEDALS {
            return 0.0;
        }
        let own = if channel == 0 { 0.0 } else { self.bend[usize::from(channel) % CHANNELS] };
        self.bend[0] + own
    }

    /// A note's pitch with its own bend and its channel's, Hz
    fn hz_of(&self, base_hz: f32, note_bend: f32, channel: u8) -> f32 {
        base_hz * libm::exp2f((note_bend + self.channel_bend(channel)) / 12.0)
    }

    /// Ends the note of a slot: the router says what to do with the element
    fn end_note(&mut self, slot: lm_modeling::control::NoteSlot, velocity: f32) {
        self.pedals.note_off(slot.key);
        let element = usize::from(slot.element);
        let damp = match self.router.release(slot.id) {
            ReleaseAction::Damp | ReleaseAction::HammerOff => {
                if M::PEDALS {
                    self.pedals.damper_amount(slot.key)
                } else {
                    1.0
                }
            }
            ReleaseAction::LetRing => 0.0,
        };
        self.chain.note_off(element, velocity);
        if damp > 0.0 {
            self.chain.damp(element, damp);
        }
        if damp < 1.0 && M::PEDALS {
            self.pending |= 1u128 << (slot.element & 127);
        }
    }

    /// The pedals moved: every released element's damper follows
    fn follow_pedals(&mut self) {
        let mut left = self.pending;
        while left != 0 {
            let e = left.trailing_zeros() as usize;
            left &= left - 1;
            let amount = self.pedals.damper_amount(self.element_key[e]);
            self.chain.damp(e, amount);
            if amount >= 1.0 {
                self.pending &= !(1u128 << e);
            }
        }
    }

    fn pitch_all(&mut self) {
        for i in 0..self.notes.len() {
            let Some(s) = self.notes.iter().nth(i).copied() else { break };
            let hz = self.hz_of(s.base_hz, s.control.bend_semitones, s.channel);
            self.chain.set_pitch(usize::from(s.element), hz);
        }
    }
}

impl<M: Model> ElementSynth for ModelSynth<M> {
    const PARAMS: usize = p::COUNT;

    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            p::STRINGS => self.controls.strings = value,
            p::PICKUP => self.controls.pickup = value,
            p::TONE => self.controls.tone = value,
            p::DISTANCE => self.controls.distance = value,
            p::NOISE => self.controls.noise = value,
            p::LEVEL => {
                self.gain = libm::powf(10.0, value / 20.0);
                return;
            }
            _ => return,
        }
        M::retune(&mut self.chain, self.rate, &self.controls);
    }

    fn note_on(&mut self, note: &ElementNote) -> bool {
        if self.selector.key_switch(note.key) {
            // A keyswitch is not played, and its note-off finds no note
            return true;
        }
        let facts = NoteFacts {
            key: note.key,
            velocity: note.velocity,
            overlaps_held: !self.notes.is_empty(),
            now_s: self.time_s,
        };
        let res = self.selector.resolve(&facts);
        let ctx = RouteCtx {
            sounding: self.notes.sounding(),
            articulation: res.articulation.index(),
            since_last_note_s: (self.time_s - self.last_on_s).min(1.0e6) as f32,
        };
        self.last_on_s = self.time_s;
        let Some(routed) = self.router.route(note.key, note.velocity, &ctx) else {
            // out of the instrument's range: nothing sounds, and the note's off finds nothing
            return true;
        };
        // a string controller's channel names the string; the router keeps the fret
        let element = self
            .strings
            .and_then(|m| m.element_of(note.channel))
            .filter(|e| usize::from(*e) < self.chain.elements())
            .unwrap_or(routed.element);
        let placement = Placement {
            element,
            fret: routed.fret,
            gesture_hint: if res.hint == GestureHint::Strike { routed.gesture_hint } else { res.hint },
        };
        // The new note takes the element: the old one on it is cut (the string is re-terminated, not stolen). The
        // cut note's finger is gone from its key, so its key stops counting it (its own off finds no note then)
        if let Some(old) = self.notes.on_element(element).copied() {
            self.notes.remove(old.id);
            self.pedals.note_off(old.key);
        }
        let base_hz = key_hz_in(&self.tuning, note.key);
        if !self.notes.insert(MNoteId(note.id.0), note.channel, element, note.key, base_hz) {
            // no room: the host does not follow the note
            return false;
        }
        self.pedals.note_on(note.key);
        self.element_key[usize::from(element & 127)] = note.key;
        self.pending &= !(1u128 << (element & 127));
        let control = self.notes.get(MNoteId(note.id.0)).map(|s| s.control).unwrap_or_default();
        let hz = self.hz_of(base_hz, control.bend_semitones, note.channel);
        let el = usize::from(element);
        self.chain.damp(el, 0.0);
        self.chain.control(el, &control);
        if placement.gesture_hint == GestureHint::Legato {
            // hammer-on, pull-off, slide: the string is re-terminated at the new pitch, not excited again
            self.chain.set_pitch(el, hz);
        } else {
            let g = M::gesture(&GestureInput {
                velocity: note.velocity,
                placement,
                articulation: res.articulation,
                alternate_finger: res.alternate_finger,
                control,
                una_corda: self.pedals.una_corda(),
            });
            self.chain.note_on(el, hz, &g);
        }
        true
    }

    fn note_off(&mut self, id: NoteId, velocity: f32) {
        if let Some(slot) = self.notes.remove(MNoteId(id.0)) {
            self.end_note(slot, velocity);
        }
    }

    fn expression(&mut self, id: NoteId, expression: Expression, value: f32, _ramp: u32) {
        let e = match expression {
            Expression::Tuning => Expr::Bend,
            Expression::Pressure => Expr::Pressure,
            Expression::Timbre => Expr::Timbre,
            Expression::Pan => return,
        };
        // (the element smooths a pitch change over about 5 ms: the host's ramp is not needed)
        if let Some((element, control)) = self.notes.express(MNoteId(id.0), e, value) {
            let el = usize::from(element);
            self.chain.control(el, &control);
            if e == Expr::Bend
                && let Some(s) = self.notes.get(MNoteId(id.0))
            {
                let hz = self.hz_of(s.base_hz, control.bend_semitones, s.channel);
                self.chain.set_pitch(el, hz);
            }
        }
    }

    fn midi(&mut self, bytes: [u8; 3]) {
        match bytes[0] & 0xF0 {
            0xB0 => {
                let (cc, v) = (bytes[1], bytes[2]);
                if self.selector.control_change(cc, v) {
                    return;
                }
                if M::PEDALS && self.pedals.control_change(cc, v) {
                    self.follow_pedals();
                }
            }
            // A channel's own bend (a plain, non-MPE channel; an MPE member's arrives as the note's expression)
            0xE0 => {
                let channel = usize::from(bytes[0] & 0x0F);
                let v = (i32::from(bytes[2] & 0x7F) << 7) | i32::from(bytes[1] & 0x7F);
                self.bend[channel] = ((v - 8192) as f32 / 8192.0).clamp(-1.0, 1.0) * GLOBAL_BEND_RANGE;
                self.pitch_all();
            }
            _ => {}
        }
    }

    fn release_all(&mut self) {
        while let Some(slot) = self.notes.pop() {
            self.end_note(slot, 0.0);
        }
    }

    fn sound_off(&mut self) {
        self.chain.reset();
        self.notes.clear();
        self.pedals.reset();
        self.selector.reset_notes();
        self.pending = 0;
        self.bend = [0.0; CHANNELS];
    }

    fn render(&mut self, out: &mut ElementOut<'_, '_>) {
        let total = out.frames();
        let channels = out.channels();
        let mut at = 0;
        while at < total {
            let n = (total - at).min(MAX_BLOCK);
            let mut piece = ChainOut {
                pickup: if M::MICS == 0 { &mut self.pickup[..n] } else { &mut [] },
                mics: if M::MICS > 0 { &mut self.mics[..n] } else { &mut [] },
            };
            self.chain.render(&mut piece);
            let g = self.gain;
            if M::MICS == 0 {
                // one pickup signal, to every channel of the first output
                let first = M::OUTPUTS.first().map_or(1, |o| usize::from(o.channels)).min(channels);
                for ch in 0..first {
                    let dst = &mut out.channel(ch)[at..at + n];
                    for (d, s) in dst.iter_mut().zip(&self.pickup[..n]) {
                        *d += *s * g;
                    }
                }
            } else {
                for ch in 0..channels.min(M::MICS) {
                    let dst = &mut out.channel(ch)[at..at + n];
                    for (d, s) in dst.iter_mut().zip(&self.mics[..n]) {
                        *d += s[ch] * g;
                    }
                }
            }
            at += n;
        }
        self.time_s += total as f64 / f64::from(self.rate.hz());
    }

    fn can_adopt(&self, old: &Self) -> bool {
        self.rate == old.rate
    }

    fn adopt(&mut self, old: &mut Self) {
        std::mem::swap(&mut self.chain, &mut old.chain);
        // `old.chain` is now the chain just built off the audio thread from the new state, with the resonators' design
        // tables for the new parameters (and tuning); the running chain takes them and hands its old ones back in
        // it, to be dropped with the retired instrument on the control thread
        self.chain.adopt_designs(&mut old.chain);
        std::mem::swap(&mut self.router, &mut old.router);
        std::mem::swap(&mut self.pedals, &mut old.pedals);
        std::mem::swap(&mut self.notes, &mut old.notes);
        std::mem::swap(&mut self.pending, &mut old.pending);
        std::mem::swap(&mut self.element_key, &mut old.element_key);
        self.bend = old.bend;
        self.time_s = old.time_s;
        self.last_on_s = old.last_on_s;
        M::retune(&mut self.chain, self.rate, &self.controls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testmodel::{FIRST_KEY, MicsModel, SineModel};
    use lm_modeling::control::{StringChannels, TuningGrid, key_hz};

    fn on(id: u32, channel: u8, key: u8) -> ElementNote {
        ElementNote { id: NoteId(id), channel, key, velocity: 0.8, origin: None }
    }

    fn sine() -> ModelSynth<SineModel> {
        ModelSynth::new(SampleRate::new(48_000.0), Controls::default(), 24, 32)
    }

    fn bend_bytes(channel: u8, value: u16) -> [u8; 3] {
        [0xE0 | channel, (value & 0x7F) as u8, (value >> 7) as u8]
    }

    #[test]
    fn the_synth_and_the_host_share_one_note_limit() {
        assert_eq!(MAX_NOTES, MAX_LIVE, "a note the host accepts must fit the table too");
    }

    #[test]
    fn a_channels_bend_bends_the_notes_on_that_channel_only() {
        let mut m = sine();
        assert!(m.note_on(&on(1, 1, 60)));
        assert!(m.note_on(&on(2, 0, 62)));
        // channel 2 (index 1), a full bend up: two semitones (the bend range)
        m.midi(bend_bytes(1, 16383));
        let up = key_hz(60) * libm::exp2f(2.0 / 12.0);
        assert!((m.sounding_hz(NoteId(1)).unwrap() - up).abs() < 0.01, "channel 2's note bends");
        assert!((m.sounding_hz(NoteId(2)).unwrap() - key_hz(62)).abs() < 0.01, "channel 1's note does not");
    }

    #[test]
    fn notes_sound_at_the_pitches_of_the_projects_tuning_grid() {
        // A4 = 432 Hz, with a stretch: key 69 is exactly 432 Hz, and the others follow the same grid the strings'
        // design tables are built on
        let mut tuning = TuningGrid::equal(432.0);
        tuning.stretch_cents_per_octave = 3.0;
        let mut m = ModelSynth::<SineModel>::new_tuned(SampleRate::new(48_000.0), Controls::default(), tuning, 24, 32);
        assert!(m.note_on(&on(1, 0, 69)));
        assert!(m.note_on(&on(2, 0, 81)));
        assert_eq!(m.sounding_hz(NoteId(1)).unwrap(), 432.0);
        let want = tuning.key_hz(81) as f32;
        assert_eq!(m.sounding_hz(NoteId(2)).unwrap(), want);
        assert!(want > 864.0, "the stretch lifts the octave above A4");
        // the default grid is the old equal temperament on 440
        assert_eq!(key_hz(69), 440.0);
        assert_eq!(key_hz(60), 261.625_58);
    }

    #[test]
    fn the_master_channel_bends_every_note() {
        let mut m = sine();
        assert!(m.note_on(&on(1, 0, 60)));
        assert!(m.note_on(&on(2, 3, 62)));
        m.midi(bend_bytes(0, 0));
        assert!((m.sounding_hz(NoteId(1)).unwrap() - key_hz(60) * libm::exp2f(-2.0 / 12.0)).abs() < 0.01);
        assert!((m.sounding_hz(NoteId(2)).unwrap() - key_hz(62) * libm::exp2f(-2.0 / 12.0)).abs() < 0.01);
    }

    #[test]
    fn a_cut_note_releases_its_key_and_the_other_key_holder_keeps_it() {
        // MicsModel has pedals: the key count matters. Two notes on one key land on one element (the second cuts
        // the first); the second's off must leave the key up.
        let mut m = ModelSynth::<MicsModel>::new(SampleRate::new(48_000.0), Controls::default(), 24, 32);
        assert!(m.note_on(&on(1, 0, 60)));
        assert!(m.note_on(&on(2, 0, 60)));
        m.note_off(NoteId(2), 0.0);
        assert!(!m.pedals().is_held(60), "both notes are gone: the key is up");
        m.note_off(NoteId(1), 0.0);
        assert!(!m.pedals().is_held(60));
    }

    #[test]
    fn a_string_channel_names_the_string_and_the_router_keeps_the_fret() {
        let mut m = sine();
        m.set_string_channels(StringChannels::from_pairs(&[(3, 7)]));
        assert!(m.note_on(&on(1, 3, 60)));
        assert!(m.note_on(&on(2, 0, 62)));
        assert_eq!(m.notes().get(MNoteId(1)).unwrap().element, 7, "channel 4 is string 7");
        assert_eq!(m.notes().get(MNoteId(2)).unwrap().element, (62 - FIRST_KEY), "unnamed: the key");
    }

    #[test]
    fn a_string_channel_past_the_last_element_is_not_taken() {
        let mut m = sine();
        m.set_string_channels(StringChannels::from_pairs(&[(3, 250)]));
        assert!(m.note_on(&on(1, 3, 60)));
        assert_eq!(m.notes().get(MNoteId(1)).unwrap().element, 60 - FIRST_KEY);
    }
}
