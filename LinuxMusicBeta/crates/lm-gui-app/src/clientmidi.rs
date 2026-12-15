//! The MIDI input devices plugged into THIS computer, forwarded to the server the window is connected to (see
//! `lm_remote::midi` for the wire and for why the GUI connection carries it). A thread of its own reads the machine's
//! devices (the same `lm-io` services the server uses for its own: ALSA sequencer on Linux, CoreMIDI on macOS), lists them to the
//! server (`<device>`, shown there as "<device> (deste computador)") and sends what they play with the instant it was
//! played on this machine's monotonic clock. The server places it on its own clock; nothing here waits for the
//! network except the connection's writer thread, and nothing here is on a path that can disturb the server's audio.
//!
//! Every readable input port of the machine is offered: the server only plays the ones the user configured in its MIDI
//! settings. The thread ends when the connection it was made for is gone.

use std::time::{Duration, Instant};

use lm_remote::MidiForward;

/// How often the devices are looked at: a message waits at most this long before it is sent (its stamp is its own)
const POLL: Duration = Duration::from_millis(1);
/// How often the list of devices is looked at again (a plug or unplug)
const RESCAN: Duration = Duration::from_secs(1);
/// How often the clock is sent while nothing is played
const SYNC: Duration = Duration::from_secs(1);

/// What the thread reads: the devices of this machine
pub trait Source: Send {
    /// The readable input ports now, by name, in a stable order while they stay
    fn devices(&mut self) -> Vec<String>;
    /// The messages that came since the last call: (name of the device, bytes, this machine's monotonic clock in ns)
    fn poll(&mut self, f: &mut dyn FnMut(&str, [u8; 3], u64));
}

/// The name a port is listed by: the client's name, then the port's when it adds something
pub fn device_name(client: &str, port: &str) -> String {
    if port.is_empty() || port == client { client.to_owned() } else { format!("{client} {port}") }
}

/// Starts forwarding `source` through `forward` until the connection is gone
pub fn start(source: impl Source + 'static, forward: MidiForward) {
    let _ = std::thread::Builder::new().name("lm-client-midi".into()).spawn(move || run(source, forward));
}

pub fn run(mut source: impl Source, forward: MidiForward) {
    let mut sent: Vec<String> = Vec::new();
    let mut last_scan = Instant::now() - RESCAN;
    let mut last_sync = Instant::now();
    let mut batch: Vec<(usize, [u8; 3], u64)> = Vec::new();
    let mut was_connected = false;
    loop {
        if forward.orphaned() {
            return;
        }
        let now = Instant::now();
        let connected = forward.connected();
        if now.duration_since(last_scan) >= RESCAN || (connected && !was_connected) {
            last_scan = now;
            let found = source.devices();
            // a new connection starts with no list on the server: it is told again
            if found != sent || (connected && !was_connected) {
                sent = found;
                forward.devices(sent.clone());
            }
        }
        was_connected = connected;
        batch.clear();
        source.poll(&mut |name, bytes, t| {
            if let Some(i) = sent.iter().position(|d| d == name) {
                batch.push((i, bytes, t));
            }
        });
        if connected {
            forward.events(&batch);
            if now.duration_since(last_sync) >= SYNC {
                last_sync = now;
                forward.sync(lm_base::HostTime::now().0);
            }
        }
        std::thread::sleep(POLL);
    }
}

/// The machine's own devices, through `lm-io`: none where the program has no MIDI service for the system
pub fn machine_source() -> Option<impl Source> {
    machine::Machine::start()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod machine {
    use std::collections::HashMap;

    use lm_io::{MidiBackendKind, PortId, PortRole, PortSettings};
    use lm_render::PortIndex;

    use super::{Source, device_name};

    #[cfg(target_os = "linux")]
    type Link = lm_io::MidiDevices;
    #[cfg(target_os = "macos")]
    type Link = lm_io::CoreMidiLink;

    pub struct Machine {
        link: Link,
        /// The ports opened, by the index given to the link (the position)
        opened: Vec<(PortId, String)>,
        by_index: HashMap<u16, String>,
    }

    impl Machine {
        pub fn start() -> Option<Machine> {
            #[cfg(target_os = "linux")]
            let started = Link::start(Vec::new(), lm_render::ProducerIndex(1), Vec::new()).map(|(l, _)| l);
            #[cfg(target_os = "macos")]
            let started = Link::start(Vec::new(), lm_render::ProducerIndex(1)).map(|(l, _)| l);
            match started {
                Ok(link) => Some(Machine { link, opened: Vec::new(), by_index: HashMap::new() }),
                Err(e) => {
                    eprintln!("LinuxMusicBeta: this computer's MIDI devices cannot be read: {e}");
                    None
                }
            }
        }

        /// The ports readable now (the program's own are left out)
        fn readable(&self) -> Vec<(PortId, MidiBackendKind)> {
            let mut v: Vec<(PortId, MidiBackendKind)> = self
                .link
                .ports()
                .into_iter()
                .filter(|p| p.readable && p.id.client != lm_io::CLIENT_NAME)
                .map(|p| (p.id, p.backend))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        }
    }

    impl Source for Machine {
        fn devices(&mut self) -> Vec<String> {
            self.link.poll(|_| {});
            let found = self.readable();
            let same =
                found.len() == self.opened.len() && found.iter().zip(&self.opened).all(|((id, _), (o, _))| id == o);
            if !same {
                // the link opens what the settings name: every readable port, each with its index
                let settings: Vec<PortSettings> = found
                    .iter()
                    .enumerate()
                    .map(|(i, (id, backend))| PortSettings {
                        index: PortIndex(u16::try_from(i).unwrap_or(u16::MAX)),
                        id: id.clone(),
                        backend: *backend,
                        alias: String::new(),
                        role: PortRole::Instrument,
                        input: true,
                        output: false,
                        input_latency_ns: 0,
                        output_latency_ns: 0,
                    })
                    .collect();
                if self.link.set_settings(settings).is_ok() {
                    self.opened = found.iter().map(|(id, _)| (id.clone(), device_name(&id.client, &id.port))).collect();
                    self.by_index = self
                        .opened
                        .iter()
                        .enumerate()
                        .map(|(i, (_, n))| (u16::try_from(i).unwrap_or(u16::MAX), n.clone()))
                        .collect();
                }
            }
            self.opened.iter().map(|(_, n)| n.clone()).collect()
        }

        fn poll(&mut self, f: &mut dyn FnMut(&str, [u8; 3], u64)) {
            self.link.poll(|_| {});
            let by_index = &self.by_index;
            self.link.activity(|a| {
                if let Some(name) = by_index.get(&a.port.0) {
                    let mut bytes = a.bytes;
                    // a short message: the unused bytes are zero
                    for b in bytes.iter_mut().skip(usize::from(a.len)) {
                        *b = 0;
                    }
                    f(name, bytes, a.at.0);
                }
            });
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod machine {
    use super::Source;

    pub struct Machine;

    impl Machine {
        pub fn start() -> Option<Machine> {
            None
        }
    }

    impl Source for Machine {
        fn devices(&mut self) -> Vec<String> {
            Vec::new()
        }
        fn poll(&mut self, _: &mut dyn FnMut(&str, [u8; 3], u64)) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_is_listed_by_the_client_and_what_the_port_adds() {
        assert_eq!(device_name("KeyStation 49", "KeyStation 49"), "KeyStation 49");
        assert_eq!(device_name("USB MIDI", "Port 2"), "USB MIDI Port 2");
        assert_eq!(device_name("Pad", ""), "Pad");
    }
}
