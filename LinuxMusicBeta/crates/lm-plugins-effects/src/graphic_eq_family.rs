//! Graphic equaliser family: two graphic designs of the LADSPA sets in one unit, a 15-band FFT graphic and a 10-band
//! analogue-modelled graphic, each with its own sliders and a solo switch under every slider, and a mid/side switch
//! that puts the graphic on the middle or on the sides only. Ported from the LADSPA plugins the legacy program ships
//! (`legado/plugins/LadspaEffect/swh/ladspa/mbeq_1197.xml` by Steve Harris, GPL; `legado/plugins/LadspaEffect/caps/
//! Eq.cc` and `dsp/Eq.h` by Tim Goetze, GPL, Copyright 2002-7 and 2004-7), proven sample by sample against the compiled
//! originals (`tests/graphic_eq_family.rs`). The unit starts flat: every slider at 0 dB, which is unity gain for the
//! graphic, and the originals' values are set explicitly in the A/B cases.
//!
//! The unit (its rack face: "Marrowlake MLG-1510 Dual Graphic", a 1980s rack graphic with LED sliders): the `mode`
//! field chooses the graphic. `mbeq` is the 15-band graphic (`mb50`..`mb20000`, -70 to +30 dB): an overlap-add FFT
//! of 1024 points with four overlaps, a raised-cosine window, the gain of each bin interpolated between the two
//! nearest band centres (50 Hz to 20 kHz). It reports its latency, 768 samples. `caps` is the 10-band graphic
//! (`cp31`..`cp16000`, -48 to +24 dB): ten parallel bandpass recursions at the octave centres from 31.25 Hz, Q 1.414,
//! each with the CAPS adjustment of its gain so a flat setting is flat, summed.
//!
//! Signal path, per channel (or per side of the mid/side switch):
//! - `ms` `lr`: the left feeds the left graphic and the right the right; `mid`: the mid signal (L+R)/2 goes through the
//!   graphic and the side (L-R)/2 passes; `side`: the mid passes and the side goes through the graphic. The sides
//!   are recombined L = M+S, R = M-S. A mono channel is `lr` (its one signal on both sides)
//! - the graphic: the mbeq bins or the caps bands, each band's gain multiplied by its solo switch when any solo is on
//!   (a solo keeps only the soloed bands in the sum: the audition of their share of the curve, with their gains)
//!
//! Parameters, with the LADSPA ranges (dB): `mb50`..`mb20000` (-70..+30) and `cp31`..`cp16000` (-48..+24), all at 0 dB
//! by default (flat), `mbSolo50`..`mbSolo20000` and `cpSolo31`..`cpSolo16000` (switches, off). Choice fields: `mode`
//! (`mbeq`, `caps`: the mode is built in, so a change rebuilds the graphic and does not adopt its memories) and `ms`
//! (`lr`, `mid`, `side`). The live frame: four little-endian `f32`s, the peaks of the input's left and right and of
//! the output's, linear (the window's meters).
//!
//! Departures from the originals, each proven by the A/B where the A/B can see it:
//! - the mbeq coefficient of the top bin (511) is read uninitialised by the original (its loop stops one bin short),
//!   and the Nyquist bin (512) is never scaled. Both now take the top band's gain (the table's own value for them).
//!   The difference shows only where the input has energy in those bins: an abrupt onset from silence, or broadband
//!   noise. Measured: a 50 ms burst of white noise through the default curve leaves a residue of -30 dB, all of it in
//!   the top bins. The A/B's mbeq cases therefore use a multitone below 19 kHz, faded in over 50 ms: the residue is
//!   -115 to -124 dB there, with every slider flat, boosted or cut;
//! - the overlap-add's scale: the original's 0.9186162 gives a flat mbeq +2.78 dB (the window applied twice sums to 6/4
//!   over the overlaps, and 0.9186162 x 6/4 = 1.378). The port uses 2/3, so that flat is unity; the A/B scales the
//!   reference by 0.9186162 x 1.5 to compare;
//! - the original sets the mbeq coefficients once per call of `run`; here they are set at every FFT frame, from the
//!   gains in force then, so the result does not depend on the host's block size;
//! - the CAPS gains glide over the grid piece in which a slider moved (the original glides over the host block): the
//!   same curve for any block size, and the same as the original for a block that is a whole piece. The A/B's CAPS
//!   cases set their values from the start, so they do not exercise the glide (residue -99 to -116 dB);
//! - the CAPS denormal guard and the alternating renormal constant are kept, flipped per grid piece.
//!
//! Calf's copyright does not apply to this unit. The LADSPA sources are GPL: the mbeq by Steve Harris ("GPL"), the CAPS
//! Eq by Tim Goetze (Copyright 2002-7, 2004-7), both ported to Rust and distributed under the program's
//! GPL-2.0-or-later.

