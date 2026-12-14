//! The eight effects of the original (`Effects/`): reverb, echo, chorus, phaser, alienwah, distortion, EQ and
//! dynamic filter, with the part-insert manager (`EffectMgr`) that mixes them.
//!
//! Parameters are the original's 0..127 integers (`par[n]`, the same numbering as `changepar`), so the presets of a
//! `.xiz` map one to one; [`EffectParams::from_preset`] gives the original's preset tables.
//!
//! * **Block-size invariant.** Every effect runs in segments that end on a grid of [`GRID`] samples counted from the
//!   effect's start; at the start of each segment its `tick` moves the LFOs and smooths the parameters, the
//!   segment then interpolates what moves across it. (The original ran the LFOs once per buffer and interpolated
//!   across the buffer, so its sound depended on the buffer size.)
//! * **Parameters glide.** Every value derived from a parameter that is heard directly (volume, pan, feedback,
//!   damping, depth, cross-over, gains) is smoothed with a 10 ms one-pole on that grid; delay times use the original's
//!   own sample-wise glide or the smoothing; filters smooth themselves.
//! * **No allocation while running.** Everything is sized by [`Effect::new`] (build thread). A parameter that changes
//!   a size (reverb type, room size and initial delay, alienwah delay, EQ stages) is *structural*:
//!   [`Effect::set_par`] answers `false` and the owner builds a new `Effect` (the instrument framework crossfades).
//! * Subnormals flushed in the feedback paths; the distortion runs its waveshaper at 2x the rate.
//!
//! Panning of the effects uses the original's `cos` law (higher is right): it needs no mirroring, unlike the
//! engines' (see `xiz::mirror_pan`).

mod delay;
mod dist;
mod reverb;

pub use delay::{Alienwah, Chorus, Echo, Phaser};
pub use dist::{Distortion, DynamicFilter, Eq};
pub use reverb::Reverb;

use crate::filter::FilterParams;
use crate::rng::Rng;

/// The grid, in samples, of the effects' control steps
pub const GRID: usize = 16;

/// A smoothed value: moves toward its target on every tick
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    pub cur: f32,
    pub tgt: f32,
}

impl Smooth {
    pub fn new(v: f32) -> Self {
        Self { cur: v, tgt: v }
    }

    #[inline]
    pub fn tick(&mut self, k: f32) {
        self.cur += (self.tgt - self.cur) * k;
        if (self.cur - self.tgt).abs() < 1.0e-6 {
            self.cur = self.tgt;
        }
    }
}

/// The smoothing coefficient per grid step for a 10 ms time constant
pub fn smooth_k(sr: f32) -> f32 {
    1.0 - libm::expf(-(GRID as f32) / (0.010 * sr))
}

/// `EffectLFO`: a sine or triangle with random amplitude and a left-right phase offset, stepped once per grid step.
/// Outputs are 0..1
#[derive(Clone, Debug)]
pub struct EffectLfo {
    pub freq: u8,
    pub randomness: u8,
    pub lfotype: u8,
    pub stereo: u8,
    xl: f32,
    xr: f32,
    ampl1: f32,
    ampl2: f32,
    ampr1: f32,
    ampr2: f32,
    rng: Rng,
    step_s: f32,
}

impl EffectLfo {
    pub fn new(sr: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let mut l = Self {
            freq: 40,
            randomness: 0,
            lfotype: 0,
            stereo: 64,
            xl: 0.0,
            xr: 0.0,
            ampl1: rng.next_f32(),
            ampl2: rng.next_f32(),
            ampr1: rng.next_f32(),
            ampr2: rng.next_f32(),
            rng,
            step_s: GRID as f32 / sr,
        };
        l.update();
        l
    }

    /// The right LFO's phase from the stereo parameter (`updateparams`)
    pub fn update(&mut self) {
        self.xr = libm::fmodf(self.xl + (self.stereo as f32 - 64.0) / 127.0 + 1.0, 1.0);
    }

    fn incx(&self) -> f32 {
        let f = (libm::powf(2.0, self.freq as f32 / 127.0 * 10.0) - 1.0) * 0.03;
        (f.abs() * self.step_s).min(0.499_999_9)
    }

