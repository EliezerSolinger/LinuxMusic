//! The processor of `zyn`: the framework's [`Instrument`] over [`ZynSynth`], and after it the part's three insert
//! effects ([`EffectChain`]).
//!
//! **A change of the effects crossfades, it does not swap.** The processor of a changed patch adopts the old one's
//! notes (the framework's own crossfade) and the old one's effects:
//!
//! * the same effects: the chain moves over whole, tails and all;
//! * the same kinds with only live parameters different: the chain moves over and the parameters glide (the effects
//!   smooth them);
//! * anything structural (another kind, the reverb's type, room size or initial delay, the alienwah's delay, the EQ's
//!   stages, the dynamic filter's filter): the new chain starts empty and its *input* fades in over [`FADE_MS`]; the
//!   old chain becomes a *ghost*: its input fades out over the same time, and it goes on running and outputs its own
//!   tail at its natural decay until it is quiet (below -90 dB, at the latest [`GHOST_CAP_S`] seconds after its input
//!   closed, when it is faded out over [`FADE_MS`]). The dry signal every chain passes is shared by the fades, so it
//!   is neither doubled nor dipped. At most two ghosts live: when a third would, the oldest is faded out (over
//!   [`FADE_MS`]) and parked. The sum of the input gains never jumps, nothing is cut.
//!
//! Nothing is allocated or freed on the audio thread: chains move between processors with `Option::take`, a ghost that
//! has finished stays parked (and is dropped with its processor, off the audio thread).

use std::any::Any;

use lm_plugin::instrument::Instrument;
use lm_render::{Adopted, ProcessContext, Processor};
use lm_zyn::fx::{EffectChain, EffectParams};

use crate::synth::ZynSynth;

/// The length of the crossfade between two effect chains
pub const FADE_MS: f32 = 60.0;
/// The longest a ghost's tail is let run after its input closed, seconds
pub const GHOST_CAP_S: f32 = 10.0;
/// A ghost whose output stays under this (-90 dB) for [`QUIET_S`] is done
const QUIET: f32 = 3.2e-5;
const QUIET_S: f32 = 0.1;

struct Ghost {
    chain: EffectChain,
    /// The gain of the input it is still fed (ramps to 0)
    in_gain: f32,
    /// The gain of its output (1; ramps to 0 when it is displaced or has rung too long)
    out_gain: f32,
    displaced: bool,
    /// Samples since its input closed, and since its output was last above the threshold
    closed: u32,
    quiet: u32,
    /// Birth order (the oldest is displaced first)
    seq: u32,
}

pub struct ZynProcessor {
    inner: Instrument<ZynSynth>,
    effects: Vec<EffectParams>,
    cur: Option<EffectChain>,
    cur_gain: f32,
    ghosts: [Option<Ghost>; 3],
    /// Chains that are done, kept until the processor is dropped (nothing is freed while playing)
    parked: [Option<Ghost>; 3],
    seq: u32,
    step: f32,
    scratch: Vec<f32>,
    block: usize,
}

impl std::fmt::Debug for ZynProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZynProcessor").field("effects", &self.effects.len()).finish_non_exhaustive()
    }
}

fn active(effects: &[EffectParams]) -> bool {
    effects.iter().any(|e| e.kind != 0)
}

/// Whether a parameter of an effect of `kind` changes the size of its state (a rebuild)
fn structural(kind: u8, n: usize) -> bool {
    match kind {
        1 => matches!(n, 3 | 10 | 11),
        5 => n == 8,
        7 => n >= 10 && (n - 10) % 5 == 4,
        _ => false,
    }
}

/// Whether `new` can take over the chain built for `old` by setting live parameters
fn live_compatible(old: &[EffectParams], new: &[EffectParams]) -> bool {
    if old.len() != new.len() {
        return false;
    }
    old.iter().zip(new).all(|(a, b)| {
        a.kind == b.kind
            && (a.kind == 0
                || (a.filter == b.filter && (0..64).all(|n| a.par[n] == b.par[n] || !structural(a.kind, n))))
    })
}

