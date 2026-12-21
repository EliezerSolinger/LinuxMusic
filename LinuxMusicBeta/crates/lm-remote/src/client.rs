//! The `RemotePort` (I-15): the interface's `CorePort` over the network. It keeps a mirror of the tree (an lm-doc
//! `Document` in mirror mode, updated by the server's differences and diffs), so reading and the feeds are local and
//! immediate; changes answer `Pending::Waiting` and their results come in later pumps (`finished`); gestures and
//! parameter writes never wait for anyone.
//!
//! A dropped connection is retried in the background, with a growing pause (100 ms to 2 s); the mirror is resynced
//! from the new snapshot and the feeds get the difference as one diff. A version mismatch is a clear, final error
//! (`remote.version_mismatch`, with both versions).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lm_base::{Error, Label, OperationId, Result};
use lm_doc::{Diff, Document, Feed, GestureId, Options, Topic};
use lm_port::{
    ActionId, Applied, BrowseEntry, BrowsePage, CorePort, DeviceInfo, DisplayView, EditOp, EntryId, Finished, Loading,
    Notice, OperationInfo, PeakBlock, Pending, Position, Preview, RecordingTake, RequestId, Target, TelemetryView,
};
use lm_state::{NodeId, PathStep, Resource, SchemaRegistry, Value};

use crate::codec::{self as c, bad, get, text};
use crate::delta;
use crate::proto::{BUILD, PROGRAM, PROTOCOL, Role, Stream};
use crate::wire::{self, Frame, KIND_DISPLAY, KIND_JSON, KIND_PEAKS, KIND_TELEMETRY};

/// Where the server is
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    #[cfg(unix)]
    Unix(PathBuf),
    /// `host:port` (through an SSH tunnel to reach another machine, decisoes-autonomas.md)
    Tcp(String),
}

/// How the RemotePort connects
#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub endpoint: Endpoint,
    pub token: Option<String>,
    pub name: String,
    /// The role asked for (the server grants at most the token's)
    pub role: Role,
    /// The project's schemas (the same program on both ends, so the same registry)
    pub schemas: Arc<SchemaRegistry>,
    /// Telemetry frames per second asked (up to 60)
    pub telemetry_hz: f64,
    /// Where peak blocks are kept forever, by resource hash (I-20.4); `None`: in memory only
    pub peaks_cache: Option<PathBuf>,
    /// How long a handshake may take
    pub timeout: Duration,
    /// A loading or a display nobody has read for this long is no longer watched (a window that closed)
    pub idle_watch: Duration,
}

impl ClientConfig {
    pub fn new(endpoint: Endpoint, schemas: Arc<SchemaRegistry>) -> Self {
        Self {
            endpoint,
            token: None,
            name: "lm-gui".into(),
            role: Role::Admin,
            schemas,
            telemetry_hz: 30.0,
            peaks_cache: None,
            timeout: Duration::from_secs(10),
            idle_watch: IDLE_WATCH,
        }
    }
}

/// The connection's state, for the interface's indicator
#[derive(Clone, Debug, PartialEq)]
pub enum Connection {
    Connected {
        role: Role,
        server: String,
    },
    /// Lost; retrying in the background
    Reconnecting {
        since: Instant,
        attempts: u32,
        last: Error,
    },
    /// Given up: a refusal that retrying cannot change (version, authentication)
    Failed(Error),
}

enum Incoming {
    Frame(Frame),
    Closed(Error),
}

struct Live {
    out: Sender<(u8, Vec<u8>)>,
    incoming: Receiver<Incoming>,
    stream: Stream,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stream.shutdown();
    }
}

struct Welcome {
    live: Live,
    role: Role,
    server: String,
    snapshot: Value,
    /// The handshake's and the snapshot's bytes
    bytes: u64,
}

/// The bytes received, by kind (I-20.8's measures), frames' headers included
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// The handshakes and the snapshots (one per connection)
    pub snapshots: u64,
    /// The other JSON messages: tree updates, answers, session state
    pub messages: u64,
    pub peaks: u64,
    pub telemetry: u64,
    pub displays: u64,
    /// The bytes of downloaded files
    pub downloads: u64,
}

impl Traffic {
    pub fn total(&self) -> u64 {
        self.snapshots + self.messages + self.peaks + self.telemetry + self.displays + self.downloads
    }
}

/// The sizes of the collections of a [`RemotePort`]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub loadings: usize,
    pub displays: usize,
    pub peaks: usize,
    pub peaks_bytes: usize,
    pub requests: usize,
    pub uploads: usize,
    pub downloads: usize,
    pub finished: usize,
    pub values: usize,
    pub notices: usize,
    pub midi_activity: usize,
}

/// What a request was, to make its result
#[derive(Clone, Copy, Debug)]
enum Kind {
    Applied,
    Done,
    Peaks,
    Devices,
    Entries,
    Preview,
    Ping,
    Imported,
    /// `midi_learn`: the learn's number
    Learned,
    /// A plain value (the project list): collected by `values`
    Value,
    /// A download: its answer is the local copy, checked
    Download,
}

/// An upload for an import (I-20.3): its thread reads the file, sends it in chunks within a window of what the
/// server acknowledged, and asks for the import at the end. A reconnection starts a new thread from what the
/// server already has
struct UploadJob {
    path: PathBuf,
    ext: String,
    /// What the file is for (null: an audio import)
    purpose: Value,
    started: Instant,
    /// The file's BLAKE3 (hex) and size, worked out once
    hash: Mutex<Option<(String, u64)>>,
    acked: AtomicU64,
    known: AtomicBool,
    /// One number per attempt (M6): a thread runs only while the job's generation is the one it was started with, so
    /// a thread that has not yet seen a disconnection can never overlap the one a reconnection starts
    generation: AtomicU64,
    error: Mutex<Option<Error>>,
}

impl UploadJob {
    /// Ends the running thread, and any older one, for good
    fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    fn stopped(&self, generation: u64) -> bool {
        self.generation.load(Ordering::Acquire) != generation
    }
}

/// Bytes of an upload in flight beyond what the server acknowledged
const UPLOAD_WINDOW: u64 = 8 << 20;
const UPLOAD_CHUNK: usize = 256 << 10;

