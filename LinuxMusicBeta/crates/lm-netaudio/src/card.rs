//! The client's card as an input device of the engine (`docs/streaming-audio.md` 8): `lm_io::RemoteInputs` over
//! [`ClientDevice`]. The engine's driver calls it once per block; each block says how long ago the musician heard what
//! it holds (`lag_frames`) and whether it was concealed or lost (`damaged`), and the recorder places the take by the
//! first and marks the second. A card with no client connected delivers silence, marked damaged

use lm_io::{BlockQuality, RemoteInputs};

use crate::session::ClientDevice;

impl RemoteInputs for ClientDevice {
    fn name(&self) -> String {
        "Client card".to_owned()
    }

    fn in_channels(&self) -> usize {
        ClientDevice::in_channels(self)
    }

    fn out_channels(&self) -> usize {
        ClientDevice::out_channels(self)
    }

    fn is_connected(&self) -> bool {
        ClientDevice::is_connected(self)
    }

    fn begin_block(&mut self, frames: usize, inputs: &mut [&mut [f32]]) -> BlockQuality {
        let b = ClientDevice::begin_block(self, frames, inputs);
        BlockQuality { lag_frames: b.lag_frames.or(b.lag_smooth), damaged: b.damaged }
    }

    fn end_block(&mut self, frames: usize, outputs: &[&[f32]]) {
        ClientDevice::end_block(self, frames, outputs);
    }

    fn midi_port(&self) -> Option<u16> {
        // the session gives the card a port through `SharedRemote`, which answers for it
        None
    }

    fn pop_midi(&mut self) -> Option<lm_io::RemoteMessage> {
        let m = self.midi().pop().ok()?;
        // `heard` is on the downlink's position; `position()` is where the block about to be rendered starts
        let back = u32::try_from((self.position() as i64 - m.heard).max(0)).unwrap_or(u32::MAX);
        Some(lm_io::RemoteMessage { bytes: m.bytes, back })
    }
}
