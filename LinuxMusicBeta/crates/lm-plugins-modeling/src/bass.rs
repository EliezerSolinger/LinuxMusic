//! **Baixo LM**: the physical-modeling bass instrument (docs/baixo-lm-plan.md, docs/baixo-lm-study-feedback-plugin.md
//! part B). DSP and state only: the face is built from this schema.
//!
//! One instrument, the model chosen by the field `model`. Today the Precision, the Jazz Bass '60s (4 strings), the
//! StingRay (4 strings, active 2-band preamp), the Höfner 500/1 (4 strings, 30 in), the Jazz Bass V (5 strings) and the
//! Ibanez SR506 (6 strings, active EQ) are available ([`AVAILABLE_MODELS`]); the other keys of [`MODELS`] are listed so
//! the face can show them as "not yet": a state that holds one still builds, as the Precision (it is ignored, never an
//! error, so no project fails to open).
//!
//! # State (schema `plugin:baixo-lm`, version 9)
//!
//! LM instruments have **no user presets**: the only variations are the system ones, the choices below.
//!
//! * the knobs of the real instrument, parameters (automatable, glided by the host): `volume` and `tone`, `0..=10`
//!   like the pots' numbers, default 10 (the Precision's volume pot and tone pot, their real 250k audio taper and
//!   0.1 µF network). Each model has the knobs of the real instrument and ignores the others ([`knobs_of`]):
//!   Precision `volume`, `tone`; Jazz `volume` (neck), `volume_2` (bridge), `tone`; Jazz Bass V the same; StingRay
//!   `volume`, `treble`, `bass`; Höfner 500/1 `volume` (rhythm), `volume_2` (solo); SR506 `volume`, `balance`, `bass`,
//!   `mid`, `treble`;
//! * `pluck_at` (version 7), a parameter too: where the string is plucked, a fraction of its length from the bridge,
//!   `0.02..=0.30`, `0.09` the measured fingertip; it moves the excitation point live (the named places of the old
//!   choice are [`PLUCK_POSITIONS`] and [`pluck_position_value`]);
//! * everything else is a choice field (never a knob): `model`, `strings` (`stock`, the model's own strings, the
//!   default; the reference `roundwound` set; `flatwound`), `pickup_select`
//!   (the Höfner's rhythm or solo) and `bass_switch` (the Höfner's bass cut, off or on), `technique`
//!   (also the keyswitch and the CC lane), `string_age`, `hand_firmness`, `vibrato`,
//!   `playing_noises` and `stage_feedback`; plus the two integers of the articulation source, `articulation_cc` and
//!   `keyswitch_base`.
//! * the performer (version 6; the seed version 8): `performer_profile` (beginner, studio, live or exact; studio by
//!   default), `performer_amount` (a real 0..=1, half by default: how much of the profile), `performer_ornaments` (a
//!   choice, none by default, few or many: ghost fills and slides into notes; a flag before version 9) and `performer_seed` (an integer, 1 by default: the
//!   dice of the humaniser, fixed per instance so a render is reproducible). The bass is played by the performer
//!   ([`crate::performed`], `lm-performer`): it chooses the string and the fret of every note, the legato, the slides, the
//!   muting and the fingers or strokes, from the notes of the track a few seconds ahead (and causally from a live
//!   keyboard). `exact` plays the written notes (the planner still chooses the string and the fret) with no dice and
//!   no addition; the others humanise by the amount;
//! * keys are English snake_case; the face names them in the user's language.
//!
//! A change of a choice builds a new instrument off the audio thread, which adopts the sounding one (the notes carry
//! on); the design tables of a string set are kept between builds, so a change of technique or style costs a few
//! milliseconds; a first build of a string set designs the loops of every key its strings can play (measured on ten
//! cores: 2 to 8 s for a four-string set at 44.1 to 192 kHz, under a second for a set sharing strings with one built).
//! The host's build is an operation with
//! its own loading state (`session.building`), and the old instrument keeps sounding until the new one is complete:
//! there is never a half-loaded instrument.

use std::sync::LazyLock;

