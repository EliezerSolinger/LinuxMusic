//! Calf Analyzer: a measuring instrument. The audio passes through untouched (bit for bit, both sides); what the unit
//! makes is its live frame: the levels and clip lights of the two sides, the spectrum analysis Calf draws in its
//! screen (the FFT of each side, averaged, held, smoothed or frozen, in the eleven modes), and the goniometer's samples.
//! Ported from Calf's `analyzer_audio_module` (`modules_tools.cpp`, "ANALYZER by Markus Schmidt and Christian Holschuh";
//! the parameters from `metadata.cpp`, `analyzer_metadata`) and its `analyzer` class (`analyzer.cpp`, with
//! `calf/analyzer.h`: "Calf Analyzer FFT Library"), whose draw code runs here at each paint, as Calf's does.
//!
//! Threads, as the Spectrum Analyzer's: the audio thread copies the frames into a lock-free ring (only while the window
//! is open: nothing is copied for half a second after its last frame was asked for), and keeps the levels, the clip
//! lights and the goniometer itself (its phase buffer is Calf's, filled per frame). A worker does the analysis: it
//! drains the ring into Calf's FFT buffer (`process`), and at each paint, 60 times a second when frames came in, runs
//! the draw for the four subindexes (or the moving graphs, in the spectralizer modes), and hands the result to the
//! audio side through a triple buffer. The audio thread allocates, locks and waits for nothing; the worker ends when
//! the processor is dropped.
//!
//! The analysis (Calf's `analyzer`, as it is written, with the defects noted below):
//! - each frame of the FFT buffer is kept as Calf keeps it: a ring of [`FFT_RING`] floats (L and R interleaved), the
//!   newest pair written at `fpos`. Each FFT (every `16 - speed` paints) takes the last `accuracy` frames, windowed by
//!   Calf's Hamming (`0.54 - 0.46 cos`) and then by the Windowing choice, into the mode's input (L, R, their mean, or
//!   the sides swapped), and transforms it. Accuracy is the FFT's size: `2^(7 + accuracy)` points (512 to 32768).
//! - the spectrum is the magnitude of each bin, `|X[k]| = hypot(Re X[k], Im X[k])`. Calf packs its real transform
//!   (`execute_r2r`: the real parts at k, the imaginary parts at `N - 1 - k`) and draws `fabs` of the real part alone, so
//!   its curve followed the phase of the signal (a steady sine's peak came and went with the frame it fell on): that is
//!   a defect in a measuring instrument, fixed here. Above Nyquist the bins are the mirror of the magnitudes.
//! - the post-FFT processing per drawn bin (Normalized, Average, Additive, Denoised Peaks; the difference of the
//!   Stereo Difference mode), the falling and the smoothing of the averages (per paint, `1 / speed` of the way), the
//!   hold (the largest magnitude seen since the last reset) and the freeze (the last values drawn), as Calf's `draw`.
//! - the points: `POINTS` columns, the frequency of column i is `20 * 1000^(i / POINTS)` Hz (Calf's `points`: a screen's
//!   width there; the frame has a fixed width here, and the face maps it to the screen's width). The linear axis
//!   (Scale Linear, or the splines view) takes the bins of Calf's `lintrans` columns apart, as Calf does.
//! - the values are Calf's `dB_grid`: `log(amp) / log(resolution) + offset`, with `resolution` and `offset` from the
//!   Analyzer Level and the mode, as `params_changed` gives them. A point Calf leaves unset (an infinity in its drawing)
//!   is an infinity in the frame: the face draws nothing there.
//!
//! Defects of Calf fixed here (each one changes what the screen shows, none the audio):
//! - the spectrum's magnitude (see above): the real part alone, which followed the signal's phase;
//! - the windows: Calf's Hamming, von Hann and Blackman formulas divide integers (`2 / points` is 0), so a Hamming and a
//!   von Hann window were the rectangular one, and its windows were written for the screen's point count, not the FFT's
//!   length. The port uses the textbook formulas of the names, on the FFT's length `N` (the window's last index is
//!   `N - 1`), with the centres of the symmetric windows at `(N - 1) / 2` (not an integer division). Blackman-Nuttall
//!   takes its standard coefficient (0.3635819, Calf's 0.3653819 is a misprint). The Blackman uses its standard
//!   coefficients (0.42, 0.5, 0.08); Calf's `- 1` inside the cosines (radians) is not kept.
//! - a silent side's 0/0 (the smoothing ratio of an empty bin, the difference's sign of two equal sides) is read as 1
//!   (no change, and the difference's sign as +1): Calf's NaN stayed in the smoothing until a reset.
//! - the clip lights: Calf lights a clip for positive peaks only, and its hold is `srate / 8` frames decremented by the
//!   block's length at each frame (a flash of about 23 frames at a block of 256); the port lights for both signs and
//!   holds `srate / 8` frames decremented by one per frame (125 ms, as Calf's constant means).
//! - the goniometer's fade: Calf's phase graph passes the fade 0.6 whatever the Gonio Fade knob says; the port passes the
//!   knob (the Gonio Fade of the port's parameters).
//!
//! Meters (Calf's `meter_L`, `meter_R`, `clip_L`, `clip_R`): the last sample of the block of each side (a signed level,
//! linear), and the clip light of each side (1 while lit).
//!
//! The live frame, little-endian `f32`s, the whole frame [`FRAME_FLOATS`] of them (the header, the series, the
//! goniometer):
//! - 0: meter_L (the last sample of the block, linear); 1: meter_R; 2: clip_L (1 while lit, 0 otherwise); 3: clip_R;
//! - 4: [`POINTS`] (the columns of each series; each series has `POINTS + 1` values, column 0 to `POINTS`);
//! - 5: the FFT's size, the accuracy's `N` (0 until the first FFT); 6: the sample rate; 7: the Analyzer Mode's index
//!   (Calf's `analyzer_mode`, 0 to 10);
//! - 8 to 11: whether series 0 to 3 is drawn (1 or 0: a series Calf does not draw in this mode or while the display is
//!   off is 0 and all infinite); 12 to 15: the line graph's mode of series 0 to 3 as Calf sets it (2, 3, 4 or 0, see
//!   Calf's `get_graph`; -1 for the moving graphs of the spectralizer modes, drawn as bars from the bottom);
//! - 16 + s * (POINTS + 1) + column, for s in 0..4 and column in 0..=POINTS: the series s, Calf's `data` values as
//!   Calf's `draw` writes them (`dB_grid` positions; infinite where no point is drawn). Series 0 is the left channel (the
//!   average in modes 0 and 6, the right in modes 2 and 8), series 1 the right one, series 2 and 3 the held values of
//!   the left and the right (Calf's hold, drawn when Analyzer Hold is on). In mode 10 the left and the right are the two
//!   halves of series 0 (column `i / 2` for the left, `POINTS / 2 + i / 2` for the right). Each series' colour, where
//!   Calf sets one, is [`paint_color`];
//! - then, at `G = 16 + 4 * (POINTS + 1)`: G: the goniometer's ring length (`plength`: the floats written so far, up to the
//!   ring's size, after which the whole ring is in use), G + 1: its write position (`ppos`: the next pair goes at ppos,
//!   so the newest pair is at ppos - 2, mod the ring's size), G + 2: the ring's size (the floats of the buffer used:
//!   `2 * (srate / 30)`, rounded down to an even number, at most [`GONIO_MAX`]), G + 3: the Gonio Mode's
//!   index (0 to 4), G + 4: Gonio Fade Active (1 or 0), G + 5: Gonio Fade (the knob, 0 to 1), G + 6: Gonio Accuracy (1 to
//!   5), G + 7: Gonio Display (1 or 0);
//! - at `G + 8`: the goniometer's ring: [`GONIO_MAX`] floats, left and right interleaved (Calf's `phase_buffer`:
//!   `L / max(0.25, envelope)` and `R / max(0.25, envelope)`, the envelope of the larger side with a fast attack and a
//!   release of 2 s to -40 dB, times sqrt 2). The ring's last two floats are never written (Calf's `ppos %= size - 2`).
//!
//! Calf's copyright (the sources ported: `modules_tools.cpp`, "Calf DSP plugin pack, Assorted plugins", and
//! `analyzer.cpp`, "Calf Analyzer FFT Library"): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt, Thor Harald
//! Johansen; Copyright (C) 2007-2013 Krzysztof Foltman, Markus Schmidt, Christian Holschuh and others. LGPL-2.1-or-later,
//! ported to Rust; distributed under the program's GPL-2.0-or-later.

