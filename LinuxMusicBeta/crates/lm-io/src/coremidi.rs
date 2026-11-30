//! CoreMIDI, the macOS implementation of the session's MIDI device service (interfaces.md I-21.1; F-REC-130), next
//! to the ALSA sequencer's [`crate::MidiDevices`] and [`crate::JackMidiLink`].
//!
//! - **Ports.** The sources and destinations of the machine, by the name the system shows ([`PortId`] with the client
//!   "CoreMIDI"): a configured port whose name is present is connected, an input read by CoreMIDI's own thread, an
//!   output written by the output thread. The identity of a port is its name, never a CoreMIDI reference (which
//!   changes at every connection).
//! - **Time.** An input packet's time is `mach_absolute_time` ticks; it is moved to the monotonic clock by its age
//!   (now minus the packet's ticks), minus the port's input latency (C6, P-15). An output event is sent with its time
//!   minus the port's output latency as the packet's time stamp, which CoreMIDI holds until then.
//! - **Hotplug.** The session asks for a new listing every 2 s ([`CoreMidiLink::rescan`]): ports that appeared or
//!   went away are reported, configured ones are connected and reported as [`MidiDeviceEvent::Connected`] and
//!   [`MidiDeviceEvent::Disconnected`], and the same identity coming back is connected again.
//! - **What goes on.** Channel messages and the system-common ones go to the engine and to the activity ring; system
//!   real-time messages are dropped; SysEx (assembled across packets) goes to the session alone.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use lm_base::ring::{Consumer, Producer, ring};
use lm_base::{Error, HostTime, Result};
use lm_render::{Command, CommandReceiver, CommandSender, MidiOutEvent, PortIndex, ProducerIndex, command_ring};
use lm_sys_coreaudio::midi::{self, Endpoint, MidiClient};

use crate::mididev::{
    ACTIVITY_RING, INPUT_RING, MidiActivity, MidiBackendKind, MidiDeviceEvent, PortId, PortInfo, PortSettings,
    SYSEX_IN_MAX, SysexIn, SysexOut, message_len,
};

/// The client of every CoreMIDI port identity
const CLIENT: &str = "CoreMIDI";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[derive(Clone, Copy, Debug)]
struct Route {
    index: PortIndex,
    /// Subtracted from the stamp, nanoseconds
    latency_ns: i64,
}

#[derive(Debug, Default)]
struct Counters {
    lost: AtomicU64,
    sysex_lost: AtomicU64,
    activity_lost: AtomicU64,
    dropped_out: AtomicU64,
}

struct Shared {
    /// CoreMIDI source reference to its route (the inputs that are connected)
    inputs: Mutex<HashMap<u32, Route>>,
    /// The port index to its destination reference and output latency
    outputs: Mutex<HashMap<PortIndex, (u32, i64)>>,
    sink: Mutex<CommandSender>,
    activity: Mutex<Producer<MidiActivity>>,
    sysex_in: Mutex<Producer<SysexIn>>,
    /// SysEx being assembled, by source
    partial: Mutex<HashMap<u32, Vec<u8>>>,
    counters: Counters,
}

