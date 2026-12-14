//! Calf Reverse Delay: a stereo delay whose repeats play backwards. Each side writes its input into a line, and reads
//! it back from the newest sample to the oldest, so each echo is its input reversed, one note's length (Time L and
//! Time R, in units of the note: the tempo divided by Subdivide). Ported from Calf's `ReverseDelay`
//! (`modules_delay.cpp`, `reverse_delay_audio_module`; parameters from `metadata.cpp`).
//!
//! Signal path, per sample: the two inputs are mixed by Stereo Width (0 % keeps the sides apart, 100 % sends the left
//! plus the right into the left and nothing into the right), times Input Gain, plus the feedback of the other lines
//! (Feedback). Each side's line reads its reversed echo, which is shaped by the Window (an overlap window over the
//! line's length, so the echo fades in and out) and mixed with the dry input (Dry/Wet: -100 % is the input inverted
//! and mixed to nothing, 0 % the input and the echo added, 100 % the echo doubled and the input off), times Output Gain.
//!
//! Sync: Sync BPM takes the host's tempo (the transport's bpm, clamped to the Tempo's range, 30 to 300); with it off,
//! the Tempo knob is used. Sync LEDs (the live frame) light while a line is in the first quarter of its length, so
//! they blink once per echo.
//!
//! The lines restart (their read position back to the newest sample, their window back to its start) when the
//! line's length or the window changes, and on the Line Reset button (its rising edge; the buffers are cleared). Calf
//! restarts them at every block, in its LADSPA and LV2 builds (its `params_changed` runs each block): a host with a
//! block shorter than the delay then reads silence where the echo should be, and the output depends on the block size.
//! The port keeps the restart for the changes the unit's parameters make, not for the blocks, so its output does not
//! depend on the block size. The A/B references are rendered in one run (see the tests' README).
//!
//! Meters (the live frame): the peaks of the two sides in and out, falling 20 dB a second, and the clip lights.
//! Calf's copyright (the source file, `modules_delay.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{GainSmoothing, OverlapWindow, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};

pub const ID: &str = "calf-reversedelay";

/// The knobs, in Calf's order (the bypass is the rack's; the tempo of Sync is the transport's)
const BPM: usize = 0;
const SUBDIV: usize = 1;
const TIME_L: usize = 2;
const TIME_R: usize = 3;
const FEEDBACK: usize = 4;
const AMOUNT: usize = 5;
const WIDTH: usize = 6;
const WINDOW: usize = 7;
const SYNC: usize = 8;
const RESET: usize = 9;
const LEVEL_IN: usize = 10;
const LEVEL_OUT: usize = 11;
const KEYS: [&str; 12] = [
    "bpm",
    "subdiv",
    "time_l",
    "time_r",
    "feedback",
    "amount",
    "width",
    "window",
    "sync",
    "reset",
    "level_in",
    "level_out",
];

/// The Tempo's range (Calf's `bpm`)
const BPM_MIN: f32 = 30.0;
const BPM_MAX: f32 = 300.0;

/// The longest line, in seconds: the slowest note (30 BPM, Subdivide 1, two seconds) times Time 16. Calf keeps a
/// fixed memory of 6144000 samples (enough at 192 kHz); the port sizes each line to the rate, with a margin.
const MAX_UNITS: f64 = 32.0;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-reversedelay.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 40 }),
    build,
    // Input and Output Gain (64 each) with a width that adds the two inputs and a feedback at its top
    tests: TestHints { max_level: 64.0 * 64.0 * 8.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-reversedelay", 1)
            .param(ParamSpec::new(KEYS[BPM], BPM_MIN as f64, BPM_MAX as f64, 120.0).unit("BPM"))
            .param(ParamSpec::new(KEYS[SUBDIV], 1.0, 16.0, 4.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TIME_L], 1.0, 16.0, 5.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TIME_R], 1.0, 16.0, 5.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FEEDBACK], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[AMOUNT], -1.0, 1.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[WIDTH], 0.0, 1.0, 0.0).unit("%"))
            .param(ParamSpec::new(KEYS[WINDOW], 0.0, 1.0, 0.5).unit("%"))
            .param(ParamSpec::new(KEYS[SYNC], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[RESET], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log)),
    ]
}

