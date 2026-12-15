//! Pitch shifter family: a 90s harmoniser rack with two voices, four shifting algorithms in one box (the mode), as
//! the LADSPA sets of the legacy program ship them. The modes are the four plugins, each ported from its own source
//! and proven sample by sample against its compiled original (tests/pitch_family.rs):
//!
//! - `phase` (swh `pitchScale`, label 1193): the phase vocoder of Stephan Sprenger's `smsPitchScale` (1.01, 1999,
//!   Wide Open License), 2048-point Blackman-Harris frames, 4× overlap, latency 1536 samples;
//! - `hq` (swh `pitchScaleHQ`, label 1194): the same vocoder at 4096 points and 16× overlap (latency 3840);
//! - `granular` (TAP `tap_pitch`, Tom Szilagyi, GPL): a three-tap delay line read at moving positions, crossfaded
//!   with a cosine window (semitone, rate, dry and wet levels);
//! - `am` (swh `amPitchshift`, label 1433, Steve Harris, GPL): a ring buffer read at two moving pointers, faded by
//!   the sine of their distance to the writer (frequency or cents; the buffer size sets the grain).
//!
//! Copyright lines of the sources ported: swh (Steve Harris, `pitch_scale_1193.c`, `util/pitchscale.c`:
//! Copyright 1999 Stephan M. Sprenger; `am_pitchshift_1433.c`: Steve Harris) GPL, TAP (`tap_pitch.c`: Copyright (C)
//! 2004 Tom Szilagyi) GPL. The ports are distributed under the program's GPL-2.0-or-later.
//!
//! The unit's own twists (off at rest, so the modes' sound at rest is the original's):
//! - the second voice (`voice2`, `second` in semitones, `level2` in dB): the same mode on a second interval, added to
//!   the first. Harmony in two voices from one input;
//! - the scale snap (`snap`, `root` 0 to 11 = C to B, the choice field `scale` major or minor; phase modes only): the
//!   vocoder finds the strongest analysis bin of its input (its frequency gives the note), and each voice's shift is
//!   chosen so the voice lands on the nearest note of the key to the note it asks for. The granular and AM modes have
//!   no analysis to find the note, so the switch does nothing there;
//! - the formant hold (`formant`, phase modes only): the vocoder keeps each bin's magnitude where it is and moves only
//!   the frequencies, so the spectral envelope (the formants, the timbre of the voice) stays put while the partials
//!   move. A cheap hold, not a cepstral envelope: its residue is the vocoder's own.
//!
//! Defects of the original, fixed here (the header of `phase`/`hq` says where): the vocoder's analysis
//! (`pitch_scale`, `util/pitchscale.c`) computes the magnitudes of four of every eight bins only (the 3DNow branch
//! that does all eight is never compiled in), so the other half of the bins are silent in the analysis. The port
//! computes all eight. The A/B for these two modes is against the same source rebuilt with that one fix (the rest of
//! the algorithm is the original's, the reference's floor is in tests/pitch_family.rs). Also: at the defaults the
//! original's ratio is 1 and its TAP and AM shifts are 0, which are the sound of no shift; the unit's defaults shift a
//! major third (4 semitones, ratio 1.26), a musical start for a harmoniser (the originals' values are set explicitly in
//! the A/B cases).
//!
//! Latency (reported truly, so the host keeps the dry side in step; measured by noise correlation at no shift and
//! asserted equal in tests/low_latency.rs): the vocoders' whole frame (2048, 4096; the originals report n − n/overlap,
//! 1536 and 3840, short of the delay they have), the AM's whole ring offset (2^(size+5): 512 at size 4; the original
//! reports half), the TAP's ring less the mean tap offset and the frame of the write (the ring is 8013 samples at
//! 48 kHz, so 8012 at no shift; the original's own report is half of the ring, a defect that this port does not copy).
//! The TAP's taps wander between the ring's length and length minus twice its depth, so the figure is the mean, and it
//! depends on the semitone (the rate): the latency is read when the unit is built, from the state's semitone and rate
//! (granular at the default +4: 6971). A semitone changed afterwards does not change the number the host holds (the
//! change of that parameter moves the mean tap offset, and so the true delay, without a rebuild): the host's dry side
//! is exact for the built state only. The vocoders' and the AM's delay do not depend on the knobs.
//!
//! Parameters (the state's keys, their ranges and defaults): `mode` (choice: phase, hq, granular, am; default granular,
//! the mode whose level holds across sample rates at the default shift: the phase vocoders' level depends on where the
//! shifted partial falls between the bins, about 3 dB from 44.1 to 96 kHz, and the AM's grain is counted in samples, so
//! its level moves about 32 dB over the same range, as the original's does; a change of mode takes a new unit), `scale` (choice: major, minor), `ratio` 0.5 to 2 (phase, hq), `semitone` -12 to 12 and `rate` -50 to
//! 100 % (granular: the semitone sets the rate, the rate applies at a zero semitone), `dry` and `wet` -90 to 20 dB
//! (granular), `frequency` 0.25 to 4 and `cents` -100 to 100 (am), `buffer` 1 to 7 (am), `voice2` (off), `second`
//! -12 to 12 semitones (7), `level2` -60 to 0 dB (-6), `snap` (off), `root` 0 to 11 (C), `formant` (off).
//!
//! Live frame (12 bytes, little-endian `f32`s): the output's peak of the last block (linear), the note of the strongest
//! partial of the input as the vocoder hears it (MIDI, -1 for none, always -1 for the granular and AM modes), and the
//! shift of the first voice in semitones.
//!
//! LOW LATENCY (`lowLatency`, off by default; off is the sound above, bit for bit): the windows are shorter, and the
//! latency reported is the true one of the mode, off or on (granular at the default shift, 6971 samples, 145 ms, becomes 2048,
//! 42.7 ms; the others below):
//! - `phase`: 1024-point frames at 4x overlap (a delay of 1024, not 2048): bins are twice as wide (47 Hz), so the bass
//!   is less resolved, which smears low notes and adds the phasiness of the vocoder below about 150 Hz;
//! - `hq`: 2048 points at 8x (a delay of 2048, not 4096): the same resolution as `phase`, half the overlap, which is
//!   half the work of the original and less of its smoothness;
//! - `granular`: the taps read the ring nearer its write head, at a fixed mean age of 2048 samples (42.7 ms) instead of
//!   `ring - depth` (6972 at the default +4 semitones, 4007 at the octave): the sweep, its crossfade and its rate are
//!   the original's, so the sound is the same sound arriving earlier (to the fraction of a sample the shifted
//!   interpolation changes). What is lost: the sweep needs `depth` samples of age, so the interval up is held at 7
//!   semitones (the depth is at most 2045, 51 % of the rate; down to the octave is whole);
//! - `am`: the buffer size is at most 3 (the ring offset 256, not 512 at the default 4; the knob above 3 is held there).
//!
//! The latency reported, off or on, is the delay measured on a noise burst at no shift (the vocoder's whole frame, the
//! AM's whole ring offset), which is more than the figures the originals report (`n - n/overlap`, half the offset).
//! The click test of `tests/low_latency.rs` prints both.
//!
//! Settings: the original's LADSPA host reads its controls once per block; the port refreshes its settings on a
//! 256-frame grid counted from the build (the renderer's blocks), so the granular mode's wandering phase is the
//! original's in float, sample for sample.