impl Shared {
    /// One packet of a source: its messages to the engine, its SysEx to the session
    fn input(&self, source: u32, ticks: u64, bytes: &[u8]) {
        let Some(route) = lock(&self.inputs).get(&source).copied() else { return };
        let age = if ticks == 0 { 0 } else { lm_sys_coreaudio::host_nanos(lm_sys_coreaudio::host_ticks().saturating_sub(ticks)) };
        let at = HostTime(HostTime::now().0.saturating_sub(age).saturating_add_signed(-route.latency_ns));
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            let in_sysex = lock(&self.partial).contains_key(&source);
            if b == 0xf0 || (in_sysex && b < 0x80) {
                // A SysEx, or the rest of one: up to its F7
                let end = bytes[i..].iter().position(|x| *x == 0xf7).map(|p| i + p + 1);
                let part = &bytes[i..end.unwrap_or(bytes.len())];
                let mut map = lock(&self.partial);
                let buf = map.entry(source).or_default();
                buf.extend_from_slice(part);
                if buf.len() > SYSEX_IN_MAX {
                    map.remove(&source);
                    self.counters.sysex_lost.fetch_add(1, Ordering::Relaxed);
                } else if end.is_some() {
                    let data = map.remove(&source).unwrap_or_default();
                    drop(map);
                    if lock(&self.sysex_in).push(SysexIn { port: route.index, at, data }).is_err() {
                        self.counters.sysex_lost.fetch_add(1, Ordering::Relaxed);
                    }
                }
                match end {
                    Some(e) => i = e,
                    None => break,
                }
            } else if b >= 0xf8 || b < 0x80 {
                // Real-time messages, and data bytes with no status (running status never comes from CoreMIDI)
                i += 1;
            } else {
                let len = usize::from(message_len(b));
                if i + len > bytes.len() || b == 0xf7 {
                    break;
                }
                let mut msg = [0u8; 3];
                msg[..len].copy_from_slice(&bytes[i..i + len]);
                if lock(&self.sink).send(Command::Midi { port: route.index, at, bytes: msg }).is_err() {
                    self.counters.lost.fetch_add(1, Ordering::Relaxed);
                }
                if lock(&self.activity).push(MidiActivity { port: route.index, at, len: len as u8, bytes: msg }).is_err() {
                    self.counters.activity_lost.fetch_add(1, Ordering::Relaxed);
                }
                i += len;
            }
        }
    }
}

/// A configured port and whether its endpoint was there at the last listing
#[derive(Clone, Debug)]
struct Connected {
    index: PortIndex,
    id: PortId,
    present: bool,
}

/// The session's MIDI device service over CoreMIDI. Dropping it stops the output thread and disposes the client
pub struct CoreMidiLink {
    client: Arc<MidiClient>,
    shared: Arc<Shared>,
    activity: Consumer<MidiActivity>,
    sysex: Consumer<SysexIn>,
    out_sources: Arc<Mutex<Vec<Consumer<MidiOutEvent>>>>,
    sysex_sources: Arc<Mutex<Vec<Consumer<SysexOut>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    settings: Vec<PortSettings>,
    known: Vec<PortInfo>,
    connected: Vec<Connected>,
    events: VecDeque<MidiDeviceEvent>,
    reported: [u64; 2],
}

impl fmt::Debug for CoreMidiLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreMidiLink").field("settings", &self.settings.len()).finish_non_exhaustive()
    }
}