use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use lm_base::{Error, Result};
use lm_dsp::fft::{Complex, RealFft};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-analyzer";

/// The columns of each series (Calf's `points`: the screen's width there, a fixed count here)
pub const POINTS: usize = 256;
/// The series of the frame (Calf's subindexes 0 to 3)
pub const SERIES: usize = 4;
/// The header: the meters, the sizes and the flags (see the header)
pub const HEADER: usize = 16;
/// The goniometer's header and the ring's largest size
pub const GONIO_HEADER: usize = 8;
pub const GONIO_MAX: usize = 8192;
/// The worker's part of the frame: the header and the series
pub const ANALYSIS_FLOATS: usize = HEADER + SERIES * (POINTS + 1);
/// The whole frame
pub const FRAME_FLOATS: usize = ANALYSIS_FLOATS + GONIO_HEADER + GONIO_MAX;

/// Calf's `max_fft_buffer_size`: the ring of the FFT's input (floats, L and R interleaved)
const FFT_RING: usize = 1 << 16;
/// Calf's `max_fft_cache_size`: the largest FFT (2^15 points)
const MAX_FFT: usize = 1 << 15;
/// The frames the ring holds: a bit over a second at 48 kHz
const RING_FRAMES: usize = 65_536;
/// How long the audio side goes on feeding the worker after the window's last frame was asked for
const WINDOW_GRACE_SECONDS: f32 = 0.5;
/// The paints per second (the rate of Calf's GUI)
const PAINT_HZ: f64 = 60.0;

/// The parameters (Calf's names, metadata.cpp's defaults), in the order of the schema's params
const P_LEVEL: usize = 0;
const P_ACCURACY: usize = 1;
const P_SPEED: usize = 2;
const P_DISPLAY: usize = 3;
const P_HOLD: usize = 4;
const P_FREEZE: usize = 5;
const P_GONIO_USE_FADE: usize = 6;
const P_GONIO_FADE: usize = 7;
const P_GONIO_ACCURACY: usize = 8;
const P_GONIO_DISPLAY: usize = 9;
const N_PARAMS: usize = 10;

const KEYS: [&str; N_PARAMS] = [
    "analyzer_level",
    "analyzer_accuracy",
    "analyzer_speed",
    "analyzer_display",
    "analyzer_hold",
    "analyzer_freeze",
    "gonio_use_fade",
    "gonio_fade",
    "gonio_accuracy",
    "gonio_display",
];

/// Calf's choices, in its order (the keys are the texts in lower case, without the punctuation: the face reads them so)
const MODE_KEYS: [&str; 11] = [
    "analyzer_average",
    "analyzer_left",
    "analyzer_right",
    "analyzer_stereo",
    "stereo_image",
    "stereo_difference",
    "spectralizer_average",
    "spectralizer_left",
    "spectralizer_right",
    "spectralizer_colored_stereo",
    "spectralizer_parallel_stereo",
];
const SCALE_KEYS: [&str; 2] = ["logarithmic", "linear"];
const POST_KEYS: [&str; 4] = ["normalized", "average", "additive", "denoised_peaks"];
const VIEW_KEYS: [&str; 3] = ["bars", "lines", "cubic_splines"];
const SMOOTH_KEYS: [&str; 3] = ["off", "falling", "transition"];
const WINDOW_KEYS: [&str; 12] = [
    "rectangular",
    "hamming",
    "von_hann",
    "blackman",
    "blackman_harris",
    "blackman_nuttall",
    "sine",
    "lanczos",
    "gauß",
    "bartlett",
    "triangular",
    "bartlett_hann",
];
const GONIO_KEYS: [&str; 5] = ["small_dots", "medium_dots", "big_dots", "fields", "lines_high_cpu"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-analyzer.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_FLOATS * 4 }),
    build,
    tests: lm_plugin::TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:calf-analyzer", 1)
        .param(ParamSpec::new(KEYS[P_LEVEL], 0.5, 2.0, 1.25))
        .param(ParamSpec::new(KEYS[P_ACCURACY], 2.0, 8.0, 7.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_SPEED], 1.0, 15.0, 15.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_DISPLAY], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_HOLD], 0.0, 1.0, 0.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_FREEZE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_GONIO_USE_FADE], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_GONIO_FADE], 0.0, 1.0, 0.5))
        .param(ParamSpec::new(KEYS[P_GONIO_ACCURACY], 1.0, 5.0, 4.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[P_GONIO_DISPLAY], 0.0, 1.0, 1.0).scale(Scale::Stepped));
    s = s
        .field(FieldSpec::choice("analyzer_mode", &MODE_KEYS, MODE_KEYS[0]))
        .field(FieldSpec::choice("analyzer_scale", &SCALE_KEYS, SCALE_KEYS[0]))
        .field(FieldSpec::choice("analyzer_post", &POST_KEYS, POST_KEYS[0]))
        .field(FieldSpec::choice("analyzer_view", &VIEW_KEYS, VIEW_KEYS[1]))
        .field(FieldSpec::choice("analyzer_smoothing", &SMOOTH_KEYS, SMOOTH_KEYS[1]))
        .field(FieldSpec::choice("analyzer_windowing", &WINDOW_KEYS, WINDOW_KEYS[2]))
        .field(FieldSpec::choice("gonio_mode", &GONIO_KEYS, GONIO_KEYS[1]));
    vec![s]
}

/// The choices fixed when the processor is built (a change of one builds another: the analysis starts again)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Choices {
    mode: usize,
    scale: usize,
    post: usize,
    view: usize,
    smoothing: usize,
    windowing: usize,
    gonio_mode: usize,
}

fn index_of(keys: &[&str], key: &str) -> Option<usize> {
    keys.iter().position(|k| *k == key)
}