use lm_base::{Error, Result};
use lm_modeling::couple::stage_feedback::FeedbackMode;
use lm_modeling::control::{Articulation, TuningGrid, Vibrato, VibratoKind};
use lm_modeling::control::Fingered;
use lm_modeling::models::precision::{self, BassModel, Build, Gauge, Precision, Style, StringPolicy, Tuning};
use lm_modeling::{Controls, SampleRate};
use lm_plugin::element_instrument::{ElementInstrument, ElementNote, ElementOut, ElementSynth};
use lm_performer::{Amount, ProfileId};
use lm_performer::core::profile::Ornaments;
use lm_render::{LookaheadSpec, Upcoming};
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::{Expression, NoteId, ProcessSpec, Processor};
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::performed::{self, Performed, Settings};
use crate::synth::ModelSynth;

/// The output headroom of the instrument, dB. The Precision's pickup is calibrated at 1 V = 0 dBFS, and a hard slap or pop
/// reaches about 1.4 V there (+3 dBFS, 8 dB above a finger of the same velocity: the measured relation of the two
/// techniques, `docs/baixo-lm-reference-measurements.md` section 9; the references give no absolute level, so the
/// exciter is not changed). A normal funk line must stay under full scale, and the loudest realistic slap should peak
/// near -3 dBFS: 6 dB of headroom, the same for every model and technique (the volume pot and the knobs are the player's)
pub const HEADROOM_DB: f32 = -6.0;

/// The plugin's id
pub const ID: &str = "baixo-lm";

/// The models, permanent keys (a new model is appended)
pub static MODELS: [&str; 9] =
    ["precision", "jazz", "stingray", "hofner", "upright", "guitarron", "siodoni", "jazz_v", "sr506"];
/// The models that exist today: the face lets only these be chosen, and a state that names another builds the first
pub static AVAILABLE_MODELS: [&str; 6] = ["precision", "jazz", "stingray", "hofner", "jazz_v", "sr506"];
/// The string sets: the model's own (`stock`: its preset's strings, the default), the reference roundwound set, or the
/// flatwound variation
pub static STRING_SETS: [&str; 3] = ["stock", "roundwound", "flatwound"];
/// The right hand's technique (the first is the default)
pub static TECHNIQUES: [&str; 4] = ["finger", "pick", "slap", "muted"];
/// The strings' age: new, used, old
pub static STRING_AGES: [&str; 3] = ["new", "used", "old"];
/// Named places to pluck, the presets of the `pluck_at` parameter (`pluck_position_value`)
pub static PLUCK_POSITIONS: [&str; 3] = ["bridge", "middle", "neck"];
/// The fretting hand's pressure
pub static HAND_FIRMNESS: [&str; 3] = ["light", "normal", "firm"];
/// The fretting hand's vibrato
pub static VIBRATOS: [&str; 4] = ["none", "light", "medium", "strong"];
/// The gauge of the strings (the middle one is the default)
pub static GAUGES: [&str; 3] = ["light", "medium", "heavy"];
/// The tuning
pub static TUNINGS: [&str; 3] = ["standard", "drop_d", "one_step_down"];
/// The playing noises (squeaks, fret clicks, finger landing and lift)
pub static PLAYING_NOISES: [&str; 3] = ["clean", "subtle", "natural"];
/// The amp-to-string feedback of the stage
pub static STAGE_FEEDBACK: [&str; 3] = ["off", "soft", "strong"];
/// The Höfner's pickup selector: rhythm (the neck pickup) or solo (the bridge pickup)
pub static PICKUP_SELECTS: [&str; 2] = ["rhythm", "solo"];
/// The Höfner's bass switch: the passive bass cut out or in
pub static BASS_SWITCHES: [&str; 2] = ["off", "on"];
/// The performer's profile: the player's level and manner (studio is the default)
pub static PERFORMER_PROFILES: [&str; 4] = ["beginner", "studio", "live", "exact"];

/// The age of a `string_age` choice, `0..=1` (what the string set's age curve takes)
pub fn string_age_value(key: &str) -> f32 {
    match key {
        "used" => 0.5,
        "old" => 0.9,
        _ => 0.0,
    }
}

/// Where a named pluck position plucks, fraction of the string from the bridge: the values of the `pluck_at` parameter
/// the names stand for (and what a project saved with the old `pluck_position` choice is upgraded to). The middle is the
/// measured effective position of the fingertip; the bridge and neck ones are **[guess]**
pub fn pluck_position_value(key: &str) -> f32 {
    match key {
        "bridge" => 0.05,
        "neck" => 0.18,
        _ => precision::BETA_FINGER,
    }
}

/// The fretting hand's pressure of a `hand_firmness` choice. A light hand sits just above the rattle range
/// (0.3 to 0.6), a firm one presses fully **[guess]**
pub fn hand_firmness_value(key: &str) -> f32 {
    match key {
        "light" => 0.5,
        "firm" => 1.0,
        _ => 0.85,
    }
}

