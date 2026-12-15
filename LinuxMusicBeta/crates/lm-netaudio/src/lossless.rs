//! A small, fast lossless codec for blocks of 24-bit audio (docs/streaming-audio.md, section 4b): FLAC's "fixed" scheme
//! reduced to what a block of 64 to 192 frames can afford and written to run without allocating once made.
//!
//! The float stream is taken to the integer domain of a 24-bit converter (`round(x * 2^23)`, clamped): the error is at
//! most 2^-24 (-144 dBFS, the floor of the 24-bit card itself, so no dither: the step is below any dither's reason),
//! and **the integers come back exactly**; a float that already sits on the 24-bit grid (everything a 24-bit file or
//! card produced) round-trips bit for bit. A stream that needs exact `f32` bits uses `PcmF32` instead.
//!
//! Per block and per pair of channels: stereo decorrelation (L/R, L/S, S/R or M/S, whichever has the smaller
//! residual), then per channel a fixed polynomial predictor of order 0 to 4 (the order with the smallest sum of
//! absolute residuals), the residuals folded to unsigned and Rice-coded in 1, 2, 4 or 8 partitions, each with its own
//! parameter (31 marks an all-zero partition, so silence costs a few bits). A channel that would grow is stored
//! verbatim, so a packet is never larger than the raw samples plus a few bytes ([`max_frames`] keeps that under the
//! datagram limit). The decoder checks every length and never allocates or panics on hostile data.

const SCALE: f32 = 8_388_608.0;
const MAX_ORDER: usize = 4;
const VERBATIM: u32 = 7;
const ZERO_PARTITION: u32 = 31;
/// The longest unary run accepted (a hostile stream cannot make the decoder loop for long)
const MAX_UNARY: u32 = 1 << 18;
pub const MAX_BLOCK: usize = 4096;

/// The most frames of `channels` channels a block may have so that even verbatim it fits `payload` bytes
pub fn max_frames(channels: usize, payload: usize) -> usize {
    let pairs = channels.div_ceil(2);
    let header_bits = pairs * 2 + channels * 3 + 8;
    (payload * 8).saturating_sub(header_bits) / (25 * channels.max(1))
}

struct BitW<'a> {
    out: &'a mut Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitW<'_> {
    fn put(&mut self, v: u32, bits: u32) {
        if bits == 0 {
            return;
        }
        self.acc = (self.acc << bits) | u64::from(v) & ((1u64 << bits) - 1);
        self.n += bits;
        while self.n >= 8 {
            self.out.push((self.acc >> (self.n - 8)) as u8);
            self.n -= 8;
        }
        self.acc &= (1u64 << self.n) - 1;
    }
    fn unary(&mut self, mut q: u32) {
        while q >= 31 {
            self.put(0, 31);
            q -= 31;
        }
        self.put(1, q + 1);
    }
    fn finish(mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }
}

struct BitR<'a> {
    b: &'a [u8],
    pos: usize,
}

impl BitR<'_> {
    fn left(&self) -> usize {
        self.b.len() * 8 - self.pos
    }
    fn window(&self) -> u64 {
        let byte = self.pos >> 3;
        let mut buf = [0u8; 8];
        let avail = self.b.len().saturating_sub(byte).min(8);
        buf[..avail].copy_from_slice(&self.b[byte..byte + avail]);
        u64::from_be_bytes(buf) << (self.pos & 7)
    }
    fn get(&mut self, bits: u32) -> Option<u32> {
        if bits == 0 {
            return Some(0);
        }
        if self.left() < bits as usize {
            return None;
        }
        let v = (self.window() >> (64 - bits)) as u32;
        self.pos += bits as usize;
        Some(v)
    }
    fn unary(&mut self) -> Option<u32> {
        let mut q = 0u32;
        loop {
            let lz = self.window().leading_zeros().min(56);
            if self.left() <= lz as usize {
                return None;
            }
            if lz < 56 {
                self.pos += lz as usize + 1;
                return Some(q + lz);
            }
            self.pos += 56;
            q += 56;
            if q > MAX_UNARY {
                return None;
            }
        }
    }
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

fn unzigzag(u: u32) -> i32 {
    ((u >> 1) as i32) ^ -((u & 1) as i32)
}

/// Residual of `order` over `x` (the first `order` entries are the warm-up and get 0)
fn residual(x: &[i32], order: usize, e: &mut [i32]) {
    for v in e[..order.min(x.len())].iter_mut() {
        *v = 0;
    }
    for i in order..x.len() {
        e[i] = match order {
            0 => x[i],
            1 => x[i] - x[i - 1],
            2 => x[i] - 2 * x[i - 1] + x[i - 2],
            3 => x[i] - 3 * x[i - 1] + 3 * x[i - 2] - x[i - 3],
            _ => x[i] - 4 * x[i - 1] + 6 * x[i - 2] - 4 * x[i - 3] + x[i - 4],
        };
    }
}