fn upload_thread(id: u64, job: Arc<UploadJob>, generation: u64, out: Sender<(u8, Vec<u8>)>) {
    let fail = |e: Error| {
        *job.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(e);
    };
    let io = |e: std::io::Error| Error::new("remote.upload.read").arg("error", e.to_string());
    // The hash first (once)
    let known = job.hash.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let (hash, size) = match known {
        Some(h) => h,
        None => {
            let r = (|| -> Result<(String, u64)> {
                let mut f = File::open(&job.path).map_err(io)?;
                let mut h = blake3::Hasher::new();
                let mut buf = vec![0u8; 1 << 20];
                let mut size = 0u64;
                loop {
                    if job.stopped(generation) {
                        return Err(Error::new("remote.disconnected"));
                    }
                    let n = f.read(&mut buf).map_err(io)?;
                    if n == 0 {
                        break;
                    }
                    size += n as u64;
                    h.update(&buf[..n]);
                }
                Ok((h.finalize().to_hex().to_string(), size))
            })();
            match r {
                Ok(h) => {
                    *job.hash.lock().unwrap_or_else(PoisonError::into_inner) = Some(h.clone());
                    h
                }
                Err(e) if e.key() == "remote.disconnected" => return,
                Err(e) => return fail(e),
            }
        }
    };
    let begin = Value::object([
        ("t", Value::text("upload_begin")),
        // The request id too: a refusal (quota, limits) answers the import instead of leaving it waiting
        ("id", Value::int(id as i64)),
        ("upload", Value::int(id as i64)),
        ("hash", Value::text(hash.as_str())),
        ("size", Value::int(i64::try_from(size).unwrap_or(i64::MAX))),
        ("ext", Value::text(job.ext.as_str())),
    ]);
    let begin = if job.purpose.is_null() { begin } else { begin.with("use", job.purpose.clone()) };
    let Ok(p) = wire::json(&begin) else { return };
    if out.send((KIND_JSON, p)).is_err() {
        return;
    }
    while !job.known.load(Ordering::Acquire) {
        if job.stopped(generation) {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut f = match File::open(&job.path) {
        Ok(f) => f,
        Err(e) => return fail(io(e)),
    };
    let mut offset = job.acked.load(Ordering::Acquire);
    if let Err(e) = f.seek(SeekFrom::Start(offset)) {
        return fail(io(e));
    }
    let mut buf = vec![0u8; UPLOAD_CHUNK];
    while offset < size {
        if job.stopped(generation) {
            return;
        }
        if offset - job.acked.load(Ordering::Acquire).min(offset) >= UPLOAD_WINDOW {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let want = UPLOAD_CHUNK.min((size - offset) as usize);
        if let Err(e) = f.read_exact(&mut buf[..want]) {
            return fail(io(e));
        }
        if out.send((wire::KIND_UPLOAD, wire::upload_to(id, offset, &buf[..want]))).is_err() {
            return;
        }
        offset += want as u64;
    }
    while job.acked.load(Ordering::Acquire) < size {
        if job.stopped(generation) {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let end = Value::object([
        ("t", Value::text("upload_end")),
        ("id", Value::int(id as i64)),
        ("upload", Value::int(id as i64)),
    ]);
    if let Ok(p) = wire::json(&end) {
        let _ = out.send((KIND_JSON, p));
    }
}

/// Something the interface watches through the server (a loading, a plugin's display): the value, and when the interface
/// last looked at it. A watch nobody has read for `IDLE_WATCH` is dropped on both ends: a window that closed, a clip that
/// scrolled away
struct Watched<T> {
    value: T,
    read: std::cell::Cell<Instant>,
}

impl<T> Watched<T> {
    fn new(value: T) -> Self {
        Self { value, read: std::cell::Cell::new(Instant::now()) }
    }
}

const IDLE_WATCH: Duration = Duration::from_secs(20);
const SWEEP_EVERY: Duration = Duration::from_secs(5);
/// The peak blocks kept in memory (the server has them all): a thin client has little of it
const PEAKS_MEMORY: usize = 48 << 20;

/// The operations of the transfers have ids above this (the server's are small numbers)
const TRANSFER_OP: u64 = 1 << 62;
/// The link notices have ids above this (the core's notices count up from 1)
const LINK_NOTICE: u64 = 1 << 62;

/// A download (I-20.3): a thread writes `<to>.part` as chunks come, and when all arrived checks the BLAKE3 of the whole
/// file against the server's and renames it. A dropped connection resumes from what the `.part` holds
struct DownloadJob {
    file: String,
    to: PathBuf,
    part: PathBuf,
    started: Instant,
    /// From the server's `download_info` of this attempt
    size: Option<u64>,
    /// Where this attempt began, and the position the next chunk must have
    offset: u64,
    received: u64,
    tx: Option<Sender<Dl>>,
    thread: Option<std::thread::JoinHandle<()>>,
    written: Arc<AtomicU64>,
    result: Arc<Mutex<Option<Result<()>>>>,
    /// A copy resumed from an old `.part` that did not match is started over once
    restarted: bool,
}

enum Dl {
    Info { offset: u64, hash: String },
    Chunk(u64, Vec<u8>),
    Finish,
}

fn download_thread(
    part: PathBuf,
    to: PathBuf,
    rx: Receiver<Dl>,
    written: Arc<AtomicU64>,
    result: Arc<Mutex<Option<Result<()>>>>,
) {
    let io = |e: std::io::Error| Error::new("remote.download.write").arg("error", e.to_string());
    let run = || -> Result<bool> {
        use std::io::Write;
        let mut file: Option<File> = None;
        let mut hash = String::new();
        for m in rx {
            match m {
                Dl::Info { offset, hash: h } => {
                    if let Some(dir) = part.parent() {
                        std::fs::create_dir_all(dir).map_err(io)?;
                    }
                    let f = std::fs::OpenOptions::new()
                        .create(true)
                        .read(true)
                        .write(true)
                        .truncate(false)
                        .open(&part)
                        .map_err(io)?;
                    // what the part holds past the offset is not trusted
                    f.set_len(offset).map_err(io)?;
                    let mut f = f;
                    f.seek(SeekFrom::Start(offset)).map_err(io)?;
                    written.store(offset, Ordering::Release);
                    hash = h;
                    file = Some(f);
                }
                Dl::Chunk(at, data) => {
                    let f = file.as_mut().ok_or_else(|| Error::new("remote.download.order"))?;
                    if at != written.load(Ordering::Acquire) {
                        return Err(Error::new("remote.download.order"));
                    }
                    f.write_all(&data).map_err(io)?;
                    written.fetch_add(data.len() as u64, Ordering::AcqRel);
                }
                Dl::Finish => {
                    drop(file.take());
                    let mut f = File::open(&part).map_err(io)?;
                    let mut h = blake3::Hasher::new();
                    let mut buf = vec![0u8; 1 << 20];
                    loop {
                        let n = f.read(&mut buf).map_err(io)?;
                        if n == 0 {
                            break;
                        }
                        h.update(&buf[..n]);
                    }
                    if h.finalize().to_hex().as_str() != hash {
                        let _ = std::fs::remove_file(&part);
                        return Err(Error::new("remote.download.hash_mismatch"));
                    }
                    std::fs::rename(&part, &to).map_err(io)?;
                    return Ok(true);
                }
            }
        }
        // the sender went away (a lost connection): the part stays for the resume
        Ok(false)
    };
    match run() {
        Ok(true) => *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(Ok(())),
        Ok(false) => {}
        Err(e) => *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(Err(e)),
    }
}

fn open(endpoint: &Endpoint, timeout: Duration) -> Result<Stream> {
    let e = |e: std::io::Error| Error::new("remote.connect").arg("error", e.to_string());
    match endpoint {
        #[cfg(unix)]
        Endpoint::Unix(p) => Ok(Stream::Unix(UnixStream::connect(p).map_err(e)?)),
        Endpoint::Tcp(addr) => {
            let addrs: Vec<SocketAddr> = addr.to_socket_addrs().map_err(e)?.collect();
            let mut last = Error::new("remote.connect").arg("error", "no address");
            for a in addrs {
                match TcpStream::connect_timeout(&a, timeout) {
                    Ok(s) => {
                        let _ = s.set_nodelay(true);
                        return Ok(Stream::Tcp(s));
                    }
                    Err(err) => last = e(err),
                }
            }
            Err(last)
        }
    }
}

/// Connects and shakes hands (blocking, bounded by the config's timeout)
fn handshake(cfg: &ClientConfig) -> Result<Welcome> {
    let mut stream = open(&cfg.endpoint, cfg.timeout)?;
    stream.set_read_timeout(Some(cfg.timeout));
    let mut hello = Value::object([
        ("t", Value::text("hello")),
        ("protocol", Value::int(PROTOCOL)),
        ("program", Value::text(PROGRAM)),
        ("build", Value::text(BUILD)),
        ("mode", Value::text("gui")),
        ("name", Value::text(cfg.name.as_str())),
        ("role", Value::text(cfg.role.key())),
    ]);
    if let Some(t) = &cfg.token {
        hello = hello.with("token", Value::text(t.as_str()));
    }
    wire::write_frame(&mut stream, KIND_JSON, &wire::json(&hello)?)?;
    let mut bytes = 0u64;
    let mut read = |s: &mut Stream| -> Result<Value> {
        let f = wire::read_frame(s, wire::MAX_FRAME_FROM_SERVER)?;
        bytes += f.payload.len() as u64 + 5;
        if f.kind != KIND_JSON {
            return Err(bad("handshake"));
        }
        wire::parse_json(&f.payload)
    };
    let w = read(&mut stream)?;
    match text(&w, "t")? {
        "welcome" => {}
        "refused" => return Err(c::error_from(get(&w, "error")?)?),
        _ => return Err(bad("handshake")),
    }
    let role = Role::parse(text(&w, "role")?).ok_or_else(|| bad("role"))?;
    let server = text(&w, "server")?.to_owned();
    let snapshot = read(&mut stream)?;
    if text(&snapshot, "t")? != "snapshot" {
        return Err(bad("snapshot"));
    }
    stream.set_read_timeout(None);
    // The threads
    let (in_tx, in_rx) = channel::<Incoming>();
    let (out_tx, out_rx) = channel::<(u8, Vec<u8>)>();
    let mut reader = stream.try_clone()?;
    let mut writer = stream.try_clone()?;
    let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
        std::thread::Builder::new()
            .name(name.into())
            .spawn(f)
            .map_err(|e| Error::new("remote.io").arg("error", e.to_string()))
    };
    spawn(
        "lm-remote-client-in",
        Box::new(move || {
            loop {
                match wire::read_frame(&mut reader, wire::MAX_FRAME_FROM_SERVER) {
                    Ok(f) => {
                        if in_tx.send(Incoming::Frame(f)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = in_tx.send(Incoming::Closed(e));
                        return;
                    }
                }
            }
        }),
    )?;
    spawn(
        "lm-remote-client-out",
        Box::new(move || {
            while let Ok((kind, payload)) = out_rx.recv() {
                if wire::write_frame(&mut writer, kind, &payload).is_err() {
                    writer.shutdown();
                    return;
                }
            }
        }),
    )?;
    Ok(Welcome { live: Live { out: out_tx, incoming: in_rx, stream }, role, server, snapshot, bytes })
}

/// Asks a server to stop, as an external tool does (the stable subset's handshake, which does not need the same build):
/// for a server left running by an earlier build that the interface cannot talk to. Needs the admin role (the machine's
/// own socket has it). A server too old to know `app.shutdown` answers an error
pub fn shutdown_server(endpoint: &Endpoint, token: Option<&str>) -> Result<()> {
    let timeout = Duration::from_secs(10);
    let mut stream = open(endpoint, timeout)?;
    stream.set_read_timeout(Some(timeout));
    let mut hello = Value::object([
        ("t", Value::text("hello")),
        ("protocol", Value::int(PROTOCOL)),
        ("program", Value::text(PROGRAM)),
        ("mode", Value::text("tool")),
        ("tool_api", Value::int(crate::proto::TOOL_APIS[0])),
        ("name", Value::text("stop")),
        ("role", Value::text(Role::Admin.key())),
    ]);
    if let Some(t) = token {
        hello = hello.with("token", Value::text(t));
    }
    wire::write_frame(&mut stream, KIND_JSON, &wire::json(&hello)?)?;
    let read = |s: &mut Stream| -> Result<Value> {
        let f = wire::read_frame(s, wire::MAX_FRAME_FROM_SERVER)?;
        wire::parse_json(&f.payload)
    };
    let w = read(&mut stream)?;
    match text(&w, "t")? {
        "welcome" => {}
        "refused" => return Err(c::error_from(get(&w, "error")?)?),
        _ => return Err(bad("handshake")),
    }
    let ask = Value::object([
        ("t", Value::text("run_action")),
        ("id", Value::int(1)),
        ("action", Value::text("app.shutdown")),
        ("params", Value::NULL),
    ]);
    wire::write_frame(&mut stream, KIND_JSON, &wire::json(&ask)?)?;
    loop {
        let m = read(&mut stream)?;
        if text(&m, "t")? == "done" {
            return match m.get("err") {
                Some(e) => Err(c::error_from(e)?),
                None => Ok(()),
            };
        }
    }
}

/// What `probe_server` found
#[derive(Clone, Debug, PartialEq)]
pub struct Probed {
    /// The server's name
    pub server: String,
    /// The server's build id (`BUILD`): the window connects to it only when it is its own
    pub build: String,
    /// The handshake's round trip (the connection's latency, without the server's work), and the time to connect
    pub round_trip: Duration,
    pub connect: Duration,
}

/// Looks at a server as an external tool does (the stable subset's handshake, with the observer role, which needs no
/// admin and does not need the same build): is it there, who is it, how far. Blocking, bounded by 5 s: run it on a thread
pub fn probe_server(endpoint: &Endpoint, token: Option<&str>) -> Result<Probed> {
    let timeout = Duration::from_secs(5);
    let began = std::time::Instant::now();
    let mut stream = open(endpoint, timeout)?;
    let connect = began.elapsed();
    stream.set_read_timeout(Some(timeout));
    let mut hello = Value::object([
        ("t", Value::text("hello")),
        ("protocol", Value::int(PROTOCOL)),
        ("program", Value::text(PROGRAM)),
        ("mode", Value::text("tool")),
        ("tool_api", Value::int(crate::proto::TOOL_APIS[0])),
        ("name", Value::text("probe")),
        ("role", Value::text(Role::Observe.key())),
    ]);
    if let Some(t) = token {
        hello = hello.with("token", Value::text(t));
    }
    let asked = std::time::Instant::now();
    wire::write_frame(&mut stream, KIND_JSON, &wire::json(&hello)?)?;
    let f = wire::read_frame(&mut stream, wire::MAX_FRAME_FROM_SERVER)?;
    let round_trip = asked.elapsed();
    let w = wire::parse_json(&f.payload)?;
    match text(&w, "t")? {
        "welcome" => Ok(Probed {
            server: w.get("server").and_then(Value::as_text).unwrap_or("").to_owned(),
            build: w.get("build").and_then(Value::as_text).unwrap_or("").to_owned(),
            round_trip,
            connect,
        }),
        "refused" => Err(c::error_from(get(&w, "error")?)?),
        _ => Err(bad("handshake")),
    }
}

fn final_error(e: &Error) -> bool {
    e.key() == "remote.version_mismatch" || e.key().starts_with("remote.auth")
}

/// The port over the network
pub struct RemotePort {
    cfg: ClientConfig,
    live: Option<Live>,
    /// The way for the MIDI devices of this machine to the server (`midi_forward`), following the connection
    midi: crate::midi::MidiForward,
    connection: Connection,
    retry: Option<(Instant, Receiver<Result<Welcome>>)>,
    /// When the reconnect thread could not be spawned: try again then (M7), the connection stays `Reconnecting`
    respawn_at: Option<Instant>,
    doc: Document,
    modified: bool,
    can_undo: bool,
    can_redo: bool,
    prefs: Value,
    status: Value,
    /// The interface document (I-3.8) and the learn under way (I-21.2), as the server last sent them
    ui: Value,
    /// The plugins the server's registry has (they came with the snapshot): what the explorers list
    plugins: Vec<lm_port::PluginInfo>,
    learning: Option<lm_port::LearnId>,
    /// The interface's mapped actions not yet drained, and the raw MIDI activity with its own counter
    midi_ui: Vec<lm_port::MidiUiAction>,
    midi_activity: std::collections::VecDeque<(u64, lm_port::MidiActivity)>,
    midi_counter: u64,
    notices: Vec<Notice>,
    activity: Vec<OperationInfo>,
    telemetry: TelemetryView,
    /// What the interface watches (each costs the server a watch): dropped when nobody has looked for a while
    loadings: RefCell<HashMap<Target, Watched<Loading>>>,
    watch_new: RefCell<Vec<Target>>,
    displays: RefCell<HashMap<NodeId, Watched<Option<DisplayView>>>>,
    /// When the idle watches were last swept
    swept: Instant,
    display_new: RefCell<Vec<NodeId>>,
    /// A display frame that differed visibly from the shown one arrived (taken by `pump`)
    display_moved: bool,
    next_request: u64,
    requests: HashMap<RequestId, Kind>,
    finished: Vec<(RequestId, Finished)>,
    next_gesture: u64,
    uploads: HashMap<RequestId, Arc<UploadJob>>,
    downloads: HashMap<RequestId, DownloadJob>,
    /// The link's own notice (lost, back, refused): the port's, not the core's
    link_notice: Option<Notice>,
    server_name: String,
    link_notices_made: u64,
    values: Vec<(RequestId, Result<Value>)>,
    peaks: HashMap<(String, u8, u64, u64), PeakBlock>,
    /// The order peak blocks came in, and their bytes: the memory cache is bounded (`PEAKS_MEMORY`)
    peaks_order: std::collections::VecDeque<(String, u8, u64, u64)>,
    peaks_bytes: usize,
    peaks_asked: HashMap<RequestId, (String, u8, u64, u64)>,
    tempo: lm_port::TempoCache,
    /// Updates applied since connecting (for tests and the indicator)
    updates: u64,
    traffic: Traffic,
}

impl std::fmt::Debug for RemotePort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemotePort").field("connection", &self.connection).finish_non_exhaustive()
    }
}

fn mirror_options() -> Options {
    Options { history_limit: 0, journal: false, rules: Vec::new(), ..Options::default() }
}

/// A connection being made in the background (the interface never waits on the network: I-2.1); the port is built
/// on the thread that finishes it
pub struct Connecting {
    cfg: ClientConfig,
    rx: Receiver<Result<Welcome>>,
}

impl std::fmt::Debug for Connecting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connecting").field("endpoint", &self.cfg.endpoint).finish()
    }
}

impl Connecting {
    /// The port, once the handshake ended (well or not)
    pub fn poll(&mut self) -> Option<Result<RemotePort>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r.and_then(|w| RemotePort::from_welcome(self.cfg.clone(), w))),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Error::new("remote.connect"))),
        }
    }

    /// Waits for it (tests, tools)
    pub fn wait(mut self) -> Result<RemotePort> {
        loop {
            if let Some(r) = self.poll() {
                return r;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl RemotePort {
    /// Starts connecting in the background
    pub fn start(cfg: ClientConfig) -> Connecting {
        let (tx, rx) = channel();
        let c = cfg.clone();
        let spawned = std::thread::Builder::new().name("lm-remote-connect".into()).spawn(move || {
            let _ = tx.send(handshake(&c));
        });
        if let Err(e) = spawned {
            let (tx, rx2) = channel();
            let _ = tx.send(Err(Error::new("remote.io").arg("error", e.to_string())));
            return Connecting { cfg, rx: rx2 };
        }
        Connecting { cfg, rx }
    }

    /// Connects, shakes hands and loads the snapshot (blocking, bounded by the timeout)
    pub fn connect(cfg: ClientConfig) -> Result<RemotePort> {
        lm_base::trace::line("SRV-010", "connect start");
        let r = Self::start(cfg).wait();
        match &r {
            Ok(_) => lm_base::trace::line("SRV-011", "connect ok"),
            Err(e) => lm_base::trace::line("SRV-012", &format!("connect failed key={}", e.key())),
        }
        r
    }

    fn from_welcome(cfg: ClientConfig, w: Welcome) -> Result<RemotePort> {
        let root = get(&w.snapshot, "root")?.clone();
        let doc = Document::from_root(Arc::clone(&cfg.schemas), lm_doc::PROJECT, root, mirror_options())?.document;
        let telemetry = TelemetryView {
            position: Position {
                samples: 0,
                host_time: lm_base::HostTime(0),
                sample_rate: 0,
                playing: false,
                recording: false,
            },
            meters: HashMap::new(),
            inputs: Vec::new(),
            input_devices: Vec::new(),
            recording: Vec::new(),
            counting_in: false,
            pre_roll: false,
            xruns: 0,
            xrun_marks: Vec::new(),
            load: 0.0,
            hand_won: Vec::new(),
        };
        let server_name = w.server.clone();
        let mut port = RemotePort {
            tempo: Default::default(),
            connection: Connection::Connected { role: w.role, server: w.server.clone() },
            cfg,
            live: None,
            midi: crate::midi::MidiForward::new(),
            retry: None,
            respawn_at: None,
            doc,
            modified: false,
            can_undo: false,
            can_redo: false,
            prefs: Value::NULL,
            status: Value::NULL,
            ui: Value::NULL,
            plugins: Vec::new(),
            learning: None,
            midi_ui: Vec::new(),
            midi_activity: std::collections::VecDeque::new(),
            midi_counter: 0,
            notices: Vec::new(),
            activity: Vec::new(),
            telemetry,
            loadings: RefCell::new(HashMap::new()),
            swept: Instant::now(),
            watch_new: RefCell::new(Vec::new()),
            displays: RefCell::new(HashMap::new()),
            display_new: RefCell::new(Vec::new()),
            display_moved: false,
            next_request: 1,
            requests: HashMap::new(),
            finished: Vec::new(),
            next_gesture: 1,
            uploads: HashMap::new(),
            downloads: HashMap::new(),
            link_notice: None,
            server_name,
            link_notices_made: 0,
            values: Vec::new(),
            peaks: HashMap::new(),
            peaks_order: std::collections::VecDeque::new(),
            peaks_bytes: 0,
            peaks_asked: HashMap::new(),
            updates: 0,
            traffic: Traffic { snapshots: w.bytes, ..Traffic::default() },
        };
        port.session_state(&w.snapshot)?;
        port.live = Some(w.live);
        port.publish_midi_link();
        port.subscribe_all();
        Ok(port)
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// The handle that forwards the MIDI devices of this machine to the server (from any thread; it follows the
    /// connection through reconnections)
    pub fn midi_forward(&self) -> crate::midi::MidiForward {
        self.midi.clone()
    }

    fn publish_midi_link(&self) {
        if let Ok(mut slot) = self.midi.slot.lock() {
            *slot = self.live.as_ref().map(|l| l.out.clone());
        }
    }

    /// The bytes received so far, by kind
    pub fn traffic(&self) -> Traffic {
        self.traffic
    }

    /// The tree updates applied since the port was made
    pub fn updates(&self) -> u64 {
        self.updates
    }

    /// Cuts the connection (tests; it reconnects at the next pumps)
    pub fn disconnect(&mut self) {
        lm_base::trace::line("SRV-013", "disconnect requested");
        if let Some(l) = &self.live {
            l.stream.shutdown();
        }
    }

    fn session_state(&mut self, s: &Value) -> Result<()> {
        self.prefs = get(s, "prefs")?.clone();
        self.status = get(s, "status")?.clone();
        // the additions of 20/11 (absent from an older server)
        self.ui = s.get("ui").cloned().unwrap_or(Value::NULL);
        self.plugins = s.get("plugins").map(c::plugins_from).unwrap_or_default();
        self.learning = s.get("learning").and_then(Value::as_int).map(|l| l as u64);
        self.telemetry.hand_won = s.get("hand_won").map(c::hand_won_from).transpose()?.unwrap_or_default();
        self.flags(s)?;
        self.notices = c::list(s, "notices")?.map(c::notice_from).collect::<Result<_>>()?;
        self.activity = c::list(s, "activity")?.map(c::operation_from).collect::<Result<_>>()?;
        Ok(())
    }

    fn flags(&mut self, v: &Value) -> Result<()> {
        self.modified = c::flag(v, "modified")?;
        self.can_undo = c::flag(v, "can_undo")?;
        self.can_redo = c::flag(v, "can_redo")?;
        Ok(())
    }

    fn send(&self, v: &Value) -> bool {
        match (&self.live, wire::json(v)) {
            (Some(l), Ok(p)) => l.out.send((KIND_JSON, p)).is_ok(),
            _ => false,
        }
    }

    fn subscribe_all(&mut self) {
        self.send(&Value::object([("t", Value::text("telemetry")), ("hz", c::real_value(self.cfg.telemetry_hz))]));
        let targets: Vec<Target> = self.loadings.borrow().keys().cloned().collect();
        self.watch_new.borrow_mut().extend(targets);
        let nodes: Vec<NodeId> = self.displays.borrow().keys().copied().collect();
        self.display_new.borrow_mut().extend(nodes);
    }

    /// Sends a request; `Waiting(id)`, or a ready error when not connected
    fn request<T>(&mut self, kind: Kind, msg: Value) -> Pending<T> {
        let id = self.next_request;
        self.next_request += 1;
        let msg = msg.with("id", Value::int(id as i64));
        if self.send(&msg) {
            self.requests.insert(id, kind);
            Pending::Waiting(id)
        } else {
            Pending::Ready(Err(Error::new("remote.disconnected")))
        }
    }

    fn message(t: &str, fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
        Value::object(std::iter::once(("t", Value::text(t))).chain(fields))
    }

    fn on_disconnect(&mut self, e: Error) {
        self.live = None;
        self.publish_midi_link();
        let final_now = final_error(&e);
        // A download's writer ends with what arrived (the `.part` stays); it resumes after the reconnection
        for job in self.downloads.values_mut() {
            Self::stop_download_writer(job);
        }
        for (id, kind) in std::mem::take(&mut self.requests) {
            if self.downloads.contains_key(&id) {
                if final_now {
                    self.downloads.remove(&id);
                } else {
                    self.requests.insert(id, kind);
                    continue;
                }
            }
            // An upload goes on after the reconnection, from what the server has (unless it never will)
            if let Some(job) = self.uploads.get(&id) {
                job.cancel();
                job.known.store(false, Ordering::Release);
                if !final_now {
                    self.requests.insert(id, kind);
                    continue;
                }
                self.uploads.remove(&id);
            }
            if matches!(kind, Kind::Value) {
                self.values.push((id, Err(Error::new("remote.disconnected"))));
            } else {
                self.finished.push((id, failed(kind, Error::new("remote.disconnected"))));
            }
        }
        self.peaks_asked.clear();
        if final_error(&e) {
            self.set_link_notice("remote.link.failed", lm_port::Severity::Error, link_args(&e));
            self.connection = Connection::Failed(e);
            return;
        }
        self.set_link_notice(
            "remote.link.lost",
            lm_port::Severity::Warning,
            vec![("server", Value::text(self.server_name.as_str()))],
        );
        let since = match &self.connection {
            Connection::Reconnecting { since, .. } => *since,
            _ => Instant::now(),
        };
        self.connection = Connection::Reconnecting { since, attempts: 0, last: e };
        self.start_retry(Duration::from_millis(100));
    }

    fn start_retry(&mut self, after: Duration) {
        let (tx, rx) = channel();
        let cfg = self.cfg.clone();
        let started = std::thread::Builder::new().name("lm-remote-reconnect".into()).spawn(move || {
            std::thread::sleep(after);
            let _ = tx.send(handshake(&cfg));
        });
        match started {
            Ok(_) => self.retry = Some((Instant::now(), rx)),
            Err(e) => {
                // The next attempt is the pump's job: a failed spawn must not end the reconnection for good
                if let Connection::Reconnecting { last, .. } = &mut self.connection {
                    *last = Error::new("remote.connect").arg("error", e.to_string());
                }
                self.respawn_at = Some(Instant::now() + Duration::from_secs(1));
            }
        }
    }

    fn poll_retry(&mut self) -> bool {
        let Some((_, rx)) = &self.retry else {
            if self.respawn_at.is_some_and(|at| Instant::now() >= at) {
                self.respawn_at = None;
                self.start_retry(Duration::ZERO);
            }
            return false;
        };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(Error::new("remote.connect")),
        };
        self.retry = None;
        match r {
            Ok(w) => match self.resync(w) {
                Ok(()) => true,
                Err(e) => {
                    self.on_disconnect(e);
                    true
                }
            },
            Err(e) => {
                if final_error(&e) {
                    self.set_link_notice("remote.link.failed", lm_port::Severity::Error, link_args(&e));
                    self.fail_downloads(&e);
                    self.connection = Connection::Failed(e);
                    return true;
                }
                let (since, attempts) = match &self.connection {
                    Connection::Reconnecting { since, attempts, .. } => (*since, attempts + 1),
                    _ => (Instant::now(), 1),
                };
                self.connection = Connection::Reconnecting { since, attempts, last: e };
                let pause =
                    Duration::from_millis(100u64.saturating_mul(1 << attempts.min(5))).min(Duration::from_secs(2));
                self.start_retry(pause);
                true
            }
        }
    }

    fn resync(&mut self, w: Welcome) -> Result<()> {
        self.traffic.snapshots += w.bytes;
        let root = get(&w.snapshot, "root")?.clone();
        self.doc.mirror(root, None)?;
        self.session_state(&w.snapshot)?;
        self.server_name = w.server.clone();
        self.connection = Connection::Connected { role: w.role, server: w.server };
        self.set_link_notice(
            "remote.link.back",
            lm_port::Severity::Info,
            vec![("server", Value::text(self.server_name.as_str()))],
        );
        self.live = Some(w.live);
        self.publish_midi_link();
        // the server knows nothing of this machine's devices on a new connection
        self.midi.resend_devices();
        self.subscribe_all();
        self.updates += 1;
        let downloads: Vec<RequestId> = self.downloads.keys().copied().collect();
        for id in downloads {
            if let Err(e) = self.start_download(id) {
                self.downloads.remove(&id);
                self.requests.remove(&id);
                self.finished.push((id, Finished::Done(Err(e))));
            }
        }
        let ids: Vec<RequestId> = self.uploads.keys().copied().collect();
        for id in ids {
            self.start_upload(id);
        }
        Ok(())
    }

    fn start_upload(&mut self, id: RequestId) {
        let (Some(job), Some(live)) = (self.uploads.get(&id), &self.live) else { return };
        let (generation, job, out) = (job.generation.load(Ordering::Acquire), Arc::clone(job), live.out.clone());
        let spawned = std::thread::Builder::new()
            .name("lm-remote-upload".into())
            .spawn(move || upload_thread(id, job, generation, out));
        if let Err(e) = spawned {
            self.uploads.remove(&id);
            self.requests.remove(&id);
            self.finished.push((id, Finished::Imported(Err(Error::new("remote.io").arg("error", e.to_string())))));
        }
    }

    /// The uploads whose thread failed (the file could not be read)
    fn upload_errors(&mut self) {
        let failed: Vec<(RequestId, Error)> = self
            .uploads
            .iter()
            .filter_map(|(id, j)| j.error.lock().unwrap_or_else(PoisonError::into_inner).take().map(|e| (*id, e)))
            .collect();
        for (id, e) in failed {
            self.uploads.remove(&id);
            self.requests.remove(&id);
            self.finished.push((id, Finished::Imported(Err(e))));
        }
    }

    fn role_key(&self) -> String {
        self.cfg.role.key().to_owned()
    }

    /// Uploads a file of this machine (chunked, resumable, hash-checked) for an import (`purpose` null) or an action
    fn upload<T>(&mut self, path: PathBuf, purpose: Value, kind: Kind) -> Pending<T> {
        let id = self.next_request;
        self.next_request += 1;
        if self.live.is_none() {
            return Pending::Ready(Err(Error::new("remote.disconnected")));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|e| (1..=8).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()))
            .unwrap_or_else(|| "audio".to_owned());
        let job = Arc::new(UploadJob {
            path,
            ext,
            purpose,
            started: Instant::now(),
            hash: Mutex::new(None),
            acked: AtomicU64::new(0),
            known: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            error: Mutex::new(None),
        });
        self.uploads.insert(id, job);
        self.requests.insert(id, kind);
        self.start_upload(id);
        Pending::Waiting(id)
    }

    /// Begins (or resumes) a download: a writer thread, and the request from what the `.part` already has
    fn start_download(&mut self, id: RequestId) -> Result<()> {
        let Some(job) = self.downloads.get_mut(&id) else { return Ok(()) };
        let have = if job.restarted { 0 } else { std::fs::metadata(&job.part).map_or(0, |m| m.len()) };
        job.offset = have;
        job.received = have;
        job.size = None;
        *job.result.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let (tx, rx) = channel();
        let (part, to, written, result) = (job.part.clone(), job.to.clone(), job.written.clone(), job.result.clone());
        let thread = std::thread::Builder::new()
            .name("lm-remote-download".into())
            .spawn(move || download_thread(part, to, rx, written, result))
            .map_err(|e| Error::new("remote.io").arg("error", e.to_string()))?;
        job.tx = Some(tx);
        job.thread = Some(thread);
        let msg = Self::message(
            "download_begin",
            [
                // the id too: a refusal answers the request (`done` with the error)
                ("id", Value::int(id as i64)),
                ("download", Value::int(id as i64)),
                ("file", Value::text(job.file.as_str())),
                ("offset", Value::int(i64::try_from(have).unwrap_or(0))),
            ],
        );
        if self.send(&msg) { Ok(()) } else { Err(Error::new("remote.disconnected")) }
    }

    /// The writer of a download stops (a lost connection, or the end): what is queued is written first
    fn stop_download_writer(job: &mut DownloadJob) {
        job.tx = None;
        if let Some(t) = job.thread.take() {
            let _ = t.join();
        }
    }

    /// The downloads whose copy is done (or failed), turned into answers
    fn download_poll(&mut self) -> bool {
        let ready: Vec<RequestId> = self
            .downloads
            .iter()
            .filter(|(_, j)| j.result.lock().unwrap_or_else(PoisonError::into_inner).is_some())
            .map(|(id, _)| *id)
            .collect();
        let changed = !ready.is_empty();
        for id in ready {
            let Some(mut job) = self.downloads.remove(&id) else { continue };
            Self::stop_download_writer(&mut job);
            let r = job.result.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or(Ok(()));
            // A copy resumed from an old part that was not this file: once more from the start
            if matches!(&r, Err(e) if e.key() == "remote.download.hash_mismatch") && job.offset > 0 && !job.restarted {
                job.restarted = true;
                self.downloads.insert(id, job);
                if self.start_download(id).is_ok() {
                    continue;
                }
                self.downloads.remove(&id);
                self.requests.remove(&id);
                self.finished.push((id, Finished::Done(Err(Error::new("remote.disconnected")))));
                continue;
            }
            self.requests.remove(&id);
            self.finished.push((id, Finished::Done(r)));
        }
        changed
    }

    fn fail_downloads(&mut self, e: &Error) {
        for (id, mut job) in std::mem::take(&mut self.downloads) {
            Self::stop_download_writer(&mut job);
            self.requests.remove(&id);
            self.finished.push((id, Finished::Done(Err(e.clone()))));
        }
    }

    /// The running transfers as operations of the activity list: what the user waits on has a progress bar (I-2.2)
    fn transfers(&self) -> Vec<OperationInfo> {
        let mut v = Vec::new();
        for (id, j) in &self.uploads {
            let size = j.hash.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(_, s)| *s);
            let acked = j.acked.load(Ordering::Acquire);
            v.push(OperationInfo {
                id: OperationId(TRANSFER_OP | id),
                label: Label::new("remote.upload"),
                target: Target::Scan(lm_port::ScanKind::Library),
                progress: size.filter(|s| *s > 0).map(|s| (acked as f32 / s as f32).min(1.0)),
                stage: None,
                cancellable: true,
                since: j.started.elapsed(),
            });
        }
        for (id, j) in &self.downloads {
            let done = j.written.load(Ordering::Acquire);
            v.push(OperationInfo {
                id: OperationId(TRANSFER_OP | id),
                label: Label::new("remote.download"),
                target: Target::Scan(lm_port::ScanKind::Library),
                progress: j.size.filter(|s| *s > 0).map(|s| (done as f32 / s as f32).min(1.0)),
                stage: None,
                cancellable: true,
                since: j.started.elapsed(),
            });
        }
        v.sort_by_key(|o| o.id.0);
        v
    }

    fn cancel_transfer(&mut self, id: RequestId) {
        if let Some(job) = self.uploads.remove(&id) {
            job.cancel();
            self.requests.remove(&id);
            self.finished.push((id, Finished::Done(Err(Error::cancelled()))));
            // the request kind may have been an import
            return;
        }
        if let Some(mut job) = self.downloads.remove(&id) {
            Self::stop_download_writer(&mut job);
            let _ = std::fs::remove_file(&job.part);
            self.send(&Self::message("download_cancel", [("download", Value::int(id as i64))]));
            self.requests.remove(&id);
            self.finished.push((id, Finished::Done(Err(Error::cancelled()))));
        }
    }

    /// The link's own notice: what the interface shows when the server is lost, back, or refuses
    fn set_link_notice(&mut self, key: &'static str, severity: lm_port::Severity, args: Vec<(&'static str, Value)>) {
        self.link_notices_made += 1;
        self.link_notice = Some(Notice {
            id: LINK_NOTICE + self.link_notices_made,
            key,
            args,
            severity,
            target: None,
            actions: Vec::new(),
            repeats: 1,
            read: false,
        });
    }

    // ---- the projects (I-20.3: the server's projects folder, by name; each one an operation of the session) ----

    /// Opens the project `name` of the server's projects folder
    pub fn open_project(&mut self, name: &str) -> Pending<()> {
        self.request(Kind::Done, Self::message("project_open", [("name", Value::text(name))]))
    }

    /// Makes a new project `name` there and goes on in it
    pub fn new_project(&mut self, name: &str) -> Pending<()> {
        self.request(Kind::Done, Self::message("project_new", [("name", Value::text(name))]))
    }

    pub fn save_project(&mut self) -> Pending<()> {
        self.request(Kind::Done, Self::message("project_save", []))
    }

    pub fn save_project_as(&mut self, name: &str) -> Pending<()> {
        self.request(Kind::Done, Self::message("project_save_as", [("name", Value::text(name))]))
    }

    /// Closes the project (the server goes on with a new untitled one)
    pub fn close_project(&mut self) -> Pending<()> {
        self.request(Kind::Done, Self::message("project_close", []))
    }

    /// The projects of the server's folder and the recent ones: `{projects: [name], recent: [...]}`, collected by
    /// `values`
    pub fn list_projects(&mut self) -> Pending<Value> {
        self.request(Kind::Value, Self::message("project_list", []))
    }

    /// The answers of `list_projects`
    pub fn values(&mut self) -> Vec<(RequestId, Result<Value>)> {
        std::mem::take(&mut self.values)
    }

    /// The bytes of an upload the server has acknowledged (for a progress bar), and the file's size once known
    pub fn upload_progress(&self, id: RequestId) -> Option<(u64, Option<u64>)> {
        let j = self.uploads.get(&id)?;
        let size = j.hash.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(_, s)| *s);
        Some((j.acked.load(Ordering::Acquire), size))
    }

    fn incoming(&mut self, f: Frame) -> Result<()> {
        let n = f.payload.len() as u64 + 5;
        match f.kind {
            KIND_JSON => self.traffic.messages += n,
            KIND_TELEMETRY => self.traffic.telemetry += n,
            KIND_PEAKS => self.traffic.peaks += n,
            KIND_DISPLAY => self.traffic.displays += n,
            wire::KIND_DOWNLOAD => self.traffic.downloads += n,
            _ => {}
        }
        match f.kind {
            KIND_JSON => self.json(&wire::parse_json(&f.payload)?),
            KIND_TELEMETRY => wire::telemetry_from(&f.payload, &mut self.telemetry),
            KIND_PEAKS => {
                let (id, block) = wire::peaks_from(&f.payload)?;
                self.requests.remove(&id);
                if let Some(key) = self.peaks_asked.remove(&id) {
                    self.store_peaks(&key, &block);
                    self.remember_peaks(key, block.clone());
                }
                self.finished.push((id, Finished::Peaks(Ok(block))));
                Ok(())
            }
            KIND_DISPLAY => {
                let (node, view) = wire::display_from(&f.payload)?;
                let mut moved = false;
                {
                    let mut d = self.displays.borrow_mut();
                    // a frame for a watch that was dropped meanwhile is not kept
                    if let Some(w) = d.get_mut(&node) {
                        // Noise below what the interface can show is not a frame: the last shown one stays
                        if !w.value.as_ref().is_some_and(|old| display_same(old, &view)) {
                            w.value = Some(view);
                            moved = true;
                        }
                    }
                }
                self.display_moved |= moved;
                Ok(())
            }
            wire::KIND_DOWNLOAD => {
                let mut payload = f.payload;
                let (id, at, _) = wire::upload_from(&payload)?;
                payload.drain(..16);
                if let Some(job) = self.downloads.get_mut(&id) {
                    // Chunks of an attempt that was replaced, or before its info, are not the ones wanted
                    if job.size.is_some() && at == job.received {
                        job.received += payload.len() as u64;
                        let done = Some(job.received) == job.size;
                        if let Some(tx) = &job.tx {
                            let _ = tx.send(Dl::Chunk(at, payload));
                            if done {
                                let _ = tx.send(Dl::Finish);
                            }
                        }
                    }
                }
                Ok(())
            }
            _ => Err(bad("frame kind")),
        }
    }

    fn json(&mut self, m: &Value) -> Result<()> {
        match text(m, "t")? {
            "update" => {
                let ops = delta::from_value(get(m, "ops")?)?;
                let diff: Diff = c::diff_from(get(m, "diff")?)?;
                let root = delta::apply(self.doc.root(), &ops)?;
                self.doc.mirror(root, Some(&diff))?;
                self.flags(m)?;
                self.updates += 1;
            }
            "state" => self.flags(m)?,
            "prefs" => self.prefs = get(m, "value")?.clone(),
            "status" => self.status = get(m, "value")?.clone(),
            "ui" => self.ui = get(m, "value")?.clone(),
            "learning" => self.learning = get(m, "value")?.as_int().map(|l| l as u64),
            "hand_won" => self.telemetry.hand_won = c::hand_won_from(get(m, "value")?)?,
            "midi_ui" => {
                for a in c::list(m, "value")? {
                    self.midi_ui.push(c::ui_action_from(a)?);
                }
            }
            "midi_activity" => {
                for a in c::list(m, "value")? {
                    self.midi_counter += 1;
                    self.midi_activity.push_back((self.midi_counter, c::activity_from(a)?));
                }
                while self.midi_activity.len() > 256 {
                    self.midi_activity.pop_front();
                }
            }
            "notices" => self.notices = c::list(m, "value")?.map(c::notice_from).collect::<Result<_>>()?,
            "activity" => self.activity = c::list(m, "value")?.map(c::operation_from).collect::<Result<_>>()?,
            "loading" => {
                let t = c::target_from(get(m, "target")?)?;
                let l = c::loading_from(get(m, "value")?)?;
                if let Some(w) = self.loadings.borrow_mut().get_mut(&t) {
                    w.value = l;
                }
            }
            "recording" => {
                self.telemetry.recording = c::list(m, "value")?
                    .map(|r| {
                        Ok(RecordingTake {
                            track: c::id_from(get(r, "track")?)?,
                            resource: c::resource_from(get(r, "resource")?)?,
                            start: c::int(r, "start")?,
                            length: c::int(r, "length")?,
                        })
                    })
                    .collect::<Result<_>>()?;
            }
            "done" => {
                let id = c::uint(m, "id")?;
                let r: Result<Value> = match m.get("err") {
                    Some(e) => Err(c::error_from(e)?),
                    None => Ok(get(m, "ok")?.clone()),
                };
                if let Some(Kind::Value) = self.requests.get(&id) {
                    self.requests.remove(&id);
                    self.values.push((id, r));
                } else if let Some(kind) = self.requests.remove(&id) {
                    self.peaks_asked.remove(&id);
                    if let Some(job) = self.uploads.remove(&id) {
                        job.cancel();
                    }
                    if let Some(mut job) = self.downloads.remove(&id) {
                        Self::stop_download_writer(&mut job);
                    }
                    self.finished.push((id, finish(kind, r)));
                }
            }
            "upload_have" | "upload_ack" => {
                let id = c::uint(m, "upload")?;
                let have = c::uint(m, "have")?;
                if let Some(job) = self.uploads.get(&id) {
                    job.acked.store(have, Ordering::Release);
                    job.known.store(true, Ordering::Release);
                }
            }
            "download_info" => {
                let id = c::uint(m, "download")?;
                let size = c::uint(m, "size")?;
                let hash = text(m, "hash")?.to_owned();
                if let Some(job) = self.downloads.get_mut(&id) {
                    job.size = Some(size);
                    job.written.store(job.offset, Ordering::Release);
                    if let Some(tx) = &job.tx {
                        let _ = tx.send(Dl::Info { offset: job.offset, hash });
                        if job.offset == size {
                            let _ = tx.send(Dl::Finish);
                        }
                    }
                }
            }
            "download_error" => {
                let id = c::uint(m, "download")?;
                let e = c::error_from(get(m, "error")?)?;
                if let Some(mut job) = self.downloads.remove(&id) {
                    Self::stop_download_writer(&mut job);
                    self.requests.remove(&id);
                    self.finished.push((id, Finished::Done(Err(e))));
                }
            }
            "error" => {
                // A message of ours the server could not take: shown as a notice-like activity would be noise; kept
                // only in the connection state for debugging
            }
            _ => return Err(bad("t")),
        }
        Ok(())
    }

    fn peaks_file(&self, key: &(String, u8, u64, u64)) -> Option<PathBuf> {
        let dir = self.cfg.peaks_cache.as_ref()?;
        // The key is a validated 64-hex hash (lm-state, C9): safe as a file name
        if !lm_state::is_valid_resource_key(&key.0) {
            return None;
        }
        Some(dir.join(format!("{}-{}-{}-{}.peaks", key.0, key.1, key.2, key.3)))
    }

    fn store_peaks(&self, key: &(String, u8, u64, u64), b: &PeakBlock) {
        if let Some(path) = self.peaks_file(key) {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
            let _ = std::fs::write(&path, wire::peaks_to(0, b));
        }
    }

    fn cached_peaks(&mut self, key: &(String, u8, u64, u64)) -> Option<PeakBlock> {
        if let Some(b) = self.peaks.get(key) {
            return Some(b.clone());
        }
        let bytes = lm_base::bounded::read_io(self.peaks_file(key)?, lm_base::bounded::cap::DOCUMENT).ok()?;
        let (_, b) = wire::peaks_from(&bytes).ok()?;
        self.remember_peaks(key.clone(), b.clone());
        Some(b)
    }

    fn remember_peaks(&mut self, key: (String, u8, u64, u64), b: PeakBlock) {
        let bytes = b.pairs.len() * 4 + 64;
        if let Some(old) = self.peaks.insert(key.clone(), b) {
            self.peaks_bytes = self.peaks_bytes.saturating_sub(old.pairs.len() * 4 + 64);
            self.peaks_order.retain(|k| *k != key);
        }
        self.peaks_bytes += bytes;
        self.peaks_order.push_back(key);
        // the oldest go first; what is asked again comes from the server (or from the disk cache, when there is one)
        while self.peaks_bytes > PEAKS_MEMORY && self.peaks_order.len() > 1 {
            if let Some(k) = self.peaks_order.pop_front()
                && let Some(old) = self.peaks.remove(&k)
            {
                self.peaks_bytes = self.peaks_bytes.saturating_sub(old.pairs.len() * 4 + 64);
            }
        }
    }

    /// Watches nobody has looked at for a while are taken off, here and on the server
    fn sweep_watches(&mut self) {
        if self.swept.elapsed() < SWEEP_EVERY.min(self.cfg.idle_watch) {
            return;
        }
        self.swept = Instant::now();
        let limit = self.cfg.idle_watch;
        let idle = |read: &std::cell::Cell<Instant>| read.get().elapsed() > limit;
        let loads: Vec<Target> =
            self.loadings.borrow().iter().filter(|(_, w)| idle(&w.read)).map(|(t, _)| t.clone()).collect();
        for t in loads {
            self.loadings.borrow_mut().remove(&t);
            if let Ok(tv) = c::target_to(&t) {
                self.send(&Self::message("watch", [("target", tv), ("on", Value::bool(false))]));
            }
        }
        let shows: Vec<NodeId> =
            self.displays.borrow().iter().filter(|(_, w)| idle(&w.read)).map(|(n, _)| *n).collect();
        for n in shows {
            self.displays.borrow_mut().remove(&n);
            self.send(&Self::message("display", [("node", c::id_to(n)), ("on", Value::bool(false))]));
        }
    }

    /// The sizes of what the port holds, to see that none of it grows without a reason (tests, diagnostics)
    pub fn held(&self) -> Held {
        Held {
            loadings: self.loadings.borrow().len(),
            displays: self.displays.borrow().len(),
            peaks: self.peaks.len(),
            peaks_bytes: self.peaks_bytes,
            requests: self.requests.len(),
            uploads: self.uploads.len(),
            downloads: self.downloads.len(),
            finished: self.finished.len(),
            values: self.values.len(),
            notices: self.notices.len(),
            midi_activity: self.midi_activity.len(),
        }
    }

    /// Asks the server for a round trip (tests and the latency indicator)
    pub fn ping(&mut self) -> Pending<()> {
        self.request(Kind::Ping, Self::message("ping", []))
    }
}