/// The vibrato of a `vibrato` choice: the lateral push across the fret a bass player uses, deeper and faster as it
/// gets stronger **[guess]**
pub fn vibrato_value(key: &str) -> Vibrato {
    match key {
        "light" => Vibrato { kind: VibratoKind::Lateral, depth: 15.0, rate_hz: 5.0, onset_s: 0.35, ramp_s: 0.5, jitter: 0.2 },
        "medium" => Vibrato::lateral(),
        "strong" => Vibrato { kind: VibratoKind::Lateral, depth: 55.0, rate_hz: 6.0, onset_s: 0.2, ramp_s: 0.4, jitter: 0.3 },
        _ => Vibrato::NONE,
    }
}

/// The playing-noise amount of a `playing_noises` choice, `0..=1`
pub fn playing_noises_value(key: &str) -> f32 {
    match key {
        "subtle" => 0.35,
        "natural" => 0.7,
        _ => 0.0,
    }
}

/// The mode of a `stage_feedback` choice: the amp-to-string loop of the stage (`off` is bit-identical to no loop;
/// `soft` adds a little sustain; `strong` is bounded by its limiter and always decays)
pub fn stage_feedback_mode(key: &str) -> FeedbackMode {
    FeedbackMode::from_choice(key).unwrap_or(FeedbackMode::Off)
}

/// The instrument of a `model` key (a key that is not available is the Precision)
pub fn bass_model(key: &str) -> BassModel {
    match key {
        "jazz" => BassModel::Jazz,
        "stingray" => BassModel::StingRay,
        "hofner" => BassModel::Hofner,
        "jazz_v" => BassModel::JazzV,
        "sr506" => BassModel::Sr506,
        _ => BassModel::Precision,
    }
}

/// The selector position of the Höfner: the pickup (rhythm 0, solo 1) and the bass cut (off 0, on 2) added
pub fn selector_value(pickup_select: &str, bass_switch: &str) -> usize {
    let solo = usize::from(pickup_select == "solo");
    let cut = if bass_switch == "on" { 2 } else { 0 };
    solo + cut
}

/// The gauge of a `gauge` choice
pub fn gauge_value(key: &str) -> Gauge {
    match key {
        "light" => Gauge::Light,
        "heavy" => Gauge::Heavy,
        _ => Gauge::Medium,
    }
}

/// The tuning of a `tuning` choice
pub fn tuning_value(key: &str) -> Tuning {
    match key {
        "drop_d" => Tuning::DropD,
        "one_step_down" => Tuning::OneStepDown,
        _ => Tuning::Standard,
    }
}

/// The articulation of a `technique` choice
pub fn technique_articulation(key: &str) -> Articulation {
    match key {
        "pick" => Articulation::Pick,
        "slap" => Articulation::Slap,
        "muted" => Articulation::Muted,
        _ => Articulation::Fingerstyle,
    }
}

/// The musician profile of a `performer_profile` choice
pub fn performer_profile(key: &str) -> ProfileId {
    match key {
        "beginner" => ProfileId::Iniciante,
        "live" => ProfileId::AoVivo,
        "exact" => ProfileId::Exato,
        _ => ProfileId::Estudio,
    }
}

/// The humanising amount of the `performer_amount` field, `0..=1`
pub fn performer_amount(value: f64) -> Amount {
    Amount::from_unit(value as f32)
}

/// The ornaments of a `performer_ornaments` choice: none, a few or many (ghost fills and slides into notes)
pub fn performer_ornaments(key: &str) -> Ornaments {
    match key {
        "few" => Ornaments::Poucos,
        "many" => Ornaments::Muitos,
        _ => Ornaments::Nenhum,
    }
}

/// The performer's ornaments: none (the default), a few or many
pub static PERFORMER_ORNAMENTS: [&str; 3] = ["none", "few", "many"];

/// The performer's settings of a complete state, with the articulation source and the plucking position
fn performer_settings(s: &StateView<'_>, technique: Articulation, pluck_at: f32) -> Result<Settings> {
    let profile = s.choice("performer_profile", |k| PERFORMER_PROFILES.iter().position(|m| *m == k))?;
    let ornaments = s.choice("performer_ornaments", |k| PERFORMER_ORNAMENTS.iter().position(|m| *m == k))?;
    Ok(Settings {
        profile: performer_profile(PERFORMER_PROFILES[profile]),
        amount: performer_amount(s.real("performer_amount")?),
        ornaments: performer_ornaments(PERFORMER_ORNAMENTS[ornaments]),
        seed: s.int("performer_seed")? as u64,
        technique,
        pluck_at,
    })
}

