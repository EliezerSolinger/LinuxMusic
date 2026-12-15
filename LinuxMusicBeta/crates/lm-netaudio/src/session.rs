//! Control connection, handshake and the two ends (docs/streaming-audio.md, section 3 and section 0):
//!
//! - the server side: [`audio_hub`] makes the [`AudioServer`] (accept thread, sender thread, sessions; never touched by
//!   the engine) and the [`ClientDevice`] (what the engine's callback calls: real-time safe and unable to wait);
//! - the client side: [`AudioClient::connect`] and the [`ClientAudio`] that runs in the client's ALSA callback.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use lm_base::ring::{Consumer, Producer, ring};
use lm_base::{Error, Result};
use lm_sys_samplerate::Quality;

use crate::inbound::{BufferMode, Inbound, InboundConfig, Mark, RemoteMidi};
use crate::link::{Clock, TcpSink, TcpSource, UdpSink, UdpSource, spawn_inbound};
use crate::outbound::{
    MidiOut, MidiPush, OutPipe, OutPush, OutSession, OutboundConfig, OutboundCore, Slot, Wake, WakeMode,
    packet_frames_for, pipe, spawn_sender,
};
use crate::packet::{Codec, Key, NO_HEARD};
use crate::playout::{PlayState, Playout, PlayoutConfig};
use crate::stats::{Counters, LatencyMonitor};

pub const VERSION: u8 = 1;
pub const CTL_CHALLENGE: u8 = 0xC0;
pub const CTL_HELLO: u8 = 0xC1;
pub const CTL_ACCEPT: u8 = 0xC2;
pub const CTL_REFUSE: u8 = 0xC3;
pub const CTL_BYE: u8 = 0xC9;
pub const DEFAULT_PORT: u16 = 48080;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Udp,
    Tcp,
}

/// How one direction is coded
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamSpec {
    pub codec: Codec,
    /// Opus only
    pub bitrate: u32,
    pub fec: bool,
    /// Frames per packet (the largest allowed for the codec is used if this is too big)
    pub packet_frames: u16,
}

impl StreamSpec {
    pub fn pcm24(packet_frames: u16) -> Self {
        Self { codec: Codec::PcmS24, bitrate: 0, fec: false, packet_frames }
    }
    pub fn lossless(packet_frames: u16) -> Self {
        Self { codec: Codec::Lossless, bitrate: 0, fec: false, packet_frames }
    }
    pub fn f32(packet_frames: u16) -> Self {
        Self { codec: Codec::PcmF32, bitrate: 0, fec: false, packet_frames }
    }
    pub fn opus(bitrate: u32, packet_frames: u16) -> Self {
        Self { codec: Codec::Opus, bitrate, fec: false, packet_frames }
    }
}

/// What the two ends agree on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub rate: u32,
    pub down_channels: u8,
    pub up_channels: u8,
    pub transport: Transport,
    pub client_udp_port: u16,
    pub client_in_latency: u32,
    pub client_out_latency: u32,
    pub down: StreamSpec,
    pub up: StreamSpec,
}

const PARAMS_LEN: usize = 33;

impl Params {
    fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.rate.to_le_bytes());
        out.push(self.down_channels);
        out.push(self.up_channels);
        out.push(u8::from(self.transport == Transport::Tcp));
        out.extend_from_slice(&self.client_udp_port.to_le_bytes());
        out.extend_from_slice(&self.client_in_latency.to_le_bytes());
        out.extend_from_slice(&self.client_out_latency.to_le_bytes());
        for s in [&self.down, &self.up] {
            out.push(s.codec.code());
            out.extend_from_slice(&s.bitrate.to_le_bytes());
            out.push(u8::from(s.fec));
            out.extend_from_slice(&s.packet_frames.to_le_bytes());
        }
    }

    fn read(b: &[u8]) -> Option<Params> {
        if b.len() != PARAMS_LEN {
            return None;
        }
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let spec = |i: usize| -> Option<StreamSpec> {
            Some(StreamSpec {
                codec: Codec::from_code(b[i])?,
                bitrate: u32_at(i + 1),
                fec: b[i + 5] != 0,
                packet_frames: u16::from_le_bytes([b[i + 6], b[i + 7]]),
            })
        };
        Some(Params {
            rate: u32_at(0),
            down_channels: b[4],
            up_channels: b[5],
            transport: if b[6] != 0 { Transport::Tcp } else { Transport::Udp },
            client_udp_port: u16::from_le_bytes([b[7], b[8]]),
            client_in_latency: u32_at(9),
            client_out_latency: u32_at(13),
            down: spec(17)?,
            up: spec(25)?,
        })
    }
}

fn io_err(e: &std::io::Error) -> Error {
    Error::new("netaudio.io").arg("error", e.to_string())
}

fn write_ctl(s: &mut TcpStream, body: &[u8]) -> Result<()> {
    let mut v = Vec::with_capacity(body.len() + 2);
    v.extend_from_slice(&(body.len() as u16).to_le_bytes());
    v.extend_from_slice(body);
    s.write_all(&v).map_err(|e| io_err(&e))
}

fn read_ctl(s: &mut TcpStream) -> Result<Vec<u8>> {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).map_err(|e| io_err(&e))?;
    let len = usize::from(u16::from_le_bytes(h));
    if len == 0 || len > 1024 {
        return Err(Error::new("netaudio.protocol"));
    }
    let mut v = vec![0u8; len];
    s.read_exact(&mut v).map_err(|e| io_err(&e))?;
    Ok(v)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom")
        && f.read_exact(&mut b).is_ok()
    {
        return b;
    }
    // No random device: a hash of the clock and the address of a local, enough for a nonce that is also covered by
    // the token's proof
    let mut h = blake3::Hasher::new();
    h.update(
        &std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()).to_le_bytes(),
    );
    h.update(&(std::ptr::from_ref(&b) as usize).to_le_bytes());
    let out = h.finalize();
    for (i, x) in b.iter_mut().enumerate() {
        *x = out.as_bytes()[i % 32];
    }
    b
}

