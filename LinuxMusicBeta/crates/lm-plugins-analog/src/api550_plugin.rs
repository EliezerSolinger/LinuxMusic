//! The API 550A and 550B plugins' shared body (`lm_dsp::analog::api550`): one engine, two descriptors.
//!
//! The controls as the panel: each band a frequency switch (an index into the band's table), a gain (dB, the panel's
//! steps: 0, 2, 4, 6, 9, 12, boost or cut: a value between is snapped to the nearest step), and on the first and last band
//! a PEAK/SHELF switch; the 550A also a band-pass switch; IN/OUT.
//!
//! A mono channel is one unit; a stereo one a matched pair (the same controls, two units whose parts differ by their
//! seeds' tolerances); more channels, pairs and a last unit.

use std::any::Any;

use lm_base::Result;
use lm_dsp::analog::api550::{Api550, Api550Settings, BandSettings, Model, STEPS_DB};
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, StateView};
use lm_render::{Adopted, EventKind, ProcessContext, Processor};
use lm_state::{FieldSpec, MAX_SAFE_INT, NodeSchema, ParamSpec, Scale, Value};

pub type Param = (&'static str, f64, f64, f64, Scale);

/// The most parameters of either unit
pub const MAX_KNOBS: usize = 11;

const fn freq(key: &'static str, max: f64, def: f64) -> Param {
    (key, 0.0, max, def, Scale::Stepped)
}
const fn gain(key: &'static str) -> Param {
    (key, -12.0, 12.0, 0.0, Scale::Stepped)
}
const fn switch(key: &'static str, def: f64) -> Param {
    (key, 0.0, 1.0, def, Scale::Stepped)
}

/// The 550A's: low, mid, high; band-pass; in
pub const PARAMS_A: [Param; 10] = [
    freq("lowFrequency", 6.0, 3.0),
    gain("lowGain"),
    switch("lowShelf", 0.0),
    freq("midFrequency", 6.0, 4.0),
    gain("midGain"),
    freq("highFrequency", 6.0, 3.0),
    gain("highGain"),
    switch("highShelf", 0.0),
    switch("bandPass", 0.0),
    switch("in", 1.0),
];

/// The 550B's: low, low-mid, high-mid, high; in
pub const PARAMS_B: [Param; 11] = [
    freq("lowFrequency", 6.0, 3.0),
    gain("lowGain"),
    switch("lowShelf", 0.0),
    freq("lowMidFrequency", 6.0, 3.0),
    gain("lowMidGain"),
    freq("highMidFrequency", 6.0, 2.0),
    gain("highMidGain"),
    freq("highFrequency", 6.0, 3.0),
    gain("highGain"),
    switch("highShelf", 0.0),
    switch("in", 1.0),
];

pub fn params(model: Model) -> &'static [Param] {
    match model {
        Model::A => &PARAMS_A,
        Model::B => &PARAMS_B,
    }
}

pub fn schemas(model: Model, type_name: &'static str) -> Vec<NodeSchema> {
    let mut s = match model {
        // the 550A's switches had five positions a band in version 1; the panel has seven
        Model::A => NodeSchema::new(type_name, 2).upgrade(1, upgrade_a_1),
        Model::B => NodeSchema::new(type_name, 1),
    };
    for (key, min, max, def, scale) in params(model) {
        s = s.param(ParamSpec::new(key, *min, *max, *def).scale(*scale));
    }
    vec![s.field(FieldSpec::int("unit", 0, MAX_SAFE_INT, 0).drawn()).field(FieldSpec::bool("reference", false))]
}

/// Version 1 of the 550A had five frequency positions a band (low 50 to 400 Hz, mid 400 Hz to 5 kHz, high 5 to 15 kHz); the
/// panel has seven (30 to 400 Hz, 200 Hz to 5 kHz, 2.5 to 20 kHz): each old position moves to the new index of the same
/// frequency
pub fn upgrade_a_1(state: Value) -> Result<Value> {
    const MOVES: [(&str, [u8; 5]); 3] =
        [("lowFrequency", [2, 3, 4, 5, 6]), ("midFrequency", [1, 3, 4, 5, 6]), ("highFrequency", [1, 2, 3, 4, 5])];
    let Some(params) = state.get("params") else { return Ok(state) };
    let mut params = params.clone();
    for (key, to) in MOVES {
        let Some(old) = params.get(key).and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64))) else { continue };
        let new = f64::from(to[(old.round().max(0.0) as usize).min(4)]);
        params = params.with(key, Value::real(new)?);
    }
    Ok(state.with("params", params))
}

