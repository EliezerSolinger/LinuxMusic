//! Black Box Analog Design HG-2 MS (`lm_dsp::analog::bad_hg2ms`): the mid/side harmonic generator (a Brainworx plugin;
//! no hardware exists). Two HG-2 channels, Mid and Side (or Left and Right with M/S off), each with IN/OUT, SATURATION, the
//! SAT. FREQ filter (type, frequency, Q or slope), SOLO, PENTODE, TRIODE, ALT TUBE, AIR, AIR AMOUNT, OUTPUT, BYPASS; and
//! the global STEREO MODE, TMT channel number, PARAMETER LINK, M/S, DENSITY, CALIBRATION, MONO MAKER, STEREO WIDTH, PARALLEL
//! MIX, OUTPUT, the toolbar's monitoring and the meters' ballistic. Stereo only: other channel counts pass through.
//!
//! State, version 1 (`m_` for the first channel (Mid), `s_` for the second (Side)), per channel:
//! `in` (IN/OUT 0/1; 0), `sat` (0–10; 0), `type` (the selector's positions from the lower left round to the lower right: 0 HIGH PASS, 1 BANDPASS, 2 FLAT, 3 BANDSTOP, 4 LOW PASS; 2), `freq`
//! (SAT. FREQ, 20–20000 Hz; 1000), `qs` (the second knob 0–1: slope 6–30 dB/oct on the high/low-pass, Q 0.1–1.0 on the
//! band types; 0.5), `solo` (0), `pentode` (0–10; 5), `triode` (0–10; 4), `alt` (0), `air` (AIR in; 0), `air_amount`
//! (0–10; 5 is the HG-2's +4 dB), `output` (0–10: 10 is unity; 6), `bypass` (0). Global: `ms` (1), `analog` (STEREO MODE: 0
//! digital, 1 analog; 0), `tmt` (channel 1–20; 1: flat), `link` (PARAMETER LINK; the interface's: stored only; 0),
//! `density` (-100–100 %; 0), `calibration` (0 DARK, 1 NORMAL, 2 BRIGHT; 1), `mono` (MONO MAKER 20–2000 Hz, 20 is off; 20),
//! `width` (0–400 %; 100), `mix` (0–100 %; 100), `out` (-12–12 dB; 0), `monitor` (0 off, 1 solo M, 2 solo S; 0), `meter`
//! (0 VU, 1 PPM; 0).
//!
//! Its live frame: the input and output meters, left and right, in dBFS, four little-endian `f32` (16 bytes).

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::bad_hg2::SatShape;
use lm_dsp::analog::bad_hg2ms::{Calibration, ChannelSettings, Hg2Ms, Hg2MsSettings, Monitor};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "bad-hg2ms";

macro_rules! channel {
    ($p:literal) => {
        [
            (concat!($p, "_in"), 0.0, 1.0, 0.0, Scale::Stepped, ""),
            (concat!($p, "_sat"), 0.0, 10.0, 0.0, Scale::Linear, ""),
            (concat!($p, "_type"), 0.0, 4.0, 2.0, Scale::Stepped, ""),
            (concat!($p, "_freq"), 20.0, 20000.0, 1000.0, Scale::Log, "Hz"),
            (concat!($p, "_qs"), 0.0, 1.0, 0.5, Scale::Linear, ""),
            (concat!($p, "_solo"), 0.0, 1.0, 0.0, Scale::Stepped, ""),
            (concat!($p, "_pentode"), 0.0, 10.0, 5.0, Scale::Linear, ""),
            (concat!($p, "_triode"), 0.0, 10.0, 4.0, Scale::Linear, ""),
            (concat!($p, "_alt"), 0.0, 1.0, 0.0, Scale::Stepped, ""),
            (concat!($p, "_air"), 0.0, 1.0, 0.0, Scale::Stepped, ""),
            (concat!($p, "_air_amount"), 0.0, 10.0, 5.0, Scale::Linear, ""),
            (concat!($p, "_output"), 0.0, 10.0, 6.0, Scale::Linear, ""),
            (concat!($p, "_bypass"), 0.0, 1.0, 0.0, Scale::Stepped, ""),
        ]
    };
}

/// Per channel, the parameters of one channel
const PER_CHANNEL: usize = 13;
const GLOBAL: usize = 12;
const N: usize = 2 * PER_CHANNEL + GLOBAL;

