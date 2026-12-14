//! Vocoder 16: a sixteen-band vocoder box of the seventies. The modulator (the routed key, the unit's sidechain input)
//! is split into sixteen fixed bands; each band follows the modulator's level in its band (an envelope with a decay
//! law by band: the low bands follow slowly, the high ones quickly); the carrier (the channel's own signal) goes
//! through the same sixteen bands and is shaped by those envelopes, each band at its own LEVEL; the sixteen are summed
//! and sent to the outputs, with PAN between them. Ported from the swh-plugins `vocoder` (LADSPA label `vocoder`, id
//! 1337; `ladspa/vocoder_1337.c` and its `.xml`, maker Achim Settelmeier, adapted by Josh Green and Hexasoft; the set's
//! license is GPL, as the XML states). Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The sound is the original's, operation by operation (single precision where the C is `LADSPA_Data`, double where
//! its expression is double): the band filter is the two-stage state-variable pair of the original (`doBandpasses`),
//! the band frequencies are the original's stretch (150 Hz to 570 Hz over the first four bands, then 600 * 1.23^(a-4)
//! on the rest), the attack and decay coefficients are the original's own law (`att` uses `exp(freq / rate)`, as the
//! original writes it), the envelopes follow |band| with the decay of the band from the original's table, the levels
//! are clamped to 0..1, and the output is the sum times the original's main volume (16) and the pan's gains.
//!
//! The ports, as the original has them: Formant-in (the modulator) is the sidechain key; Carrier-in is the channel's
//! signal. The effect is stereo, so the carrier is the mean of the two sides (a mono carrier fed to both sides comes
//! through unchanged) and the key likewise; the output is the original's two outputs, Output-out on the left and
//! Output2-out on the right. Nothing routed to the key: the original has no such case (a LADSPA host connects its
//! formant input), so the port takes the carrier as its own modulator, as the rack's effects without a key do.
//!
//! Departures, each for the sound at its defaults (docs/ladspa-port-prompt.md): the original's defaults are one band,
//! all band levels at 0 and a pan of -100 (the right output muted), so at its defaults it is silent. Here the defaults
//! are sixteen bands, the levels at 0.5, and the pan centred. The band count and the pan keep the original's ranges
//! (1 to 16 bands; -100 to +100). The mono channel is one signal on both sides (the pan is at rest there).
//!
//! One plain defect is fixed: the original's envelope decays are per sample, so its envelope times in milliseconds
//! scale with the sample rate (a 96 kHz run follows twice as fast, and its level differs from 48 kHz by more than the
//! ripple explains). Here each decay is taken for the 48 kHz the original was tuned at: d(rate) = 1 - (1 - d)^(48000 /
//! rate). At 48 kHz this is the original's own coefficient (the A/B residues are the same to the float's rounding).
//! The original's other laws are kept as they are: the decay table's three rows per step, the band frequencies and
//! the attack law, and a band count change clearing the band filters but not the envelopes.
//!
//! A band count change is a crossfade, not a cut: the original clears its filters and the sound jumps. Here the old
//! filter bank runs on as a ghost and its weight falls from 1 to 0 over 30 ms while the re-tuned bank's rises (the
//! new bank starts from cleared states, as the original's does). The first tuning, at the start, has no sound to fade
//! from and is the original's. The bank is copied, never allocated, on the audio thread. A change during a fade is
//! queued: the newest count waits for the fade to end and then fades in (the counts in between are dropped), so a
//! fade never restarts from a half-faded sound.
//!
//! Plain departure, for the silence: the band states and the envelopes below 1e-30 are taken for zero (-600 dB). The
//! original has no such guard, so its decays of a silence pass through the subnormal range.
//!
//! The original reads its controls once per run of its host; here the levels and the pan glide over each piece of the
//! rack (`Knobs::ramp`, as the other units do), so a control moved during a tone does not click. At steady values this
//! is the same. The pan glides as a continuous value: the original truncates it to a whole number, and the stepped
//! control gives whole numbers, so only a glide between two of them differs (by less than one step of the pan).
//!
//! Latency: none (the original has no latency port). The live frame: the sixteen envelopes, the highest level of each
//! band since the last frame (linear, as the envelope is: the LEDs of the face read it in dB), sixteen little-endian
//! `f32`s.

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "vocoder16";

/// The fixed number of bands (the original's MAX_BANDS)
pub const BANDS: usize = 16;
/// The main volume of the original (its AMPLIFIER, 16)
const MAIN_VOL: f32 = 16.0;
/// The level each band starts at: the original's zero is silent (see the header)
const DEFAULT_LEVEL: f64 = 0.5;
/// The live frame: the sixteen envelopes
pub const FRAME_LEN: usize = BANDS;
pub const FRAME_BYTES: usize = FRAME_LEN * 4;