/// A gain in dB snapped to the panel's nearest step: -5 to 5 (the sign the direction, the size the [`STEPS_DB`] entry)
pub fn step_of(db: f32) -> i8 {
    let magnitude = f64::from(db.abs());
    let nearest = (1..STEPS_DB.len())
        .min_by(|a, b| (STEPS_DB[*a] - magnitude).abs().total_cmp(&(STEPS_DB[*b] - magnitude).abs()))
        .unwrap_or(1) as i8;
    if magnitude < 1.0 { 0 } else if db < 0.0 { -nearest } else { nearest }
}

/// The panel's settings from the knobs (in the order of [`params`])
pub fn settings(model: Model, k: &[f32; MAX_KNOBS]) -> Api550Settings {
    let index = |v: f32| v.round().max(0.0) as usize;
    let on = |v: f32| v >= 0.5;
    let band = |f: f32, g: f32, shelf: bool| BandSettings { frequency: index(f), step: step_of(g), shelf };
    let mut s = Api550Settings::default();
    match model {
        Model::A => {
            s.bands[0] = band(k[0], k[1], on(k[2]));
            s.bands[1] = band(k[3], k[4], false);
            s.bands[2] = band(k[5], k[6], on(k[7]));
            s.band_pass = on(k[8]);
            s.in_circuit = on(k[9]);
        }
        Model::B => {
            s.bands[0] = band(k[0], k[1], on(k[2]));
            s.bands[1] = band(k[3], k[4], false);
            s.bands[2] = band(k[5], k[6], false);
            s.bands[3] = band(k[7], k[8], on(k[9]));
            s.in_circuit = on(k[10]);
        }
    }
    s
}

pub struct Api550Processor {
    model: Model,
    units: Vec<Api550>,
    channels: usize,
    knobs: [f32; MAX_KNOBS],
    unit: Option<u64>,
}

impl std::fmt::Debug for Api550Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api550Processor").field("model", &self.model).field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl Api550Processor {
    fn apply(&mut self) {
        let s = settings(self.model, &self.knobs);
        for unit in &mut self.units {
            unit.set(&s);
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } if value.is_finite() => {
                let list = params(self.model);
                if let (Some(k), Some(p)) = (self.knobs.get_mut(index as usize), list.get(index as usize)) {
                    *k = value.clamp(p.1 as f32, p.2 as f32);
                }
            }
            EventKind::AllSoundOff => self.units.iter_mut().for_each(Api550::reset),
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

impl Processor for Api550Processor {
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
    }

    fn reset(&mut self) {
        self.units.iter_mut().for_each(Api550::reset);
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.model != self.model || old.channels != self.channels || old.unit != self.unit {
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

pub fn build(model: Model, state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut knobs = [0.0f32; MAX_KNOBS];
    for (k, (key, ..)) in knobs.iter_mut().zip(params(model)) {
        *k = view.param_f32(key)?;
    }
    let unit = if view.boolean("reference")? { None } else { Some(view.int("unit")? as u64) };
    let channels = usize::from(cx.channels).max(1);
    let rate = f64::from(cx.spec.sample_rate);
    let mut units = Vec::new();
    let mut left = channels;
    let mut index = 0u64;
    while left > 0 {
        let width = left.min(2);
        let seed = unit.map(|u| u.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        units.push(Api550::new(model, rate, seed, width));
        left -= width;
        index += 1;
    }
    let mut p = Api550Processor { model, units, channels, knobs, unit };
    p.apply();
    Ok(Box::new(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state saved with five positions a band moves each switch to the same frequency among the seven
    #[test]
    fn version_1_positions_keep_their_frequencies() {
        let old: [[f64; 5]; 3] = [
            [50.0, 100.0, 200.0, 300.0, 400.0],
            [400.0, 800.0, 1500.0, 3000.0, 5000.0],
            [5000.0, 7000.0, 10000.0, 12500.0, 15000.0],
        ];
        for (b, key) in ["lowFrequency", "midFrequency", "highFrequency"].iter().enumerate() {
            for (i, f) in old[b].iter().enumerate() {
                let params = Value::empty_object().with(key, Value::real(i as f64).unwrap());
                let up = upgrade_a_1(Value::empty_object().with("params", params)).unwrap();
                let k = up.get("params").unwrap().get(key).unwrap().as_real().unwrap() as usize;
                assert_eq!(Model::A.bands()[b].frequencies[k], *f, "{key} {i}");
            }
        }
    }
}