    fn shape(&self, x: f32) -> f32 {
        if self.lfotype.min(1) == 1 {
            if x < 0.25 {
                4.0 * x
            } else if x < 0.75 {
                2.0 - 4.0 * x
            } else {
                4.0 * x - 4.0
            }
        } else {
            libm::cosf(x * 2.0 * core::f32::consts::PI)
        }
    }

    /// One step: (left, right), 0..1
    pub fn step(&mut self) -> (f32, f32) {
        let rnd = (self.randomness as f32 / 127.0).min(1.0);
        let inc = self.incx();
        let l = self.shape(self.xl) * (self.ampl1 + self.xl * (self.ampl2 - self.ampl1));
        self.xl += inc;
        if self.xl > 1.0 {
            self.xl -= 1.0;
            self.ampl1 = self.ampl2;
            self.ampl2 = (1.0 - rnd) + rnd * self.rng.next_f32();
        }
        let r = self.shape(self.xr) * (self.ampr1 + self.xr * (self.ampr2 - self.ampr1));
        self.xr += inc;
        if self.xr > 1.0 {
            self.xr -= 1.0;
            self.ampr1 = self.ampr2;
            self.ampr2 = (1.0 - rnd) + rnd * self.rng.next_f32();
        }
        ((l + 1.0) * 0.5, (r + 1.0) * 0.5)
    }
}

/// The pan gains of an effect (`setpanning`): the original's cos law, higher is right
pub fn pan_gains(p: u8) -> (f32, f32) {
    let t = if p > 0 { (p as f32 - 1.0) / 126.0 } else { 0.0 };
    (libm::cosf(t * core::f32::consts::FRAC_PI_2), libm::cosf((1.0 - t) * core::f32::consts::FRAC_PI_2))
}

/// The parameters of one effect slot
#[derive(Clone, Debug, PartialEq)]
pub struct EffectParams {
    /// 0 none, 1 reverb, 2 echo, 3 chorus, 4 phaser, 5 alienwah, 6 distortion, 7 EQ, 8 dynamic filter
    pub kind: u8,
    pub preset: u8,
    /// `changepar` numbering (EQ uses up to 49)
    pub par: [u8; 64],
    /// The dynamic filter's filter
    pub filter: FilterParams,
    /// Routing in the part (`Pefxroute`): 0 to the next effect, 1 to the output, 2 both
    pub route: u8,
    pub bypass: bool,
}

impl Default for EffectParams {
    fn default() -> Self {
        Self { kind: 0, preset: 0, par: [0; 64], filter: FilterParams::new(0, 64, 64), route: 0, bypass: false }
    }
}

impl EffectParams {
    /// The effect with the parameters of the original's preset `preset` (what the editor's preset menu does).
    /// `insertion` as the manager's flag (insertion effects lower some volumes)
    pub fn from_preset(kind: u8, preset: u8, insertion: bool) -> Self {
        let mut p = Self { kind, preset, ..Self::default() };
        let (table, vol_fix): (&[&[u8]], Option<fn(u8) -> u8>) = match kind {
            1 => (&REVERB_PRESETS, if insertion { Some(|v| v / 2) } else { None }),
            2 => (&ECHO_PRESETS, if insertion { Some(|v| v / 2) } else { None }),
            3 => (&CHORUS_PRESETS, None),
            4 => (&PHASER_PRESETS, None),
            5 => (&ALIENWAH_PRESETS, if !insertion { Some(|v| v / 2) } else { None }),
            6 => (&DISTORTION_PRESETS, if !insertion { Some(|v| (v as f32 / 1.5) as u8) } else { None }),
            7 => (&EQ_PRESETS, None),
            8 => (&DYNFILTER_PRESETS, if !insertion { Some(|v| (v as f32 * 0.5) as u8) } else { None }),
            _ => return p,
        };
        let row = table[(preset as usize).min(table.len() - 1)];
        p.preset = preset.min(table.len() as u8 - 1);
        p.par[..row.len()].copy_from_slice(row);
        if let Some(f) = vol_fix {
            p.par[0] = f(row[0]);
        }
        if kind == 8 {
            p.filter = dynfilter_filter(p.preset);
        }
        p
    }
}