/// The knobs, in the order of the schema's params: the band count, the pan, then the sixteen levels
const BAND_COUNT: usize = 0;
const PAN: usize = 1;
const LEVEL: usize = 2;
const KNOBS: usize = LEVEL + BANDS;

const KEYS: [&str; KNOBS] = [
    "bands", "pan", "level1", "level2", "level3", "level4", "level5", "level6", "level7", "level8", "level9",
    "level10", "level11", "level12", "level13", "level14", "level15", "level16",
];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.vocoder16.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut node = NodeSchema::new("plugin:vocoder16", 1)
        .param(ParamSpec::new("bands", 1.0, BANDS as f64, BANDS as f64).scale(Scale::Stepped))
        .param(ParamSpec::new("pan", -100.0, 100.0, 0.0).scale(Scale::Stepped));
    for key in &KEYS[LEVEL..] {
        node = node.param(ParamSpec::new(*key, 0.0, 1.0, DEFAULT_LEVEL));
    }
    vec![node]
}

/// The gains of the pan, as the original computes them: a pan to the right reduces the left, to the left the right
/// (here on the continuous pan, so that it glides; at a whole number it is the original's)
#[inline]
fn pan_gains(pan: f32) -> (f32, f32) {
    let (mut fl, mut fr) = (1.0f32, 1.0f32);
    if pan != 0.0 {
        if pan > 0.0 {
            fl = ((100.0 - pan as f64) / 100.0) as f32;
        } else {
            fr = ((100.0 + pan as f64) / 100.0) as f32;
        }
    }
    (fl, fr)
}

/// The decay of a band's envelope: the original's table, three bands to a step (1/100 for the lowest four bands, then
/// 1/125, 1/166, 1/200 and 1/250)
fn decay_of(band: usize) -> f32 {
    let divisor = match band {
        0..=3 => 100.0,
        4..=6 => 125.0,
        7..=9 => 166.0,
        10..=12 => 200.0,
        _ => 250.0,
    };
    (1.0f64 / divisor) as f32
}

/// A non-finite sample is a silent one
#[inline]
fn clean(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// Below this magnitude a state or an envelope is taken for zero: -600 dB, inaudible, and it keeps the decays of a
/// silence out of the subnormal range (where each operation is many times slower)
const FLUSH: f32 = 1e-30;

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < FLUSH { 0.0 } else { x }
}

/// The band count changes by a crossfade of this many seconds: the old filter bank runs on as the ghost and fades out
const CROSSFADE: f32 = 0.03;

/// One band's bandpass (the original's `struct bandpasses`, one band): coefficients and the two state-variable stages
#[derive(Clone, Copy, Default)]
struct Band {
    c: f32,
    f: f32,
    att: f32,
    high1: f32,
    mid1: f32,
    low1: f32,
    high2: f32,
    mid2: f32,
    low2: f32,
    y: f32,
}

impl Band {
    /// `doBandpasses` for one sample, in the original's order of operations (the states flushed, see [`FLUSH`])
    #[inline]
    fn run(&mut self, sample: f32) {
        self.high1 = flush(sample - self.f * self.mid1 - self.low1);
        self.mid1 = flush(self.mid1 + self.high1 * self.c);
        self.low1 = flush(self.low1 + self.mid1);

        self.high2 = flush(self.low1 - self.f * self.mid2 - self.low2);
        self.mid2 = flush(self.mid2 + self.high2 * self.c);
        self.low2 = flush(self.low2 + self.mid2);
        self.y = flush(self.high2 * self.att);
    }

    /// The states, not the coefficients
    fn clear_state(&mut self) {
        self.high1 = 0.0;
        self.mid1 = 0.0;
        self.low1 = 0.0;
        self.high2 = 0.0;
        self.mid2 = 0.0;
        self.low2 = 0.0;
        self.y = 0.0;
    }
}

/// One filter bank: the modulator's and the carrier's bands of a band count, each band's decay and envelope. The unit
/// has a live bank and, while a band count change fades, the old one as its ghost (both preallocated, copied not built)
#[derive(Clone, Copy)]
struct Bank {
    /// The modulator's bands (the key)
    formant: [Band; BANDS],
    /// The carrier's bands: a copy of the modulator's at each retune, as the original copies its struct
    carrier: [Band; BANDS],
    decay: [f32; BANDS],
    /// Each band's envelope (the original's `oldval`): not cleared by a retune
    oldval: [f32; BANDS],
    /// The band count the filters are tuned for (-1: none yet, as the original starts)
    count: i32,
}

impl Bank {
    fn empty() -> Self {
        Self {
            formant: [Band::default(); BANDS],
            carrier: [Band::default(); BANDS],
            decay: [0.0; BANDS],
            oldval: [0.0; BANDS],
            count: -1,
        }
    }
}