/// A refusal as a notice's arguments (the versions of a mismatch are what the user needs)
fn link_args(e: &Error) -> Vec<(&'static str, Value)> {
    let mut v = vec![("error", Value::text(e.key()))];
    for (name, a) in &e.label.args {
        v.push((
            name,
            match a {
                lm_base::Arg::Int(i) => Value::int(*i),
                lm_base::Arg::Real(r) => Value::real(*r).unwrap_or(Value::NULL),
                lm_base::Arg::Text(t) => Value::text(t.as_str()),
            },
        ));
    }
    v
}

/// Whether two telemetry frames show the same thing. The host time of the frame only matters while playing (the
/// position is interpolated from it)
/// A display frame that differs from the shown one by less than what the interface can show in every value (a
/// goniometer or a correlation that only carries its noise floor in silence, a decaying tail) is the same to the eye: the interface is not redrawn
/// for it. NaN and infinities count as the same when both are
fn display_same(a: &DisplayView, b: &DisplayView) -> bool {
    display_first_diff(a, b).is_none()
}

/// The first value of a frame that moved visibly (`Some(usize::MAX)` when the shape differs)
fn display_first_diff(a: &DisplayView, b: &DisplayView) -> Option<usize> {
    use lm_port::trees::rack_display as d;
    if a.kind != b.kind || a.frame.len() != b.frame.len() {
        return Some(usize::MAX);
    }
    let rack = &*a.kind == d::KIND;
    // the smallest change each reading shows: the rack's goniometer points (a scope of about a hundred pixels) and
    // its correlation (which is noise while nothing plays), its loudness (a tenth of a dB on screen) and the rest
    let eps = |i: usize| {
        if !rack {
            1e-3
        } else if i == d::CORRELATION {
            5e-2
        } else if (d::GONIO..d::LUFS_M).contains(&i) {
            2e-3
        } else if i >= d::LUFS_M {
            0.05
        } else {
            1e-2
        }
    };
    a.frame.iter().zip(b.frame.iter()).enumerate().find_map(|(i, (x, y))| {
        // (a loudness under the absolute gate, -70 LUFS, is silence whatever its noise reads)
        let silent = rack && i >= d::LUFS_M && *x < -70.0 && *y < -70.0;
        let same = silent
            || x.to_bits() == y.to_bits()
            || (x.is_nan() && y.is_nan())
            || (x.is_finite() && y.is_finite() && (x - y).abs() < eps(i));
        (!same).then_some(i)
    })
}

