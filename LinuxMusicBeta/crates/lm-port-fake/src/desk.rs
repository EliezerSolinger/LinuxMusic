//! The fake's desk actions (agent A): grouping channels (P-18) and the loudness meter's reset

use lm_port::{Error, Label, NodeId, PathStep, ROOT, Result, Value};

use crate::FakePort;

impl FakePort {
    /// `mixer.group {channels: [ids], name?}`: a new group channel before the first of them, their outputs into
    /// it, in one transaction (one undo step)
    pub(crate) fn mixer_group(&mut self, params: &Value) -> Result<()> {
        let ids: Vec<NodeId> = params
            .get("channels")
            .map(|l| l.items().filter_map(|v| v.as_text().and_then(|t| NodeId::parse(t).ok())).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            return Err(Error::new("port.params"));
        }
        let list: Vec<NodeId> = self
            .doc
            .root()
            .get("mixer")
            .and_then(|m| m.get("channels"))
            .map(|l| l.items().filter_map(crate::lm_id).collect())
            .unwrap_or_default();
        let index = ids
            .iter()
            .filter_map(|id| list.iter().position(|c| c == id))
            .min()
            .ok_or_else(|| Error::new("port.no_such_node"))?;
        let groups = list.len();
        let name =
            params.get("name").and_then(Value::as_text).map_or_else(|| format!("Grupo {}", groups + 1), str::to_owned);
        self.doc
            .transact(Label::new("Group the channels"), |e| {
                let group =
                    e.insert(ROOT, "mixer.channels", index, Value::object([("name", Value::text(name.as_str()))]))?;
                for id in &ids {
                    e.set(*id, &[PathStep::key("output")], Value::text(group.to_string()))?;
                }
                Ok(())
            })
            .map(|_| ())
    }

    /// `mixer.vca.group {channels: [ids], group}`: the channels into a VCA group (0: the first one no channel is in)
    pub(crate) fn mixer_vca_group(&mut self, params: &Value) -> Result<()> {
        let ids: Vec<NodeId> = params
            .get("channels")
            .map(|l| l.items().filter_map(|v| v.as_text().and_then(|t| NodeId::parse(t).ok())).collect())
            .unwrap_or_default();
        let group = params.get("group").and_then(Value::as_int).unwrap_or(0);
        if ids.is_empty() || !(0..=8).contains(&group) {
            return Err(Error::new("port.params"));
        }
        let taken: Vec<i64> = self
            .doc
            .root()
            .get("mixer")
            .and_then(|m| m.get("channels"))
            .map(|l| {
                l.items()
                    .filter(|c| !crate::lm_id(c).is_some_and(|id| ids.contains(&id)))
                    .filter_map(|c| c.get("vca").and_then(Value::as_int))
                    .collect()
            })
            .unwrap_or_default();
        let group = if group == 0 {
            (1..=8).find(|n| !taken.contains(n)).ok_or_else(|| Error::new("port.params"))?
        } else {
            group
        };
        self.doc
            .transact(Label::new("Set the VCA group"), |e| {
                for id in &ids {
                    e.set(*id, &[PathStep::key("vca")], Value::int(group))?;
                }
                Ok(())
            })
            .map(|_| ())
    }
}