use std::f64::consts::PI;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, cell_frames, no_ports, put_f32s, raise_peaks, starts_cell};

pub const ID: &str = "graphiceqfamily";

/// The 15 bands of the mbeq graphic
const MB: usize = 15;
/// The 10 bands of the CAPS graphic
const CP: usize = 10;
/// The unit's parameters: the sliders of both graphics, then the solos of both
const N: usize = 2 * (MB + CP);

const MB_AT: usize = 0;
const CP_AT: usize = MB;
const MB_SOLO_AT: usize = MB + CP;
const CP_SOLO_AT: usize = 2 * MB + CP;

const MB_KEYS: [&str; MB] = [
    "mb50", "mb100", "mb156", "mb220", "mb311", "mb440", "mb622", "mb880", "mb1250", "mb1750", "mb2500", "mb3500",
    "mb5000", "mb10000", "mb20000",
];
const CP_KEYS: [&str; CP] =
    ["cp31", "cp63", "cp125", "cp250", "cp500", "cp1000", "cp2000", "cp4000", "cp8000", "cp16000"];
const MB_SOLO_KEYS: [&str; MB] = [
    "mbSolo50",
    "mbSolo100",
    "mbSolo156",
    "mbSolo220",
    "mbSolo311",
    "mbSolo440",
    "mbSolo622",
    "mbSolo880",
    "mbSolo1250",
    "mbSolo1750",
    "mbSolo2500",
    "mbSolo3500",
    "mbSolo5000",
    "mbSolo10000",
    "mbSolo20000",
];
const CP_SOLO_KEYS: [&str; CP] = [
    "cpSolo31",
    "cpSolo63",
    "cpSolo125",
    "cpSolo250",
    "cpSolo500",
    "cpSolo1000",
    "cpSolo2000",
    "cpSolo4000",
    "cpSolo8000",
    "cpSolo16000",
];

/// The knobs in the order of the schema's params
const KEYS: [&str; N] = keys();

const fn keys() -> [&'static str; N] {
    let mut k = [""; N];
    let mut i = 0;
    while i < MB {
        k[MB_AT + i] = MB_KEYS[i];
        k[MB_SOLO_AT + i] = MB_SOLO_KEYS[i];
        i += 1;
    }
    let mut i = 0;
    while i < CP {
        k[CP_AT + i] = CP_KEYS[i];
        k[CP_SOLO_AT + i] = CP_SOLO_KEYS[i];
        i += 1;
    }
    k
}

/// The sliders start flat (dB): unity for each graphic
const MB_DEFAULTS: [f64; MB] = [0.0; MB];
const CP_DEFAULTS: [f64; CP] = [0.0; CP];

const MODE_KEYS: [&str; 2] = ["mbeq", "caps"];
const MS_KEYS: [&str; 3] = ["lr", "mid", "side"];
/// The index of the `caps` mode in [`MODE_KEYS`]
const CAPS: usize = 1;

/// The overlap-add's scale: with the window (applied twice) summed over the four overlaps, a flat curve comes out at
/// 1.5 x the original's 0.9186162, which is +2.78 dB. 2/3 makes a flat curve unity; the A/B divides the original by the
/// ratio (see the header)
const MB_SCALE: f32 = 2.0 / 3.0;

/// The mbeq's latency: the FFT's length less its step (the overlap-add's delay)
const MB_LATENCY: u32 = 768;

