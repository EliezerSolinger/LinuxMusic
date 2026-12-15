//! The partition (docs/processamento-antecipado.md, section 2): which nodes of a program the lead engine renders
//! ahead, and the two builders that come out of it, one for each engine.
//!
//! A node stays **live** when it has to answer the musician now (a device input, a live MIDI port, a held key, MIDI
//! out, a device output route, the master, the preview, the metronome), when something that cannot be split from it
//! depends on it (a note chain, a modulator and the nodes it reads or drives, a lookahead consumer), and everything
//! downstream of a live node (nothing the lead engine renders may read what only the live engine knows). All the
//! others are **anticipated**. An anticipated node that feeds a live one is a **boundary**: in the live program it is
//! a `Sum` placeholder with the same index that reads the frames from the node's lead ring, and every feed that
//! left it before still does, so the sums happen in the same order with the same operands.

use std::collections::{HashMap, HashSet};

use crate::ids::NodeIndex;
use crate::lead::{LeadReader, LeadWriter, lead_link};
use crate::program::{NodeDesc, NodeKind, ProgramBuilder};
use crate::spec::ProcessSpec;

/// The rings of the boundaries, kept from one program to the next so that a boundary that stays keeps its frames
#[derive(Debug)]
pub struct LeadRings {
    capacity: usize,
    rings: HashMap<NodeIndex, (LeadWriter, LeadReader, usize)>,
}

impl LeadRings {
    /// Rings of `capacity` frames (`LeadEngine::config().capacity()`)
    pub fn new(capacity: usize) -> Self {
        Self { capacity, rings: HashMap::new() }
    }

    fn get(&mut self, node: NodeIndex, channels: usize) -> (LeadWriter, LeadReader) {
        if let Some((w, r, c)) = self.rings.get(&node)
            && *c == channels
        {
            return (w.clone(), r.clone());
        }
        let (w, r) = lead_link(channels, self.capacity);
        self.rings.insert(node, (w.clone(), r.clone(), channels));
        (w, r)
    }

    fn keep_only(&mut self, nodes: &HashSet<NodeIndex>) {
        self.rings.retain(|n, _| nodes.contains(n));
    }
}

/// What [`ProgramBuilder::split`] gives
#[derive(Debug)]
pub struct Split {
    /// The live engine's program: everything not anticipated, with a placeholder for each boundary
    pub live: ProgramBuilder,
    /// The lead engine's program (`None`: nothing worth anticipating, everything is in `live`)
    pub lead: Option<ProgramBuilder>,
    /// The nodes of the lead program: the ones whose processors belong to the lead engine
    pub lead_nodes: Vec<NodeIndex>,
}

impl ProgramBuilder {
    /// The nodes that stay live (see the module's documentation)
    fn live_nodes(&self) -> HashSet<NodeIndex> {
        let mut live: HashSet<NodeIndex> = HashSet::new();
        let owner: HashMap<u32, NodeIndex> = self.params.iter().map(|(s, n, ..)| (s.0, *n)).collect();
        let mut pin = |n: NodeIndex| {
            live.insert(n);
        };
        for d in &self.nodes {
            if matches!(d.kind, NodeKind::NoteEffect) {
                pin(d.node);
            }
        }
        self.master.into_iter().chain(self.preview).for_each(&mut pin);
        if let Some((n, _)) = &self.metronome {
            pin(*n);
        }
        self.inputs.iter().for_each(|(n, _)| pin(*n));
        // A device's MIDI port makes its node live. The interface's own live notes (a port per track, always
        // there) do not: a note played from the screen on a track that is not armed is heard with the anticipation,
        // as in REAPER; arming the track is what makes it live
        self.ports.iter().filter(|r| !r.port.is_gui()).for_each(|r| pin(r.node));
        self.midi_out.iter().for_each(|r| pin(r.node));
        self.outputs.iter().for_each(|r| pin(r.node));
        self.look.iter().for_each(|(n, _)| pin(*n));
        self.ccs.iter().for_each(|(_, n, ..)| pin(*n));
        for (instrument, effects) in &self.chains {
            pin(*instrument);
            effects.iter().for_each(|n| pin(*n));
        }
        for m in &self.mods {
            m.input.into_iter().chain(m.trigger).for_each(&mut pin);
            for t in &m.targets {
                if let Some(n) = owner.get(&t.slot.0) {
                    pin(*n);
                }
            }
        }
        // Downstream of a live node is live
        let mut stack: Vec<NodeIndex> = live.iter().copied().collect();
        while let Some(n) = stack.pop() {
            for f in self.feeds.iter().filter(|f| f.from == n) {
                if live.insert(f.to) {
                    stack.push(f.to);
                }
            }
        }
        live
    }

