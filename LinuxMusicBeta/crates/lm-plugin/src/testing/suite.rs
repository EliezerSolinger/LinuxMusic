//! The tests every plugin passes (arquitetura-nova.md, 7a; interfaces.md, Parte 6: U26, U28, U29, U31, U32, U35,
//! U36; V3), made from its descriptor alone. A plugin crate runs them all with [`crate::contract_tests!`].

use std::path::Path;
use std::sync::Arc;

use lm_render::{Adopted, EventKind, NoteId, ProcessSpec, Processor, Rng};
use lm_state::{FieldKind, PARAMS_KEY, Scale, Value, from_json, to_json};

use crate::descriptor::{BuildContext, Descriptor, PluginKind, TestHints, Velocity};
use crate::registry::{Registry, check_ports};
use crate::testing::bench::{Bench, NoteBench, Timed, in_host_order};
use crate::testing::material::*;

/// The rates of U36
pub const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
/// The block sizes of V3
pub const BLOCKS: [usize; 4] = [32, 64, 256, 1024];
/// The block sizes of the block-independence test: with sizes that are not multiples of 64 (a host's 100 or 441), so
/// a plugin that chunks internally cannot hide a dependence on where the host's block starts
pub const BLOCK_SIZES: [usize; 6] = [32, 64, 100, 256, 441, 1024];
const MAX_BLOCK: usize = 1024;
const SEED: u64 = 0x5eed;

/// A plugin under test: a descriptor, or an entry of a registry (an external plugin)
struct Plugin {
    id: String,
    kind: PluginKind,
    tests: TestHints,
    velocity: Velocity,
    schema: lm_state::NodeSchema,
    registry: Arc<Registry>,
    type_name: String,
}

fn spec(rate: u32) -> ProcessSpec {
    ProcessSpec { sample_rate: rate, max_block: MAX_BLOCK }
}

impl Plugin {
    fn new(d: &'static Descriptor) -> Self {
        let registry = Registry::new(&[d]).unwrap_or_else(|e| panic!("{}: the descriptor is refused: {e}", d.id));
        Self {
            id: d.id.to_owned(),
            kind: d.kind,
            tests: d.tests,
            velocity: d.velocity,
            schema: d.schema(),
            registry,
            type_name: d.type_name(),
        }
    }

    /// An entry of a registry: an external plugin is tested with the default hints (velocity unchecked)
    fn of(registry: &Arc<Registry>, id: &str) -> Self {
        let kind = registry.kind(id).unwrap_or_else(|| panic!("{id}: not in the registry"));
        let schema = registry.schema(id).unwrap_or_else(|| panic!("{id}: no schema")).clone();
        Self {
            id: id.to_owned(),
            kind,
            tests: TestHints::new(),
            velocity: Velocity::Timbre,
            schema,
            registry: Arc::clone(registry),
            type_name: crate::plugin_type(id),
        }
    }

    fn defaults(&self) -> Value {
        self.registry.defaults(&self.id).unwrap_or_else(|e| panic!("defaults: {e}"))
    }

    /// The state played where the suite plays "the defaults": the test's own (its [`super::Setup`]), else the defaults
    fn playing(&self) -> Value {
        match super::current_setup().playing {
            Some(f) => self.complete(&f()),
            None => self.defaults(),
        }
    }

    fn complete(&self, state: &Value) -> Value {
        self.registry.complete(&self.id, state).unwrap_or_else(|e| panic!("complete: {e}"))
    }

    /// An effect's extra stereo outputs (a crossover's bands) for a state
    fn extras(&self, state: &Value) -> usize {
        self.registry
            .ports(&self.id, state)
            .map_or(0, |ports| ports.outputs.iter().filter(|p| !p.midi && &*p.key != "main").count())
    }

    fn channels(&self, state: &Value) -> usize {
        match self.kind {
            PluginKind::Effect => 2 + 2 * self.extras(state),
            PluginKind::NoteEffect => 0,
            PluginKind::Instrument => {
                let ports = self.registry.ports(&self.id, state).unwrap_or_else(|| panic!("no ports for {state:?}"));
                ports.outputs.iter().map(|p| p.channels as usize).sum()
            }
        }
    }

    fn build(&self, state: &Value, rate: u32) -> Box<dyn Processor> {
        let complete = self.complete(state);
        let resources = test_resources(self.registry.schemas(), &self.type_name, &complete, rate);
        let cx = BuildContext { spec: spec(rate), resources: &resources, channels: 2, offline: false };
        self.registry
            .build(&self.id, state, &cx)
            .unwrap_or_else(|e| panic!("{}: the build of {} fails: {e}", self.id, to_json(state).unwrap_or_default()))
    }

    fn bench(&self, state: &Value, rate: u32) -> Bench {
        let p = self.build(state, rate);
        match self.kind {
            PluginKind::Instrument => Bench::instrument(p, spec(rate), self.channels(state), SEED)
                .with_key_map(super::current_setup().key_map),
            PluginKind::Effect => {
                // An effect with extra outputs (a crossover's bands) is laid out as the compiler lays it out
                let extras = self.extras(state);
                if extras > 0 {
                    Bench::effect_split(p, spec(rate), 2, extras, SEED, test_input)
                } else {
                    Bench::effect(p, spec(rate), 2, SEED, test_input)
                }
            }
            PluginKind::NoteEffect => panic!("{}: a note effect is driven by a NoteBench", self.id),
        }
    }

