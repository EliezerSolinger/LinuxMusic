//! A frozen track (docs/congelar-faixas.md 3): the track plays the file its freeze rendered instead of running its
//! note effects and instrument and reading its items. The compiler treats it as an audio track whose only item is the
//! render, in absolute time, from the freeze's `start`: no instrument node exists for it, so nothing is built and
//! what the instrument held is freed with the program that had it.

use std::collections::HashMap;

use lm_state::{NodeId, Resource, Value};

use crate::read::{flag, int, text};

/// What the compiler needs of a track's `freeze` while it is on
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Frozen {
    pub resource: Resource,
    pub start: i64,
    pub frames: i64,
    pub channels: u16,
    /// The render holds the track's volume: the live volume is neutral
    pub post: bool,
    /// The render is the channel's, after its strip: the track itself plays nothing (docs/congelar-faixas.md 10)
    pub channel: bool,
}

/// The freeze of a track, when it is on and well formed
pub(crate) fn frozen_of(track: &Value) -> Option<(Frozen, &Value)> {
    let f = track.get("freeze").filter(|f| !f.is_null() && flag(f, "on", false))?;
    let resource = f.get("render").and_then(Value::as_resource)?.clone();
    let channels = u16::try_from(int(f, "channels", 2)).ok().filter(|c| (1..=64).contains(c))?;
    Some((
        Frozen {
            resource,
            start: int(f, "start", 0).max(0),
            frames: int(f, "frames", 0).max(1),
            channels,
            post: text(f, "point", "pre") == "post",
            channel: text(f, "point", "pre") == "channel",
        },
        f,
    ))
}

/// The synthetic audio item of each frozen track, kept while its `freeze` node is the same one (so the compiler's item
/// caches find it again: the same node, the same list, no new install)
#[derive(Debug, Default)]
pub(crate) struct FrozenItems {
    items: HashMap<NodeId, (Value, Value, u64)>,
}

impl FrozenItems {
    /// The item that plays `frozen`, for track `track` (its id is the item's: no other item has it)
    pub(crate) fn item(&mut self, track: NodeId, node: &Value, frozen: &Frozen, pass: u64) -> Value {
        if let Some((old, item, used)) = self.items.get_mut(&track)
            && old.same_node(node)
        {
            *used = pass;
            return item.clone();
        }
        let lane =
            Value::object([("source", Value::resource(frozen.resource.clone())), ("sourceOffset", Value::int(0))]);
        let item = Value::object([
            ("id", Value::text(track.to_string())),
            ("kind", Value::text("audio")),
            ("timebase", Value::text("audio")),
            ("start", Value::int(frozen.start)),
            ("length", Value::int(frozen.frames)),
            ("lanes", Value::list([lane])),
        ]);
        self.items.insert(track, (node.clone(), item.clone(), pass));
        item
    }

    pub(crate) fn sweep(&mut self, pass: u64) {
        self.items.retain(|_, (_, _, used)| *used == pass);
    }
}
