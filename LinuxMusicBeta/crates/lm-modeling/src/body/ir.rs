//! Body impulse response by uniformly partitioned FFT convolution (docs 4.11, 4.18), and the hybrid body
//! (modal set for the low modes plus a short FIR).
//!
//! [`PartitionedConvolver`]: the filter is cut in partitions of `P` samples, each transformed once (zero-padded to
//! `2P`); the input's spectra of the last `parts` blocks are kept in a frequency-domain delay line, each block of
//! `P` input samples costs one forward FFT, `parts` complex multiply-accumulates per bin and one inverse FFT per
//! zone (overlap-save). A block's output is ready when the block ends, so the plain form has `P` samples of
//! latency. The low-latency form takes the first `P` taps out of the partitions and runs them directly, sample
//! by sample, then the tail `h[P..]` through the partitions: the tail's output for the block just ended is exactly
//! what the next block needs from lag `P` on, so the total latency is zero. Cost per sample per zone: `P` taps
//! plus `parts (P+1) 4 / P` flops plus the FFTs.
//!
//! All state is allocated in `new`. `retune` changes the gain only; another IR or partition size is a new body
//! (built off the audio thread, as a model switch is).

use crate::numeric::flush;
use crate::rate::{MAX_ZONES, SampleRate};
use crate::stage::{Body, Stage};
use lm_dsp::fft::{Complex, RealFft};

use super::modal_body::{ModalBody, ModalBodyParams};

/// Uniformly partitioned convolution of one input with `zones` filters.
#[derive(Debug)]
pub struct PartitionedConvolver {
    p: usize,
    zones: usize,
    low_latency: bool,
    fft: RealFft,
    parts: usize,
    /// `zones x parts x (p + 1)`
    spec: Vec<Complex>,
    /// `parts x (p + 1)`
    fdl: Vec<Complex>,
    fdl_pos: usize,
    /// `[previous block, current block]`
    inbuf: Vec<f32>,
    pos: usize,
    acc: Vec<Complex>,
    tmp: Vec<f32>,
    /// previous block's tail output, `zones x p`
    out: Vec<f32>,
    /// reversed head taps, `zones x p` (low-latency form)
    head: Vec<f32>,
    /// doubled input ring for the direct head, `2p`
    hist: Vec<f32>,
    hw: usize,
}

impl PartitionedConvolver {
    /// Build (allocates). `irs` are the filters (all zones share the input); `partition` a power of two, at
    /// least 16; `low_latency` runs the first `partition` taps directly.
    pub fn new(irs: &[&[f32]], partition: usize, low_latency: bool) -> Self {
        let p = partition.next_power_of_two().max(16);
        let zones = irs.len();
        let skip = if low_latency { p } else { 0 };
        let longest = irs.iter().map(|h| h.len()).max().unwrap_or(0);
        let parts = longest.saturating_sub(skip).div_ceil(p).max(1);
        let bins = p + 1;
        let mut fft = RealFft::new(2 * p);
        let mut spec = vec![Complex::ZERO; zones * parts * bins];
        let mut head = vec![0.0f32; zones * p];
        let mut frame = vec![0.0f32; 2 * p];
        for (z, h) in irs.iter().enumerate() {
            if low_latency {
                for k in 0..p.min(h.len()) {
                    head[z * p + (p - 1 - k)] = h[k];
                }
            }
            for j in 0..parts {
                frame.fill(0.0);
                let start = skip + j * p;
                if start < h.len() {
                    let end = (start + p).min(h.len());
                    frame[..end - start].copy_from_slice(&h[start..end]);
                }
                let at = (z * parts + j) * bins;
                fft.forward(&frame, &mut spec[at..at + bins]);
            }
        }
        Self {
            p,
            zones,
            low_latency,
            fft,
            parts,
            spec,
            fdl: vec![Complex::ZERO; parts * bins],
            fdl_pos: 0,
            inbuf: vec![0.0; 2 * p],
            pos: 0,
            acc: vec![Complex::ZERO; bins],
            tmp: vec![0.0; 2 * p],
            out: vec![0.0; zones * p],
            head,
            hist: vec![0.0; 2 * p],
            hw: 0,
        }
    }