const REVERB_PRESETS: [&[u8]; 13] = [
    &[80, 64, 63, 24, 0, 0, 0, 85, 5, 83, 1, 64, 20],
    &[80, 64, 69, 35, 0, 0, 0, 127, 0, 71, 0, 64, 20],
    &[80, 64, 69, 24, 0, 0, 0, 127, 75, 78, 1, 85, 20],
    &[90, 64, 51, 10, 0, 0, 0, 127, 21, 78, 1, 64, 20],
    &[90, 64, 53, 20, 0, 0, 0, 127, 75, 71, 1, 64, 20],
    &[100, 64, 33, 0, 0, 0, 0, 127, 0, 106, 0, 30, 20],
    &[100, 64, 21, 26, 0, 0, 0, 62, 0, 77, 1, 45, 20],
    &[110, 64, 14, 0, 0, 0, 0, 127, 5, 71, 0, 25, 20],
    &[85, 80, 84, 20, 42, 0, 0, 51, 0, 78, 1, 105, 20],
    &[95, 64, 26, 60, 71, 0, 0, 114, 0, 64, 1, 64, 20],
    &[90, 64, 40, 88, 71, 0, 0, 114, 0, 88, 1, 64, 20],
    &[90, 64, 93, 15, 0, 0, 0, 114, 0, 77, 0, 95, 20],
    &[90, 64, 111, 30, 0, 0, 0, 114, 90, 74, 1, 80, 20],
];
const ECHO_PRESETS: [&[u8]; 9] = [
    &[67, 64, 35, 64, 30, 59, 0],
    &[67, 64, 21, 64, 30, 59, 0],
    &[67, 75, 60, 64, 30, 59, 10],
    &[67, 60, 44, 64, 30, 0, 0],
    &[67, 60, 102, 50, 30, 82, 48],
    &[67, 64, 44, 17, 0, 82, 24],
    &[81, 60, 46, 118, 100, 68, 18],
    &[81, 60, 26, 100, 127, 67, 36],
    &[62, 64, 28, 64, 100, 90, 55],
];
const CHORUS_PRESETS: [&[u8]; 10] = [
    &[64, 64, 50, 0, 0, 90, 40, 85, 64, 119, 0, 0],
    &[64, 64, 45, 0, 0, 98, 56, 90, 64, 19, 0, 0],
    &[64, 64, 29, 0, 1, 42, 97, 95, 90, 127, 0, 0],
    &[64, 64, 26, 0, 0, 42, 115, 18, 90, 127, 0, 0],
    &[64, 64, 29, 117, 0, 50, 115, 9, 31, 127, 0, 1],
    &[64, 64, 57, 0, 0, 60, 23, 3, 62, 0, 0, 0],
    &[64, 64, 33, 34, 1, 40, 35, 3, 109, 0, 0, 0],
    &[64, 64, 53, 34, 1, 94, 35, 3, 54, 0, 0, 1],
    &[64, 64, 40, 0, 1, 62, 12, 19, 97, 0, 0, 0],
    &[64, 64, 55, 105, 0, 24, 39, 19, 17, 0, 0, 1],
];
const PHASER_PRESETS: [&[u8]; 12] = [
    &[64, 64, 36, 0, 0, 64, 110, 64, 1, 0, 0, 20, 0, 0, 0],
    &[64, 64, 35, 0, 0, 88, 40, 64, 3, 0, 0, 20, 0, 0, 0],
    &[64, 64, 31, 0, 0, 66, 68, 107, 2, 0, 0, 20, 0, 0, 0],
    &[39, 64, 22, 0, 0, 66, 67, 10, 5, 0, 1, 20, 0, 0, 0],
    &[64, 64, 20, 0, 1, 110, 67, 78, 10, 0, 0, 20, 0, 0, 0],
    &[64, 64, 53, 100, 0, 58, 37, 78, 3, 0, 0, 20, 0, 0, 0],
    &[64, 64, 14, 0, 1, 64, 64, 40, 4, 10, 0, 110, 1, 20, 1],
    &[64, 64, 14, 5, 1, 64, 70, 40, 6, 10, 0, 110, 1, 20, 1],
    &[64, 64, 9, 0, 0, 64, 60, 40, 8, 10, 0, 40, 0, 20, 1],
    &[64, 64, 14, 10, 0, 64, 45, 80, 7, 10, 1, 110, 1, 20, 1],
    &[25, 64, 127, 10, 0, 64, 25, 16, 8, 100, 0, 25, 0, 20, 1],
    &[64, 64, 1, 10, 1, 64, 70, 40, 12, 10, 0, 110, 1, 20, 1],
];
const ALIENWAH_PRESETS: [&[u8]; 4] = [
    &[127, 64, 70, 0, 0, 62, 60, 105, 25, 0, 64],
    &[127, 64, 73, 106, 0, 101, 60, 105, 17, 0, 64],
    &[127, 64, 63, 0, 1, 100, 112, 105, 31, 0, 42],
    &[93, 64, 25, 0, 1, 66, 101, 11, 47, 0, 86],
];
const DISTORTION_PRESETS: [&[u8]; 6] = [
    &[127, 64, 35, 56, 70, 0, 0, 96, 0, 0, 0],
    &[127, 64, 35, 29, 75, 1, 0, 127, 0, 0, 0],
    &[64, 64, 35, 75, 80, 5, 0, 127, 105, 1, 0],
    &[64, 64, 35, 85, 62, 1, 0, 127, 118, 1, 0],
    &[127, 64, 35, 63, 75, 2, 0, 55, 0, 0, 0],
    &[127, 64, 35, 88, 75, 4, 0, 127, 0, 1, 0],
];
const EQ_PRESETS: [&[u8]; 2] = [&[67], &[67]];
const DYNFILTER_PRESETS: [&[u8]; 5] = [
    &[110, 64, 80, 0, 0, 64, 0, 90, 0, 60],
    &[110, 64, 70, 0, 0, 80, 70, 0, 0, 60],
    &[100, 64, 30, 0, 0, 50, 80, 0, 0, 60],
    &[110, 64, 80, 0, 0, 64, 0, 64, 0, 60],
    &[127, 64, 50, 0, 0, 96, 64, 0, 0, 60],
];