/// The LADSPA defaults the originals bake in (the CAPS adjustment of each band's gain, `adjust_gain` in Eq.cc)
const ADJUST: [f64; CP] = [
    0.69238604707174034,
    0.67282771124180096,
    0.67215187672467813,
    0.65768648447259315,
    0.65988083755898952,
    0.66359580101701909,
    0.66485139160960427,
    0.65890297086039662,
    0.6493229390740376,
    0.82305724539749325,
];
/// The CAPS bandpasses' Q
const CAPS_Q: f64 = 1.414;
/// The renormal constant of both originals (`NOISE_FLOOR`, -266 dB)
const NOISE_FLOOR: f32 = 0.00000000000005;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.graphiceqfamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    tests: TestHints { no_adopt: &["mode"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:graphiceqfamily", 2);
    for (key, def) in MB_KEYS.iter().zip(MB_DEFAULTS) {
        s = s.param(ParamSpec::new(key, -70.0, 30.0, def).unit("dB"));
    }
    for (key, def) in CP_KEYS.iter().zip(CP_DEFAULTS) {
        s = s.param(ParamSpec::new(key, -48.0, 24.0, def).unit("dB"));
    }
    for key in MB_SOLO_KEYS.iter().chain(CP_SOLO_KEYS.iter()) {
        s = s.param(ParamSpec::new(key, 0.0, 1.0, 0.0).scale(Scale::Stepped));
    }
    s = s.field(FieldSpec::choice("mode", &MODE_KEYS, "caps")).field(FieldSpec::choice("ms", &MS_KEYS, "lr"));
    vec![s]
}

/// Which signal the graphic works on
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ms {
    /// Left on the left, right on the right
    Lr,
    /// The graphic on the mid, the side passes
    Mid,
    /// The graphic on the side, the mid passes
    Side,
}

/// One graphic, on one signal: the mbeq's FFT or the CAPS bandpasses
pub trait Band: Send + 'static {
    /// The knob of its first slider and of its first solo
    const SLIDERS: usize;
    const SOLOS: usize;
    const LATENCY: u32;

    fn new(rate: u32, knobs: &Knobs<N>) -> Self;
    /// The piece is about to be processed (`n` frames): the gains it runs at
    fn piece(&mut self, knobs: &Knobs<N>, n: usize);
    fn tick(&mut self, x: f32) -> f32;
    /// The piece is done (its last sample has gone through)
    fn end_piece(&mut self) {}
    /// Forgets the sound (the memories), keeps the settings
    fn reset(&mut self);
    /// Takes the sound of the one it replaces, keeping its own tables
    fn adopt(&mut self, old: &mut Self) -> bool;
}

/// Maps a solo switch set to the per-band masks: all 1 when none is on, else 1 for the soloed bands
fn masks(knobs: &Knobs<N>, solos: usize, mask: &mut [f32]) {
    let any = (0..mask.len()).any(|i| knobs.on(solos + i));
    for (i, m) in mask.iter_mut().enumerate() {
        *m = if !any || knobs.on(solos + i) { 1.0 } else { 0.0 };
    }
}

// ----------------------------------------------------------------------------------------------------------------------
// The CAPS graphic: ten parallel bandpass recursions (Eq.cc, DSP::Eq<10> in float)

#[derive(Clone, Debug)]
pub struct Caps {
    a: [f32; CP],
    b: [f32; CP],
    c: [f32; CP],
    /// past outputs, two per band
    y: [[f32; CP]; 2],
    gain: [f32; CP],
    gf: [f32; CP],
    /// The gains the glides are heading for (a knob's gain when the last glide began)
    target: [f64; CP],
    mask: [f32; CP],
    x: [f32; 2],
    h: usize,
    normal: f32,
}

impl Caps {
    fn set_gains(&mut self, knobs: &Knobs<N>) {
        for i in 0..CP {
            self.gain[i] = adjusted(i, knobs.get(CP_AT + i));
            self.target[i] = adjusted_f64(i, knobs.get(CP_AT + i));
        }
    }
}

/// The band's gain as the original has it: the dB value in linear form times its CAPS adjustment, in float
fn adjusted(i: usize, db: f32) -> f32 {
    (db2lin(f64::from(db)) * ADJUST[i]) as f32
}

fn db2lin(db: f64) -> f64 {
    10f64.powf(db * 0.05)
}

impl Band for Caps {
    const SLIDERS: usize = CP_AT;
    const SOLOS: usize = CP_SOLO_AT;
    const LATENCY: u32 = 0;