fn proof(token: &str, nonce_s: &[u8; 16], nonce_c: &[u8; 16], tail: &[u8]) -> [u8; 32] {
    let k = blake3::derive_key("lm-netaudio v1 auth", token.as_bytes());
    let mut h = blake3::Hasher::new_keyed(&k);
    h.update(nonce_s);
    h.update(nonce_c);
    h.update(tail);
    *h.finalize().as_bytes()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |x, (p, q)| x | (p ^ q)) == 0
}

// ---------------------------------------------------------------------------------------------------------------
// The server

#[derive(Clone, Debug)]
pub struct HubConfig {
    pub rate: u32,
    /// The channels the client's card offers the engine as outputs (what the routing shows: "Placa do cliente")
    pub out_channels: usize,
    /// The channels it offers as inputs
    pub in_channels: usize,
    /// Pairing tokens
    pub tokens: Vec<String>,
    /// The control port (TCP); the default address is the loopback: another machine comes by an SSH tunnel
    pub bind: SocketAddr,
    /// The UDP socket's address; `None`: the control address's IP, a free port
    pub udp_bind: Option<SocketAddr>,
    /// The largest block the engine will ask for
    pub max_block: usize,
    pub ring_ms: u32,
    pub buffer_up: BufferMode,
    pub quality: Quality,
    /// `Poll`: the engine's callback makes no system call for the client (the default)
    pub wake: WakeMode,
    pub max_backlog_ms: u32,
    pub stall_timeout: Duration,
    pub datagram_budget: u32,
    pub reorder_wait: Duration,
}

impl HubConfig {
    pub fn new(rate: u32, out_channels: usize, in_channels: usize, token: &str) -> Self {
        Self {
            rate,
            out_channels,
            in_channels,
            tokens: vec![token.to_owned()],
            bind: SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT)),
            udp_bind: None,
            max_block: 4096,
            ring_ms: 500,
            buffer_up: BufferMode::Fixed(rate / 1000 * 5),
            quality: Quality::Fastest,
            wake: WakeMode::Poll(Duration::from_millis(1)),
            max_backlog_ms: 200,
            stall_timeout: Duration::from_secs(5),
            datagram_budget: 6000,
            reorder_wait: Duration::from_millis(2),
        }
    }
}

struct UpParts {
    ring: Producer<f32>,
    marks: Producer<Mark>,
    midi: Producer<RemoteMidi>,
}

struct Active {
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    tcp: TcpStream,
    inbound: Option<JoinHandle<Inbound>>,
    ctl: Option<JoinHandle<()>>,
    info: SessionInfo,
}

/// Who is connected
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub name: String,
    pub params: Params,
    pub peer: SocketAddr,
}

struct Hub {
    cfg: HubConfig,
    clock: Clock,
    stop: AtomicBool,
    active: Mutex<Option<Active>>,
    /// One session change at a time: an end and a start never interleave (the rings go back before they are lent)
    transition: Mutex<()>,
    up_parts: Mutex<Option<UpParts>>,
    slot: Slot,
    down_pipe_thread: Mutex<Option<JoinHandle<OutPipe>>>,
    sender_stop: Arc<AtomicBool>,
    down_counters: Arc<Counters>,
    up_counters: Arc<Counters>,
    latency: Arc<LatencyMonitor>,
    epoch: Arc<AtomicU32>,
    connected: Arc<AtomicBool>,
    up_target: Arc<AtomicU32>,
    udp: Arc<UdpSocket>,
    udp_port: u16,
    handshakes: AtomicUsize,
    next_id: AtomicU32,
}

impl Hub {
    fn end_current(&self) {
        let _t = self.transition.lock().unwrap_or_else(PoisonError::into_inner);
        self.end_locked();
    }

    fn end_locked(&self) {
        let taken = self.active.lock().unwrap_or_else(PoisonError::into_inner).take();
        let Some(mut a) = taken else { return };
        a.stop.store(true, Ordering::Release);
        let _ = (&a.tcp).write_all(&[1, 0, CTL_BYE]);
        let _ = a.tcp.shutdown(std::net::Shutdown::Both);
        self.connected.store(false, Ordering::Release);
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
        if let Some(h) = a.ctl.take() {
            let _ = h.join();
        }
        if let Some(h) = a.inbound.take()
            && let Ok(core) = h.join()
        {
            let (ring, marks, midi) = core.into_parts();
            *self.up_parts.lock().unwrap_or_else(PoisonError::into_inner) =
                midi.map(|midi| UpParts { ring, marks, midi });
        }
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.latency.set_connected(false);
    }

    #[allow(clippy::too_many_arguments)]
    fn start(
        &self,
        name: String,
        mut tcp: TcpStream,
        peer: SocketAddr,
        token: &str,
        nonce_s: [u8; 16],
        nonce_c: [u8; 16],
        req: Params,
    ) -> Result<()> {
        let refuse = |tcp: &mut TcpStream, key: &str| {
            let mut b = vec![CTL_REFUSE, key.len() as u8];
            b.extend_from_slice(key.as_bytes());
            let _ = write_ctl(tcp, &b);
        };
        let _t = self.transition.lock().unwrap_or_else(PoisonError::into_inner);
        let cfg = &self.cfg;
        if req.rate != cfg.rate {
            refuse(&mut tcp, "netaudio.rate");
            return Err(Error::new("netaudio.rate"));
        }
        let down_ch = usize::from(req.down_channels).min(cfg.out_channels);
        let up_ch = usize::from(req.up_channels).min(cfg.in_channels);
        if down_ch == 0 && up_ch == 0 {
            refuse(&mut tcp, "netaudio.channels");
            return Err(Error::new("netaudio.channels"));
        }
        let fix = |s: StreamSpec, ch: usize| -> std::result::Result<StreamSpec, &'static str> {
            if s.codec == Codec::Opus {
                if !cfg!(feature = "opus") {
                    return Err("netaudio.opus.unavailable");
                }
                if cfg.rate != 48000 {
                    return Err("netaudio.opus.rate");
                }
                if !crate::opuscodec::valid_frame(cfg.rate, usize::from(s.packet_frames)) || ch > 2 {
                    return Err("netaudio.opus.frame");
                }
            }
            let frames = packet_frames_for(s.codec, ch.max(1), usize::from(s.packet_frames).max(1));
            Ok(StreamSpec { packet_frames: frames as u16, ..s })
        };
        let (down, up) = match (fix(req.down, down_ch), fix(req.up, up_ch)) {
            (Ok(d), Ok(u)) => (d, u),
            (Err(k), _) | (_, Err(k)) => {
                refuse(&mut tcp, k);
                return Err(Error::new(k));
            }
        };
        let params = Params { down_channels: down_ch as u8, up_channels: up_ch as u8, down, up, ..req };
        // One seat: a new authenticated connection replaces the old session
        self.end_locked();
        let id = loop {
            let v = self.next_id.fetch_add(1, Ordering::Relaxed) ^ u32::from_le_bytes(random::<4>());
            if v != 0 {
                break v;
            }
        };
        let key = Key::derive(token, &nonce_s, &nonce_c);
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let udp_peer = SocketAddr::new(peer.ip(), params.client_udp_port);
        let reply_tcp = tcp.try_clone().map_err(|e| io_err(&e))?;