use std::f64::consts::PI;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};
use crate::low_latency;

pub const ID: &str = "pitchfamily";

/// The knobs, in the order of the schema's params (the choices are fields, read at the build)
const RATIO: usize = 0;
const SEMITONE: usize = 1;
const RATE: usize = 2;
const DRY: usize = 3;
const WET: usize = 4;
const FREQUENCY: usize = 5;
const CENTS: usize = 6;
const BUFFER: usize = 7;
const VOICE2: usize = 8;
const SECOND: usize = 9;
const LEVEL2: usize = 10;
const SNAP: usize = 11;
const ROOT: usize = 12;
const FORMANT: usize = 13;
const KNOBS: usize = 14;
const KEYS: [&str; KNOBS] = [
    "ratio", "semitone", "rate", "dry", "wet", "frequency", "cents", "buffer", "voice2", "second", "level2", "snap",
    "root", "formant",
];
const MODE_KEYS: [&str; 4] = ["phase", "hq", "granular", "am"];
const SCALE_KEYS: [&str; 2] = ["major", "minor"];
/// The scale degrees (semitones above the root) of the two scales
const MAJOR: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [u8; 7] = [0, 2, 3, 5, 7, 8, 10];

/// The live frame: the output's peak, the detected note, the shift of the first voice
pub const FRAME_BYTES: usize = 3 * 4;

/// The settings are refreshed on this grid of frames, counted from the build
const RUN: u64 = 256;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.pitchfamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // a mode is a different algorithm (another engine), and the low latency mode another window: the unit is rebuilt, not adopted
    tests: TestHints { no_adopt: &["mode", "lowLatency"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:pitchfamily", 2)
            .param(ParamSpec::new(KEYS[RATIO], 0.5, 2.0, 1.26))
            .param(ParamSpec::new(KEYS[SEMITONE], -12.0, 12.0, 4.0).scale(Scale::Stepped).unit("st"))
            .param(ParamSpec::new(KEYS[RATE], -50.0, 100.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[DRY], -90.0, 20.0, -90.0).unit("dB"))
            .param(ParamSpec::new(KEYS[WET], -90.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[FREQUENCY], 0.25, 4.0, 1.26).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[CENTS], -100.0, 100.0, 0.0).scale(Scale::Stepped).unit("cents"))
            .param(ParamSpec::new(KEYS[BUFFER], 1.0, 7.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[VOICE2], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[SECOND], -12.0, 12.0, 7.0).scale(Scale::Stepped).unit("st"))
            .param(ParamSpec::new(KEYS[LEVEL2], -60.0, 0.0, -6.0).unit("dB"))
            .param(ParamSpec::new(KEYS[SNAP], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[ROOT], 0.0, 11.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FORMANT], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("mode", &MODE_KEYS, "granular"))
            .field(FieldSpec::choice("scale", &SCALE_KEYS, "major"))
            .field(low_latency::field())
            .upgrade(1, low_latency::upgrade),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Phase,
    Hq,
    Granular,
    Am,
}

fn mode_from_key(key: &str) -> Option<f32> {
    MODE_KEYS.iter().position(|k| *k == key).map(|p| p as f32)
}

fn scale_from_key(key: &str) -> Option<f32> {
    SCALE_KEYS.iter().position(|k| *k == key).map(|p| p as f32)
}

/// The LADSPA db2lin of the TAP and the swh plugins: 0 below -90 dB
fn db2lin(x: f32) -> f32 {
    if x > -90.0 { 10.0f32.powf(x * 0.05) } else { 0.0 }
}

