//! Calf Compensation Delay Line: a delay given as a distance (metres, centimetres, millimetres) and the air's
//! temperature, the time sound takes to cross it. Ported from Calf's `CompensationDelay` (`modules_delay.cpp`,
//! `comp_delay_audio_module`; parameters from `metadata.cpp`).
//!
//! Signal path, per sample: the left and right inputs times Input Gain go into a stereo ring memory, and each output is
//! Dry times the input plus Wet times the sample read back from the ring, times Output Gain. The delay is the
//! effect itself, not a latency: Calf reports none, and neither does this port (`latency()` is 0), so the host's
//! alignment is the user's to make with the distance.
//!
//! The delay is deliberate, so it is not bypassed by the rack's switch to a shorter path; the rack's bypass takes the
//! unit out whole, as Calf's bypass does.
//!
//! The delay is the distance over the speed of sound at the knob's temperature, rounded to the frame, so a click
//! arrives after round(distance / c(T) * rate) frames. The speed is Calf's own formula (`COMP_DELAY_SOUND_FRONT_DELAY`:
//! 331.5 m/s at 0 °C, times sqrt(1 + T/273.15)).
//!
//! Two defects of Calf's C++ are not kept (the port fixes them; the A/B is run where both agree):
//!  - Calf's ring index counts the two channels of a frame as two, so its sound comes out at half the distance's time
//!    (and an odd index is rounded down to even). The port reads the ring at twice the frame count.
//!  - Calf clamps the temperature with `max(50, temperature)`, so its speed is always the one at 50 °C and the knob
//!    does nothing. The port uses the knob. The A/B cases run at 50 °C, where Calf's speed and the port's agree.
//!
//! Meters (the live frame): the peak of each side in (after Input Gain) and out (after Output Gain), falling 20 dB a
//! second, and the clip lights (three samples over 0 dBFS, fading).
//!
//! Calf's copyright (the source file, `modules_delay.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. The delay line is Vladimir Sadovnikov's, in Calf. LGPL-2.1-or-later, ported to
//! Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::Vumeter;
use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "calf-compensationdelay";

/// The knobs, in Calf's order (the bypass is the rack's)
const DIST_MM: usize = 0;
const DIST_CM: usize = 1;
const DIST_M: usize = 2;
const DRY: usize = 3;
const WET: usize = 4;
const TEMP: usize = 5;
const LEVEL_IN: usize = 6;
const LEVEL_OUT: usize = 7;
const KEYS: [&str; 8] = ["distance_mm", "distance_cm", "distance_m", "dry", "wet", "temp", "level_in", "level_out"];

/// Calf's longest distance: 100 m, 100 cm and 10 mm, in centimetres
const MAX_DISTANCE_CM: f64 = 100.0 * 100.0 + 100.0 * 1.0 + 1.0;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-compensationdelay.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 32 }),
    build,
    // Input and Output Gain (64 each) and Dry and Wet (1 each) add up to this much gain at most
    tests: TestHints { max_level: 64.0 * 64.0 * 4.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-compensationdelay", 1)
            .param(ParamSpec::new(KEYS[DIST_MM], 0.0, 10.0, 0.0).scale(Scale::Stepped).unit("mm"))
            .param(ParamSpec::new(KEYS[DIST_CM], 0.0, 100.0, 0.0).scale(Scale::Stepped).unit("cm"))
            .param(ParamSpec::new(KEYS[DIST_M], 0.0, 100.0, 0.0).scale(Scale::Stepped).unit("m"))
            .param(ParamSpec::new(KEYS[DRY], 0.000_244_140_625, 1.0, 0.000_244_140_625).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[WET], 0.000_244_140_625, 1.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[TEMP], -50.0, 50.0, 20.0).scale(Scale::Stepped).unit("°C"))
            .param(ParamSpec::new(KEYS[LEVEL_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log))
            .param(ParamSpec::new(KEYS[LEVEL_OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log)),
    ]
}

/// Calf's `COMP_DELAY_SOUND_FRONT_DELAY(temp)`: the seconds per centimetre of sound at `temp` degrees
fn front_delay(temp: i32) -> f64 {
    let km_h = 1.85325 * (643.95 * ((f64::from(temp) + 273.15) / 273.15).powf(0.5));
    let cm_s = km_h * (1000.0 * 100.0) / (60.0 * 60.0);
    1.0 / cm_s
}