        let (source, sink_down, sink_reply): (
            Box<dyn crate::link::Source>,
            Box<dyn crate::outbound::Sink>,
            Box<dyn crate::outbound::Sink>,
        ) = match params.transport {
            Transport::Udp => (
                Box::new(UdpSource { socket: self.udp.clone(), peer: udp_peer }),
                Box::new(UdpSink { socket: self.udp.clone(), peer: udp_peer }),
                Box::new(UdpSink { socket: self.udp.clone(), peer: udp_peer }),
            ),
            Transport::Tcp => {
                let backlog = (cfg.max_backlog_ms as usize * cfg.rate as usize / 1000) * 8 * 4;
                let shared = Arc::new(Mutex::new(TcpSink::new(
                    reply_tcp.try_clone().map_err(|e| io_err(&e))?,
                    backlog,
                    cfg.stall_timeout,
                    ended.clone(),
                )));
                (
                    Box::new(TcpSource::new(tcp.try_clone().map_err(|e| io_err(&e))?)),
                    Box::new(SharedSink(shared.clone())),
                    Box::new(SharedSink(shared)),
                )
            }
        };

        // The uplink's receiver
        if up_ch > 0 {
            let Some(parts) = self.up_parts.lock().unwrap_or_else(PoisonError::into_inner).take() else {
                refuse(&mut tcp, "netaudio.busy");
                return Err(Error::new("netaudio.busy"));
            };
            let icfg = InboundConfig {
                session: id,
                key: key.clone(),
                rate: cfg.rate,
                codec: params.up.codec,
                channels: up_ch,
                stride: cfg.in_channels,
                reorder_wait_ns: cfg.reorder_wait.as_nanos() as u64,
                fec: params.up.fec,
                buffer: cfg.buffer_up,
                packet_frames: usize::from(params.up.packet_frames),
            };
            let inbound = Inbound::new(
                icfg,
                parts.ring,
                parts.marks,
                Some(parts.midi),
                self.up_counters.clone(),
                self.latency.clone(),
                self.up_target.clone(),
            )?;
            let h = spawn_inbound(
                "lm-netaudio-up",
                inbound,
                source,
                sink_reply,
                self.clock,
                stop.clone(),
                ended.clone(),
                cfg.datagram_budget,
            )
            .map_err(|e| io_err(&e))?;
            self.finish_start(id, &params, key, name.clone(), tcp, peer, stop, ended, Some(h), sink_down)?;
        } else {
            self.finish_start(id, &params, key, name, tcp, peer, stop, ended, None, sink_down)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_start(
        &self,
        id: u32,
        params: &Params,
        key: Key,
        name: String,
        mut tcp: TcpStream,
        peer: SocketAddr,
        stop: Arc<AtomicBool>,
        ended: Arc<AtomicBool>,
        inbound: Option<JoinHandle<Inbound>>,
        sink_down: Box<dyn crate::outbound::Sink>,
    ) -> Result<()> {
        let cfg = &self.cfg;
        let down_ch = usize::from(params.down_channels);
        if down_ch > 0 {
            let ocfg = OutboundConfig {
                session: id,
                key,
                rate: cfg.rate,
                codec: params.down.codec,
                channels: down_ch,
                stride: cfg.out_channels,
                packet_frames: usize::from(params.down.packet_frames),
                bitrate: params.down.bitrate as i32,
                fec: params.down.fec,
                ping_every_ns: Some(1_000_000_000),
            };
            let core = OutboundCore::new(ocfg, self.down_counters.clone())?;
            self.latency.set_stream(cfg.rate, u32::from(params.down.packet_frames), core.codec_delay() as u32);
            *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(OutSession { core, sink: sink_down });
        }
        self.latency.set_client(params.client_in_latency, params.client_out_latency);
        self.latency.set_connected(true);
        // A control reader for UDP sessions: the TCP connection's end is the session's end
        let mut ctl = None;
        if params.transport == Transport::Udp {
            let mut reader = tcp.try_clone().map_err(|e| io_err(&e))?;
            let (stop2, ended2) = (stop.clone(), ended.clone());
            let _ = reader.set_read_timeout(Some(Duration::from_millis(200)));
            ctl = Some(
                std::thread::Builder::new()
                    .name("lm-netaudio-ctl".into())
                    .spawn(move || {
                        let mut b = [0u8; 64];
                        while !stop2.load(Ordering::Relaxed) {
                            match reader.read(&mut b) {
                                Ok(0) => break,
                                Ok(_) => {
                                    if b[..2.min(b.len())].contains(&CTL_BYE) {
                                        break;
                                    }
                                }
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                    ) => {}
                                Err(_) => break,
                            }
                        }
                        ended2.store(true, Ordering::Release);
                    })
                    .map_err(|e| io_err(&e))?,
            );
        }
        let mut acc = vec![CTL_ACCEPT];
        acc.extend_from_slice(&id.to_le_bytes());
        acc.extend_from_slice(&self.udp_port.to_le_bytes());
        params.write(&mut acc);
        write_ctl(&mut tcp, &acc)?;
        let _ = tcp.set_read_timeout(None);
        self.connected.store(true, Ordering::Release);
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Active { stop, ended, tcp, inbound, ctl, info: SessionInfo { name, params: *params, peer } });
        Ok(())
    }
}

struct SharedSink(Arc<Mutex<TcpSink>>);

impl crate::outbound::Sink for SharedSink {
    fn send(&mut self, d: &[u8]) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).send(d)
    }
}