/// Calf's `reverse_delay_line_impl`: the line reads its oldest sample at the counter's mirror (the newest written
/// sample is read last), writes the input at the counter, and counts round. The read comes before the write.
fn line(input: f32, buf: &mut [f32], counter: &mut i32, length: i32) -> f32 {
    let mut out = 0.0f32;
    if *counter < length - 1 {
        let read = (length - 1 - *counter) as usize;
        out = buf[read];
    }
    buf[*counter as usize] = input;
    *counter += 1;
    if *counter > length - 1 {
        *counter = 0;
    }
    out
}

/// Calf's `Vumeter` order in the live frame: the sync LEDs (left, right), the meters (in L, in R, out L, out R), then
/// the clip lights in the same order as the meters
const METERS: usize = 4;

struct ReverseDelay {
    knobs: Knobs<12>,
    rate: u32,
    /// The host's tempo (the transport's bpm), for Sync
    host_bpm: f64,
    /// The two lines, each of `max_len` samples
    buffers: [Vec<f32>; 2],
    max_len: i32,
    counters: [i32; 2],
    deltime: [i32; 2],
    windows: [OverlapWindow; 2],
    /// The window and the line length each line was last restarted with (`None` until the first block)
    restarted_with: [Option<(f32, i32)>; 2],
    fb_val: GainSmoothing,
    dry: GainSmoothing,
    width: GainSmoothing,
    /// The ramp length of the three smoothers (Calf's `set_sample_rate`: sr/100)
    ramp: u32,
    /// The lines' outputs of the last sample, fed back into the inputs of the next
    feedback_buf: [f32; 2],
    /// The line reset button's last value (its rising edge clears the lines)
    reset_old: bool,
    /// The sync LEDs of the last sample
    leds: [f32; 2],
    /// Input L, Input R, Output L, Output R
    meters: [Vumeter; METERS],
}

impl ReverseDelay {
    fn new(knobs: Knobs<12>, rate: u32) -> ReverseDelay {
        let max_len = (MAX_UNITS * f64::from(rate)) as usize + 16;
        let ramp = (rate / 100).max(1);
        ReverseDelay {
            knobs,
            rate,
            host_bpm: 120.0,
            buffers: [vec![0.0; max_len], vec![0.0; max_len]],
            max_len: max_len as i32,
            counters: [0; 2],
            deltime: [0; 2],
            windows: [OverlapWindow::default(); 2],
            restarted_with: [None; 2],
            fb_val: GainSmoothing::with_len(ramp),
            dry: GainSmoothing::with_len(ramp),
            width: GainSmoothing::with_len(ramp),
            ramp,
            feedback_buf: [0.0; 2],
            reset_old: false,
            leds: [0.0; 2],
            meters: [Vumeter::new(1.0, f64::from(rate)); METERS],
        }
    }

    /// Calf's `params_changed`, from the settings and the tempo: the line lengths, the targets of the smoothers, and
    /// the restart of a line whose length or window changed
    fn update(&mut self) {
        let k = &self.knobs;
        let sync = k.get(SYNC) > 0.5;
        // (Sync: the tempo is the host's, clamped to the Tempo's range; Calf writes it into the Tempo knob)
        let bpm: f32 =
            if sync { (self.host_bpm as f32).clamp(BPM_MIN, BPM_MAX) } else { k.get(BPM).clamp(BPM_MIN, BPM_MAX) };
        let divide = k.get(SUBDIV);
        // (Calf: 60 * rate / (tempo * subdivide), the quotient in float)
        let unit = (60.0f64 * f64::from(self.rate) / f64::from(bpm * divide)) as f32;
        let max = self.max_len - 1;
        self.deltime[0] = ((unit * k.get(TIME_L)).round_ties_even() as i32).clamp(0, max);
        self.deltime[1] = ((unit * k.get(TIME_R)).round_ties_even() as i32).clamp(0, max);

        self.fb_val.set_inertia(k.get(FEEDBACK));
        self.dry.set_inertia(k.get(AMOUNT));
        self.width.set_inertia(k.get(WIDTH));

        // Calf's `ow[i].set_coef(window + 0.005, deltime / 2)`, for a line whose length or window changed
        let window = (f64::from(k.get(WINDOW)) + 0.005) as f32;
        for side in 0..2 {
            let key = (window, self.deltime[side]);
            if self.restarted_with[side] != Some(key) {
                self.counters[side] = 0;
                self.windows[side].set_coef(window, (self.deltime[side] / 2) as u32);
                self.restarted_with[side] = Some(key);
            }
        }
    }