/// One voice's settings for a block: the interval of each algorithm, its levels and grain
#[derive(Clone, Copy)]
struct Plan {
    /// The vocoder's pitch coefficient
    ratio: f64,
    semitone: f32,
    rate: f32,
    dry: f32,
    wet: f32,
    /// The AM's frequency multiplier and cents
    frequency: f32,
    cents: f32,
    /// The AM's buffer size (LADSPA's float control)
    size: f32,
}

/// The phase vocoder of swh `pitch_scale` (util/pitchscale.c), one per side and voice. Its analysis, synthesis and
/// overlap-add are the original's, operation for operation where the order matters; the FFT is f64 inside (the
/// original's single-precision FFTW differs from it in the last bits of each bin).
struct Vocoder {
    n: usize,
    half: usize,
    osamp: usize,
    step: usize,
    latency: usize,
    sample_rate: f64,
    window: Vec<f32>,
    in_fifo: Vec<f32>,
    out_fifo: Vec<f32>,
    last_phase: Vec<f32>,
    sum_phase: Vec<f32>,
    /// Two frames long, as the original's (its tail stays zero)
    out_accum: Vec<f32>,
    ana_freq: Vec<f32>,
    ana_magn: Vec<f32>,
    syn_freq: Vec<f32>,
    syn_magn: Vec<f32>,
    phase_arr: Vec<f64>,
    ps_in: Vec<f32>,
    ps_out: Vec<f32>,
    fft: Fft,
    rover: usize,
    /// The block's settings
    ratio: f64,
    snap: Option<[bool; 12]>,
    formant: bool,
    /// The last hop's note of the strongest partial (-1 for none) and the shift applied (semitones)
    detected: f32,
    applied: f32,
}

impl Vocoder {
    fn new(n: usize, osamp: usize, sample_rate: f64) -> Self {
        let half = n / 2;
        let step = n / osamp;
        let arg = (2.0 * PI / (n as f64 - 1.0)) as f32;
        let window = (0..n)
            .map(|i| {
                let x = i as f32;
                let c1 = ((arg * x) as f64).cos();
                let c2 = (((2.0f32 * arg) * x) as f64).cos();
                let c3 = (((3.0f32 * arg) * x) as f64).cos();
                let w = 0.35875f32 as f64 - 0.48829f32 as f64 * c1 + 0.14128f32 as f64 * c2 - 0.01168f32 as f64 * c3;
                (w as f32) * 0.761f32
            })
            .collect();
        let mut v = Self {
            n,
            half,
            osamp,
            step,
            latency: n - step,
            sample_rate,
            window,
            in_fifo: vec![0.0; n],
            out_fifo: vec![0.0; n],
            last_phase: vec![0.0; n],
            sum_phase: vec![0.0; n],
            out_accum: vec![0.0; 2 * n],
            ana_freq: vec![0.0; n],
            ana_magn: vec![0.0; n],
            syn_freq: vec![0.0; n],
            syn_magn: vec![0.0; n],
            phase_arr: vec![0.0; n],
            ps_in: vec![0.0; n],
            ps_out: vec![0.0; n],
            fft: Fft::new(n),
            rover: 0,
            ratio: 1.0,
            snap: None,
            formant: false,
            detected: -1.0,
            applied: 0.0,
        };
        v.prime();
        v
    }

    /// The original's `activate`: one run of zeros at pitch 1 (it sets the rover; the frames are silent)
    fn prime(&mut self) {
        self.rover = 0;
        for _ in 0..self.n {
            self.step(0.0);
        }
    }

    fn reset(&mut self) {
        for v in [
            &mut self.in_fifo,
            &mut self.out_fifo,
            &mut self.last_phase,
            &mut self.sum_phase,
            &mut self.out_accum,
            &mut self.ana_freq,
            &mut self.ana_magn,
        ] {
            v.fill(0.0);
        }
        self.ratio = 1.0;
        self.snap = None;
        self.formant = false;
        self.prime();
    }