/// The filter of the dynamic filter's preset (`DynamicFilter::setpreset`)
pub fn dynfilter_filter(preset: u8) -> FilterParams {
    let mut f = FilterParams::new(0, 64, 64);
    let set = |f: &mut FilterParams, cat, ty, freq, q, stages| {
        f.category = cat;
        f.ftype = ty;
        f.freq = freq;
        f.q = q;
        f.stages = stages;
        f.gain = 64;
    };
    let vowel = |f: &mut FilterParams, v: usize, i: usize, freq, amp, q| {
        f.vowels[v][i] = crate::filter::FormantPar { freq, amp, q };
    };
    match preset {
        0 => set(&mut f, 0, 2, 45, 64, 1),
        1 => set(&mut f, 2, 0, 72, 64, 0),
        2 => set(&mut f, 0, 4, 64, 64, 2),
        3 => {
            set(&mut f, 1, 0, 50, 70, 1);
            f.sequencesize = 2;
            for (i, (fr, am)) in [(34, 127), (99, 122), (108, 112)].into_iter().enumerate() {
                vowel(&mut f, 0, i, fr, am, 64);
            }
            for (i, (fr, am)) in [(61, 127), (71, 121), (99, 117)].into_iter().enumerate() {
                vowel(&mut f, 1, i, fr, am, 64);
            }
        }
        _ => {
            set(&mut f, 1, 0, 64, 70, 1);
            f.sequencesize = 2;
            f.numformants = 2;
            f.vowelclearness = 0;
            for (i, (fr, am)) in [(70, 127), (80, 122)].into_iter().enumerate() {
                vowel(&mut f, 0, i, fr, am, 64);
            }
            for (i, (fr, am)) in [(20, 127), (100, 121)].into_iter().enumerate() {
                vowel(&mut f, 1, i, fr, am, 64);
            }
        }
    }
    f
}