    /// Latency of the output against the plain convolution, in samples.
    pub fn latency(&self) -> usize {
        if self.low_latency { 0 } else { self.p }
    }

    /// Partition size.
    pub fn partition(&self) -> usize {
        self.p
    }

    /// Partitions of the tail.
    pub fn parts(&self) -> usize {
        self.parts
    }

    /// Zones (filters).
    pub fn zones(&self) -> usize {
        self.zones
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        self.fdl.fill(Complex::ZERO);
        self.inbuf.fill(0.0);
        self.out.fill(0.0);
        self.hist.fill(0.0);
        self.pos = 0;
        self.fdl_pos = 0;
        self.hw = 0;
    }

    /// One input sample; the `zones` outputs go to `out[..zones]`.
    #[inline]
    pub fn push(&mut self, x: f32, out: &mut [f32]) {
        let (p, i) = (self.p, self.pos);
        for z in 0..self.zones {
            out[z] = self.out[z * p + i];
        }
        self.inbuf[p + i] = x;
        if self.low_latency {
            self.hw = if self.hw + 1 == p { 0 } else { self.hw + 1 };
            self.hist[self.hw] = x;
            self.hist[self.hw + p] = x;
            let window = &self.hist[self.hw + 1..self.hw + 1 + p];
            for z in 0..self.zones {
                let h = &self.head[z * p..(z + 1) * p];
                let mut a = 0.0f32;
                for (hk, xk) in h.iter().zip(window.iter()) {
                    a += hk * xk;
                }
                out[z] += a;
            }
        }
        self.pos += 1;
        if self.pos == p {
            self.block_end();
        }
    }

    fn block_end(&mut self) {
        let (p, bins, parts) = (self.p, self.p + 1, self.parts);
        let at = self.fdl_pos * bins;
        self.fft.forward(&self.inbuf, &mut self.fdl[at..at + bins]);
        let scale = 1.0 / (2 * p) as f32;
        for z in 0..self.zones {
            self.acc.fill(Complex::ZERO);
            for j in 0..parts {
                let slot = (self.fdl_pos + parts - j) % parts;
                let x = &self.fdl[slot * bins..(slot + 1) * bins];
                let h = &self.spec[(z * parts + j) * bins..(z * parts + j + 1) * bins];
                for ((a, xv), hv) in self.acc.iter_mut().zip(x.iter()).zip(h.iter()) {
                    a.re += xv.re * hv.re - xv.im * hv.im;
                    a.im += xv.re * hv.im + xv.im * hv.re;
                }
            }
            self.fft.inverse(&self.acc, &mut self.tmp);
            for k in 0..p {
                self.out[z * p + k] = flush(self.tmp[p + k] * scale);
            }
        }
        self.fdl_pos = (self.fdl_pos + 1) % parts;
        self.inbuf.copy_within(p.., 0);
        self.pos = 0;
    }
}

/// Resample an IR from `from_hz` to `to_hz` (cubic Hermite); the same rate returns a copy. Allocates.
pub fn resample_ir(ir: &[f32], from_hz: f32, to_hz: f32) -> Vec<f32> {
    if from_hz <= 0.0 || (from_hz - to_hz).abs() < 1e-3 || ir.len() < 4 {
        return ir.to_vec();
    }
    let ratio = f64::from(from_hz) / f64::from(to_hz);
    let n = (ir.len() as f64 / ratio) as usize;
    let at = |i: isize| -> f32 { if i < 0 || i as usize >= ir.len() { 0.0 } else { ir[i as usize] } };
    (0..n)
        .map(|k| {
            let t = k as f64 * ratio;
            let i = t as isize;
            let f = (t - i as f64) as f32;
            let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            let c1 = 0.5 * (p2 - p0);
            let c2 = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
            let c3 = 0.5 * (p3 - p0) + 1.5 * (p1 - p2);
            ((c3 * f + c2) * f + c1) * f + p1
        })
        .collect()
}

