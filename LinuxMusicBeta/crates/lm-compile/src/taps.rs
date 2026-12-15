//! What an armed audio track records when it is not its raw input (F-REC-011, `track.recordMode`): the taps the
//! compiler adds and the session records.
//!
//! - `input-fx`: the track's input as it is monitored (through the track's fader and, on a channel of its own, the
//!   channel's inserts, before the channel's fader);
//! - `output`: the track's output: stereo, two taps (on a channel of its own, that channel's output after its fader
//!   and pan);
//! - `output-mono`: the same, mixed down to one tap (the mean of the two sides).
//!
//! A track records ITSELF, never what other tracks add. The inserts belong to a desk channel, which several tracks
//! can feed (the master is the default): the signal is taken at the channel only when this track is the only thing
//! that feeds it (`own_channel`, so the channel's inserts are this track's FX); otherwise it is taken at the
//! track's own chain, before it is summed into the channel it feeds.
//!
//! The compiler routes that signal to taps (`lm_render::TAP_BASE + k`, read by the recorder next to the capture
//! channels); the session plans the take on the same tap numbers. Both ask [`record_taps`], so they agree by
//! construction. The signal is the whole channel's: the usual desk keeps one input track per channel.

use std::collections::{HashMap, HashSet};

use lm_state::{NodeId, Value};

use crate::read::{device_channels, flag, id_of, items, ref_of, text};

/// Where on the channel the signal is taken
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapPoint {
    /// After the inserts, before the fader
    PostInserts,
    /// After the fader and the pan
    Output,
}

/// One track recorded from a tap of the renderer
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordTap {
    pub track: NodeId,
    /// The channel the track's main output goes to (`None`: the master)
    pub to: Option<NodeId>,
    /// The first tap and how many
    pub first: u16,
    pub count: u16,
    pub point: TapPoint,
    /// The track is the only feeder of a desk channel (not the master): the taps are on that channel, after its
    /// inserts. Otherwise they are on the track's own chain
    pub own_channel: bool,
    /// The channel's two sides mixed down into the one tap (`output-mono`)
    pub mono: bool,
}

/// The audio tracks whose `recordMode` takes a tap, in track order, each with its taps. Past
/// [`lm_render::MAX_TAPS`] a track is left out (it records its input as it comes). A mode that needs an input
/// (`input-fx`) leaves a track with none out
pub fn record_taps(root: &Value) -> Vec<RecordTap> {
    let mut out = Vec::new();
    let mut next = 0usize;
    // How many things feed each desk channel: the tracks' main outputs and the channels sent to it
    let mixer = root.get("mixer").cloned().unwrap_or_default();
    let channels: HashSet<NodeId> = items(&mixer, "channels").filter_map(id_of).collect();
    let mut feeders: HashMap<NodeId, usize> = HashMap::new();
    for t in items(root, "tracks") {
        if let Some(to) = items(t, "outputs").next().and_then(|o| ref_of(o, "to")) {
            *feeders.entry(to).or_default() += 1;
        }
    }
    for c in items(&mixer, "channels") {
        if let Some(to) = ref_of(c, "output") {
            *feeders.entry(to).or_default() += 1;
        }
    }
    for t in items(root, "tracks") {
        if flag(t, "folder", false) || t.get("instrument").is_some_and(|i| !i.is_null()) {
            continue;
        }
        let Some(track) = id_of(t) else { continue };
        let inputs = t.get("input").filter(|i| !i.is_null()).map_or(0, |i| device_channels(i.get("channels")).len());
        let (point, n, mono) = match text(t, "recordMode", "input") {
            "input-fx" if inputs > 0 => (TapPoint::PostInserts, inputs.min(2), false),
            "output" => (TapPoint::Output, 2, false),
            "output-mono" => (TapPoint::Output, 1, true),
            _ => continue,
        };
        if next + n > lm_render::MAX_TAPS {
            continue;
        }
        let to = items(t, "outputs").next().and_then(|o| ref_of(o, "to"));
        let own_channel = to.is_some_and(|d| channels.contains(&d) && feeders.get(&d) == Some(&1));
        out.push(RecordTap { track, to, first: next as u16, count: n as u16, point, own_channel, mono });
        next += n;
    }
    out
}
