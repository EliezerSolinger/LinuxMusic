//! Vectorscope (F-FX-029: legacy `plugins/Vectorscope`, Martin Pavelek's): a measuring instrument. The incoming
//! audio is passed through untouched and the last frames are published for the window, which draws the stereo
//! field from them.
//!
//! Signal path: none. A measuring instrument does not colour the sound (docs/rack-sound.md, section 2): `process`
//! never writes to the audio, there is no gain, no filter, no noise, no latency, so the output is the input bit for
//! bit, on any number of channels and for any block size (a mono channel is fed to the plugin on both sides and
//! comes back as their mean, `(x + x) / 2 == x` exactly). What the unit makes is the picture, and that is what was
//! audited:
//!
//! - the pairs are the signal's: left in slot 0, right in slot 1, in the order they were played (no swap, no
//!   scaling, no smoothing), whatever the block size (a block is only copied into the ring, a block longer than the
//!   ring keeps its end);
//! - a mono channel publishes `[x, x]`: the same value on both sides, which the window draws on the mid axis;
//! - only the first pair of channels is shown (channels 1 and 2 of a channel of four); the others pass untouched;
//! - a value that is not a number or is infinite is published as zero: the audio keeps it (it is not this
//!   instrument's to repair), but one such frame would otherwise poison the window's correlation and its trace for
//!   the 1024 frames it stays in the ring;
//! - `reset` empties the ring and its write position; `adopt` carries the ring over, so a rebuilt scope does not
//!   blank.
//!
//! State, version 1: the legacy's two switches, `logarithmic` (the amplitude on a logarithmic scale, to see small
//! values; off) and `linesMode` (lines between the frames, else points; on). The window applies both (the legacy
//! applies them when it paints, to the frames that arrived since the last paint); the plugin only keeps the frames.
//! The legacy has no other option (no high-quality or persistence knob: the trace fades along the frames of a
//! paint).
//!
//! The window's live frame, little-endian `f32`: the number of frames kept (up to [`POINTS`]) and then the
//! last [`POINTS`] frames, oldest first, as left and right (the unused ones, before the oldest kept, zero). The
//! newest frame is always the last pair, so a reader takes the newest `count` pairs from the end. A frame is the
//! raw sample pair, full scale 1.0: the screen's geometry (which way is mono, where the left goes) is the window's,
//! not the frame's.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "vectorscope";

/// The frames of a live frame: the legacy paints what came in since its last paint, about a sixtieth of a second
pub const POINTS: usize = 1024;
/// The numbers of a frame
pub const FRAME_FLOATS: usize = 1 + POINTS * 2;