/// The parameters, in index order
/// The range of the `pluck_at` parameter, fraction of the string from the bridge (a finger at the bridge to well over the
/// neck pickup)
pub const PLUCK_AT_RANGE: (f32, f32) = (0.02, 0.30);

pub mod p {
    /// The volume pot, 0 to 10
    pub const VOLUME: usize = 0;
    /// The tone pot, 0 to 10
    pub const TONE: usize = 1;
    /// The active preamp's bass, 0 to 10, 5 flat (the SR506; ignored by the passive models)
    pub const BASS: usize = 2;
    /// The active preamp's mid
    pub const MID: usize = 3;
    /// The active preamp's treble
    pub const TREBLE: usize = 4;
    /// The second volume, 0 to 10 (the Jazz's bridge volume; `volume` is its neck's)
    pub const VOLUME_2: usize = 5;
    /// The balance, 0 to 10, 5 centre (the SR506's pickup pan)
    pub const BALANCE: usize = 6;
    /// Where the string is plucked, fraction of the length from the bridge (live, glided: the excitation point moves)
    pub const PLUCK_AT: usize = 7;
    /// How many
    pub const COUNT: usize = 8;
}

/// The descriptor
pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.baixo-lm.name",
    kind: PluginKind::Instrument,
    schemas,
    ports,
    velocity: Velocity::Timbre,
    display: None,
    build,
    tests: TestHints {
        tuning: None,
        // another instrument or other strings: the sounding ones cannot carry on (another rig, tension or pitch)
        no_adopt: &["model", "gauge", "tuning"],
        // four strings: a fifth note on a string cuts the one that sounds there
        voices: precision::STRINGS,
        max_level: 1.0e3,
        // a released note is let go by the hand within a fraction of a second
        tail: lm_plugin::DEFAULT_TAIL,
    },
};

static PARAMS: LazyLock<Vec<ParamSpec>> = LazyLock::new(|| {
    let v = vec![
        ParamSpec::new("volume", 0.0, 10.0, 10.0),
        ParamSpec::new("tone", 0.0, 10.0, 10.0),
        ParamSpec::new("bass", 0.0, 10.0, 5.0),
        ParamSpec::new("mid", 0.0, 10.0, 5.0),
        ParamSpec::new("treble", 0.0, 10.0, 5.0),
        ParamSpec::new("volume_2", 0.0, 10.0, 10.0),
        ParamSpec::new("balance", 0.0, 10.0, 5.0),
        ParamSpec::new("pluck_at", f64::from(PLUCK_AT_RANGE.0), f64::from(PLUCK_AT_RANGE.1), f64::from(precision::BETA_FINGER)),
    ];
    debug_assert_eq!(v.len(), p::COUNT);
    v
});

/// Version 1 had no gauge and no tuning: the strings were the 45-105 set in standard tuning, which is what the new
/// fields default to. A project saved without them keeps that sound
fn upgrade_1(state: Value) -> Result<Value> {
    let mut state = state;
    for (key, default) in [("gauge", "medium"), ("tuning", "standard")] {
        if state.get(key).is_none() {
            state = state.with(key, Value::text(default));
        }
    }
    Ok(state)
}