fn abs_sum(e: &[i32]) -> u64 {
    e.iter().map(|v| u64::from(v.unsigned_abs())).sum()
}

/// The best Rice parameter of `u` and its cost in bits (without the parameter's own bits)
fn rice_cost(u: &[u32]) -> (u32, u64) {
    let sum: u64 = u.iter().map(|v| u64::from(*v)).sum();
    if sum == 0 {
        return (ZERO_PARTITION, 0);
    }
    let mean = sum / u.len() as u64;
    let k0 = if mean == 0 { 0 } else { 63 - mean.leading_zeros() };
    let mut best = (0u32, u64::MAX);
    for k in k0.saturating_sub(1)..=(k0 + 1).min(30) {
        let c: u64 = u.iter().map(|v| u64::from(v >> k) + 1 + u64::from(k)).sum();
        if c < best.1 {
            best = (k, c);
        }
    }
    best
}

/// The encoder's work memory
#[derive(Debug)]
pub struct Encoder {
    chans: Vec<Vec<i32>>,
    resid: Vec<i32>,
    u: Vec<u32>,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    pub fn new() -> Self {
        Self { chans: vec![vec![0; MAX_BLOCK]; 4], resid: vec![0; MAX_BLOCK], u: vec![0; MAX_BLOCK] }
    }

    /// Encodes `frames` frames of interleaved `channels` into `out` (cleared first)
    pub fn encode(&mut self, samples: &[f32], frames: usize, channels: usize, out: &mut Vec<u8>) {
        out.clear();
        let frames = frames.min(MAX_BLOCK);
        let mut w = BitW { out, acc: 0, n: 0 };
        let mut c = 0;
        while c < channels {
            if c + 1 < channels {
                self.pair(samples, frames, channels, c, &mut w);
                c += 2;
            } else {
                self.load(samples, frames, channels, c, 0);
                self.channel(0, frames, 24, &mut w);
                c += 1;
            }
        }
        w.finish();
    }

    fn load(&mut self, s: &[f32], frames: usize, channels: usize, c: usize, slot: usize) {
        for f in 0..frames {
            self.chans[slot][f] =
                (s[f * channels + c].clamp(-1.0, 1.0) * SCALE).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
        }
    }

    fn best_order_cost(&mut self, slot: usize, frames: usize) -> u64 {
        let mut best = u64::MAX;
        for o in 0..=MAX_ORDER.min(frames.saturating_sub(1)) {
            residual(&self.chans[slot][..frames], o, &mut self.resid);
            best = best.min(abs_sum(&self.resid[o..frames]));
        }
        best
    }

    fn pair(&mut self, s: &[f32], frames: usize, channels: usize, c: usize, w: &mut BitW<'_>) {
        // slots: 0 = L, 1 = R, 2 = S, 3 = M
        self.load(s, frames, channels, c, 0);
        self.load(s, frames, channels, c + 1, 1);
        for f in 0..frames {
            let (l, r) = (self.chans[0][f], self.chans[1][f]);
            self.chans[2][f] = l - r;
            self.chans[3][f] = (l + r) >> 1;
        }
        let cost = [
            self.best_order_cost(0, frames),
            self.best_order_cost(1, frames),
            self.best_order_cost(2, frames),
            self.best_order_cost(3, frames),
        ];
        // modes: 0 L/R, 1 L/S, 2 S/R, 3 M/S
        let options = [
            (0usize, 1usize, cost[0] + cost[1]),
            (0, 2, cost[0] + cost[2]),
            (2, 1, cost[2] + cost[1]),
            (3, 2, cost[3] + cost[2]),
        ];
        let (mode, &(a, b, _)) = options.iter().enumerate().min_by_key(|(_, o)| o.2).unwrap_or((0, &options[0]));
        w.put(mode as u32, 2);
        let width = |slot: usize| if slot == 2 { 25 } else { 24 };
        self.channel(a, frames, width(a), w);
        self.channel(b, frames, width(b), w);
    }

