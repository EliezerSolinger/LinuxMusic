//! The transports (docs/streaming-audio.md, sections 2 and 3): UDP datagrams, or the control TCP connection carrying
//! the same datagrams framed with a `u16` length (through an SSH tunnel). Sources and sinks never block for long:
//! reads time out, writes time out or drop, and a stalled TCP backlog drops whole datagrams and ends the session.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::inbound::Inbound;
use crate::outbound::Sink;
use crate::packet::MAGIC;

/// Monotonic nanoseconds since the clock was made
#[derive(Clone, Copy, Debug)]
pub struct Clock(Instant);

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock {
    pub fn new() -> Self {
        Self(Instant::now())
    }
    pub fn now_ns(&self) -> u64 {
        self.0.elapsed().as_nanos() as u64
    }
}

#[derive(Debug)]
pub enum Recv {
    Data(usize),
    Timeout,
    Closed,
}

pub trait Source: Send {
    /// One datagram into `buf`, waiting at most a few milliseconds
    fn recv(&mut self, buf: &mut [u8]) -> Recv;
}

/// How long a receive may wait: the thread wakes this often to let a hole age out and to see `stop`
pub const RECV_TIMEOUT: Duration = Duration::from_millis(2);

#[derive(Debug)]
pub struct UdpSink {
    pub socket: Arc<UdpSocket>,
    pub peer: SocketAddr,
}

impl Sink for UdpSink {
    fn send(&mut self, d: &[u8]) -> bool {
        self.socket.send_to(d, self.peer).is_ok()
    }
}

#[derive(Debug)]
pub struct UdpSource {
    pub socket: Arc<UdpSocket>,
    pub peer: SocketAddr,
}

impl Source for UdpSource {
    fn recv(&mut self, buf: &mut [u8]) -> Recv {
        match self.socket.recv_from(buf) {
            Ok((n, from)) if from == self.peer => Recv::Data(n),
            Ok(_) => Recv::Timeout,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                Recv::Timeout
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Recv::Timeout,
            // An ICMP "port unreachable" from the peer shows as an error on a UDP socket: not the end of the session
            Err(_) => Recv::Timeout,
        }
    }
}

/// Writes datagrams to TCP, `u16` length first. A datagram that does not fit the backlog is dropped, whole
#[derive(Debug)]
pub struct TcpSink {
    stream: TcpStream,
    pending: Vec<u8>,
    off: usize,
    max_backlog: usize,
    stall_since: Option<Instant>,
    stall_timeout: Duration,
    dead: Arc<AtomicBool>,
}

impl TcpSink {
    pub fn new(stream: TcpStream, max_backlog: usize, stall_timeout: Duration, dead: Arc<AtomicBool>) -> Self {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(1)));
        Self {
            stream,
            pending: Vec::with_capacity(max_backlog + 2048),
            off: 0,
            max_backlog,
            stall_since: None,
            stall_timeout,
            dead,
        }
    }

    fn flush(&mut self) {
        while self.off < self.pending.len() {
            match self.stream.write(&self.pending[self.off..]) {
                Ok(0) => {
                    self.dead.store(true, Ordering::Release);
                    return;
                }
                Ok(n) => {
                    self.off += n;
                    self.stall_since = None;
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    let since = *self.stall_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= self.stall_timeout {
                        self.dead.store(true, Ordering::Release);
                    }
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => {
                    self.dead.store(true, Ordering::Release);
                    return;
                }
            }
        }
        if self.off == self.pending.len() {
            self.pending.clear();
            self.off = 0;
        } else if self.off >= 4096 {
            // The backlog is bounded: the written prefix does not stay
            self.pending.drain(..self.off);
            self.off = 0;
        }
    }
}

impl Sink for TcpSink {
    fn send(&mut self, d: &[u8]) -> bool {
        self.flush();
        if self.pending.len() - self.off > self.max_backlog || d.len() > usize::from(u16::MAX) {
            return false;
        }
        self.pending.extend_from_slice(&(d.len() as u16).to_le_bytes());
        self.pending.extend_from_slice(d);
        self.flush();
        true
    }
}

/// Reads framed datagrams from TCP; a frame that is not a data datagram is a control message (`0xC9`: goodbye)
#[derive(Debug)]
pub struct TcpSource {
    stream: TcpStream,
    buf: Vec<u8>,
    have: usize,
}

impl TcpSource {
    pub fn new(stream: TcpStream) -> Self {
        let _ = stream.set_read_timeout(Some(RECV_TIMEOUT));
        Self { stream, buf: vec![0; 4096], have: 0 }
    }
}

impl Source for TcpSource {
    fn recv(&mut self, out: &mut [u8]) -> Recv {
        loop {
            if self.have >= 2 {
                let len = usize::from(u16::from_le_bytes([self.buf[0], self.buf[1]]));
                if len == 0 || len > 2048 {
                    return Recv::Closed;
                }
                if self.have >= 2 + len {
                    let n = len.min(out.len());
                    out[..n].copy_from_slice(&self.buf[2..2 + n]);
                    let first = self.buf[2];
                    self.buf.copy_within(2 + len..self.have, 0);
                    self.have -= 2 + len;
                    if first == MAGIC {
                        return Recv::Data(n);
                    }
                    if first == crate::session::CTL_BYE {
                        return Recv::Closed;
                    }
                    continue;
                }
            }
            match self.stream.read(&mut self.buf[self.have..]) {
                Ok(0) => return Recv::Closed,
                Ok(n) => self.have += n,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    return Recv::Timeout;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Recv::Closed,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// The receiving thread: normal priority, bounded work (a datagram budget per second, a pause when it is exceeded)
pub fn spawn_inbound(
    name: &str,
    mut core: Inbound,
    mut source: Box<dyn Source>,
    mut reply: Box<dyn Sink>,
    clock: Clock,
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    budget_per_second: u32,
) -> std::io::Result<JoinHandle<Inbound>> {
    std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        let mut buf = vec![0u8; 2048];
        let mut window_start = clock.now_ns();
        let mut in_window = 0u32;
        let per_window = (budget_per_second / 10).max(1);
        while !stop.load(Ordering::Relaxed) {
            let now = clock.now_ns();
            if now.saturating_sub(window_start) >= 100_000_000 {
                window_start = now;
                in_window = 0;
            }
            match source.recv(&mut buf) {
                Recv::Data(n) => {
                    in_window += 1;
                    if in_window > per_window {
                        // A flood: not looked at, and the thread rests so the flood costs it little
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    core.feed(&buf[..n], clock.now_ns(), &mut |d| {
                        let _ = reply.send(d);
                    });
                }
                Recv::Timeout => core.tick(clock.now_ns()),
                Recv::Closed => break,
            }
        }
        ended.store(true, Ordering::Release);
        core
    })
}
