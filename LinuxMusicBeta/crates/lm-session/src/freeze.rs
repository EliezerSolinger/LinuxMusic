//! Track freeze (docs/congelar-faixas.md): a track rendered offline to a file that plays in its place.
//!
//! ```text
//! track.freeze   { track: text | tracks: [text], point?: "pre" | "post" }   freeze (a folder: each track inside it)
//! track.unfreeze { track: text | tracks: [text] }                            back to the live track; the render stays
//! ```
//!
//! The render is an operation on a worker (progress, cancel): the export's deterministic offline render of a copy of
//! the tree with only the track left, its output nodes tapped (`Environment::freeze_capture`). When it is done and the
//! file is loaded, one transaction (one undo step) turns the freezes on: nothing of the track but its `freeze` field
//! changes, so unfreezing is exact.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm_base::{Cancel, Error, Label, Progress, Result};
use lm_compile::{Environment, NodeKey};
use lm_state::{NodeId, PathStep, Resource, Value};
use lm_sys_sndfile::{Existing, Sample, WriteFormat, WriteSpec, Writer};

use crate::actions::ActionSpec;
use crate::export::{Capture, ExportJob, Flow, Latency, Run, export_root, render_with};
use crate::session::{Session, project_rate, tempo_map};

/// The longest the render goes on after the track's last item for the instrument's tail (seconds)
pub const FREEZE_TAIL_MAX: f64 = 20.0;
/// The render ends once the output has been this quiet for this long after the content (seconds)
const SILENCE_SECONDS: f64 = 0.5;
/// What counts as silence: -100 dBFS
const SILENCE_PEAK: f32 = 1.0e-5;

fn params() -> Error {
    Error::new("action.params")
}

fn id_list(p: &Value) -> Result<Vec<NodeId>> {
    let parse = |v: &Value| v.as_text().and_then(|t| NodeId::parse(t).ok()).ok_or_else(params);
    match (p.get("track"), p.get("tracks")) {
        (Some(t), _) => Ok(vec![parse(t)?]),
        (None, Some(l)) => l.items().map(parse).collect(),
        _ => Err(params()),
    }
}

fn channel_list(p: &Value) -> Result<Vec<NodeId>> {
    let parse = |v: &Value| v.as_text().and_then(|t| NodeId::parse(t).ok()).ok_or_else(params);
    match (p.get("channel"), p.get("channels")) {
        (Some(c), _) => Ok(vec![parse(c)?]),
        (None, Some(l)) => l.items().map(parse).collect(),
        _ => Err(params()),
    }
}

fn writable(s: &Session) -> bool {
    !s.project().read_only
}

pub static ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: "track.freeze",
        label: "action.track.freeze",
        run: |s, p| {
            let point = p.get("point").and_then(Value::as_text).unwrap_or("pre");
            s.freeze_tracks(&id_list(p)?, point)
        },
        enabled: writable,
    },
    ActionSpec {
        id: "channel.freeze",
        label: "action.channel.freeze",
        run: |s, p| s.freeze_channels(&channel_list(p)?),
        enabled: writable,
    },
    ActionSpec {
        id: "channel.unfreeze",
        label: "action.channel.unfreeze",
        run: |s, p| s.unfreeze_channels(&channel_list(p)?),
        enabled: writable,
    },
    ActionSpec {
        id: "track.unfreeze",
        label: "action.track.unfreeze",
        run: |s, p| s.unfreeze_tracks(&id_list(p)?),
        enabled: writable,
    },
];

fn items<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> + 'a {
    v.get(key).into_iter().flat_map(Value::items)
}