    /// One sample: the original's loop body (a hop when the rover fills the frame)
    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        if self.rover == 0 {
            self.rover = self.latency;
        }
        self.in_fifo[self.rover] = x;
        let y = self.out_fifo[self.rover - self.latency];
        self.rover += 1;
        if self.rover >= self.n {
            self.rover = self.latency;
            self.hop();
        }
        y
    }

    /// The analysis, the pitch choice, the synthesis and the overlap-add of one frame
    fn hop(&mut self) {
        let (n, half, osamp) = (self.n, self.half, self.osamp);
        let fpb = self.sample_rate * 2.0 / n as f64;
        let expct = 2.0 * PI * self.step as f64 / n as f64;
        for k in 0..n {
            self.ps_in[k] = self.in_fifo[k] * self.window[k];
        }
        self.forward();

        // analysis: every bin's magnitude (the original's 3DNow-only loop left half of them out: fixed here) and phase
        for b in 1..=half {
            let re = self.ps_out[b];
            let im = self.ps_out[n - b];
            self.ana_magn[b] = ((re * re + im * im) as f64).sqrt() as f32;
            self.phase_arr[b] = (im as f64).atan2(re as f64);
        }
        for k in 1..=half {
            let mut tmp = self.phase_arr[k] - self.last_phase[k] as f64;
            self.last_phase[k] = self.phase_arr[k] as f32;
            tmp -= k as f64 * expct;
            let mut qpd = (tmp / PI) as i64;
            if qpd >= 0 {
                qpd += qpd & 1;
            } else {
                qpd -= qpd & 1;
            }
            tmp -= PI * qpd as f64;
            tmp = osamp as f64 * tmp / (2.0f32 as f64 * PI);
            tmp = k as f64 * fpb + tmp * fpb;
            self.ana_freq[k] = tmp as f32;
        }

        // the pitch of this frame: the requested ratio, or the scale's note nearest to it when snapping
        let mut pitch = self.ratio;
        self.detected = -1.0;
        if let Some(scale) = self.snap {
            let mut peak = 0usize;
            for b in 1..=half {
                if self.ana_magn[b] > self.ana_magn[peak] {
                    peak = b;
                }
            }
            let f = self.ana_freq[peak] as f64;
            if peak > 0 && self.ana_magn[peak] > 0.0 && f > 0.0 {
                let note = 69.0 + 12.0 * (f / 440.0).log2();
                let want = note + 12.0 * self.ratio.log2();
                let m = nearest_in_scale(want, &scale);
                pitch = 2f64.powf((m - note) / 12.0);
                self.detected = note as f32;
            }
        }
        self.applied = (12.0 * pitch.log2()) as f32;

        // processing: the bins of the synthesis (the original's: a bin takes the louder of the bins that land on it)
        self.syn_magn.fill(0.0);
        self.syn_freq.fill(0.0);
        for k in 0..=half {
            let index = (k as f64 / pitch) as usize;
            if index <= half {
                if self.formant {
                    self.syn_magn[k] = self.ana_magn[k];
                    self.syn_freq[k] = (self.ana_freq[index] as f64 * pitch) as f32;
                } else {
                    if self.ana_magn[index] > self.syn_magn[k] {
                        self.syn_magn[k] = self.ana_magn[index];
                        self.syn_freq[k] = (self.ana_freq[index] as f64 * pitch) as f32;
                    }
                    // empty bins take their lower neighbour
                    if self.syn_freq[k] == 0.0 && k > 0 {
                        self.syn_freq[k] = self.syn_freq[k - 1];
                        self.syn_magn[k] = self.syn_magn[k - 1];
                    }
                }
            }
        }

        // synthesis
        for k in 1..=half {
            let magn = self.syn_magn[k] as f64;
            let mut tmp = self.syn_freq[k] as f64;
            tmp -= k as f64 * fpb;
            tmp /= fpb;
            tmp = 2.0 * PI * tmp / osamp as f64;
            tmp += k as f64 * expct;
            self.sum_phase[k] = (self.sum_phase[k] as f64 + tmp) as f32;
            let phase = self.sum_phase[k];
            self.ps_in[k] = (magn * phase.cos() as f64) as f32;
            self.ps_in[n - k] = (magn * phase.sin() as f64) as f32;
        }
        self.inverse();

        // overlap-add, the output FIFO and the shifts of the buffers
        let div = (half * osamp) as f32;
        for k in 0..n {
            self.out_accum[k] += 2.0f32 * self.window[k] * self.ps_out[k] / div;
        }
        for k in 0..self.step {
            self.out_fifo[k] = self.out_accum[k];
        }
        self.out_accum.copy_within(self.step..self.step + n, 0);
        self.in_fifo.copy_within(self.step..n, 0);
    }

    /// Real forward transform into the halfcomplex order of FFTW (R2HC): bin k's real part at k, its imaginary at n-k
    fn forward(&mut self) {
        let n = self.n;
        for k in 0..n {
            self.fft.re[k] = self.ps_in[k] as f64;
            self.fft.im[k] = 0.0;
        }
        self.fft.run(false);
        for k in 0..=self.half {
            self.ps_out[k] = self.fft.re[k] as f32;
        }
        for k in 1..self.half {
            self.ps_out[n - k] = self.fft.im[k] as f32;
        }
    }

    /// Inverse of the halfcomplex order (HC2R, unnormalised as FFTW's)
    fn inverse(&mut self) {
        let (n, half) = (self.n, self.half);
        for k in 0..=half {
            self.fft.re[k] = self.ps_in[k] as f64;
            self.fft.im[k] = if k == 0 || k == half { 0.0 } else { self.ps_in[n - k] as f64 };
        }
        for k in half + 1..n {
            self.fft.re[k] = self.fft.re[n - k];
            self.fft.im[k] = -self.fft.im[n - k];
        }
        self.fft.run(true);
        for k in 0..n {
            self.ps_out[k] = self.fft.re[k] as f32;
        }
    }

    fn begin(&mut self, plan: &Plan, snap: Option<[bool; 12]>, formant: bool) {
        self.ratio = plan.ratio;
        self.snap = snap;
        self.formant = formant;
    }
}

/// The note of the scale nearest to `want` (a MIDI note, fractional), ties upwards
fn nearest_in_scale(want: f64, scale: &[bool; 12]) -> f64 {
    let base = want.round() as i64;
    let mut best = base as f64;
    let mut best_d = f64::MAX;
    for m in base - 6..=base + 6 {
        if scale[m.rem_euclid(12) as usize] {
            let d = (m as f64 - want).abs();
            if d < best_d - 1e-12 {
                best_d = d;
                best = m as f64;
            }
        }
    }
    best
}

/// A complex FFT in f64 (radix 2), in place: `re` and `im` are its arrays
struct Fft {
    n: usize,
    rev: Vec<usize>,
    cos: Vec<f64>,
    sin: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
}

impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let cos = (0..n / 2).map(|k| (2.0 * PI * k as f64 / n as f64).cos()).collect();
        let sin = (0..n / 2).map(|k| (2.0 * PI * k as f64 / n as f64).sin()).collect();
        Self { n, rev, cos, sin, re: vec![0.0; n], im: vec![0.0; n] }
    }

    /// Forward (exp(-i)) or inverse (exp(+i)), unnormalised
    fn run(&mut self, inverse: bool) {
        let n = self.n;
        for i in 0..n {
            let j = self.rev[i];
            if i < j {
                self.re.swap(i, j);
                self.im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let stride = n / len;
            for start in (0..n).step_by(len) {
                for j in 0..half {
                    let c = self.cos[j * stride];
                    let s = if inverse { self.sin[j * stride] } else { -self.sin[j * stride] };
                    let a = start + j;
                    let b = a + half;
                    let tr = self.re[b] * c - self.im[b] * s;
                    let ti = self.re[b] * s + self.im[b] * c;
                    self.re[b] = self.re[a] - tr;
                    self.im[b] = self.im[a] - ti;
                    self.re[a] += tr;
                    self.im[a] += ti;
                }
            }
            len <<= 1;
        }
    }
}

/// The TAP pitch shifter (tap_pitch.c): the ring of `2 * PM_BUFLEN * rate / 192000` samples, three taps on a phase
/// modulation of 6 Hz, each a cosine-weighted crossfade, the dry tap at the depth.
const PM_BUFLEN: u64 = 16_027;
const COS_TABLE: usize = 1024;
const PM_FREQ: f32 = 6.0;
/// The low latency mode's mean age of the taps, samples at 48 kHz
const LOW_TAP_LATENCY: u64 = 2048;
const ROOT_12_2: f32 = 1.059_463_094;

struct Tap {
    ring: Vec<f32>,
    buflen: usize,
    pos: usize,
    phase: f32,
    cos_table: Vec<f32>,
    sample_rate: u64,
    /// The block's plan: the taps' depth, the signs and the levels
    block_phase: f32,
    depth: f32,
    sign: f32,
    dry: f32,
    wet: f32,
    half: f32,
    /// LOW LATENCY: the taps read nearer the write head, at a fixed mean age (`LOW_TAP_LATENCY`)
    low: bool,
    /// what the low latency mode adds to the taps' read offset (0 when off), and the dry tap's offset
    shift: f32,
    dry_at: usize,
}

impl Tap {
    fn new(sample_rate: u64, low: bool) -> Self {
        let buflen = (2 * PM_BUFLEN * sample_rate / 192_000) as usize;
        // (the original's cosf of a double argument: rounded to float first, then the float cosine)
        let cos_table = (0..COS_TABLE)
            .map(|i| (((i as f32 * 2.0f32) as f64 * PI / COS_TABLE as f64) as f32).cos())
            .collect();
        Self {
            ring: vec![0.0; buflen],
            buflen,
            pos: 0,
            phase: 0.0,
            cos_table,
            sample_rate,
            block_phase: 0.0,
            depth: 0.0,
            sign: 1.0,
            dry: 0.0,
            wet: 0.0,
            half: buflen as f32 / 2.0,
            low,
            shift: 0.0,
            dry_at: 0,
        }
    }

    /// The depth the block's rate gives (the taps' spread; a semitone sets the rate when it is not zero)
    fn depth_for(&self, plan: &Plan) -> (f32, f32) {
        let semitone = plan.semitone.clamp(-12.0, 12.0);
        let rate = if semitone == 0.0 {
            plan.rate.clamp(-50.0, 100.0)
        } else {
            // the original's `powf(ROOT, semitone)`: the correctly rounded power (computed in double, then rounded to
            // float: the reference's value, bit for bit)
            let power = (f64::from(semitone) * f64::from(ROOT_12_2).log2()).exp2() as f32;
            100.0 * (power - 1.0)
        };
        // (the original's `/ 100.0f`, which its -ffast-math build turns into a multiply by the float 0.01)
        let depth = self.half * (rate.abs() * 0.01).clamp(0.0, 1.0);
        (rate, depth)
    }

    fn reset(&mut self) {
        self.ring.fill(0.0);
        self.pos = 0;
        self.phase = 0.0;
    }

    fn begin(&mut self, plan: &Plan) {
        let (rate, depth) = self.depth_for(plan);
        // low latency: the sweep is read `buflen - L - depth` nearer the write head, so that its mean age is `L`; the
        // depth is held where the sweep still has its first sample ahead of the head
        let depth = if self.low { depth.min((self.low_latency() - 3) as f32) } else { depth };
        self.shift = if self.low { self.buflen as f32 - self.low_latency() as f32 - depth } else { 0.0 };
        self.dry_at = if self.low { self.buflen - self.low_latency() } else { depth as usize };
        self.depth = depth;
        self.sign = if rate > 0.0 { -1.0 } else { 1.0 };
        self.dry = db2lin(plan.dry.clamp(-90.0, 20.0));
        self.wet = 0.333_333 * db2lin(plan.wet.clamp(-90.0, 20.0));
        self.block_phase = self.phase;
    }

    /// The block's end: the phase moves on by the block's length
    fn end(&mut self) {
        self.phase += (COS_TABLE as f32 * PM_FREQ * RUN as f32) * (1.0 / self.sample_rate as f32);
        while self.phase >= COS_TABLE as f32 {
            self.phase -= COS_TABLE as f32;
        }
    }