impl CoreMidiLink {
    /// Opens the client and starts the output thread; `seq` is the producer of the input ring (its receiver comes
    /// back: `Install::add_producer`)
    pub fn start(settings: Vec<PortSettings>, seq: ProducerIndex) -> Result<(CoreMidiLink, CommandReceiver)> {
        let (sink, receiver) = command_ring(seq, INPUT_RING);
        let (activity_tx, activity) = ring(ACTIVITY_RING);
        let (sysex_tx, sysex) = ring(256);
        let shared = Arc::new(Shared {
            inputs: Mutex::new(HashMap::new()),
            outputs: Mutex::new(HashMap::new()),
            sink: Mutex::new(sink),
            activity: Mutex::new(activity_tx),
            sysex_in: Mutex::new(sysex_tx),
            partial: Mutex::new(HashMap::new()),
            counters: Counters::default(),
        });
        let for_input = shared.clone();
        let client = MidiClient::new(
            crate::mididev::CLIENT_NAME,
            Box::new(move |source, ticks, bytes| for_input.input(source, ticks, bytes)),
        )
        .map_err(|e| Error::new("io.midi.coremidi").arg("message", e.to_string()))?;
        let client = Arc::new(client);
        let out_sources: Arc<Mutex<Vec<Consumer<MidiOutEvent>>>> = Arc::new(Mutex::new(Vec::new()));
        let sysex_sources: Arc<Mutex<Vec<Consumer<SysexOut>>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (client, shared, outs, sysexes, stop) =
                (client.clone(), shared.clone(), out_sources.clone(), sysex_sources.clone(), stop.clone());
            std::thread::Builder::new()
                .name("lm-coremidi-out".into())
                .spawn(move || output_loop(&client, &shared, &outs, &sysexes, &stop))
                .map_err(|e| Error::new("io.midi.coremidi").arg("message", e.to_string()))?
        };
        let mut link = CoreMidiLink {
            client,
            shared,
            activity,
            sysex,
            out_sources,
            sysex_sources,
            stop,
            thread: Some(thread),
            settings,
            known: Vec::new(),
            connected: Vec::new(),
            events: VecDeque::new(),
            reported: [0; 2],
        };
        link.reconcile();
        Ok((link, receiver))
    }

    /// The settings changed (aliases, roles, latencies, enable flags): the connections follow
    pub fn set_settings(&mut self, settings: Vec<PortSettings>) -> Result<()> {
        self.settings = settings;
        self.reconcile();
        Ok(())
    }

    /// A ring of output events (the renderer's, the session's feedback): sent at each event's time
    pub fn add_output_source(&mut self, source: Consumer<MidiOutEvent>) -> Result<()> {
        lock(&self.out_sources).push(source);
        Ok(())
    }

    /// A ring of SysEx to send (the MCU display)
    pub fn add_sysex_output(&mut self, source: Consumer<SysexOut>) -> Result<()> {
        lock(&self.sysex_sources).push(source);
        Ok(())
    }

    /// The output thread polls its rings by itself: nothing to wake
    pub fn wake(&self) {}

    /// The ports of the machine at the last listing
    pub fn ports(&self) -> Vec<PortInfo> {
        self.known.clone()
    }

    /// Lists the ports again (the session asks every 2 s)
    pub fn rescan(&mut self) {
        self.reconcile();
    }

    /// From the pump: the devices' events
    pub fn poll(&mut self, mut f: impl FnMut(MidiDeviceEvent)) {
        while let Some(e) = self.events.pop_front() {
            f(e);
        }
        let c = &self.shared.counters;
        let now = [c.lost.load(Ordering::Relaxed) + c.sysex_lost.load(Ordering::Relaxed), c.dropped_out.load(Ordering::Relaxed)];
        if now[0] > self.reported[0] {
            f(MidiDeviceEvent::Lost { index: None, count: now[0] - self.reported[0] });
            self.reported[0] = now[0];
        }
        if now[1] > self.reported[1] {
            f(MidiDeviceEvent::OutputDropped { index: None, count: now[1] - self.reported[1] });
            self.reported[1] = now[1];
        }
    }

    /// From the pump: every input message (lossy)
    pub fn activity(&mut self, mut f: impl FnMut(MidiActivity)) {
        while let Ok(a) = self.activity.pop() {
            f(a);
        }
    }

    /// From the pump: SysEx received (for the session's controller profiles only)
    pub fn sysex(&mut self, mut f: impl FnMut(SysexIn)) {
        while let Ok(s) = self.sysex.pop() {
            f(s);
        }
    }

    /// Looks at the machine's ports and the settings: reports what appeared or went away, and connects, or lets go
    /// of, the configured ports
    fn reconcile(&mut self) {
        let sources = midi::sources();
        let dests = midi::destinations();
        let mut ports: Vec<PortInfo> = Vec::new();
        let mut add = |e: &Endpoint, readable: bool, writable: bool| {
            let id = PortId::new(CLIENT, &e.name);
            match ports.iter_mut().find(|p| p.id == id) {
                Some(p) => {
                    p.readable |= readable;
                    p.writable |= writable;
                }
                None => ports.push(PortInfo { id, backend: MidiBackendKind::Seq, readable, writable, hardware: true }),
            }
        };
        for s in &sources {
            add(s, true, false);
        }
        for d in &dests {
            add(d, false, true);
        }
        for p in &ports {
            if !self.known.iter().any(|k| k.id == p.id) {
                self.events.push_back(MidiDeviceEvent::Appeared(p.clone()));
            }
        }
        for k in &self.known {
            if !ports.iter().any(|p| p.id == k.id) {
                self.events.push_back(MidiDeviceEvent::Gone(k.id.clone()));
            }
        }
        self.known = ports;

        // The configured ports, by name
        let mut inputs = HashMap::new();
        let mut outputs = HashMap::new();
        let mut now: Vec<Connected> = Vec::new();
        for s in self.settings.iter().filter(|s| s.backend != MidiBackendKind::Raw && s.backend != MidiBackendKind::Jack) {
            let source = if s.input { sources.iter().find(|e| e.name == s.id.port) } else { None };
            let dest = if s.output { dests.iter().find(|e| e.name == s.id.port) } else { None };
            if let Some(src) = source {
                inputs.insert(src.reference, Route { index: s.index, latency_ns: s.input_latency_ns });
            }
            if let Some(d) = dest {
                outputs.insert(s.index, (d.reference, s.output_latency_ns));
            }
            if s.input || s.output {
                now.push(Connected { index: s.index, id: s.id.clone(), present: source.is_some() || dest.is_some() });
            }
        }
        // Let go of the sources no longer wanted, connect the new ones
        let old_inputs: Vec<u32> = lock(&self.shared.inputs).keys().copied().collect();
        for r in &old_inputs {
            if !inputs.contains_key(r) {
                self.client.disconnect(*r);
            }
        }
        for (r, _) in inputs.iter().filter(|(r, _)| !old_inputs.contains(r)) {
            if let Err(e) = self.client.connect(*r) {
                let index = inputs[r].index;
                self.events.push_back(MidiDeviceEvent::Failed {
                    index: Some(index),
                    error: Error::new("io.midi.coremidi").arg("message", e.to_string()),
                });
            }
        }
        *lock(&self.shared.inputs) = inputs;
        *lock(&self.shared.outputs) = outputs;
        // Connected and Disconnected, for the ports that went from present to absent and back
        for c in &now {
            let was = self.connected.iter().find(|o| o.index == c.index).is_some_and(|o| o.present);
            if c.present && !was {
                self.events.push_back(MidiDeviceEvent::Connected { index: c.index, id: c.id.clone() });
            } else if !c.present && was {
                self.events.push_back(MidiDeviceEvent::Disconnected { index: c.index, id: c.id.clone() });
            }
        }
        self.connected = now;
    }
}

