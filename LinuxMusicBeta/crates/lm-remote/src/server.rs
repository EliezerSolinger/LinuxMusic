//! The server (I-20.1): network threads that never touch the session, and a `pump` on the main thread that turns
//! each request into calls of the served `CorePort` (the session's `LocalPort`), so the behaviour is the same as
//! in-process. After every change it sends the mirrors the tree's differences and the diff the core published.
//!
//! Per connection: a reader thread (frames in, bounded) and a writer thread (frames out, from a channel). Continuous
//! data (telemetry, displays) is sent only when the previous frame of it has left, so a slow network lowers the rate
//! instead of growing a queue (I-20.4). A connection that drops cancels its open gestures (I-20.5) and nothing else:
//! playback and recording go on.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener};
#[cfg(unix)]
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lm_base::{Error, Label, OperationId, Result};
use lm_doc::{Feed, GestureId, Topic};
use lm_port::{ActionId, CorePort, EntryId, Finished, Loading, Notice, OperationInfo, Pending, RequestId, Target};
use lm_state::{NodeId, Value};

use crate::codec::{self as c, bad, get, int, real, text, uint};
use crate::delta;
use crate::files;
use crate::proto::{self, BUILD, Mode, PROGRAM, PROTOCOL, Role, Stream, TOOL_APIS};
use crate::wire::{self, Frame, KIND_DISPLAY, KIND_JSON, KIND_PEAKS, KIND_TELEMETRY};

/// How the server listens and whom it lets in
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// A Unix socket (mode 0600: only the same user connects); its users are `Admin`
    pub socket: Option<PathBuf>,
    /// TCP (off by default; bind 127.0.0.1 and reach it through an SSH tunnel, decisoes-autonomas.md)
    pub tcp: Option<SocketAddr>,
    /// The tokens a TCP client may give, with the role each grants (pairing, I-20.6)
    pub tokens: Vec<(String, Role)>,
    /// The server's name, shown by the clients
    pub name: String,
    pub limits: ClientLimits,
    /// What all the uploads together may take from the disk (A6)
    pub quota: crate::files::UploadQuota,
    /// Where uploads land before they are imported (I-20.3)
    pub uploads: PathBuf,
    /// The most time one `pump` spends on the clients' requests (a flood or a slow client never holds the session's
    /// main thread longer: what is left waits in the connection's own bounded inbox, and the socket backs up)
    pub pump_budget: Duration,
}

/// Limits per client (I-20.6)
#[derive(Clone, Copy, Debug)]
pub struct ClientLimits {
    /// The largest frame accepted
    pub max_frame: usize,
    /// Messages per second; past it requests are refused (`remote.rate_limited`) and parameter writes dropped
    pub messages_per_second: u32,
    /// Loading watches
    pub max_watches: usize,
    /// Display subscriptions (a screen shows a few dozen)
    pub max_displays: usize,
    /// Bytes of replies waiting to be written; past it the client is cut (it does not read)
    pub max_queued_bytes: usize,
    /// Bytes of requests waiting for the pump, per connection: the reader waits (the socket backs up)
    pub max_inbox_bytes: usize,
    /// Downloads at once
    pub max_downloads: usize,
    /// The largest file a client may upload
    pub max_upload: u64,
    /// Uploads open at once
    pub max_uploads: usize,
}

impl Default for ClientLimits {
    fn default() -> Self {
        Self {
            max_frame: wire::MAX_FRAME_FROM_CLIENT,
            messages_per_second: 4000,
            max_watches: 512,
            max_displays: 256,
            max_queued_bytes: 64 << 20,
            max_inbox_bytes: 64 << 20,
            max_downloads: 4,
            max_upload: 16 << 30,
            max_uploads: 8,
        }
    }
}

impl ServerConfig {
    pub fn new(name: &str) -> Self {
        Self {
            socket: None,
            tcp: None,
            tokens: Vec::new(),
            name: name.to_owned(),
            limits: ClientLimits::default(),
            quota: crate::files::UploadQuota::default(),
            uploads: std::env::temp_dir().join("linuxmusic-uploads"),
            pump_budget: Duration::from_millis(4),
        }
    }
}

/// A connection announced to the pump. Its frames come on its OWN bounded inbox (not a queue shared by all): a client
/// that floods fills its own inbox and its own socket, and the others are served all the same
struct Open {
    conn: u64,
    out: SyncSender<Out>,
    stream: Stream,
    local: bool,
    busy: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    inbox: Receiver<Frame>,
    /// Bytes in the inbox, for the reader to wait on
    inbox_bytes: Arc<AtomicUsize>,
    /// Bytes of replies queued to the writer
    queued: Arc<AtomicUsize>,
}

/// A frame to send; `continuous` frames clear the connection's busy flag once written
struct Out {
    kind: u8,
    payload: Vec<u8>,
    continuous: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Hello,
    Ready,
}

struct Conn {
    out: SyncSender<Out>,
    inbox: Receiver<Frame>,
    inbox_bytes: Arc<AtomicUsize>,
    queued: Arc<AtomicUsize>,
    max_queued: usize,
    /// Downloads being sent: their stop flags
    downloads: HashMap<u64, Download>,
    /// When it connected: a connection that never says hello is closed (`HELLO_TIMEOUT`)
    opened: Instant,
    /// Set after the handshake: the reader accepts big frames only from then on
    ready: Arc<AtomicBool>,
    stream: Stream,
    local: bool,
    stage: Stage,
    role: Role,
    mode: Mode,
    name: String,
    gestures: HashMap<u64, GestureId>,
    watches: Vec<(Target, Loading)>,
    displays: Vec<NodeId>,
    telemetry: Option<(Duration, Option<Vec<NodeId>>)>,
    last_telemetry: Instant,
    /// The last telemetry sent without its host time, and when: a frame that says the same, while stopped, is not sent
    sent_telemetry: Option<(Vec<u8>, Instant)>,
    last_display: Instant,
    busy: Arc<AtomicBool>,
    window: (Instant, u32),
    closing: bool,
    uploads: HashMap<u64, crate::files::Upload>,
    /// The client's MIDI devices (the names of its last `midi_devices`) and its clock mapped on this one
    midi_devices: Vec<String>,
    midi_clock: crate::midi::ClockMap,
}

impl Conn {
    /// A client that does not read its answers must not make the memory grow: its queue is bounded and a full
    /// one closes the connection
    fn queue(&self, o: Out) {
        let n = o.payload.len();
        // The queue is bounded in frames AND in bytes: a client that does not read is cut, the server never waits
        if self.queued.fetch_add(n, Ordering::AcqRel) + n > self.max_queued {
            self.queued.fetch_sub(n, Ordering::AcqRel);
            self.stream.shutdown();
            return;
        }
        match self.out.try_send(o) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.queued.fetch_sub(n, Ordering::AcqRel);
                self.stream.shutdown();
            }
            Err(TrySendError::Disconnected(_)) => {
                self.queued.fetch_sub(n, Ordering::AcqRel);
            }
        }
    }

    fn send_json(&self, v: &Value) {
        match wire::json(v) {
            Ok(p) => {
                self.queue(Out { kind: KIND_JSON, payload: p, continuous: false });
            }
            Err(e) => self.send_raw_error(&e),
        }
    }

    fn send_raw_error(&self, e: &Error) {
        let v = Value::object([("t", Value::text("error")), ("error", c::error_to(e))]);
        if let Ok(p) = wire::json(&v) {
            self.queue(Out { kind: KIND_JSON, payload: p, continuous: false });
        }
    }

    fn reply(&self, id: u64, r: Result<Value>) {
        let mut v = c::result_to(&r);
        v = v.with("t", Value::text("done"));
        v = v.with("id", Value::int(i64::try_from(id).unwrap_or(-1)));
        if wire::json(&v).is_ok() {
            self.send_json(&v);
        } else {
            // The value would not encode (an ambiguous resource-like object): an error instead
            let e = Error::new("remote.encode");
            self.send_json(&c::result_to(&Err(e)).with("t", Value::text("done")).with("id", Value::int(id as i64)));
        }
    }
}

/// The operations of the core running now, but the scans of the library (they write no file a client asks for)
fn running_operations(port: &dyn CorePort) -> Vec<OperationId> {
    port.activity().iter().filter(|o| !matches!(o.target, Target::Scan(_))).map(|o| o.id).collect()
}

/// A download that waits for the operations running when it was asked to end: the file is complete only then
struct Held {
    conn: u64,
    download: u64,
    file: PathBuf,
    offset: u64,
    waiting_on: Vec<OperationId>,
}