    /// The mean age of the sweep in the low latency mode, samples: 2048 at 48 kHz (a delay of 42.7 ms, and a depth of
    /// 2045 at most: 51 % of the rate, a shift of 7 semitones up or the octave down)
    fn low_latency(&self) -> usize {
        (LOW_TAP_LATENCY * self.sample_rate / 48_000) as usize
    }

    /// The latency the TAP reports: its ring less the mean tap offset (see the header); the low latency mode's is fixed
    fn latency(&self) -> u32 {
        if self.low {
            return self.low_latency() as u32;
        }
        // (a tap at offset n returns the sample written buflen - 1 - n frames ago: the mean of the sweep is offset `depth`)
        (self.buflen as f32 - self.depth).max(1.0).round() as u32 - 1
    }

    /// The original's `read_buffer`: its unsigned arithmetic wraps (a read past the ring's end comes round to its start)
    #[inline]
    fn read(&self, n: usize) -> f32 {
        let mut m = n;
        while m.wrapping_add(self.pos) >= self.buflen {
            m = m.wrapping_sub(self.buflen);
        }
        self.ring[m.wrapping_add(self.pos)]
    }

    /// One sample; `idx` is the frame's place in its block (0 to RUN - 1)
    #[inline]
    fn step(&mut self, x: f32, idx: usize) -> f32 {
        let t = (COS_TABLE as f32 * PM_FREQ * idx as f32) * (1.0 / self.sample_rate as f32);
        let wrap = |mut p: f32| {
            while p >= COS_TABLE as f32 {
                p -= COS_TABLE as f32;
            }
            p
        };
        let phase_0 = wrap(t + self.block_phase);
        let phase_am_0 = wrap(phase_0 + (COS_TABLE / 2) as f32);
        let phase_1 = wrap(phase_0 + COS_TABLE as f32 * (1.0 / 3.0));
        let phase_am_1 = wrap(phase_1 + (COS_TABLE / 2) as f32);
        let phase_2 = wrap(phase_0 + 2.0 * COS_TABLE as f32 * (1.0 / 3.0));
        let phase_am_2 = wrap(phase_2 + (COS_TABLE / 2) as f32);

        // push: the sample goes in, the pointer moves on
        self.ring[self.pos] = x;
        self.pos += 1;
        if self.pos >= self.buflen {
            self.pos = 0;
        }

        let tap = |phase: f32| {
            let fpos = self.depth * (1.0 - self.sign * (2.0 * phase / COS_TABLE as f32 - 1.0)) + self.shift;
            let n = fpos.floor();
            let rem = fpos - n;
            let off = if n > 0.0 { n as usize } else { 0 };
            let sa = self.read(off);
            let sb = self.read(off + 1);
            (1.0 - rem) * sa + rem * sb
        };
        let v0 = tap(phase_0);
        let v1 = tap(phase_1);
        let v2 = tap(phase_2);
        let c0 = self.cos_table[phase_am_0 as usize];
        let c1 = self.cos_table[phase_am_1 as usize];
        let c2 = self.cos_table[phase_am_2 as usize];
        let dry_tap = self.read(self.dry_at);
        self.wet * ((1.0 + c0) * v0 + (1.0 + c1) * v1 + (1.0 + c2) * v2) + self.dry * dry_tap
    }
}

/// The AM pitchshifter (am_pitchshift_1433): a monotonic writer and two readers moving at the pitch over a ring; the
/// output crossfades the two readers by the sine of their distance to the writer (cubic interpolation, a gain that
/// moves every 16 samples).
const DELAY_SIZE: usize = 8192;
/// The AM's largest buffer size in the low latency mode
const LOW_AM_SIZE: f32 = 3.0;

struct Am {
    delay: Vec<f32>,
    wptr: u32,
    /// Fixed point 16.16: the reader's whole part (the signed high half) and fraction (the low half)
    rptr: i32,
    count: u32,
    last_gain: f32,
    last_inc: f32,
    last_size: i32,
    delay_mask: u32,
    delay_ofs: u32,
    om: i32,
    /// The block's gain increment (the original's local `gain_inc` is kept across blocks in `last_inc`)
    gain: f32,
    gain_inc: f32,
}

