//! The datagram format (docs/streaming-audio.md, section 4). Every datagram ends with an 8-byte MAC (truncated keyed
//! BLAKE3 over the rest); [`parse`] checks it first and then every field, so a hostile or damaged datagram is
//! [`Reject`], never a panic, never an allocation and never a number that sizes anything.

use std::fmt;

pub const MAGIC: u8 = 0xA7;
pub const MAC_LEN: usize = 8;
/// A datagram never goes over this, so it is never fragmented on an Ethernet MTU of 1500
pub const MAX_DATAGRAM: usize = 1252;
/// Common header: magic, kind, flags, codec, session, seq
pub const HEADER: usize = 12;
/// The audio body before the payload: pos, heard, frames, channels, reserved
pub const AUDIO_BODY: usize = 8 + 8 + 2 + 1 + 1;
/// The most payload bytes of an audio datagram
pub const MAX_PAYLOAD: usize = MAX_DATAGRAM - HEADER - AUDIO_BODY - MAC_LEN;
/// The most channels of a stream
pub const MAX_CHANNELS: usize = 8;
/// `heard` when the sender does not know it
pub const NO_HEARD: i64 = i64::MIN;
/// The most events of a MIDI datagram
pub const MAX_MIDI_EVENTS: usize = 32;

pub const KIND_AUDIO: u8 = 1;
pub const KIND_MIDI: u8 = 2;
pub const KIND_PING: u8 = 3;
pub const KIND_PONG: u8 = 4;

/// How the samples of an audio datagram are stored
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    PcmF32,
    PcmS24,
    PcmS16,
    Opus,
    /// Lossless 24-bit blocks (`lossless.rs`)
    Lossless,
}

impl Codec {
    pub fn code(self) -> u8 {
        match self {
            Codec::PcmF32 => 0,
            Codec::PcmS24 => 1,
            Codec::PcmS16 => 2,
            Codec::Opus => 3,
            Codec::Lossless => 4,
        }
    }

    pub fn from_code(c: u8) -> Option<Codec> {
        Some(match c {
            0 => Codec::PcmF32,
            1 => Codec::PcmS24,
            2 => Codec::PcmS16,
            3 => Codec::Opus,
            4 => Codec::Lossless,
            _ => return None,
        })
    }

    /// Bytes of one sample, for the PCM codecs
    pub fn sample_bytes(self) -> Option<usize> {
        match self {
            Codec::PcmF32 => Some(4),
            Codec::PcmS24 => Some(3),
            Codec::PcmS16 => Some(2),
            Codec::Opus | Codec::Lossless => None,
        }
    }
}

/// The key of a session's datagrams
#[derive(Clone)]
pub struct Key(pub [u8; 32]);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Key {
    /// The session key from the pairing token and the two nonces of the handshake
    pub fn derive(token: &str, nonce_s: &[u8; 16], nonce_c: &[u8; 16]) -> Key {
        let mut h = blake3::Hasher::new_derive_key("lm-netaudio v1 packets");
        h.update(token.as_bytes());
        h.update(nonce_s);
        h.update(nonce_c);
        Key(*h.finalize().as_bytes())
    }

    fn mac(&self, body: &[u8]) -> [u8; MAC_LEN] {
        let full = blake3::keyed_hash(&self.0, body);
        let mut out = [0u8; MAC_LEN];
        out.copy_from_slice(&full.as_bytes()[..MAC_LEN]);
        out
    }
}

/// The audio datagram's fields
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioHeader {
    pub seq: u32,
    /// Media position of the first frame
    pub pos: u64,
    /// Uplink: the downlink position the musician was hearing when the first frame was captured
    pub heard: i64,
    pub frames: u16,
    pub channels: u8,
    pub codec: Codec,
}

/// One MIDI event of a datagram
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiEvent {
    /// Frames after the datagram's `heard`
    pub delta: u16,
    pub len: u8,
    pub bytes: [u8; 3],
}

/// A parsed datagram, borrowing the buffer
#[derive(Debug, PartialEq, Eq)]
pub enum Packet<'a> {
    Audio { header: AudioHeader, payload: &'a [u8] },
    Midi { seq: u32, heard: i64, events: [MidiEvent; MAX_MIDI_EVENTS], count: usize },
    Ping { seq: u32, t_sender: u64 },
    Pong { seq: u32, t_echo: u64, t_receiver: u64 },
}

/// Why a datagram was not taken
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Short,
    Magic,
    Mac,
    Session,
    Kind,
    Field,
}