/// Version 2 had two knobs; the active preamp's bass, mid and treble (flat at 5) came with the five- and six-string
/// models. A project saved without them has them flat, which is no change to a passive model's sound
fn upgrade_2(state: Value) -> Result<Value> {
    let mut params = state.get(lm_state::PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    for key in ["bass", "mid", "treble"] {
        if params.get(key).is_none() {
            params = params.with(key, Value::real(5.0)?);
        }
    }
    Ok(state.with(lm_state::PARAMS_KEY, params))
}

/// Version 3 had no second volume and no balance (they came with the knobs of each real instrument): full volume and
/// the centred balance change nothing in a project saved without them
fn upgrade_3(state: Value) -> Result<Value> {
    let mut params = state.get(lm_state::PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    for (key, default) in [("volume_2", 10.0), ("balance", 5.0)] {
        if params.get(key).is_none() {
            params = params.with(key, Value::real(default)?);
        }
    }
    Ok(state.with(lm_state::PARAMS_KEY, params))
}

/// Version 4 had no Höfner switches (the pickup selector and the bass cut): the rhythm pickup and the bass cut out are
/// the positions a project saved without them had (no other model has them, so none of them changes)
fn upgrade_4(state: Value) -> Result<Value> {
    let mut state = state;
    for (key, default) in [("pickup_select", "rhythm"), ("bass_switch", "off")] {
        if state.get(key).is_none() {
            state = state.with(key, Value::text(default));
        }
    }
    Ok(state)
}

/// Version 5 had no performer (the profile, its amount and the ornaments; not wired to the sound yet). A project saved
/// without them keeps its sound: none of them changes the render
fn upgrade_5(state: Value) -> Result<Value> {
    let mut state = state;
    if state.get("performer_profile").is_none() {
        state = state.with("performer_profile", Value::text("studio"));
    }
    if state.get("performer_amount").is_none() {
        state = state.with("performer_amount", Value::real(0.5)?);
    }
    if state.get("performer_ornaments").is_none() {
        state = state.with("performer_ornaments", Value::bool(false));
    }
    Ok(state)
}

/// Version 6 had the pluck position as a three-way choice and the strings as roundwound or flatwound, the reference set
/// whatever the model. Version 7 has the pluck position as the parameter `pluck_at` (a fraction of the string from the
/// bridge, live) and the model's own strings (`stock`) as the default string set. A project saved before keeps its
/// sound: the choice becomes the value the name stood for, and a state without `strings` is roundwound as it was
fn upgrade_6(state: Value) -> Result<Value> {
    let mut state = state;
    if state.get("strings").is_none() {
        state = state.with("strings", Value::text("roundwound"));
    }
    let at = match state.get("pluck_position").and_then(Value::as_text) {
        Some(name) => pluck_position_value(name),
        None => precision::BETA_FINGER,
    };
    let mut params = state.get(lm_state::PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    if params.get("pluck_at").is_none() {
        params = params.with("pluck_at", Value::real(f64::from(at))?);
    }
    Ok(state.without("pluck_position").with(lm_state::PARAMS_KEY, params))
}

/// Version 7 had no seed for the performer's dice (the performer was not wired to the sound). A project saved before keeps
/// the seed 1; its sound changes only by what the performer does (the notes are now played by it)
fn upgrade_7(state: Value) -> Result<Value> {
    let mut state = state;
    if state.get("performer_seed").is_none() {
        state = state.with("performer_seed", Value::int(1));
    }
    Ok(state)
}

/// Version 8 had the ornaments as a flag; version 9 has them as a choice (none, few, many): the flag on is a few
fn upgrade_8(state: Value) -> Result<Value> {
    let on = state.get("performer_ornaments").and_then(Value::as_bool);
    Ok(match on {
        Some(on) => state.with("performer_ornaments", Value::text(if on { "few" } else { "none" })),
        None => state,
    })
}

/// The knobs a model has, by parameter key, in the order of the face (a const table: the face shows these and no
/// others; a model ignores every other parameter). `model` is a `model` choice key; a model that is not available
/// has those of the Precision, which is what sounds
pub fn knobs_of(model: &str) -> &'static [&'static str] {
    bass_model(model).knobs()
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:baixo-lm", 9)
        .upgrade(1, upgrade_1)
        .upgrade(2, upgrade_2)
        .upgrade(3, upgrade_3)
        .upgrade(4, upgrade_4)
        .upgrade(5, upgrade_5)
        .upgrade(6, upgrade_6)
        .upgrade(7, upgrade_7)
        .upgrade(8, upgrade_8)
        .field(FieldSpec::choice("model", &MODELS, "precision"))
        .field(FieldSpec::choice("strings", &STRING_SETS, "stock"))
        .field(FieldSpec::choice("technique", &TECHNIQUES, "finger"))
        .field(FieldSpec::choice("gauge", &GAUGES, "medium"))
        .field(FieldSpec::choice("tuning", &TUNINGS, "standard"))
        .field(FieldSpec::choice("string_age", &STRING_AGES, "new"))
        .field(FieldSpec::choice("hand_firmness", &HAND_FIRMNESS, "normal"))
        .field(FieldSpec::choice("vibrato", &VIBRATOS, "none"))
        .field(FieldSpec::choice("playing_noises", &PLAYING_NOISES, "subtle"))
        .field(FieldSpec::choice("stage_feedback", &STAGE_FEEDBACK, "off"))
        .field(FieldSpec::choice("pickup_select", &PICKUP_SELECTS, "rhythm"))
        .field(FieldSpec::choice("bass_switch", &BASS_SWITCHES, "off"))
        .field(FieldSpec::choice("performer_profile", &PERFORMER_PROFILES, "studio"))
        .field(FieldSpec::real("performer_amount", 0.0, 1.0, 0.5))
        .field(FieldSpec::choice("performer_ornaments", &PERFORMER_ORNAMENTS, "none"))
        .field(FieldSpec::int("performer_seed", 0, 2_147_483_647, 1))
        .field(FieldSpec::int("articulation_cc", 0, 127, 32))
        // the keyswitches are the five keys from here (22 to 26): all under the E1 (28), the lowest string
        .field(FieldSpec::int("keyswitch_base", 0, 127, 22));
    for param in PARAMS.iter() {
        s = s.param(param.clone());
    }
    vec![s]
}

fn ports(_: &Value) -> lm_plugin::Ports {
    crate::ports_of(<Precision as lm_modeling::Model>::OUTPUTS)
}

/// Which model the state asks for and which one sounds. Six models exist ([`AVAILABLE_MODELS`]): a state that names one
/// of the others (upright, guitarron, siodoni) builds and plays as the Precision (so no project fails to open) and says
/// so here, so the face can show "em breve" instead of letting the player believe the other model is playing
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelStatus {
    /// The model key the state names
    pub requested: &'static str,
    /// The model key that sounds
    pub active: &'static str,
    /// Whether the requested model is the one sounding (`requested == active`)
    pub model_available: bool,
}

/// The model status of a complete state
pub fn model_status(state: &Value) -> Result<ModelStatus> {
    let s = StateView::new(state);
    let i = s.choice("model", |k| MODELS.iter().position(|m| *m == k))?;
    let requested = MODELS[i];
    let model_available = AVAILABLE_MODELS.contains(&requested);
    let active = if model_available { requested } else { AVAILABLE_MODELS[0] };
    Ok(ModelStatus { requested, active, model_available })
}

/// The synth of Baixo LM: the model's [`ModelSynth`] with the instrument's own pots
pub struct BassSynth {
    inner: ModelSynth<Precision>,
    style: Style,
    /// The keyswitch base and the CC lane of the state
    source: (u8, u8),
    model: ModelStatus,
    /// Where the strings are: a change of gauge or tuning is a new instrument (the notes do not carry over)
    build: Build,
    /// The active preamp's knobs, `0..=1`
    eq: [f32; 3],
    /// The performer that plays the notes (see [`crate::performed`])
    performed: Performed,
    /// No performer: the router's fixed placement (the lowest fret) plays every note, as the instrument did before the
    /// performer existed. The reference the exact profile is tested against ([`build_plain_instrument`])
    plain: bool,
}

impl std::fmt::Debug for BassSynth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BassSynth").field("inner", &self.inner).field("style", &self.style).finish()
    }
}

