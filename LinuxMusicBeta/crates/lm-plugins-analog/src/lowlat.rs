//! The LOW LATENCY switch the heavy analog units share: a choice field `lowLatency` ("off" by default) that trades a
//! little fidelity for lower latency and lower CPU, with the machinery to change it while playing without a click:
//! the processor that takes over keeps the old one's units for [`FADE_SECONDS`] and crossfades from them.

use lm_base::Result;
use lm_plugin::StateView;
use lm_state::{FieldSpec, Value};

pub const KEY: &str = "lowLatency";
pub const CHOICES: &[&str] = &["off", "on"];

/// The crossfade a change of the mode makes (the two modes' units differ in structure, so the old one's memory cannot
/// be taken over)
pub const FADE_SECONDS: f64 = 0.015;

/// The schema field
pub fn field() -> FieldSpec {
    FieldSpec::choice(KEY, CHOICES, "off")
}

/// Whether the state asks for the low-latency mode
pub fn read(view: &StateView<'_>) -> Result<bool> {
    view.choice(KEY, |k| CHOICES.iter().position(|c| *c == k)).map(|i| i == 1)
}

/// An upgrade step: the state of the version before the switch gets it "off"
pub fn upgrade(state: Value) -> Result<Value> {
    Ok(if state.get(KEY).is_some() { state } else { state.with(KEY, Value::text("off")) })
}

/// The ramp of a crossfade from the old processor's units to the new one's, and the scratch the old ones run in
#[derive(Debug)]
pub struct Fade {
    scratch: Vec<f32>,
    total: usize,
    left: usize,
}

impl Fade {
    pub fn new(max_block: usize, sample_rate: u32) -> Self {
        Self { scratch: vec![0.0; max_block.max(1)], total: ((FADE_SECONDS * f64::from(sample_rate)) as usize).max(1), left: 0 }
    }

    pub fn start(&mut self) {
        self.left = self.total;
    }

    pub fn active(&self) -> bool {
        self.left > 0
    }

    /// The old units' scratch, holding a copy of @p input
    pub fn scratch(&mut self, input: &[f32]) -> &mut [f32] {
        let n = input.len().min(self.scratch.len());
        self.scratch[..n].copy_from_slice(&input[..n]);
        &mut self.scratch[..n]
    }

    /// @p new (the new units' output of a chunk) mixed with the old units' output in the scratch (the chunk's first
    /// frame at the ramp's current position)
    pub fn mix(&self, new: &mut [f32]) {
        let done = self.total - self.left;
        for (i, (n, o)) in new.iter_mut().zip(&self.scratch).enumerate() {
            let k = ((done + i) as f32 / self.total as f32).min(1.0);
            *n = *o + (*n - *o) * k;
        }
    }

    /// The chunk of @p n frames is done (after every channel's mix)
    pub fn advance(&mut self, n: usize) {
        self.left = self.left.saturating_sub(n);
    }
}