struct Vocoder {
    knobs: Knobs<KNOBS>,
    rate: f32,
    live: Bank,
    ghost: Bank,
    /// Frames of crossfade left: the ghost's weight falls from 1 to 0 over `fade_len` frames
    fade: u32,
    fade_len: u32,
    /// The newest band count asked for while a fade runs (-1: none): it starts its own fade when this one ends
    pending: i32,
    seen: [f32; BANDS],
}

impl Vocoder {
    fn new(knobs: Knobs<KNOBS>, rate: f32) -> Self {
        Self {
            knobs,
            rate,
            live: Bank::empty(),
            ghost: Bank::empty(),
            fade: 0,
            fade_len: (CROSSFADE * rate) as u32,
            pending: -1,
            seen: [0.0; BANDS],
        }
    }

    /// The band count the knob asks for, as the original reads it (out of range: all of them)
    fn bands(&self) -> usize {
        let n = self.knobs.get(BAND_COUNT) as i32;
        if (1..=BANDS as i32).contains(&n) { n as usize } else { BANDS }
    }

    /// The original's retune, when the count changes: the new bank's filters' states are cleared, their coefficients
    /// set for the bands in use (the stretch of the frequencies over the count), the carrier gets the modulator's
    /// bands, and the envelopes carry over. An established sound is crossfaded: the old bank becomes the ghost
    fn retune(&mut self, n: usize) {
        let mut next = self.live;
        next.count = n as i32;
        next.formant = [Band::default(); BANDS];
        for i in 0..n {
            let a = (16.0 * i as f64 / n as f64) as f32;
            let freq = if a < 4.0 {
                (150.0 + (420.0 * a) as f64 / 4.0) as f32
            } else {
                (600.0 * 1.23f64.powf(a as f64 - 4.0)) as f32
            };
            let c = ((freq * 2.0) as f64 * std::f64::consts::PI / self.rate as f64) as f32;
            let band = &mut next.formant[i];
            band.c = c * c;
            band.f = (0.4 / c as f64) as f32;
            band.att = (1.0 / (6.0 + ((((freq / self.rate) as f64).exp() - 1.0) * 10.0))) as f32;
            next.decay[i] = decay_of(a as usize);
            // the envelope's law per sample, at the rate the original was tuned for (48 kHz)
            next.decay[i] = 1.0 - (1.0 - next.decay[i]).powf((48_000.0 / self.rate) as f32);
        }
        next.carrier = next.formant;
        if self.live.count >= 0 {
            self.ghost = self.live;
            self.fade = self.fade_len;
        }
        self.live = next;
    }

    /// One frame of a bank: its bands summed with the levels (and each envelope's peak into `seen`)
    #[inline]
    fn voice(
        bank: &mut Bank,
        carrier: f32,
        modulator: f32,
        levels: &[Ramp; BANDS],
        i: usize,
        len: usize,
        seen: &mut [f32; BANDS],
    ) -> f32 {
        let mut sample = 0.0f32;
        for j in 0..bank.count as usize {
            bank.carrier[j].run(carrier);
            bank.formant[j].run(modulator);
            let env = bank.oldval[j];
            let env = flush(env + (bank.formant[j].y.abs() - env) * bank.decay[j]);
            bank.oldval[j] = env;
            let x = bank.carrier[j].y * env;
            sample += x * levels[j].at(i, len).clamp(0.0, 1.0);
            seen[j] = seen[j].max(env);
        }
        sample
    }
}

impl Effect for Vocoder {
    /// The modulator's routed key is the sidechain; the band count and the pan are the unit's controls
    const SIDECHAIN: bool = true;