    fn channel(&mut self, slot: usize, frames: usize, width: u32, w: &mut BitW<'_>) {
        let mut best = (0usize, u64::MAX);
        for o in 0..=MAX_ORDER.min(frames.saturating_sub(1)) {
            residual(&self.chans[slot][..frames], o, &mut self.resid);
            let c = abs_sum(&self.resid[o..frames]);
            if c < best.1 {
                best = (o, c);
            }
        }
        let order = best.0;
        residual(&self.chans[slot][..frames], order, &mut self.resid);
        for i in order..frames {
            self.u[i] = zigzag(self.resid[i]);
        }
        // Partition order with the smallest exact cost
        let mut plan = (0u32, u64::MAX);
        for po in 0..=3u32 {
            let parts = 1usize << po;
            if !frames.is_multiple_of(parts) || frames / parts <= order {
                continue;
            }
            let size = frames / parts;
            let mut bits = 0u64;
            for p in 0..parts {
                let (lo, hi) = (if p == 0 { order } else { p * size }, (p + 1) * size);
                bits += 5 + rice_cost(&self.u[lo..hi]).1;
            }
            if bits < plan.1 {
                plan = (po, bits);
            }
        }
        let coded = 3 + 2 + u64::from(order as u32) * u64::from(width) + plan.1;
        let verbatim = 3 + frames as u64 * u64::from(width);
        if plan.1 == u64::MAX || coded >= verbatim {
            w.put(VERBATIM, 3);
            for f in 0..frames {
                w.put(self.chans[slot][f] as u32, width);
            }
            return;
        }
        w.put(order as u32, 3);
        w.put(plan.0, 2);
        for f in 0..order {
            w.put(self.chans[slot][f] as u32, width);
        }
        let parts = 1usize << plan.0;
        let size = frames / parts;
        for p in 0..parts {
            let (lo, hi) = (if p == 0 { order } else { p * size }, (p + 1) * size);
            let (k, _) = rice_cost(&self.u[lo..hi]);
            w.put(k, 5);
            if k == ZERO_PARTITION {
                continue;
            }
            for v in &self.u[lo..hi] {
                w.unary(v >> k);
                w.put(*v, k);
            }
        }
    }
}

/// The decoder's work memory
#[derive(Debug)]
pub struct Decoder {
    chans: Vec<Vec<i32>>,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

fn sign_extend(v: u32, bits: u32) -> i32 {
    ((v << (32 - bits)) as i32) >> (32 - bits)
}

impl Decoder {
    pub fn new() -> Self {
        Self { chans: vec![vec![0; MAX_BLOCK]; 2] }
    }

    /// Decodes into interleaved `out` (`frames * channels`); false when the payload is not a valid block
    pub fn decode(&mut self, payload: &[u8], frames: usize, channels: usize, out: &mut [f32]) -> bool {
        if frames == 0 || frames > MAX_BLOCK || out.len() < frames * channels {
            return false;
        }
        let mut r = BitR { b: payload, pos: 0 };
        let mut c = 0;
        while c < channels {
            if c + 1 < channels {
                let Some(mode) = r.get(2) else { return false };
                let widths = match mode {
                    0 => (24, 24),
                    1 => (24, 25),
                    2 => (25, 24),
                    _ => (24, 25),
                };
                if !self.channel(&mut r, 0, frames, widths.0) || !self.channel(&mut r, 1, frames, widths.1) {
                    return false;
                }
                for f in 0..frames {
                    let (a, b) = (self.chans[0][f], self.chans[1][f]);
                    let (l, rr) = match mode {
                        0 => (a, b),
                        1 => (a, a.wrapping_sub(b)),
                        2 => (a.wrapping_add(b), b),
                        _ => {
                            let mid = a.wrapping_shl(1) | (b & 1);
                            (mid.wrapping_add(b) >> 1, mid.wrapping_sub(b) >> 1)
                        }
                    };
                    out[f * channels + c] = l as f32 / SCALE;
                    out[f * channels + c + 1] = rr as f32 / SCALE;
                }
                c += 2;
            } else {
                if !self.channel(&mut r, 0, frames, 24) {
                    return false;
                }
                for f in 0..frames {
                    out[f * channels + c] = self.chans[0][f] as f32 / SCALE;
                }
                c += 1;
            }
        }
        true
    }

    fn channel(&mut self, r: &mut BitR<'_>, slot: usize, frames: usize, width: u32) -> bool {
        let Some(order) = r.get(3) else { return false };
        let x = &mut self.chans[slot];
        if order == VERBATIM {
            for v in x.iter_mut().take(frames) {
                let Some(b) = r.get(width) else { return false };
                *v = sign_extend(b, width);
            }
            return true;
        }
        let order = order as usize;
        if order > MAX_ORDER || order >= frames {
            return false;
        }
        let Some(po) = r.get(2) else { return false };
        let parts = 1usize << po;
        if !frames.is_multiple_of(parts) || frames / parts <= order {
            return false;
        }
        for v in x.iter_mut().take(order) {
            let Some(b) = r.get(width) else { return false };
            *v = sign_extend(b, width);
        }
        let size = frames / parts;
        for p in 0..parts {
            let (lo, hi) = (if p == 0 { order } else { p * size }, (p + 1) * size);
            let Some(k) = r.get(5) else { return false };
            for i in lo..hi {
                let u = if k == ZERO_PARTITION {
                    0
                } else {
                    let Some(q) = r.unary() else { return false };
                    let Some(low) = r.get(k) else { return false };
                    if q >= 1 << (31 - k.min(30)) {
                        return false;
                    }
                    (q << k) | low
                };
                let e = unzigzag(u);
                // i64 arithmetic: a hostile stream may overflow i32, a wrapped value is only wrong, never UB
                let p = match order {
                    0 => 0i64,
                    1 => i64::from(x[i - 1]),
                    2 => 2 * i64::from(x[i - 1]) - i64::from(x[i - 2]),
                    3 => 3 * i64::from(x[i - 1]) - 3 * i64::from(x[i - 2]) + i64::from(x[i - 3]),
                    _ => {
                        4 * i64::from(x[i - 1]) - 6 * i64::from(x[i - 2]) + 4 * i64::from(x[i - 3])
                            - i64::from(x[i - 4])
                    }
                };
                x[i] = (p + i64::from(e)) as i32;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) as u32
        }
        fn noise(&mut self) -> f32 {
            (self.next() as f32 / u32::MAX as f32 * 2.0 - 1.0) * 1.0
        }
    }

