//! MIDI from the interface's machine to the server's session (a controller keyboard plugged into the client).
//!
//! The wire: three small JSON messages on the connection the interface already has.
//! - `midi_devices { devices: [name, ...] }`: the input devices the client has (the whole list; empty withdraws them);
//! - `midi_in { events: [[device, b0, b1, b2, t], ...] }`: messages, `device` an index of the last list and `t` the
//!   client's own monotonic clock, in nanoseconds, of the instant each was played;
//! - `midi_sync { t }`: the client's clock now (sent about once a second while idle).
//!
//! Why this and not the audio network's `MidiSender`/`RemoteMidi` (lm-netaudio): that path rides the audio uplink of a
//! client that is also the audio CARD of the session, and stamps events with the downlink position `heard` (the time
//! base of that card). A window that only plays a keyboard — the case here, with the server's own audio — has no such
//! session or clock; its one connection is this one. When a client's card IS routed, its keyboard keeps using
//! `MidiSender` (the engine's `client` port); the two never carry the same device.
//!
//! Timing. The client's clock and the server's differ by an unknown offset. Each message (and each `midi_sync`) shows a
//! `server_now - t`, which is the offset plus the network delay of that message; the SMALLEST seen is the offset plus
//! the least delay, so `t + smallest` is never later than the message's arrival and keeps the real spacing between
//! notes: a burst delayed by the network keeps the player's rhythm, and the engine places each message where it was
//! played (the same as for a device on the server). Times never run backwards.
//!
//! Isolation. The messages are read by the connection's own thread into its bounded inbox like any other, taken by the
//! server's pump on the session's thread, and put into the engine's command ring from there. Nothing here touches the
//! audio thread, and a client that floods is limited by the connection's message rate and inbox like every other.

use lm_base::{Error, Result};
use lm_state::Value;

/// A client's clock mapped on the server's
#[derive(Debug, Default)]
pub(crate) struct ClockMap {
    /// The smallest `server - client` seen, in nanoseconds
    skew: Option<i128>,
    /// The last time given (server clock), so that the order of the messages is kept
    last: u64,
}

impl ClockMap {
    /// Learns from a message that arrived at `server` (ns, the server's clock) and says `client` (ns, the client's)
    pub fn observe(&mut self, client: u64, server: u64) {
        let skew = i128::from(server) - i128::from(client);
        self.skew = Some(self.skew.map_or(skew, |s| s.min(skew)));
    }

    /// The server's clock at the instant the client's clock said `client`. Never in the future of `server`, and never
    /// before the one given before
    pub fn map(&mut self, client: u64, server: u64) -> u64 {
        self.observe(client, server);
        let at = (i128::from(client) + self.skew.unwrap_or(0)).clamp(0, i128::from(server)) as u64;
        self.last = self.last.max(at);
        self.last.min(server)
    }
}

/// One message of a `midi_in`
pub(crate) struct Event {
    pub device: usize,
    pub bytes: [u8; 3],
    pub t: u64,
}

pub(crate) fn events_from(msg: &Value) -> Result<Vec<Event>> {
    let bad = || Error::new("remote.protocol").arg("what", "midi_in");
    let list = msg.get("events").ok_or_else(bad)?;
    let mut out = Vec::new();
    for e in list.items() {
        let n: Vec<i64> = e.items().filter_map(Value::as_int).collect();
        let [device, a, b, c, t] = n[..] else { return Err(bad()) };
        let byte = |v: i64| u8::try_from(v).map_err(|_| bad());
        out.push(Event {
            device: usize::try_from(device).map_err(|_| bad())?,
            bytes: [byte(a)?, byte(b)?, byte(c)?],
            t: u64::try_from(t).map_err(|_| bad())?,
        });
    }
    Ok(out)
}

pub(crate) fn devices_from(msg: &Value) -> Result<Vec<String>> {
    let list = msg.get("devices").ok_or_else(|| Error::new("remote.protocol").arg("what", "midi_devices"))?;
    // 64 devices of 128 bytes at most: a list is not a way to make the server hold memory
    Ok(list.items().filter_map(Value::as_text).map(|n| n.chars().take(128).collect()).take(64).collect())
}