impl BassSynth {
    /// The model's synth (tests)
    pub fn model(&self) -> &ModelSynth<Precision> {
        &self.inner
    }

    /// The model's synth, mutably (tests)
    pub fn model_mut(&mut self) -> &mut ModelSynth<Precision> {
        &mut self.inner
    }

    /// The model asked for and the one that sounds (the fallback is documented on [`ModelStatus`])
    pub fn model_status(&self) -> ModelStatus {
        self.model
    }

    /// The style in force
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// The performer (tests: its counters and settings)
    pub fn performed(&self) -> &Performed {
        &self.performed
    }
}

impl ElementSynth for BassSynth {
    const PARAMS: usize = p::COUNT;
    const LOOKAHEAD: Option<LookaheadSpec> = Some(performed::SPEC);

    fn upcoming(&mut self, window: &Upcoming<'_>) {
        if !self.plain {
            self.performed.take_window(window);
        }
    }

    fn no_upcoming(&mut self) {
        if !self.plain {
            self.performed.drop_window();
        }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        // the pots' numbers are 0 to 10: a rotation of 0 to 1
        match index {
            p::VOLUME => self.inner.chain_mut().set_volume(value / 10.0),
            p::TONE => self.inner.chain_mut().set_tone(value / 10.0),
            p::VOLUME_2 => self.inner.chain_mut().set_volume_2(value / 10.0),
            p::BALANCE => self.inner.chain_mut().set_balance(value / 10.0),
            p::BASS | p::MID | p::TREBLE => {
                self.eq[index - p::BASS] = value / 10.0;
                let [b, m, t] = self.eq;
                self.inner.chain_mut().set_eq(b, m, t);
            }
            p::PLUCK_AT => {
                self.style.pluck_position = value.clamp(PLUCK_AT_RANGE.0, PLUCK_AT_RANGE.1);
                let style = self.style;
                self.inner.chain_mut().set_style(&style);
                self.performed.set_pluck_at(self.style.pluck_position);
            }
            _ => {}
        }
    }