    fn voices(&self) -> usize {
        self.tests.voices.max(1)
    }
}

/// A state in JSON, for a message
fn short(state: &Value) -> String {
    to_json(state).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every sample finite and within the plugin's largest legitimate level (TestHints::max_level): above it is a blowup
fn finite(chans: &[Vec<f32>], limit: f32, what: &str) {
    for (c, ch) in chans.iter().enumerate() {
        if let Some(i) = ch.iter().position(|x| !x.is_finite() || x.abs() > limit) {
            panic!("{what}: channel {c}, sample {i} is {}", ch[i]);
        }
    }
}

fn same(a: &[Vec<f32>], b: &[Vec<f32>], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: channels");
    for (c, (x, y)) in a.iter().zip(b).enumerate() {
        assert_eq!(x.len(), y.len(), "{what}: length");
        if let Some(i) = x.iter().zip(y).position(|(p, q)| p.to_bits() != q.to_bits()) {
            panic!("{what}: channel {c} differs first at sample {i}: {} and {}", x[i], y[i]);
        }
    }
}

/// A script of notes for `seconds`: a chord of more notes than voices, single notes coming and going, and the end
/// of every note before the last half second
fn script(p: &Plugin, rate: u32, seconds: f64) -> Vec<Timed> {
    let total = (seconds * f64::from(rate)) as u64;
    let mut v = chord(0, 1, p.voices() + 4, 37, Some(total / 2));
    let mut id = 1000;
    let mut t = rate as u64 / 10;
    while t < total.saturating_sub(rate as u64 / 2) {
        let key = 40 + (id % 40) as u8;
        v.push(note_on(t, id, key, 0.8));
        v.push(note_off(t + rate as u64 / 7, id, key));
        id += 1;
        t += rate as u64 / 11 + 13;
    }
    v
}

/// Parameter changes at odd times through a script (each parameter, a random value)
fn param_changes(p: &Plugin, rate: u32, seconds: f64, rng: &mut Rng) -> Vec<Timed> {
    let schema = p.schema.clone();
    let total = (seconds * f64::from(rate)) as u64;
    let mut v = Vec::new();
    for (i, spec) in schema.params.iter().enumerate() {
        if !spec.automatable {
            continue;
        }
        let at = rng.below(total.max(1));
        v.push(Timed::new(at, EventKind::Param { index: i as u32, value: random_param(spec, rng) as f32 }));
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------
// 1, 2: the state round trip

/// Defaults → build → save → open: the tree is the same, bit for bit (7a, test 1)
pub fn defaults_round_trip(d: &'static Descriptor) {
    defaults_round_trip_of(&Plugin::new(d));
}

fn defaults_round_trip_of(p: &Plugin) {
    let defaults = p.defaults();
    p.registry.schemas().validate(&p.type_name, &defaults).unwrap_or_else(|e| panic!("defaults invalid: {e}"));
    drop(p.build(&defaults, 48_000));
    let json = to_json(&defaults).unwrap_or_else(|e| panic!("save: {e}"));
    let back = from_json(&json).unwrap_or_else(|e| panic!("open: {e}"));
    assert_eq!(back, defaults, "the defaults after save and open");
    assert_eq!(to_json(&back).ok().as_deref(), Some(json.as_str()), "saving again gives the same bytes");
    let version = p.registry.version(&p.id).unwrap_or(1);
    let loaded = p.registry.load(&p.id, version, back).unwrap_or_else(|e| panic!("load: {e}"));
    assert_eq!(loaded, defaults, "loading at the current version changes nothing");
}

/// Random valid trees: valid, built, saved and opened bit for bit, with valid ports (7a, test 2)
pub fn random_states_round_trip(d: &'static Descriptor) {
    random_states_round_trip_of(&Plugin::new(d));
}

fn random_states_round_trip_of(p: &Plugin) {
    let mut rng = Rng::new(SEED);
    for n in 0..200 {
        let state = random_state(p.registry.schemas(), &p.type_name, &mut rng);
        let complete = p.complete(&state);
        p.registry
            .schemas()
            .validate(&p.type_name, &complete)
            .unwrap_or_else(|e| panic!("random state {n} invalid: {e}: {}", to_json(&state).unwrap_or_default()));
        let json = to_json(&state).unwrap_or_else(|e| panic!("save: {e}"));
        let back = from_json(&json).unwrap_or_else(|e| panic!("open: {e}"));
        assert_eq!(back, state, "state {n} after save and open");
        assert_eq!(to_json(&back).ok().as_deref(), Some(json.as_str()), "state {n}: the same bytes");
        let ports = p.registry.ports(&p.id, &state).unwrap_or_else(|| panic!("state {n}: no ports"));
        check_ports(&p.id, p.kind, &ports).unwrap_or_else(|e| panic!("state {n}: {e}"));
        if n % 10 == 0 {
            drop(p.build(&state, 48_000));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 3: no hidden state

/// The same state built twice and played the same notes gives the same audio, bit for bit (7a, test 3)
pub fn no_hidden_state(d: &'static Descriptor) {
    no_hidden_state_of(&Plugin::new(d));
}

fn no_hidden_state_of(p: &Plugin) {
    let mut rng = Rng::new(SEED + 3);
    let mut states = vec![p.playing()];
    for _ in 0..4 {
        states.push(random_state(p.registry.schemas(), &p.type_name, &mut rng));
    }
    for (n, state) in states.iter().enumerate() {
        let mut events = script(p, 48_000, 1.5);
        events.extend(param_changes(p, 48_000, 1.5, &mut rng));
        let a = p.bench(state, 48_000).render(72_000, 256, &events, false);
        let b = p.bench(state, 48_000).render(72_000, 256, &events, false);
        finite(&a, p.tests.max_level, "a random state");
        same(&a, &b, &format!("state {n} built twice"));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 4: adopt

/// Another value for a field that is not a parameter
fn other_value(kind: &FieldKind, current: Option<&Value>) -> Option<Value> {
    match kind {
        FieldKind::Bool => Some(Value::bool(!current.and_then(Value::as_bool).unwrap_or(false))),
        FieldKind::Choice(keys) => {
            let now = current.and_then(Value::as_text).unwrap_or("");
            let i = keys.iter().position(|k| *k == now).unwrap_or(0);
            (keys.len() > 1).then(|| Value::text(keys[(i + 1) % keys.len()]))
        }
        FieldKind::Int { min, max } => {
            let now = current.and_then(Value::as_int).unwrap_or(*min);
            (max > min).then(|| Value::int(if now < *max { now + 1 } else { now - 1 }))
        }
        FieldKind::Real { min, max } => {
            let now = current.and_then(Value::as_real).unwrap_or(*min);
            let mid = (min + max) / 2.0;
            Value::real(if now == mid { *min } else { mid }).ok()
        }
        _ => None,
    }
}

/// A change of a field that is not a parameter, while notes sound: the new processor is built apart, then adopts the
/// old one with no allocation on the audio thread, and the sound goes on without a click; the same tree rebuilt and
/// adopted goes on bit for bit as if nothing happened (7a, test 4; U32)
pub fn adopt_while_playing(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let rate = 48_000;
    let before = 24_000usize;
    let after = 24_000usize;
    let events = chord(0, 1, p.voices().min(6), 101, None);

    // The same tree: seamless
    let defaults = p.playing();
    let whole = p.bench(&defaults, rate).render(before + after, 256, &events, false);
    let mut bench = p.bench(&defaults, rate);
    let first = bench.render(before, 256, &events, true);
    let new = p.build(&defaults, rate);
    let (adopted, old) = bench.replace(new, true);
    assert_eq!(adopted, Adopted::Yes, "the same tree must be adopted");
    drop(old);
    let second = bench.render(after, 256, &events, true);
    let joined: Vec<Vec<f32>> = first.iter().zip(&second).map(|(a, b)| [a.as_slice(), b].concat()).collect();
    same(&whole, &joined, "the same tree rebuilt and adopted");

    // Every field that is not a parameter
    let schema = p.schema.clone();
    for field in &schema.fields {
        let Some(value) = other_value(&field.kind, defaults.get(field.key)) else { continue };
        let changed = defaults.with(field.key, value.clone());
        if p.registry.schemas().validate(&p.type_name, &changed).is_err() {
            continue;
        }
        let mut bench = p.bench(&defaults, rate);
        let a = bench.render(before, 256, &events, true);
        let new = p.build(&changed, rate);
        let (adopted, old) = bench.replace(new, true);
        drop(old);
        let expected = if p.tests.no_adopt.contains(&field.key) { Adopted::No } else { Adopted::Yes };
        assert_eq!(adopted, expected, "{}: adopting a change of {}", p.id, field.key);
        if adopted == Adopted::No {
            continue;
        }
        let b = bench.render(after, 256, &events, true);
        finite(&b, p.tests.max_level, field.key);
        if bench.outputs() != a.len() {
            continue;
        }
        let x = mono(&a.iter().zip(&b).map(|(a, b)| [a.as_slice(), b].concat()).collect::<Vec<_>>());
        let s = before;
        let old_step = largest_step(&x, s - 4000..s);
        let new_step = largest_step(&x, s + 480..s + 4480);
        let boundary = largest_step(&x, s - 8..s + 8);
        assert!(
            boundary <= 2.0 * old_step.max(new_step) + 1.0e-3,
            "{}: a click when {} changes to {:?}: a step of {boundary} at the change, {old_step} before, {new_step} \
             after",
            p.id,
            field.key,
            value
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 5: older versions

/// Every saved fixture of an older version (`<dir>/v<N>-<name>.json`, the state as version N saved it) upgrades to
/// the current version, validates and builds; every version the schema still opens has at least one (7a, test 5)
pub fn fixtures_upgrade(d: &'static Descriptor, dir: &str) {
    let p = Plugin::new(d);
    let schema = p.schema.clone();
    let mut seen = std::collections::BTreeSet::new();
    if let Ok(entries) = std::fs::read_dir(Path::new(dir)) {
        let mut files: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        for path in files {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let Some(version) =
                name.strip_prefix('v').and_then(|r| r.split('-').next()).and_then(|v| v.parse::<u32>().ok())
            else {
                continue;
            };
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            let state = from_json(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let loaded = p.registry.load(&p.id, version, state).unwrap_or_else(|e| panic!("{name}: upgrade: {e}"));
            drop(p.build(&loaded, 48_000));
            seen.insert(version);
        }
    }
    for v in schema.oldest_version()..schema.version {
        assert!(seen.contains(&v), "{}: no fixture of version {v} in {dir}", p.id);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 6: sample rates (U36)

/// Measures a probe note: its period (samples) and its level, from 0.3 s to 1.3 s
fn probe(p: &Plugin, state: &Value, key: u8, rate: u32) -> (Option<f64>, f64) {
    let total = (1.4 * f64::from(rate)) as usize;
    let events = match p.kind {
        PluginKind::Instrument => vec![note_on(0, 1, key, 1.0)],
        PluginKind::Effect | PluginKind::NoteEffect => Vec::new(),
    };
    let out = p.bench(state, rate).render(total, 256, &events, false);
    finite(&out, p.tests.max_level, "a probe");
    let x = mono(&out[..out.len().min(2)]);
    let window = &x[(0.3 * f64::from(rate)) as usize..(1.3 * f64::from(rate)) as usize];
    let period = p.tests.tuning.map(|t| period(window, f64::from(rate) / t.hz));
    (period, rms(window))
}

/// Rebuilt at 44.1, 48, 96 and 192 kHz, a plugin keeps its tuning (within a cent) and its level (within 0.5 dB)
pub fn sample_rates(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let (state, key, hz) = match p.tests.tuning {
        Some(t) => ((t.state)(), t.key, Some(t.hz)),
        None => (p.playing(), 69, None),
    };
    let reference = probe(&p, &state, key, 48_000).1;
    assert!(reference > 1.0e-4, "{}: the probe is silent", p.id);
    for rate in RATES {
        let (period, level) = probe(&p, &state, key, rate);
        if let (Some(period), Some(hz)) = (period, hz) {
            let off = cents(f64::from(rate) / period, hz);
            assert!(off.abs() < 1.0, "{}: at {rate} Hz the probe is {off:.3} cents off", p.id);
        }
        let diff = db(level / reference);
        assert!(diff.abs() < 0.5, "{}: at {rate} Hz the level is {diff:.3} dB off the level at 48 kHz", p.id);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 7: U31, every parameter swept and every choice played, under the allocation trap

/// Every parameter swept end to end and back while a chord of more notes than voices plays, with notes coming and
/// going, all under the allocation trap; then all of them at once, at random (U31)
pub fn param_sweep(d: &'static Descriptor) {
    param_sweep_of(&Plugin::new(d));
}

fn param_sweep_of(p: &Plugin) {
    let rate = 48_000;
    let schema = p.schema.clone();
    let seconds = 0.4;
    let total = (seconds * f64::from(rate)) as usize;
    let notes = script(p, rate, seconds + 0.6);
    let mut bench = p.bench(&p.playing(), rate);
    for (i, spec) in schema.params.iter().enumerate() {
        let mut events = notes.iter().map(|t| Timed::new(t.at + bench.frame(), t.kind)).collect::<Vec<_>>();
        let start = bench.frame();
        let steps = total / 16;
        for s in 0..=steps {
            let x = s as f64 / steps as f64;
            let x = if x <= 0.5 { 2.0 * x } else { 2.0 - 2.0 * x };
            let value = param_at(spec, x) as f32;
            events.push(Timed::new(start + (s * 16) as u64, EventKind::Param { index: i as u32, value }));
        }
        let out = bench.render(total, 256, &events, true);
        finite(&out, p.tests.max_level, spec.key);
        // Back to the default before the next
        let reset = [Timed::new(bench.frame(), EventKind::Param { index: i as u32, value: spec.def as f32 })];
        bench.render(64, 64, &reset, true);
    }
    let mut rng = Rng::new(SEED + 7);
    let mut events = Vec::new();
    for s in 0..400u64 {
        let i = rng.below(schema.params.len().max(1) as u64) as usize;
        if let Some(spec) = schema.params.get(i) {
            let start = bench.frame();
            events.push(Timed::new(
                start + s * 60,
                EventKind::Param { index: i as u32, value: random_param(spec, &mut rng) as f32 },
            ));
        }
    }
    let start = bench.frame();
    events.extend(script(p, rate, 0.5).into_iter().map(|t| Timed::new(t.at + start, t.kind)));
    let out = bench.render(24_000, 128, &events, true);
    finite(&out, p.tests.max_level, "every parameter at random");
}

/// A state with every switch (a stepped parameter of 0 to 1) on, so every function of the plugin plays
fn all_on(p: &Plugin, state: &Value) -> Value {
    let schema = p.schema.clone();
    if schema.params.is_empty() {
        // (a plugin without parameters has no `params` in its state)
        return state.clone();
    }
    let mut params = state.get(PARAMS_KEY).cloned().unwrap_or_else(Value::empty_object);
    for spec in &schema.params {
        if spec.scale == Scale::Stepped && spec.min == 0.0 && spec.max == 1.0 {
            params = params.with(spec.key, Value::real(1.0).unwrap_or(Value::NULL));
        }
    }
    state.with(PARAMS_KEY, params)
}

/// Every value of every choice, built and played (with every switch off and on) under the trap, and adopted from
/// one value to the next under the trap (U31, U30)
pub fn every_choice(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let rate = 48_000;
    let schema = p.schema.clone();
    let defaults = p.playing();
    let notes = chord(0, 1, p.voices() + 4, 29, Some(9_000));
    for base in [defaults.clone(), all_on(&p, &defaults)] {
        for field in &schema.fields {
            let FieldKind::Choice(keys) = &field.kind else { continue };
            let mut bench: Option<Bench> = None;
            for key in keys.iter() {
                let state = base.with(field.key, Value::text(*key));
                match bench.as_mut() {
                    None => {
                        let mut b = p.bench(&state, rate);
                        let out = b.render(12_000, 256, &notes, true);
                        finite(&out, p.tests.max_level, key);
                        bench = Some(b);
                    }
                    Some(b) => {
                        let new = p.build(&state, rate);
                        let (_, old) = b.replace(new, true);
                        drop(old);
                        let start = b.frame();
                        let more: Vec<Timed> = notes.iter().map(|t| Timed::new(t.at + start, t.kind)).collect();
                        let out = b.render(12_000, 256, &more, true);
                        finite(&out, p.tests.max_level, key);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// U26: notes of one sample, retriggered at the same sample, more notes than voices

/// Notes of one sample, a note-off and a note-on of the same key at the same sample, a note-on and its note-off at
/// the same sample, and three times more notes than voices at once: under the trap, nothing stuck at the end
pub fn short_notes(d: &'static Descriptor) {
    if d.kind != PluginKind::Instrument {
        return;
    }
    let p = Plugin::new(d);
    let rate = 48_000u32;
    let mut events = Vec::new();
    // One sample long
    for i in 0..8u32 {
        events.push(note_on(1000 + u64::from(i) * 333, 10 + i, 60 + i as u8, 0.9));
        events.push(note_off(1001 + u64::from(i) * 333, 10 + i, 60 + i as u8));
    }
    // Retriggered at the same sample
    events.push(note_on(6000, 30, 64, 0.9));
    events.push(note_off(9000, 30, 64));
    events.push(note_on(9000, 31, 64, 0.9));
    events.push(note_off(20_000, 31, 64));
    // On and off at the same sample
    events.push(note_on(12_000, 40, 67, 0.9));
    events.push(note_off(12_000, 40, 67));
    // Three times more notes than voices
    events.extend(chord(14_000, 100, 3 * p.voices(), 0, Some(16_000)));
    // (the last note-off is at 20 000: the test listens 3.5 s after it, or after the plugin's own tail and 0.1 s)
    let total = if p.tests.tail <= crate::DEFAULT_TAIL {
        4 * rate as usize
    } else {
        20_000 + ((p.tests.tail + 0.2) * f64::from(rate)) as usize
    };
    let out = p.bench(&p.playing(), rate).render(total, 256, &events, true);
    finite(&out, p.tests.max_level, "short notes");
    let x = mono(&out);
    assert!(peak(&x[9_200..9_800]) > 1.0e-4, "{}: the retriggered note does not sound", p.id);
    let tail = peak(&x[total - rate as usize / 10..]);
    let after = (total - rate as usize / 10 - 20_000) as f64 / f64::from(rate);
    assert!(tail < 1.0e-5, "{}: something still sounds {after:.1} s after the last note-off: {tail}", p.id);
}

// ---------------------------------------------------------------------------------------------------------------
// U35: tuning over a long session

/// A note held for `seconds` of render keeps its pitch: the period at the end is the period at the start (within
/// 0.1 cent) and the probe's (within a cent)
pub fn long_tuning(d: &'static Descriptor, seconds: u64) {
    let Some(t) = d.tests.tuning else { return };
    let p = Plugin::new(d);
    let rate = 48_000u32;
    let state = (t.state)();
    let mut bench = p.bench(&state, rate);
    let total = seconds as usize * rate as usize;
    let window = rate as usize / 2;
    let starts = [rate as u64 / 2, (total - window) as u64];
    let mut windows: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let events = [note_on(0, 1, t.key, 1.0)];
    bench.run(total, 1024, &events, false, &mut |at, chans| {
        let n = chans[0].len() as u64;
        for (w, s) in starts.iter().enumerate() {
            if at + n > *s && at < s + window as u64 && windows[w].len() < window {
                let from = s.saturating_sub(at) as usize;
                let take = (window - windows[w].len()).min(n as usize - from);
                for k in from..from + take {
                    let v = chans.iter().take(2).map(|c| c[k]).sum::<f32>() / chans.len().clamp(1, 2) as f32;
                    windows[w].push(v);
                }
            }
        }
    });
    let expected = f64::from(rate) / t.hz;
    let a = period(&windows[0], expected);
    let b = period(&windows[1], expected);
    let drift = cents(a, b);
    assert!(drift.abs() < 0.1, "{}: after {seconds} s the pitch moved {drift:.4} cents", p.id);
    let off = cents(f64::from(rate) / b, t.hz);
    assert!(off.abs() < 1.0, "{}: after {seconds} s the probe is {off:.3} cents off", p.id);
}

// ---------------------------------------------------------------------------------------------------------------
// V3: block sizes

/// The same notes and parameter changes in blocks of 32, 64, 100, 256, 441 and 1024 samples give the same audio, bit for bit
pub fn block_sizes(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let rate = 48_000;
    let mut rng = Rng::new(SEED + 11);
    for state in [p.playing(), all_on(&p, &p.playing()), random_state(p.registry.schemas(), &p.type_name, &mut rng)] {
        let mut events = script(&p, rate, 1.0);
        events.extend(param_changes(&p, rate, 1.0, &mut rng));
        let reference = p.bench(&state, rate).render(48_000, BLOCK_SIZES[0], &events, false);
        for block in &BLOCK_SIZES[1..] {
            let out = p.bench(&state, rate).render(48_000, *block, &events, false);
            let what =
                format!("{}: blocks of {block} against blocks of {}, state {}", p.id, BLOCK_SIZES[0], short(&state));
            same(&reference, &out, &what);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// A parameter turned during a held note does not click

/// The largest step between samples (over every channel) of `out[from..to]`
fn glide_step(out: &[Vec<f32>], from: usize, to: usize) -> f32 {
    let mut worst = 0.0f32;
    for c in out {
        for w in c[from..to].windows(2) {
            worst = worst.max((w[1] - w[0]).abs());
        }
    }
    worst
}

/// The worst ratio, over the continuous parameters, of the largest step after a parameter is turned from one end of
/// its range to the other during a held note to the tone's own largest step just before (a note of one key, held).
/// Returns (ratio, the key of the parameter). Only for an instrument; the parameters whose turn changes the tone
/// itself (a pitch, a level) are in the ratio all the same: a glide of 20 ms moves them without a step
pub fn param_glide_ratios(d: &'static Descriptor) -> Vec<(String, f32)> {
    if d.kind != PluginKind::Instrument {
        return Vec::new();
    }
    let p = Plugin::new(d);
    let rate = 48_000;
    let mut ratios = Vec::new();
    let schema = p.schema.clone();
    for (i, spec) in schema.params.iter().enumerate() {
        if !spec.automatable || spec.scale == Scale::Stepped {
            continue;
        }
        let mut bench = p.bench(&p.playing(), rate);
        // 0.3 s of the held note, then the turn, 0.3 s more
        let hold = 14_400u64;
        let mut events = vec![note_on(0, 1, 60, 0.8)];
        let from = spec.def;
        let to = if (spec.max - from).abs() >= (from - spec.min).abs() { spec.max } else { spec.min };
        if (to - from).abs() <= f64::EPSILON {
            continue;
        }
        events.push(Timed::new(hold, EventKind::Param { index: i as u32, value: to as f32 }));
        let out = bench.render(2 * hold as usize, 256, &events, false);
        let h = hold as usize;
        let own = glide_step(&out, h - 4800, h);
        if own.max(glide_step(&out, 2 * h - 4800, 2 * h)) < 1.0e-4 {
            continue;
        }
        // (the turn itself, up to the glide's end and its tail, against the larger of the old and the settled new tone)
        let turn = glide_step(&out, h - 1, h + 2400);
        let settled = glide_step(&out, 2 * h - 4800, 2 * h);
        ratios.push((spec.key.to_string(), turn / own.max(settled)));
    }
    ratios
}

/// A continuous parameter turned during a held note gives no step in the output larger than [`GLIDE_BOUND`] times
/// the tone's own
pub fn param_glide(d: &'static Descriptor) {
    for (key, ratio) in param_glide_ratios(d) {
        if std::env::var_os("LM_GLIDE_REPORT").is_some() {
            eprintln!("GLIDE {} {key} {ratio:.2}", d.id);
        }
        assert!(
            ratio <= GLIDE_BOUND,
            "{}: turning {key} during a held note steps the output {ratio:.2} times the tone's own",
            d.id
        );
    }
}

/// How many times the tone's own largest sample step a parameter turn may make
pub const GLIDE_BOUND: f32 = 3.0;

// ---------------------------------------------------------------------------------------------------------------
// U28: velocity

/// The response to velocity agrees with the declaration
pub fn velocity(d: &'static Descriptor) {
    if d.kind != PluginKind::Instrument {
        return;
    }
    let p = Plugin::new(d);
    let rate = 48_000;
    let key = p.tests.tuning.map_or(60, |t| t.key);
    let state = p.tests.tuning.map_or_else(|| p.playing(), |t| (t.state)());
    let level = |v: f32| {
        let out = p.bench(&state, rate).render(36_000, 256, &[note_on(0, 1, key, v)], false);
        let x = mono(&out);
        (rms(&x[12_000..36_000]), out)
    };
    let (full, a) = level(1.0);
    let (half, b) = level(0.5);
    let (quiet, _) = level(0.1);
    match p.velocity {
        Velocity::Ignored => same(&a, &b, "velocity is declared ignored"),
        Velocity::Level => {
            let r = db(half / full);
            assert!((r + 6.0206).abs() < 0.2, "{}: velocity 0.5 is {r:.3} dB from 1 (linear: -6.02)", p.id);
            let q = db(quiet / full);
            assert!((q + 20.0).abs() < 0.2, "{}: velocity 0.1 is {q:.3} dB from 1 (linear: -20)", p.id);
        }
        Velocity::Timbre => {
            assert!(a != b, "{}: velocity is declared to shape the sound, which does not change", p.id);
            assert!(full >= half * 0.944 && half >= quiet * 0.944, "{}: the level falls as velocity grows", p.id);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// U29: frozen defaults

/// The defaults of every published version are kept in `reference`; changing one without a new version fails
pub fn frozen_defaults(d: &'static Descriptor, reference: &str) {
    let p = Plugin::new(d);
    if let Err(m) = lm_state::frozen::check_frozen_defaults(p.registry.schemas(), Path::new(reference)) {
        panic!("{}: {m}", p.id);
    }
}

/// The ports of the defaults and of random states are valid, and a processor's output count follows them
pub fn ports_follow_the_state(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let mut rng = Rng::new(SEED + 13);
    for _ in 0..20 {
        let state = random_state(p.registry.schemas(), &p.type_name, &mut rng);
        let channels = p.channels(&state);
        let out = p.bench(&state, 48_000).render(2048, 256, &chord(0, 1, 3, 0, None), true);
        assert_eq!(out.len(), channels);
        finite(&out, p.tests.max_level, "ports");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// External plugins (I-9.6)

/// The checks that apply to an external plugin (a third-party plugin, out of process) of a registry: the defaults
/// and random states round trip, every parameter swept under the allocation trap (of the core's side: the proxy),
/// and, when `deterministic` (an instrument or effect the test controls), the same state twice gives the same audio.
/// The frozen defaults, the upgrades and the tuning probe are the program's own plugins' business, not a third
/// party's
pub fn external_contract(registry: &Arc<Registry>, id: &str, deterministic: bool) {
    let p = Plugin::of(registry, id);
    defaults_round_trip_of(&p);
    random_states_round_trip_of(&p);
    param_sweep_of(&p);
    if deterministic {
        no_hidden_state_of(&p);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Note effects (`PluginKind::NoteEffect`)

/// A script of notes for a note effect: overlapping notes of several keys, some of no length, with a pedal, a
/// controller and an expression, and a release of everything at the end
fn note_script(rate: u32, seconds: f64) -> Vec<Timed> {
    let total = (seconds * f64::from(rate)) as u64;
    let mut v = Vec::new();
    let mut id = 1u32;
    let mut t = 0u64;
    while t + u64::from(rate) / 3 < total {
        let key = 40 + (id * 7 % 40) as u8;
        v.push(note_on(t, id, key, 0.4 + 0.1 * (id % 6) as f32));
        v.push(note_off(t + u64::from(rate) / 5 + u64::from(id) * 11, id, key));
        if id % 4 == 0 {
            v.push(Timed::new(t + 5, EventKind::Midi { bytes: [0xB0, 1, 64] }));
            v.push(Timed::new(
                t + 9,
                EventKind::NoteExpression {
                    note: NoteId(id),
                    expression: lm_render::Expression::Tuning,
                    value: 0.5,
                    ramp: 0,
                },
            ));
        }
        id += 1;
        t += u64::from(rate) / 9 + 17;
    }
    v.push(Timed::new(total - 1, EventKind::AllNotesRelease));
    v
}

fn note_bench(p: &Plugin, state: &Value, rate: u32) -> NoteBench {
    NoteBench::new(p.build(state, rate), spec(rate), SEED)
}

/// What a note effect holds: the notes on at the end of `events` (by number), with their keys
fn sounding(events: &[Timed]) -> Vec<(u32, u8)> {
    let mut on: Vec<(u32, u8)> = Vec::new();
    for t in in_host_order(events) {
        match t.kind {
            EventKind::NoteOn { note, key, .. } => on.push((note.0, key)),
            EventKind::NoteOff { note, key, .. } => {
                if let Some(i) = on.iter().position(|(n, k)| *n == note.0 && *k == key) {
                    on.swap_remove(i);
                }
            }
            EventKind::AllNotesRelease | EventKind::AllSoundOff => on.clear(),
            _ => {}
        }
    }
    on
}

/// The state's tests that every plugin kind has run for a note effect, and the note effect's own (below): the same
/// state built twice gives the same output, whatever the block size (V3), under the allocation trap
pub fn note_deterministic_and_block_independent(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let mut rng = Rng::new(SEED + 21);
    let mut states = vec![p.defaults()];
    for _ in 0..6 {
        states.push(random_state(p.registry.schemas(), &p.type_name, &mut rng));
    }
    for (n, state) in states.iter().enumerate() {
        let mut events = note_script(48_000, 3.0);
        events.extend(param_changes(&p, 48_000, 3.0, &mut rng));
        let total = 3 * 48_000;
        let reference = in_host_order(&note_bench(&p, state, 48_000).run(total, 1024, &events, true));
        let again = in_host_order(&note_bench(&p, state, 48_000).run(total, 1024, &events, true));
        assert_eq!(reference, again, "{}: state {n} built twice", p.id);
        for block in BLOCKS {
            let other = in_host_order(&note_bench(&p, state, 48_000).run(total, block, &events, true));
            assert_eq!(reference, other, "{}: state {n}, blocks of {block}", p.id);
        }
    }
}

/// Everything it started is ended: after the script's release, no note it emitted is left sounding, and a stream
/// with no notes in it is not made to sound
pub fn note_balanced(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let mut rng = Rng::new(SEED + 22);
    let mut states = vec![p.defaults()];
    for _ in 0..6 {
        states.push(random_state(p.registry.schemas(), &p.type_name, &mut rng));
    }
    for (n, state) in states.iter().enumerate() {
        let events = note_script(48_000, 3.0);
        let out = note_bench(&p, state, 48_000).run(3 * 48_000, 256, &events, true);
        let left = sounding(&out);
        assert!(left.is_empty(), "{}: state {n} leaves {} notes sounding after the release", p.id, left.len());
        let quiet = note_bench(&p, state, 48_000).run(48_000, 256, &[], true);
        assert!(!quiet.iter().any(|t| matches!(t.kind, EventKind::NoteOn { .. })), "{}: notes from nothing", p.id);
    }
}

/// `AllNotesRelease` and `AllSoundOff` go through (after what the effect held is ended), at their offset
pub fn note_forwards_releases(d: &'static Descriptor) {
    let p = Plugin::new(d);
    for kind in [EventKind::AllNotesRelease, EventKind::AllSoundOff] {
        let mut events = vec![note_on(0, 1, 60, 0.8), note_on(10, 2, 64, 0.8)];
        events.push(Timed::new(3000, kind));
        events.push(Timed::new(3500, EventKind::Midi { bytes: [0xB0, 7, 99] }));
        let out = note_bench(&p, &p.defaults(), 48_000).run(8000, 256, &events, true);
        assert!(out.iter().any(|t| t.at == 3000 && t.kind == kind), "{}: {kind:?} not forwarded", p.id);
        assert!(
            out.iter().any(|t| t.at == 3500 && t.kind == EventKind::Midi { bytes: [0xB0, 7, 99] }),
            "{}: a controller is not forwarded",
            p.id
        );
        assert!(sounding(&out).is_empty(), "{}: notes left after {kind:?}", p.id);
    }
}

/// Every parameter swept under the allocation trap while notes come and go: no panic, no allocation, every event
/// inside its block
pub fn note_param_sweep(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let mut rng = Rng::new(SEED + 23);
    let state = p.defaults();
    for round in 0..8 {
        let mut events = note_script(48_000, 2.0);
        events.extend(param_changes(&p, 48_000, 2.0, &mut rng));
        for (i, spec) in p.schema.params.iter().enumerate() {
            for k in 0..4u64 {
                let value = if k % 2 == 0 { spec.min } else { spec.max };
                events.push(Timed::new(
                    1000 + k * 17_000 + round,
                    EventKind::Param { index: i as u32, value: value as f32 },
                ));
            }
        }
        note_bench(&p, &state, 48_000).run(96_000, 256, &events, true);
    }
}

/// A change of state while notes sound is adopted, the notes it holds are ended by the new effect, and what the
/// whole did is the same as without the change when the state is the same
pub fn note_adopt_while_playing(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let state = p.defaults();
    let events = note_script(48_000, 3.0);
    let total = 3 * 48_000;
    let whole = in_host_order(&note_bench(&p, &state, 48_000).run(total, 256, &events, true));
    let mut bench = note_bench(&p, &state, 48_000);
    let mut out = bench.run(total / 2, 256, &events, true);
    let (adopted, old) = bench.replace(p.build(&state, 48_000), true);
    assert_eq!(adopted, Adopted::Yes, "{}: the same tree must be adopted", p.id);
    drop(old);
    out.extend(bench.run(total - total / 2, 256, &events, true));
    assert_eq!(whole, in_host_order(&out), "{}: the same tree rebuilt and adopted", p.id);
}

/// A reset forgets what is held (the panic command): nothing is emitted by it, and the effect goes on afterwards
pub fn note_reset(d: &'static Descriptor) {
    let p = Plugin::new(d);
    let mut bench = note_bench(&p, &p.defaults(), 48_000);
    let events = vec![note_on(0, 1, 60, 0.8)];
    bench.run(2000, 256, &events, true);
    bench.reset();
    let out = bench.run(2000, 256, &[note_on(2000, 2, 62, 0.8), note_off(2500, 2, 62)], true);
    assert!(sounding(&out).is_empty(), "{}: notes after a reset", p.id);
}
