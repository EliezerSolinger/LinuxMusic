//! Mixer: a strip as a cached view (the item "Mixagem: custo da thread principal").
//!
//! The desk was one view: every frame the Core told the interface (the telemetry, 30 times a second, and the meters'
//! fall) the whole page was built again, ~10 strips of 200 nodes each, though a strip changes only when its own
//! channel, the page's state it shows, or its live readings (needle, peak, LEDs) change. Here each strip (normal and
//! return channels: the master keeps the old path) is its own entity, drawn as `AnyView::cached` (the technique of B1):
//! while the strip is not told to change, its element tree is not built and its painted primitives are reused.
//!
//! The page tells a strip when its `StripKey` differs from the one the strip was built with. The key holds everything
//! the strip's builder reads: the channel's node (the document's persistent tree: an identity check, then equality),
//! the page's state (scale, selection, renaming, collapsed, the selected channel's route to this one, the meter mode,
//! the preferences' node) and the live values quantized to less than a pixel (needle, held peak, the dynamics' and
//! saturation readings, the engine-silenced effect marks), so a silent mixer keeps the same key for ever.
//! `LM_CACHE_STRIPS=0` builds the strips as before, to compare.

use std::hash::{Hash, Hasher};

use gpui::{AnyElement, Context, IntoElement, Render, WeakEntity, Window, div, prelude::*, px};
use lm_port::{NodeId, Value};

use super::{MixingPage, meter_mode, ssl};
use crate::model::{ChannelKind, ChannelView};

/// Whether the strips are cached views (`LM_CACHE_STRIPS=0` turns it off, to compare)
pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LM_CACHE_STRIPS").is_none_or(|v| v != "0"))
}

/// What a strip was built from
#[derive(Clone)]
pub(super) struct StripKey {
    /// the channel's node and, when the selected channel's send to this one is shown, that send's node; the
    /// preferences (the language, the meter mode)
    nodes: [Value; 3],
    /// everything else, hashed: the page's state and the quantized live values
    rest: u64,
}

impl StripKey {
    fn same(&self, other: &StripKey) -> bool {
        self.rest == other.rest && self.nodes.iter().zip(&other.nodes).all(|(a, b)| a.same_node(b) || a == b)
    }
}

/// A strip, drawn from the page's builder (`MixingPage::strip`) when the page says so
pub(super) struct StripView {
    page: WeakEntity<MixingPage>,
    id: NodeId,
    number: Option<usize>,
    key: StripKey,
}

impl Render for StripView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, number) = (self.id, self.number);
        let Some(page) = self.page.upgrade() else { return div().into_any_element() };
        page.update(cx, |p, pcx| {
            let chs = p.frame.clone();
            match chs.iter().find(|c| c.id == id) {
                Some(ch) => p.strip(ch, number, &chs, pcx),
                None => div().into_any_element(),
            }
        })
    }
}

/// A value of the readings as a whole number of steps (sub-pixel in the strip: the needle's travel is ~60 px over 1.08)
fn q(v: f32, per_unit: f32) -> i64 {
    if v.is_finite() { (v * per_unit).round() as i64 } else { i64::MIN }
}

impl MixingPage {
    /// The strip of `ch` as a cached view; told to change when its key moved. (Not the master.)
    pub(super) fn cached_strip(
        &mut self,
        ch: &ChannelView,
        number: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = self.strip_key(ch, number, cx);
        let u = self.u;
        let id = ch.id;
        let view = match self.strips.get(&id).cloned() {
            Some(view) => {
                let changed = view.read(cx).key.same(&key).then_some(()).is_none();
                if changed {
                    view.update(cx, |s, _| {
                        s.key = key;
                        s.number = number;
                    });
                    window.mark_dirty_this_frame(view.entity_id());
                }
                view
            }
            None => {
                let page = cx.weak_entity();
                let view = cx.new(|_| StripView { page, id, number, key });
                self.strips.insert(id, view.clone());
                view
            }
        };
        let style = gpui::StyleRefinement::default().flex_none().w(px(ssl::STRIP_W * u)).h_full();
        view.cached(style).into_any_element()
    }

    fn strip_key(&self, ch: &ChannelView, number: Option<usize>, cx: &Context<Self>) -> StripKey {
        let id = ch.id;
        let core = self.core.read(cx);
        let port = core.port();
        let mode = meter_mode(core);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // the page's state this strip shows
        self.u.to_bits().hash(&mut h);
        self.fader_h.to_bits().hash(&mut h);
        number.hash(&mut h);
        (ch.kind as u8).hash(&mut h);
        (self.selected == Some(id) || self.multi.contains(&id)).hash(&mut h);
        self.renaming.as_ref().is_some_and(|(rid, ..)| *rid == id).hash(&mut h);
        self.collapsed.contains(&id).hash(&mut h);
        (mode as u8).hash(&mut h);
        // (the other channels' routing: the group's colour, and the selected channel's route to this one)
        ch.output.hash(&mut h);
        let group = ch.output.and_then(|o| self.frame.iter().find(|c| c.id == o && c.kind == ChannelKind::Group));
        group.map(|g| g.color).hash(&mut h);
        let selected = self.selected.and_then(|s| self.frame.iter().find(|c| c.id == s)).filter(|s| s.id != id);
        selected.map(|s| s.id).hash(&mut h);
        let send = selected.and_then(|s| s.sends.iter().find(|x| x.to == id && x.source.is_none()));
        send.map(|s| (s.id, s.pre)).hash(&mut h);
        selected.is_some_and(|s| ch.output == Some(s.id) || ch.sends.iter().any(|x| x.to == s.id)).hash(&mut h);
        selected.is_none_or(|s| super::leads_to(&self.frame, id, s.id)).hash(&mut h);
        // the live values, as whole steps of less than a pixel
        let (nl, nr) = self.needles.get(&id).copied().unwrap_or((0.0, 0.0));
        (q(nl, 512.0), q(nr, 512.0)).hash(&mut h);
        let peak = self.peaks.get(&id).copied().unwrap_or(-100.0);
        q(peak, 10.0).hash(&mut h);
        if let Some(r) = self.readings.get(&id) {
            (q(r.sat, 256.0), r.clip, q(r.comp_gr, 16.0), q(r.gate_gr, 16.0)).hash(&mut h);
        }
        let tele = port.telemetry();
        for i in &ch.inserts {
            tele.meters.get(&i.id).is_some_and(|m| m.dead).hash(&mut h);
        }
        let node = |id: NodeId| port.find(id).unwrap_or_default();
        StripKey {
            nodes: [node(id), send.map(|s| node(s.id)).unwrap_or_default(), port.preferences().clone()],
            rest: h.finish(),
        }
    }
}