    fn new(rate: u32, knobs: &Knobs<N>) -> Self {
        let fs = f64::from(rate);
        let mut s = Caps {
            a: [0.0; CP],
            b: [0.0; CP],
            c: [0.0; CP],
            y: [[0.0; CP]; 2],
            gain: [1.0; CP],
            gf: [1.0; CP],
            target: [0.0; CP],
            mask: [1.0; CP],
            x: [0.0; 2],
            h: 0,
            normal: NOISE_FLOOR,
        };
        // the bands below half the rate (the others stay zero, as the original's `init`)
        let mut f = 31.25f64;
        let mut i = 0;
        while i < CP && f < fs / 2.0 {
            let theta = 2.0 * f * PI / fs;
            let b = (CAPS_Q - theta * 0.5) / (2.0 * CAPS_Q + theta);
            // the original keeps b in float, and a and c are computed from that float
            let b32 = b as f32;
            s.a[i] = ((0.5 - f64::from(b32)) / 2.0) as f32;
            s.b[i] = b32;
            s.c[i] = ((0.5 + f64::from(b32)) * theta.cos()) as f32;
            i += 1;
            f *= 2.0;
        }
        s.set_gains(knobs);
        s
    }

    fn piece(&mut self, knobs: &Knobs<N>, n: usize) {
        // what is decided once for a grid cell is decided at its start, and kept for the pieces that go on with it (the
        // host's blocks end where they like): the renormal constant changes sign, and a gain whose knob was turned
        // glides to the new value over the cell (geometrically, a factor a frame)
        if starts_cell() {
            self.normal = -self.normal;
            let one_over_n = 1.0 / cell_frames(n).max(1) as f64;
            for i in 0..CP {
                let want = adjusted_f64(i, knobs.target(CP_AT + i));
                if want == self.target[i] {
                    self.gf[i] = 1.0;
                } else {
                    self.target[i] = want;
                    self.gf[i] = (want / f64::from(self.gain[i])).powf(one_over_n) as f32;
                }
            }
            masks(knobs, CP_SOLO_AT, &mut self.mask[..]);
        }
    }

    fn tick(&mut self, s: f32) -> f32 {
        let z1 = self.h;
        let z2 = z1 ^ 1;
        let x_x2 = s - self.x[z2];
        let mut r = 0.0f32;
        for i in 0..CP {
            let y2 = self.normal + 2.0 * (self.a[i] * x_x2 + self.c[i] * self.y[z1][i] - self.b[i] * self.y[z2][i]);
            self.y[z2][i] = y2;
            r += self.gain[i] * y2 * self.mask[i];
            self.gain[i] *= self.gf[i];
        }
        self.x[z2] = s;
        self.h = z2;
        r
    }

    /// The denormal guard of the original, on its first history, once the piece is done
    fn end_piece(&mut self) {
        for v in self.y[0].iter_mut() {
            if v.to_bits() & 0x7f80_0000 == 0 {
                *v = 0.0;
            }
        }
    }

    fn reset(&mut self) {
        self.y = [[0.0; CP]; 2];
        self.x = [0.0; 2];
        self.h = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.y = old.y;
        self.x = old.x;
        self.h = old.h;
        self.gain = old.gain;
        self.gf = old.gf;
        self.target = old.target;
        self.normal = old.normal;
        true
    }
}

fn adjusted_f64(i: usize, db: f32) -> f64 {
    db2lin(f64::from(db)) * ADJUST[i]
}

// ----------------------------------------------------------------------------------------------------------------------
// The mbeq graphic: an overlap-add FFT of 1024 points (mbeq_1197.xml), in float

/// The FFT length, the step (a quarter of it) and the bins that are kept (the half, and the Nyquist bin)
const FFT: usize = 1024;
const OVER: usize = 4;
const STEP: usize = FFT / OVER;
const HALF: usize = FFT / 2;
/// The band centres (Hz), as the original's `bands` table (float)
const MB_BANDS: [f32; MB] = [
    50.00, 100.00, 155.56, 220.00, 311.13, 440.00, 622.25, 880.00, 1244.51, 1760.00, 2489.02, 3519.95, 4978.04,
    9956.08, 19912.16,
];

