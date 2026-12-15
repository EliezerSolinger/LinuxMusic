//! Black Box Analog Design HG-2, the PLUGIN version (Brainworx / Plugin Alliance): the hardware's signal path
//! (`lm_dsp::analog::bad_hg2`, the same engine as `bad-hg2`) plus what the plugin adds: AIR AMOUNT, INPUT GAIN, DENSITY,
//! MIX, CAL, BYPASS and the stereo bar meters with their VU/PPM switch. The hardware version stays `bad-hg2`.
//!
//! State, version 1: `bypass` (0 off, 1 bypassed: the face's BYPASS lamp; a short crossfade; 0), `sat_on` (IN/OUT; 0),
//! `saturation` (0-10; 0), `sat_freq` (0 LOW, 1 FLAT, 2 HIGH; 1), `alt` (ALT TUBE; 0), `pentode` (0-10; 5), `triode` (0-10;
//! 4), `air` (AIR in; 0), `air_amount` (0-10; 5 is the hardware's +4 dB; the top is +8 dB), `output` (0-10, 10 is unity; 6),
//! and the plugin's toolbar: `input_gain` (-12 to +12 dB, on the processed path only; 0), `density` (-100 to +100 %: drive
//! into the tubes, the output compensated; 0), `mix` (0-100 %, the dry signal is not affected by INPUT GAIN; 100), `cal`
//! (0 DARK, 1 NORMAL, 2 BRIGHT; 1), `meter` (0 VU, 1 PPM; the display only; 0).
//!
//! The meters read the plugin's output, left and right: VU is the 300 ms rectified-square one-pole, PPM a 5 ms rise and
//! 1.7 s per 20 dB fall. Its live frame: the two levels in dBFS, two little-endian `f32` (8 bytes); the face's bars span
//! -36 to 0 dBFS (the HG-2 MS manual's range).
//!
//! The plugin is a stereo unit: one engine per pair of channels (a mono track is one side).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::bad_hg2::{Hg2, Hg2Ext, Hg2Settings, SatFreq, SatShape};
use lm_dsp::math::{exp, log10, pow};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "bad-hg2-plugin";

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 15] = [
    ("bypass", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("sat_on", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("saturation", 0.0, 10.0, 0.0, Scale::Linear, ""),
    ("sat_freq", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("alt", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("pentode", 0.0, 10.0, 5.0, Scale::Linear, ""),
    ("triode", 0.0, 10.0, 4.0, Scale::Linear, ""),
    ("air", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("air_amount", 0.0, 10.0, 5.0, Scale::Linear, ""),
    ("output", 0.0, 10.0, 6.0, Scale::Linear, ""),
    ("input_gain", -12.0, 12.0, 0.0, Scale::Linear, "dB"),
    ("density", -100.0, 100.0, 0.0, Scale::Linear, "%"),
    ("mix", 0.0, 100.0, 100.0, Scale::Linear, "%"),
    ("cal", 0.0, 2.0, 1.0, Scale::Stepped, ""),
    ("meter", 0.0, 1.0, 0.0, Scale::Stepped, ""),
];

/// The knob indices
const BYPASS: usize = 0;
const INPUT_GAIN: usize = 10;
const MIX: usize = 12;
const METER: usize = 14;

/// AIR AMOUNT's lift at the knob's top (dB; the middle is the hardware's 4 dB), DENSITY's drive at +-100 % (dB), CAL's
/// step (dB at 6 kHz); the same figures as the HG-2 MS
const AIR_MAX_DB: f64 = 8.0;
const DENSITY_DB: f64 = 12.0;
const CAL_DB: f64 = 1.0;
/// The SAT. FREQ corners of the hardware (as `bad-hg2`) (Hz)
const SAT_LOW_HZ: f64 = 700.0;
const SAT_HIGH_HZ: f64 = 1500.0;
/// The smoothing of the input gain and of the wet amount (s), the meters (s)
const SMOOTH: f64 = 0.005;
const VU_TIME: f64 = 0.3;
const PPM_RISE: f64 = 0.005;
const PPM_FALL_DB: f64 = 20.0;
const PPM_FALL_S: f64 = 1.7;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bad-hg2-plugin.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:bad-hg2-plugin", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

/// The engine's settings and extension for the dials
fn settings(k: &[f32; 15]) -> (Hg2Settings, Hg2Ext) {
    let on = |v: f32| v.round() >= 1.0;
    let sat_freq = k[3].round() as i32;
    let hg = Hg2Settings {
        trim_db: [0.0; 2],
        sat_on: on(k[1]),
        saturation: f64::from(k[2]) / 10.0,
        sat_freq: match sat_freq {
            0 => SatFreq::Low,
            2 => SatFreq::High,
            _ => SatFreq::Flat,
        },
        alt: on(k[4]),
        pentode: f64::from(k[5]) / 10.0,
        triode: f64::from(k[6]) / 10.0,
        air: on(k[7]),
        air_amount: AIR_MAX_DB * f64::from(k[8]) / 10.0,
        output: f64::from(k[9]) / 10.0,
    };
    // The hardware's SAT. FREQ filters are second-order, Q 0.707: the extension carries the same ones
    let (shape, hz) = match sat_freq {
        0 => (SatShape::LowPass, SAT_LOW_HZ),
        2 => (SatShape::HighPass, SAT_HIGH_HZ),
        _ => (SatShape::Flat, 1000.0),
    };
    let ext = Hg2Ext {
        shape,
        hz,
        q: std::f64::consts::FRAC_1_SQRT_2,
        order: 2,
        drive_db: DENSITY_DB * f64::from(k[11]) / 100.0,
        calibration_db: CAL_DB * (f64::from(k[13].round()) - 1.0),
        pentode_tol_db: 0.0,
        triode_tol_db: 0.0,
        sat_tol_db: 0.0,
        solo_sat: false,
    };
    (hg, ext)
}

/// One output meter: VU (300 ms mean square) or PPM (5 ms rise, 1.7 s per 20 dB fall on the peak)
#[derive(Clone, Copy, Default)]
struct Meter {
    v: f64,
}

struct Coefs {
    smooth: f64,
    vu: f64,
    ppm_rise: f64,
    ppm_fall: f64,
}

impl Meter {
    #[inline]
    fn push(&mut self, x: f64, ppm: bool, c: &Coefs) {
        if ppm {
            let a = x.abs();
            self.v = if a > self.v { self.v + c.ppm_rise * (a - self.v) } else { self.v * c.ppm_fall };
        } else {
            self.v += c.vu * (x * x - self.v);
        }
    }

    fn db(&self, ppm: bool) -> f64 {
        if ppm { 20.0 * log10(self.v.max(1e-9)) } else { 10.0 * log10(self.v.max(1e-12)) }
    }
}

/// The units on the channels: one per stereo pair (or a mono one)
struct Hg2Processor {
    units: Vec<Hg2>,
    channels: usize,
    knobs: [f32; 15],
    coefs: Coefs,
    /// The input gain (linear) and the wet amount in use, smoothed toward their targets
    gain: f64,
    wet: f64,
    gain_target: f64,
    wet_target: f64,
    meters: [Meter; 2],
}

impl std::fmt::Debug for Hg2Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hg2Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Hg2Processor {
    fn apply(&mut self) {
        let (hg, ext) = settings(&self.knobs);
        for unit in &mut self.units {
            unit.set_ext(Some(&ext));
            unit.set(&hg);
        }
        self.gain_target = pow(10.0, f64::from(self.knobs[INPUT_GAIN]) / 20.0);
        self.wet_target =
            if self.knobs[BYPASS].round() >= 1.0 { 0.0 } else { f64::from(self.knobs[MIX]) / 100.0 };
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let Some(k) = self.knobs.get_mut(index as usize) {
                    let (min, max) = (PARAMS[index as usize].1 as f32, PARAMS[index as usize].2 as f32);
                    *k = value.clamp(min, max);
                }
            }
            EventKind::AllSoundOff => self.reset(),
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Hg2::reset);
        self.meters = [Meter::default(); 2];
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let ppm = self.knobs[METER].round() >= 1.0;
        let mut channel = 0;
        let mut first = true;
        for unit in &mut self.units {
            let width = unit.channels();
            // The smoothed amounts restart from the same values for every unit, so the pairs agree
            let (mut gain, mut wet) = (self.gain, self.wet);
            for i in at..at + n {
                gain += self.coefs.smooth * (self.gain_target - gain);
                wet += self.coefs.smooth * (self.wet_target - wet);
                let mut dry = [0.0f32; 2];
                let mut frame = [0.0f32; 2];
                for c in 0..width {
                    let x = cx.buffers.in_out(channel + c)[i];
                    dry[c] = x;
                    frame[c] = (f64::from(x) * gain) as f32;
                }
                unit.process(&mut frame[..width]);
                for c in 0..width {
                    let y = f64::from(frame[c]) * wet + f64::from(dry[c]) * (1.0 - wet);
                    cx.buffers.in_out(channel + c)[i] = y as f32;
                    if first {
                        self.meters[c].push(y, ppm, &self.coefs);
                    }
                }
            }
            if first {
                self.gain = gain;
                self.wet = wet;
                first = false;
            }
            channel += width;
        }
    }
}

impl Processor for Hg2Processor {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events = cx.events;
        let mut e = 0;
        let mut at = 0;
        while at < frames {
            while e < events.len() && (events[e].offset as usize) <= at {
                self.event(events[e].kind);
                e += 1;
            }
            // The dials move at the grid, or at the next event
            self.apply();
            let mut end = (at + GRID).min(frames);
            if e < events.len() {
                end = end.min(events[e].offset as usize).max(at + 1);
            }
            self.run(cx, at, end - at);
            at = end;
        }
        for ev in &events[e..] {
            self.event(ev.kind);
        }
        if let Some(writer) = cx.display.as_mut() {
            let ppm = self.knobs[METER].round() >= 1.0;
            let values = [self.meters[0].db(ppm) as f32, self.meters[1].db(ppm) as f32];
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn latency(&self) -> u32 {
        self.units.first().map_or(0, Hg2::latency)
    }

    fn reset(&mut self) {
        Hg2Processor::reset(self);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels {
            return Adopted::No;
        }
        std::mem::swap(&mut self.units, &mut old.units);
        self.gain = old.gain;
        self.wet = old.wet;
        self.meters = old.meters;
        self.apply();
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; 15];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    while left > 0 {
        let width = left.min(2);
        units.push(Hg2::new(rate, width));
        left -= width;
    }
    let coefs = Coefs {
        smooth: 1.0 - exp(-1.0 / (SMOOTH * rate)),
        vu: 1.0 - exp(-1.0 / (VU_TIME * rate)),
        ppm_rise: 1.0 - exp(-1.0 / (PPM_RISE * rate)),
        ppm_fall: exp(-std::f64::consts::LN_10 * PPM_FALL_DB / 20.0 / (PPM_FALL_S * rate)),
    };
    let mut p = Hg2Processor {
        units,
        channels,
        knobs,
        coefs,
        gain: 1.0,
        wet: 1.0,
        gain_target: 1.0,
        wet_target: 1.0,
        meters: [Meter::default(); 2],
    };
    p.apply();
    // Start at the dials, not gliding from unity
    p.gain = p.gain_target;
    p.wet = p.wet_target;
    Ok(Box::new(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48000.0;

    fn coefs() -> Coefs {
        Coefs {
            smooth: 1.0 - exp(-1.0 / (SMOOTH * RATE)),
            vu: 1.0 - exp(-1.0 / (VU_TIME * RATE)),
            ppm_rise: 1.0 - exp(-1.0 / (PPM_RISE * RATE)),
            ppm_fall: exp(-std::f64::consts::LN_10 / (PPM_FALL_S * RATE)),
        }
    }

    /// VU: a steady sine of 1.0 peak reads -3 dB (rms) and gets 63 % of the way (in power) in 300 ms
    #[test]
    fn vu_ballistics() {
        let c = coefs();
        let mut m = Meter::default();
        let n = (0.3 * RATE) as usize;
        for i in 0..n {
            m.push((2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin(), false, &c);
        }
        // the mean square of the sine is 0.5: 63.2 % of it after one time constant
        assert!((m.v / 0.5 - 0.632).abs() < 0.02, "{}", m.v / 0.5);
        for i in n..n * 30 {
            m.push((2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin(), false, &c);
        }
        assert!((m.db(false) + 3.01).abs() < 0.1, "{}", m.db(false));
    }

    /// PPM: a peak is read within 5 ms to a few dB and in 25 ms to 1 dB; it falls 20 dB in 1.7 s
    #[test]
    fn ppm_ballistics() {
        let c = coefs();
        let mut m = Meter::default();
        let at = |n: usize, m: &mut Meter| -> f64 {
            for _ in 0..n {
                m.push(1.0, true, &c);
            }
            m.db(true)
        };
        let five = at((0.005 * RATE) as usize, &mut m);
        assert!(five > -4.5 && five < -3.0, "{five}");
        let rest = at((0.020 * RATE) as usize, &mut m);
        assert!(rest > -1.0, "{rest}");
        let top = at((0.1 * RATE) as usize, &mut m);
        let mut fall = top;
        for _ in 0..(1.7 * RATE) as usize {
            m.push(0.0, true, &c);
        }
        fall = m.db(true) - fall;
        assert!((fall + 20.0).abs() < 0.5, "{fall}");
    }

    /// The mapping: the hardware's neutral at the defaults
    #[test]
    fn defaults_map_to_the_hardware() {
        let k: [f32; 15] = PARAMS.map(|p| p.3 as f32);
        let (hg, ext) = settings(&k);
        assert_eq!(hg, Hg2Settings::default());
        assert_eq!(ext.drive_db, 0.0);
        assert_eq!(ext.calibration_db, 0.0);
        assert_eq!(hg.air_amount, 4.0);
    }
}