fn handshake(hub: &Arc<Hub>, mut s: TcpStream, peer: SocketAddr) -> Result<()> {
    // Some systems hand over the listener's non-blocking mode with the connection
    let _ = s.set_nonblocking(false);
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let nonce_s = random::<16>();
    let mut ch = vec![CTL_CHALLENGE, VERSION];
    ch.extend_from_slice(&nonce_s);
    write_ctl(&mut s, &ch)?;
    let hello = read_ctl(&mut s)?;
    // [CTL_HELLO][version][nonce_c 16][proof 32][name_len][name][params]
    if hello.len() < 3 + 16 + 32 + PARAMS_LEN || hello[0] != CTL_HELLO {
        return Err(Error::new("netaudio.protocol"));
    }
    if hello[1] != VERSION {
        let _ = write_ctl(
            &mut s,
            &[
                CTL_REFUSE, 17, b'n', b'e', b't', b'a', b'u', b'd', b'i', b'o', b'.', b'v', b'e', b'r', b's', b'i',
                b'o', b'n',
            ],
        );
        return Err(Error::new("netaudio.version"));
    }
    let mut nonce_c = [0u8; 16];
    nonce_c.copy_from_slice(&hello[2..18]);
    let their = &hello[18..50];
    let name_len = usize::from(hello[50]);
    if hello.len() != 51 + name_len + PARAMS_LEN {
        return Err(Error::new("netaudio.protocol"));
    }
    let tail = &hello[50..];
    let name = String::from_utf8_lossy(&hello[51..51 + name_len]).into_owned();
    let Some(params) = Params::read(&hello[51 + name_len..]) else { return Err(Error::new("netaudio.protocol")) };
    let mut matched = None;
    for t in &hub.cfg.tokens {
        if ct_eq(&proof(t, &nonce_s, &nonce_c, tail), their) {
            matched = Some(t.clone());
        }
    }
    let Some(token) = matched else {
        let mut b = vec![CTL_REFUSE, 12];
        b.extend_from_slice(b"netaudio.aut");
        let _ = write_ctl(&mut s, &b);
        return Err(Error::new("netaudio.auth"));
    };
    hub.start(name, s, peer, &token, nonce_s, nonce_c, params)
}

/// The non-real-time handle of the server's audio
pub struct AudioServer {
    hub: Arc<Hub>,
    accept: Option<JoinHandle<()>>,
    local: SocketAddr,
}

impl std::fmt::Debug for AudioServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioServer").field("local", &self.local).finish()
    }
}

impl AudioServer {
    /// The control port's address (the real port when 0 was asked)
    pub fn local_addr(&self) -> SocketAddr {
        self.local
    }
    pub fn udp_port(&self) -> u16 {
        self.hub.udp_port
    }
    pub fn session(&self) -> Option<SessionInfo> {
        self.hub.active.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|a| a.info.clone())
    }
    pub fn latency(&self) -> Arc<LatencyMonitor> {
        self.hub.latency.clone()
    }
    /// What the downlink sender counted
    pub fn down_counters(&self) -> Arc<Counters> {
        self.hub.down_counters.clone()
    }
    /// What the uplink receiver counted
    pub fn up_counters(&self) -> Arc<Counters> {
        self.hub.up_counters.clone()
    }
    /// Drops the current client
    pub fn disconnect(&self) {
        self.hub.end_current();
    }
}

impl Drop for AudioServer {
    fn drop(&mut self) {
        self.hub.stop.store(true, Ordering::Release);
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
        self.hub.end_current();
        self.hub.sender_stop.store(true, Ordering::Release);
        if let Some(h) = self.hub.down_pipe_thread.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = h.join();
        }
    }
}

/// What the engine reads each block from the client's inputs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputBlock {
    pub connected: bool,
    /// Frames between what the musician heard and this block, measured for this block
    pub lag_frames: Option<i64>,
    /// The same, smoothed over about a second: what a recorder should use
    pub lag_smooth: Option<i64>,
    /// The block holds silence, a fade or concealed frames
    pub damaged: bool,
}

/// The client's card as seen by the engine: real-time safe, never blocks (docs section 0)
pub struct ClientDevice {
    push: OutPush,
    playout: Playout,
    midi: Consumer<RemoteMidi>,
    connected: Arc<AtomicBool>,
    latency: Arc<LatencyMonitor>,
    lag_ema: f64,
    lag_known: bool,
    out_channels: usize,
    in_channels: usize,
}

impl std::fmt::Debug for ClientDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientDevice").finish()
    }
}

impl ClientDevice {
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
    pub fn midi(&mut self) -> &mut Consumer<RemoteMidi> {
        &mut self.midi
    }
    /// The downlink position of the next block `end_block` sends (the server's own device frame counter for the
    /// client): what `heard` refers to
    pub fn position(&self) -> u64 {
        self.push.position()
    }
    pub fn latency(&self) -> Arc<LatencyMonitor> {
        self.latency.clone()
    }

    /// One engine block, in one call: `outputs` are the channels routed to the client (master, a cue bus, a track, the
    /// preview), `inputs` are filled from the client's inputs. Neither allocates, locks nor waits; with no client it
    /// is a flag check and silence in `inputs`
    pub fn block(
        &mut self,
        frames: usize,
        outputs: Option<&[&[f32]]>,
        inputs: Option<&mut [&mut [f32]]>,
    ) -> InputBlock {
        let r = match inputs {
            Some(ins) => self.begin_block(frames, ins),
            None => InputBlock { connected: self.is_connected(), lag_frames: None, lag_smooth: None, damaged: false },
        };
        self.end_block(frames, outputs.unwrap_or(&[]));
        r
    }