#[derive(Clone)]
pub struct Mb {
    in_fifo: Box<[f32; FFT]>,
    out_fifo: Box<[f32; FFT]>,
    out_accum: Box<[f32; 2 * FFT]>,
    re: Box<[f32; FFT]>,
    im: Box<[f32; FFT]>,
    window: Box<[f32; FFT]>,
    /// The bin's band (the lower of its two) and the weight of the upper, for the bins 0 to 511
    base: Box<[usize; HALF]>,
    delta: Box<[f32; HALF]>,
    /// The coefficient of each bin 0 to 512 (the Nyquist bin takes the top bin's)
    coef: Box<[f32; HALF + 1]>,
    /// The linear gains, the sentinel of 0 after the last band
    gains: [f32; MB + 1],
    mask: [f32; MB + 1],
    fft: Fft,
    pos: usize,
}

/// A complex FFT of [`FFT`] points, in place, unnormalised in both directions (as FFTW's)
#[derive(Clone)]
struct Fft {
    cos: Box<[f32; HALF]>,
    sin: Box<[f32; HALF]>,
    rev: Box<[usize; FFT]>,
}

impl Fft {
    fn new() -> Self {
        let mut cos = Box::new([0.0f32; HALF]);
        let mut sin = Box::new([0.0f32; HALF]);
        for k in 0..HALF {
            let t = 2.0 * PI * k as f64 / FFT as f64;
            cos[k] = t.cos() as f32;
            sin[k] = t.sin() as f32;
        }
        let mut rev = Box::new([0usize; FFT]);
        let bits = FFT.trailing_zeros();
        for (i, r) in rev.iter_mut().enumerate() {
            *r = i.reverse_bits() >> (usize::BITS - bits);
        }
        Fft { cos, sin, rev }
    }