/// The load of an engine whose transport does nothing is the noise of a scheduler (a stopped project renders blocks that
/// cost a few microseconds, and a core taken away for a moment reads as an overload): the interface does not redraw for it
fn idle_load(t: &TelemetryView) -> bool {
    !t.position.playing && !t.position.recording && !t.counting_in
}

fn same_telemetry(a: &TelemetryView, b: &TelemetryView) -> bool {
    let (pa, mut pb) = (a.position, b.position);
    if !pa.playing && !pb.playing {
        pb.host_time = pa.host_time;
    }
    pa == pb
        && meters_same(&a.meters, &b.meters)
        && levels_same(&a.inputs, &b.inputs)
        && a.input_devices == b.input_devices
        && a.recording == b.recording
        && a.counting_in == b.counting_in
        && a.pre_roll == b.pre_roll
        && a.xruns == b.xruns
        && a.xrun_marks == b.xrun_marks
        // the load is a ratio that moves every frame: a change of five percent is the smallest one the interface shows
        && ((idle_load(a) && idle_load(b)) || (a.load * 20.0).round() == (b.load * 20.0).round())
        && a.hand_won == b.hand_won
}

/// Levels (the input meters) that differ by less than -60 dB are the same to the eye: an input that only carries its
/// noise floor would otherwise redraw the interface at every frame
fn levels_same(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}