    fn note_on(&mut self, note: &ElementNote) -> bool {
        // a keyswitch is consumed by the selector; a string controller's note is placed by the controller (the router's
        // fixed placement, no performer); every other note is the performer's
        if self.plain || self.inner.selector().is_keyswitch(note.key) || self.inner.names_string(note.channel) {
            return self.inner.note_on(note);
        }
        match note.origin {
            Some(origin) if self.performed.has_window() => self.performed.planned_note_on(&mut self.inner, note, &origin),
            _ => self.performed.live_note_on(&mut self.inner, note),
        }
    }

    fn note_off(&mut self, id: NoteId, velocity: f32) {
        if self.plain || !self.performed.note_off(&mut self.inner, id) {
            self.inner.note_off(id, velocity);
        }
    }

    fn expression(&mut self, id: NoteId, e: Expression, value: f32, ramp: u32) {
        self.inner.expression(id, e, value, ramp);
    }

    fn midi(&mut self, bytes: [u8; 3]) {
        self.inner.midi(bytes);
    }

    fn release_all(&mut self) {
        if !self.plain {
            self.performed.release_all(&mut self.inner);
        }
        self.inner.release_all();
    }

    fn sound_off(&mut self) {
        if !self.plain {
            self.performed.sound_off();
        }
        self.inner.sound_off();
    }

    fn render(&mut self, out: &mut ElementOut<'_, '_>) {
        if self.plain {
            self.inner.render(out);
        } else {
            self.performed.render(&mut self.inner, out);
        }
    }

    fn can_adopt(&self, old: &Self) -> bool {
        // (other tension, other pitch, other voices: the sounding strings cannot carry on)
        self.inner.can_adopt(&old.inner)
            && self.build.gauge == old.build.gauge
            && self.build.tuning == old.build.tuning
            && self.build.strings == old.build.strings
            && self.build.model == old.build.model
            && self.model.requested == old.model.requested
    }

    fn adopt(&mut self, old: &mut Self) {
        // the articulation the player chose by keyswitch or CC carries over, unless the instrument's own technique
        // changed (then the new choice is the one to hear)
        let selector = *old.inner.selector();
        let default = self.inner.selector().default_articulation();
        self.inner.adopt(&mut old.inner);
        if selector.default_articulation() == default {
            *self.inner.selector_mut() = selector;
        } else {
            self.inner.selector_mut().set_default(default);
        }
        // the running chain takes the new string set's tables; the player's style and the pots follow the state
        let style = self.style;
        self.inner.set_router(router_of(&self.build));
        self.inner.chain_mut().set_style(&style);
        self.inner.set_articulation_source(self.source.0, self.source.1);
        // the performer's plan, hand and notes carry on; the new choices (profile, amount, ornaments, technique) apply to
        // the notes it decides from now on
        if !self.plain {
            self.performed.adopt(&mut old.performed);
            self.performed.set_source(self.source.0, self.source.1);
        }
    }
}

fn router_of(build: &Build) -> Fingered<StringPolicy> {
    Fingered { policy: StringPolicy::for_layout(build.layout()) }
}

/// The processor of a complete state (also for tests, which need the concrete type)
pub fn build_instrument(state: &Value, spec: &ProcessSpec) -> Result<ElementInstrument<BassSynth>> {
    build_with(state, spec, false)
}

/// The same instrument without its performer: the router's fixed placement (the lowest fret) plays every note, a note-off
/// damps the string, nothing is humanised. It is what the bass was before the performer, and the reference the exact
/// profile is measured against (docs/lm-performer-architecture.md 7.4)
pub fn build_plain_instrument(state: &Value, spec: &ProcessSpec) -> Result<ElementInstrument<BassSynth>> {
    build_with(state, spec, true)
}