/// Calf's `set_source_rgba` of a series, where Calf sets one (the other series keep the screen's colour): the colour of
/// the line graph's series in the modes below 6, and of the moving graphs' two curves in mode 9
pub fn paint_color(series: usize, mode: usize) -> Option<[f32; 4]> {
    if (series == 1 && mode < 3) || (series > 1 && mode == 4) {
        return Some([0.15, 0.2, 0.0, 0.2]);
    }
    match (series, mode) {
        (0, 3) => Some([0.25, 0.10, 0.0, 0.33]),
        (1, 3) => Some([0.05, 0.25, 0.0, 0.33]),
        (2, 3) => Some([0.45, 0.30, 0.2, 0.2]),
        (3, 3) => Some([0.25, 0.45, 0.2, 0.2]),
        (1, 9) => Some([0.35, 0.1, 0.0, 0.4]),
        (0, 9) => Some([0.15, 0.35, 0.0, 0.4]),
        _ => None,
    }
}

/// Calf's `dB_grid`: the log of the amplitude in the resolution's base, plus the offset
#[inline]
fn db_grid(amp: f32, res: f32, ofs: f32) -> f32 {
    amp.ln() * (1.0 / res.ln()) + ofs
}

/// A point of the frame: a value that is not finite is no point (the face draws nothing there)
#[inline]
fn point(v: f32) -> f32 {
    if v.is_finite() { v } else { f32::INFINITY }
}

/// The smoothing's factor: 0/0 (a silent bin) and the like are read as 1 (no change)
#[inline]
fn ratio_or_one(v: f32) -> f32 {
    if v.is_finite() { v } else { 1.0 }
}

/// The goniometer's release: Calf's `exp(log(0.01) / (2000 * srate * 0.001))` (the envelope falls 40 dB in 2 s)
fn release_of(srate: u32) -> f32 {
    (((0.01f64).ln()) / (2000.0 * f64::from(srate) * 0.001)).exp() as f32
}

/// Calf's analysis window of point `i` of an `n`-point FFT (`kind` is the Windowing choice's index). The formulas of the
/// names, on the FFT's length: see the header for what Calf wrote and what the port keeps.
fn window(kind: usize, i: usize, n: usize) -> f32 {
    let x = i as f32;
    let m = (n - 1) as f32;
    let tau = 2.0 * PI;
    match kind {
        1 => 0.54 - 0.46 * (tau * x / m).cos(),
        2 => 0.5 * (1.0 - (tau * x / m).cos()),
        3 => 0.42 - 0.5 * (tau * x / m).cos() + 0.08 * (2.0 * tau * x / m).cos(),
        4 => {
            0.35875 - 0.48829 * (tau * x / m).cos() + 0.14128 * (2.0 * tau * x / m).cos()
                - 0.01168 * (3.0 * tau * x / m).cos()
        }
        5 => {
            0.3635819 - 0.4891775 * (tau * x / m).cos() + 0.1365995 * (2.0 * tau * x / m).cos()
                - 0.0106411 * (3.0 * tau * x / m).cos()
        }
        6 => (PI * x / m).sin(),
        7 => {
            let t = 2.0 * x / m - 1.0;
            if t == 0.0 { 1.0 } else { (PI * t).sin() / (PI * t) }
        }
        8 => {
            let z = (x - m / 2.0) / (0.4 * m / 2.0);
            (-0.5 * z * z).exp()
        }
        9 => (2.0 / m) * (m / 2.0 - (x - m / 2.0).abs()),
        10 => {
            let nf = n as f32;
            (2.0 / nf) * (2.0 / nf - (x - m / 2.0).abs())
        }
        11 => 0.62 - 0.48 * (x / m - 0.5).abs() - 0.38 * (tau * x / m).cos(),
        _ => 1.0,
    }
}

/// The magnitude of each bin of the FFT (the fix of Calf's packing, see the header): `out[k] = |X[k]|` for `k <= N / 2`,
/// and the mirror `out[N - k] = |X[k]|` above Nyquist
fn pack(bins: &[Complex], n: usize, out: &mut [f32]) {
    let half = n / 2;
    for k in 0..=half {
        out[k] = bins[k].re.hypot(bins[k].im);
    }
    for k in 1..half {
        out[n - k] = out[k];
    }
}

/// The settings the worker reads at each paint (from the knobs and the choices)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    level: f32,
    accuracy: i32,
    speed: i32,
    hold: i32,
    freeze: i32,
    display: bool,
}

/// Calf's `analyzer` class: the FFT buffer, the FFT's buffers and the draw. Single-threaded: the worker owns it.
struct Spectrum {
    srate: u32,
    choices: Choices,
    /// Calf's `_resolution`, `_offset` (from the Analyzer Level and the mode, as `params_changed` computes them)
    resolution: f32,
    offset: f32,
    /// Calf's `_accuracy` (the FFT's size) and its parameter `_acc` (-1 before the first set)
    accuracy: usize,
    acc: i32,
    hold: i32,
    freeze: i32,
    speed: i32,
    /// Calf's `_smooth` (mutable: a difference is always smoothed as 2)
    smooth: i32,
    recreate_plan: bool,
    sanitize: bool,
    lintrans: i32,
    phase_drawn: i32,
    fpos: usize,
    fft_buffer: Vec<f32>,
    fft_in: [Vec<f32>; 2],
    fft_out: [Vec<f32>; 2],
    smooth_buf: [Vec<f32>; 2],
    delta: [Vec<f32>; 2],
    hold_buf: [Vec<f32>; 2],
    freeze_buf: [Vec<f32>; 2],
    fft: Option<RealFft>,
    bins: Vec<Complex>,
    /// Calf's `data` of each subindex (persistent, as the screen's buffer is)
    series: [Vec<f32>; SERIES],
    drawn: [bool; SERIES],
    graph_mode: [i32; SERIES],
}

impl Spectrum {
    fn new(srate: u32, choices: Choices) -> Spectrum {
        let zeros = || vec![0.0f32; MAX_FFT];
        Spectrum {
            srate,
            choices,
            resolution: -1.0,
            offset: -1.0,
            accuracy: 0,
            acc: -1,
            hold: -1,
            freeze: -1,
            speed: 15,
            smooth: choices.smoothing as i32,
            recreate_plan: true,
            sanitize: true,
            lintrans: -1,
            phase_drawn: 0,
            fpos: 0,
            fft_buffer: vec![0.0; FFT_RING],
            fft_in: [zeros(), zeros()],
            fft_out: [zeros(), zeros()],
            smooth_buf: [zeros(), zeros()],
            delta: [zeros(), zeros()],
            hold_buf: [zeros(), zeros()],
            freeze_buf: [zeros(), zeros()],
            fft: None,
            bins: Vec::new(),
            series: std::array::from_fn(|_| vec![f32::INFINITY; POINTS + 1]),
            drawn: [false; SERIES],
            graph_mode: [-1; SERIES],
        }
    }

    /// Calf's `analyzer::set_params` and the `params_changed` of the module: the knobs as they are now
    fn set_params(&mut self, s: &Settings) {
        self.speed = s.speed;
        self.freeze = s.freeze;
        let mode = self.choices.mode;
        let level = s.level;
        let (resolution, offset) = match mode {
            4 => (64f32.powf(level * 1.75), 1.0),
            5 => {
                let offset = if level > 1.0 { 1.0 + (level - 1.0) / 4.0 } else { level };
                (64f32.powf(2.0 * offset), offset)
            }
            _ => (64f32.powf(level), 0.75),
        };
        if resolution != self.resolution || offset != self.offset {
            self.resolution = resolution;
            self.offset = offset;
        }
        if s.accuracy != self.acc {
            self.accuracy = 1usize << (7 + s.accuracy as usize);
            self.acc = s.accuracy;
            self.recreate_plan = true;
        }
        if s.hold != self.hold {
            self.hold = s.hold;
            self.sanitize = true;
        }
    }