impl Drop for CoreMidiLink {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The output thread: takes the events of the rings and sends them, each with its time as the packet's time stamp
fn output_loop(
    client: &MidiClient,
    shared: &Shared,
    outs: &Mutex<Vec<Consumer<MidiOutEvent>>>,
    sysexes: &Mutex<Vec<Consumer<SysexOut>>>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::Relaxed) {
        let now = HostTime::now();
        let ticks_for = |at: HostTime, latency_ns: i64| -> u64 {
            let at = at.0.saturating_add_signed(-latency_ns);
            if at <= now.0 {
                0
            } else {
                lm_sys_coreaudio::host_ticks().saturating_add(lm_sys_coreaudio::host_ticks_of_nanos(at - now.0))
            }
        };
        for ring in lock(outs).iter_mut() {
            while let Ok(e) = ring.pop() {
                let route = lock(&shared.outputs).get(&e.port).copied();
                match route {
                    Some((dest, latency)) => {
                        if client.send(dest, ticks_for(e.at, latency), &e.bytes[..usize::from(e.len).min(3)]).is_err() {
                            shared.counters.dropped_out.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    None => {
                        shared.counters.dropped_out.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        for ring in lock(sysexes).iter_mut() {
            while let Ok(s) = ring.pop() {
                let route = lock(&shared.outputs).get(&s.port).copied();
                match route {
                    Some((dest, latency)) => {
                        let len = usize::from(s.len).min(s.data.len());
                        if client.send(dest, ticks_for(s.at, latency), &s.data[..len]).is_err() {
                            shared.counters.dropped_out.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    None => {
                        shared.counters.dropped_out.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