    /// First half of a block, before the engine renders: fills `inputs` from the client. `lag_*` is measured against
    /// the position of the block being rendered (the next one `end_block` sends)
    pub fn begin_block(&mut self, frames: usize, inputs: &mut [&mut [f32]]) -> InputBlock {
        if !self.connected.load(Ordering::Acquire) {
            for c in inputs {
                c[..frames].fill(0.0);
            }
            self.lag_known = false;
            return InputBlock { connected: false, lag_frames: None, lag_smooth: None, damaged: true };
        }
        let start = self.push.position() as i64;
        self.latency.set_engine_block(frames as u32);
        let info = self.playout.pull(inputs, frames);
        let lag = match (info.heard, info.state) {
            (Some(h), PlayState::Playing) => Some(start - h),
            _ => None,
        };
        let mut smooth = None;
        if let Some(l) = lag {
            if self.lag_known {
                let a = (frames as f64 / f64::from(self.latency.rate.load(Ordering::Relaxed)).max(1.0)).min(1.0);
                self.lag_ema += (l as f64 - self.lag_ema) * a;
            } else {
                self.lag_ema = l as f64;
                self.lag_known = true;
            }
            smooth = Some(self.lag_ema.round() as i64);
            self.latency.set_lag(self.lag_ema.round() as i64);
        }
        InputBlock { connected: true, lag_frames: lag, lag_smooth: smooth, damaged: info.damaged }
    }

    /// Second half, after the engine rendered: sends `outputs` (channels routed to the client) to the client.
    /// Never blocks: a client that cannot keep up loses frames on its side of the ring
    pub fn end_block(&mut self, frames: usize, outputs: &[&[f32]]) {
        if self.connected.load(Ordering::Acquire) {
            self.push.push(outputs, frames, NO_HEARD);
        }
    }
}

/// Makes the server's audio: the [`AudioServer`] to keep, and the [`ClientDevice`] for the engine
pub fn audio_hub(cfg: HubConfig) -> Result<(AudioServer, ClientDevice)> {
    if cfg.out_channels == 0 || cfg.in_channels == 0 || cfg.out_channels > 8 || cfg.in_channels > 8 {
        return Err(Error::new("netaudio.channels"));
    }
    let listener = TcpListener::bind(cfg.bind).map_err(|e| io_err(&e))?;
    listener.set_nonblocking(true).map_err(|e| io_err(&e))?;
    let local = listener.local_addr().map_err(|e| io_err(&e))?;
    let udp_addr = cfg.udp_bind.unwrap_or_else(|| SocketAddr::new(local.ip(), 0));
    let udp = UdpSocket::bind(udp_addr).map_err(|e| io_err(&e))?;
    let _ = udp.set_read_timeout(Some(crate::link::RECV_TIMEOUT));
    let _ = udp.set_write_timeout(Some(Duration::from_millis(1)));
    let udp_port = udp.local_addr().map_err(|e| io_err(&e))?.port();

    let clock = Clock::new();
    let down_counters = Arc::new(Counters::default());
    let up_counters = Arc::new(Counters::default());
    let latency = Arc::new(LatencyMonitor::default());
    latency.rate.store(cfg.rate, Ordering::Relaxed);
    let ring_frames = (cfg.rate as usize * cfg.ring_ms as usize / 1000).max(cfg.max_block * 2);
    let wake = Wake::new(cfg.wake);
    let (push, _midi_out, down_pipe) = pipe(cfg.out_channels, ring_frames, wake.clone(), down_counters.clone(), 64);
    let slot: Slot = Arc::new(Mutex::new(None));
    let sender_stop = Arc::new(AtomicBool::new(false));
    let sender = spawn_sender("lm-netaudio-down", down_pipe, slot.clone(), wake, sender_stop.clone(), clock)
        .map_err(|e| io_err(&e))?;

    let (up_ring_p, up_ring_c) = ring::<f32>(ring_frames * cfg.in_channels);
    let (up_marks_p, up_marks_c) = ring::<Mark>(8192);
    let (up_midi_p, up_midi_c) = ring::<RemoteMidi>(1024);
    let epoch = Arc::new(AtomicU32::new(0));
    let up_target = Arc::new(AtomicU32::new(cfg.buffer_up.initial()));
    let playout = Playout::new(
        PlayoutConfig {
            rate: cfg.rate,
            channels: cfg.in_channels,
            max_block: cfg.max_block,
            quality: cfg.quality,
            target: up_target.clone(),
            overrun: cfg.rate / 20,
            auto_max: match cfg.buffer_up {
                BufferMode::Auto { max, .. } => Some(max),
                BufferMode::Fixed(_) => None,
            },
        },
        up_ring_c,
        up_marks_c,
        up_counters.clone(),
        latency.clone(),
        epoch.clone(),
    )?;
    let connected = Arc::new(AtomicBool::new(false));
    let hub = Arc::new(Hub {
        clock,
        stop: AtomicBool::new(false),
        active: Mutex::new(None),
        transition: Mutex::new(()),
        up_parts: Mutex::new(Some(UpParts { ring: up_ring_p, marks: up_marks_p, midi: up_midi_p })),
        slot,
        down_pipe_thread: Mutex::new(Some(sender)),
        sender_stop,
        down_counters,
        up_counters,
        latency: latency.clone(),
        epoch,
        connected: connected.clone(),
        up_target,
        udp: Arc::new(udp),
        udp_port,
        handshakes: AtomicUsize::new(0),
        next_id: AtomicU32::new(1),
        cfg: cfg.clone(),
    });
    let h2 = hub.clone();
    let accept = std::thread::Builder::new()
        .name("lm-netaudio-accept".into())
        .spawn(move || {
            while !h2.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((s, peer)) => {
                        if h2.handshakes.fetch_add(1, Ordering::AcqRel) >= 4 {
                            h2.handshakes.fetch_sub(1, Ordering::AcqRel);
                            continue;
                        }
                        let h3 = h2.clone();
                        let _ = std::thread::Builder::new().name("lm-netaudio-hello".into()).spawn(move || {
                            let _ = handshake(&h3, s, peer);
                            h3.handshakes.fetch_sub(1, Ordering::AcqRel);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        let ended = h2
                            .active
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .as_ref()
                            .is_some_and(|a| a.ended.load(Ordering::Acquire));
                        if ended {
                            h2.end_current();
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        })
        .map_err(|e| io_err(&e))?;
    let _ = (&AtomicU64::new(0), &AtomicI64::new(0));
    Ok((
        AudioServer { hub, accept: Some(accept), local },
        ClientDevice {
            push,
            playout,
            midi: up_midi_c,
            connected,
            latency,
            lag_ema: 0.0,
            lag_known: false,
            out_channels: cfg.out_channels,
            in_channels: cfg.in_channels,
        },
    ))
}

// ---------------------------------------------------------------------------------------------------------------
// The client

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub server: SocketAddr,
    pub token: String,
    pub name: String,
    pub rate: u32,
    /// The client card's capture and playback channels the program uses
    pub in_channels: usize,
    pub out_channels: usize,
    pub transport: Transport,
    pub down: StreamSpec,
    pub up: StreamSpec,
    pub buffer: BufferMode,
    /// Latency the client's card reports (frames), for the `heard` stamp
    pub in_latency: u32,
    pub out_latency: u32,
    pub max_block: usize,
    pub quality: Quality,
    pub timeout: Duration,
    pub wake: WakeMode,
}

/// The kind of network between the two machines: the defaults that go with it (docs/streaming-audio.md, section 5)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    /// Wired LAN: UDP, 24-bit PCM, a small buffer
    Lan,
    /// Wi-Fi: UDP, lossless compression (about half the bytes of PCM, bit for bit), a larger buffer
    Wifi,
    /// The internet, through an SSH tunnel: TCP and Opus when it is built in (lossless otherwise), a large buffer
    Internet,
}

impl Network {
    /// Transport, codec (both directions) and jitter buffer in milliseconds, for a secondary use of the client's card
    /// (listening, cue, an occasional input); `live` takes the smaller buffers of playing through the server
    pub fn defaults(self, live: bool) -> (Transport, StreamSpec, u32) {
        match (self, live) {
            (Network::Lan, false) => (Transport::Udp, StreamSpec::pcm24(64), 5),
            (Network::Lan, true) => (Transport::Udp, StreamSpec::pcm24(64), 3),
            (Network::Wifi, false) => (Transport::Udp, StreamSpec::lossless(128), 20),
            (Network::Wifi, true) => (Transport::Udp, StreamSpec::lossless(64), 12),
            (Network::Internet, live) => {
                let spec =
                    if cfg!(feature = "opus") { StreamSpec::opus(128_000, 240) } else { StreamSpec::lossless(240) };
                (Transport::Tcp, spec, if live { 40 } else { 60 })
            }
        }
    }
}

impl ClientConfig {
    /// The defaults of a network (`live`: playing through the server, not a secondary use)
    pub fn for_network(server: SocketAddr, token: &str, rate: u32, network: Network, live: bool) -> Self {
        let (transport, spec, ms) = network.defaults(live);
        let mut c = Self::new(server, token, rate);
        c.transport = transport;
        c.down = spec;
        c.up = spec;
        c.buffer = BufferMode::Fixed(rate / 1000 * ms);
        c
    }

    pub fn new(server: SocketAddr, token: &str, rate: u32) -> Self {
        Self {
            server,
            token: token.to_owned(),
            name: "client".into(),
            rate,
            in_channels: 2,
            out_channels: 2,
            transport: Transport::Udp,
            down: StreamSpec::pcm24(64),
            up: StreamSpec::pcm24(64),
            buffer: BufferMode::Fixed(rate / 1000 * 5),
            in_latency: 0,
            out_latency: 0,
            max_block: 4096,
            quality: Quality::Fastest,
            timeout: Duration::from_secs(5),
            wake: WakeMode::Unpark,
        }
    }
}

/// Shared between the client's callback and its MIDI sender
#[derive(Debug, Default)]
struct ClientShared {
    block_host_ns: AtomicU64,
    block_heard: AtomicI64,
}

/// Sends MIDI from the client to the server, stamped with what the musician heard
pub struct MidiSender {
    push: MidiPush,
    shared: Arc<ClientShared>,
    rate: u32,
}

impl std::fmt::Debug for MidiSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MidiSender")
    }
}

