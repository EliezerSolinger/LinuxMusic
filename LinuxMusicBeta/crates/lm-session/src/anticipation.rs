//! The session's engines (docs/processamento-antecipado.md): the live engine the device drives, and, when anticipative
//! processing is on, the lead engine that renders the anticipated nodes ahead of the playhead. [`Engines`] has the
//! methods of `EngineControl` the session uses and does the rest of the split:
//!
//! - **installs**: a compilation gives the live engine's install and the lead engine's program; the processors go to
//!   the engine that owns their node. A node that changes engine (a track armed or disarmed) moves its processor with
//!   it (`Install::take` in the old engine, `add_moved` in the new one when it comes back): no rebuild, the state
//!   goes along, the node fades in over 10 ms;
//! - **commands**: transport commands go to the lead engine first and to the live engine once the lead rings hold
//!   the new epoch (the start latency, bounded by [`PRIME_TIMEOUT`]); the others go to the live engine, in order;
//! - **parameters**: written to both engines (the lead one is heard up to the anticipation length late);
//! - **telemetry**: the frame is the live engine's, with the meters and the knobs' values of the anticipated nodes
//!   taken from the lead engine's frame of the moment that is being heard now (a short history, picked by how far
//!   ahead the lead engine is); events and panics of both are merged.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::{Deref, DerefMut};
use std::time::{Duration, Instant};

use lm_base::Result;
use lm_compile::{Anticipation, LeadPart};
use lm_render::{
    Command, CommandSender, EngineControl, Install, LeadConfig, LeadEngine, Limits, NodeIndex, PanicReport, ParamSlot,
    ProcessSpec, RenderThreads, Returned, Telemetry, TelemetryFrame, lead_engine,
};

/// How long a transport command waits for the lead engine to prime before it goes to the live engine anyway (the
/// anticipated nodes then play silence until their frames arrive)
const PRIME_TIMEOUT: Duration = Duration::from_millis(250);
/// The lead engine's block: big, to spread the cost of a wake-up over many samples
const LEAD_BLOCK: usize = 2048;
/// Snapshots of the lead engine's telemetry kept to pick the one that is being heard
const HISTORY: usize = 24;

/// Anticipative processing as the preferences set it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    /// How far ahead of the playhead the lead engine may render, in milliseconds (50 to 1000)
    pub milliseconds: u32,
}

impl Setting {
    /// The preferences' `anticipation` object (`on`, `milliseconds`); `None` when it is off. Anticipation also needs
    /// a second core to run on
    pub fn from_preferences(prefs: &crate::prefs::Preferences) -> Option<Self> {
        if !prefs.bool(&["anticipation", "on"]).unwrap_or(true) {
            return None;
        }
        if std::thread::available_parallelism().map_or(1, usize::from) < 2 {
            return None;
        }
        let ms = prefs.int(&["anticipation", "milliseconds"]).unwrap_or(200).clamp(50, 1000);
        Some(Self { milliseconds: ms as u32 })
    }
}

struct Lead {
    engine: LeadEngine,
    /// The nodes whose processors the lead engine holds
    owners: HashSet<NodeIndex>,
    /// The parameter slots the lead program binds (their knobs follow the lead frame)
    slots: Vec<bool>,
    /// Those of them a curve moves: their value on the knob is the lead frame's of the moment heard; the others show
    /// what was written, at once
    automated: Vec<bool>,
    history: VecDeque<TelemetryFrame>,
    /// Processors on their way from one engine to the other: the node, and whether the lead engine is the
    /// destination
    moving: HashMap<NodeIndex, bool>,
    /// Compilations that went to both engines: the first return waits here for the second
    both: HashMap<u64, Option<Returned>>,
    /// The generation of the last compilation
    last_generation: u64,
    /// How many transport commands went to the lead engine, and the commands the live engine waits to take
    sent: u64,
    queue: VecDeque<(Command, u64, Instant)>,
    /// The device's largest block: the frames of a new epoch the lead engine must hold before the live engine starts
    prime: usize,
}

/// The live engine and, with anticipation on, the lead engine
pub struct Engines {
    live: EngineControl,
    lead: Option<Lead>,
    merged: TelemetryFrame,
}

impl std::fmt::Debug for Engines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engines").field("lead", &self.lead.is_some()).finish_non_exhaustive()
    }
}

impl Deref for Engines {
    type Target = EngineControl;

    fn deref(&self) -> &EngineControl {
        &self.live
    }
}