    /// Calf's FFT buffer is kept when the window is open and the analysis runs; a reset forgets the sound (the
    /// buffer and the averages), not the freeze (the user's capture)
    fn clear(&mut self) {
        self.fft_buffer.fill(0.0);
        self.fpos = 0;
        self.sanitize = true;
        self.phase_drawn = 0;
    }

    /// Calf's `analyzer::process`: one frame into the FFT buffer
    fn process(&mut self, l: f32, r: f32) {
        self.fft_buffer[self.fpos] = l;
        self.fft_buffer[self.fpos + 1] = r;
        self.fpos += 2;
        self.fpos %= FFT_RING - 2;
    }

    /// The lintrans of Calf's `draw`: the columns of the linear axis, the bins of which are taken apart
    fn compute_lintrans(&self, points: usize) -> i32 {
        let acc = self.accuracy as f32;
        let sr = self.srate as f32;
        let lt = (points as f32 * ((20.0 + 2.0 * sr / acc) / 20.0).ln() / 1000f32.ln()) as i32;
        let lt = lt.max(1);
        let pts = points as i32;
        let sum = lt as f32 + (pts % lt) as f32 / ((pts / lt).max(1) as f32).floor();
        (sum as i32) / 2
    }

    /// Calf's `do_fft` (for the first subindex): the FFT's input from the buffer when the speed says so, the holds
    /// updated; `true` when the FFT was done
    fn do_fft(&mut self) -> bool {
        if self.recreate_plan {
            self.lintrans = -1;
            self.recreate_plan = false;
            self.sanitize = true;
            let n = self.accuracy;
            self.fft = Some(RealFft::new(n));
            self.bins = vec![Complex::ZERO; n / 2 + 1];
        }
        if self.sanitize {
            for v in [&mut self.fft_in, &mut self.fft_out, &mut self.hold_buf, &mut self.smooth_buf, &mut self.delta] {
                for ch in v.iter_mut() {
                    ch.fill(0.0);
                }
            }
            self.phase_drawn = 0;
            self.sanitize = false;
        }
        let speed_div = 16 - self.speed;
        // a difference is always smoothed (Calf: there is no falling for it)
        if self.choices.mode == 5 && self.smooth != 0 {
            self.smooth = 2;
        }
        let mut fftdone = false;
        if self.phase_drawn % speed_div == 0 {
            let n = self.accuracy;
            let mode = self.choices.mode;
            for i in 0..n {
                let fp = (self.fpos as i64 - 2 * n as i64 + 2 * i as i64).rem_euclid(FFT_RING as i64) as usize;
                let mut l = self.fft_buffer[fp];
                let mut r = self.fft_buffer[fp + 1];
                // Calf's Hamming on every input, then the window of the choice (its length is the FFT's)
                let win = 0.54 - 0.46 * (2.0 * PI * i as f32 / n as f32).cos();
                l *= win;
                r *= win;
                let f = window(self.choices.windowing, i, n);
                l *= f;
                if mode > 2 {
                    r *= f;
                }
                let (vl, vr) = match mode {
                    0 | 6 => ((l + r) / 2.0, (l + r) / 2.0),
                    2 | 8 => (r, l),
                    _ => (l, r),
                };
                self.fft_in[0][i] = vl;
                self.fft_in[1][i] = vr;
                if self.smooth == 2 {
                    self.smooth_buf[0][i] = self.fft_out[0][i];
                    self.smooth_buf[1][i] = self.fft_out[1][i];
                }
                if self.smooth == 1 {
                    if self.smooth_buf[0][i] < self.fft_out[0][i].abs() {
                        self.smooth_buf[0][i] = self.fft_out[0][i].abs();
                        self.delta[0][i] = 1.0;
                    }
                    if self.smooth_buf[1][i] < self.fft_out[1][i].abs() {
                        self.smooth_buf[1][i] = self.fft_out[1][i].abs();
                        self.delta[1][i] = 1.0;
                    }
                }
                if self.fft_out[0][i].abs() > self.hold_buf[0][i] {
                    self.hold_buf[0][i] = self.fft_out[0][i].abs();
                }
                if self.fft_out[1][i].abs() > self.hold_buf[1][i] {
                    self.hold_buf[1][i] = self.fft_out[1][i].abs();
                }
            }
            let fft = self.fft.as_mut().expect("the FFT is made with its size");
            fft.forward(&self.fft_in[0][..n], &mut self.bins);
            pack(&self.bins, n, &mut self.fft_out[0][..n]);
            if mode >= 3 {
                fft.forward(&self.fft_in[1][..n], &mut self.bins);
                pack(&self.bins, n, &mut self.fft_out[1][..n]);
            }
            self.phase_drawn = 0;
            fftdone = true;
        }
        self.phase_drawn += 1;
        fftdone
    }

