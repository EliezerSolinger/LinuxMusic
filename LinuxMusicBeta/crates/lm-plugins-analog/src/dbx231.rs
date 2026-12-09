//! dbx 231 dual 31-band graphic equalizer (`lm_dsp::analog::dbx231`): each channel's INPUT GAIN, LOW CUT, EQ BYPASS,
//! RANGE and its 31 sliders.
//!
//! State, version 1, for each channel (1, 2): `gain<n>` (-12–+12 dB; 0), `lowCut<n>`, `bypass<n>` (switches, off),
//! `range<n>` (switch: on +-12 dB, off +-6; on), `band<n>_<i>` (i 0–30, 20 Hz to 20 kHz; -1 full cut – 1 full boost;
//! 0).
//!
//! A mono channel is the unit's channel 1; a stereo one its two; more channels, more units (channel 1's and 2's
//! controls alternately).
//!
//! The window's live frame, for each of the two channels: the output's level (dBu) and CLIP (1 lit): four
//! little-endian `f32`.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::dbx231::{ChannelSettings, Dbx231};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, Ports, StateView, TestHints, Velocity};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

pub const ID: &str = "dbx231";

/// The parameters' keys: channel 1's 35, then channel 2's
pub const KEYS: [&str; 70] = [
    "gain1", "lowCut1", "bypass1", "range1", "band1_0", "band1_1", "band1_2", "band1_3", "band1_4", "band1_5",
    "band1_6", "band1_7", "band1_8", "band1_9", "band1_10", "band1_11", "band1_12", "band1_13", "band1_14", "band1_15",
    "band1_16", "band1_17", "band1_18", "band1_19", "band1_20", "band1_21", "band1_22", "band1_23", "band1_24",
    "band1_25", "band1_26", "band1_27", "band1_28", "band1_29", "band1_30", "gain2", "lowCut2", "bypass2", "range2",
    "band2_0", "band2_1", "band2_2", "band2_3", "band2_4", "band2_5", "band2_6", "band2_7", "band2_8", "band2_9",
    "band2_10", "band2_11", "band2_12", "band2_13", "band2_14", "band2_15", "band2_16", "band2_17", "band2_18",
    "band2_19", "band2_20", "band2_21", "band2_22", "band2_23", "band2_24", "band2_25", "band2_26", "band2_27",
    "band2_28", "band2_29", "band2_30",
];

/// Each channel's first four: key's stem, min, max, default, scale; then its 31 bands
const HEAD: [(f64, f64, f64, Scale); 4] = [
    (-12.0, 12.0, 0.0, Scale::Linear),
    (0.0, 1.0, 0.0, Scale::Stepped),
    (0.0, 1.0, 0.0, Scale::Stepped),
    (0.0, 1.0, 1.0, Scale::Stepped),
];

fn range(i: usize) -> (f64, f64, f64, Scale) {
    let k = i % 35;
    if k < 4 { HEAD[k] } else { (-1.0, 1.0, 0.0, Scale::Linear) }
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.dbx231.name",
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
    let mut s = NodeSchema::new("plugin:dbx231", 1);
    for (i, key) in KEYS.iter().enumerate() {
        let (min, max, def, scale) = range(i);
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if i % 35 == 0 {
            p = p.unit("dB");
        }
        s = s.param(p);
    }
    vec![s]
}

fn channel(k: &[f32; 70], c: usize) -> ChannelSettings {
    let k = &k[35 * c..35 * (c + 1)];
    let mut bands = [0.0; 31];
    for (b, v) in bands.iter_mut().zip(&k[4..]) {
        *b = f64::from(*v);
    }
    ChannelSettings { gain_db: f64::from(k[0]), low_cut: k[1] >= 0.5, bypass: k[2] >= 0.5, wide: k[3] >= 0.5, bands }
}

struct Dbx231Processor {
    units: Vec<Dbx231>,
    channels: usize,
    knobs: [f32; 70],
}

impl std::fmt::Debug for Dbx231Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dbx231Processor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Dbx231Processor {
    fn apply(&mut self) {
        let s = [channel(&self.knobs, 0), channel(&self.knobs, 1)];
        for unit in &mut self.units {
            for (c, settings) in s.iter().enumerate().take(unit.channels()) {
                unit.set(c, settings);
            }
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                if let Some(k) = self.knobs.get_mut(index as usize) {
                    let (min, max, ..) = range(index as usize);
                    *k = value.clamp(min as f32, max as f32);
                }
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Dbx231::reset),
            _ => {}
        }
    }
    fn run(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let mut channel = 0;
        for unit in &mut self.units {
            let width = unit.channels();
            for i in at..at + n {
                let mut frame = [0.0f32; 2];
                for (c, x) in frame.iter_mut().enumerate().take(width) {
                    *x = cx.buffers.in_out(channel + c)[i];
                }
                unit.process(&mut frame[..width]);
                for (c, x) in frame.iter().enumerate().take(width) {
                    cx.buffers.in_out(channel + c)[i] = *x;
                }
            }
            channel += width;
        }
    }
}

impl Processor for Dbx231Processor {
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
            let first = &self.units[0];
            let mut values = [0.0f32; 4];
            for c in 0..2 {
                let (level, clip) = first.meter(c);
                values[2 * c] = level as f32;
                values[2 * c + 1] = if clip { 1.0 } else { 0.0 };
            }
            writer.write(|frame| {
                frame.fill(0);
                for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    chunk.copy_from_slice(&v.to_le_bytes());
                }
            });
        }
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Dbx231::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.channels != self.channels {
            return Adopted::No;
        }
        std::mem::swap(&mut self.units, &mut old.units);
        self.apply();
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; 70];
    for (k, key) in knobs.iter_mut().zip(KEYS) {
        *k = view.param_f32(key)?;
    }
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let units = (0..channels.div_ceil(2)).map(|u| Dbx231::new(rate, (channels - 2 * u).min(2))).collect();
    let mut p = Dbx231Processor { units, channels, knobs };
    p.apply();
    Ok(Box::new(p))
}
