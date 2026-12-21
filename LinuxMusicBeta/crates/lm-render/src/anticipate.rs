//! The lead engine (docs/processamento-antecipado.md, section 2): a second [`Renderer`], driven by a thread of its own
//! instead of the device, that renders the anticipated nodes in big blocks ahead of the playhead and writes the
//! boundary nodes' output into lead rings ([`crate::lead`]). The live engine reads the rings in lock step.
//!
//! The lead engine's program is built like any other ([`crate::ProgramBuilder`]); its boundary nodes carry a
//! [`crate::LeadWriter`] (`lead_output`) and the renderer writes their blocks into it after every pass.
//! Everything else (installs, parameters, commands, telemetry) goes through its own [`EngineControl`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lm_base::HostTime;

use crate::command::Command;
use crate::engine::{EngineControl, engine_with};
use crate::install::Install;
use crate::lead::{LeadReader, LeadWriter, lead_link};
use crate::renderer::{DeviceBlock, Renderer};
use crate::spec::{Limits, ProcessSpec, RenderThreads, ThreadKind};

/// How long the lead thread sleeps when it is stopped with no ring (nothing to render). Every path that gives it work
/// unparks it (`send`, `install`, `stop`), so this only bounds the wait for what has no wake-up of its own
const IDLE_PARK: Duration = Duration::from_millis(50);

/// How the lead engine runs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeadConfig {
    /// Frames per block of the lead engine (1024 to 4096)
    pub block: usize,
    /// How far ahead of the playhead it may render, in frames
    pub anticipation: usize,
}

impl LeadConfig {
    /// The anticipation setting in milliseconds (default 200, 50 to 1000), at `rate`
    pub fn from_millis(rate: u32, millis: u32, block: usize) -> Self {
        let millis = millis.clamp(50, 1000);
        Self { block, anticipation: (u64::from(rate) * u64::from(millis) / 1000) as usize }
    }

    pub fn capacity(&self) -> usize {
        self.anticipation.div_ceil(self.block).max(1) * self.block + self.block
    }
}

/// What the thread tells the session
#[derive(Debug, Default)]
struct Status {
    /// The lead renderer's epoch as of the last block
    epoch: AtomicU64,
    /// Frames of that epoch in the rings (the smallest ring)
    primed: AtomicU64,
    blocks: AtomicU64,
    /// Frames the fullest ring holds unread: how far ahead of the playhead the lead engine is
    queued: AtomicU64,
    /// Transport commands sent so far: while the renderer has taken fewer, a command is on its way and the lead
    /// thread renders even if the rings are full (the new epoch frees them)
    sent: AtomicU64,
    stop: AtomicBool,
}

/// The lead engine: its control half and its thread
pub struct LeadEngine {
    control: EngineControl,
    status: Arc<Status>,
    handle: Option<JoinHandle<()>>,
    /// The lead thread, to wake it when a command arrives or the engine stops
    waker: std::thread::Thread,
    config: LeadConfig,
    spec: ProcessSpec,
}

impl std::fmt::Debug for LeadEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeadEngine").field("config", &self.config).finish()
    }
}

/// Starts a lead engine for programs of `spec` (the live engine's rate; `max_block` is replaced by the lead block).
/// Its programs say where their output goes: [`crate::ProgramBuilder::lead_output`] gives a boundary node a ring
/// ([`LeadEngine::link`] makes one of the right size), and the live program reads it with
/// [`crate::ProgramBuilder::lead_input`]
pub fn lead_engine(spec: ProcessSpec, limits: Limits, threads: RenderThreads, config: LeadConfig) -> LeadEngine {
    assert!(config.block > 0, "a lead engine with no block");
    let spec = ProcessSpec { max_block: config.block, ..spec };
    // The lead engine's pool: its own workers, so heavy anticipated nodes run on all the cores it was given
    let (control, renderer) = engine_with(spec, limits, threads.clone());
    let status = Arc::new(Status::default());
    let thread_status = status.clone();
    let handle = std::thread::Builder::new()
        .name("lm-lead".into())
        .spawn(move || {
            // The lead thread has a kind of its own: the session's hook gives it a priority below the audio thread's
            let mut task = Some(renderer);
            threads.run(ThreadKind::Lead, &mut || {
                if let Some(renderer) = task.take() {
                    run(renderer, config, &thread_status);
                }
            });
        })
        .expect("spawning the lead thread");
    let waker = handle.thread().clone();
    LeadEngine { control, status, handle: Some(handle), waker, config, spec }
}