    /// Calf's `analyzer::draw`: the points of one subindex into `data` (`points + 1` of them)
    fn draw(&mut self, sub: usize, data: &mut [f32], points: usize, fftdone: bool) {
        let mode = self.choices.mode;
        let view = self.choices.view;
        let scale = self.choices.scale;
        let post = self.choices.post;
        let speed_div = 16 - self.speed;
        let mut iter = 0usize;
        let mut cur = 1usize;
        let mut last: i64 = -1;
        let mut posneg = 1f32;
        if self.lintrans < 0 && self.srate != 0 {
            self.lintrans = self.compute_lintrans(points);
        }
        let lt = self.lintrans.max(1) as usize;
        let acc = self.accuracy as f32;
        let srate = self.srate as f32;
        for i in 0..=points {
            let freq = 20.0f32 * 1000f32.powf(i as f32 / points as f32);
            if scale != 0 || view == 2 {
                if (i % lt == 0 && points - i > lt) || i == points - 1 {
                    cur = ((freq * acc / srate).floor() as usize).max(1);
                }
            } else {
                cur = ((freq * acc / srate).floor() as usize).max(1);
            }
            if cur > iter && self.srate != 0 {
                if fftdone && i != 0 {
                    // Calf's post-processing of the bins the point covers (its last value is zero at this point: the
                    // denoise's own bin is not counted)
                    let lastout = [0f32; 2];
                    match mode {
                        5 => {
                            let diff = self.fft_out[0][cur].abs() - self.fft_out[1][cur].abs();
                            posneg = if diff == 0.0 { 1.0 } else { diff.abs() / diff };
                        }
                        _ => {
                            posneg = 1.0;
                            match post {
                                1 => {
                                    for j in iter + 1..cur {
                                        let (a, b) = (self.fft_out[0][j].abs(), self.fft_out[1][j].abs());
                                        self.fft_out[0][cur] += a;
                                        self.fft_out[1][cur] += b;
                                    }
                                    let span = (cur - iter) as f32;
                                    self.fft_out[0][cur] /= span;
                                    self.fft_out[1][cur] /= span;
                                }
                                2 => {
                                    for j in iter + 1..cur {
                                        let (a, b) = (self.fft_out[0][j].abs(), self.fft_out[1][j].abs());
                                        self.fft_out[0][cur] += a;
                                        self.fft_out[1][cur] += b;
                                    }
                                }
                                3 => self.denoise(cur, iter, mode, lastout),
                                _ => {}
                            }
                        }
                    }
                }
                iter = cur;
                if sub == 0 {
                    self.smooth_step(iter, fftdone, posneg, speed_div);
                }
                let (vl, vr) = self.pick(sub, iter);
                if view < 2 {
                    let res = self.resolution;
                    let ofs = self.offset;
                    match mode {
                        3 | 9 => {
                            data[i] = if sub == 0 || sub == 2 {
                                point(db_grid(vl.abs() / acc * 2.0 + 1e-20, res, ofs))
                            } else {
                                point(db_grid(vr.abs() / acc * 2.0 + 1e-20, res, ofs))
                            };
                        }
                        4 => {
                            if sub == 0 || sub == 2 {
                                let t = point(db_grid(vl.abs() / acc * 2.0 + 1e-20, res, ofs));
                                data[i] = if t < 0.0 { 0.0 } else { t };
                            } else if sub == 1 || sub == 3 {
                                let t = point(db_grid(vr.abs() / acc * 2.0 + 1e-20, res, ofs));
                                data[i] = -(if t < 0.0 { 0.0 } else { t });
                            }
                        }
                        5 => {
                            if i != 0 {
                                let mut t =
                                    point(db_grid((vl.abs() - vr.abs()).abs() / acc * 2.0 + 1e-20, res, 1.0 / ofs));
                                if t < 0.0 {
                                    t = 0.0;
                                }
                                if vl.abs() < vr.abs() {
                                    t = -t;
                                }
                                data[i] = t;
                            } else {
                                data[i] = 0.0;
                            }
                        }
                        10 => {
                            let pos1 = i / 2;
                            let pos2 = points / 2 + pos1;
                            data[pos1] = point(db_grid(vl.abs() / acc * 2.0 + 1e-20, res, ofs));
                            data[pos2] = point(db_grid(vr.abs() / acc * 2.0 + 1e-20, res, ofs));
                            last = pos1 as i64;
                        }
                        _ => {
                            data[i] = point(db_grid(vl.abs() / acc * 2.0 + 1e-20, res, ofs));
                        }
                    }
                }
            } else if view == 2 {
                // (Calf's splines are not drawn in this version: the point is an infinity)
                data[i] = f32::INFINITY;
            } else if mode != 10 {
                data[i] = f32::INFINITY;
            } else if last != (i / 2) as i64 {
                data[i / 2] = f32::INFINITY;
                data[points / 2 + i / 2] = f32::INFINITY;
            } else {
                data[i] = f32::INFINITY;
            }
        }
    }

    /// The denoise of Calf's Denoised Peaks at bin `cur` (the bins since `iter` are the point's span)
    fn denoise(&mut self, cur: usize, iter: usize, mode: usize, lastout: [f32; 2]) {
        let span = (2.0 * (cur - iter) as f32) as i32;
        let bound = 10.max(400.min(span));
        let mut var1 = [0f32; 2];
        let mut n: i32 = 0;
        for k in 0..bound as usize {
            if cur > k {
                var1[0] += self.fft_out[0][cur - k].abs();
                n += 1;
            }
            if k != 0 {
                var1[0] += self.fft_out[0][cur + k].abs();
            } else {
                var1[0] += lastout[0].abs();
            }
            if mode == 3 || mode == 4 {
                if cur > k {
                    var1[1] += self.fft_out[1][cur - k].abs();
                    n += 1;
                }
                if k != 0 {
                    var1[1] += self.fft_out[1][cur + k].abs();
                } else {
                    var1[1] += lastout[1].abs();
                }
            }
            n += 1;
        }
        let nf = n as f32;
        self.fft_out[0][cur] = 0.25 * (nf * 0.6 * self.fft_out[0][cur].abs() - var1[0]).max(1e-20);
        if mode == 3 || mode == 4 {
            self.fft_out[1][cur] = 0.25 * (nf * 0.6 * self.fft_out[1][cur].abs() - var1[1]).max(1e-20);
        }
    }

    /// The falling and the smoothing of Calf's `draw` for the bin `iter` (subindex 0; the right channel's too in the
    /// stereo modes)
    fn smooth_step(&mut self, iter: usize, fftdone: bool, posneg: f32, speed_div: i32) {
        let mode = self.choices.mode;
        let (fdelta, ffactor) = if mode > 5 && mode < 11 { (0.99f32, 50f32) } else { (0.91f32, 2000f32) };
        let sd = speed_div as f32;
        let channels: &[usize] = if (mode > 2 && mode < 5) || (mode > 8 && mode < 11) { &[0, 1] } else { &[0] };
        for &ch in channels {
            // (the right channel's pow is the stereo image's; the spectralizer's and the difference's are additive)
            let pow = if ch == 0 { mode != 5 } else { mode < 5 };
            let (out, smooth, delta) = (self.fft_out[ch][iter].abs(), &mut self.smooth_buf[ch], &mut self.delta[ch]);
            if self.smooth == 2 {
                if fftdone {
                    delta[iter] = if pow {
                        ratio_or_one((out / smooth[iter].abs()).powf(1.0 / sd))
                    } else {
                        (posneg * out - smooth[iter]) / sd
                    };
                } else if pow {
                    smooth[iter] *= delta[iter];
                } else {
                    smooth[iter] += delta[iter];
                }
            } else if self.smooth == 1 {
                smooth[iter] *= delta[iter];
                if delta[iter] > fdelta {
                    delta[iter] *= 1.0 - (16.0 - sd) / ffactor;
                }
            }
        }
    }

    /// The values a bin of subindex `sub` shows: the freeze, the hold, or the (smoothed) average, which is then frozen
    fn pick(&mut self, sub: usize, iter: usize) -> (f32, f32) {
        let mode = self.choices.mode;
        if self.freeze != 0 {
            (self.freeze_buf[0][iter], self.freeze_buf[1][iter])
        } else if (sub == 1 && mode < 3) || sub > 1 || (mode > 5 && self.hold != 0) {
            (self.hold_buf[0][iter], self.hold_buf[1][iter])
        } else {
            let (vl, vr) = match self.smooth {
                0 => (self.fft_out[0][iter], self.fft_out[1][iter]),
                _ => (self.smooth_buf[0][iter], self.smooth_buf[1][iter]),
            };
            self.freeze_buf[0][iter] = vl;
            self.freeze_buf[1][iter] = vr;
            (vl, vr)
        }
    }