impl ZynProcessor {
    pub fn new(inner: Instrument<ZynSynth>, effects: Vec<EffectParams>, sample_rate: u32, max_block: usize, seed: u32) -> Self {
        // (always a chain: with no effect it passes the signal through, which is what a crossfade from or to "no
        // effects" fades)
        let cur = Some(EffectChain::new(&effects, sample_rate as f32, seed));
        let block = max_block.clamp(32, 8192);
        Self {
            inner,
            effects,
            cur,
            cur_gain: 1.0,
            ghosts: [None, None, None],
            parked: [None, None, None],
            seq: 0,
            step: 1.0 / (FADE_MS / 1000.0 * sample_rate as f32),
            scratch: vec![0.0; block * 8],
            block,
        }
    }

    fn run_effects(&mut self, l: &mut [f32], r: &mut [f32], rate_step: f32) {
        let n = l.len();
        let ghosts_on = self.ghosts.iter().any(Option::is_some);
        if !ghosts_on && self.cur_gain >= 1.0 {
            if let Some(c) = self.cur.as_mut() {
                c.process(l, r);
            }
            return;
        }
        // each chain gets its own copy of the dry signal scaled by its input gain; the outputs are summed (the ghosts'
        // with their output gains)
        let b = self.block;
        let step = self.step;
        let cur_gain = self.cur_gain;
        let (head, rest) = self.scratch.split_at_mut(2 * b);
        if let Some(c) = self.cur.as_mut() {
            let (x, y) = head.split_at_mut(b);
            for i in 0..n {
                let g = (cur_gain + step * (i + 1) as f32).min(1.0);
                x[i] = l[i] * g;
                y[i] = r[i] * g;
            }
            c.process(&mut x[..n], &mut y[..n]);
        }
        let mut rests = rest.chunks_mut(2 * b);
        let mut alive = [false; 3];
        for (k, slot) in self.ghosts.iter_mut().enumerate() {
            let buf = rests.next().expect("scratch");
            let Some(g) = slot.as_mut() else { continue };
            let (x, y) = buf.split_at_mut(b);
            for i in 0..n {
                let gi = (g.in_gain - step * (i + 1) as f32).max(0.0);
                x[i] = l[i] * gi;
                y[i] = r[i] * gi;
            }
            g.chain.process(&mut x[..n], &mut y[..n]);
            alive[k] = true;
        }
        // the sum
        let (head, rest) = self.scratch.split_at(2 * b);
        for i in 0..n {
            let (mut ol, mut or) = if self.cur.is_some() { (head[i], head[b + i]) } else { (0.0, 0.0) };
            for (k, buf) in rest.chunks(2 * b).take(3).enumerate() {
                if alive[k] {
                    if let Some(g) = self.ghosts[k].as_ref() {
                        let go = (g.out_gain - rate_step * (i + 1) as f32 * if g.displaced { 1.0 } else { 0.0 }).max(0.0);
                        ol += buf[i] * go;
                        or += buf[b + i] * go;
                    }
                }
            }
            l[i] = ol;
            r[i] = or;
        }
        // the bookkeeping of the block
        self.cur_gain = (self.cur_gain + step * n as f32).min(1.0);
        let rate = 1.0 / (self.step * FADE_MS / 1000.0);
        let quiet_samples = (QUIET_S * rate).max(1.0) as u32;
        let cap = (GHOST_CAP_S * rate) as u32;
        for k in 0..3 {
            let Some(g) = self.ghosts[k].as_mut() else { continue };
            g.in_gain = (g.in_gain - step * n as f32).max(0.0);
            if g.displaced {
                g.out_gain = (g.out_gain - rate_step * n as f32).max(0.0);
            }
            if g.in_gain <= 0.0 {
                g.closed = g.closed.saturating_add(n as u32);
                let peak = {
                    let buf = &self.scratch[2 * b + k * 2 * b..2 * b + (k + 1) * 2 * b];
                    buf[..n].iter().chain(&buf[b..b + n]).fold(0.0f32, |m, v| m.max(v.abs()))
                };
                if peak < QUIET {
                    g.quiet = g.quiet.saturating_add(n as u32);
                } else {
                    g.quiet = 0;
                }
                if !g.displaced && (g.quiet >= quiet_samples || g.closed >= cap) {
                    if g.quiet >= quiet_samples {
                        g.out_gain = 0.0;
                        g.displaced = true;
                    } else {
                        // rung for too long: faded out like a displaced one
                        g.displaced = true;
                    }
                }
            }
            if g.displaced && g.out_gain <= 0.0 {
                let done = self.ghosts[k].take();
                if let Some(slot) = self.parked.iter_mut().find(|p| p.is_none()) {
                    *slot = done;
                } else {
                    // (no room to park: it stays here, silent, until the next adoption leaves it behind)
                    self.ghosts[k] = done;
                    if let Some(g) = self.ghosts[k].as_mut() {
                        g.in_gain = 0.0;
                    }
                }
            }
        }
    }
}