impl DerefMut for Engines {
    fn deref_mut(&mut self) -> &mut EngineControl {
        &mut self.live
    }
}

/// The commands of both engines, in the session's order
pub struct Commands<'a> {
    live: &'a mut CommandSender,
    lead: Option<&'a mut Lead>,
}

impl Commands<'_> {
    /// Sends a command. With the lead engine on, a transport command reaches it first and waits for it to prime
    /// (see the module's documentation); `Err` only when the live engine's ring is full
    pub fn send(&mut self, command: Command) -> std::result::Result<(), Command> {
        let Some(lead) = self.lead.as_deref_mut() else { return self.live.send(command) };
        let mirror = match &command {
            Command::Play => Some(Command::Play),
            Command::Stop => Some(Command::Stop),
            Command::Locate { sample } => Some(Command::Locate { sample: *sample }),
            Command::Panic => {
                let _ = lead.engine.send(Command::Panic);
                None
            }
            // The interface's own live notes go to both engines: the one that holds the track's instrument plays them
            // (the lead engine's late by what its rings hold)
            Command::Midi { port, at, bytes } if port.is_gui() => {
                let _ = lead.engine.send(Command::Midi { port: *port, at: *at, bytes: *bytes });
                None
            }
            _ => None,
        };
        let epoch = if let Some(m) = mirror {
            if lead.engine.send(m).is_err() {
                // The lead engine's ring is full: the engines would disagree on the epoch. The live engine still
                // gets the command; the rings catch up at the next one
                return self.live.send(command);
            }
            lead.sent += 1;
            lead.sent
        } else {
            0
        };
        lead.queue.push_back((command, epoch, Instant::now()));
        release(self.live, lead);
        Ok(())
    }
}

/// Gives the live engine the commands whose epoch the lead rings hold (or that waited too long), in order
fn release(live: &mut CommandSender, lead: &mut Lead) {
    while let Some((_, epoch, since)) = lead.queue.front() {
        let ready = *epoch == 0 || lead.engine.primed(*epoch, lead.prime) || since.elapsed() >= PRIME_TIMEOUT;
        if !ready {
            break;
        }
        let Some((command, ..)) = lead.queue.pop_front() else { break };
        if let Err(back) = live.send(command) {
            lead.queue.push_front((back, 0, Instant::now()));
            break;
        }
    }
}

impl Engines {
    /// The live engine alone (anticipation off, the exports, the tests)
    pub fn live_only(mut live: EngineControl) -> Self {
        let merged = live.frame().clone();
        Self { live, lead: None, merged }
    }

    /// The live engine and, when `setting` is on, a lead engine for it. `limits` are the live engine's (the lead
    /// engine gets the same capacities and the workers the machine has beyond two)
    pub fn start(
        mut live: EngineControl,
        spec: ProcessSpec,
        limits: Limits,
        setting: Option<Setting>,
        threads: RenderThreads,
    ) -> Self {
        let Some(setting) = setting else { return Self::live_only(live) };
        let block = LEAD_BLOCK.max(spec.max_block);
        let config = LeadConfig::from_millis(spec.sample_rate, setting.milliseconds, block);
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let lead_limits = Limits { workers: cores.saturating_sub(2).min(limits.workers.max(1)), ..limits };
        let engine = lead_engine(spec, lead_limits, threads, config);
        let merged = live.frame().clone();
        let lead = Lead {
            engine,
            owners: HashSet::new(),
            slots: vec![false; limits.max_params],
            automated: vec![false; limits.max_params],
            history: VecDeque::with_capacity(HISTORY),
            moving: HashMap::new(),
            both: HashMap::new(),
            last_generation: 0,
            sent: 0,
            queue: VecDeque::new(),
            prime: spec.max_block,
        };
        Self { live, lead: Some(lead), merged }
    }

    /// What the compiler needs to split its programs (`None`: anticipation is off)
    pub fn anticipation(&self) -> Option<Anticipation> {
        self.lead
            .as_ref()
            .map(|l| Anticipation { lead_spec: l.engine.spec(), ring_capacity: l.engine.config().capacity() })
    }

    pub fn is_anticipating(&self) -> bool {
        self.lead.is_some()
    }

    /// The lead engine's watch table (what its threads process now, its blocks), for the native-crash note and the
    /// watchdog
    pub fn lead_watch(&self) -> Option<std::sync::Arc<lm_render::Watch>> {
        self.lead.as_ref().map(|l| l.engine.control_ref().watch())
    }

