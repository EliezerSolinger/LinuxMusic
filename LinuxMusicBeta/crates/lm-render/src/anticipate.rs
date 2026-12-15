//! The lead engine (docs/processamento-antecipado.md, section 2): a second [`Renderer`], driven by a thread of its own
//! instead of the device, that renders the anticipated nodes in big blocks ahead of the playhead and writes the
//! boundary nodes' output into lead rings ([`crate::lead`]). The live engine reads the rings in lock step.
//!
//! The lead engine's program is built like any other ([`crate::ProgramBuilder`]); its device output channels are the
//! boundary: ring `r` is fed by `channels[r]` consecutive device channels, starting at [`LeadEngine::first_channel`].
//! Everything else (installs, parameters, commands, telemetry) goes through its own [`EngineControl`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use lm_base::HostTime;

use crate::command::Command;
use crate::engine::{EngineControl, engine_with};
use crate::lead::{LeadReader, LeadWriter, lead_link};
use crate::renderer::{DeviceBlock, Renderer};
use crate::spec::{Limits, ProcessSpec, RenderThreads, ThreadKind};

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

    fn capacity(&self) -> usize {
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
    firsts: Vec<usize>,
    config: LeadConfig,
}

impl std::fmt::Debug for LeadEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeadEngine").field("config", &self.config).finish()
    }
}

/// Starts a lead engine for programs of `spec` (the live engine's rate; `max_block` is replaced by the lead block)
/// with one ring per entry of `channels`. Returns the engine and the readers to give the live program
/// ([`crate::ProgramBuilder::lead_input`])
pub fn lead_engine(
    spec: ProcessSpec,
    limits: Limits,
    threads: RenderThreads,
    config: LeadConfig,
    channels: &[usize],
) -> (LeadEngine, Vec<LeadReader>) {
    assert!(config.block > 0 && !channels.is_empty(), "a lead engine with no block or no ring");
    let spec = ProcessSpec { max_block: config.block, ..spec };
    // The lead engine's pool: its own workers, so heavy anticipated nodes run on all the cores it was given
    let (control, renderer) = engine_with(spec, limits, threads.clone());
    let mut writers = Vec::with_capacity(channels.len());
    let mut readers = Vec::with_capacity(channels.len());
    let mut firsts = Vec::with_capacity(channels.len());
    let mut next = 0;
    for &c in channels {
        let (w, r) = lead_link(c, config.capacity());
        writers.push(w);
        readers.push(r);
        firsts.push(next);
        next += c;
    }
    let status = Arc::new(Status::default());
    let thread_status = status.clone();
    let handle = std::thread::Builder::new()
        .name("lm-lead".into())
        .spawn(move || {
            // The lead thread is a render worker as far as priorities go (real-time group, QoS)
            let index = limits.workers;
            let mut task = Some((renderer, writers));
            threads.run(ThreadKind::Worker(index), &mut || {
                if let Some((renderer, writers)) = task.take() {
                    run(renderer, writers, config, next, &thread_status);
                }
            });
        })
        .expect("spawning the lead thread");
    (LeadEngine { control, status, handle: Some(handle), firsts, config }, readers)
}

fn run(mut renderer: Renderer, mut writers: Vec<LeadWriter>, config: LeadConfig, total: usize, status: &Status) {
    let rate = u64::from(renderer.spec().sample_rate);
    let mut outputs = vec![vec![0.0f32; config.block]; total];
    let mut time = HostTime(1_000_000_000);
    let mut epoch = 0;
    for w in &mut writers {
        w.begin_epoch(epoch);
    }
    while !status.stop.load(Ordering::Acquire) {
        let room = writers.iter().map(LeadWriter::free).min().unwrap_or(0);
        if room < config.block && status.sent.load(Ordering::Acquire) <= epoch {
            std::thread::park_timeout(Duration::from_micros(400));
            continue;
        }
        let at = time;
        time = HostTime(time.0 + (config.block as u64 * 1_000_000_000) / rate);
        {
            let mut refs: Vec<&mut [f32]> = outputs.iter_mut().map(|c| &mut c[..]).collect();
            renderer.render(DeviceBlock {
                frames: config.block,
                host_time: at,
                inputs: &[],
                outputs: &mut refs,
                capture_lost: 0,
                late_by: 0,
            });
        }
        // The commands of this block were taken at its start, so the whole block belongs to their epoch
        if renderer.epoch() != epoch {
            epoch = renderer.epoch();
            for w in &mut writers {
                w.begin_epoch(epoch);
            }
        }
        let mut first = 0;
        for w in &mut writers {
            let c = w.channels();
            let planes: Vec<&[f32]> = outputs[first..first + c].iter().map(|p| &p[..]).collect();
            w.write(&planes, config.block);
            first += c;
        }
        status.primed.store(writers.iter().map(|w| w.primed() as u64).min().unwrap_or(0), Ordering::Release);
        status.epoch.store(epoch, Ordering::Release);
        status.blocks.fetch_add(1, Ordering::Relaxed);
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

    /// The device channel where ring `r`'s channels start in the lead program's outputs
    pub fn first_channel(&self, ring: usize) -> usize {
        self.firsts[ring]
    }

    /// Sends a command to the lead engine. A transport command must reach it before it reaches the live engine
    /// (priming, `primed`)
    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        let transport = matches!(command, Command::Play | Command::Stop | Command::Locate { .. });
        let sent = self.control.commands().send(command);
        if sent.is_ok() && transport {
            self.status.sent.fetch_add(1, Ordering::Release);
        }
        sent
    }

    /// Whether the lead engine has taken the commands up to `epoch` and rendered at least `frames` of it into every
    /// ring: the live engine may take the same commands now and find its frames waiting
    pub fn primed(&self, epoch: u64, frames: usize) -> bool {
        self.status.epoch.load(Ordering::Acquire) >= epoch
            && self.status.primed.load(Ordering::Acquire) >= frames as u64
    }

    /// Blocks of the lead engine rendered so far
    pub fn blocks(&self) -> u64 {
        self.status.blocks.load(Ordering::Relaxed)
    }

    /// Stops the thread and waits for it
    pub fn stop(&mut self) {
        self.status.stop.store(true, Ordering::Release);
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
