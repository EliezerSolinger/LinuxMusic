//! A second card in the engine: the client's (`docs/streaming-audio.md` 8). Its inputs come after the main card's in
//! the engine's input list, so a track reads them by a channel number like any other; its blocks carry their own
//! measured lag and damaged flag ([`BlockQuality`]), which the recorder applies to the inputs that read them
//! (`RecordSender::set_remote_from`). The main card stays the clock and the master: nothing here waits for the remote
//! card, and what it has not delivered is silence (marked damaged)

use crate::record::BlockQuality;

const NO_PORT: u32 = u32::MAX;

/// The most channels of both cards together that one callback carries
pub const MAX_ENGINE_INPUTS: usize = 64;

/// A MIDI message the remote card's musician played: when the block it belongs to is rendered it sounds at once, and
/// it is recorded `back` frames before that block starts: the instant the musician heard when playing it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteMessage {
    pub bytes: [u8; 3],
    pub back: u32,
}

/// A remote card that the device driver reads once per block. Every method but the first four runs on the audio
/// thread: no allocation, no lock, no system call
pub trait RemoteInputs: Send {
    /// How the card is shown ("Placa do cliente")
    fn name(&self) -> String;
    fn in_channels(&self) -> usize;
    /// How many of the main card's first output channels (the full mix) go to the remote card
    fn out_channels(&self) -> usize;
    fn is_connected(&self) -> bool;
    /// Fills `inputs` (`in_channels()` slices of at least `frames`) with what the remote card captured for this
    /// block, and says how the block is: its measured lag and whether it was concealed or lost
    fn begin_block(&mut self, frames: usize, inputs: &mut [&mut [f32]]) -> BlockQuality;
    /// The block the engine rendered: the first `out_channels()` outputs, for the remote card to play
    fn end_block(&mut self, frames: usize, outputs: &[&[f32]]);
    /// The MIDI port the card's messages go to (the session gives it one), if any
    fn midi_port(&self) -> Option<u16> {
        None
    }
    /// The next MIDI message of the card, after `begin_block` of the block about to be rendered
    fn pop_midi(&mut self) -> Option<RemoteMessage> {
        None
    }
}

/// A remote card the session keeps across device switches: every new [`crate::Device`] gets a clone of the handle,
/// and the audio thread reads it with `try_lock` (never waits: a block it cannot take is silent and damaged). Only
/// one driver runs at a time, so the lock is free in practice
#[derive(Clone)]
pub struct SharedRemote {
    inner: std::sync::Arc<std::sync::Mutex<Box<dyn RemoteInputs>>>,
    /// The MIDI port the session gave the card (`NO_PORT`: none yet)
    port: std::sync::Arc<std::sync::atomic::AtomicU32>,
    in_channels: usize,
    out_channels: usize,
}

impl std::fmt::Debug for SharedRemote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedRemote").field("in_channels", &self.in_channels).finish()
    }
}

impl SharedRemote {
    pub fn new(card: Box<dyn RemoteInputs>) -> Self {
        let (in_channels, out_channels) = (card.in_channels(), card.out_channels());
        Self {
            inner: std::sync::Arc::new(std::sync::Mutex::new(card)),
            port: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(NO_PORT)),
            in_channels,
            out_channels,
        }
    }

    /// Gives the card's MIDI messages a port of the engine
    pub fn set_midi_port(&self, port: u16) {
        self.port.store(u32::from(port), std::sync::atomic::Ordering::Release);
    }

    /// The display name and the connection, for the main thread
    pub fn status(&self) -> (String, bool) {
        let card = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (card.name(), card.is_connected())
    }
}

impl RemoteInputs for SharedRemote {
    fn name(&self) -> String {
        self.status().0
    }

    fn in_channels(&self) -> usize {
        self.in_channels
    }

    fn out_channels(&self) -> usize {
        self.out_channels
    }

    fn is_connected(&self) -> bool {
        self.status().1
    }

    fn begin_block(&mut self, frames: usize, inputs: &mut [&mut [f32]]) -> BlockQuality {
        match self.inner.try_lock() {
            Ok(mut card) => card.begin_block(frames, inputs),
            Err(_) => {
                for i in inputs.iter_mut() {
                    i[..frames].fill(0.0);
                }
                BlockQuality { lag_frames: None, damaged: true }
            }
        }
    }

    fn end_block(&mut self, frames: usize, outputs: &[&[f32]]) {
        if let Ok(mut card) = self.inner.try_lock() {
            card.end_block(frames, outputs);
        }
    }

    fn midi_port(&self) -> Option<u16> {
        u16::try_from(self.port.load(std::sync::atomic::Ordering::Acquire)).ok()
    }

    fn pop_midi(&mut self) -> Option<RemoteMessage> {
        self.inner.try_lock().ok()?.pop_midi()
    }
}