    fn grid(x: f32) -> f32 {
        (x.clamp(-1.0, 1.0) * SCALE).round().clamp(-8_388_608.0, 8_388_607.0) / SCALE
    }

    fn music(frames: usize, ch: usize, start: usize, rng: &mut Rng) -> Vec<f32> {
        (0..frames * ch)
            .map(|i| {
                let t = (start + i / ch) as f32 / 48000.0;
                let c = (i % ch) as f32;
                let v = 0.25 * (2.0 * std::f32::consts::PI * (220.0 + c) * t).sin()
                    + 0.1 * (2.0 * std::f32::consts::PI * 1760.0 * t).sin()
                    + 0.02 * (2.0 * std::f32::consts::PI * 7000.0 * t).sin()
                    + 0.0005 * rng.noise();
                grid(v)
            })
            .collect()
    }

    fn roundtrip(x: &[f32], frames: usize, ch: usize) -> usize {
        let mut e = Encoder::new();
        let mut d = Decoder::new();
        let mut bytes = Vec::new();
        e.encode(x, frames, ch, &mut bytes);
        let mut y = vec![0.0; x.len()];
        assert!(d.decode(&bytes, frames, ch, &mut y), "decode failed");
        assert!(x.iter().zip(&y).all(|(a, b)| a.to_bits() == b.to_bits()), "not bit exact");
        bytes.len()
    }

    #[test]
    fn bit_exact_on_music_noise_silence_and_extremes() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for ch in [1usize, 2, 3, 4, 6] {
            for frames in [16usize, 64, 100, 128, 192] {
                roundtrip(&music(frames, ch, 1234, &mut rng), frames, ch);
                let noise: Vec<f32> = (0..frames * ch).map(|_| grid(rng.noise())).collect();
                let n = roundtrip(&noise, frames, ch);
                assert!(n <= frames * ch * 25 / 8 + 16, "noise grew to {n}");
                roundtrip(&vec![0.0; frames * ch], frames, ch);
                let ext: Vec<f32> = (0..frames * ch).map(|i| if i % 3 == 0 { grid(1.0) } else { -1.0 }).collect();
                roundtrip(&ext, frames, ch);
            }
        }
    }

    #[test]
    fn silence_is_tiny_and_music_is_smaller_than_pcm() {
        let mut rng = Rng(7);
        let s = roundtrip(&vec![0.0; 128 * 2], 128, 2);
        assert!(s <= 8, "{s}");
        let mut total = 0;
        let mut raw = 0;
        for k in 0..200 {
            total += roundtrip(&music(128, 2, k * 128, &mut rng), 128, 2);
            raw += 128 * 2 * 3;
        }
        let ratio = total as f64 / raw as f64;
        assert!(ratio < 0.75, "ratio {ratio}");
    }

    #[test]
    fn max_frames_keeps_the_worst_case_in_a_datagram() {
        for ch in 1..=8 {
            let f = max_frames(ch, crate::packet::MAX_PAYLOAD);
            let mut rng = Rng(99);
            let noise: Vec<f32> = (0..f * ch).map(|_| grid(rng.noise())).collect();
            assert!(roundtrip(&noise, f, ch) <= crate::packet::MAX_PAYLOAD, "ch {ch} frames {f}");
        }
    }

    #[test]
    fn hostile_payloads_do_not_panic() {
        let mut rng = Rng(5);
        let mut d = Decoder::new();
        let mut out = vec![0.0; 192 * 2];
        for n in 0..3000 {
            let len = (rng.next() % 400) as usize;
            let b: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            let _ = d.decode(&b, 64 + (n % 129), 2, &mut out);
        }
        let _ = d.decode(&[], 64, 2, &mut out);
        let _ = d.decode(&[0xff; 100], 64, 2, &mut out);
    }
}