/// Meters that differ by less than -60 dB (and the same channels, generation and state) are the same to the eye:
/// a meter's peak and RMS are measured over every frame, so without this an idle project would redraw at every frame
fn meters_same(
    a: &std::collections::HashMap<lm_port::NodeId, lm_port::Meter>,
    b: &std::collections::HashMap<lm_port::NodeId, lm_port::Meter>,
) -> bool {
    const EPS: f32 = 1e-3;
    a.len() == b.len()
        && a.iter().all(|(k, m)| {
            b.get(k).is_some_and(|n| {
                m.generation == n.generation
                    && m.channels == n.channels
                    && m.dead == n.dead
                    && m.peak.iter().zip(n.peak.iter()).all(|(x, y)| (x - y).abs() < EPS)
                    && m.rms.iter().zip(n.rms.iter()).all(|(x, y)| (x - y).abs() < EPS)
            })
        })
}

fn failed(kind: Kind, e: Error) -> Finished {
    match kind {
        Kind::Applied => Finished::Applied(Err(e)),
        Kind::Done | Kind::Ping => Finished::Done(Err(e)),
        Kind::Peaks => Finished::Peaks(Err(e)),
        Kind::Devices => Finished::Devices(Err(e)),
        Kind::Entries => Finished::Entries(Err(e)),
        Kind::Preview => Finished::Preview(Err(e)),
        Kind::Imported => Finished::Imported(Err(e)),
        Kind::Learned => Finished::Learned(Err(e)),
        Kind::Value | Kind::Download => Finished::Done(Err(e)),
    }
}