fn finish(key: &Key, out: &mut Vec<u8>) {
    let mac = key.mac(out);
    out.extend_from_slice(&mac);
}

fn start(out: &mut Vec<u8>, kind: u8, codec: u8, session: u32, seq: u32) {
    out.clear();
    out.extend_from_slice(&[MAGIC, kind, 0, codec]);
    out.extend_from_slice(&session.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
}

/// Writes an audio datagram into `out` (cleared first). Does not allocate when `out` has room
pub fn write_audio(key: &Key, session: u32, h: &AudioHeader, payload: &[u8], out: &mut Vec<u8>) {
    start(out, KIND_AUDIO, h.codec.code(), session, h.seq);
    out.extend_from_slice(&h.pos.to_le_bytes());
    out.extend_from_slice(&h.heard.to_le_bytes());
    out.extend_from_slice(&h.frames.to_le_bytes());
    out.push(h.channels);
    out.push(0);
    out.extend_from_slice(payload);
    finish(key, out);
}

pub fn write_midi(key: &Key, session: u32, seq: u32, heard: i64, events: &[MidiEvent], out: &mut Vec<u8>) {
    start(out, KIND_MIDI, 0, session, seq);
    out.extend_from_slice(&heard.to_le_bytes());
    let n = events.len().min(MAX_MIDI_EVENTS);
    out.push(n as u8);
    for e in &events[..n] {
        out.extend_from_slice(&e.delta.to_le_bytes());
        out.push(e.len);
        out.extend_from_slice(&e.bytes);
    }
    finish(key, out);
}

pub fn write_ping(key: &Key, session: u32, seq: u32, t_sender: u64, out: &mut Vec<u8>) {
    start(out, KIND_PING, 0, session, seq);
    out.extend_from_slice(&t_sender.to_le_bytes());
    finish(key, out);
}

pub fn write_pong(key: &Key, session: u32, seq: u32, t_echo: u64, t_receiver: u64, out: &mut Vec<u8>) {
    start(out, KIND_PONG, 0, session, seq);
    out.extend_from_slice(&t_echo.to_le_bytes());
    out.extend_from_slice(&t_receiver.to_le_bytes());
    finish(key, out);
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

/// Checks and parses a datagram of `session`
pub fn parse<'a>(key: &Key, session: u32, d: &'a [u8]) -> Result<Packet<'a>, Reject> {
    if d.len() < HEADER + MAC_LEN || d.len() > MAX_DATAGRAM {
        return Err(Reject::Short);
    }
    if d[0] != MAGIC {
        return Err(Reject::Magic);
    }
    let (body, mac) = d.split_at(d.len() - MAC_LEN);
    let want = key.mac(body);
    // Compared whole, whatever the first difference
    if want.iter().zip(mac).fold(0u8, |a, (x, y)| a | (x ^ y)) != 0 {
        return Err(Reject::Mac);
    }
    if u32_at(body, 4) != session {
        return Err(Reject::Session);
    }
    let seq = u32_at(body, 8);
    let rest = &body[HEADER..];
    match body[1] {
        KIND_AUDIO => {
            if rest.len() < AUDIO_BODY {
                return Err(Reject::Short);
            }
            let codec = Codec::from_code(body[3]).ok_or(Reject::Field)?;
            let header = AudioHeader {
                seq,
                pos: u64_at(rest, 0),
                heard: i64::from_le_bytes(rest[8..16].try_into().map_err(|_| Reject::Short)?),
                frames: u16::from_le_bytes([rest[16], rest[17]]),
                channels: rest[18],
                codec,
            };
            let payload = &rest[AUDIO_BODY..];
            if header.frames == 0 || header.channels == 0 || usize::from(header.channels) > MAX_CHANNELS {
                return Err(Reject::Field);
            }
            if let Some(b) = codec.sample_bytes() {
                if payload.len() != usize::from(header.frames) * usize::from(header.channels) * b {
                    return Err(Reject::Field);
                }
            } else if payload.is_empty() || payload.len() > 1276 {
                return Err(Reject::Field);
            }
            Ok(Packet::Audio { header, payload })
        }
        KIND_MIDI => {
            if rest.len() < 9 {
                return Err(Reject::Short);
            }
            let heard = i64::from_le_bytes(rest[..8].try_into().map_err(|_| Reject::Short)?);
            let count = usize::from(rest[8]);
            if count > MAX_MIDI_EVENTS || rest.len() != 9 + count * 6 {
                return Err(Reject::Field);
            }
            let mut events = [MidiEvent { delta: 0, len: 0, bytes: [0; 3] }; MAX_MIDI_EVENTS];
            for (i, e) in events.iter_mut().take(count).enumerate() {
                let at = 9 + i * 6;
                let len = rest[at + 2];
                if len == 0 || len > 3 {
                    return Err(Reject::Field);
                }
                *e = MidiEvent {
                    delta: u16::from_le_bytes([rest[at], rest[at + 1]]),
                    len,
                    bytes: [rest[at + 3], rest[at + 4], rest[at + 5]],
                };
            }
            Ok(Packet::Midi { seq, heard, events, count })
        }
        KIND_PING => {
            if rest.len() != 8 {
                return Err(Reject::Field);
            }
            Ok(Packet::Ping { seq, t_sender: u64_at(rest, 0) })
        }
        KIND_PONG => {
            if rest.len() != 16 {
                return Err(Reject::Field);
            }
            Ok(Packet::Pong { seq, t_echo: u64_at(rest, 0), t_receiver: u64_at(rest, 8) })
        }
        _ => Err(Reject::Kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Key {
        Key::derive("t", &[1; 16], &[2; 16])
    }

    #[test]
    fn audio_roundtrips_and_rejects_damage() {
        let k = key();
        let h = AudioHeader { seq: 7, pos: 123456789, heard: -5, frames: 2, channels: 2, codec: Codec::PcmS16 };
        let mut d = Vec::new();
        write_audio(&k, 9, &h, &[1, 2, 3, 4, 5, 6, 7, 8], &mut d);
        match parse(&k, 9, &d).unwrap() {
            Packet::Audio { header, payload } => {
                assert_eq!(header, h);
                assert_eq!(payload, &[1, 2, 3, 4, 5, 6, 7, 8]);
            }
            p => panic!("{p:?}"),
        }
        assert_eq!(parse(&k, 8, &d).unwrap_err(), Reject::Session);
        for i in 0..d.len() {
            let mut bad = d.clone();
            bad[i] ^= 0x10;
            assert!(parse(&k, 9, &bad).is_err(), "byte {i}");
        }
        assert!(parse(&key(), 9, &d[..d.len() - 1]).is_err());
        assert_eq!(parse(&Key::derive("x", &[1; 16], &[2; 16]), 9, &d).unwrap_err(), Reject::Mac);
    }

    #[test]
    fn midi_ping_pong_roundtrip() {
        let k = key();
        let mut d = Vec::new();
        let ev = [MidiEvent { delta: 3, len: 3, bytes: [0x90, 60, 100] }];
        write_midi(&k, 1, 4, 77, &ev, &mut d);
        match parse(&k, 1, &d).unwrap() {
            Packet::Midi { seq, heard, events, count } => {
                assert_eq!((seq, heard, count), (4, 77, 1));
                assert_eq!(events[0], ev[0]);
            }
            p => panic!("{p:?}"),
        }
        write_ping(&k, 1, 2, 99, &mut d);
        assert_eq!(parse(&k, 1, &d).unwrap(), Packet::Ping { seq: 2, t_sender: 99 });
        write_pong(&k, 1, 2, 99, 100, &mut d);
        assert_eq!(parse(&k, 1, &d).unwrap(), Packet::Pong { seq: 2, t_echo: 99, t_receiver: 100 });
    }

    #[test]
    fn bad_field_values_are_refused_even_with_a_good_mac() {
        let k = key();
        let mut d = Vec::new();
        // zero frames
        let h = AudioHeader { seq: 0, pos: 0, heard: 0, frames: 0, channels: 2, codec: Codec::PcmF32 };
        write_audio(&k, 1, &h, &[], &mut d);
        assert_eq!(parse(&k, 1, &d).unwrap_err(), Reject::Field);
        // payload size not matching
        let h = AudioHeader { frames: 2, ..h };
        write_audio(&k, 1, &h, &[0; 15], &mut d);
        assert_eq!(parse(&k, 1, &d).unwrap_err(), Reject::Field);
        // too many channels
        let h = AudioHeader { channels: 9, ..h };
        write_audio(&k, 1, &h, &[0; 72], &mut d);
        assert_eq!(parse(&k, 1, &d).unwrap_err(), Reject::Field);
    }

    #[test]
    fn random_bytes_never_panic() {
        let k = key();
        let mut x = 0x1234_5678_9abc_def0u64;
        let mut d = vec![0u8; 300];
        for n in 0..5000 {
            for b in d.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *b = x as u8;
            }
            if n % 2 == 0 {
                d[0] = MAGIC;
            }
            let len = (x % 301) as usize;
            let _ = parse(&k, 0, &d[..len]);
        }
    }
}