/// What every effect offers the manager
pub(crate) trait Fx: Send + core::fmt::Debug {
    /// The control step (LFOs, smoothing)
    fn tick(&mut self);
    /// Runs `inl.len() <= GRID` samples at position `ph` in the step
    fn run(&mut self, ph: usize, inl: &[f32], inr: &[f32], outl: &mut [f32], outr: &mut [f32]);
    fn cleanup(&mut self);
    /// Sets a parameter; `false` when it changes sizes (the owner rebuilds)
    fn set_par(&mut self, n: usize, v: u8) -> bool;
    /// The mix volume now (`efx->volume`)
    fn volume(&self) -> f32;
    /// The system-effect output volume (`outvolume`)
    fn out_volume(&self) -> f32;
}

/// An effect slot: the effect and the manager's mix
#[derive(Debug)]
pub struct Effect {
    kind: u8,
    fx: Option<Box<dyn Fx>>,
    insertion: bool,
    phase: usize,
    vol: Smooth,
    k: f32,
    pub route: u8,
    pub bypass: bool,
}

impl Effect {
    /// Builds the effect (allocates: build thread). `insertion` is the usual case (a part insert); `seed` the dice
    pub fn new(p: &EffectParams, sr: f32, seed: u32, insertion: bool) -> Self {
        let fx: Option<Box<dyn Fx>> = match p.kind {
            1 => Some(Box::new(Reverb::new(&p.par, sr, seed, insertion))),
            2 => Some(Box::new(Echo::new(&p.par, sr, insertion))),
            3 => Some(Box::new(Chorus::new(&p.par, sr, seed, insertion))),
            4 => Some(Box::new(Phaser::new(&p.par, sr, seed, insertion))),
            5 => Some(Box::new(Alienwah::new(&p.par, sr, seed, insertion))),
            6 => Some(Box::new(Distortion::new(&p.par, sr, insertion))),
            7 => Some(Box::new(Eq::new(&p.par, sr, insertion))),
            8 => Some(Box::new(DynamicFilter::new(&p.par, &p.filter, sr, seed, insertion))),
            _ => None,
        };
        let v = fx.as_ref().map_or(1.0, |f| f.volume());
        Self { kind: p.kind, fx, insertion, phase: 0, vol: Smooth::new(v), k: smooth_k(sr), route: p.route, bypass: p.bypass }
    }

    pub fn kind(&self) -> u8 {
        self.kind
    }

    /// Changes a parameter while running: `true` if it took effect (glided), `false` if it needs a rebuild
    pub fn set_par(&mut self, n: usize, v: u8) -> bool {
        let Some(fx) = self.fx.as_mut() else { return true };
        let ok = fx.set_par(n, v);
        self.vol.tgt = fx.volume();
        ok
    }

    pub fn cleanup(&mut self) {
        if let Some(f) = self.fx.as_mut() {
            f.cleanup();
        }
    }