    /// Calf's `get_graph` (the line graphs, modes 0 to 5) of subindex `sub`: whether it is drawn, its line graph mode
    fn get_graph(&mut self, sub: usize) -> bool {
        let mode = self.choices.mode;
        let view = self.choices.view;
        let hold = self.hold != 0;
        if (sub == 1 && !hold && mode < 3)
            || (sub > 1 && mode < 3)
            || (sub == 2 && !hold && (mode == 3 || mode == 4))
            || (sub == 4 && (mode == 3 || mode == 4))
            || (sub == 1 && mode == 5)
            || mode > 5
        {
            return false;
        }
        let fftdone = if sub == 0 { self.do_fft() } else { false };
        let mut data = std::mem::take(&mut self.series[sub]);
        self.draw(sub, &mut data, POINTS, fftdone);
        self.series[sub] = data;
        self.graph_mode[sub] = if mode > 3 && mode < 6 {
            if view == 0 { if sub > 1 { 3 } else { 4 } } else { 0 }
        } else if view == 0 {
            if (sub == 0 && mode < 3) || (sub <= 1 && mode == 3) { 2 } else { 3 }
        } else {
            0
        };
        true
    }

    /// Calf's `get_moving` (the spectralizer modes, 6 to 10: subindex 0, and subindex 1 in mode 9): drawn, bars from
    /// the bottom
    fn get_moving(&mut self, sub: usize) -> bool {
        let mode = self.choices.mode;
        if (sub != 0 && mode != 9) || sub > 1 {
            return false;
        }
        let fftdone = if sub == 0 { self.do_fft() } else { false };
        let mut data = std::mem::take(&mut self.series[sub]);
        self.draw(sub, &mut data, POINTS, fftdone);
        self.series[sub] = data;
        self.graph_mode[sub] = -1;
        true
    }

    /// One paint, as Calf's GUI makes it: the series it draws, subindex 0 first
    fn paint(&mut self, display: bool) {
        self.drawn = [false; SERIES];
        if !display {
            return;
        }
        if self.choices.mode <= 5 {
            for sub in 0..SERIES {
                self.drawn[sub] = self.get_graph(sub);
            }
        } else {
            self.drawn[0] = self.get_moving(0);
            if self.choices.mode == 9 {
                self.drawn[1] = self.get_moving(1);
            }
        }
    }

    /// The analysis part of the frame (see the header): the sizes and flags, then the series (infinite where not drawn)
    fn write_frame(&self, frame: &mut [f32]) {
        frame[0] = 0.0;
        frame[1] = 0.0;
        frame[2] = 0.0;
        frame[3] = 0.0;
        frame[4] = POINTS as f32;
        frame[5] = if self.fft.is_some() { self.accuracy as f32 } else { 0.0 };
        frame[6] = self.srate as f32;
        frame[7] = self.choices.mode as f32;
        for sub in 0..SERIES {
            frame[8 + sub] = if self.drawn[sub] { 1.0 } else { 0.0 };
            frame[12 + sub] = self.graph_mode[sub] as f32;
            let at = HEADER + sub * (POINTS + 1);
            let dst = &mut frame[at..at + POINTS + 1];
            if self.drawn[sub] {
                dst.copy_from_slice(&self.series[sub]);
            } else {
                dst.fill(f32::INFINITY);
            }
        }
    }
}

/// The knobs the worker reads, written by the audio side
struct Shared {
    params: [AtomicU32; N_PARAMS],
    stop: AtomicBool,
    /// Bumped by a reset: the worker forgets the sound
    clears: AtomicU32,
}