impl Processor for ZynProcessor {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        self.inner.process(cx);
        let idle = !active(&self.effects) && self.cur_gain >= 1.0 && self.ghosts.iter().all(Option::is_none);
        if idle || cx.buffers.outputs() < 2 {
            return;
        }
        let frames = cx.frames;
        let (_, mut outs, _) = cx.buffers.split();
        let (l, r) = outs.pair_mut(0, 1);
        let mut at = 0;
        while at < frames {
            let n = (frames - at).min(self.block);
            self.run_effects(&mut l[at..at + n], &mut r[at..at + n], self.step);
            at += n;
        }
    }

    fn reset(&mut self) {
        self.inner.reset();
        if let Some(c) = self.cur.as_mut() {
            c.cleanup();
        }
        for g in self.ghosts.iter_mut() {
            if let Some(done) = g.take() {
                if let Some(slot) = self.parked.iter_mut().find(|p| p.is_none()) {
                    *slot = Some(done);
                }
            }
        }
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if self.block != old.block || self.inner.adopt(&mut old.inner) == Adopted::No {
            return Adopted::No;
        }
        if self.effects == old.effects || live_compatible(&old.effects, &self.effects) {
            // the old chain carries on; the parameters that differ glide
            std::mem::swap(&mut self.cur, &mut old.cur);
            std::mem::swap(&mut self.ghosts, &mut old.ghosts);
            std::mem::swap(&mut self.parked, &mut old.parked);
            self.seq = old.seq;
            self.cur_gain = old.cur_gain;
            if let Some(chain) = self.cur.as_mut() {
                for (i, (a, b)) in old.effects.iter().zip(&self.effects).enumerate() {
                    if let Some(slot) = chain.slot_mut(i) {
                        for n in 0..64 {
                            if a.par[n] != b.par[n] {
                                slot.set_par(n, b.par[n]);
                            }
                        }
                        slot.route = b.route;
                        slot.bypass = b.bypass;
                    }
                }
            }
            return Adopted::Yes;
        }
        // structural: the new chain's input fades in while the old ones' fades out; their tails run on
        self.seq = old.seq + 1;
        let mut pool: [Option<Ghost>; 4] = [None, None, None, None];
        if let Some(chain) = old.cur.take() {
            pool[0] = Some(Ghost { chain, in_gain: old.cur_gain, out_gain: 1.0, displaced: false, closed: 0, quiet: 0, seq: self.seq });
        }
        for k in 0..3 {
            pool[k + 1] = old.ghosts[k].take();
        }
        // alive ones only, newest first; the extra go back to the old processor (parked there)
        let mut order = [0usize, 1, 2, 3];
        order.sort_unstable_by_key(|k| core::cmp::Reverse(pool[*k].as_ref().map_or(-1i64, |g| i64::from(g.seq) + i64::from(!g.displaced) * 1_000_000)));
        let mut placed = 0;
        for k in order {
            let Some(g) = pool[k].take() else { continue };
            if placed < 3 {
                self.ghosts[placed] = Some(g);
                placed += 1;
            } else if let Some(slot) = old.parked.iter_mut().find(|p| p.is_none()) {
                *slot = Some(g);
            }
        }
        // at most two that are not on their way out: the oldest of the rest is displaced
        let mut live: usize = self.ghosts.iter().flatten().filter(|g| !g.displaced).count();
        while live > 2 {
            let oldest = self
                .ghosts
                .iter_mut()
                .flatten()
                .filter(|g| !g.displaced)
                .min_by_key(|g| g.seq)
                .expect("a ghost");
            oldest.displaced = true;
            live -= 1;
        }
        self.cur_gain = 0.0;
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