    fn transform(&self, re: &mut [f32; FFT], im: &mut [f32; FFT], inverse: bool) {
        for i in 0..FFT {
            let j = self.rev[i];
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= FFT {
            let half = len / 2;
            let step = FFT / len;
            for start in (0..FFT).step_by(len) {
                for k in 0..half {
                    let wr = self.cos[k * step];
                    let wi = if inverse { self.sin[k * step] } else { -self.sin[k * step] };
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len *= 2;
        }
    }
}

/// The mbeq's gain of a slider, as the original quantises it (0.1 dB steps, truncated) and reads it from its table
fn mb_gain(db: f32) -> f32 {
    let index = ((db * 10.0) + 700.0) as i32;
    let index = index.clamp(0, 999);
    let value = index as f32 / 10.0 - 70.0;
    10f64.powf(f64::from(value / 20.0)) as f32
}

impl Mb {
    fn tables(rate: u32) -> ([usize; HALF], [f32; HALF]) {
        let mut base = [0usize; HALF];
        let mut delta = [0.0f32; HALF];
        let hz_per_bin = rate as f32 / FFT as f32;
        let half_rate = (rate / 2) as f32;
        let mut bin = 0usize;
        while (bin as f32) <= MB_BANDS[0] / hz_per_bin {
            base[bin] = 0;
            delta[bin] = 0.0;
            bin += 1;
        }
        let mut i = 1;
        while i < MB - 1 && bin < HALF - 1 && MB_BANDS[i + 1] < half_rate {
            let last_bin = bin as f32;
            let next_bin = MB_BANDS[i + 1] / hz_per_bin;
            while (bin as f32) <= next_bin {
                base[bin] = i;
                delta[bin] = (bin as f32 - last_bin) / (next_bin - last_bin);
                bin += 1;
            }
            i += 1;
        }
        while bin < HALF {
            base[bin] = MB - 1;
            delta[bin] = 0.0;
            bin += 1;
        }
        (base, delta)
    }

    fn set_gains(&mut self, knobs: &Knobs<N>) {
        for i in 0..MB {
            self.gains[i] = mb_gain(knobs.get(MB_AT + i));
        }
        self.gains[MB] = 0.0;
        masks(knobs, MB_SOLO_AT, &mut self.mask[..MB]);
        self.mask[MB] = 0.0;
    }

    fn coefficients(&mut self) {
        self.coef[0] = 0.0;
        for bin in 1..HALF {
            let b = self.base[bin];
            let d = self.delta[bin];
            self.coef[bin] = (1.0 - d) * (self.gains[b] * self.mask[b]) + d * (self.gains[b + 1] * self.mask[b + 1]);
        }
        self.coef[HALF] = self.coef[HALF - 1];
    }

    /// One FFT frame: window, transform, multiply, transform back, overlap-add into the output (as the original)
    fn frame(&mut self) {
        self.pos = MB_LATENCY as usize;
        self.coefficients();
        for i in 0..FFT {
            self.re[i] = self.in_fifo[i] * self.window[i];
            self.im[i] = 0.0;
        }
        self.fft.transform(&mut self.re, &mut self.im, false);
        for k in 0..FFT {
            let c = self.coef[k.min(FFT - k)];
            self.re[k] *= c;
            self.im[k] *= c;
        }
        self.fft.transform(&mut self.re, &mut self.im, true);
        for i in 0..FFT {
            self.out_accum[i] += MB_SCALE * self.window[i] * self.re[i] / (FFT * OVER) as f32;
        }
        self.out_fifo[..STEP].copy_from_slice(&self.out_accum[..STEP]);
        self.out_accum.copy_within(STEP..STEP + FFT, 0);
        self.in_fifo.copy_within(STEP..STEP + MB_LATENCY as usize, 0);
    }
}

impl Band for Mb {
    const SLIDERS: usize = MB_AT;
    const SOLOS: usize = MB_SOLO_AT;
    const LATENCY: u32 = MB_LATENCY;

    fn new(rate: u32, knobs: &Knobs<N>) -> Self {
        let mut window = Box::new([0.0f32; FFT]);
        for (i, w) in window.iter_mut().enumerate() {
            let c = (-0.5 * (2.0 * PI * i as f64 / FFT as f64).cos() + 0.5) as f32;
            *w = c * 2.0;
        }
        let (base, delta) = Self::tables(rate);
        let mut s = Mb {
            in_fifo: Box::new([0.0; FFT]),
            out_fifo: Box::new([0.0; FFT]),
            out_accum: Box::new([0.0; 2 * FFT]),
            re: Box::new([0.0; FFT]),
            im: Box::new([0.0; FFT]),
            window,
            base: Box::new(base),
            delta: Box::new(delta),
            coef: Box::new([0.0; HALF + 1]),
            gains: [0.0; MB + 1],
            mask: [1.0; MB + 1],
            fft: Fft::new(),
            pos: MB_LATENCY as usize,
        };
        s.set_gains(knobs);
        s
    }

    fn piece(&mut self, knobs: &Knobs<N>, _n: usize) {
        self.set_gains(knobs);
    }

    fn tick(&mut self, x: f32) -> f32 {
        self.in_fifo[self.pos] = x;
        let y = self.out_fifo[self.pos - MB_LATENCY as usize];
        self.pos += 1;
        if self.pos >= FFT {
            self.frame();
        }
        y
    }

    fn reset(&mut self) {
        *self.in_fifo = [0.0; FFT];
        *self.out_fifo = [0.0; FFT];
        *self.out_accum = [0.0; 2 * FFT];
        self.pos = MB_LATENCY as usize;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.in_fifo.copy_from_slice(&old.in_fifo[..]);
        self.out_fifo.copy_from_slice(&old.out_fifo[..]);
        self.out_accum.copy_from_slice(&old.out_accum[..]);
        self.pos = old.pos;
        true
    }
}

// ----------------------------------------------------------------------------------------------------------------------
// The unit

impl std::fmt::Debug for Mb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mb").field("pos", &self.pos).finish_non_exhaustive()
    }
}

/// One graphic on the unit's pair of signals (its two sides, or the mid and the side)
pub struct Graphic<B: Band> {
    bands: [B; 2],
    ms: Ms,
    knobs: Knobs<N>,
    peaks_in: [f32; 2],
    peaks_out: [f32; 2],
}

impl<B: Band> Graphic<B> {
    fn new(knobs: Knobs<N>, rate: u32, ms: Ms) -> Self {
        Self { bands: [B::new(rate, &knobs), B::new(rate, &knobs)], ms, knobs, peaks_in: [0.0; 2], peaks_out: [0.0; 2] }
    }
}

impl<B: Band> std::fmt::Debug for Graphic<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Graphic").field("ms", &self.ms).finish_non_exhaustive()
    }
}