const KEYS: [&str; 2] = ["logarithmic", "linesMode"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.vectorscope.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_FLOATS * 4 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:vectorscope", 1)
            .param(ParamSpec::new("logarithmic", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("linesMode", 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// What the window gets of a sample: itself, or zero when it is not a finite number
fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

struct Vector {
    /// The pair that records (the first)
    active: bool,
    ring: Vec<[f32; 2]>,
    /// Where the next frame goes
    write: usize,
    /// How many frames the ring holds, up to its length
    filled: usize,
    /// The live frame, worked out each time (allocated when built)
    scratch: Vec<f32>,
}

impl Vector {
    fn new(active: bool) -> Self {
        Self {
            active,
            ring: vec![[0.0; 2]; if active { POINTS } else { 1 }],
            write: 0,
            filled: 0,
            scratch: vec![0.0; if active { FRAME_FLOATS } else { 0 }],
        }
    }
}

impl Effect for Vector {
    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if !self.active {
            return;
        }
        // A block longer than the ring keeps its end
        let frames = &frames[frames.len().saturating_sub(POINTS)..];
        for f in frames {
            self.ring[self.write] = [finite(f[0]), finite(f[1])];
            self.write = (self.write + 1) % POINTS;
        }
        self.filled = (self.filled + frames.len()).min(POINTS);
    }

    fn reset(&mut self) {
        self.ring.fill([0.0; 2]);
        self.write = 0;
        self.filled = 0;
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.ring.len() != old.ring.len() {
            return false;
        }
        std::mem::swap(&mut self.ring, &mut old.ring);
        self.write = old.write;
        self.filled = old.filled;
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        // Oldest first: the ring from the write position on
        self.scratch[0] = self.filled as f32;
        for i in 0..POINTS {
            let f = self.ring[(self.write + i) % POINTS];
            self.scratch[1 + 2 * i] = f[0];
            self.scratch[2 + 2 * i] = f[1];
        }
        put_f32s(frame, &self.scratch);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // Both switches are the window's: they are read to prove the state is whole
    Knobs::<2>::from_state(state, &KEYS)?;
    let mut first = true;
    EffectProcessor::build(cx, || Ok(Vector::new(std::mem::take(&mut first))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn published(v: &mut Vector) -> Vec<f32> {
        let mut bytes = vec![0u8; FRAME_FLOATS * 4];
        v.display(&mut bytes);
        bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    #[test]
    fn the_last_frames_come_oldest_first() {
        let mut v = Vector::new(true);
        let mut frames: Vec<[f32; 2]> = (0..1500).map(|i| [i as f32, -(i as f32)]).collect();
        v.process(&mut frames[..700]);
        v.process(&mut frames[700..]);
        let out = published(&mut v);
        assert_eq!(out[0], POINTS as f32);
        assert_eq!(out[1], (1500 - POINTS) as f32, "the oldest kept");
        assert_eq!(out[2], -((1500 - POINTS) as f32));
        assert_eq!(out[FRAME_FLOATS - 2], 1499.0, "the newest is last");
    }

    #[test]
    fn a_young_ring_says_how_much_it_holds() {
        let mut v = Vector::new(true);
        v.process(&mut [[0.5, 0.25]; 10]);
        assert_eq!(published(&mut v)[0], 10.0);
        v.reset();
        assert_eq!(published(&mut v)[0], 0.0);
    }

    /// The frames as the window reads them: the newest `count` pairs, from the end of the frame
    fn newest(frame: &[f32]) -> Vec<[f32; 2]> {
        let count = frame[0] as usize;
        let pairs = &frame[1..];
        (POINTS - count..POINTS).map(|i| [pairs[2 * i], pairs[2 * i + 1]]).collect()
    }

    /// A stereo signal whose sides differ everywhere (no symmetry a swap or a shift could hide behind)
    fn stereo(n: usize) -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let t = i as f64 / 48_000.0;
                [(0.5 * (t * 440.0 * std::f64::consts::TAU).sin()) as f32, (0.25 * (t * 660.0 * std::f64::consts::TAU).cos()) as f32]
            })
            .collect()
    }

    /// The window's correlation of the frames (the rack face's: sum of l*r over the root of sum l^2 * sum r^2)
    fn correlation(pairs: &[[f32; 2]]) -> f64 {
        let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
        for p in pairs {
            let (l, r) = (f64::from(p[0]), f64::from(p[1]));
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        lr / (ll * rr).sqrt()
    }

    #[test]
    fn the_pairs_are_the_signals_own_untouched_and_in_order() {
        let signal = stereo(3000);
        let mut played = signal.clone();
        let mut v = Vector::new(true);
        v.process(&mut played);
        assert_eq!(played, signal, "the audio is not touched");
        let seen = newest(&published(&mut v));
        assert_eq!(seen.len(), POINTS);
        // bit for bit the last 1024 frames: left in slot 0, right in slot 1, no swap, no scaling, no shift
        for (a, b) in seen.iter().zip(&signal[3000 - POINTS..]) {
            assert_eq!(a[0].to_bits(), b[0].to_bits());
            assert_eq!(a[1].to_bits(), b[1].to_bits());
        }
    }

    #[test]
    fn the_frame_does_not_depend_on_the_block_size() {
        let signal = stereo(2500);
        let reference = {
            let mut v = Vector::new(true);
            v.process(&mut signal.clone());
            published(&mut v)
        };
        for block in [1usize, 7, 64, 100, 1023, 1024, 1025, 2500] {
            let mut v = Vector::new(true);
            for piece in signal.chunks(block) {
                v.process(&mut piece.to_vec());
            }
            assert_eq!(published(&mut v), reference, "blocks of {block}");
        }
    }

    #[test]
    fn a_young_ring_has_its_newest_frames_last_and_zeros_before() {
        let signal = stereo(300);
        let mut v = Vector::new(true);
        v.process(&mut signal.clone());
        let frame = published(&mut v);
        assert_eq!(frame[0], 300.0);
        assert_eq!(newest(&frame), signal);
        // the unused pairs, before the oldest kept, are zero
        assert!(frame[1..1 + 2 * (POINTS - 300)].iter().all(|x| *x == 0.0));
    }

    #[test]
    fn a_mono_channel_shows_the_same_value_on_both_sides() {
        // the processor feeds a mono channel to the plugin on both sides (effect.rs)
        let mut v = Vector::new(true);
        let mut mono: Vec<[f32; 2]> = stereo(500).iter().map(|f| [f[0], f[0]]).collect();
        v.process(&mut mono);
        let seen = newest(&published(&mut v));
        assert!(seen.iter().all(|p| p[0] == p[1]));
        assert!(seen.iter().any(|p| p[0].abs() > 0.4), "and it is the signal, not silence");
        assert!((correlation(&seen) - 1.0).abs() < 1e-12, "a mono signal reads +1");
    }

    #[test]
    fn the_frame_tells_in_phase_from_out_of_phase_from_one_sided() {
        let tone: Vec<f32> = (0..2048).map(|i| (0.4 * (i as f64 * 0.05).sin()) as f32).collect();
        let read = |make: &dyn Fn(f32) -> [f32; 2]| {
            let mut v = Vector::new(true);
            v.process(&mut tone.iter().map(|x| make(*x)).collect::<Vec<_>>());
            newest(&published(&mut v))
        };
        let inphase = read(&|x| [x, x]);
        let outphase = read(&|x| [x, -x]);
        let left = read(&|x| [x, 0.0]);
        assert!((correlation(&inphase) - 1.0).abs() < 1e-12);
        assert!((correlation(&outphase) + 1.0).abs() < 1e-12);
        // the left alone: the right slot is silent (correlation undefined, the face reads 0): not mixed into it
        assert!(left.iter().all(|p| p[1] == 0.0) && left.iter().any(|p| p[0].abs() > 0.3));
        // and the right alone lands in the right slot
        let right = read(&|x| [0.0, x]);
        assert!(right.iter().all(|p| p[0] == 0.0) && right.iter().any(|p| p[1].abs() > 0.3));
    }

    #[test]
    fn what_is_not_a_number_is_published_as_zero_and_the_audio_keeps_it() {
        let mut v = Vector::new(true);
        let mut frames = vec![[0.25, -0.25]; 100];
        frames[50] = [f32::NAN, 0.5];
        frames[60] = [0.5, f32::INFINITY];
        frames[70] = [f32::NEG_INFINITY, f32::NAN];
        v.process(&mut frames);
        assert!(frames[50][0].is_nan() && frames[60][1].is_infinite(), "the audio is not repaired here");
        let frame = published(&mut v);
        assert!(frame.iter().all(|x| x.is_finite()));
        let seen = newest(&frame);
        assert_eq!(seen[50], [0.0, 0.5]);
        assert_eq!(seen[60], [0.5, 0.0]);
        assert_eq!(seen[70], [0.0, 0.0]);
        assert_eq!(seen[51], [0.25, -0.25]);
        assert!(correlation(&seen).is_finite(), "so the window's correlation survives");
    }

    #[test]
    fn a_reset_forgets_and_the_next_frames_start_clean() {
        let mut v = Vector::new(true);
        v.process(&mut stereo(1500));
        v.reset();
        let frame = published(&mut v);
        assert!(frame.iter().all(|x| *x == 0.0));
        let signal = stereo(40);
        v.process(&mut signal.clone());
        let frame = published(&mut v);
        assert_eq!(frame[0], 40.0);
        assert_eq!(newest(&frame), signal);
    }

    #[test]
    fn a_rebuilt_scope_keeps_the_picture() {
        let signal = stereo(1300);
        let mut old = Vector::new(true);
        old.process(&mut signal.clone());
        let mut new = Vector::new(true);
        assert!(new.adopt(&mut old));
        assert_eq!(published(&mut new)[0], POINTS as f32);
        assert_eq!(newest(&published(&mut new)), signal[1300 - POINTS..]);
        // and goes on where the old one stopped
        new.process(&mut [[0.7, -0.7]]);
        assert_eq!(*newest(&published(&mut new)).last().unwrap(), [0.7, -0.7]);
    }

    #[test]
    fn a_frame_is_written_whole_over_a_stale_one() {
        let mut v = Vector::new(true);
        v.process(&mut stereo(10));
        let mut bytes = vec![0xAAu8; FRAME_FLOATS * 4 + 16];
        v.display(&mut bytes);
        assert!(bytes[FRAME_FLOATS * 4..].iter().all(|b| *b == 0), "nothing stale after the frame");
        assert_eq!(f32::from_le_bytes(bytes[0..4].try_into().unwrap()), 10.0);
    }

    #[test]
    fn only_the_first_pair_records() {
        let mut v = Vector::new(false);
        v.process(&mut [[1.0, 1.0]; 10]);
        assert_eq!(v.filled, 0);
    }
}