    /// The commands of both engines
    pub fn commands(&mut self) -> Commands<'_> {
        Commands { live: self.live.commands(), lead: self.lead.as_mut() }
    }

    /// The transport commands that waited for the lead engine go now if it is ready; and the processors that were
    /// moving between engines arrive. Called every turn of the session
    pub fn pump(&mut self) {
        if let Some(lead) = self.lead.as_mut() {
            release(self.live.commands(), lead);
        }
    }

    /// An install that is not a compilation (the MIDI inputs' rings, the MIDI map, a processor that finished building
    /// for a node that exists): split by the nodes the lead engine owns
    pub fn install(&mut self, install: Install) -> Result<()> {
        self.install_compiled(install, None)
    }

    /// A compilation's install and the lead engine's part of it
    pub fn install_compiled(&mut self, install: Install, part: Option<LeadPart>) -> Result<()> {
        let Some(lead) = self.lead.as_mut() else { return self.live.install(install) };
        let generation = install.generation.0;
        let has_program = install.has_program();
        let (program, new_nodes): (_, Option<HashSet<NodeIndex>>) = match part {
            Some(p) => {
                let nodes = p.nodes.iter().copied().collect();
                lead.slots.fill(false);
                lead.automated.fill(false);
                for slot in p.program.automated_slots() {
                    if let Some(a) = lead.automated.get_mut(slot.0 as usize) {
                        *a = true;
                    }
                }
                for (slot, _) in p.program.param_initials() {
                    if let Some(s) = lead.slots.get_mut(slot.0 as usize) {
                        *s = true;
                    }
                }
                (Some(p.program), Some(nodes))
            }
            // A compilation without a lead program (nothing worth anticipating): nothing is anticipated now
            None if has_program => (None, Some(HashSet::new())),
            None => (None, None),
        };
        let owners_after = new_nodes.clone().unwrap_or_else(|| lead.owners.clone());
        // Processors this install brings: they go to the engine of the new split
        let brought = install.brought();
        // A node this install removes is gone, not moved: its processor is dropped where it is
        let gone: HashSet<NodeIndex> = install.removed().iter().copied().collect();
        // A processor on its way to the other engine for a node that is removed now has no destination: when it comes
        // back it is dropped
        for n in &gone {
            lead.moving.remove(n);
        }
        let (mut live_i, mut lead_i) = install.split_lead(program, &owners_after);
        if new_nodes.is_some() {
            // A node that changes engine and has no processor coming takes its own with it
            let moved_to_live: Vec<_> = lead
                .owners
                .iter()
                .filter(|n| !owners_after.contains(n) && !brought.contains(n) && !gone.contains(n))
                .copied()
                .collect();
            let moved_to_lead: Vec<_> = owners_after
                .iter()
                .filter(|n| !lead.owners.contains(n) && !brought.contains(n) && !gone.contains(n))
                .copied()
                .collect();
            for n in moved_to_live {
                lead_i.take(n);
                lead.moving.insert(n, false);
            }
            for n in moved_to_lead {
                live_i.take(n);
                lead.moving.insert(n, true);
            }
            lead.owners = owners_after;
        }
        let both = has_program && lead_i.has_program();
        if !lead_i.is_empty() {
            lead.engine.control().install(lead_i)?;
        }
        if both {
            lead.both.insert(generation, None);
        }
        if has_program {
            lead.last_generation = generation;
        }
        self.live.install(live_i)
    }

    /// Writes a parameter to both engines
    pub fn param_write(&self, slot: ParamSlot, value: f32) {
        self.live.param_write(slot, value);
        if let Some(l) = &self.lead {
            l.engine.control_ref().param_write(slot, value);
        }
    }

    /// A hand holds a parameter (or lets it go), in both engines: the renderer then lets the hand win over the curve
    /// and reports the touched values for the automation's Touch, Latch and Write
    pub fn param_touch(&self, slot: ParamSlot, touching: bool) {
        self.live.params().touch(slot, touching);
        if let Some(l) = &self.lead {
            l.engine.control_ref().params().touch(slot, touching);
        }
    }

    /// Installs in flight in both engines
    pub fn installs_in_flight(&self) -> usize {
        self.live.installs_in_flight() + self.lead.as_ref().map_or(0, |l| l.engine.control_ref().installs_in_flight())
    }

    pub fn installs_queued(&self) -> usize {
        self.live.installs_queued() + self.lead.as_ref().map_or(0, |l| l.engine.control_ref().installs_queued())
    }

    /// What came back from the engines. A compilation that went to both comes back once, when both have returned it
    /// (the compiler frees indices and slots only when no engine runs the old program any more); the processors that
    /// were moving between them go on to their new engine here
    pub fn collect(&mut self, mut f: impl FnMut(Returned)) -> usize {
        let mut returned: Vec<(bool, Returned)> = Vec::new();
        let mut n = self.live.collect(|r| returned.push((false, r)));
        if let Some(l) = self.lead.as_mut() {
            n += l.engine.control().collect(|r| returned.push((true, r)));
        }
        let Some(lead) = self.lead.as_mut() else {
            for (_, r) in returned {
                f(r);
            }
            return n;
        };
        let mut arrivals: Vec<(NodeIndex, Box<lm_render::NodeCore>, bool)> = Vec::new();
        for (from_lead, mut r) in returned {
            let mut kept = Vec::new();
            for retired in std::mem::take(&mut r.processors) {
                match lead.moving.remove(&retired.node) {
                    Some(to_lead) => arrivals.push((retired.node, retired.core, to_lead)),
                    None => kept.push(retired),
                }
            }
            r.processors = kept;
            if from_lead {
                // The indices are freed once, by the live engine's return
                r.freed.clear();
            }
            let generation = r.generation.0;
            if r.program.is_some() && lead.both.contains_key(&generation) {
                match lead.both.remove(&generation).flatten() {
                    None => {
                        lead.both.insert(generation, Some(r));
                    }
                    Some(mut first) => {
                        first.processors.append(&mut r.processors);
                        first.freed.append(&mut r.freed);
                        first.receivers.append(&mut r.receivers);
                        first.skipped += r.skipped;
                        first.map = first.map.take().or(r.map.take());
                        f(first);
                    }
                }
            } else {
                f(r);
            }
        }
        for (node, core, to_lead) in arrivals {
            let mut install = Install::producers_only(lm_render::ProgramGen(lead.last_generation));
            install.add_moved(node, core);
            let sent = if to_lead { lead.engine.control().install(install) } else { self.live.install(install) };
            let _ = sent;
        }
        n
    }

    /// The frame to show: the live engine's, with the anticipated nodes' meters and knob values taken from the lead
    /// engine's frame of the moment being heard (it is ahead by what its rings hold)
    pub fn frame(&mut self) -> &TelemetryFrame {
        self.merged.clone_from(self.live.frame());
        let Some(lead) = self.lead.as_mut() else { return &self.merged };
        let latest = lead.engine.control().frame().clone();
        if lead.history.back().is_none_or(|h| h.frames != latest.frames) {
            if lead.history.len() == HISTORY {
                lead.history.pop_front();
            }
            lead.history.push_back(latest);
        }
        let Some(newest) = lead.history.back().map(|h| h.frames) else { return &self.merged };
        let heard = newest.saturating_sub(lead.engine.queued() as u64);
        let pick = lead.history.iter().rev().find(|h| h.frames <= heard).or_else(|| lead.history.front());
        let fresh = pick.filter(|h| h.generation == self.merged.generation);
        if let Some(h) = fresh {
            for n in &lead.owners {
                let i = n.index as usize;
                if let (Some(d), Some(s)) = (self.merged.meters.get_mut(i), h.meters.get(i)) {
                    *d = *s;
                }
            }
        }
        // What was written: the lead engine's slots hold the initial values of its program's parameters (the live
        // engine never bound them)
        let written = lead.engine.control_ref().params();
        for (slot, own) in lead.slots.iter().enumerate() {
            if !*own {
                continue;
            }
            let value = if lead.automated[slot] {
                fresh.and_then(|h| h.params.get(slot).copied())
            } else {
                Some(written.read(ParamSlot(slot as u32)))
            };
            if let (Some(d), Some(v)) = (self.merged.params.get_mut(slot), value) {
                *d = v;
            }
        }
        &self.merged
    }

    /// The events of both engines
    pub fn events(&mut self, mut f: impl FnMut(Telemetry)) {
        self.live.events(&mut f);
        if let Some(l) = self.lead.as_mut() {
            l.engine.control().events(&mut f);
        }
    }

    /// The panics of both engines
    pub fn panics(&mut self, mut f: impl FnMut(PanicReport)) {
        self.live.panics(&mut f);
        if let Some(l) = self.lead.as_mut() {
            l.engine.control().panics(&mut f);
        }
    }

    /// Frames of the lead engine's rings the live engine did not find (anticipation's xruns), since it started
    pub fn lead_blocks(&self) -> u64 {
        self.lead.as_ref().map_or(0, |l| l.engine.blocks())
    }
}