impl Shared {
    fn set(&self, index: usize, value: f32) {
        if let Some(p) = self.params.get(index) {
            p.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    fn get(&self, index: usize) -> f32 {
        f32::from_bits(self.params[index].load(Ordering::Relaxed))
    }

    fn on(&self, index: usize) -> bool {
        self.get(index) >= 0.5
    }

    fn settings(&self) -> Settings {
        Settings {
            level: self.get(P_LEVEL),
            accuracy: (self.get(P_ACCURACY).round() as i32).clamp(2, 8),
            speed: (self.get(P_SPEED).round() as i32).clamp(1, 15),
            hold: i32::from(self.on(P_HOLD)),
            freeze: i32::from(self.on(P_FREEZE)),
            display: self.on(P_DISPLAY),
        }
    }
}

fn shared_of(knobs: &Knobs<N_PARAMS>) -> Arc<Shared> {
    Arc::new(Shared {
        params: std::array::from_fn(|i| AtomicU32::new(knobs.get(i).to_bits())),
        stop: AtomicBool::new(false),
        clears: AtomicU32::new(0),
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The audio side

/// The goniometer's ring size for a rate: Calf's `srate / 30 * 2`, rounded to an even number, at most [`GONIO_MAX`]
fn gonio_size(rate: u32) -> usize {
    let size = (rate / 30 * 2) as usize;
    (size - size % 2).min(GONIO_MAX)
}

struct Analyze {
    knobs: Knobs<N_PARAMS>,
    shared: Arc<Shared>,
    /// The first pair feeds the worker and shows; the others only pass the audio
    ring: Option<rtrb::Producer<[f32; 2]>>,
    out: Option<triple_buffer::Output<Box<[f32]>>>,
    srate: u32,
    rate: f32,
    /// Frames since the window last asked for a frame
    idle: usize,
    /// The last sample of the block of each side (Calf's `meter_L`, `meter_R`)
    last: [f32; 2],
    /// Calf's `clip_L`, `clip_R`: the frames a clip light stays lit
    clip: [u32; 2],
    /// Calf's goniometer: the envelope, its release, the ring (`phase_buffer`), its write position and its length
    envelope: f32,
    release: f32,
    phase: Box<[f32]>,
    ppos: usize,
    plength: usize,
    gonio_size: usize,
    gonio_mode: usize,
    /// The frame, assembled here (the display is called on the audio thread: no allocation there)
    scratch: Box<[f32]>,
}

impl Drop for Analyze {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Effect for Analyze {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        self.shared.set(index, value);
    }

    /// The audio passes; the meters, the clip lights and the goniometer are measured on the way
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let hold = self.srate >> 3;
        for f in frames.iter() {
            let (l, r) = (f[0], f[1]);
            for c in 0..2 {
                self.clip[c] = self.clip[c].saturating_sub(1);
            }
            if l.abs() > 1.0 {
                self.clip[0] = hold;
            }
            if r.abs() > 1.0 {
                self.clip[1] = hold;
            }
            self.last = [l, r];
            // Calf's envelope: a fast attack, the release of the goniometer (the larger side, times sqrt 2)
            let lemax = if l.abs() > r.abs() {
                (l.abs() as f64 * std::f64::consts::SQRT_2) as f32
            } else {
                (r.abs() as f64 * std::f64::consts::SQRT_2) as f32
            };
            if lemax > self.envelope {
                self.envelope = lemax;
            } else {
                self.envelope = self.release * (self.envelope - lemax) + lemax;
            }
            let scale = 0.25f32.max(self.envelope);
            self.phase[self.ppos] = l / scale;
            self.phase[self.ppos + 1] = r / scale;
            self.plength = (self.plength + 2).min(self.gonio_size);
            self.ppos = (self.ppos + 2) % (self.gonio_size - 2);
        }
        let Some(ring) = self.ring.as_mut() else { return };
        // As the Spectrum Analyzer: nothing is copied while the window is closed
        if self.idle as f32 > self.rate * WINDOW_GRACE_SECONDS {
            self.idle = self.idle.saturating_add(frames.len());
            return;
        }
        self.idle += frames.len();
        for f in frames.iter() {
            if ring.push(*f).is_err() {
                // The worker cannot keep up: the rest of the block is not analyzed
                break;
            }
        }
    }

    fn reset(&mut self) {
        self.shared.clears.fetch_add(1, Ordering::Relaxed);
        self.clip = [0, 0];
        self.envelope = 0.0;
        self.phase.fill(0.0);
        self.ppos = 0;
        self.plength = 0;
    }

    fn adopt(&mut self, _old: &mut Self) -> bool {
        // Nothing to keep: the worker of the old one ends with it, and the analysis starts again
        true
    }

    /// The live frame (see the header): the analysis from the worker, the meters and the goniometer from here
    fn display(&mut self, frame: &mut [u8]) {
        self.idle = 0;
        let floats = &mut self.scratch;
        if let Some(out) = self.out.as_mut() {
            let analysis = out.read();
            floats[..ANALYSIS_FLOATS].copy_from_slice(&analysis[..ANALYSIS_FLOATS]);
        }
        floats[0] = self.last[0];
        floats[1] = self.last[1];
        floats[2] = if self.clip[0] > 0 { 1.0 } else { 0.0 };
        floats[3] = if self.clip[1] > 0 { 1.0 } else { 0.0 };
        let g = ANALYSIS_FLOATS;
        floats[g] = self.plength as f32;
        floats[g + 1] = self.ppos as f32;
        floats[g + 2] = self.gonio_size as f32;
        floats[g + 3] = self.gonio_mode as f32;
        floats[g + 4] = if self.knobs.on(P_GONIO_USE_FADE) { 1.0 } else { 0.0 };
        floats[g + 5] = self.knobs.get(P_GONIO_FADE);
        floats[g + 6] = self.knobs.get(P_GONIO_ACCURACY);
        floats[g + 7] = if self.knobs.on(P_GONIO_DISPLAY) { 1.0 } else { 0.0 };
        floats[g + GONIO_HEADER..g + GONIO_HEADER + self.gonio_size].copy_from_slice(&self.phase[..self.gonio_size]);
        put_f32s(frame, floats);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The worker

/// The paints' period (Calf's GUI's rate)
const PAINT_PERIOD: Duration = Duration::from_micros((1_000_000.0 / PAINT_HZ) as u64);

struct Worker {
    shared: Arc<Shared>,
    rx: rtrb::Consumer<[f32; 2]>,
    tx: triple_buffer::Input<Box<[f32]>>,
    spectrum: Spectrum,
    clears_seen: u32,
    next_paint: Instant,
    fresh: bool,
}

impl Worker {
    fn run(mut self) {
        while !self.shared.stop.load(Ordering::Relaxed) && !self.rx.is_abandoned() {
            let clears = self.shared.clears.load(Ordering::Relaxed);
            if clears != self.clears_seen {
                self.clears_seen = clears;
                self.spectrum.clear();
            }
            let settings = self.shared.settings();
            self.spectrum.set_params(&settings);
            let waiting = self.rx.slots();
            for _ in 0..waiting {
                let Ok(frame) = self.rx.pop() else { break };
                self.spectrum.process(frame[0], frame[1]);
                self.fresh = true;
            }
            if self.fresh && Instant::now() >= self.next_paint {
                self.spectrum.paint(settings.display);
                self.spectrum.write_frame(&mut self.tx.input_buffer_mut()[..ANALYSIS_FLOATS]);
                self.tx.publish();
                self.fresh = false;
                self.next_paint = Instant::now() + PAINT_PERIOD;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The analyzer with its worker running
fn spawn(choices: Choices, srate: u32, knobs: Knobs<N_PARAMS>) -> Result<Analyze> {
    let shared = shared_of(&knobs);
    let (producer, consumer) = rtrb::RingBuffer::new(RING_FRAMES);
    let (input, output) = triple_buffer::triple_buffer(&vec![0.0f32; ANALYSIS_FLOATS].into_boxed_slice());
    let worker = Worker {
        shared: Arc::clone(&shared),
        rx: consumer,
        tx: input,
        spectrum: Spectrum::new(srate, choices),
        clears_seen: 0,
        next_paint: Instant::now(),
        fresh: false,
    };
    std::thread::Builder::new()
        .name("lm-calf-analyzer".to_owned())
        .spawn(move || worker.run())
        .map_err(|e| Error::new("plugin.worker.spawn").arg("reason", e.to_string()))?;
    Ok(Analyze {
        knobs,
        shared,
        ring: Some(producer),
        out: Some(output),
        srate,
        rate: srate as f32,
        idle: usize::MAX / 2,
        last: [0.0; 2],
        clip: [0, 0],
        envelope: 0.0,
        release: release_of(srate),
        phase: vec![0.0; GONIO_MAX].into_boxed_slice(),
        ppos: 0,
        plength: 0,
        gonio_size: gonio_size(srate),
        gonio_mode: choices.gonio_mode,
        scratch: vec![0.0; FRAME_FLOATS].into_boxed_slice(),
    })
}

fn choices_of(state: &Value) -> Result<Choices> {
    let view = StateView::new(state);
    Ok(Choices {
        mode: view.choice("analyzer_mode", |k| index_of(&MODE_KEYS, k))?,
        scale: view.choice("analyzer_scale", |k| index_of(&SCALE_KEYS, k))?,
        post: view.choice("analyzer_post", |k| index_of(&POST_KEYS, k))?,
        view: view.choice("analyzer_view", |k| index_of(&VIEW_KEYS, k))?,
        smoothing: view.choice("analyzer_smoothing", |k| index_of(&SMOOTH_KEYS, k))?,
        windowing: view.choice("analyzer_windowing", |k| index_of(&WINDOW_KEYS, k))?,
        gonio_mode: view.choice("gonio_mode", |k| index_of(&GONIO_KEYS, k))?,
    })
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?;
    let choices = choices_of(state)?;
    let srate = cx.spec.sample_rate;
    let mut first = true;
    EffectProcessor::build(cx, || {
        if !std::mem::take(&mut first) {
            let shared = shared_of(&knobs);
            return Ok(Analyze {
                knobs,
                shared,
                ring: None,
                out: None,
                srate,
                rate: srate as f32,
                idle: 0,
                last: [0.0; 2],
                clip: [0, 0],
                envelope: 0.0,
                release: release_of(srate),
                phase: vec![0.0; GONIO_MAX].into_boxed_slice(),
                ppos: 0,
                plength: 0,
                gonio_size: gonio_size(srate),
                gonio_mode: choices.gonio_mode,
                scratch: vec![0.0; FRAME_FLOATS].into_boxed_slice(),
            });
        }
        spawn(choices, srate, knobs)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn choices(mode: usize, smoothing: usize) -> Choices {
        Choices { mode, scale: 0, post: 0, view: 1, smoothing, windowing: 2, gonio_mode: 1 }
    }

    fn settings(accuracy: i32) -> Settings {
        Settings { level: 1.25, accuracy, speed: 15, hold: 0, freeze: 0, display: true }
    }

    fn sine(n: usize, freq: f32, amp: f32, phase: f32) -> [f32; 2] {
        let v = amp * (std::f32::consts::TAU * freq * n as f32 / RATE as f32 + phase).sin();
        [v, v]
    }

    /// A spectrum fed `count` frames of `frames`, painted once (its FFT is done at the paint)
    fn painted(choices: Choices, frames: impl Iterator<Item = [f32; 2]>, count: usize) -> Spectrum {
        let mut s = Spectrum::new(RATE, choices);
        s.set_params(&settings(7));
        for f in frames.take(count) {
            s.process(f[0], f[1]);
        }
        s.paint(true);
        s
    }

    /// The column of the largest finite point, and its value
    fn peak_column(data: &[f32]) -> (usize, f32) {
        data.iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .fold((0, f32::NEG_INFINITY), |best, (i, &v)| if v > best.1 { (i, v) } else { best })
    }

    fn floats_of(bytes: &[u8]) -> Vec<f32> {
        bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    #[test]
    fn a_sine_is_shown_at_its_frequency() {
        let s = painted(choices(0, 0), (0..).map(|n| sine(n, 1000.0, 0.5, 0.0)), 16_384 + 64);
        assert!(s.drawn[0], "the left series is drawn");
        // column i is at 20 * 1000^(i / POINTS) Hz: 1 kHz is column 145
        let (col, _) = peak_column(&s.series[0]);
        assert!((143..=147).contains(&col), "peak at column {col}");
    }

    /// The magnitude does not follow the signal's phase (Calf's real part alone did)
    #[test]
    fn the_peak_does_not_follow_the_phase() {
        let a = painted(choices(3, 0), (0..).map(|n| sine(n, 1000.0, 0.5, 0.0)), 16_384 + 64);
        let b = painted(choices(3, 0), (0..).map(|n| sine(n, 1000.0, 0.5, std::f32::consts::FRAC_PI_2)), 16_384 + 64);
        let (pa, pb) = (peak_column(&a.series[0]).1, peak_column(&b.series[0]).1);
        assert!((pa - pb).abs() < 0.01, "{pa} against {pb}");
    }

    /// Every mode and smoothing, on silence and on a tone, paints finite or infinite points only (no NaN)
    #[test]
    fn no_point_is_a_nan_in_any_mode() {
        for smoothing in 0..3 {
            for mode in 0..11 {
                for input in [0.0f32, 0.5] {
                    let c = choices(mode, smoothing);
                    let mut s = Spectrum::new(RATE, c);
                    s.set_params(&settings(7));
                    for n in 0..(16_384 + 64) {
                        let f = if input == 0.0 { [0.0, 0.0] } else { sine(n, 440.0, input, 0.0) };
                        s.process(f[0], f[1]);
                    }
                    for _ in 0..3 {
                        s.paint(true);
                    }
                    for (sub, data) in s.series.iter().enumerate() {
                        assert!(data.iter().all(|v| !v.is_nan()), "mode {mode}, smoothing {smoothing}, series {sub}");
                    }
                    assert!(s.drawn[0], "mode {mode}: the left series is drawn");
                    if mode > 5 {
                        assert!(s.drawn[0] && !s.drawn[2], "mode {mode}: the moving graphs");
                    }
                }
            }
        }
    }

    #[test]
    fn the_display_is_off_with_the_analyzer_display() {
        let mut s = Spectrum::new(RATE, choices(0, 0));
        s.set_params(&settings(7));
        for n in 0..16_448 {
            let f = sine(n, 1000.0, 0.5, 0.0);
            s.process(f[0], f[1]);
        }
        s.paint(false);
        assert!(s.drawn.iter().all(|d| !*d), "no series with the display off");
        let mut frame = vec![0.0f32; ANALYSIS_FLOATS];
        s.write_frame(&mut frame);
        assert_eq!(frame[8], 0.0);
        assert!(frame[HEADER..HEADER + POINTS + 1].iter().all(|v| v.is_infinite()));
    }

    #[test]
    fn the_frame_header_says_what_the_points_are() {
        let s = painted(choices(0, 0), (0..).map(|n| sine(n, 1000.0, 0.5, 0.0)), 16_384 + 64);
        let mut frame = vec![0.0f32; ANALYSIS_FLOATS];
        s.write_frame(&mut frame);
        assert_eq!(frame[4], POINTS as f32);
        assert_eq!(frame[5], 16_384.0, "the FFT's size");
        assert_eq!(frame[6], RATE as f32);
        assert_eq!(frame[7], 0.0, "the mode");
        assert_eq!(frame[8], 1.0, "series 0 drawn");
        // view 1 is lines: Calf's line graph mode is 0 (the bars' modes 2 and 3 are for view 0)
        assert_eq!(frame[12], 0.0, "the line graph's mode for the lines view");
        assert_eq!(frame.len(), HEADER + SERIES * (POINTS + 1));
    }

    #[test]
    fn the_meters_clips_and_goniometer_come_from_the_audio() {
        let knobs = Knobs::from_values([1.25, 7.0, 15.0, 1.0, 0.0, 0.0, 1.0, 0.5, 4.0, 1.0]);
        let choices = choices(0, 0);
        let mut a = Analyze {
            knobs,
            shared: shared_of(&knobs),
            ring: None,
            out: None,
            srate: RATE,
            rate: RATE as f32,
            idle: 0,
            last: [0.0; 2],
            clip: [0, 0],
            envelope: 0.0,
            release: release_of(RATE),
            phase: vec![0.0; GONIO_MAX].into_boxed_slice(),
            ppos: 0,
            plength: 0,
            gonio_size: gonio_size(RATE),
            gonio_mode: choices.gonio_mode,
            scratch: vec![0.0; FRAME_FLOATS].into_boxed_slice(),
        };
        let mut frames = [[0.25f32, 0.5], [1.0, -1.5]];
        let before = frames;
        a.process(&mut frames);
        assert_eq!(frames, before, "the audio passes");
        let mut bytes = vec![0u8; FRAME_FLOATS * 4];
        a.display(&mut bytes);
        let f = floats_of(&bytes);
        assert_eq!(f[0], 1.0, "meter L: the last sample");
        assert_eq!(f[1], -1.5, "meter R: the last sample");
        // (a peak of exactly 1.0 is not over full scale: Calf's test is `> 1`; -1.5 lights the right one)
        assert_eq!(f[2], 0.0, "clip L: 1.0 is not over full scale");
        assert_eq!(f[3], 1.0, "clip R lit by -1.5");
        let g = ANALYSIS_FLOATS;
        assert_eq!(f[g], 4.0, "the ring's length after two frames (two floats each)");
        assert_eq!(f[g + 1], 4.0, "the write position after two frames");
        assert_eq!(f[g + 2], gonio_size(RATE) as f32);
        // the first frame: the larger side is R (0.5), its envelope 0.5 * sqrt 2; the second: R (1.5), 1.5 * sqrt 2
        let sqrt2 = std::f32::consts::SQRT_2;
        assert!((f[g + GONIO_HEADER] - 0.25 / (0.5 * sqrt2)).abs() < 1e-6, "{}", f[g + GONIO_HEADER]);
        assert!((f[g + GONIO_HEADER + 1] - 0.5 / (0.5 * sqrt2)).abs() < 1e-6);
        assert!((f[g + GONIO_HEADER + 2] - 1.0 / (1.5 * sqrt2)).abs() < 1e-6, "{}", f[g + GONIO_HEADER + 2]);
        assert!((f[g + GONIO_HEADER + 3] + 1.5 / (1.5 * sqrt2)).abs() < 1e-6);
    }
}