fn run(mut renderer: Renderer, config: LeadConfig, status: &Status) {
    let block_time = Duration::from_nanos(config.block as u64 * 1_000_000_000 / u64::from(renderer.spec().sample_rate));
    // When the next block is due while playing with no ring (see below)
    let mut due: Option<Instant> = None;
    while !status.stop.load(Ordering::Acquire) {
        // Room for a whole block in every boundary ring, or a transport command on its way (the new epoch frees
        // the rings: the stale frames are dead)
        if renderer.lead_room() < config.block && status.sent.load(Ordering::Acquire) <= renderer.epoch() {
            // No room for a block, but installs and commands must not wait for the rings to drain (a ring nobody
            // reads any more would hold them back for ever): a block of no frames takes them
            renderer.render(DeviceBlock {
                frames: 0,
                host_time: HostTime::now(),
                inputs: &[],
                outputs: &mut [],
                capture_lost: 0,
                late_by: 0,
            });
            status.primed.store(renderer.lead_primed(), Ordering::Release);
            status.epoch.store(renderer.epoch(), Ordering::Release);
            // Playing, the rings drain in real time and the next block must not wait. Stopped, nothing reads them and
            // there is nothing to anticipate: sleep until a command, an install or the stop flag unparks the thread
            let wait = if renderer.is_playing() { Duration::from_micros(400) } else { IDLE_PARK };
            std::thread::park_timeout(wait);
            continue;
        }
        // No boundary ring at all (no lead output): no block is handed over, so there is nothing to render. Installs
        // are taken only by a render (a ring may come in one), so a block of no frames takes them. While stopped the
        // thread sleeps until a command, an install or the stop flag wakes it (`send`, `install`, `stop` unpark it),
        // with a cap of `IDLE_PARK` in case a wake-up is missed.
        // While playing, the playhead runs on in real time (the device's pace, the live engine's), so the lead
        // renders one block each time it is due: a ring made later then starts within a block of the playhead
        let mut paced = false;
        if renderer.lead_room() == usize::MAX && status.sent.load(Ordering::Acquire) <= renderer.epoch() {
            renderer.render(DeviceBlock {
                frames: 0,
                host_time: HostTime::now(),
                inputs: &[],
                outputs: &mut [],
                capture_lost: 0,
                late_by: 0,
            });
            status.primed.store(renderer.lead_primed(), Ordering::Release);
            status.epoch.store(renderer.epoch(), Ordering::Release);
            let now = Instant::now();
            if !renderer.is_playing() {
                due = None;
                std::thread::park_timeout(IDLE_PARK);
                continue;
            }
            let next = *due.get_or_insert(now);
            if now < next {
                std::thread::park_timeout(Duration::from_millis(1));
                continue;
            }
            paced = true;
        } else {
            due = None;
        }
        // Live notes played on an anticipated track carry the real time they were sent at: the block's host time is
        // the real one too, so they sound at its start
        let at = HostTime::now();
        renderer.render(DeviceBlock {
            frames: config.block,
            host_time: at,
            inputs: &[],
            outputs: &mut [],
            capture_lost: 0,
            late_by: 0,
        });
        status.primed.store(renderer.lead_primed(), Ordering::Release);
        status.queued.store(renderer.lead_queued() as u64, Ordering::Relaxed);
        status.epoch.store(renderer.epoch(), Ordering::Release);
        status.blocks.fetch_add(1, Ordering::Relaxed);
        // Without a ring, the next block is due one block-time after this one's due time (or after now, when a
        // command made this block): the playhead's real time reaches it then
        if renderer.lead_room() == usize::MAX {
            let base = if paced { due.unwrap_or_else(Instant::now) } else { Instant::now() };
            due = Some(base + block_time);
        }
    }
}

impl LeadEngine {
    pub fn config(&self) -> LeadConfig {
        self.config
    }

    /// The lead engine's own control half: installs, parameters (applied with the anticipation delay), telemetry
    pub fn control(&mut self) -> &mut EngineControl {
        &mut self.control
    }

    /// The same, to read (`installs_in_flight`) and to write parameters
    pub fn control_ref(&self) -> &EngineControl {
        &self.control
    }

    /// The spec the lead engine's programs are built for (the live rate, the lead block)
    pub fn spec(&self) -> ProcessSpec {
        self.spec
    }

    /// A ring of `channels` channels for a boundary node, sized for this engine's anticipation
    pub fn link(&self, channels: usize) -> (LeadWriter, LeadReader) {
        lead_link(channels, self.config.capacity())
    }

    /// Installs into the lead engine, and wakes its thread: an idle lead thread sleeps up to [`IDLE_PARK`], so an
    /// install (a new ring, the frames of a moved node) must not wait for that
    pub fn install(&mut self, install: Install) -> lm_base::Result<()> {
        let sent = self.control.install(install);
        self.waker.unpark();
        sent
    }

    /// Sends a command to the lead engine. A transport command must reach it before it reaches the live engine
    /// (priming, `primed`)
    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        let transport = matches!(command, Command::Play | Command::Stop | Command::Locate { .. });
        let sent = self.control.commands().send(command);
        if sent.is_ok() && transport {
            self.status.sent.fetch_add(1, Ordering::Release);
        }
        if sent.is_ok() {
            self.waker.unpark();
        }
        sent
    }

    /// Whether the lead engine has taken the commands up to `epoch` and rendered at least `frames` of it into every
    /// ring: the live engine may take the same commands now and find its frames waiting
    pub fn primed(&self, epoch: u64, frames: usize) -> bool {
        self.status.epoch.load(Ordering::Acquire) >= epoch
            && self.status.primed.load(Ordering::Acquire) >= frames as u64
    }

    /// How far ahead of the playhead the lead engine is, in frames (what the rings hold unread when it last looked)
    pub fn queued(&self) -> usize {
        self.status.queued.load(Ordering::Relaxed) as usize
    }

    /// Blocks of the lead engine rendered so far
    pub fn blocks(&self) -> u64 {
        self.status.blocks.load(Ordering::Relaxed)
    }

    /// Stops the thread and waits for it
    pub fn stop(&mut self) {
        self.status.stop.store(true, Ordering::Release);
        self.waker.unpark();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for LeadEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