impl Am {
    fn new() -> Self {
        Self {
            delay: vec![0.0; DELAY_SIZE],
            wptr: 0,
            rptr: 0,
            count: 0,
            last_gain: 0.5,
            last_inc: 0.0,
            last_size: -1,
            delay_mask: 0xFF,
            delay_ofs: 0x80,
            om: 0,
            gain: 0.5,
            gain_inc: 0.0,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    /// The block's settings: the pitch multiplier, and the buffer size's mask and offset when the size moved
    fn begin(&mut self, plan: &Plan) {
        let mut p = plan.frequency;
        if plan.cents != 0.0 {
            p = 2f64.powf((plan.cents / 1200.0) as f64) as f32;
        }
        self.om = (p * 65536.0f32).round_ties_even() as i32;
        if plan.size != self.last_size as f32 {
            let mut size_tmp = plan.size.round_ties_even() as i32;
            if size_tmp > 7 {
                size_tmp = 5;
            } else if size_tmp < 1 {
                size_tmp = 1;
            }
            self.last_size = plan.size as i32;
            self.delay_mask = (1u32 << (size_tmp + 6)) - 1;
            self.delay_ofs = 1u32 << (size_tmp + 5);
        }
        self.gain = self.last_gain;
        self.gain_inc = self.last_inc;
    }

    fn end(&mut self) {
        self.last_gain = self.gain;
        self.last_inc = self.gain_inc;
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let mask = self.delay_mask;
        let ofs = self.delay_ofs;
        let count_was = self.count;
        self.count = count_was + 1;
        if count_was > 14 {
            self.count = 0;
            let rin = (self.rptr >> 16) as i16 as i32 as u32;
            let v = rin.wrapping_sub(self.wptr).wrapping_add(ofs / 2) & mask;
            let mut tmp = 0.5f32 * (v as f32) / (ofs as f32);
            tmp = ((PI * 2.0 * tmp as f64) as f32).sin() * 0.5 + 0.5;
            self.gain_inc = (tmp - self.gain) / 15.0;
        }
        self.gain += self.gain_inc;

        self.delay[self.wptr as usize] = x;

        let fr = (self.rptr as u32 & 0xFFFF) as f32 * 0.0000152587f32;
        let mut i = (self.rptr >> 16) as i16 as i32 as u32;
        let d = &self.delay;
        let mut out = cube(
            fr,
            d[(i.wrapping_sub(1) & mask) as usize],
            d[(i & mask) as usize],
            d[((i + 1) & mask) as usize],
            d[((i + 2) & mask) as usize],
        ) * (1.0 - self.gain);
        i = i.wrapping_add(ofs);
        out += cube(
            fr,
            d[(i.wrapping_sub(1) & mask) as usize],
            d[(i & mask) as usize],
            d[((i + 1) & mask) as usize],
            d[((i + 2) & mask) as usize],
        ) * self.gain;

        self.wptr = (self.wptr + 1) & mask;
        self.rptr = self.rptr.wrapping_add(self.om);
        let in_bits = ((self.rptr >> 16) as i16 as u32 & mask) as i16 as i32;
        self.rptr = (in_bits << 16) | (self.rptr & 0xFFFF);
        out
    }
}

/// Cubic interpolation of the original's `cube_interp` (ladspa-util.h), in its operation order
#[inline]
fn cube(fr: f32, inm1: f32, input: f32, inp1: f32, inp2: f32) -> f32 {
    input
        + 0.5f32
            * fr
            * (inp1 - inm1
                + fr * (4.0f32 * inp1 + 2.0f32 * inm1 - 5.0f32 * input - inp2
                    + fr * (3.0f32 * (input - inp1) - inm1 + inp2)))
}

/// The engine of one voice on one side
enum Engine {
    Vocoder(Box<Vocoder>),
    Tap(Box<Tap>),
    Am(Box<Am>),
}

impl Engine {
    fn new(mode: Mode, sample_rate: u64, low: bool) -> Self {
        match mode {
            Mode::Phase if low => Engine::Vocoder(Box::new(Vocoder::new(1024, 4, sample_rate as f64))),
            Mode::Hq if low => Engine::Vocoder(Box::new(Vocoder::new(2048, 8, sample_rate as f64))),
            Mode::Phase => Engine::Vocoder(Box::new(Vocoder::new(2048, 4, sample_rate as f64))),
            Mode::Hq => Engine::Vocoder(Box::new(Vocoder::new(4096, 16, sample_rate as f64))),
            Mode::Granular => Engine::Tap(Box::new(Tap::new(sample_rate, low))),
            Mode::Am => Engine::Am(Box::new(Am::new())),
        }
    }

    fn begin(&mut self, plan: &Plan, snap: Option<[bool; 12]>, formant: bool) {
        match self {
            Engine::Vocoder(v) => v.begin(plan, snap, formant),
            Engine::Tap(t) => t.begin(plan),
            Engine::Am(a) => a.begin(plan),
        }
    }

    fn end(&mut self) {
        match self {
            Engine::Vocoder(_) => {}
            Engine::Tap(t) => t.end(),
            Engine::Am(a) => a.end(),
        }
    }

    #[inline]
    fn step(&mut self, x: f32, idx: usize) -> f32 {
        match self {
            Engine::Vocoder(v) => v.step(x),
            Engine::Tap(t) => t.step(x, idx),
            Engine::Am(a) => a.step(x),
        }
    }

    fn reset(&mut self) {
        match self {
            Engine::Vocoder(v) => v.reset(),
            Engine::Tap(t) => t.reset(),
            Engine::Am(a) => a.reset(),
        }
    }

    /// The delay the engine really has, measured on a noise burst at no shift: the vocoder's whole frame, the AM's whole
    /// ring offset (the numbers the LADSPA originals report are `n - n / overlap` and half the offset: short of it), the
    /// TAP's ring less the mean offset of its taps and the one frame of the write. The unit reports these, off or on
    fn true_latency(&self) -> u32 {
        match self {
            Engine::Vocoder(v) => v.n as u32,
            Engine::Tap(t) => t.latency(),
            Engine::Am(a) => a.delay_ofs,
        }
    }

    /// The shift the block's plan makes, in semitones (for the live frame)
    fn shift(&self, plan: &Plan) -> f32 {
        match self {
            Engine::Vocoder(v) => v.applied,
            Engine::Tap(t) => {
                let (rate, _) = t.depth_for(plan);
                let semitone = plan.semitone.clamp(-12.0, 12.0);
                if semitone == 0.0 { 12.0 * (1.0 + rate / 100.0).max(1e-6).log2() } else { semitone }
            }
            Engine::Am(_) => 12.0 * plan.frequency.max(1e-6).log2() + plan.cents / 100.0,
        }
    }
}

/// The unit: one engine per voice and side; the sides are the pair's two sides (a mono channel feeds both)
struct Pitch {
    knobs: Knobs<KNOBS>,
    mode: Mode,
    /// Per side: the first voice and the second
    voices: [[Engine; 2]; 2],
    scale: &'static [u8],
    /// The frames since the build (the settings' grid)
    pos: u64,
    latency: u32,
    shown: [f32; 3],
    peak: f32,
    /// LOW LATENCY
    low: bool,
}

impl Pitch {
    fn new(knobs: Knobs<KNOBS>, mode: Mode, scale_is_minor: bool, sample_rate: u64, low: bool) -> Self {
        let scale: &'static [u8] = if scale_is_minor { &MINOR } else { &MAJOR };
        let voices = [
            [Engine::new(mode, sample_rate, low), Engine::new(mode, sample_rate, low)],
            [Engine::new(mode, sample_rate, low), Engine::new(mode, sample_rate, low)],
        ];
        let mut unit = Self {
            knobs,
            mode,
            voices,
            scale,
            pos: 0,
            latency: 0,
            shown: [0.0, -1.0, 0.0],
            peak: 0.0,
            low,
        };
        unit.begin_block();
        unit.latency = unit.voices[0][0].true_latency();
        unit
    }

    /// The plan of a voice from the knobs (voice 0: the mode's own interval; voice 1: the second interval)
    fn plan(&self, voice: usize) -> Plan {
        let k = &self.knobs;
        // (the AM's grain, held at 3 in the low latency mode)
        let size = if self.low { k.get(BUFFER).min(LOW_AM_SIZE) } else { k.get(BUFFER) };
        let plan = if voice == 0 {
            Plan {
                ratio: k.get(RATIO) as f64,
                semitone: k.get(SEMITONE),
                rate: k.get(RATE),
                dry: k.get(DRY),
                wet: k.get(WET),
                frequency: k.get(FREQUENCY),
                cents: k.get(CENTS),
                size,
            }
        } else {
            let second = k.get(SECOND);
            let f = 2f64.powf(second as f64 / 12.0);
            Plan {
                ratio: f,
                semitone: second,
                rate: k.get(RATE),
                dry: k.get(DRY),
                wet: k.get(WET),
                frequency: f as f32,
                cents: 0.0,
                size,
            }
        };
        plan
    }

    /// The scale as the snap wants it: the twelve pitch classes, from the root
    fn snap_map(&self) -> [bool; 12] {
        let root = self.knobs.get(ROOT).round().clamp(0.0, 11.0) as usize;
        let mut map = [false; 12];
        for &d in self.scale {
            map[(root + d as usize) % 12] = true;
        }
        map
    }

    /// A block's start: the settings of both voices, from the knobs (the grid of RUN frames)
    fn begin_block(&mut self) {
        let snap = if self.knobs.on(SNAP) && matches!(self.mode, Mode::Phase | Mode::Hq) {
            Some(self.snap_map())
        } else {
            None
        };
        let formant = self.knobs.on(FORMANT) && matches!(self.mode, Mode::Phase | Mode::Hq);
        for voice in 0..2 {
            let plan = self.plan(voice);
            for side in 0..2 {
                self.voices[side][voice].begin(&plan, snap, formant);
            }
            if voice == 0 {
                self.shown[2] = self.voices[0][0].shift(&plan);
            }
        }
    }
}

impl Effect for Pitch {
    /// The unit's own delay at its settings (see the header): the host keeps the dry side of its wet/dry mix in step
    fn latency(&self) -> u32 {
        self.latency
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let voice2 = self.knobs.on(VOICE2);
        let level2 = db2lin(self.knobs.get(LEVEL2));
        for frame in frames.iter_mut() {
            let idx = (self.pos % RUN) as usize;
            if idx == 0 {
                self.begin_block();
            }
            for side in 0..2 {
                let x = frame[side];
                let [first, second] = &mut self.voices[side];
                let mut y = first.step(x, idx);
                if voice2 {
                    y += level2 * second.step(x, idx);
                }
                frame[side] = y;
                self.peak = self.peak.max(y.abs());
            }
            if idx as u64 == RUN - 1 {
                for side in 0..2 {
                    for voice in 0..2 {
                        self.voices[side][voice].end();
                    }
                }
            }
            self.pos += 1;
        }
        if let Engine::Vocoder(v) = &self.voices[0][0] {
            self.shown[1] = v.detected;
        }
        self.shown[0] = self.peak;
        self.peak = 0.0;
    }

    fn reset(&mut self) {
        for side in &mut self.voices {
            for e in side.iter_mut() {
                e.reset();
            }
        }
        self.pos = 0;
        self.peak = 0.0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.mode != self.mode || old.low != self.low {
            return false;
        }
        std::mem::swap(&mut self.voices, &mut old.voices);
        self.pos = old.pos;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.shown);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = match view.choice("mode", mode_from_key)? as usize {
        0 => Mode::Phase,
        1 => Mode::Hq,
        2 => Mode::Granular,
        _ => Mode::Am,
    };
    let minor = view.choice("scale", scale_from_key)? > 0.5;
    let rate = u64::from(cx.spec.sample_rate);
    let low = low_latency::read(state)?;
    EffectProcessor::build(cx, || Ok(Pitch::new(knobs, mode, minor, rate, low)))
}