/// Parameters of an IR body with `Z` zones.
#[derive(Clone, Copy, Debug)]
pub struct IrParams<const Z: usize> {
    /// The impulse response of each zone, from bridge force to zone.
    pub irs: [&'static [f32]; Z],
    /// Sample rate the IRs were made at, Hz (0 = the playing rate).
    pub ir_rate_hz: f32,
    /// Partition size (power of two, 64 to 1024 are sensible).
    pub partition: u16,
    /// Run the first `partition` taps directly: zero latency instead of `partition` samples.
    pub low_latency: bool,
    /// Gain (the only thing `retune` changes).
    pub gain: f32,
}

impl<const Z: usize> IrParams<Z> {
    /// A body of these filters at the playing rate, 128-sample partitions, low latency, unit gain.
    pub const fn new(irs: [&'static [f32]; Z]) -> Self {
        Self { irs, ir_rate_hz: 0.0, partition: 128, low_latency: true, gain: 1.0 }
    }
}

fn convolver_for<const Z: usize>(p: &IrParams<Z>, rate: SampleRate) -> PartitionedConvolver {
    let to = rate.hz();
    let owned: Vec<Vec<f32>> =
        p.irs.iter().map(|h| if p.ir_rate_hz > 0.0 { resample_ir(h, p.ir_rate_hz, to) } else { h.to_vec() }).collect();
    let refs: Vec<&[f32]> = owned.iter().map(Vec::as_slice).collect();
    PartitionedConvolver::new(&refs, p.partition as usize, p.low_latency)
}

/// A body that is an impulse response per zone.
#[derive(Debug)]
pub struct IrBody<const Z: usize> {
    conv: PartitionedConvolver,
    gain: f32,
}

impl<const Z: usize> IrBody<Z> {
    /// Latency in samples (0 in the low-latency form).
    pub fn latency(&self) -> usize {
        self.conv.latency()
    }
}

impl<const Z: usize> Stage for IrBody<Z> {
    type Params = IrParams<Z>;

    fn new(p: &IrParams<Z>, rate: SampleRate) -> Self {
        const { assert!(Z <= MAX_ZONES) };
        Self { conv: convolver_for(p, rate), gain: p.gain }
    }

    fn retune(&mut self, p: &IrParams<Z>, _rate: SampleRate) {
        self.gain = p.gain;
    }

    fn reset(&mut self) {
        self.conv.reset();
    }
}

impl<const Z: usize> Body for IrBody<Z> {
    const ZONES: usize = Z;

    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]) {
        let x = if bridge.is_finite() { bridge } else { 0.0 };
        let mut o = [0.0f32; MAX_ZONES];
        self.conv.push(x, &mut o[..Z]);
        for z in 0..Z {
            out[z] = o[z] * self.gain;
        }
        for v in out.iter_mut().skip(Z) {
            *v = 0.0;
        }
    }

    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        for (b, o) in bridge.iter().zip(out.iter_mut()) {
            self.tick(*b, o);
        }
    }
}

/// Parameters of the hybrid body: a modal set plus a short FIR tail.
#[derive(Clone, Copy, Debug)]
pub struct HybridParams<const Z: usize> {
    /// The strong low modes.
    pub modal: ModalBodyParams<Z>,
    /// The short stochastic tail.
    pub tail: IrParams<Z>,
}

/// Modal body plus a short FIR: the stored form of docs 4.11.
#[derive(Debug)]
pub struct HybridBody<const Z: usize> {
    modal: ModalBody<Z>,
    ir: IrBody<Z>,
}

impl<const Z: usize> Stage for HybridBody<Z> {
    type Params = HybridParams<Z>;

    fn new(p: &HybridParams<Z>, rate: SampleRate) -> Self {
        Self { modal: ModalBody::new(&p.modal, rate), ir: IrBody::new(&p.tail, rate) }
    }

    fn retune(&mut self, p: &HybridParams<Z>, rate: SampleRate) {
        self.modal.retune(&p.modal, rate);
        self.ir.retune(&p.tail, rate);
    }

    fn reset(&mut self) {
        self.modal.reset();
        self.ir.reset();
    }
}

impl<const Z: usize> Body for HybridBody<Z> {
    const ZONES: usize = Z;

    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]) {
        let mut a = [0.0f32; MAX_ZONES];
        self.modal.tick(bridge, &mut a);
        self.ir.tick(bridge, out);
        for z in 0..Z {
            out[z] += a[z];
        }
    }

    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        for (b, o) in bridge.iter().zip(out.iter_mut()) {
            self.tick(*b, o);
        }
    }
}