fn finish(kind: Kind, r: Result<Value>) -> Finished {
    match kind {
        Kind::Applied => Finished::Applied(r.and_then(|v| c::applied_from(&v))),
        Kind::Done | Kind::Ping => Finished::Done(r.map(|_| ())),
        Kind::Peaks => Finished::Peaks(r.and_then(|_| Err(bad("peaks")))),
        Kind::Devices => Finished::Devices(
            r.and_then(|v| if v.is_list() { v.items().map(c::device_from).collect() } else { Err(bad("devices")) }),
        ),
        Kind::Entries => Finished::Entries(r.and_then(|v| c::entries_from(&v))),
        Kind::Preview => Finished::Preview(r.and_then(|v| c::preview_from(&v))),
        Kind::Imported => Finished::Imported(r.and_then(|v| c::resource_from(&v))),
        Kind::Learned => Finished::Learned(r.and_then(|v| {
            v.as_int().map(|i| i as u64).ok_or_else(|| Error::new("remote.bad_message").arg("field", "learn"))
        })),
        Kind::Value | Kind::Download => Finished::Done(r.map(|_| ())),
    }
}

impl CorePort for RemotePort {
    fn pump(&mut self) -> bool {
        let mut changed = self.poll_retry();
        self.upload_errors();
        changed |= self.download_poll();
        self.sweep_watches();
        // Everything that arrived
        let mut closed = None;
        if let Some(l) = &self.live {
            let mut frames = Vec::new();
            loop {
                match l.incoming.try_recv() {
                    Ok(Incoming::Frame(f)) => frames.push(f),
                    Ok(Incoming::Closed(e)) => {
                        closed = Some(e);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        closed = Some(Error::new("remote.disconnected"));
                        break;
                    }
                }
            }
            for f in frames {
                // A telemetry frame that says what the last one said is not a change: an idle project does not
                // redraw the interface for it
                let before = (f.kind == KIND_TELEMETRY).then(|| self.telemetry.clone());
                let fk = f.kind;
                let result = self.incoming(f);
                let ch1 = match fk {
                    // A display frame is a change only when it moved something the interface can show
                    KIND_DISPLAY => std::mem::take(&mut self.display_moved),
                    _ => before.as_ref().is_none_or(|b| !same_telemetry(b, &self.telemetry)),
                };
                changed |= ch1;
                if let Err(e) = result {
                    // A message that does not decode means the two ends disagree: start over from a snapshot
                    closed = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = closed {
            self.on_disconnect(e);
            changed = true;
        }
        // Subscriptions asked by the reading calls (which take &self)
        let watches: Vec<Target> = std::mem::take(&mut *self.watch_new.borrow_mut());
        for t in watches {
            if let Ok(tv) = c::target_to(&t) {
                self.send(&Self::message("watch", [("target", tv), ("on", Value::bool(true))]));
            }
        }
        let displays: Vec<NodeId> = std::mem::take(&mut *self.display_new.borrow_mut());
        for n in displays {
            self.send(&Self::message("display", [("node", c::id_to(n)), ("on", Value::bool(true))]));
        }
        changed
    }

    fn finished(&mut self) -> Vec<(RequestId, Finished)> {
        std::mem::take(&mut self.finished)
    }

    fn root(&self) -> &Value {
        self.doc.root()
    }

    fn find(&self, id: NodeId) -> Option<Value> {
        self.doc.find(id)
    }

    fn feed(&mut self, topic: Topic) -> Feed {
        self.doc.feed(topic)
    }

    fn drain(&self, feed: &mut Feed) -> Option<Diff> {
        feed.drain(&self.doc)
    }

    fn modified(&self) -> bool {
        self.modified
    }

    fn can_undo(&self) -> bool {
        self.can_undo
    }

    fn can_redo(&self) -> bool {
        self.can_redo
    }

    fn apply(&mut self, label: Label, ops: Vec<EditOp>) -> Pending<Applied> {
        match c::ops_to(&ops) {
            Ok(o) => self.request(Kind::Applied, Self::message("apply", [("label", c::label_to(&label)), ("ops", o)])),
            Err(e) => Pending::Ready(Err(e)),
        }
    }

    fn run_action(&mut self, action: ActionId, params: Value) -> Pending<()> {
        self.request(
            Kind::Done,
            Self::message("run_action", [("action", Value::text(action.as_str())), ("params", params)]),
        )
    }

    fn undo(&mut self) -> Pending<()> {
        self.request(Kind::Done, Self::message("undo", []))
    }

    fn redo(&mut self) -> Pending<()> {
        self.request(Kind::Done, Self::message("redo", []))
    }

    fn begin_gesture(&mut self, label: Label) -> GestureId {
        let g = self.next_gesture;
        self.next_gesture += 1;
        self.send(&Self::message("gesture_begin", [("g", Value::int(g as i64)), ("label", c::label_to(&label))]));
        GestureId::from_raw(g)
    }

    fn gesture_apply(&mut self, g: &GestureId, ops: Vec<EditOp>) {
        if let Ok(o) = c::ops_to(&ops) {
            self.send(&Self::message("gesture_apply", [("g", Value::int(g.raw() as i64)), ("ops", o)]));
        }
    }

    fn gesture_commit(&mut self, g: GestureId) {
        self.send(&Self::message("gesture_commit", [("g", Value::int(g.raw() as i64))]));
    }

    fn gesture_cancel(&mut self, g: GestureId) {
        self.send(&Self::message("gesture_cancel", [("g", Value::int(g.raw() as i64))]));
    }

    fn param_write(&mut self, node: NodeId, param: &str, value: f32) {
        self.send(&Self::message(
            "param",
            [("node", c::id_to(node)), ("param", Value::text(param)), ("value", c::real_value(f64::from(value)))],
        ));
    }

    fn note_on(&mut self, track: NodeId, key: u8, velocity: u8) {
        self.send(&Self::message(
            "note_on",
            [
                ("track", c::id_to(track)),
                ("key", Value::int(i64::from(key))),
                ("velocity", Value::int(i64::from(velocity))),
            ],
        ));
    }

    fn note_off(&mut self, track: NodeId, key: u8) {
        self.send(&Self::message("note_off", [("track", c::id_to(track)), ("key", Value::int(i64::from(key)))]));
    }

    fn all_notes_off(&mut self, track: NodeId) {
        self.send(&Self::message("all_notes_off", [("track", c::id_to(track))]));
    }

    fn loading(&self, target: &Target) -> Loading {
        // A file on its way (an import's upload, an export's download) is the Biblioteca's loading, with its progress
        if *target == Target::Scan(lm_port::ScanKind::Library)
            && let Some(op) = self.transfers().into_iter().max_by_key(|o| o.since)
        {
            return if op.since < lm_port::LOADING_THRESHOLD {
                Loading::Pending
            } else {
                Loading::Visible { progress: op.progress, stage: Some(op.label), cancellable: true, since: op.since }
            };
        }
        if let Some(w) = self.loadings.borrow().get(target) {
            w.read.set(Instant::now());
            return w.value.clone();
        }
        // First asked: watched from now on; ready until the server says otherwise
        self.loadings.borrow_mut().insert(target.clone(), Watched::new(Loading::Ready));
        self.watch_new.borrow_mut().push(target.clone());
        Loading::Ready
    }

    fn activity(&self) -> Vec<OperationInfo> {
        let mut v = self.activity.clone();
        v.extend(self.transfers());
        v
    }

    fn cancel(&mut self, op: OperationId) {
        if op.0 & TRANSFER_OP != 0 {
            return self.cancel_transfer(op.0 & !TRANSFER_OP);
        }
        self.send(&Self::message("cancel", [("op", Value::int(op.0 as i64))]));
    }

    fn notices(&mut self) -> Vec<Notice> {
        let mut v = self.notices.clone();
        v.extend(self.link_notice.clone());
        v
    }

    fn dismiss_notice(&mut self, id: u64) {
        if id >= LINK_NOTICE {
            self.link_notice = None;
            return;
        }
        self.notices.retain(|n| n.id != id);
        self.send(&Self::message("dismiss", [("notice", Value::int(id as i64))]));
    }

    fn telemetry(&self) -> &TelemetryView {
        &self.telemetry
    }

    fn peaks(&mut self, resource: &Resource, level: u8, from: u64, to: u64) -> Pending<PeakBlock> {
        let key = (resource.key().to_owned(), level, from, to);
        if let Some(b) = self.cached_peaks(&key) {
            return Pending::Ready(Ok(b));
        }
        // The same block already asked and not yet answered: the caller waits for that answer, no second request
        if let Some((id, _)) = self.peaks_asked.iter().find(|(_, k)| **k == key) {
            return Pending::Waiting(*id);
        }
        let (Ok(f), Ok(t)) = (c::int_value(from), c::int_value(to)) else {
            return Pending::Ready(Err(bad("peaks range")));
        };
        let p = self.request(
            Kind::Peaks,
            Self::message(
                "peaks",
                [
                    ("resource", c::resource_to(resource)),
                    ("level", Value::int(i64::from(level))),
                    ("from", f),
                    ("to", t),
                ],
            ),
        );
        if let Pending::Waiting(id) = &p {
            self.peaks_asked.insert(*id, key);
        }
        p
    }

    fn tempo_map(&self) -> std::sync::Arc<lm_port::TempoMap> {
        self.tempo.get(self.root())
    }

    fn display(&self, node: NodeId) -> Option<DisplayView> {
        if let Some(d) = self.displays.borrow().get(&node) {
            d.read.set(Instant::now());
            return d.value.clone();
        }
        self.displays.borrow_mut().insert(node, Watched::new(None));
        self.display_new.borrow_mut().push(node);
        None
    }

    fn preferences(&self) -> &Value {
        &self.prefs
    }

    fn set_preference(&mut self, path: Vec<PathStep>, value: Value) -> Pending<()> {
        match c::path_to(&path) {
            Ok(p) => self.request(Kind::Done, Self::message("set_preference", [("path", p), ("value", value)])),
            Err(e) => Pending::Ready(Err(e)),
        }
    }

    fn status(&self) -> &Value {
        &self.status
    }

    fn ui(&self) -> &Value {
        &self.ui
    }

    /// The value law of a parameter, the one the server's session answers from its compiled ranges and its schemas:
    /// the plugins' parameters are linear over their schema's range, the desk's faders and sends are the gain law,
    /// the pan and the insert's wet have their own, the CC rack is stepped, the rest is the field's own range
    fn param_range(&self, node: NodeId, key: &str) -> Option<lm_port::ParamRange> {
        use lm_port::{ParamRange, RangeScale};
        let ty = self.doc.type_of(node)?;
        if ty == lm_doc::schemas::types::PLUGIN && key != "insert.wet" {
            let plugin = self.doc.find(node)?.get("plugin")?.as_text()?.to_owned();
            if let Some(spec) = self.cfg.schemas.resolve_param(&lm_doc::schemas::plugin_type(&plugin), key) {
                return Some(ParamRange { min: spec.min as f32, max: spec.max as f32, scale: RangeScale::Linear });
            }
        }
        if key.starts_with("cc.") && ty == lm_doc::schemas::types::TRACK {
            return Some(ParamRange { min: 0.0, max: 127.0, scale: RangeScale::Stepped });
        }
        match key {
            "pan" => return Some(ParamRange::linear(-1.0, 1.0)),
            "insert.wet" => return Some(ParamRange::linear(0.0, 1.0)),
            "volume" | "monitor" => return Some(ParamRange { min: 0.0, max: 4.0, scale: RangeScale::Gain }),
            k if lm_doc::schemas::VCA_GAIN.contains(&k) || lm_doc::schemas::FX_SEND.contains(&k) => {
                return Some(ParamRange { min: 0.0, max: 4.0, scale: RangeScale::Gain });
            }
            _ => {}
        }
        // the field's own range (following nested objects)
        let path = lm_doc::param_path(ty, key);
        let mut ty = ty;
        let mut kind = None;
        for (i, step) in path.iter().enumerate() {
            let PathStep::Key(k) = step else { break };
            let f = self.cfg.schemas.find(ty)?.find_field(k)?;
            if i + 1 < path.len() {
                match &f.kind {
                    lm_state::FieldKind::Object(t) => ty = t,
                    _ => break,
                }
            } else {
                kind = Some(f.kind.clone());
            }
        }
        Some(match kind {
            Some(lm_state::FieldKind::Real { min, max }) => ParamRange::linear(min as f32, max as f32),
            Some(lm_state::FieldKind::Int { min, max }) => {
                ParamRange { min: min as f32, max: max as f32, scale: RangeScale::Stepped }
            }
            _ => ParamRange::linear(0.0, 1.0),
        })
    }

    fn plugins(&self) -> Vec<lm_port::PluginInfo> {
        self.plugins.clone()
    }

    /// A plugin's main schema: the project's schemas have it (the same program on both ends)
    fn plugin_schema(&self, plugin: &str) -> Option<lm_state::NodeSchema> {
        self.cfg.schemas.find(&lm_doc::schemas::plugin_type(plugin)).cloned()
    }

    fn set_ui(&mut self, path: Vec<PathStep>, value: Value) -> Pending<()> {
        // shown at once (the server's answer confirms it, or its next `ui` corrects it)
        if let Ok(v) = self.ui.with_path(&path, value.clone()) {
            self.ui = v;
        }
        match c::path_to(&path) {
            Ok(p) => self.request(Kind::Done, Self::message("set_ui", [("path", p), ("value", value)])),
            Err(e) => Pending::Ready(Err(e)),
        }
    }

    fn midi_learn(&mut self, target: lm_port::MapTarget, scope: lm_port::MapScope) -> Pending<lm_port::LearnId> {
        self.midi_learn_button(target, scope, None)
    }

    fn midi_learn_button(
        &mut self,
        target: lm_port::MapTarget,
        scope: lm_port::MapScope,
        button: Option<lm_port::Button>,
    ) -> Pending<lm_port::LearnId> {
        let mut fields = vec![("target", c::map_target_to(&target)), ("scope", c::scope_to(scope))];
        if let Some(b) = button {
            fields.push(("button", c::button_to(b)));
        }
        let msg = Self::message("midi_learn", fields);
        self.request(Kind::Learned, msg)
    }

    fn cancel_learn(&mut self, id: lm_port::LearnId) {
        if self.learning == Some(id) {
            self.learning = None;
        }
        self.send(&Self::message("cancel_learn", [("learn", Value::int(id as i64))]));
    }

    fn learning(&self) -> Option<lm_port::LearnId> {
        self.learning
    }

    fn unmap(&mut self, target: &lm_port::MapTarget, scope: lm_port::MapScope) -> Pending<()> {
        let msg = Self::message("unmap", [("target", c::map_target_to(target)), ("scope", c::scope_to(scope))]);
        self.request(Kind::Done, msg)
    }

    fn drain_midi_ui(&mut self, out: &mut Vec<lm_port::MidiUiAction>) {
        out.append(&mut self.midi_ui);
    }

    fn midi_activity(&self, since: u64) -> (u64, Vec<lm_port::MidiActivity>) {
        (self.midi_counter, self.midi_activity.iter().filter(|(n, _)| *n > since).map(|(_, a)| a.clone()).collect())
    }

    fn devices(&mut self) -> Pending<Vec<DeviceInfo>> {
        self.request(Kind::Devices, Self::message("devices", []))
    }

    fn browse(&mut self, page: BrowsePage, parent: Option<EntryId>, show_hidden: bool) -> Pending<Vec<BrowseEntry>> {
        let parent = parent.map_or(Value::NULL, |p| Value::int(p.0 as i64));
        self.request(
            Kind::Entries,
            Self::message(
                "browse",
                [("page", Value::text(c::page_key(page))), ("parent", parent), ("hidden", Value::bool(show_hidden))],
            ),
        )
    }

    fn search(&mut self, query: &str) -> Pending<Vec<BrowseEntry>> {
        self.request(Kind::Entries, Self::message("search", [("query", Value::text(query))]))
    }

    fn prepare_preview(&mut self, entry: EntryId) -> Pending<Preview> {
        self.request(Kind::Preview, Self::message("prepare_preview", [("entry", Value::int(entry.0 as i64))]))
    }

    fn preview_play(&mut self, entry: EntryId, from: i64) {
        self.send(&Self::message("preview_play", [("entry", Value::int(entry.0 as i64)), ("from", Value::int(from))]));
    }

    fn preview_stop(&mut self) {
        self.send(&Self::message("preview_stop", []));
    }

    fn import(&mut self, path: PathBuf) -> Pending<Resource> {
        self.upload(path, Value::NULL, Kind::Imported)
    }

    fn import_server(&mut self, path: PathBuf) -> Pending<Resource> {
        self.request(
            Kind::Imported,
            Self::message("import_server", [("path", Value::text(path.display().to_string()))]),
        )
    }

    fn send_file(&mut self, path: PathBuf, use_: lm_port::FileUse) -> Pending<()> {
        let purpose = match use_ {
            lm_port::FileUse::Midi { at } => Value::object([("kind", Value::text("midi")), ("at", Value::int(at))]),
            lm_port::FileUse::Field { node, field } => Value::object([
                ("kind", Value::text("field")),
                ("node", c::id_to(node)),
                ("field", Value::text(field.as_str())),
            ]),
            lm_port::FileUse::Tuning { track, keymap } => Value::object([
                ("kind", Value::text("tuning")),
                ("track", c::id_to(track)),
                ("keymap", Value::bool(keymap)),
            ]),
        };
        self.upload(path, purpose, Kind::Done)
    }

    fn download(&mut self, file: &str, to: PathBuf) -> Pending<()> {
        let id = self.next_request;
        self.next_request += 1;
        if self.live.is_none() {
            return Pending::Ready(Err(Error::new("remote.disconnected")));
        }
        let mut name = to.file_name().map(|n| n.to_os_string()).unwrap_or_default();
        name.push(".lmpart");
        let part = to.with_file_name(name);
        self.downloads.insert(
            id,
            DownloadJob {
                file: file.to_owned(),
                to,
                part,
                started: Instant::now(),
                size: None,
                offset: 0,
                received: 0,
                tx: None,
                thread: None,
                written: Arc::new(AtomicU64::new(0)),
                result: Arc::new(Mutex::new(None)),
                restarted: false,
            },
        );
        self.requests.insert(id, Kind::Download);
        if let Err(e) = self.start_download(id) {
            self.downloads.remove(&id);
            self.requests.remove(&id);
            return Pending::Ready(Err(e));
        }
        Pending::Waiting(id)
    }

    fn remote(&self) -> Option<lm_port::RemoteInfo> {
        let (server, role, link) = match &self.connection {
            Connection::Connected { role, server } => (server.clone(), role.key().to_owned(), lm_port::Link::Connected),
            Connection::Reconnecting { since, attempts, .. } => (
                String::new(),
                self.role_key(),
                lm_port::Link::Reconnecting { attempts: *attempts, since: since.elapsed() },
            ),
            Connection::Failed(e) => (String::new(), self.role_key(), lm_port::Link::Failed(e.clone())),
        };
        let server = if server.is_empty() { self.server_name.clone() } else { server };
        Some(lm_port::RemoteInfo { server, role, link })
    }

    fn set_favorite(&mut self, entry: EntryId, on: bool) -> Pending<()> {
        self.request(
            Kind::Done,
            Self::message("set_favorite", [("entry", Value::int(entry.0 as i64)), ("on", Value::bool(on))]),
        )
    }
}

#[cfg(test)]
mod upload_generation_tests {
    use super::*;

    /// M6: a cancelled attempt stays stopped even after a newer one starts from the same job
    #[test]
    fn an_old_upload_thread_never_resumes() {
        let job = UploadJob {
            path: PathBuf::new(),
            ext: String::new(),
            purpose: Value::NULL,
            started: Instant::now(),
            hash: Mutex::new(None),
            acked: AtomicU64::new(0),
            known: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            error: Mutex::new(None),
        };
        let old = job.generation.load(Ordering::Acquire);
        assert!(!job.stopped(old));
        job.cancel();
        let new = job.generation.load(Ordering::Acquire);
        assert!(job.stopped(old));
        assert!(!job.stopped(new));
    }
}

#[cfg(test)]
mod display_noise_tests {
    use super::*;

    fn view(f: Vec<f32>) -> DisplayView {
        DisplayView { kind: Arc::from("rack"), frame: Arc::from(f) }
    }

    /// Frames of a silent rack (a goniometer and a correlation that only carry noise) never count as a change; a
    /// real level change does, and so do NaN appearing and a counter moving
    #[test]
    fn silence_is_not_a_change() {
        let base = {
            let mut f = vec![0.0f32; 140];
            f[5] = 0.019;
            f[134] = f32::NAN;
            f
        };
        let mut shown = view(base.clone());
        let mut moved = 0;
        for i in 0..100 {
            let mut f = base.clone();
            f[5] += ((i % 5) as f32 - 2.0) * 2e-3;
            for k in 6..20 {
                f[k] = ((i * k) % 11) as f32 * 1e-7 - 5e-7;
            }
            let v = view(f);
            if !display_same(&shown, &v) {
                shown = v;
                moved += 1;
            }
        }
        assert_eq!(moved, 0, "silence for 100 frames");
        let mut loud = base.clone();
        loud[2] = 6.0;
        assert!(!display_same(&shown, &view(loud)), "a gain reduction of 6 dB moves");
        let mut clip = base.clone();
        clip[1] = 1.0;
        assert!(!display_same(&shown, &view(clip)), "the clip counter moves");
        let mut quiet = base.clone();
        quiet[134] = -103.4;
        let mut quieter = base.clone();
        quieter[134] = -102.9;
        assert!(display_same(&view(quiet), &view(quieter)), "the noise under the gate is the same");
        let mut nan = base.clone();
        nan[134] = -23.0;
        assert!(!display_same(&shown, &view(nan)), "a loudness that appears moves");
        assert!(!display_same(&shown, &view(vec![0.0; 3])), "another length moves");
    }

    fn idle(load: f32, playing: bool) -> TelemetryView {
        TelemetryView {
            position: lm_port::Position {
                samples: 0,
                host_time: lm_port::HostTime(0),
                sample_rate: 48_000,
                playing,
                recording: false,
            },
            meters: Default::default(),
            inputs: Vec::new(),
            input_devices: Vec::new(),
            recording: Vec::new(),
            counting_in: false,
            pre_roll: false,
            xruns: 0,
            xrun_marks: Vec::new(),
            load,
            hand_won: Vec::new(),
        }
    }

    /// The load of a stopped engine flipping between 0.08 and 1.2 for 100 frames is no change; while playing it is
    #[test]
    fn a_stopped_engines_load_is_not_a_change() {
        let mut moved = 0;
        let mut shown = idle(0.08, false);
        for i in 0..100 {
            let next = idle(if i % 2 == 0 { 1.2 } else { 0.08 }, false);
            if !same_telemetry(&shown, &next) {
                moved += 1;
            }
            shown = next;
        }
        assert_eq!(moved, 0);
        assert!(!same_telemetry(&idle(0.08, true), &idle(1.2, true)), "playing, an overload is shown");
    }
}