impl<B: Band> Effect for Graphic<B> {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let n = frames.len();
        for b in &mut self.bands {
            b.piece(&self.knobs, n);
        }
        raise_peaks(&mut self.peaks_in, frames);
        let [a, b] = &mut self.bands;
        match self.ms {
            Ms::Lr => {
                for f in frames.iter_mut() {
                    f[0] = a.tick(f[0]);
                    f[1] = b.tick(f[1]);
                }
            }
            Ms::Mid => {
                for f in frames.iter_mut() {
                    let (m, s) = (0.5 * (f[0] + f[1]), 0.5 * (f[0] - f[1]));
                    let m = a.tick(m);
                    f[0] = m + s;
                    f[1] = m - s;
                }
            }
            Ms::Side => {
                for f in frames.iter_mut() {
                    let (m, s) = (0.5 * (f[0] + f[1]), 0.5 * (f[0] - f[1]));
                    let s = b.tick(s);
                    f[0] = m + s;
                    f[1] = m - s;
                }
            }
        }
        for b in &mut self.bands {
            b.end_piece();
        }
        raise_peaks(&mut self.peaks_out, frames);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        for b in &mut self.bands {
            b.reset();
        }
        self.peaks_in = [0.0; 2];
        self.peaks_out = [0.0; 2];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.knobs.adopt(&old.knobs);
        let [a, b] = &mut self.bands;
        let [oa, ob] = &mut old.bands;
        if !a.adopt(oa) || !b.adopt(ob) {
            return false;
        }
        self.peaks_in = old.peaks_in;
        self.peaks_out = old.peaks_out;
        true
    }

    fn latency(&self) -> u32 {
        B::LATENCY
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &[self.peaks_in[0], self.peaks_in[1], self.peaks_out[0], self.peaks_out[1]]);
        self.peaks_in = [0.0; 2];
        self.peaks_out = [0.0; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::<N>::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", |k| MODE_KEYS.iter().position(|x| *x == k))?;
    let ms = view.choice("ms", |k| match k {
        "lr" => Some(Ms::Lr),
        "mid" => Some(Ms::Mid),
        "side" => Some(Ms::Side),
        _ => None,
    })?;
    let rate = cx.spec.sample_rate;
    // A mono channel (an odd last channel) is one signal on both sides: its graphic is `lr`, the sides apart are at rest
    let channels = usize::from(cx.channels).max(1);
    let pairs = channels.div_ceil(2);
    let mut made = 0;
    let mut pair_ms = || {
        let mono = channels % 2 == 1 && made + 1 == pairs;
        made += 1;
        if mono { Ms::Lr } else { ms }
    };
    if mode == CAPS {
        EffectProcessor::build(cx, || Ok(Graphic::<Caps>::new(knobs, rate, pair_ms())))
    } else {
        EffectProcessor::build(cx, || Ok(Graphic::<Mb>::new(knobs, rate, pair_ms())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys follow the layout the sliders and solos are read by
    #[test]
    fn the_keys_follow_the_layout() {
        assert_eq!(KEYS[MB_AT], "mb50");
        assert_eq!(KEYS[MB_AT + MB - 1], "mb20000");
        assert_eq!(KEYS[CP_AT], "cp31");
        assert_eq!(KEYS[CP_AT + CP - 1], "cp16000");
        assert_eq!(KEYS[MB_SOLO_AT], "mbSolo50");
        assert_eq!(KEYS[CP_SOLO_AT + CP - 1], "cpSolo16000");
        assert_eq!(KEYS.len(), N);
    }

    /// The bin tables cover every bin, each with a band below it and its weight
    #[test]
    fn every_bin_has_a_band() {
        let (base, delta) = Mb::tables(48_000);
        assert!(base.iter().all(|b| *b < MB));
        assert!(delta.iter().all(|d| (0.0..=1.0).contains(d)));
        assert_eq!(base[0], 0);
        assert_eq!(base[HALF - 1], MB - 1);
    }
}