/// The design tables of the factory configurations, made by `examples/bass_tables.rs` and embedded: a first note of a
/// factory string set finds its tables here instead of designing them
static SHIPPED_TABLES: &[u8] = include_bytes!("../data/bass-design-tables.bin");

static NO_SHIPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// For the tests of a build that takes seconds (the loading state): the instrument plays without the shipped tables and
/// without the folder of tables kept between runs (call it before the first instrument is built)
pub fn without_shipped_tables() {
    lm_modeling::resonate::set_table_cache_dir(None);
    lm_modeling::resonate::clear_shipped_tables();
    NO_SHIPPED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Where the design tables built on this machine are kept between runs (the server's cache folder); `None`: nowhere
pub fn set_table_cache_dir(dir: Option<std::path::PathBuf>) {
    lm_modeling::resonate::set_table_cache_dir(dir);
}

/// Registers the shipped tables once
pub fn register_shipped_tables() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if NO_SHIPPED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    ONCE.call_once(|| lm_modeling::resonate::register_shipped_tables(SHIPPED_TABLES));
}

fn build_with(state: &Value, spec: &ProcessSpec, plain: bool) -> Result<ElementInstrument<BassSynth>> {
    register_shipped_tables();
    let s = StateView::new(state);
    // a model that does not exist yet plays as the first one (a project that names it still opens); `model_status`
    // says which sounds
    let strings = s.choice("strings", |k| STRING_SETS.iter().position(|m| *m == k))?;
    let (stock, flatwound) = (strings == 0, strings == 2);
    let choice = |key: &str, keys: &[&str]| -> Result<String> {
        let i = s.choice(key, |k| keys.iter().position(|m| *m == k))?;
        Ok(keys[i].to_owned())
    };
    let technique = choice("technique", &TECHNIQUES)?;
    let age = string_age_value(&choice("string_age", &STRING_AGES)?);
    let gauge = gauge_value(&choice("gauge", &GAUGES)?);
    let tuning = tuning_value(&choice("tuning", &TUNINGS)?);
    let pickup_select = choice("pickup_select", &PICKUP_SELECTS)?;
    let bass_switch = choice("bass_switch", &BASS_SWITCHES)?;
    let style = Style {
        pluck_position: s.param("pluck_at")? as f32,
        firmness: hand_firmness_value(&choice("hand_firmness", &HAND_FIRMNESS)?),
        vibrato: vibrato_value(&choice("vibrato", &VIBRATOS)?),
        noise_amount: playing_noises_value(&choice("playing_noises", &PLAYING_NOISES)?),
        feedback: stage_feedback_mode(&choice("stage_feedback", &STAGE_FEEDBACK)?),
        selector: selector_value(&pickup_select, &bass_switch),
    };
    let cc = s.int("articulation_cc")? as u8;
    let base = s.int("keyswitch_base")? as u8;
    let rate = SampleRate::new(spec.sample_rate as f32);
    let model = bass_model(model_status(state)?.active);
    let build = Build { flatwound, stock, age, gauge, tuning, ..Build::of(model) };
    // the five keyswitches sit under the lowest string: a low B (23) or a dropped E (26) would be on top of them, so
    // the base moves down just enough (the E1 of the default tuning, 28, leaves the base as it is)
    let base = base.min(build.layout().lowest_key().saturating_sub(5));
    // the chain is built here, off the audio thread: the strings' design tables (kept between builds) and the pickup
    let chain = precision::PrecisionChain::try_build(rate, &build, &style)
        .map_err(|e| Error::new("plugin.baixo-lm.build").arg("why", format!("{e:?}")))?;
    let controls = Controls::default();
    let mut model_synth = ModelSynth::<Precision>::with_chain(chain, rate, controls, TuningGrid::EQUAL, base, cc);
    ElementSynth::set_param(&mut model_synth, crate::synth::p::LEVEL, HEADROOM_DB);
    model_synth.selector_mut().set_default(technique_articulation(&technique));
    model_synth.set_router(router_of(&build));
    let settings = performer_settings(&s, technique_articulation(&technique), style.pluck_position)?;
    let performed = Performed::new(&build.layout(), rate.hz(), settings, base, cc);
    let synth = BassSynth {
        inner: model_synth,
        style,
        source: (base, cc),
        model: model_status(state)?,
        build,
        eq: [0.5; 3],
        performed,
        plain,
    };
    ElementInstrument::new(synth, &s, &PARAMS, spec)
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    Ok(Box::new(build_instrument(state, &cx.spec)?))
}