    /// The pan sets the two sides apart: at rest on a mono channel
    const MONO_REST: &'static [(usize, f32)] = &[(PAN, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        // a change while a fade runs is queued: the newest count is kept (the ones in between are dropped), and it
        // starts its fade when the current one ends, so the sound never restarts a fade from a half-faded state
        let n = self.bands();
        if n as i32 == self.live.count {
            self.pending = -1;
        } else if self.fade > 0 {
            self.pending = n as i32;
        } else {
            self.retune(n);
        }
        let levels: [Ramp; BANDS] = std::array::from_fn(|b| self.knobs.ramp(LEVEL + b));
        let pan = self.knobs.ramp(PAN);
        let len = frames.len();
        for (i, frame) in frames.iter_mut().enumerate() {
            let carrier = (clean(frame[0]) + clean(frame[1])) * 0.5;
            let modulator = match key {
                Some(k) => (clean(k[i][0]) + clean(k[i][1])) * 0.5,
                None => carrier,
            };
            let live = Self::voice(&mut self.live, carrier, modulator, &levels, i, len, &mut self.seen);
            let mut sample = live;
            if self.fade > 0 {
                let weight = self.fade as f32 / self.fade_len as f32;
                let mut ghost_seen = [0.0f32; BANDS];
                let ghost = Self::voice(&mut self.ghost, carrier, modulator, &levels, i, len, &mut ghost_seen);
                sample = weight * ghost + (1.0 - weight) * live;
                self.fade -= 1;
            }
            let (fl, fr) = pan_gains(pan.at(i, len));
            frame[0] = sample * MAIN_VOL * fl;
            frame[1] = sample * MAIN_VOL * fr;
            // the fade has ended: the queued count, if it differs from the live bank, starts its own fade here
            if self.fade == 0 && self.pending >= 0 && self.pending != self.live.count {
                let next = self.pending as usize;
                self.pending = -1;
                self.retune(next);
            }
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        for b in self.live.formant.iter_mut().chain(self.live.carrier.iter_mut()) {
            b.clear_state();
        }
        self.live.oldval = [0.0; BANDS];
        self.ghost = Bank::empty();
        self.fade = 0;
        self.pending = -1;
        self.seen = [0.0; BANDS];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.live = old.live;
        self.ghost = old.ghost;
        self.fade = old.fade;
        self.pending = old.pending;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.seen);
        self.seen = [0.0; BANDS];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    EffectProcessor::build(cx, || Ok(Vocoder::new(knobs, rate)))
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    fn step(v: &mut Vocoder, frames: usize) {
        let mut buf = vec![[0.0f32; 2]; frames];
        v.process(&mut buf);
    }

    /// Two changes 10 ms apart: the second waits for the first fade (30 ms) to end, then fades in toward its count
    #[test]
    fn a_change_during_a_fade_waits_for_it_and_the_newest_count_wins() {
        let mut values = [0.5f32; KNOBS];
        values[BAND_COUNT] = 16.0;
        values[PAN] = 0.0;
        let mut v = Vocoder::new(Knobs::from_values(values), 48_000.0);
        step(&mut v, 100);
        assert_eq!(v.live.count, 16);

        v.set_param(BAND_COUNT, 8.0);
        step(&mut v, 1); // the first change: its fade starts (the old bank is the ghost)
        assert_eq!((v.live.count, v.ghost.count, v.fade), (8, 16, v.fade_len - 1));

        v.set_param(BAND_COUNT, 4.0);
        step(&mut v, 480); // 10 ms later: queued, the fade goes on
        assert_eq!((v.live.count, v.ghost.count, v.pending), (8, 16, 4));

        step(&mut v, 959); // the fade ends: the queued 4 starts its own fade, the 8 bank is the ghost now
        assert_eq!((v.live.count, v.ghost.count, v.pending), (4, 8, -1));
        assert_eq!(v.fade, v.fade_len);
    }
}

#[cfg(test)]
mod silence_tests {
    use super::*;

    /// Zero, or a normal number: never subnormal
    fn zero_or_normal(x: f32) -> bool {
        x == 0.0 || x.is_normal()
    }

    fn states(v: &Vocoder) -> impl Iterator<Item = f32> + '_ {
        [&v.live, &v.ghost].into_iter().flat_map(|bank| {
            bank.formant
                .iter()
                .chain(bank.carrier.iter())
                .flat_map(|b| [b.high1, b.mid1, b.low1, b.high2, b.mid2, b.low2, b.y])
                .chain(bank.oldval.iter().copied())
                .collect::<Vec<f32>>()
        })
    }

    /// A tone, then three seconds of silence, frame by frame: no state or envelope is ever subnormal, and at the end
    /// they have settled below -400 dB (the flush keeps a decay out of the subnormal range; a state the flush freezes,
    /// its partner being flushed, rests at about -540 dB)
    #[test]
    fn a_long_silence_never_reaches_the_subnormal_range() {
        let mut values = [0.5f32; KNOBS];
        values[BAND_COUNT] = BANDS as f32;
        values[PAN] = 0.0;
        let mut v = Vocoder::new(Knobs::from_values(values), 48_000.0);
        let mut tone: Vec<[f32; 2]> = (0..24_000)
            .map(|i| {
                let s = 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / 48_000.0).sin();
                [s, s]
            })
            .collect();
        v.process(&mut tone);
        for n in 0..144_000 {
            // silence in: the process writes its output into the frame, so each frame is zeroed before it
            let mut frame = [[0.0f32; 2]; 1];
            v.process(&mut frame);
            assert!(states(&v).all(zero_or_normal), "a subnormal state {n} frames into the silence");
        }
        assert!(states(&v).all(|x| x.abs() < 1e-20), "the silence does not settle");
    }
}