impl MidiSender {
    /// `event_host_ns`: the event's time on the same clock as the card's blocks (`DeviceBlock::host_time`)
    pub fn send(&mut self, bytes: &[u8], event_host_ns: u64) -> bool {
        if bytes.is_empty() || bytes.len() > 3 {
            return false;
        }
        let block_ns = self.shared.block_host_ns.load(Ordering::Relaxed);
        let base = self.shared.block_heard.load(Ordering::Relaxed);
        let dt = event_host_ns as i128 - block_ns as i128;
        let heard = if base == NO_HEARD {
            NO_HEARD
        } else {
            base.saturating_add((dt * i128::from(self.rate) / 1_000_000_000) as i64)
        };
        let mut b = [0u8; 3];
        b[..bytes.len()].copy_from_slice(bytes);
        self.push.push(MidiOut { bytes: b, len: bytes.len() as u8, heard })
    }
}

/// Runs in the client's audio callback: capture to the uplink, playout from the downlink
pub struct ClientAudio {
    playout: Playout,
    push: OutPush,
    shared: Arc<ClientShared>,
    in_lat: i64,
    out_lat: i64,
}

impl std::fmt::Debug for ClientAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientAudio").finish()
    }
}

impl ClientAudio {
    /// One block of the client's card. Real-time safe
    pub fn process_block(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        host_ns: u64,
    ) -> crate::playout::PullInfo {
        let info = self.playout.pull(outputs, frames);
        let heard = match info.position {
            Some(p) if info.state == PlayState::Playing => p as i64 - self.in_lat - self.out_lat,
            _ => NO_HEARD,
        };
        self.shared.block_host_ns.store(host_ns, Ordering::Relaxed);
        self.shared.block_heard.store(heard, Ordering::Relaxed);
        self.push.push(inputs, frames, heard);
        info
    }
}