fn id_of(v: &Value) -> Option<NodeId> {
    v.get("id").and_then(Value::as_text).and_then(|t| NodeId::parse(t).ok())
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn int(v: &Value, key: &str, d: i64) -> i64 {
    v.get(key).and_then(Value::as_int).unwrap_or(d)
}

/// The channels a track's outputs have, side by side: the channels of the frozen file
pub fn output_channels(track: &Value) -> usize {
    items(track, "outputs").map(|o| usize::try_from(int(o, "channels", 2).clamp(1, 64)).unwrap_or(2)).sum()
}

/// What decides the sound of a track's freeze: its content, the tempo map, the project's rate, ppq and seed, the
/// transposition and the point (docs/congelar-faixas.md 7). Not its name, colour, outputs' destinations or the desk
pub fn track_hash(root: &Value, track: &Value, point: &str) -> String {
    let mut parts: Vec<(&str, Value)> = Vec::new();
    for k in [
        "instrument",
        "noteEffects",
        "items",
        "automation",
        "modulators",
        "transpose",
        "tuning",
        "keys",
        "ccRack",
        "cc",
        "baseVelocity",
        "channels",
    ] {
        if let Some(v) = track.get(k) {
            parts.push((k, v.clone()));
        }
    }
    if point != "pre" {
        parts.push(("volume", track.get("volume").cloned().unwrap_or(Value::NULL)));
    }
    // (the outputs' ports and widths decide the file's channels; where they go does not)
    let outs: Vec<Value> = items(track, "outputs")
        .map(|o| {
            Value::object([
                ("port", o.get("port").cloned().unwrap_or(Value::NULL)),
                ("channels", o.get("channels").cloned().unwrap_or(Value::NULL)),
            ])
        })
        .collect();
    parts.push(("outputs", Value::list(outs)));
    parts.push(("project", root.get("project").cloned().unwrap_or(Value::NULL)));
    parts.push(("tempoMap", root.get("tempoMap").cloned().unwrap_or(Value::NULL)));
    parts.push(("transpose", root.get("transport").and_then(|t| t.get("transpose")).cloned().unwrap_or(Value::NULL)));
    parts.push(("point", Value::text(point)));
    let all = Value::object(parts.into_iter().map(|(k, v)| (k.to_owned(), v)).collect::<Vec<_>>());
    let text = lm_state::to_json_compact(&all).unwrap_or_default();
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

/// The span of a track's content on the timeline, in samples: the first start and the last end of its items that
/// sound; `None` when it has none
pub fn content_span(root: &Value, track: &Value) -> Result<Option<(i64, i64)>> {
    let map = tempo_map(root)?;
    let mut span: Option<(i64, i64)> = None;
    for item in items(track, "items") {
        if flag(item, "mute") {
            continue;
        }
        let (start, length) = (int(item, "start", 0), int(item, "length", 1).max(1));
        let (a, b) = if item.get("timebase").and_then(Value::as_text) == Some("audio") {
            (start, start + length)
        } else {
            (map.sample_at(start), map.sample_at(start + length))
        };
        span = Some(span.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
    }
    Ok(span)
}

/// The copy of the tree a freeze renders: only the track, routed straight to the master, as it plays on its own
/// (docs/congelar-faixas.md 4): not frozen, not soloed, not armed, `pre` at volume 1 with no lane on it, not muted,
/// no desk channel (so no latency joins its output but its own)
fn freeze_root(root: &Value, track: &Value, post: bool) -> Result<Value> {
    let outputs: Vec<Value> =
        items(track, "outputs").map(|o| o.with("to", Value::text(lm_doc::MASTER.to_string()))).collect();
    let mut t = track
        .without("freeze")
        .with("solo", Value::bool(false))
        .with("armed", Value::bool(false))
        .with("monitor", Value::text("off"))
        .with("mute", Value::bool(false))
        .with("parent", Value::NULL)
        .with("outputs", Value::list(outputs));
    if !post {
        let me = track.get("id").and_then(Value::as_text).map(str::to_owned);
        let lanes: Vec<Value> = items(track, "automation")
            .filter(|l| {
                let target = l.get("target");
                let own = target.and_then(|t| t.get("node")).and_then(Value::as_text).map(str::to_owned) == me;
                !(own && target.and_then(|t| t.get("param")).and_then(Value::as_text) == Some("volume"))
            })
            .cloned()
            .collect();
        t = t.with("volume", Value::real(1.0)?).with("automation", Value::list(lanes));
    }
    let mixer = root.get("mixer").cloned().unwrap_or_default().with("channels", Value::empty_list());
    Ok(export_root(root, None).with("tracks", Value::list([t])).with("mixer", mixer))
}

/// The width of a desk channel's signal at its fader (the compiler's: mono unless `stereo`)
pub fn channel_width(channel: &Value) -> usize {
    let mono = !flag(channel, "stereo") || flag(channel, "mono");
    if mono { 1 } else { usize::try_from(int(channel, "channels", 2).clamp(1, 64)).unwrap_or(2) }
}

/// The fields of a channel that are after its strip or are not its sound: the fader, the pan, the sends, the routing
const CHANNEL_LIVE: &[&str] = &[
    "freeze",
    "volume",
    "pan",
    "mute",
    "solo",
    "name",
    "color",
    "sends",
    "output",
    "monitor",
    "vca",
    "return",
    "fx",
    "fx1",
    "fx2",
    "fx3",
    "fx4",
    "fxPre1",
    "fxPre2",
    "fxPre3",
    "fxPre4",
    "phaseInvert",
    "swap",
    "imageIn",
    "imageWidth",
    "imagePan",
    "imageWide",
    "imageFilter",
];

/// What decides the sound of a channel's freeze: its strip as it is before the fader, and what its feeders play
pub fn channel_hash(root: &Value, channel: &Value, feeders: &[Value]) -> String {
    let mut strip = channel.clone();
    for k in CHANNEL_LIVE {
        strip = strip.without(k);
    }
    // (a lane of the fader or the pan is the mix's, not the strip's)
    let me = channel.get("id").and_then(Value::as_text).map(str::to_owned);
    let lanes: Vec<Value> = items(channel, "automation")
        .filter(|l| {
            let t = l.get("target");
            let own = t.and_then(|t| t.get("node")).and_then(Value::as_text).map(str::to_owned) == me;
            !(own && matches!(t.and_then(|t| t.get("param")).and_then(Value::as_text), Some("volume" | "pan")))
        })
        .cloned()
        .collect();
    strip = strip.with("automation", Value::list(lanes));
    let mut parts: Vec<String> = Vec::new();
    let mut sorted: Vec<&Value> = feeders.iter().collect();
    sorted.sort_by_key(|t| id_of(t));
    for t in sorted {
        parts.push(track_hash(root, t, "channel"));
    }
    parts.push(lm_state::to_json_compact(&strip).unwrap_or_default());
    blake3::hash(parts.join("|").as_bytes()).to_hex().to_string()
}

/// The copy of the tree a channel freeze renders: the channel with the tracks that feed it, the channel straight to
/// the master with no sends, nothing else on the desk
fn channel_root(root: &Value, channel: &Value, feeders: &[Value]) -> Value {
    let tracks: Vec<Value> = feeders
        .iter()
        .map(|t| {
            t.without("freeze")
                .with("solo", Value::bool(false))
                .with("armed", Value::bool(false))
                .with("monitor", Value::text("off"))
                .with("mute", Value::bool(false))
                .with("parent", Value::NULL)
        })
        .collect();
    let ch = channel
        .without("freeze")
        .with("output", Value::text(lm_doc::MASTER.to_string()))
        .with("sends", Value::empty_list())
        .with("mute", Value::bool(false))
        .with("solo", Value::bool(false));
    let mixer = root.get("mixer").cloned().unwrap_or_default().with("channels", Value::list([ch]));
    export_root(root, None).with("tracks", Value::list(tracks)).with("mixer", mixer)
}

/// A temporary file of the freeze, removed on drop
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What a freeze of one track is, planned on the main thread
#[derive(Clone, Debug)]
struct Plan {
    track: NodeId,
    point: String,
    hash: String,
    /// The tree and the track as they were when it was planned
    root: Value,
    node: Value,
    /// A kept render that is still current: nothing to render
    reuse: Option<Value>,
    /// A channel freeze: the channel (`track` is its id) and the tracks that feed it
    channel: Option<(Value, Vec<Value>)>,
}

/// Renders one track into the project: its freeze object, `on`
fn render_track(
    job: &ExportJob,
    plan: &Plan,
    cancel: &Cancel,
    report: &mut dyn FnMut(f32, Option<Label>),
) -> Result<Value> {
    let rate = project_rate(&plan.root);
    let post = plan.point == "post";
    let subject = plan.track.to_string();
    // What is rendered: a track alone, or a channel with the tracks that feed it
    let (span, channels, root, env, latency) = match &plan.channel {
        None => {
            let channels = output_channels(&plan.node);
            let instrument = plan
                .node
                .get("instrument")
                .filter(|i| !i.is_null() && !flag(i, "bypass"))
                .and_then(id_of)
                .map(NodeKey::Instrument);
            (
                content_span(&plan.root, &plan.node)?,
                channels,
                freeze_root(&plan.root, &plan.node, post)?,
                Environment { freeze_capture: Some(plan.track), ..Environment::default() },
                Latency { max_of: instrument.into_iter().collect(), sum_owned_by: Vec::new(), whole_output: false },
            )
        }
        Some((channel, feeders)) => {
            let mut span: Option<(i64, i64)> = None;
            let mut max_of = Vec::new();
            for t in feeders {
                if let Some((a, b)) = content_span(&plan.root, t)? {
                    span = Some(span.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
                }
                if let Some(i) = t.get("instrument").filter(|i| !i.is_null() && !flag(i, "bypass")).and_then(id_of) {
                    max_of.push(NodeKey::Instrument(i));
                }
            }
            // the strip is in series: the channel's own nodes (its rack) and its inserts
            let mut owned = vec![plan.track];
            owned.extend(items(channel, "inserts").filter(|p| !flag(p, "bypass")).filter_map(id_of));
            (
                span,
                channel_width(channel),
                channel_root(&plan.root, channel, feeders),
                Environment { freeze_capture_channel: Some(plan.track), ..Environment::default() },
                Latency { max_of, sum_owned_by: owned, whole_output: false },
            )
        }
    };
    let Some((start, end)) = span else {
        return Err(Error::new("session.freeze.empty").arg("track", subject));
    };
    if channels == 0 || channels > lm_render::MAX_TAPS {
        return Err(Error::new("session.freeze.channels").arg("track", subject).arg("channels", channels as i64));
    }
    let content = usize::try_from((end - start).max(1)).unwrap_or(1);
    let tail = (FREEZE_TAIL_MAX * f64::from(rate)) as usize;
    // The disk first (H3): the render and its copy into `audio/`
    let audio = lm_io::audio_folder(&job.project);
    std::fs::create_dir_all(&audio).map_err(|e| crate::folder::io_error("session.freeze.write", &audio, &e))?;
    let needed = ((content + tail) * channels * 4 * 2) as u64 + (1 << 20);
    let free = lm_io::free_space(&audio)?;
    if free < needed {
        return Err(Error::new("io.import.disk_full")
            .arg("needed", needed as i64)
            .arg("free", free as i64)
            .arg("missing", (needed - free) as i64));
    }
    let scratch = Scratch(audio.join(format!(".freeze-{}.tmp", lm_io::new_uuid())));
    let capture = Capture { env, taps: channels, latency };
    // From the start of the song, so that the instrument is in the state a play from the start finds it in; what is
    // before the content is rendered and dropped
    let start_frames = usize::try_from(start.max(0)).unwrap_or(0);
    let run = Run { locate: 0, discard: start_frames, count: content + tail };
    let mut writer = Writer::create(
        &scratch.0,
        WriteSpec { format: WriteFormat::Rf64(Sample::Float32), rate, channels },
        Existing::Replace,
    )?;
    let silence_frames = (SILENCE_SECONDS * f64::from(rate)) as usize;
    let mut kept = 0usize;
    let mut written = 0usize;
    let mut quiet = 0usize;
    let mut held: Vec<f32> = Vec::new();
    let part = Progress::new();
    // (the render counts the part before the content and the tail it may not need: this is where the bar really is)
    let scale = (start_frames + content + tail) as f32 / (start_frames + content) as f32;
    report(0.0, Some(Label::new("session.freezing")));
    let rendered = render_with(job, &root, run, &capture, cancel, &part, &mut |block| {
        let frames = block.len() / channels;
        let peak = block.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        if kept < content {
            writer.write_f32(block)?;
            written += frames;
            quiet = if peak <= SILENCE_PEAK { quiet + frames } else { 0 };
        } else if peak <= SILENCE_PEAK {
            // after the content, silence is held back: the file does not end in it
            held.extend_from_slice(block);
            quiet += frames;
        } else {
            writer.write_f32(&held)?;
            written += held.len() / channels;
            held.clear();
            writer.write_f32(block)?;
            written += frames;
            quiet = 0;
        }
        kept += frames;
        report((part.fraction().unwrap_or(0.0) * scale).min(0.97), None);
        Ok(if kept >= content && quiet >= silence_frames { Flow::Stop } else { Flow::Go })
    })?;
    writer.close()?;
    let _ = rendered;
    cancel.check()?;
    // Into the project: hashed, with its peaks; an identical render already there is reused
    report(0.97, Some(Label::new("io.import.copying")));
    let imported = lm_io::import_file(&scratch.0, &job.project, rate, cancel, &Progress::new())?;
    drop(scratch);
    report(1.0, None);
    Ok(Value::object([
        ("on", Value::bool(true)),
        ("point", Value::text(plan.point.as_str())),
        ("render", Value::resource(Resource::new("audio", &imported.key)?)),
        ("start", Value::int(start)),
        ("frames", Value::int(i64::try_from(imported.frames).unwrap_or(i64::MAX).max(1))),
        ("channels", Value::int(channels as i64)),
        ("hash", Value::text(plan.hash.as_str())),
    ]))
}

/// The freeze in flight and the renders waiting for their file to load
#[derive(Debug, Default)]
pub(crate) struct Freezes {
    /// The subjects of the operation going on (one freeze at a time)
    running: BTreeSet<NodeId>,
    /// Rendered, waiting for their files to be loaded before the one transaction that turns them on
    pending: Vec<Vec<Done>>,
    /// Whether each kept freeze is out of date, with the nodes that was judged on (the judgment is made again only
    /// when one of them is another node), and the list the status shows
    stale: std::collections::BTreeMap<NodeId, (Vec<Value>, bool)>,
    stale_list: Vec<String>,
}

/// A finished render: what it is of (a track, or a channel and its feeders), its new `freeze` and the hash it was
/// planned with
#[derive(Debug)]
struct Done {
    subject: NodeId,
    freeze: Value,
    hash: String,
    feeders: Vec<NodeId>,
}

impl Freezes {
    /// No render going on and none waiting for its file
    pub(crate) fn is_idle(&self) -> bool {
        self.running.is_empty() && self.pending.is_empty()
    }
}

/// The tracks a request means: the tracks themselves, a folder as the tracks inside it (docs/congelar-faixas.md 6)
fn leaves(root: &Value, ids: &[NodeId]) -> Result<Vec<Value>> {
    let tracks: Vec<&Value> = items(root, "tracks").collect();
    let mut out: Vec<Value> = Vec::new();
    for id in ids {
        let t = tracks
            .iter()
            .find(|t| id_of(t) == Some(*id))
            .ok_or_else(|| Error::new("action.no_such_node").arg("node", id.to_string()))?;
        if flag(t, "folder") {
            // Everything under the folder, in track order
            let mut inside: BTreeSet<NodeId> = BTreeSet::from([*id]);
            for _ in 0..tracks.len() {
                for c in &tracks {
                    let parent = c.get("parent").and_then(Value::as_text).and_then(|p| NodeId::parse(p).ok());
                    if let (Some(p), Some(cid)) = (parent, id_of(c))
                        && inside.contains(&p)
                    {
                        inside.insert(cid);
                    }
                }
            }
            for c in &tracks {
                if let Some(cid) = id_of(c)
                    && cid != *id
                    && inside.contains(&cid)
                    && !flag(c, "folder")
                    && !out.iter().any(|o| id_of(o) == Some(cid))
                {
                    out.push((*c).clone());
                }
            }
        } else if !out.iter().any(|o| id_of(o) == Some(*id)) {
            out.push((*t).clone());
        }
    }
    Ok(out)
}

/// The desk channel a track's main output goes to (the master is not a channel that can be frozen)
fn channel_of(root: &Value, track: &Value) -> Option<NodeId> {
    let to = items(track, "outputs").next()?.get("to").and_then(Value::as_text).and_then(|t| NodeId::parse(t).ok())?;
    items(root.get("mixer")?, "channels").any(|c| id_of(c) == Some(to)).then_some(to)
}

/// A channel and what feeds it, checked for a freeze: only tracks with one output each feed it, nothing else does
/// (no channel routed to it, no send, not an FX return), and its sends come from its signal (docs 10)
fn channel_parts(root: &Value, channel: NodeId) -> Result<(Value, Vec<Value>)> {
    let mixer = root.get("mixer").cloned().unwrap_or_default();
    let name_of = |v: &Value| v.get("name").and_then(Value::as_text).unwrap_or("").to_owned();
    let ch = items(&mixer, "channels")
        .find(|c| id_of(c) == Some(channel))
        .ok_or_else(|| Error::new("action.no_such_node").arg("node", channel.to_string()))?
        .clone();
    let into_here =
        |v: &Value, key: &str| v.get(key).and_then(Value::as_text).and_then(|t| NodeId::parse(t).ok()) == Some(channel);
    let others_feed = items(&mixer, "channels")
        .any(|c| into_here(c, "output") || items(c, "sends").any(|s| into_here(s, "to")))
        || flag(&ch, "return")
        || ch.get("fx").and_then(Value::as_int).unwrap_or(0) > 0;
    if others_feed {
        return Err(Error::new("session.freeze.channel_inputs").arg("channel", name_of(&ch)));
    }
    if items(&ch, "sends").any(|s| s.get("source").is_some_and(|v| !v.is_null())) {
        return Err(Error::new("session.freeze.channel_sends").arg("channel", name_of(&ch)));
    }
    let mut feeders = Vec::new();
    for t in items(root, "tracks") {
        if items(t, "outputs").any(|o| into_here(o, "to")) {
            if items(t, "outputs").count() != 1 {
                return Err(Error::new("session.freeze.channel_outputs").arg("track", name_of(t)));
            }
            if flag(t, "armed") {
                return Err(Error::new("session.freeze.armed").arg("track", name_of(t)));
            }
            feeders.push(t.clone());
        }
    }
    if feeders.is_empty() {
        return Err(Error::new("session.freeze.empty").arg("track", name_of(&ch)));
    }
    Ok((ch, feeders))
}

impl Session {
    /// "track.freeze": renders the tracks (a folder: those inside it) off the main thread, then turns the freezes on in
    /// one transaction. A track whose kept render is current is not rendered again. `point` `channel`: the track's
    /// desk channel with its strip, when the track is the only one on it (`channel.freeze` for the others)
    pub fn freeze_tracks(&mut self, ids: &[NodeId], point: &str) -> Result<()> {
        if !matches!(point, "pre" | "post" | "channel") {
            return Err(params());
        }
        let root = self.document().root().clone();
        let tracks = leaves(&root, ids)?;
        if tracks.is_empty() {
            return Err(Error::new("session.freeze.empty"));
        }
        if point == "channel" {
            let mut channels: Vec<NodeId> = Vec::new();
            for t in &tracks {
                let name = t.get("name").and_then(Value::as_text).unwrap_or("").to_owned();
                let ch = channel_of(&root, t)
                    .ok_or_else(|| Error::new("session.freeze.no_channel").arg("track", name.clone()))?;
                let (_, feeders) = channel_parts(&root, ch)?;
                if feeders.len() > 1 {
                    return Err(Error::new("session.freeze.shared_channel").arg("track", name));
                }
                if !channels.contains(&ch) {
                    channels.push(ch);
                }
            }
            return self.freeze_channels(&channels);
        }
        self.freeze_plans(&root, tracks.iter().map(|t| (t, None)).collect::<Vec<_>>(), point)
    }

    /// "channel.freeze": the channels' strips with the tracks that feed them, rendered together
    pub fn freeze_channels(&mut self, channels: &[NodeId]) -> Result<()> {
        let root = self.document().root().clone();
        let mut parts = Vec::new();
        for ch in channels {
            parts.push(channel_parts(&root, *ch)?);
        }
        let pairs: Vec<(&Value, Option<&Vec<Value>>)> = parts.iter().map(|(c, f)| (c, Some(f))).collect();
        self.freeze_plans(&root, pairs, "channel")
    }

    fn freeze_plans(&mut self, root: &Value, subjects: Vec<(&Value, Option<&Vec<Value>>)>, point: &str) -> Result<()> {
        if !self.freezes.running.is_empty() {
            return Err(Error::new("session.freeze.busy"));
        }
        let project = self.project().folder.root().to_path_buf();
        let kept_current = |t: &Value, hash: &str| -> Option<Value> {
            t.get("freeze")
                .filter(|f| !f.is_null())
                .filter(|f| {
                    f.get("hash").and_then(Value::as_text) == Some(hash)
                        && f.get("point").and_then(Value::as_text) == Some(point)
                        && f.get("render")
                            .and_then(Value::as_resource)
                            .is_some_and(|r| matches!(lm_io::resource_path(&project, r.key()), Ok(Some(_))))
                })
                .cloned()
        };
        let mut plans = Vec::new();
        for (t, feeders) in subjects {
            let Some(id) = id_of(t) else { continue };
            let name = t.get("name").and_then(Value::as_text).unwrap_or("").to_owned();
            let (hash, channel) = match feeders {
                None => {
                    if flag(t, "armed") {
                        return Err(Error::new("session.freeze.armed").arg("track", name));
                    }
                    if content_span(root, t)?.is_none() {
                        return Err(Error::new("session.freeze.empty").arg("track", name));
                    }
                    let channels = output_channels(t);
                    if channels == 0 || channels > lm_render::MAX_TAPS {
                        return Err(Error::new("session.freeze.channels")
                            .arg("track", name)
                            .arg("channels", channels as i64));
                    }
                    (track_hash(root, t, point), None)
                }
                Some(feeders) => {
                    let mut any = false;
                    for f in feeders {
                        any |= content_span(root, f)?.is_some();
                    }
                    if !any {
                        return Err(Error::new("session.freeze.empty").arg("track", name));
                    }
                    (channel_hash(root, t, feeders), Some((t.clone(), feeders.clone())))
                }
            };
            let current = kept_current(t, &hash);
            // Already frozen as asked: nothing to do
            if current.as_ref().is_some_and(|f| flag(f, "on")) {
                continue;
            }
            let reuse = current.map(|f| f.with("on", Value::bool(true)));
            plans.push(Plan {
                track: id,
                point: point.to_owned(),
                hash,
                root: root.clone(),
                node: t.clone(),
                reuse,
                channel,
            });
        }
        if plans.is_empty() {
            return Ok(());
        }
        self.freezes.running = plans.iter().map(|p| p.track).collect();
        let job = self.export_job();
        let first = plans[0].track;
        self.start(
            Label::new("session.freezing"),
            lm_port::Target::Node(first),
            true,
            "track.freeze",
            move |cancel, progress| {
                let mut out = Vec::new();
                let n = plans.len();
                for (i, p) in plans.iter().enumerate() {
                    cancel.check()?;
                    let freeze = match &p.reuse {
                        Some(f) => f.clone(),
                        None => render_track(&job, p, cancel, &mut |f, stage| {
                            if let Some(label) = stage {
                                progress.stage(label);
                            }
                            progress.set((i as f32 + f) / n as f32);
                        })?,
                    };
                    let feeders: Vec<Value> = p
                        .channel
                        .iter()
                        .flat_map(|(_, f)| f.iter().filter_map(id_of))
                        .map(|id| Value::text(id.to_string()))
                        .collect();
                    out.push(Value::object([
                        ("track", Value::text(p.track.to_string())),
                        ("freeze", freeze),
                        ("hash", Value::text(p.hash.as_str())),
                        ("feeders", Value::list(feeders)),
                    ]));
                    progress.set((i + 1) as f32 / n as f32);
                }
                Ok(Value::list(out))
            },
        );
        Ok(())
    }

    /// "track.unfreeze": the tracks (a folder: those inside it) run live again, in one undo step. The render stays in
    /// the track's `freeze` (off) for a quick re-freeze. A track frozen with its channel unfreezes the channel
    pub fn unfreeze_tracks(&mut self, ids: &[NodeId]) -> Result<()> {
        let root = self.document().root().clone();
        let mut targets: Vec<NodeId> = Vec::new();
        for t in leaves(&root, ids)? {
            let on = t.get("freeze").is_some_and(|f| !f.is_null() && flag(f, "on"));
            if !on {
                continue;
            }
            let Some(tid) = id_of(&t) else { continue };
            if t.get("freeze").and_then(|f| f.get("point")).and_then(Value::as_text) == Some("channel") {
                if let Some(ch) = channel_of(&root, &t) {
                    targets.push(ch);
                }
            } else {
                targets.push(tid);
            }
        }
        self.unfreeze_nodes(&root, targets)
    }

    /// "channel.unfreeze": the channels and their feeders run live again
    pub fn unfreeze_channels(&mut self, channels: &[NodeId]) -> Result<()> {
        let root = self.document().root().clone();
        self.unfreeze_nodes(&root, channels.to_vec())
    }

    fn unfreeze_nodes(&mut self, root: &Value, targets: Vec<NodeId>) -> Result<()> {
        let mut all: Vec<NodeId> = Vec::new();
        for id in targets {
            if !all.contains(&id) {
                all.push(id);
            }
            // a channel: the tracks that fed it too
            if items(root.get("mixer").unwrap_or(&Value::NULL), "channels").any(|c| id_of(c) == Some(id)) {
                for t in items(root, "tracks") {
                    let feeds = items(t, "outputs")
                        .any(|o| o.get("to").and_then(Value::as_text).and_then(|x| NodeId::parse(x).ok()) == Some(id));
                    let frozen = t.get("freeze").is_some_and(|f| !f.is_null() && flag(f, "on"));
                    if feeds
                        && frozen
                        && let Some(tid) = id_of(t)
                        && !all.contains(&tid)
                    {
                        all.push(tid);
                    }
                }
            }
        }
        if all.is_empty() {
            return Ok(());
        }
        let k = PathStep::key;
        self.document_mut()
            .transact(Label::new("action.track.unfreeze"), |e| {
                for t in &all {
                    if e.find(*t).and_then(|n| n.get("freeze")).is_some_and(|f| !f.is_null() && flag(f, "on")) {
                        e.set(*t, &[k("freeze"), k("on")], Value::bool(false))?;
                    }
                }
                Ok(())
            })
            .map(|_| ())
    }

    /// Whether a plugin is one a freeze keeps unbuilt: the instrument or a note effect of a frozen track, or an insert
    /// of a frozen channel
    pub(crate) fn freeze_suspends(&self, plugin: NodeId) -> bool {
        let root = self.document().root();
        let on = |v: &Value| v.get("freeze").is_some_and(|f| !f.is_null() && flag(f, "on"));
        let track = items(root, "tracks").filter(|t| on(t)).any(|t| {
            t.get("instrument").and_then(id_of) == Some(plugin)
                || items(t, "noteEffects").any(|e| id_of(e) == Some(plugin))
        });
        track
            || root
                .get("mixer")
                .into_iter()
                .flat_map(|m| items(m, "channels"))
                .filter(|c| on(c))
                .any(|c| items(c, "inserts").any(|p| id_of(p) == Some(plugin)))
    }

    /// The render operation ended (`generic_finished`): its freezes wait for their files, then turn on together
    pub(crate) fn freeze_finished(&mut self, result: &Value) {
        self.freezes.running.clear();
        let mut batch = Vec::new();
        for r in result.items() {
            let Some(subject) = r.get("track").and_then(Value::as_text).and_then(|t| NodeId::parse(t).ok()) else {
                continue;
            };
            let (Some(freeze), Some(hash)) = (r.get("freeze"), r.get("hash").and_then(Value::as_text)) else {
                continue;
            };
            if let Some(render) = freeze.get("render").and_then(Value::as_resource) {
                let render = render.clone();
                self.request(&render);
            }
            let feeders = r
                .get("feeders")
                .map(|l| l.items().filter_map(|v| v.as_text().and_then(|t| NodeId::parse(t).ok())).collect())
                .unwrap_or_default();
            batch.push(Done { subject, freeze: freeze.clone(), hash: hash.to_owned(), feeders });
        }
        if !batch.is_empty() {
            self.freezes.pending.push(batch);
        }
    }

    /// The kept freezes that are out of date (docs/congelar-faixas.md 7), in the status tree's `freezeStale`: the track
    /// or channel was edited after it was unfrozen. Judged again only when what it depends on is another node
    fn freeze_stale_update(&mut self) -> bool {
        let root = self.document().root().clone();
        let map = root.get("tempoMap").cloned().unwrap_or(Value::NULL);
        let project = root.get("project").cloned().unwrap_or(Value::NULL);
        let transpose = root.get("transport").and_then(|t| t.get("transpose")).cloned().unwrap_or(Value::NULL);
        let mut memo = std::mem::take(&mut self.freezes.stale);
        let mut seen: std::collections::BTreeMap<NodeId, (Vec<Value>, bool)> = std::collections::BTreeMap::new();
        let mut list: Vec<String> = Vec::new();
        let mut judge = |id: NodeId, sources: Vec<Value>, work: &dyn Fn() -> bool| -> bool {
            let reuse = memo
                .remove(&id)
                .filter(|(old, _)| old.len() == sources.len() && old.iter().zip(&sources).all(|(a, b)| a.same_node(b)));
            let stale = match reuse {
                Some((_, stale)) => stale,
                None => work(),
            };
            seen.insert(id, (sources, stale));
            stale
        };
        let kept = |v: &Value| v.get("freeze").filter(|f| !f.is_null() && !flag(f, "on")).cloned();
        for t in items(&root, "tracks") {
            let (Some(id), Some(f)) = (id_of(t), kept(t)) else { continue };
            let point = f.get("point").and_then(Value::as_text).unwrap_or("pre").to_owned();
            if point == "channel" {
                continue;
            }
            let hash = f.get("hash").and_then(Value::as_text).unwrap_or("").to_owned();
            let sources = vec![t.clone(), map.clone(), project.clone(), transpose.clone()];
            if judge(id, sources, &|| track_hash(&root, t, &point) != hash) {
                list.push(id.to_string());
            }
        }
        for c in root.get("mixer").into_iter().flat_map(|m| items(m, "channels")) {
            let (Some(id), Some(f)) = (id_of(c), kept(c)) else { continue };
            let Ok((ch, feeders)) = channel_parts(&root, id) else { continue };
            let hash = f.get("hash").and_then(Value::as_text).unwrap_or("").to_owned();
            let mut sources = vec![ch.clone(), map.clone(), project.clone(), transpose.clone()];
            sources.extend(feeders.iter().cloned());
            if judge(id, sources, &|| channel_hash(&root, &ch, &feeders) != hash) {
                list.push(id.to_string());
                // (the tracks that were frozen with it show it too)
                list.extend(feeders.iter().filter_map(id_of).map(|t| t.to_string()));
            }
        }
        self.freezes.stale = seen;
        if list == self.freezes.stale_list {
            return false;
        }
        self.status = self.status.with("freezeStale", Value::list(list.iter().map(|t| Value::text(t.as_str()))));
        self.freezes.stale_list = list;
        true
    }

    /// The operation failed or was cancelled: nothing was changed
    pub(crate) fn freeze_failed(&mut self) {
        self.freezes.running.clear();
    }

    /// Once the files of a batch are loaded (a freeze never shows a track waiting for its render), the one
    /// transaction that turns them on. True when something changed
    pub(crate) fn freeze_pump(&mut self) -> bool {
        let stale = self.freeze_stale_update();
        if self.freezes.pending.is_empty() {
            return stale;
        }
        let mut changed = stale;
        let pending = std::mem::take(&mut self.freezes.pending);
        for batch in pending {
            let mut waiting = false;
            let mut failed: Option<Error> = None;
            for d in &batch {
                let Some(r) = d.freeze.get("render").and_then(Value::as_resource) else { continue };
                match self.resource_state_of(r) {
                    lm_io::ResourceState::Ready | lm_io::ResourceState::OnDisk => {}
                    lm_io::ResourceState::Failed(e) => failed = Some(e),
                    lm_io::ResourceState::Missing => {
                        failed = Some(Error::new("io.resource.missing").arg("key", r.key()));
                    }
                    _ => waiting = true,
                }
            }
            if let Some(e) = failed {
                self.notices.error(&e, None, None);
                changed = true;
                continue;
            }
            if waiting {
                self.freezes.pending.push(batch);
                continue;
            }
            changed = true;
            // The project as it is now: a subject edited since the render (its hash moved) is left alone
            let root = self.document().root().clone();
            let mut turn: Vec<(NodeId, Value)> = Vec::new();
            for d in batch {
                let point = d.freeze.get("point").and_then(Value::as_text).unwrap_or("pre");
                let (name, current) = if d.feeders.is_empty() {
                    let Some(t) = items(&root, "tracks").find(|t| id_of(t) == Some(d.subject)) else { continue };
                    (t.get("name").and_then(Value::as_text).unwrap_or("").to_owned(), track_hash(&root, t, point))
                } else {
                    match channel_parts(&root, d.subject) {
                        Ok((c, f)) => (
                            c.get("name").and_then(Value::as_text).unwrap_or("").to_owned(),
                            channel_hash(&root, &c, &f),
                        ),
                        Err(_) => continue,
                    }
                };
                if current == d.hash {
                    turn.push((d.subject, d.freeze.clone()));
                    for f in &d.feeders {
                        turn.push((*f, d.freeze.clone()));
                    }
                } else {
                    self.notices.error(&Error::new("session.freeze.changed").arg("track", name), None, None);
                }
            }
            if turn.is_empty() {
                continue;
            }
            let k = PathStep::key;
            let done = self.document_mut().transact(Label::new("action.track.freeze"), |e| {
                for (node, freeze) in &turn {
                    e.set(*node, &[k("freeze")], freeze.clone())?;
                }
                Ok(())
            });
            if let Err(e) = done {
                self.notices.error(&e, None, None);
            }
        }
        changed
    }
}

/// The keys of the renders that nothing plays now: the kept freezes of tracks and channels that are not frozen
/// (unless another one that is on uses the same file). They are not loaded when the project opens
pub(crate) fn lazy_renders(root: &Value) -> BTreeSet<String> {
    let mut off = BTreeSet::new();
    let mut on = BTreeSet::new();
    let mut see = |v: &Value| {
        let Some(f) = v.get("freeze").filter(|f| !f.is_null()) else { return };
        let Some(r) = f.get("render").and_then(Value::as_resource) else { return };
        if flag(f, "on") {
            on.insert(r.key().to_owned())
        } else {
            off.insert(r.key().to_owned())
        };
    };
    for t in items(root, "tracks") {
        see(t);
    }
    for c in root.get("mixer").into_iter().flat_map(|m| items(m, "channels")) {
        see(c);
    }
    off.retain(|k| !on.contains(k));
    off
}
