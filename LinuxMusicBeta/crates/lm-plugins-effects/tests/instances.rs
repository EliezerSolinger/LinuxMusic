//! Effects share the audio thread: two different effects, and two instances of the same one, interleaved block by
//! block with different block cuts, knob turns and an adoption, give bit for bit what each gives alone. (Glide, cell
//! and frame state are the instance's own: nothing is read that another instance left in the thread.)

mod measure;

use lm_plugin::testing::{Bench, Timed, test_input, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::{ProcessSpec, Processor};
use lm_state::{Scale, Value};
use measure::change;

const TOTAL: u64 = 30_000;
const ADOPT_AT: u64 = 12_000;

fn build(d: &'static Descriptor) -> Box<dyn Processor> {
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, 48_000);
    let spec = ProcessSpec { sample_rate: 48_000, max_block: 1024 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

struct Run {
    d: &'static Descriptor,
    blocks: &'static [usize],
    events: Vec<Timed>,
    bench: Bench,
    out: Vec<Vec<f32>>,
    step: usize,
    replaced: bool,
}

impl Run {
    fn new(d: &'static Descriptor, blocks: &'static [usize], shift: u64) -> Run {
        let spec = ProcessSpec { sample_rate: 48_000, max_block: 1024 };
        let bench = Bench::effect(build(d), spec, 2, 0, test_input);
        // three continuous knobs turned at times of their own
        let keys: Vec<_> = d.schema().params.iter().filter(|p| p.automatable && p.scale != Scale::Stepped).take(3).cloned().collect();
        let mut events = Vec::new();
        for (i, p) in keys.iter().enumerate() {
            let at = shift + 3_001 + 4_999 * i as u64;
            events.push(change(d, p.key, p.max as f32, at));
            events.push(change(d, p.key, p.min as f32, at + 7_777));
            events.push(change(d, p.key, p.def as f32, at + 15_003));
        }
        Run { d, blocks, events, bench, out: vec![Vec::new(); 2], step: 0, replaced: false }
    }

    fn done(&self) -> bool {
        self.bench.frame() >= TOTAL
    }

    fn advance(&mut self) {
        let n = self.blocks[self.step % self.blocks.len()];
        self.step += 1;
        if !self.replaced && self.bench.frame() >= ADOPT_AT {
            let (adopted, _old) = self.bench.replace(build(self.d), false);
            assert_eq!(format!("{adopted:?}"), "Yes", "{}: adopts", self.d.id);
            self.replaced = true;
        }
        let out = self.bench.render(n, n, &self.events, false);
        for (all, o) in self.out.iter_mut().zip(out) {
            all.extend(o);
        }
    }
}

fn runs() -> Vec<Run> {
    use lm_plugins_effects as fx;
    vec![
        Run::new(&fx::vibrato_doppler::DESCRIPTOR, &[100, 37, 441, 64], 0),
        Run::new(&fx::calf::ring_modulator::DESCRIPTOR, &[441, 5, 32, 200], 0),
        Run::new(&fx::vibrato_doppler::DESCRIPTOR, &[33, 1024, 7], 1_111),
        Run::new(&fx::doubler::DESCRIPTOR, &[256, 99, 3], 0),
        Run::new(&fx::room_reverbs::DESCRIPTOR, &[100, 441], 0),
        Run::new(&fx::doubler::DESCRIPTOR, &[1000, 31], 777),
    ]
}

#[test]
fn instances_sharing_a_thread_do_not_touch_each_other() {
    let mut alone = runs();
    for r in &mut alone {
        while !r.done() {
            r.advance();
        }
    }
    let mut together = runs();
    while together.iter().any(|r| !r.done()) {
        for r in &mut together {
            if !r.done() {
                r.advance();
            }
        }
    }
    for (a, t) in alone.iter().zip(&together) {
        assert_eq!(a.out[0].len(), t.out[0].len(), "{}: length", a.d.id);
        for (c, (x, y)) in a.out.iter().zip(&t.out).enumerate() {
            if let Some(i) = x.iter().zip(y).position(|(p, q)| p.to_bits() != q.to_bits()) {
                panic!("{}: channel {c} differs first at sample {i} when interleaved: {} and {}", a.d.id, x[i], y[i]);
            }
        }
    }
}