    /// The Line Reset button's rising edge: the lines and the feedback cleared, both lines back to their start
    fn reset_lines(&mut self) {
        for b in &mut self.buffers {
            b.fill(0.0);
        }
        self.feedback_buf = [0.0; 2];
        self.counters = [0; 2];
        self.restarted_with = [None; 2];
    }

    /// Calf's `process` for one frame (its bypass is the rack's)
    fn sample(&mut self, in_l: f32, in_r: f32, level_in: f32, level_out: f32) -> [f32; 2] {
        // the sync LEDs show the line's state before the sample, as Calf's do
        self.leds[0] = f32::from(self.counters[0] < self.deltime[0] / 4);
        self.leds[1] = f32::from(self.counters[1] < self.deltime[1] / 4);

        let fb = self.fb_val.get();
        let w = self.width.get();
        let mut inl = in_l + w * in_r;
        let mut inr = in_r * (1.0 - w);
        inl *= level_in;
        inr *= level_in;
        inl = inl + self.feedback_buf[0] * fb * (1.0 - w) + self.feedback_buf[1] * w * fb;
        inr = inr + self.feedback_buf[1] * fb * (1.0 - w) + self.feedback_buf[0] * w * fb;

        let out_l = line(inl, &mut self.buffers[0], &mut self.counters[0], self.deltime[0]);
        let out_r = line(inr, &mut self.buffers[1], &mut self.counters[1], self.deltime[1]);
        self.feedback_buf = [out_l, out_r];

        let out_l = out_l * self.windows[0].get();
        let out_r = out_r * self.windows[1].get();

        // (Calf reads the dry amount's smoother twice in each side's mix, in this order)
        let out_l = out_l * (1.0 + self.dry.get()) + inl * (1.0 - self.dry.get());
        let out_r = out_r * (1.0 + self.dry.get()) + inr * (1.0 - self.dry.get());

        for (m, value) in self.meters.iter_mut().zip([inl, inr, out_l, out_r]) {
            m.process(value);
        }
        [out_l * level_out, out_r * level_out]
    }
}

impl Effect for ReverseDelay {
    /// Calf's Stereo Width: at rest (0 %) the two sides are apart, so a mono signal's copy is the same on both
    const MONO_REST: &'static [(usize, f32)] = &[(WIDTH, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// Sync: the host's tempo
    fn transport(&mut self, t: &Transport) {
        self.host_bpm = t.bpm;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if self.knobs.get(RESET) >= 0.5 {
            if !self.reset_old {
                self.reset_lines();
                self.reset_old = true;
            }
        } else {
            self.reset_old = false;
        }
        self.update();
        let (level_in, level_out) = (self.knobs.get(LEVEL_IN), self.knobs.get(LEVEL_OUT));
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1], level_in, level_out);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        for b in &mut self.buffers {
            b.fill(0.0);
        }
        self.counters = [0; 2];
        self.deltime = [0; 2];
        self.windows = [OverlapWindow::default(); 2];
        self.restarted_with = [None; 2];
        self.feedback_buf = [0.0; 2];
        // the smoothers start again from 0, as a new unit's do
        self.fb_val = GainSmoothing::with_len(self.ramp);
        self.dry = GainSmoothing::with_len(self.ramp);
        self.width = GainSmoothing::with_len(self.ramp);
        self.reset_old = false;
        self.leds = [0.0; 2];
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.buffers[0].len() != self.buffers[0].len() {
            return false;
        }
        std::mem::swap(&mut self.buffers, &mut old.buffers);
        self.counters = old.counters;
        self.deltime = old.deltime;
        self.windows = old.windows;
        self.restarted_with = old.restarted_with;
        self.feedback_buf = old.feedback_buf;
        self.fb_val = old.fb_val;
        self.dry = old.dry;
        self.width = old.width;
        self.reset_old = old.reset_old;
        self.meters = old.meters;
        true
    }

    /// The live frame: the sync LEDs (left, right), the meters (in L, in R, out L, out R), the clip lights in the
    /// same order (Calf's output parameters, in its order)
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0f32; 2 + 2 * METERS];
        v[0] = self.leds[0];
        v[1] = self.leds[1];
        for (i, m) in self.meters.iter().enumerate() {
            v[2 + i] = m.level;
            v[2 + METERS + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(ReverseDelay::new(knobs, rate)))
}
