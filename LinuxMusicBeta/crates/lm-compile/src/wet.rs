//! Tracks recorded after their channel's effects (F-REC-011): the taps the compiler adds and the session records.
//!
//! A track with `recordWet` records what its channel's inserts did to its input: the signal of the channel the
//! track's main output goes to, after the inserts and before the fader. The compiler routes that signal to taps
//! (`lm_render::TAP_BASE + k`, read by the recorder next to the capture channels); the session plans the take on the
//! same tap numbers. Both ask [`wet_taps`], so they agree by construction. The signal is the whole channel's: the
//! usual desk keeps one input track per channel.

use lm_state::{NodeId, Value};

use crate::read::{device_channels, flag, id_of, items, ref_of};

/// One track recorded after its effects
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WetTap {
    pub track: NodeId,
    /// The channel the track's main output goes to (`None`: the master)
    pub to: Option<NodeId>,
    /// The first tap and how many (the track's input channels, at most two)
    pub first: u16,
    pub count: u16,
}

/// The audio tracks with `recordWet` and an input, in track order, each with its taps. Past
/// [`lm_render::MAX_TAPS`] a track is left out (it records its input as it comes)
pub fn wet_taps(root: &Value) -> Vec<WetTap> {
    let mut out = Vec::new();
    let mut next = 0usize;
    for t in items(root, "tracks") {
        if flag(t, "folder", false) || !flag(t, "recordWet", false) {
            continue;
        }
        if t.get("instrument").is_some_and(|i| !i.is_null()) {
            continue;
        }
        let Some(track) = id_of(t) else { continue };
        let n = t.get("input").filter(|i| !i.is_null()).map_or(0, |i| device_channels(i.get("channels")).len().min(2));
        if n == 0 || next + n > lm_render::MAX_TAPS {
            continue;
        }
        let to = items(t, "outputs").next().and_then(|o| ref_of(o, "to"));
        out.push(WetTap { track, to, first: next as u16, count: n as u16 });
        next += n;
    }
    out
}