impl lm_io::DeviceCallback for ClientAudio {
    fn process(&mut self, block: lm_render::DeviceBlock<'_, '_>) {
        let frames = block.frames;
        self.process_block(block.inputs, block.outputs, frames, block.host_time.0);
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

/// What a handshake gives
struct Handshake {
    tcp: TcpStream,
    udp: Option<Arc<UdpSocket>>,
    session: u32,
    server_udp: u16,
    params: Params,
    key: Key,
}

fn client_handshake(cfg: &ClientConfig) -> Result<Handshake> {
    let mut tcp = TcpStream::connect_timeout(&cfg.server, cfg.timeout).map_err(|e| io_err(&e))?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(cfg.timeout));
    let _ = tcp.set_write_timeout(Some(cfg.timeout));
    let ch = read_ctl(&mut tcp)?;
    if ch.len() != 18 || ch[0] != CTL_CHALLENGE {
        return Err(Error::new("netaudio.protocol"));
    }
    if ch[1] != VERSION {
        return Err(Error::new("netaudio.version"));
    }
    let mut nonce_s = [0u8; 16];
    nonce_s.copy_from_slice(&ch[2..18]);
    let nonce_c = random::<16>();
    let udp = if cfg.transport == Transport::Udp {
        let bind = if cfg.server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
        let u = UdpSocket::bind(bind).map_err(|e| io_err(&e))?;
        let _ = u.set_read_timeout(Some(crate::link::RECV_TIMEOUT));
        let _ = u.set_write_timeout(Some(Duration::from_millis(1)));
        Some(Arc::new(u))
    } else {
        None
    };
    let req = Params {
        rate: cfg.rate,
        down_channels: cfg.out_channels as u8,
        up_channels: cfg.in_channels as u8,
        transport: cfg.transport,
        client_udp_port: udp.as_ref().and_then(|u| u.local_addr().ok()).map_or(0, |a| a.port()),
        client_in_latency: cfg.in_latency,
        client_out_latency: cfg.out_latency,
        down: cfg.down,
        up: cfg.up,
    };
    let mut tail = vec![cfg.name.len().min(60) as u8];
    tail.extend_from_slice(&cfg.name.as_bytes()[..cfg.name.len().min(60)]);
    req.write(&mut tail);
    let mut hello = vec![CTL_HELLO, VERSION];
    hello.extend_from_slice(&nonce_c);
    hello.extend_from_slice(&proof(&cfg.token, &nonce_s, &nonce_c, &tail));
    hello.extend_from_slice(&tail);
    write_ctl(&mut tcp, &hello)?;
    let reply = read_ctl(&mut tcp)?;
    match reply[0] {
        CTL_ACCEPT if reply.len() == 1 + 4 + 2 + PARAMS_LEN => {}
        CTL_REFUSE if reply.len() >= 2 => {
            let k = String::from_utf8_lossy(&reply[2..]).into_owned();
            return Err(Error::new("netaudio.refused").arg("reason", k));
        }
        _ => return Err(Error::new("netaudio.protocol")),
    }
    let session = u32::from_le_bytes([reply[1], reply[2], reply[3], reply[4]]);
    let server_udp = u16::from_le_bytes([reply[5], reply[6]]);
    let params = Params::read(&reply[7..]).ok_or_else(|| Error::new("netaudio.protocol"))?;
    let key = Key::derive(&cfg.token, &nonce_s, &nonce_c);
    let _ = tcp.set_read_timeout(None);
    Ok(Handshake { tcp, udp, session, server_udp, params, key })
}

/// Does the handshake and returns the connection with no audio thread behind it: a client that is connected and never
/// reads or sends (for the tests of the server's isolation). Dropping it closes the connection
pub fn connect_and_stall(cfg: &ClientConfig) -> Result<TcpStream> {
    Ok(client_handshake(cfg)?.tcp)
}

/// The client's connection to the server's audio
pub struct AudioClient {
    audio: Option<ClientAudio>,
    midi: Option<MidiSender>,
    params: Params,
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    tcp: TcpStream,
    threads: Vec<JoinHandle<()>>,
    inbound: Option<JoinHandle<Inbound>>,
    sender: Option<JoinHandle<OutPipe>>,
    sender_stop: Arc<AtomicBool>,
    down_counters: Arc<Counters>,
    up_counters: Arc<Counters>,
    latency: Arc<LatencyMonitor>,
}

impl std::fmt::Debug for AudioClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioClient").field("params", &self.params).finish()
    }
}