/// What the interface's side holds to forward its devices: made by `RemotePort::midi_forward`, it can be handed to the
/// thread that reads the machine's MIDI devices. It follows the connection through reconnections (messages sent while
/// the link is down are dropped: a note played into a dead link is not played late)
#[derive(Clone)]
pub struct MidiForward {
    pub(crate) slot: std::sync::Arc<std::sync::Mutex<Option<std::sync::mpsc::Sender<(u8, Vec<u8>)>>>>,
    devices: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl MidiForward {
    pub(crate) fn new() -> Self {
        Self { slot: Default::default(), devices: Default::default() }
    }

    fn send(&self, v: &Value) -> bool {
        let Ok(payload) = crate::wire::json(v) else { return false };
        match self.slot.lock() {
            Ok(g) => g.as_ref().is_some_and(|tx| tx.send((crate::wire::KIND_JSON, payload)).is_ok()),
            Err(_) => false,
        }
    }

    /// Tells the server which input devices this machine has (the whole list)
    pub fn devices(&self, names: Vec<String>) {
        if let Ok(mut d) = self.devices.lock() {
            d.clone_from(&names);
        }
        self.send(&Value::object([
            ("t", Value::text("midi_devices")),
            ("devices", Value::list(names.iter().map(|n| Value::text(n.as_str())))),
        ]));
    }

    /// Sends messages played on the devices: `(device index of the last list, bytes, client clock in ns)`
    pub fn events(&self, events: &[(usize, [u8; 3], u64)]) {
        if events.is_empty() {
            return;
        }
        let list = events.iter().map(|(d, b, t)| {
            Value::list([
                Value::int(*d as i64),
                Value::int(i64::from(b[0])),
                Value::int(i64::from(b[1])),
                Value::int(i64::from(b[2])),
                Value::int(i64::try_from(*t).unwrap_or(i64::MAX)),
            ])
        });
        self.send(&Value::object([("t", Value::text("midi_in")), ("events", Value::list(list))]));
    }

    /// The client's clock now: keeps the server's view of the offset fresh while nothing is played
    pub fn sync(&self, client_ns: u64) {
        self.send(&Value::object([
            ("t", Value::text("midi_sync")),
            ("at", Value::int(i64::try_from(client_ns).unwrap_or(i64::MAX))),
        ]));
    }

    /// Sends the list again (after a reconnection the server has none)
    pub fn resend_devices(&self) {
        let names = self.devices.lock().map(|d| d.clone()).unwrap_or_default();
        if !names.is_empty() {
            self.devices(names);
        }
    }

    /// The port it forwarded for is gone (nothing else holds the connection's side): the thread that forwards may end
    pub fn orphaned(&self) -> bool {
        std::sync::Arc::strong_count(&self.slot) == 1
    }

    /// Whether the connection is up
    pub fn connected(&self) -> bool {
        self.slot.lock().is_ok_and(|g| g.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_delay_sets_the_offset_and_the_rhythm_survives_a_delayed_burst() {
        // the client's clock is 1_000_000_000 ahead of nothing: offset = server - client = 500 ms, delay 2 ms at best
        let mut m = ClockMap::default();
        let offset = 500_000_000u64;
        let delay = |ms: u64| ms * 1_000_000;
        // note 1 played at client t=10 s, arrives 2 ms later; note 2 played 100 ms after, arrives 40 ms late; note 3 at +200 ms
        let t1 = 10_000_000_000u64;
        let a1 = m.map(t1, t1 + offset + delay(2));
        let a2 = m.map(t1 + delay(100), t1 + delay(100) + offset + delay(40));
        let a3 = m.map(t1 + delay(200), t1 + delay(200) + offset + delay(2));
        assert_eq!(a2 - a1, delay(100), "the spacing is the player's, not the network's");
        assert_eq!(a3 - a2, delay(100));
        // never in the future of its arrival
        assert!(a2 <= t1 + delay(100) + offset + delay(40));
    }

    #[test]
    fn the_order_is_kept_when_the_estimate_falls_between_two_messages() {
        let mut m = ClockMap::default();
        // the first message is slow (30 ms); the next was played 1 ms later and arrives 0.1 ms after it (one ordered
        // connection: a message never arrives before the one sent earlier), so its delay is 29.1 ms and the offset
        // estimate drops: the next one must still not be placed before the first
        let a = m.map(1_000_000_000, 1_000_000_000 + 30_000_000);
        let server_b = 1_000_000_000 + 30_100_000;
        let b = m.map(1_001_000_000, server_b);
        assert!(b >= a);
        assert!(b <= server_b, "and never in the future of its arrival");
    }

    #[test]
    fn never_in_the_future() {
        let mut m = ClockMap::default();
        let at = m.map(5, 100);
        assert!(at <= 100);
        // a sync that shows a smaller delay later moves the offset, not the past
        m.observe(1_000, 1_050);
        assert!(m.map(1_010, 1_060) <= 1_060);
    }

    #[test]
    fn events_are_read_with_their_checks() {
        let v = Value::object([("events", Value::list([Value::list([0, 144, 60, 100, 55].map(Value::int))]))]);
        let e = events_from(&v).unwrap();
        assert_eq!((e[0].device, e[0].bytes, e[0].t), (0, [144, 60, 100], 55));
        let bad = Value::object([("events", Value::list([Value::list([0, 300, 60, 100, 55].map(Value::int))]))]);
        assert!(events_from(&bad).is_err());
        let short = Value::object([("events", Value::list([Value::list([0, 144].map(Value::int))]))]);
        assert!(events_from(&short).is_err());
    }
}
