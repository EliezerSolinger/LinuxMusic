//! The MIDI devices plugged into a client's machine (an interface connected over the network). The client lists its
//! input devices to the session (`client_midi_devices`) and forwards what they play (`client_midi`); the session
//! treats them as ports of its own: they appear in `status.midiPorts` (backend `remote`) beside the machine's, the user
//! configures them in the same `midi.ports` preference (alias, role, input), and a configured one plays the armed
//! instrument, records, and takes part in MIDI learn and mappings exactly like a device on the server.
//!
//! Timing: a message arrives stamped with the instant it was played, on the CORE's clock (the network layer converts
//! the client's clock; see lm-remote), so the engine places it where it was played and a take records it there, whatever
//! the delay of the network. The message goes into the engine's command ring from the session's own (main) thread:
//! the audio thread never touches the network.

use std::collections::{BTreeMap, BTreeSet};

use lm_base::HostTime;
use lm_render::{Command, PortIndex};
use lm_state::Value;

use super::devices::port_key;
use crate::session::Session;

/// The `client` of a `midi.ports` entry that is a device of a client's machine (its `port` is the device's name)
pub const REMOTE_CLIENT: &str = "remote";
/// The `backend` such an entry carries
pub const REMOTE_BACKEND: &str = "remote";

/// The devices the interfaces brought, by whose they are
#[derive(Default)]
pub(crate) struct ClientDevices {
    owners: BTreeMap<u64, Vec<String>>,
    /// The `midi.ports` the indices were last made for
    seen: Value,
}

impl ClientDevices {
    fn names(&self) -> BTreeSet<&str> {
        self.owners.values().flatten().map(String::as_str).collect()
    }
}

impl Session {
    /// The interface of `owner` has these MIDI input devices (the whole list: it replaces the last; empty withdraws them)
    pub fn client_midi_devices(&mut self, owner: u64, devices: Vec<String>) {
        if devices.is_empty() {
            self.midi.client.owners.remove(&owner);
        } else {
            self.midi.client.owners.insert(owner, devices);
        }
        self.midi_sync_client_ports();
    }

    /// A message of one of those devices, played at `at` (the core's host clock). Only a device the user configured for
    /// input plays; the others are listed and nothing more
    pub fn client_midi(&mut self, owner: u64, device: &str, bytes: [u8; 3], at: HostTime) {
        let held = self.midi.client.owners.get(&owner).is_some_and(|l| l.iter().any(|d| d == device));
        if !held {
            return;
        }
        let Some(port) = self.midi_client_port(device) else { return };
        let _ = self.engine.commands().send(Command::Midi { port, at, bytes });
        let len = match bytes[0] & 0xF0 {
            0xC0 | 0xD0 => 2,
            _ => 3,
        };
        self.midi_input(port, at, &bytes[..len]);
    }

    /// The port of a device the user configured for input
    fn midi_client_port(&mut self, device: &str) -> Option<PortIndex> {
        let ports = self.preferences.get(&["midi", "ports"]).cloned()?;
        let entry = ports.items().find(|p| {
            p.get("client").and_then(Value::as_text) == Some(REMOTE_CLIENT)
                && p.get("port").and_then(Value::as_text) == Some(device)
        })?;
        if entry.get("input").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        let controller = entry.get("role").and_then(Value::as_text) != Some("instrument");
        Some(self.port_index(port_key(entry), controller))
    }

    /// Every configured device of a client's machine has its index in the session's table (the compiler reads the
    /// table), and the connected set and the published list follow the devices present now
    pub(crate) fn midi_sync_client_ports(&mut self) {
        let ports = self.preferences.get(&["midi", "ports"]).cloned().unwrap_or_else(Value::empty_list);
        let before = self.midi.aliases.len();
        let present: BTreeSet<String> = self.midi.client.names().into_iter().map(str::to_owned).collect();
        let (mut all, mut here) = (Vec::new(), Vec::new());
        for p in ports.items() {
            if p.get("client").and_then(Value::as_text) != Some(REMOTE_CLIENT) {
                continue;
            }
            let controller = p.get("role").and_then(Value::as_text) != Some("instrument");
            let index = self.port_index(port_key(p), controller);
            all.push(index);
            if p.get("port").and_then(Value::as_text).is_some_and(|n| present.contains(n)) {
                here.push(index);
            }
        }
        if self.midi.aliases.len() != before {
            // a port the compiler has not seen: the tracks' routes by alias are compiled again
            self.needs_compile = true;
            self.midi.mark_dirty();
        }
        let mut connected = self.midi.connected_ports();
        connected.retain(|p| !all.contains(p));
        connected.extend(here);
        self.midi_ports(&connected);
        self.midi_publish_ports();
    }

    /// Each pump: the preferences' ports changed (the user configured a device): the table and the list again
    pub(crate) fn midi_client_in(&mut self) {
        let ports = self.preferences.get(&["midi", "ports"]).cloned().unwrap_or(Value::NULL);
        if ports != self.midi.client.seen {
            self.midi.client.seen = ports;
            self.midi_sync_client_ports();
        }
    }

    /// The `midiPorts` entries of the devices the interfaces brought (appended to the machine's by the session)
    pub(crate) fn midi_client_published(&self) -> Vec<Value> {
        let prefs = self.preferences.get(&["midi", "ports"]).cloned().unwrap_or_else(Value::empty_list);
        self.midi
            .client
            .names()
            .into_iter()
            .map(|name| {
                let entry = prefs.items().find(|e| {
                    e.get("client").and_then(Value::as_text) == Some(REMOTE_CLIENT)
                        && e.get("port").and_then(Value::as_text) == Some(name)
                });
                let alias = entry.and_then(|e| e.get("alias").and_then(Value::as_text)).unwrap_or("").to_owned();
                let connected = entry
                    .and_then(|e| self.midi.aliases.get(&port_key(e)))
                    .is_some_and(|(index, _)| self.midi.connected_ports().contains(index));
                Value::object([
                    ("client", Value::text(REMOTE_CLIENT)),
                    ("port", Value::text(name)),
                    ("backend", Value::text(REMOTE_BACKEND)),
                    ("alias", Value::text(alias)),
                    ("connected", Value::bool(connected)),
                    ("readable", Value::bool(true)),
                    ("writable", Value::bool(false)),
                ])
            })
            .collect()
    }
}