impl AudioClient {
    pub fn connect(cfg: ClientConfig) -> Result<AudioClient> {
        let Handshake { tcp, udp, session, server_udp, params, key } = client_handshake(&cfg)?;
        let clock = Clock::new();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let down_counters = Arc::new(Counters::default());
        let up_counters = Arc::new(Counters::default());
        let latency = Arc::new(LatencyMonitor::default());
        latency.rate.store(cfg.rate, Ordering::Relaxed);
        latency.set_client(cfg.in_latency, cfg.out_latency);
        let server_udp_addr = SocketAddr::new(cfg.server.ip(), server_udp);
        let (source, sink_up, sink_reply): (
            Box<dyn crate::link::Source>,
            Box<dyn crate::outbound::Sink>,
            Box<dyn crate::outbound::Sink>,
        ) = match &udp {
            Some(u) => (
                Box::new(UdpSource { socket: u.clone(), peer: server_udp_addr }),
                Box::new(UdpSink { socket: u.clone(), peer: server_udp_addr }),
                Box::new(UdpSink { socket: u.clone(), peer: server_udp_addr }),
            ),
            None => {
                let backlog = 64 * 1024;
                let shared = Arc::new(Mutex::new(TcpSink::new(
                    tcp.try_clone().map_err(|e| io_err(&e))?,
                    backlog,
                    Duration::from_secs(5),
                    ended.clone(),
                )));
                (
                    Box::new(TcpSource::new(tcp.try_clone().map_err(|e| io_err(&e))?)),
                    Box::new(SharedSink(shared.clone())),
                    Box::new(SharedSink(shared)),
                )
            }
        };

        let down_ch = usize::from(params.down_channels);
        let up_ch = usize::from(params.up_channels);
        let ring_frames = (cfg.rate as usize / 2).max(cfg.max_block * 2);
        // Downlink: receiver thread + playout in the callback
        let (ring_p, ring_c) = ring::<f32>(ring_frames * down_ch.max(1));
        let (marks_p, marks_c) = ring::<Mark>(8192);
        let target = Arc::new(AtomicU32::new(cfg.buffer.initial()));
        let epoch = Arc::new(AtomicU32::new(0));
        let icfg = InboundConfig {
            session,
            key: key.clone(),
            rate: cfg.rate,
            codec: params.down.codec,
            channels: down_ch.max(1),
            stride: down_ch.max(1),
            reorder_wait_ns: 2_000_000,
            fec: params.down.fec,
            buffer: cfg.buffer,
            packet_frames: usize::from(params.down.packet_frames),
        };
        let inbound =
            Inbound::new(icfg, ring_p, marks_p, None, down_counters.clone(), latency.clone(), target.clone())?;
        let playout = Playout::new(
            PlayoutConfig {
                rate: cfg.rate,
                channels: down_ch.max(1),
                max_block: cfg.max_block,
                quality: cfg.quality,
                target,
                overrun: cfg.rate / 20,
                auto_max: match cfg.buffer {
                    BufferMode::Auto { max, .. } => Some(max),
                    BufferMode::Fixed(_) => None,
                },
            },
            ring_c,
            marks_c,
            down_counters.clone(),
            latency.clone(),
            epoch,
        )?;
        let inbound_h = spawn_inbound(
            "lm-netaudio-down-rx",
            inbound,
            source,
            sink_reply,
            clock,
            stop.clone(),
            ended.clone(),
            20_000,
        )
        .map_err(|e| io_err(&e))?;

        // Uplink: the callback pushes, a thread sends
        let wake = Wake::new(cfg.wake);
        let up_frames = usize::from(params.up.packet_frames).max(1);
        let (push, midi_push, up_pipe) = pipe(up_ch.max(1), ring_frames, wake.clone(), up_counters.clone(), up_frames);
        let slot: Slot = Arc::new(Mutex::new(None));
        if up_ch > 0 {
            let ocfg = OutboundConfig {
                session,
                key,
                rate: cfg.rate,
                codec: params.up.codec,
                channels: up_ch,
                stride: up_ch,
                packet_frames: up_frames,
                bitrate: params.up.bitrate as i32,
                fec: params.up.fec,
                ping_every_ns: Some(1_000_000_000),
            };
            let core = OutboundCore::new(ocfg, up_counters.clone())?;
            latency.set_stream(cfg.rate, u32::from(params.down.packet_frames), 0);
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(OutSession { core, sink: sink_up });
        }
        let sender_stop = Arc::new(AtomicBool::new(false));
        let sender = spawn_sender("lm-netaudio-up-tx", up_pipe, slot, wake, sender_stop.clone(), clock)
            .map_err(|e| io_err(&e))?;
        latency.set_connected(true);

        let mut threads = Vec::new();
        if params.transport == Transport::Udp {
            let mut reader = tcp.try_clone().map_err(|e| io_err(&e))?;
            let _ = reader.set_read_timeout(Some(Duration::from_millis(200)));
            let (stop2, ended2) = (stop.clone(), ended.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("lm-netaudio-ctl".into())
                    .spawn(move || {
                        let mut b = [0u8; 64];
                        while !stop2.load(Ordering::Relaxed) {
                            match reader.read(&mut b) {
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                    ) => {}
                                // The server closed, said goodbye or the connection broke
                                _ => break,
                            }
                        }
                        ended2.store(true, Ordering::Release);
                    })
                    .map_err(|e| io_err(&e))?,
            );
        }
        let shared = Arc::new(ClientShared::default());
        shared.block_heard.store(NO_HEARD, Ordering::Relaxed);
        Ok(AudioClient {
            audio: Some(ClientAudio {
                playout,
                push,
                shared: shared.clone(),
                in_lat: i64::from(cfg.in_latency),
                out_lat: i64::from(cfg.out_latency),
            }),
            midi: Some(MidiSender { push: midi_push, shared, rate: cfg.rate }),
            params,
            stop,
            ended,
            tcp,
            threads,
            inbound: Some(inbound_h),
            sender: Some(sender),
            sender_stop,
            down_counters,
            up_counters,
            latency,
        })
    }

    /// The callback half, to give to the client's device. Once
    pub fn take_audio(&mut self) -> Option<ClientAudio> {
        self.audio.take()
    }
    pub fn take_midi(&mut self) -> Option<MidiSender> {
        self.midi.take()
    }
    pub fn params(&self) -> Params {
        self.params
    }
    /// False once the server went away or closed the session
    pub fn is_connected(&self) -> bool {
        !self.ended.load(Ordering::Acquire)
    }
    pub fn latency(&self) -> Arc<LatencyMonitor> {
        self.latency.clone()
    }
    pub fn down_counters(&self) -> Arc<Counters> {
        self.down_counters.clone()
    }
    pub fn up_counters(&self) -> Arc<Counters> {
        self.up_counters.clone()
    }
}

impl Drop for AudioClient {
    fn drop(&mut self) {
        let _ = write_ctl(&mut self.tcp, &[CTL_BYE]);
        self.stop.store(true, Ordering::Release);
        self.sender_stop.store(true, Ordering::Release);
        let _ = self.tcp.shutdown(std::net::Shutdown::Both);
        if let Some(h) = self.inbound.take() {
            let _ = h.join();
        }
        if let Some(h) = self.sender.take() {
            let _ = h.join();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        self.latency.set_connected(false);
    }
}

/// Resolves `host:port` for a client configuration
pub fn resolve(addr: &str) -> Result<SocketAddr> {
    addr.to_socket_addrs().map_err(|e| io_err(&e))?.next().ok_or_else(|| Error::new("netaudio.resolve"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_network_has_its_defaults() {
        let (t, s, ms) = Network::Lan.defaults(false);
        assert_eq!((t, s.codec, ms), (Transport::Udp, Codec::PcmS24, 5));
        let (t, s, ms) = Network::Wifi.defaults(false);
        assert_eq!((t, s.codec, ms), (Transport::Udp, Codec::Lossless, 20));
        let (t, s, _) = Network::Internet.defaults(false);
        assert_eq!(t, Transport::Tcp);
        assert_eq!(s.codec, if cfg!(feature = "opus") { Codec::Opus } else { Codec::Lossless });
        // Live play takes less buffer on every network
        for n in [Network::Lan, Network::Wifi, Network::Internet] {
            assert!(n.defaults(true).2 < n.defaults(false).2, "{n:?}");
        }
    }

    #[test]
    fn params_survive_the_wire() {
        let p = Params {
            rate: 48000,
            down_channels: 2,
            up_channels: 1,
            transport: Transport::Tcp,
            client_udp_port: 4242,
            client_in_latency: 96,
            client_out_latency: 128,
            down: StreamSpec::lossless(128),
            up: StreamSpec::opus(96_000, 240),
        };
        let mut b = Vec::new();
        p.write(&mut b);
        assert_eq!(Params::read(&b), Some(p));
        assert_eq!(Params::read(&b[..b.len() - 1]), None);
    }
}