    /// Processes the signal in place (an insertion effect: dry and wet mixed as `EffectMgr::out` does)
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.run_mixed(l, r, None);
    }

    /// For a slot routed "both" (`Pefxroute == 2`): `l`/`r` keep only the dry part, the wet part goes to `wl`/`wr`
    pub fn process_split(&mut self, l: &mut [f32], r: &mut [f32], wl: &mut [f32], wr: &mut [f32]) {
        self.run_mixed(l, r, Some((wl, wr)));
    }

    fn run_mixed(&mut self, l: &mut [f32], r: &mut [f32], mut wet: Option<(&mut [f32], &mut [f32])>) {
        let Some(fx) = self.fx.as_mut() else { return };
        if self.bypass {
            return;
        }
        let total = l.len();
        let mut done = 0;
        while done < total {
            if self.phase == 0 {
                fx.tick();
                self.vol.tick(self.k);
            }
            let n = (GRID - self.phase).min(total - done);
            let mut wl = [0.0f32; GRID];
            let mut wr = [0.0f32; GRID];
            let (il, ir) = (&mut l[done..done + n], &mut r[done..done + n]);
            fx.run(self.phase, il, ir, &mut wl[..n], &mut wr[..n]);
            let volume = self.vol.cur;
            if self.kind == 7 {
                il.copy_from_slice(&wl[..n]);
                ir.copy_from_slice(&wr[..n]);
            } else if self.insertion {
                let (v1, mut v2) = if volume < 0.5 { (1.0, volume * 2.0) } else { ((1.0 - volume) * 2.0, 1.0) };
                if self.kind == 1 || self.kind == 2 {
                    v2 *= v2; // the wet function of reverb and echo is not linear
                }
                match wet.as_mut() {
                    Some((w_l, w_r)) => {
                        for i in 0..n {
                            il[i] *= v1;
                            ir[i] *= v1;
                            w_l[done + i] = wl[i] * v2;
                            w_r[done + i] = wr[i] * v2;
                        }
                    }
                    None => {
                        for i in 0..n {
                            il[i] = il[i] * v1 + wl[i] * v2;
                            ir[i] = ir[i] * v1 + wr[i] * v2;
                        }
                    }
                }
            } else {
                for i in 0..n {
                    il[i] = wl[i] * 2.0 * volume;
                    ir[i] = wr[i] * 2.0 * volume;
                }
            }
            self.phase = (self.phase + n) % GRID;
            done += n;
        }
        for s in l.iter_mut().chain(r.iter_mut()) {
            *s = crate::flush(*s);
        }
        let _ = fx.out_volume();
    }
}

/// The part's three insert slots with their routing (`Part::computePartSmps`'s effect section)
#[derive(Debug)]
pub struct EffectChain {
    slots: Vec<Effect>,
}

impl EffectChain {
    pub fn new(params: &[EffectParams], sr: f32, seed: u32) -> Self {
        let default = EffectParams::default();
        let slots = (0..3)
            .map(|i| Effect::new(params.get(i).unwrap_or(&default), sr, seed.wrapping_add(i as u32 * 977), true))
            .collect();
        Self { slots }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn slot_mut(&mut self, i: usize) -> Option<&mut Effect> {
        self.slots.get_mut(i)
    }

    pub fn cleanup(&mut self) {
        for s in &mut self.slots {
            s.cleanup();
        }
    }

    /// Processes `l`/`r` in place through the slots; any length (segments of the grid, so the same for any split)
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let total = l.len();
        let mut pos = 0;
        while pos < total {
            let n = GRID.min(total - pos);
            let mut inl = [[0.0f32; GRID]; 4];
            let mut inr = [[0.0f32; GRID]; 4];
            inl[0][..n].copy_from_slice(&l[pos..pos + n]);
            inr[0][..n].copy_from_slice(&r[pos..pos + n]);
            for k in 0..self.slots.len() {
                let route = self.slots[k].route;
                if !self.slots[k].bypass && self.slots[k].fx.is_some() {
                    let (mut sl, mut sr) = (inl[k], inr[k]);
                    if route == 2 {
                        // the wet part is the next slot's input, the dry part goes on to the output
                        let mut a = [0.0f32; GRID];
                        let mut b = [0.0f32; GRID];
                        self.slots[k].process_split(&mut sl[..n], &mut sr[..n], &mut a[..n], &mut b[..n]);
                        for i in 0..n {
                            inl[k + 1][i] += a[i];
                            inr[k + 1][i] += b[i];
                        }
                    } else {
                        self.slots[k].process(&mut sl[..n], &mut sr[..n]);
                    }
                    inl[k] = sl;
                    inr[k] = sr;
                }
                let to = if route == 0 { k + 1 } else { 3 };
                let (src_l, src_r) = (inl[k], inr[k]);
                for i in 0..n {
                    inl[to][i] += src_l[i];
                    inr[to][i] += src_r[i];
                }
            }
            l[pos..pos + n].copy_from_slice(&inl[3][..n]);
            r[pos..pos + n].copy_from_slice(&inr[3][..n]);
            pos += n;
        }
    }
}

/// Fills a `par` array's common (volume, pan) defaults
pub(crate) fn par_or(par: &[u8; 64], n: usize) -> u8 {
    par[n]
}