    /// Splits the program in two: what the lead engine renders ahead and what the live engine renders on time.
    /// `rings` gives each boundary its ring (and keeps it for the next program). `lead_spec` is the spec of the lead
    /// engine's program (its block). Without anticipated processors the live builder is returned whole
    pub fn split(self, rings: &mut LeadRings, lead_spec: ProcessSpec) -> Split {
        let live_set = self.live_nodes();
        let anticipated: HashSet<NodeIndex> =
            self.nodes.iter().map(|d| d.node).filter(|n| !live_set.contains(n)).collect();
        let worth = self.nodes.iter().any(|d| anticipated.contains(&d.node) && d.kind == NodeKind::Processor);
        if !worth {
            rings.keep_only(&HashSet::new());
            return Split { live: self, lead: None, lead_nodes: Vec::new() };
        }
        let outputs_of: HashMap<NodeIndex, u16> = self.nodes.iter().map(|d| (d.node, d.outputs)).collect();
        let boundary: Vec<NodeIndex> = self
            .nodes
            .iter()
            .map(|d| d.node)
            .filter(|n| anticipated.contains(n) && self.feeds.iter().any(|f| f.from == *n && live_set.contains(&f.to)))
            .collect();
        rings.keep_only(&boundary.iter().copied().collect());

        let ProgramBuilder {
            generation,
            spec,
            limits,
            tempo,
            transport,
            nodes,
            feeds,
            params,
            param_limits,
            audio,
            leads,
            lead_outs,
            inputs,
            midi,
            ports,
            live_keys,
            mpe,
            outputs,
            master,
            preview,
            metronome,
            modes,
            midi_out,
            ccs,
            mods,
            mod_params,
            chains,
            look,
        } = self;
        let owner: HashMap<u32, NodeIndex> = params.iter().map(|(s, n, ..)| (s.0, *n)).collect();
        let mut live = ProgramBuilder::new(generation, spec, &limits, tempo.clone());
        let mut lead = ProgramBuilder::new(generation, lead_spec, &limits, tempo);
        live.transport = transport.clone();
        lead.transport = transport;

        for d in nodes {
            if !anticipated.contains(&d.node) {
                live.nodes.push(d);
            } else {
                if boundary.contains(&d.node) {
                    live.nodes.push(NodeDesc::sum(d.node, outputs_of[&d.node]));
                }
                lead.nodes.push(d);
            }
        }
        for f in feeds {
            if anticipated.contains(&f.to) {
                lead.feeds.push(f);
            } else {
                live.feeds.push(f);
            }
        }
        for p in params {
            if anticipated.contains(&p.1) { lead.params.push(p) } else { live.params.push(p) }
        }
        for p in param_limits {
            if anticipated.contains(&p.0) { lead.param_limits.push(p) } else { live.param_limits.push(p) }
        }
        for a in audio {
            if anticipated.contains(&a.0) { lead.audio.push(a) } else { live.audio.push(a) }
        }
        for m in midi {
            if anticipated.contains(&m.0) { lead.midi.push(m) } else { live.midi.push(m) }
        }
        for m in modes {
            if owner.get(&m.0.0).is_some_and(|n| anticipated.contains(n)) {
                lead.modes.push(m)
            } else {
                live.modes.push(m)
            }
        }
        live.leads = leads;
        live.lead_outs = lead_outs;
        live.inputs = inputs;
        for r in ports {
            if anticipated.contains(&r.node) { lead.ports.push(r) } else { live.ports.push(r) }
        }
        for k in live_keys {
            if anticipated.contains(&k.0) { lead.live_keys.push(k) } else { live.live_keys.push(k) }
        }
        live.mpe = mpe;
        live.outputs = outputs;
        live.master = master;
        live.preview = preview;
        live.metronome = metronome;
        live.midi_out = midi_out;
        live.ccs = ccs;
        live.mods = mods;
        live.mod_params = mod_params;
        live.chains = chains;
        live.look = look;
        for b in &boundary {
            let (writer, reader) = rings.get(*b, usize::from(outputs_of[b]));
            lead.lead_outs.push((*b, writer));
            live.leads.push((*b, reader));
        }
        let lead_nodes = lead.nodes.iter().map(|d| d.node).collect();
        Split { live, lead: Some(lead), lead_nodes }
    }
}