/// Calf's `Vumeter` levels and clip lights, in the live frame: the meters' peaks, then their clip lights
const METERS: usize = 4;

struct CompensationDelay {
    knobs: Knobs<8>,
    rate: u32,
    /// The ring memory: L and R interleaved, `buf_size` values (a power of two, as Calf's)
    buffer: Vec<f32>,
    buf_size: u32,
    /// The delay in the ring's indices: two per frame of delay, set from the distance and the temperature
    delay: u32,
    write_ptr: u32,
    /// Input L, Input R, Output L, Output R
    meters: [Vumeter; METERS],
}

impl CompensationDelay {
    fn new(knobs: Knobs<8>, rate: u32) -> CompensationDelay {
        // Calf's set_sample_rate sizes the ring for the longest delay; here it holds twice that (two indices a frame),
        // as a power of two, so that the longest read never wraps onto the write
        let min_buf_size = (f64::from(rate) * (MAX_DISTANCE_CM * front_delay(50)) * 4.0) as u32;
        let mut buf_size: u32 = 2;
        while buf_size < min_buf_size {
            buf_size <<= 1;
        }
        CompensationDelay {
            knobs,
            rate,
            buffer: vec![0.0; buf_size as usize],
            buf_size,
            delay: 0,
            write_ptr: 0,
            meters: [Vumeter::new(1.0, f64::from(rate)); METERS],
        }
    }

    /// Calf's `params_changed`: the delay, from the distance and the temperature
    fn update(&mut self) {
        let k = &self.knobs;
        let distance =
            f64::from(k.get(DIST_M)) * 100.0 + f64::from(k.get(DIST_CM)) * 1.0 + f64::from(k.get(DIST_MM)) * 0.1;
        let temp = k.get(TEMP).round() as i32;
        let frames = (distance * front_delay(temp) * f64::from(self.rate)).round_ties_even() as u32;
        self.delay = 2 * frames;
    }

    /// Calf's `process`, the delay path (its bypass is the rack's)
    fn sample(&mut self, in_l: f32, in_r: f32, dry: f32, wet: f32, level_in: f32, level_out: f32) -> [f32; 2] {
        let b_mask = self.buf_size - 2;
        let w = self.write_ptr;
        let r = (w + self.buf_size - self.delay) & b_mask;
        let l = in_l * level_in;
        self.buffer[w as usize] = l;
        let mut out_l = dry * l + wet * self.buffer[r as usize];
        out_l *= level_out;
        let rr = in_r * level_in;
        self.buffer[w as usize + 1] = rr;
        let mut out_r = dry * rr + wet * self.buffer[r as usize + 1];
        out_r *= level_out;
        self.write_ptr = (w + 2) & b_mask;
        for (m, value) in self.meters.iter_mut().zip([l, rr, out_l, out_r]) {
            m.process(value);
        }
        [out_l, out_r]
    }
}

impl Effect for CompensationDelay {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.update();
        let k = &self.knobs;
        let (dry, wet, level_in, level_out) = (k.get(DRY), k.get(WET), k.get(LEVEL_IN), k.get(LEVEL_OUT));
        for frame in frames.iter_mut() {
            *frame = self.sample(frame[0], frame[1], dry, wet, level_in, level_out);
        }
        for m in &mut self.meters {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.write_ptr = 0;
        let rate = f64::from(self.rate);
        for m in &mut self.meters {
            *m = Vumeter::new(1.0, rate);
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if old.buffer.len() != self.buffer.len() {
            return false;
        }
        std::mem::swap(&mut self.buffer, &mut old.buffer);
        self.write_ptr = old.write_ptr;
        self.meters = old.meters;
        true
    }

    /// The live frame: the peaks in (L, R) and out (L, R), then the clip lights in the same order
    fn display(&mut self, frame: &mut [u8]) {
        let mut v = [0.0f32; 8];
        for (i, m) in self.meters.iter().enumerate() {
            v[i] = m.level;
            v[METERS + i] = if m.clip > 0.0 { 1.0 } else { 0.0 };
        }
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(CompensationDelay::new(knobs, rate)))
}