/// A download being sent: its stop flag, and whether its thread has ended
struct Download {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

/// Starts the thread that reads `file` and queues its frames on the connection, waiting while the connection's
/// queue holds more than a few chunks (a slow client slows its own download, nothing else)
fn spawn_download(c: &Conn, download: u64, file: PathBuf, offset: u64, h: &Download) -> Result<()> {
    let (out, queued) = (c.out.clone(), c.queued.clone());
    let (stop, done) = (h.stop.clone(), h.done.clone());
    let max = c.max_queued;
    std::thread::Builder::new()
        .name("lm-remote-download".into())
        .spawn(move || {
            let send = |kind: u8, payload: Vec<u8>| -> bool {
                // wait for room: a few chunks at most are ahead of the writer
                while queued.load(Ordering::Acquire) > (8 << 20).min(max) {
                    if stop.load(Ordering::Acquire) {
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                let n = payload.len();
                queued.fetch_add(n, Ordering::AcqRel);
                if out.send(Out { kind, payload, continuous: false }).is_err() {
                    queued.fetch_sub(n, Ordering::AcqRel);
                    return false;
                }
                true
            };
            let r = files::stream_file(
                &file,
                offset,
                &stop,
                |size, hash| {
                    let v = Value::object([
                        ("t", Value::text("download_info")),
                        ("download", Value::int(i64::try_from(download).unwrap_or(-1))),
                        ("size", Value::int(i64::try_from(size).unwrap_or(i64::MAX))),
                        ("hash", Value::text(hash)),
                    ]);
                    wire::json(&v).is_ok_and(|p| send(KIND_JSON, p))
                },
                |at, bytes| send(wire::KIND_DOWNLOAD, wire::upload_to(download, at, bytes)),
            );
            if let Err(e) = r {
                let v = Value::object([
                    ("t", Value::text("download_error")),
                    ("download", Value::int(i64::try_from(download).unwrap_or(-1))),
                    ("error", c::error_to(&e)),
                ]);
                if let Ok(p) = wire::json(&v) {
                    send(KIND_JSON, p);
                }
            }
            done.store(true, Ordering::Release);
        })
        .map(|_| ())
        .map_err(|e| io_error(&e))
}

/// What a request that the port answered `Waiting` was, to forward its result
struct Forward {
    conn: u64,
    id: u64,
    /// An imported upload, removed once the import answered
    cleanup: Option<PathBuf>,
}

/// A project listing being made: (connection, request, the recent projects, the folder's)
type Listing = (u64, u64, Value, Receiver<Result<Vec<String>>>);

/// The protocol's server
pub struct Server {
    config: ServerConfig,
    events: Receiver<Open>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    conns: HashMap<u64, Conn>,
    feed: Option<Feed>,
    root: Value,
    state: (bool, bool, bool),
    prefs: Value,
    status: Value,
    /// The plugin list's revision last told to the clients
    plugins_revision: u64,
    /// The interface document (I-3.8), the learn under way and the lanes the hand won (I-21), as last sent
    ui: Value,
    learning: Option<lm_port::LearnId>,
    hand_won: Vec<(NodeId, std::sync::Arc<str>)>,
    /// The MIDI activity's counter, as far as sent
    midi_since: u64,
    notices: Vec<Notice>,
    activity: (Vec<OperationInfo>, Instant),
    recording: Vec<lm_port::RecordingTake>,
    forwards: HashMap<RequestId, Forward>,
    params: Vec<(NodeId, String, f32)>,
    local_addr: Option<SocketAddr>,
    /// Uploads whose hash is being checked: (connection, request, the path to import)
    verifying: Vec<(u64, u64, Value, Receiver<Result<PathBuf>>)>,
    /// Project listings being made: (connection, request, the recent projects, the folder's)
    listing: Vec<Listing>,
    /// Which connection the next pump serves first
    turn: usize,
    /// An admin asked the server to stop (`app.shutdown`)
    quit: bool,
    /// Downloads waiting for the operations that were running when they were asked (an export still writing)
    held: Vec<Held>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").field("name", &self.config.name).field("clients", &self.conns.len()).finish()
    }
}

fn io_error(e: &std::io::Error) -> Error {
    Error::new("remote.io").arg("error", e.to_string())
}

/// The longest a connection may stay without a valid hello
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Connections open at once (each costs two threads)
const MAX_CONNECTIONS: usize = 128;
/// Replies waiting to be written, per connection
const OUT_QUEUE: usize = 4096;
/// New connections waiting for the pump
const EVENT_QUEUE: usize = 8192;
/// Gestures one client may hold open at once
const MAX_GESTURES: usize = 64;
/// The largest frame before the handshake: a hello is tiny
const MAX_FRAME_BEFORE_HELLO: usize = 64 << 10;

fn spawn_conn(
    conn: u64,
    stream: Stream,
    local: bool,
    limits: ClientLimits,
    events: SyncSender<Open>,
    live: Arc<AtomicUsize>,
) -> Result<()> {
    let max_frame = limits.max_frame;
    // Both threads exist before the connection is announced: a half-made connection is never registered
    let (out_tx, out_rx) = sync_channel::<Out>(OUT_QUEUE);
    let (in_tx, in_rx) = sync_channel::<Frame>(INBOX_FRAMES);
    let busy = Arc::new(AtomicBool::new(false));
    let ready = Arc::new(AtomicBool::new(false));
    let queued = Arc::new(AtomicUsize::new(0));
    let inbox_bytes = Arc::new(AtomicUsize::new(0));
    let mut reader = stream.try_clone()?;
    let mut writer = stream.try_clone()?;
    let writer_thread = std::thread::Builder::new().name("lm-remote-out".into()).spawn({
        let busy = busy.clone();
        let queued = queued.clone();
        move || {
            while let Ok(o) = out_rx.recv() {
                let n = o.payload.len();
                let ok = wire::write_frame(&mut writer, o.kind, &o.payload).is_ok();
                queued.fetch_sub(n, Ordering::AcqRel);
                if !ok {
                    writer.shutdown();
                    break;
                }
                if o.continuous {
                    busy.store(false, Ordering::Release);
                }
            }
        }
    });
    if let Err(e) = writer_thread {
        stream.shutdown();
        return Err(io_error(&e));
    }
    let open = Open {
        conn,
        out: out_tx,
        stream,
        local,
        busy,
        ready: ready.clone(),
        inbox: in_rx,
        inbox_bytes: inbox_bytes.clone(),
        queued,
    };
    let _ = events.send(open);
    live.fetch_add(1, Ordering::AcqRel);
    let live_reader = live.clone();
    let reader_thread = std::thread::Builder::new().name("lm-remote-in".into()).spawn(move || {
        loop {
            let max = if ready.load(Ordering::Acquire) { max_frame } else { max_frame.min(MAX_FRAME_BEFORE_HELLO) };
            let Ok(frame) = wire::read_frame(&mut reader, max) else { break };
            // Backpressure: while the pump has not taken what this client sent, the reader stops reading and the
            // socket fills up, which slows the client down instead of growing the server's memory
            while inbox_bytes.load(Ordering::Acquire) >= limits.max_inbox_bytes {
                std::thread::sleep(Duration::from_millis(1));
            }
            inbox_bytes.fetch_add(frame.payload.len(), Ordering::AcqRel);
            if in_tx.send(frame).is_err() {
                break;
            }
        }
        // The sender drops here: the pump sees the inbox closed once it has taken what is left
        live_reader.fetch_sub(1, Ordering::AcqRel);
    });
    if let Err(e) = reader_thread {
        // The connection was announced: its inbox is closed (the sender was dropped with the thread's closure), so
        // the pump removes it
        live.fetch_sub(1, Ordering::AcqRel);
        return Err(io_error(&e));
    }
    Ok(())
}

/// Frames waiting in one connection's inbox
const INBOX_FRAMES: usize = 256;

impl Server {
    /// Starts listening. The network threads only move frames; the session is touched in `pump` alone
    pub fn start(config: ServerConfig) -> Result<Server> {
        let (tx, rx) = sync_channel::<Open>(EVENT_QUEUE);
        let live = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let next = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let limits = config.limits;
        let mut local_addr = None;
        #[cfg(unix)]
        if let Some(path) = &config.socket {
            if path.exists() {
                // A socket left by a server that died; a live one answers, and then this one must not take it
                if std::os::unix::net::UnixStream::connect(path).is_ok() {
                    return Err(Error::new("remote.socket_in_use").arg("path", path.display().to_string()));
                }
                let _ = std::fs::remove_file(path);
            }
            let listener = UnixListener::bind(path).map_err(|e| io_error(&e))?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| io_error(&e))?;
            listener.set_nonblocking(true).map_err(|e| io_error(&e))?;
            let (tx, stop, next, live) = (tx.clone(), stop.clone(), next.clone(), live.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("lm-remote-unix".into())
                    .spawn(move || {
                        while !stop.load(Ordering::Relaxed) {
                            match listener.accept() {
                                Ok((s, _)) => {
                                    let _ = s.set_nonblocking(false);
                                    let conn = next.fetch_add(1, Ordering::Relaxed);
                                    if live.load(Ordering::Acquire) >= MAX_CONNECTIONS {
                                        Stream::Unix(s).shutdown();
                                        continue;
                                    }
                                    let _ = spawn_conn(conn, Stream::Unix(s), true, limits, tx.clone(), live.clone());
                                }
                                Err(_) => std::thread::sleep(Duration::from_millis(20)),
                            }
                        }
                    })
                    .map_err(|e| io_error(&e))?,
            );
        }
        if let Some(addr) = config.tcp {
            let listener = TcpListener::bind(addr).map_err(|e| io_error(&e))?;
            local_addr = listener.local_addr().ok();
            listener.set_nonblocking(true).map_err(|e| io_error(&e))?;
            let (tx, stop, next, live) = (tx.clone(), stop.clone(), next.clone(), live.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("lm-remote-tcp".into())
                    .spawn(move || {
                        while !stop.load(Ordering::Relaxed) {
                            match listener.accept() {
                                Ok((s, _)) => {
                                    let _ = s.set_nonblocking(false);
                                    let _ = s.set_nodelay(true);
                                    let conn = next.fetch_add(1, Ordering::Relaxed);
                                    if live.load(Ordering::Acquire) >= MAX_CONNECTIONS {
                                        Stream::Tcp(s).shutdown();
                                        continue;
                                    }
                                    let _ = spawn_conn(conn, Stream::Tcp(s), false, limits, tx.clone(), live.clone());
                                }
                                Err(_) => std::thread::sleep(Duration::from_millis(20)),
                            }
                        }
                    })
                    .map_err(|e| io_error(&e))?,
            );
        }
        Ok(Server {
            config,
            events: rx,
            stop,
            threads,
            conns: HashMap::new(),
            feed: None,
            root: Value::NULL,
            state: (false, false, false),
            prefs: Value::NULL,
            status: Value::NULL,
            plugins_revision: 0,
            ui: Value::NULL,
            learning: None,
            hand_won: Vec::new(),
            midi_since: 0,
            notices: Vec::new(),
            activity: (Vec::new(), Instant::now()),
            recording: Vec::new(),
            forwards: HashMap::new(),
            params: Vec::new(),
            local_addr,
            verifying: Vec::new(),
            listing: Vec::new(),
            turn: 0,
            quit: false,
            held: Vec::new(),
        })
    }

    /// An admin client asked the server to stop: the host's loop ends and the session is saved and closed
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// The TCP address it listens on (with the port the system chose for `:0`)
    pub fn tcp_addr(&self) -> Option<SocketAddr> {
        self.local_addr
    }

    /// Every connection the server holds, handshake or not (a closed client leaves none behind)
    pub fn connections(&self) -> usize {
        self.conns.len()
    }

    /// The clients connected and past the handshake
    pub fn clients(&self) -> usize {
        self.conns.values().filter(|c| c.stage == Stage::Ready).count()
    }

    /// On the main thread, after the port's own `pump`: answers the requests and sends what changed. True if
    /// something was done
    pub fn pump(&mut self, port: &mut dyn CorePort) -> bool {
        if self.feed.is_none() {
            self.feed = Some(port.feed(Topic::All));
            self.root = port.root().clone();
        }
        let mut did = false;
        // The clients' requests get a time budget: a flood or a slow client never holds the session's main thread
        // longer (what is left waits in each connection's bounded inbox, the sockets back up)
        let deadline = Instant::now() + self.config.pump_budget;
        while let Ok(o) = self.events.try_recv() {
            did = true;
            self.open(o);
        }
        did |= self.serve_inboxes(port, deadline);
        // Parameter writes of this pump: the last value of each wins (I-20.1: rate limited)
        for (node, param, value) in std::mem::take(&mut self.params) {
            port.param_write(node, &param, value);
        }
        self.files(port);
        self.release_downloads(port);
        // Results of requests the port answered later
        for (rid, fin) in port.finished() {
            if let Some(f) = self.forwards.remove(&rid) {
                self.forward(f, fin);
            }
        }
        self.sync(port);
        self.broadcast_state(port);
        self.continuous(port);
        // A connection that does not say hello in time is closed
        for c in self.conns.values_mut() {
            if c.stage == Stage::Hello && !c.closing && c.opened.elapsed() > HELLO_TIMEOUT {
                c.stream.shutdown();
                c.closing = true;
            }
        }
        self.conns.retain(|_, c| !c.closing);
        did
    }

    fn start_download(&mut self, h: Held) {
        let Some(c) = self.conns.get_mut(&h.conn) else { return };
        let handle = Download { stop: Arc::new(AtomicBool::new(false)), done: Arc::new(AtomicBool::new(false)) };
        match spawn_download(c, h.download, h.file, h.offset, &handle) {
            Ok(()) => {
                c.downloads.insert(h.download, handle);
            }
            Err(e) => {
                let v = Value::object([
                    ("t", Value::text("download_error")),
                    ("download", Value::int(i64::try_from(h.download).unwrap_or(-1))),
                    ("error", c::error_to(&e)),
                ]);
                c.send_json(&v);
            }
        }
    }

    /// Downloads whose waiting is over: the operations they waited on have ended
    fn release_downloads(&mut self, port: &mut dyn CorePort) {
        if self.held.is_empty() {
            return;
        }
        let running = running_operations(port);
        let (go, wait): (Vec<Held>, Vec<Held>) =
            std::mem::take(&mut self.held).into_iter().partition(|h| !h.waiting_on.iter().any(|o| running.contains(o)));
        self.held = wait.into_iter().filter(|h| self.conns.contains_key(&h.conn)).collect();
        for h in go {
            self.start_download(h);
        }
    }

    fn open(&mut self, o: Open) {
        let now = Instant::now();
        self.conns.insert(
            o.conn,
            Conn {
                out: o.out,
                inbox: o.inbox,
                inbox_bytes: o.inbox_bytes,
                queued: o.queued,
                max_queued: self.config.limits.max_queued_bytes,
                downloads: HashMap::new(),
                opened: now,
                ready: o.ready,
                stream: o.stream,
                local: o.local,
                stage: Stage::Hello,
                role: Role::Observe,
                mode: Mode::Tool,
                name: String::new(),
                gestures: HashMap::new(),
                watches: Vec::new(),
                displays: Vec::new(),
                telemetry: None,
                last_telemetry: now,
                sent_telemetry: None,
                last_display: now,
                busy: o.busy,
                window: (now, 0),
                closing: false,
                uploads: HashMap::new(),
                midi_devices: Vec::new(),
                midi_clock: crate::midi::ClockMap::default(),
            },
        );
    }

    /// Takes the frames the connections sent, one connection after another, until the budget is spent. Each round
    /// serves every connection once, so a client that floods gets no more of the time than a quiet one
    fn serve_inboxes(&mut self, port: &mut dyn CorePort, deadline: Instant) -> bool {
        let mut ids: Vec<u64> = self.conns.keys().copied().collect();
        if ids.is_empty() {
            return false;
        }
        ids.sort_unstable();
        self.turn = self.turn.wrapping_add(1);
        let first = self.turn % ids.len();
        ids.rotate_left(first);
        let (mut did, mut closed) = (false, Vec::new());
        'rounds: loop {
            let mut progressed = false;
            for id in &ids {
                if closed.contains(id) {
                    continue;
                }
                let Some(c) = self.conns.get(id) else { continue };
                match c.inbox.try_recv() {
                    Ok(frame) => {
                        c.inbox_bytes.fetch_sub(frame.payload.len(), Ordering::AcqRel);
                        progressed = true;
                        did = true;
                        self.frame(port, *id, frame);
                        if Instant::now() >= deadline {
                            break 'rounds;
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => closed.push(*id),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
            if !progressed {
                break;
            }
        }
        for id in closed {
            self.closed(port, id);
            did = true;
        }
        did
    }

    fn closed(&mut self, port: &mut dyn CorePort, conn: u64) {
        if let Some(c) = self.conns.remove(&conn) {
            // I-20.5: its open gestures are cancelled (only their paths go back, G1)
            for (_, g) in c.gestures {
                port.gesture_cancel(g);
            }
            for d in c.downloads.values() {
                d.stop.store(true, Ordering::Release);
            }
            c.stream.shutdown();
            // the devices of its machine go with it
            if !c.midi_devices.is_empty() {
                port.client_midi_devices(conn, Vec::new());
            }
            self.forwards.retain(|_, f| f.conn != conn);
            self.held.retain(|h| h.conn != conn);
            self.sync(port);
        }
    }

    fn frame(&mut self, port: &mut dyn CorePort, conn: u64, frame: Frame) {
        if frame.kind == wire::KIND_UPLOAD {
            let r = self.upload_chunk(conn, &frame.payload);
            if let (Err(e), Some(c)) = (r, self.conns.get(&conn)) {
                c.send_raw_error(&e);
            }
            return;
        }
        if frame.kind != KIND_JSON {
            if let Some(c) = self.conns.get(&conn) {
                c.send_raw_error(&bad("frame kind"));
            }
            return;
        }
        let msg = match wire::parse_json(&frame.payload) {
            Ok(v) => v,
            Err(e) => {
                if let Some(c) = self.conns.get(&conn) {
                    c.send_raw_error(&e);
                }
                return;
            }
        };
        let stage = match self.conns.get(&conn) {
            Some(c) => c.stage,
            None => return,
        };
        if stage == Stage::Hello {
            self.hello(port, conn, &msg);
        } else {
            self.message(port, conn, &msg);
        }
    }

    fn hello(&mut self, port: &mut dyn CorePort, conn: u64, msg: &Value) {
        let check = || -> Result<(Mode, Role, String)> {
            if text(msg, "t")? != "hello" {
                return Err(Error::new("remote.handshake.expected_hello"));
            }
            let protocol = int(msg, "protocol")?;
            let program = text(msg, "program")?;
            let mode = match text(msg, "mode")? {
                "gui" => Mode::Gui,
                "tool" => Mode::Tool,
                _ => return Err(bad("mode")),
            };
            match mode {
                Mode::Gui if protocol != PROTOCOL || program != PROGRAM => {
                    return Err(proto::mismatch(PROGRAM, program, PROTOCOL, protocol));
                }
                // the same version number, other sources: a server left from an earlier build
                Mode::Gui if msg.get("build").and_then(Value::as_text) != Some(BUILD) => {
                    let theirs = msg.get("build").and_then(Value::as_text).unwrap_or("");
                    return Err(proto::mismatch(PROGRAM, program, PROTOCOL, protocol).arg("client_build", theirs));
                }
                Mode::Tool => {
                    let api = int(msg, "tool_api")?;
                    if protocol != PROTOCOL || !TOOL_APIS.contains(&api) {
                        return Err(proto::mismatch(PROGRAM, program, PROTOCOL, protocol).arg("tool_api", api));
                    }
                }
                Mode::Gui => {}
            }
            let c = &self.conns[&conn];
            let role = if c.local {
                Role::Admin
            } else {
                let token = msg.get("token").and_then(Value::as_text).ok_or_else(|| Error::new("remote.auth.token"))?;
                // Every token is compared whole, whatever the first difference (no timing hint)
                let mut found = None;
                for (t, r) in &self.config.tokens {
                    let same =
                        t.len() == token.len() && t.bytes().zip(token.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0;
                    if same {
                        found = Some(*r);
                    }
                }
                found.ok_or_else(|| Error::new("remote.auth.token"))?
            };
            let wanted = msg.get("role").and_then(Value::as_text).and_then(Role::parse).unwrap_or(role);
            let name = msg.get("name").and_then(Value::as_text).unwrap_or("").chars().take(64).collect();
            Ok((mode, wanted.min(role), name))
        };
        match check() {
            Err(e) => {
                let c = self.conns.get_mut(&conn).expect("present");
                c.send_json(&Value::object([("t", Value::text("refused")), ("error", c::error_to(&e))]));
                c.closing = true;
                // The writer sends the refusal; the reader's end closes the connection
                let out = c.out.clone();
                drop(out);
            }
            Ok((mode, role, name)) => {
                self.sync(port);
                let snapshot = self.snapshot(port);
                let c = self.conns.get_mut(&conn).expect("present");
                c.stage = Stage::Ready;
                c.ready.store(true, Ordering::Release);
                c.mode = mode;
                c.role = role;
                c.name = if name.is_empty() { format!("client {conn}") } else { name };
                c.send_json(&Value::object([
                    ("t", Value::text("welcome")),
                    ("protocol", Value::int(PROTOCOL)),
                    ("program", Value::text(PROGRAM)),
                    ("build", Value::text(BUILD)),
                    ("role", Value::text(role.key())),
                    ("server", Value::text(self.config.name.as_str())),
                ]));
                if mode == Mode::Gui {
                    c.send_json(&snapshot);
                }
            }
        }
    }

    /// The schemas of the third-party plugins the core has (the client's registry is the program's own)
    fn externals(&self, port: &dyn CorePort) -> Value {
        c::externals_to(&port.plugins(), &|id| port.plugin_schema(id))
    }

    fn snapshot(&self, port: &mut dyn CorePort) -> Value {
        let notices = Value::list(port.notices().iter().filter_map(|n| c::notice_to(n).ok()));
        let activity = Value::list(port.activity().iter().filter_map(|o| c::operation_to(o).ok()));
        Value::object([
            ("t", Value::text("snapshot")),
            ("root", self.root.clone()),
            ("prefs", port.preferences().clone()),
            ("status", port.status().clone()),
            ("ui", port.ui().clone()),
            ("plugins", c::plugins_to(&port.plugins())),
            ("externals", self.externals(port)),
            ("learning", port.learning().map_or(Value::NULL, |l| Value::int(l as i64))),
            ("hand_won", c::hand_won_to(&port.telemetry().hand_won)),
            ("modified", Value::bool(port.modified())),
            ("can_undo", Value::bool(port.can_undo())),
            ("can_redo", Value::bool(port.can_redo())),
            ("notices", notices),
            ("activity", activity),
        ])
    }

    /// The tree's differences and the diff, to every mirror, after a change
    fn sync(&mut self, port: &mut dyn CorePort) {
        let Some(feed) = self.feed.as_mut() else { return };
        let Some(diff) = port.drain(feed) else { return };
        let new = port.root().clone();
        let ops = delta::delta(&self.root, &new);
        self.root = new;
        let msg = (|| -> Result<Value> {
            Ok(Value::object([
                ("t", Value::text("update")),
                ("ops", delta::to_value(&ops)?),
                ("diff", c::diff_to(&diff)?),
                ("modified", Value::bool(port.modified())),
                ("can_undo", Value::bool(port.can_undo())),
                ("can_redo", Value::bool(port.can_redo())),
            ]))
        })();
        self.state = (port.modified(), port.can_undo(), port.can_redo());
        match msg.and_then(|m| wire::json(&m)) {
            Ok(payload) => {
                for c in self.conns.values().filter(|c| c.stage == Stage::Ready && c.mode == Mode::Gui) {
                    c.queue(Out { kind: KIND_JSON, payload: payload.clone(), continuous: false });
                }
            }
            Err(e) => {
                // A tree that does not encode cannot be mirrored: the mirrors are dropped and resync
                for c in self.conns.values_mut() {
                    c.send_raw_error(&e);
                    c.closing = true;
                    c.stream.shutdown();
                }
            }
        }
    }

    fn gui(&self) -> impl Iterator<Item = &Conn> + '_ {
        self.conns.values().filter(|c| c.stage == Stage::Ready && c.mode == Mode::Gui)
    }

    fn broadcast_state(&mut self, port: &mut dyn CorePort) {
        // the plugin list moved (a scan found third-party plugins): every client hears of it, with their schemas
        let revision = port.plugins_revision();
        if revision != self.plugins_revision {
            self.plugins_revision = revision;
            let v = Value::object([
                ("t", Value::text("plugins")),
                ("plugins", c::plugins_to(&port.plugins())),
                ("externals", self.externals(port)),
            ]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let state = (port.modified(), port.can_undo(), port.can_redo());
        if state != self.state {
            self.state = state;
            let v = Value::object([
                ("t", Value::text("state")),
                ("modified", Value::bool(state.0)),
                ("can_undo", Value::bool(state.1)),
                ("can_redo", Value::bool(state.2)),
            ]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let prefs = port.preferences();
        if !(prefs.same_node(&self.prefs) || *prefs == self.prefs) {
            self.prefs = prefs.clone();
            let v = Value::object([("t", Value::text("prefs")), ("value", self.prefs.clone())]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let status = port.status();
        if !(status.same_node(&self.status) || *status == self.status) {
            self.status = status.clone();
            let v = Value::object([("t", Value::text("status")), ("value", self.status.clone())]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let ui = port.ui();
        if !(ui.same_node(&self.ui) || *ui == self.ui) {
            self.ui = ui.clone();
            let v = Value::object([("t", Value::text("ui")), ("value", self.ui.clone())]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let learning = port.learning();
        if learning != self.learning {
            self.learning = learning;
            let v = Value::object([
                ("t", Value::text("learning")),
                ("value", learning.map_or(Value::NULL, |l| Value::int(l as i64))),
            ]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let hand_won = &port.telemetry().hand_won;
        if *hand_won != self.hand_won {
            self.hand_won = hand_won.clone();
            let v = Value::object([("t", Value::text("hand_won")), ("value", c::hand_won_to(&self.hand_won))]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        // the interface's mapped actions, and the raw MIDI activity (lossy: only what arrived since the last pump)
        let mut actions = Vec::new();
        port.drain_midi_ui(&mut actions);
        if !actions.is_empty() {
            let v = Value::object([
                ("t", Value::text("midi_ui")),
                ("value", Value::list(actions.iter().map(c::ui_action_to))),
            ]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let (counter, activity) = port.midi_activity(self.midi_since);
        self.midi_since = counter;
        if !activity.is_empty() {
            let v = Value::object([
                ("t", Value::text("midi_activity")),
                ("value", Value::list(activity.iter().map(c::activity_to))),
            ]);
            self.gui().for_each(|c| c.send_json(&v));
        }
        let notices = port.notices();
        if notices != self.notices {
            let v = Value::object([
                ("t", Value::text("notices")),
                ("value", Value::list(notices.iter().filter_map(|n| c::notice_to(n).ok()))),
            ]);
            self.notices = notices;
            self.gui().for_each(|c| c.send_json(&v));
        }
        // The activity moves all the time (its `since`): at most ten times a second
        let activity = port.activity();
        let changed_set = activity.len() != self.activity.0.len()
            || activity.iter().zip(&self.activity.0).any(|(a, b)| a.id != b.id || a.stage != b.stage);
        if changed_set || (!activity.is_empty() && self.activity.1.elapsed() >= Duration::from_millis(100)) {
            let v = Value::object([
                ("t", Value::text("activity")),
                ("value", Value::list(activity.iter().filter_map(|o| c::operation_to(o).ok()))),
            ]);
            self.activity = (activity, Instant::now());
            self.gui().for_each(|c| c.send_json(&v));
        }
        let recording = port.telemetry().recording.clone();
        if recording != self.recording {
            let v = Value::object([
                ("t", Value::text("recording")),
                (
                    "value",
                    Value::list(recording.iter().map(|r| {
                        Value::object([
                            ("track", c::id_to(r.track)),
                            ("resource", c::resource_to(&r.resource)),
                            ("start", Value::int(r.start)),
                            ("length", Value::int(r.length)),
                        ])
                    })),
                ),
            ]);
            self.recording = recording;
            self.gui().for_each(|c| c.send_json(&v));
        }
        // Loading watches: sent when they change (a visible loading at most ten times a second)
        let mut loads: HashMap<Target, Loading> = HashMap::new();
        for c in self.conns.values_mut() {
            let mut msgs = Vec::new();
            for (t, last) in c.watches.iter_mut() {
                // asked once per target for all the clients
                let now = loads.entry(t.clone()).or_insert_with(|| port.loading(t)).clone();
                let moving =
                    matches!(now, Loading::Visible { .. }) && c.last_display.elapsed() >= Duration::from_millis(100);
                if now != *last
                    && (!matches!((&now, &*last), (Loading::Visible { .. }, Loading::Visible { .. })) || moving)
                {
                    if let Ok(tv) = c::target_to(t) {
                        msgs.push(Value::object([
                            ("t", Value::text("loading")),
                            ("target", tv),
                            ("value", c::loading_to(&now)),
                        ]));
                    }
                    *last = now;
                }
            }
            for m in msgs {
                c.send_json(&m);
            }
        }
    }

    /// Telemetry and displays, at each client's rate, never queued (I-20.4)
    fn continuous(&mut self, port: &mut dyn CorePort) {
        // Worked out once for all the clients of this pump: the cost on the main thread does not grow with them
        let mut everything: Option<Vec<u8>> = None;
        let mut displays: HashMap<NodeId, Option<Vec<u8>>> = HashMap::new();
        for c in self.conns.values_mut().filter(|c| c.stage == Stage::Ready) {
            if let Some((every, only)) = &c.telemetry
                && c.last_telemetry.elapsed() >= *every
                && !c.busy.load(Ordering::Acquire)
            {
                c.busy.store(true, Ordering::Release);
                c.last_telemetry = Instant::now();
                let payload = match only {
                    None => everything.get_or_insert_with(|| wire::telemetry_to(port.telemetry(), None)).clone(),
                    Some(_) => wire::telemetry_to(port.telemetry(), only.as_deref()),
                };
                // Stopped and unchanged: nothing new to say (the host time alone moved). A frame a second keeps
                // the client sure the link is alive; moving meters or a playing transport send every frame
                let playing = payload.get(wire::TELEMETRY_FLAGS).is_some_and(|f| f & 1 != 0);
                let body: Vec<u8> = payload[..wire::TELEMETRY_HOST_TIME.start]
                    .iter()
                    .chain(&payload[wire::TELEMETRY_HOST_TIME.end..])
                    .copied()
                    .collect();
                let same = !playing
                    && c.sent_telemetry
                        .as_ref()
                        .is_some_and(|(last, at)| *last == body && at.elapsed() < Duration::from_secs(1));
                if same {
                    c.busy.store(false, Ordering::Release);
                } else {
                    c.sent_telemetry = Some((body, Instant::now()));
                    c.queue(Out { kind: KIND_TELEMETRY, payload, continuous: true });
                }
            }
            if !c.displays.is_empty() && c.last_display.elapsed() >= Duration::from_millis(33) {
                c.last_display = Instant::now();
                for n in &c.displays {
                    let payload = displays
                        .entry(*n)
                        .or_insert_with(|| port.display(*n).map(|d| wire::display_to(*n, &d)))
                        .clone();
                    if let Some(payload) = payload {
                        c.queue(Out { kind: KIND_DISPLAY, payload, continuous: false });
                    }
                }
            }
        }
    }

    fn forward(&mut self, f: Forward, fin: Finished) {
        if let Some(p) = &f.cleanup {
            let _ = std::fs::remove_file(p);
        }
        let Some(c) = self.conns.get(&f.conn) else { return };
        match fin {
            Finished::Peaks(Ok(p)) => {
                c.queue(Out { kind: KIND_PEAKS, payload: wire::peaks_to(f.id, &p), continuous: false });
            }
            other => c.reply(f.id, finished_value(other)),
        }
    }

    fn message(&mut self, port: &mut dyn CorePort, conn: u64, msg: &Value) {
        // Rate limit (I-20.6)
        let limit = self.config.limits.messages_per_second;
        let (role, mode) = {
            let c = self.conns.get_mut(&conn).expect("present");
            if c.window.0.elapsed() >= Duration::from_secs(1) {
                c.window = (Instant::now(), 0);
            }
            c.window.1 += 1;
            if c.window.1 > limit {
                if let Some(id) = msg.get("id").and_then(Value::as_int).and_then(|i| u64::try_from(i).ok()) {
                    c.reply(id, Err(Error::new("remote.rate_limited")));
                }
                return;
            }
            (c.role, c.mode)
        };
        let id = msg.get("id").and_then(Value::as_int).and_then(|i| u64::try_from(i).ok());
        let r = self.dispatch(port, conn, role, mode, id, msg);
        if let Err(e) = r {
            let c = &self.conns[&conn];
            match id {
                Some(id) => c.reply(id, Err(e)),
                None => c.send_raw_error(&e),
            }
        }
    }

    fn need(role: Role, needed: Role) -> Result<()> {
        if role >= needed { Ok(()) } else { Err(Error::new("remote.forbidden").arg("role", needed.key())) }
    }

    /// One message. `Err` is answered to the request (or as an `error` message)
    fn dispatch(
        &mut self,
        port: &mut dyn CorePort,
        conn: u64,
        role: Role,
        mode: Mode,
        id: Option<u64>,
        msg: &Value,
    ) -> Result<()> {
        let t = text(msg, "t")?;
        let rid = || id.ok_or_else(|| bad("id"));
        let gui_only = |m: Mode| {
            if m == Mode::Gui { Ok(()) } else { Err(Error::new("remote.tool.unsupported").arg("message", t)) }
        };
        match t {
            "ping" => self.answer(conn, rid()?, Ok(Value::NULL)),
            // The MIDI devices of the client's machine (crate::midi): listed, then forwarded with the instant played
            "midi_devices" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let devices = crate::midi::devices_from(msg)?;
                port.client_midi_devices(conn, devices.clone());
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.midi_devices = devices;
                }
                Ok(())
            }
            "midi_sync" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let t = u64::try_from(int(msg, "at")?).map_err(|_| bad("at"))?;
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.midi_clock.observe(t, lm_base::HostTime::now().0);
                }
                Ok(())
            }
            "midi_in" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let events = crate::midi::events_from(msg)?;
                // one reading of the clock for the batch: they arrived together
                let arrived = lm_base::HostTime::now().0;
                let c = self.conns.get_mut(&conn).ok_or_else(|| bad("connection"))?;
                for e in events {
                    let at = lm_base::HostTime(c.midi_clock.map(e.t, arrived));
                    if let Some(name) = c.midi_devices.get(e.device) {
                        port.client_midi(conn, name, e.bytes, at);
                    }
                }
                Ok(())
            }
            "apply" => {
                Self::need(role, Role::Control)?;
                let label = self.named(conn, label(msg)?);
                let ops = c::ops_from(get(msg, "ops")?)?;
                let p = port.apply(label, ops);
                self.pending(port, conn, rid()?, p, |a| c::applied_to(&a))
            }
            // The program's own end: an admin asks the server to stop (a GUI that was asked to take the server down with
            // it, `linuxmusicbeta --stop-server`); the host loop looks at `quit_requested` and winds the session down
            "run_action" if text(msg, "action")? == "app.shutdown" => {
                Self::need(role, Role::Admin)?;
                self.quit = true;
                self.answer(conn, rid()?, Ok(Value::NULL))
            }
            "run_action" => {
                let action = text(msg, "action")?;
                Self::need(role, if proto::admin_action(action) { Role::Admin } else { Role::Control })?;
                let params = get(msg, "params")?.clone();
                // A path in an action's parameters must be one the action may take from a client, inside the
                // folders the client may reach (I-20.6): nothing else gets to the session
                let projects = projects_folder(port);
                let library = port.library_roots();
                let roots = files::Roots { projects: &projects, uploads: &self.config.uploads, library: &library };
                let trusted = self.conns.get(&conn).is_some_and(|c| c.local) && role >= Role::Admin;
                files::check_params(action, &params, &roots, trusted)?;
                files::prepare_writes(action, &params);
                let p = port.run_action(ActionId::from(action), params);
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "undo" | "redo" => {
                Self::need(role, Role::Control)?;
                let p = if t == "undo" { port.undo() } else { port.redo() };
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "set_preference" => {
                Self::need(role, Role::Admin)?;
                gui_only(mode)?;
                let p = port.set_preference(c::path_from(get(msg, "path")?)?, get(msg, "value")?.clone());
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "devices" => {
                gui_only(mode)?;
                let p = port.devices();
                self.pending(port, conn, rid()?, p, |d| Ok(Value::list(d.iter().map(c::device_to))))
            }
            "browse" => {
                gui_only(mode)?;
                let page = c::page_from(text(msg, "page")?)?;
                let parent = c::opt(msg, "parent").map(|_| uint(msg, "parent").map(EntryId)).transpose()?;
                let p = port.browse(page, parent, c::flag(msg, "hidden")?);
                self.pending(port, conn, rid()?, p, |e| c::entries_to(&e))
            }
            "search" => {
                gui_only(mode)?;
                let p = port.search(text(msg, "query")?);
                self.pending(port, conn, rid()?, p, |e| c::entries_to(&e))
            }
            "prepare_preview" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let p = port.prepare_preview(EntryId(uint(msg, "entry")?));
                self.pending(port, conn, rid()?, p, |p| c::preview_to(&p))
            }
            "set_favorite" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let p = port.set_favorite(EntryId(uint(msg, "entry")?), c::flag(msg, "on")?);
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "peaks" => {
                gui_only(mode)?;
                let r = c::resource_from(get(msg, "resource")?)?;
                let level = u8::try_from(int(msg, "level")?).map_err(|_| bad("level"))?;
                let request = rid()?;
                match port.peaks(&r, level, uint(msg, "from")?, uint(msg, "to")?) {
                    Pending::Ready(Ok(p)) => {
                        let c = &self.conns[&conn];
                        c.queue(Out { kind: KIND_PEAKS, payload: wire::peaks_to(request, &p), continuous: false });
                    }
                    Pending::Ready(Err(e)) => self.conns[&conn].reply(request, Err(e)),
                    Pending::Waiting(w) => {
                        self.forwards.insert(w, Forward { conn, id: request, cleanup: None });
                    }
                }
                Ok(())
            }
            "gesture_begin" => {
                Self::need(role, Role::Control)?;
                let g = uint(msg, "g")?;
                // a gesture is a drag in progress: a client holds a few, never thousands
                if self.conns[&conn].gestures.len() >= MAX_GESTURES && !self.conns[&conn].gestures.contains_key(&g) {
                    return Err(Error::new("remote.limit.gestures"));
                }
                let gid = port.begin_gesture(self.named(conn, label(msg)?));
                let c = self.conns.get_mut(&conn).expect("present");
                if let Some(old) = c.gestures.insert(g, gid) {
                    port.gesture_cancel(old);
                }
                Ok(())
            }
            "gesture_apply" => {
                Self::need(role, Role::Control)?;
                let ops = c::ops_from(get(msg, "ops")?)?;
                let g = uint(msg, "g")?;
                let gid = self.conns[&conn].gestures.get(&g).ok_or_else(|| Error::new("doc.gesture.closed"))?;
                port.gesture_apply(gid, ops);
                self.sync(port);
                Ok(())
            }
            "gesture_commit" | "gesture_cancel" => {
                Self::need(role, Role::Control)?;
                let g = uint(msg, "g")?;
                let gid = self
                    .conns
                    .get_mut(&conn)
                    .expect("present")
                    .gestures
                    .remove(&g)
                    .ok_or_else(|| Error::new("doc.gesture.closed"))?;
                if t == "gesture_commit" {
                    port.gesture_commit(gid);
                } else {
                    port.gesture_cancel(gid);
                }
                self.sync(port);
                Ok(())
            }
            "param" => {
                Self::need(role, Role::Control)?;
                let node = c::id_from(get(msg, "node")?)?;
                let param = text(msg, "param")?.to_owned();
                let value = real(msg, "value")? as f32;
                if value.is_finite() {
                    self.params.retain(|(n, p, _)| !(*n == node && *p == param));
                    self.params.push((node, param, value));
                }
                Ok(())
            }
            // Live notes go through at once and in order (never coalesced like the parameter writes)
            "note_on" => {
                Self::need(role, Role::Control)?;
                let track = c::id_from(get(msg, "track")?)?;
                let key = u8::try_from(uint(msg, "key")?).map_err(|_| Error::new("remote.note.key"))?;
                let velocity = u8::try_from(uint(msg, "velocity")?).map_err(|_| Error::new("remote.note.velocity"))?;
                if key < 128 && (1..128).contains(&velocity) {
                    port.note_on(track, key, velocity);
                }
                Ok(())
            }
            "note_off" => {
                Self::need(role, Role::Control)?;
                let track = c::id_from(get(msg, "track")?)?;
                let key = u8::try_from(uint(msg, "key")?).map_err(|_| Error::new("remote.note.key"))?;
                if key < 128 {
                    port.note_off(track, key);
                }
                Ok(())
            }
            "all_notes_off" => {
                Self::need(role, Role::Control)?;
                port.all_notes_off(c::id_from(get(msg, "track")?)?);
                Ok(())
            }
            "cancel" => {
                Self::need(role, Role::Control)?;
                port.cancel(OperationId(uint(msg, "op")?));
                Ok(())
            }
            "set_ui" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let p = port.set_ui(c::path_from(get(msg, "path")?)?, get(msg, "value")?.clone());
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "midi_learn" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let button = c::button_from(msg.get("button"));
                let p = port.midi_learn_button(
                    c::map_target_from(get(msg, "target")?)?,
                    c::scope_from(get(msg, "scope")?)?,
                    button,
                );
                self.pending(port, conn, rid()?, p, |id| Ok(Value::int(id as i64)))
            }
            "cancel_learn" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                port.cancel_learn(uint(msg, "learn")?);
                Ok(())
            }
            "unmap" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let p = port.unmap(&c::map_target_from(get(msg, "target")?)?, c::scope_from(get(msg, "scope")?)?);
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "dismiss" => {
                gui_only(mode)?;
                port.dismiss_notice(uint(msg, "notice")?);
                Ok(())
            }
            "preview_play" => {
                Self::need(role, Role::Control)?;
                port.preview_play(EntryId(uint(msg, "entry")?), int(msg, "from")?);
                Ok(())
            }
            "preview_stop" => {
                Self::need(role, Role::Control)?;
                port.preview_stop();
                Ok(())
            }
            "watch" => {
                gui_only(mode)?;
                let target = c::target_from(get(msg, "target")?)?;
                let on = c::flag(msg, "on")?;
                let max = self.config.limits.max_watches;
                let c = self.conns.get_mut(&conn).expect("present");
                c.watches.retain(|(t, _)| *t != target);
                if on {
                    if c.watches.len() >= max {
                        return Err(Error::new("remote.limit.watches"));
                    }
                    let now = port.loading(&target);
                    if let Ok(tv) = c::target_to(&target) {
                        c.send_json(&Value::object([
                            ("t", Value::text("loading")),
                            ("target", tv),
                            ("value", c::loading_to(&now)),
                        ]));
                    }
                    c.watches.push((target, now));
                }
                Ok(())
            }
            "display" => {
                gui_only(mode)?;
                let node = c::id_from(get(msg, "node")?)?;
                let on = c::flag(msg, "on")?;
                let max = self.config.limits.max_displays;
                let c = self.conns.get_mut(&conn).expect("present");
                c.displays.retain(|n| *n != node);
                if on {
                    if c.displays.len() >= max {
                        return Err(Error::new("remote.limit.watches"));
                    }
                    c.displays.push(node);
                }
                Ok(())
            }
            "telemetry" => {
                // Up to 60 Hz (I-20.3); tools get at most 10 Hz (the stable subset's reduced rate)
                let hz = real(msg, "hz")?;
                let max = if mode == Mode::Gui { 60.0 } else { 10.0 };
                let only = match c::opt(msg, "nodes") {
                    Some(l) if l.is_list() => Some(l.items().map(c::id_from).collect::<Result<Vec<_>>>()?),
                    Some(_) => return Err(bad("nodes")),
                    None => None,
                };
                let c = self.conns.get_mut(&conn).expect("present");
                c.telemetry = (hz > 0.0).then(|| (Duration::from_secs_f64(1.0 / hz.min(max)), only));
                Ok(())
            }
            // Files: uploads for importing, projects by name (I-20.3)
            "upload_begin" => {
                Self::need(role, Role::Control)?;
                let upload = uint(msg, "upload")?;
                let size = uint(msg, "size")?;
                let limits = self.config.limits;
                if size > limits.max_upload {
                    return Err(Error::new("remote.upload.too_big").arg("max", limits.max_upload as i64));
                }
                let dir = self.config.uploads.clone();
                let hash = text(msg, "hash")?;
                {
                    let c = self.conns.get(&conn).expect("present");
                    if !c.uploads.contains_key(&upload) && c.uploads.len() >= limits.max_uploads {
                        return Err(Error::new("remote.limit.uploads"));
                    }
                }
                // A6: the quota covers every client together. An upload begun again on the same id replaces its
                // old entry, so that one is not counted twice
                let outstanding: u64 = self
                    .conns
                    .iter()
                    .flat_map(|(cid, c)| c.uploads.iter().map(move |(uid, u)| (*cid == conn && *uid == upload, u)))
                    .filter(|(same, _)| !same)
                    .map(|(_, u)| u.size.saturating_sub(u.have))
                    .sum();
                let open: Vec<String> =
                    self.conns.values().flat_map(|c| c.uploads.values().map(|u| u.hash.clone())).collect();
                let quota = self.config.quota;
                let stored = files::prune_and_measure(&dir, &quota, &open);
                let remaining = size - files::part_len(&dir, hash, size);
                files::quota_verdict(&quota, outstanding, remaining, stored, files::free_space(&dir))?;
                let c = self.conns.get_mut(&conn).expect("present");
                let mut u = files::Upload::begin(&dir, hash, size, text(msg, "ext")?)?;
                u.purpose = purpose_from(msg)?;
                let have = u.have;
                c.uploads.insert(upload, u);
                c.send_json(&Value::object([
                    ("t", Value::text("upload_have")),
                    ("upload", c::int_value(upload)?),
                    ("have", c::int_value(have)?),
                ]));
                Ok(())
            }
            "upload_end" => {
                Self::need(role, Role::Control)?;
                let upload = uint(msg, "upload")?;
                let request = rid()?;
                let u = self
                    .conns
                    .get_mut(&conn)
                    .expect("present")
                    .uploads
                    .remove(&upload)
                    .ok_or_else(|| Error::new("remote.upload.unknown"))?;
                let purpose = u.purpose.clone();
                let rx = u.finish()?;
                self.verifying.push((conn, request, purpose, rx));
                Ok(())
            }
            // A file the server already has (a library entry): imported from its own disk, nothing uploaded; the
            // path must be one the client may read (I-20.6)
            "import_server" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let path = text(msg, "path")?;
                let projects = projects_folder(port);
                let library = port.library_roots();
                let roots = files::Roots { projects: &projects, uploads: &self.config.uploads, library: &library };
                if !files::readable(&roots, path) {
                    return Err(Error::new("remote.project.outside").arg("path", path));
                }
                let p = port.import(PathBuf::from(path));
                self.pending(port, conn, rid()?, p, |r| Ok(c::resource_to(&r)))
            }
            // A copy of a file of the projects folder's tree (an export's result): chunked from an offset (resumable),
            // checked against the whole file's hash by the client; read on a thread of its own, written by the
            // connection's writer thread, so the session never waits for it or for a slow client
            "download_begin" => {
                Self::need(role, Role::Control)?;
                gui_only(mode)?;
                let download = uint(msg, "download")?;
                let file = text(msg, "file")?;
                let offset = uint(msg, "offset")?;
                if !files::inside_tree(&projects_folder(port), file) {
                    return Err(Error::new("remote.project.outside").arg("path", file));
                }
                let max = self.config.limits.max_downloads;
                let c = self.conns.get_mut(&conn).expect("present");
                c.downloads.retain(|_, d| !d.done.load(Ordering::Acquire));
                if let Some(old) = c.downloads.remove(&download) {
                    old.stop.store(true, Ordering::Release);
                }
                self.held.retain(|h| !(h.conn == conn && h.download == download));
                let c = self.conns.get_mut(&conn).expect("present");
                if c.downloads.len() + self.held.iter().filter(|h| h.conn == conn).count() >= max {
                    return Err(Error::new("remote.limit.downloads"));
                }
                // The file may still be being written by an operation of the core (an export): wait for those
                // that run now (a scan of the library does not write it)
                let waiting_on = running_operations(port);
                let held = Held { conn, download, file: PathBuf::from(file), offset, waiting_on };
                if held.waiting_on.is_empty() {
                    self.start_download(held);
                } else {
                    self.held.push(held);
                }
                Ok(())
            }
            "download_cancel" => {
                let download = uint(msg, "download")?;
                self.held.retain(|h| !(h.conn == conn && h.download == download));
                if let Some(d) = self.conns.get_mut(&conn).and_then(|c| c.downloads.remove(&download)) {
                    d.stop.store(true, Ordering::Release);
                }
                Ok(())
            }
            "project_list" => {
                let projects = projects_folder(port);
                let recent = port.status().get("recent").cloned().unwrap_or_else(Value::empty_list);
                self.listing.push((conn, rid()?, recent, files::list_projects(&projects)));
                Ok(())
            }
            "project_open" | "project_new" | "project_save_as" => {
                Self::need(role, Role::Admin)?;
                let folder = files::project_folder(&projects_folder(port), text(msg, "name")?)?;
                let action = match t {
                    "project_open" => "project.open",
                    "project_new" => "project.new",
                    _ => "project.save_as",
                };
                let params = Value::object([("folder", Value::text(folder.display().to_string()))]);
                let p = port.run_action(ActionId::from(action), params);
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            "project_save" | "project_close" => {
                Self::need(role, Role::Admin)?;
                let action = if t == "project_save" { "project.save" } else { "project.close" };
                let p = port.run_action(ActionId::from(action), Value::NULL);
                self.pending(port, conn, rid()?, p, |()| Ok(Value::NULL))
            }
            // The stable subset's reading (tools have no mirror)
            "find" => {
                let node = c::id_from(get(msg, "node")?)?;
                let v = port.find(node).unwrap_or(Value::NULL);
                self.answer(conn, rid()?, Ok(v))
            }
            "get" => {
                let path = c::path_from(get(msg, "path")?)?;
                let v = port.root().at_path(&path).cloned().unwrap_or(Value::NULL);
                self.answer(conn, rid()?, Ok(v))
            }
            "health" => {
                let tel = port.telemetry();
                let v = Value::object([
                    ("program", Value::text(PROGRAM)),
                    ("protocol", Value::int(PROTOCOL)),
                    ("server", Value::text(self.config.name.as_str())),
                    ("clients", Value::int(self.clients() as i64)),
                    ("modified", Value::bool(port.modified())),
                    ("playing", Value::bool(tel.position.playing)),
                    ("recording", Value::bool(tel.position.recording)),
                    ("xruns", Value::int(i64::from(tel.xruns))),
                ]);
                self.answer(conn, rid()?, Ok(v))
            }
            _ => Err(Error::new("remote.unknown_message").arg("t", t)),
        }
    }

    fn upload_chunk(&mut self, conn: u64, payload: &[u8]) -> Result<()> {
        let (upload, offset, data) = wire::upload_from(payload)?;
        let c = self.conns.get_mut(&conn).ok_or_else(|| Error::new("remote.upload.unknown"))?;
        if c.role < Role::Control {
            return Err(Error::new("remote.forbidden"));
        }
        let u = c.uploads.get_mut(&upload).ok_or_else(|| Error::new("remote.upload.unknown"))?;
        if let Err(e) = u.write(offset, data) {
            // A broken upload starts over from what the file has
            c.uploads.remove(&upload);
            return Err(e);
        }
        let have = u.have;
        c.send_json(&Value::object([
            ("t", Value::text("upload_ack")),
            ("upload", c::int_value(upload)?),
            ("have", c::int_value(have)?),
        ]));
        Ok(())
    }

    /// Uploads checked (then imported) and project listings made, off the main thread
    fn files(&mut self, port: &mut dyn CorePort) {
        let mut checked = Vec::new();
        self.verifying.retain(|(conn, request, purpose, rx)| match rx.try_recv() {
            Ok(r) => {
                checked.push((*conn, *request, purpose.clone(), r));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                checked.push((*conn, *request, purpose.clone(), Err(Error::new("remote.upload.lost"))));
                false
            }
        });
        for (conn, request, purpose, r) in checked {
            match r {
                Err(e) => {
                    if let Some(c) = self.conns.get(&conn) {
                        c.reply(request, Err(e));
                    }
                }
                // A file for an action (a MIDI file, a wave, a tuning): the action takes the upload's path, which
                // only the server knows; the file stays for the action's operation to read (the folder is swept)
                Ok(path) if !purpose.is_null() => {
                    let (action, params) = match action_for(&purpose, &path) {
                        Ok(a) => a,
                        Err(e) => {
                            if let Some(c) = self.conns.get(&conn) {
                                c.reply(request, Err(e));
                            }
                            continue;
                        }
                    };
                    let p = port.run_action(ActionId::from(action), params);
                    let _ = self.pending(port, conn, request, p, |()| Ok(Value::NULL));
                }
                Ok(path) => match port.import(path.clone()) {
                    Pending::Ready(r) => {
                        let _ = std::fs::remove_file(&path);
                        self.sync(port);
                        if let Some(c) = self.conns.get(&conn) {
                            c.reply(request, r.map(|res| c::resource_to(&res)));
                        }
                    }
                    Pending::Waiting(w) => {
                        self.forwards.insert(w, Forward { conn, id: request, cleanup: Some(path) });
                    }
                },
            }
        }
        let mut listed = Vec::new();
        self.listing.retain(|(conn, request, recent, rx)| match rx.try_recv() {
            Ok(r) => {
                listed.push((*conn, *request, recent.clone(), r));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        for (conn, request, recent, r) in listed {
            if let Some(c) = self.conns.get(&conn) {
                c.reply(
                    request,
                    r.map(|names| {
                        Value::object([
                            ("projects", Value::list(names.into_iter().map(Value::text))),
                            ("recent", recent),
                        ])
                    }),
                );
            }
        }
    }

    /// A step's label with the name of the client that made it (I-20.5: one history, each step named)
    fn named(&self, conn: u64, label: Label) -> Label {
        let name = self.conns.get(&conn).map(|c| c.name.clone()).unwrap_or_default();
        label.arg("client", name)
    }

    fn answer(&mut self, conn: u64, id: u64, r: Result<Value>) -> Result<()> {
        self.conns[&conn].reply(id, r);
        Ok(())
    }

    /// Answers a port result now, or later when the port finishes it. A change is mirrored before its answer
    fn pending<T>(
        &mut self,
        port: &mut dyn CorePort,
        conn: u64,
        id: u64,
        p: Pending<T>,
        to: impl FnOnce(T) -> Result<Value>,
    ) -> Result<()> {
        match p {
            Pending::Ready(r) => {
                self.sync(port);
                let v = r.and_then(to);
                self.conns[&conn].reply(id, v);
            }
            Pending::Waiting(w) => {
                self.forwards.insert(w, Forward { conn, id, cleanup: None });
            }
        }
        Ok(())
    }
}

/// What an upload is for, as the client said it (`use`): checked and kept as a small value (null: an audio import)
fn purpose_from(msg: &Value) -> Result<Value> {
    let Some(u) = msg.get("use").filter(|u| !u.is_null()) else { return Ok(Value::NULL) };
    let kind = text(u, "kind")?;
    let ok = match kind {
        "midi" => Value::object([("kind", Value::text("midi")), ("at", Value::int(int(u, "at")?.max(0)))]),
        "field" => {
            let node = c::id_from(get(u, "node")?)?;
            Value::object([
                ("kind", Value::text("field")),
                ("node", c::id_to(node)),
                ("field", Value::text(text(u, "field")?)),
            ])
        }
        "tuning" => Value::object([
            ("kind", Value::text("tuning")),
            ("track", c::id_to(c::id_from(get(u, "track")?)?)),
            ("keymap", Value::bool(c::flag(u, "keymap")?)),
        ]),
        _ => return Err(bad("use")),
    };
    Ok(ok)
}

/// The action an upload's purpose runs, with the upload's path as its file
fn action_for(purpose: &Value, path: &std::path::Path) -> Result<(&'static str, Value)> {
    let file = Value::text(path.display().to_string());
    Ok(match text(purpose, "kind")? {
        "midi" => ("midi.import", Value::object([("path", file), ("at", Value::int(int(purpose, "at")?))])),
        "field" => (
            "plugin.load_into_field",
            Value::object([
                ("path", file),
                ("node", Value::text(c::id_from(get(purpose, "node")?)?.to_string())),
                ("field", Value::text(text(purpose, "field")?)),
            ]),
        ),
        "tuning" => (
            if c::flag(purpose, "keymap")? { "tuning.set_keymap" } else { "tuning.set_scale" },
            Value::object([("path", file), ("track", Value::text(c::id_from(get(purpose, "track")?)?.to_string()))]),
        ),
        _ => return Err(bad("use")),
    })
}

/// The projects folder, from the preferences (I-16)
fn projects_folder(port: &dyn CorePort) -> String {
    port.preferences().get("projectsFolder").and_then(Value::as_text).unwrap_or("").to_owned()
}

fn label(msg: &Value) -> Result<Label> {
    c::label_from(get(msg, "label")?)
}

fn finished_value(f: Finished) -> Result<Value> {
    match f {
        Finished::Applied(r) => r.and_then(|a| c::applied_to(&a)),
        Finished::Done(r) => r.map(|()| Value::NULL),
        Finished::Peaks(r) => r.map(|_| Value::NULL),
        Finished::Devices(r) => r.map(|d| Value::list(d.iter().map(c::device_to))),
        Finished::Entries(r) => r.and_then(|e| c::entries_to(&e)),
        Finished::Preview(r) => r.and_then(|p| c::preview_to(&p)),
        Finished::Imported(r) => r.map(|res| c::resource_to(&res)),
        Finished::Learned(r) => r.map(|id| Value::int(id as i64)),
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for c in self.conns.values() {
            c.stream.shutdown();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        if let Some(p) = &self.config.socket {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::mpsc::RecvTimeoutError;

    fn pair() -> (std::net::TcpStream, std::net::TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (client, l.accept().unwrap().0)
    }

    #[test]
    fn a_big_frame_before_the_hello_closes_the_connection() {
        let (mut client, server) = pair();
        let (tx, rx) = sync_channel(16);
        let live = Arc::new(AtomicUsize::new(0));
        spawn_conn(1, Stream::Tcp(server), false, ClientLimits::default(), tx, live.clone()).unwrap();
        let open = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // The header of a 1 MiB frame: far over what a hello needs
        client.write_all(&(1u32 << 20).to_le_bytes()).unwrap();
        client.write_all(&[wire::KIND_JSON]).unwrap();
        // The reader refuses it and its inbox closes with nothing in it
        let mut closed = false;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            match open.inbox.recv_timeout(Duration::from_millis(50)) {
                Err(RecvTimeoutError::Disconnected) => {
                    closed = true;
                    break;
                }
                Ok(_) => panic!("no frame was to come"),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        assert!(closed);
        assert_eq!(live.load(Ordering::Acquire), 0);
    }

    #[test]
    fn a_reader_that_is_not_served_stops_reading() {
        // The backpressure: past the inbox's bytes the reader waits, so the sender's socket fills up
        let (mut client, server) = pair();
        let (tx, rx) = sync_channel(16);
        let live = Arc::new(AtomicUsize::new(0));
        let limits = ClientLimits { max_inbox_bytes: 1 << 10, ..ClientLimits::default() };
        spawn_conn(1, Stream::Tcp(server), false, limits, tx, live).unwrap();
        let open = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        open.ready.store(true, Ordering::Release);
        let frame = |n: usize| {
            let mut v = (n as u32).to_le_bytes().to_vec();
            v.push(wire::KIND_JSON);
            v.extend(std::iter::repeat_n(b' ', n));
            v
        };
        for _ in 0..8 {
            client.write_all(&frame(600)).unwrap();
        }
        std::thread::sleep(Duration::from_millis(300));
        // Two frames passed the limit (the check is before each); the rest wait in the socket
        let mut taken = 0;
        while open.inbox.try_recv().is_ok() {
            taken += 1;
        }
        assert!((1..=3).contains(&taken), "{taken}");
    }
}