/// The parameters: key, min, max, default, scale, unit (Mid's, Side's, then the global ones)
const PARAMS: [(&str, f64, f64, f64, Scale, &str); N] = {
    let m = channel!("m");
    let s = channel!("s");
    let g = [
        ("ms", 0.0, 1.0, 1.0, Scale::Stepped, ""),
        ("analog", 0.0, 1.0, 0.0, Scale::Stepped, ""),
        ("tmt", 1.0, 20.0, 1.0, Scale::Stepped, ""),
        ("link", 0.0, 1.0, 0.0, Scale::Stepped, ""),
        ("density", -100.0, 100.0, 0.0, Scale::Linear, "%"),
        ("calibration", 0.0, 2.0, 1.0, Scale::Stepped, ""),
        ("mono", 20.0, 2000.0, 20.0, Scale::Log, "Hz"),
        ("width", 0.0, 400.0, 100.0, Scale::Linear, "%"),
        ("mix", 0.0, 100.0, 100.0, Scale::Linear, "%"),
        ("out", -12.0, 12.0, 0.0, Scale::Linear, "dB"),
        ("monitor", 0.0, 2.0, 0.0, Scale::Stepped, ""),
        ("meter", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ];
    let mut all = [("", 0.0, 0.0, 0.0, Scale::Linear, ""); N];
    let mut i = 0;
    while i < PER_CHANNEL {
        all[i] = m[i];
        all[PER_CHANNEL + i] = s[i];
        i += 1;
    }
    let mut j = 0;
    while j < GLOBAL {
        all[2 * PER_CHANNEL + j] = g[j];
        j += 1;
    }
    all
};

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.bad-hg2ms.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 16 }),
    build,
    tests: TestHints::new(),
};

fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:bad-hg2ms", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s]
}

fn channel(k: &[f32]) -> ChannelSettings {
    ChannelSettings {
        sat_on: k[0].round() >= 1.0,
        saturation: f64::from(k[1]) / 10.0,
        shape: match k[2].round() as i32 {
            0 => SatShape::HighPass,
            1 => SatShape::BandPass,
            3 => SatShape::BandStop,
            4 => SatShape::LowPass,
            _ => SatShape::Flat,
        },
        sat_hz: f64::from(k[3]),
        q_slope: f64::from(k[4]),
        solo: k[5].round() >= 1.0,
        pentode: f64::from(k[6]) / 10.0,
        triode: f64::from(k[7]) / 10.0,
        alt: k[8].round() >= 1.0,
        air: k[9].round() >= 1.0,
        air_amount: f64::from(k[10]) / 10.0,
        output: f64::from(k[11]) / 10.0,
        bypass: k[12].round() >= 1.0,
    }
}

/// The settings the dials make
fn settings(k: &[f32; N]) -> Hg2MsSettings {
    let g = &k[2 * PER_CHANNEL..];
    Hg2MsSettings {
        ch: [channel(&k[..PER_CHANNEL]), channel(&k[PER_CHANNEL..2 * PER_CHANNEL])],
        ms: g[0].round() >= 1.0,
        analog: g[1].round() >= 1.0,
        tmt: g[2].round() as i32,
        density: f64::from(g[4]) / 100.0,
        calibration: match g[5].round() as i32 {
            0 => Calibration::Dark,
            2 => Calibration::Bright,
            _ => Calibration::Normal,
        },
        mono_hz: f64::from(g[6]),
        width: f64::from(g[7]) / 100.0,
        mix: f64::from(g[8]) / 100.0,
        output_db: f64::from(g[9]),
        monitor: match g[10].round() as i32 {
            1 => Monitor::Mid,
            2 => Monitor::Side,
            _ => Monitor::Off,
        },
        ppm: g[11].round() >= 1.0,
    }
}

struct Hg2MsProcessor {
    /// The unit for the first two channels; none on a mono track (passes through)
    unit: Option<Hg2Ms>,
    channels: usize,
    knobs: [f32; N],
}

impl std::fmt::Debug for Hg2MsProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hg2MsProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Hg2MsProcessor {
    fn apply(&mut self) {
        let s = settings(&self.knobs);
        if let Some(u) = &mut self.unit {
            u.set(&s);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let Some(k) = self.knobs.get_mut(index as usize) {
                    let (min, max) = (PARAMS[index as usize].1 as f32, PARAMS[index as usize].2 as f32);
                    *k = value.clamp(min, max);
                }
            }
            EventKind::AllSoundOff => {
                if let Some(u) = &mut self.unit {
                    u.reset();
                }
            }
            _ => {}
        }
    }

    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let Some(unit) = &mut self.unit else { return };
        for i in at..at + n {
            let mut frame = [cx.buffers.in_out(0)[i], cx.buffers.in_out(1)[i]];
            unit.process(&mut frame);
            cx.buffers.in_out(0)[i] = frame[0];
            cx.buffers.in_out(1)[i] = frame[1];
        }
    }
}

impl Processor for Hg2MsProcessor {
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
            let values = self.unit.as_ref().map_or([-120.0; 4], |u| u.meters());
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&(v as f32).to_le_bytes());
                }
            });
        }
    }

    fn latency(&self) -> u32 {
        self.unit.as_ref().map_or(0, Hg2Ms::latency)
    }

    fn reset(&mut self) {
        if let Some(u) = &mut self.unit {
            u.reset();
        }
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels {
            return Adopted::No;
        }
        std::mem::swap(&mut self.unit, &mut old.unit);
        self.apply();
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; N];
    for (k, (key, ..)) in knobs.iter_mut().zip(PARAMS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let unit = (channels >= 2).then(|| Hg2Ms::new(f64::from(cx.spec.sample_rate)));
    let mut p = Hg2MsProcessor { unit, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
