//! `TeeCallback`: the client's card added to a device callback that already runs the server's own card (the full mix
//! to the client, (b) of the plan; the client's inputs after the card's, (c)). The inner callback is the engine's driver
//! and is called exactly as without a client: same blocks, same outputs, bit for bit.

use lm_io::DeviceCallback;
use lm_render::DeviceBlock;

use crate::session::ClientDevice;

const MAX: usize = 32;

/// Wraps a callback. Inputs the inner sees: the card's, then the client's `in_channels`. The first `tap` output channels
/// of the card (the full mix, usually 2) go to the client
pub struct TeeCallback {
    inner: Box<dyn DeviceCallback>,
    device: ClientDevice,
    tap: usize,
    remote_in: Vec<Vec<f32>>,
}

impl std::fmt::Debug for TeeCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeeCallback").field("tap", &self.tap).finish()
    }
}

impl TeeCallback {
    pub fn new(inner: Box<dyn DeviceCallback>, device: ClientDevice, tap: usize, max_block: usize) -> Self {
        let n = device.in_channels();
        Self { inner, device, tap, remote_in: vec![vec![0.0; max_block]; n] }
    }

    pub fn device(&mut self) -> &mut ClientDevice {
        &mut self.device
    }
}

impl DeviceCallback for TeeCallback {
    fn process(&mut self, block: DeviceBlock<'_, '_>) {
        let frames = block.frames;
        if frames > self.remote_in.first().map_or(usize::MAX, Vec::len) {
            // A block bigger than announced: the client is skipped, the engine is not
            self.inner.process(block);
            return;
        }
        {
            let mut refs: [&mut [f32]; MAX] = Default::default();
            let n = self.remote_in.len().min(MAX);
            for (r, v) in refs.iter_mut().zip(self.remote_in.iter_mut()) {
                *r = &mut v[..frames];
            }
            self.device.begin_block(frames, &mut refs[..n]);
        }
        let mut ins: [&[f32]; MAX] = Default::default();
        let mut k = 0;
        for c in block.inputs.iter().take(MAX) {
            ins[k] = c;
            k += 1;
        }
        for v in self.remote_in.iter().take(MAX - k.min(MAX)) {
            ins[k] = &v[..frames];
            k += 1;
        }
        let mut outs: [&mut [f32]; MAX] = Default::default();
        let mut n_out = 0;
        for o in block.outputs.iter_mut().take(MAX) {
            outs[n_out] = &mut **o;
            n_out += 1;
        }
        self.inner.process(DeviceBlock {
            frames,
            host_time: block.host_time,
            inputs: &ins[..k],
            outputs: &mut outs[..n_out],
            capture_lost: block.capture_lost,
            late_by: block.late_by,
        });
        let mut tap: [&[f32]; MAX] = Default::default();
        let t = self.tap.min(n_out);
        for (i, o) in outs.iter().take(t).enumerate() {
            tap[i] = &o[..frames];
        }
        self.device.end_block(frames, &tap[..t]);
    }

    fn finish(&mut self) {
        self.inner.finish();
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self.inner.into_any()
    }
}
