//! Sleep gating of the chain (docs/lm-modeling-architecture.md 2.8): an element whose outputs and state have been
//! silent for a while stops being computed; an event wakes it exactly; a chain whose threshold is never reached
//! renders bit for bit what a chain that never sleeps renders.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_modeling::chain::SLEEP_LEVEL;
use lm_modeling::chain::test_stages::SumPickup;
use lm_modeling::stage::{NoParams, SumParams};
use lm_modeling::testing::Hit;
use lm_modeling::{
    Chain, ChainOps, ChainOut, ChainParams, Exciter, NoAcoustic, NoBody, Resonator, ResonatorOut, SampleRate, Stage,
    SumCoupling,
};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// An exciter that counts its calls; its state is the pending velocity.
#[derive(Debug)]
struct Strike {
    pending: f32,
    forces: u64,
}

impl Stage for Strike {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self { pending: 0.0, forces: 0 }
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {
        self.pending = 0.0;
    }
    fn is_quiet(&self) -> bool {
        self.pending == 0.0
    }
}

impl Exciter for Strike {
    type Gesture = Hit;
    fn trigger(&mut self, g: &Hit) {
        self.pending = g.velocity;
    }
    fn release(&mut self, _: f32) {}
    fn control(&mut self, _: &lm_modeling::ContinuousControl) {}
    fn force(&mut self, _: &lm_modeling::Feedback) -> f32 {
        self.forces += 1;
        core::mem::take(&mut self.pending)
    }
}

#[derive(Clone, Copy, Debug)]
struct DecayParams {
    a: f32,
}

/// A one-pole decaying resonator that counts its calls and says it is quiet when its state is below the level.
#[derive(Debug)]
struct Decay {
    a: f32,
    y: f32,
    driven: f32,
    ticks: u64,
    drives: u64,
}

impl Stage for Decay {
    type Params = DecayParams;
    fn new(p: &DecayParams, _: SampleRate) -> Self {
        Self { a: p.a, y: 0.0, driven: 0.0, ticks: 0, drives: 0 }
    }
    fn retune(&mut self, p: &DecayParams, _: SampleRate) {
        self.a = p.a;
    }
    fn reset(&mut self) {
        self.y = 0.0;
        self.driven = 0.0;
    }
    fn is_quiet(&self) -> bool {
        self.y.abs() < SLEEP_LEVEL && self.driven == 0.0
    }
}

impl Resonator for Decay {
    fn set_pitch(&mut self, _: f32) {}
    fn damp(&mut self, _: f32) {}
    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        self.ticks += 1;
        self.y = self.a * self.y + force_in + core::mem::take(&mut self.driven);
        ResonatorOut { bridge_force: self.y, contact_velocity: self.y, motion: self.y }
    }
    fn drive(&mut self, f: f32) {
        self.drives += 1;
        self.driven += f;
    }
}

/// A resonator that does not say whether it is quiet: its element must never sleep.
#[derive(Debug)]
struct Loud {
    y: f32,
}

impl Stage for Loud {
    type Params = NoParams;
    fn new(_: &NoParams, _: SampleRate) -> Self {
        Self { y: 0.0 }
    }
    fn retune(&mut self, _: &NoParams, _: SampleRate) {}
    fn reset(&mut self) {
        self.y = 0.0;
    }
}

impl Resonator for Loud {
    fn set_pitch(&mut self, _: f32) {}
    fn damp(&mut self, _: f32) {}
    fn tick(&mut self, force_in: f32) -> ResonatorOut {
        self.y = force_in;
        ResonatorOut { bridge_force: self.y, contact_velocity: self.y, motion: self.y }
    }
    fn drive(&mut self, _: f32) {}
}

type Sleepy = Chain<Strike, Decay, SumCoupling, NoBody, SumPickup, NoAcoustic>;
type Stiff = Chain<Strike, Loud, SumCoupling, NoBody, SumPickup, NoAcoustic>;

fn make(n: usize, feedback_gain: f32, a: f32) -> Sleepy {
    Sleepy::new(
        &ChainParams {
            elements: n,
            exciter: NoParams,
            resonator: DecayParams { a },
            coupling: SumParams { weight: 1.0, feedback_gain },
            body: NoParams,
            pickup: NoParams,
            acoustic: NoParams,
        },
        SampleRate::new(48_000.0),
    )
}

fn render(c: &mut Sleepy, frames: usize) -> Vec<f32> {
    let mut pk = vec![0.0; frames];
    c.render(&mut ChainOut { pickup: &mut pk, mics: &mut [] });
    pk
}

/// (resonator ticks, resonator drives, exciter forces) of element `k`.
fn calls(c: &mut Sleepy, k: usize) -> (u64, u64, u64) {
    let e = c.bank_mut().get_mut(k).unwrap();
    (e.resonator.ticks, e.resonator.drives, e.exciter.forces)
}

fn play(c: &mut Sleepy) -> Vec<f32> {
    c.note_on(0, 110.0, &Hit { velocity: 0.8 });
    let mut out = render(c, 300);
    c.note_on(1, 55.0, &Hit { velocity: 0.5 });
    out.extend(render(c, 700));
    out
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn a_silent_element_sleeps_and_costs_no_stage_calls() {
    let mut c = make(1, 0.0, 0.99);
    c.note_on(0, 110.0, &Hit { velocity: 0.8 });
    // decays below the level in about 1 330 frames, then 100 ms (4 800 frames) of silence
    render(&mut c, 20_000);
    assert!(c.is_asleep(0), "the element sleeps after its silence");
    let awake = calls(&mut c, 0).0;
    assert!((4_800..=6_200).contains(&awake), "computed only until it slept: {awake} ticks");
    let before = calls(&mut c, 0);
    let silent = render(&mut c, 48_000);
    assert!(silent.iter().all(|v| *v == 0.0));
    assert_eq!(calls(&mut c, 0), before, "no tick, drive or force while asleep");
}

#[test]
fn a_chain_whose_threshold_is_never_reached_renders_what_a_chain_that_never_sleeps_renders() {
    let mut never = make(2, 0.0, 0.99);
    never.set_sleep(0.0, 0.0); // a level of 0 disables sleeping
    let mut default = make(2, 0.0, 0.99);
    let mut checked_every_frame = make(2, 0.0, 0.99);
    checked_every_frame.set_sleep(SLEEP_LEVEL, 0.0); // the check runs on every frame, the level is never reached
    let reference = play(&mut never);
    assert_eq!(bits(&play(&mut default)), bits(&reference));
    assert_eq!(bits(&play(&mut checked_every_frame)), bits(&reference));
    assert!(!default.is_asleep(0) && !default.is_asleep(1));
}

#[test]
fn waking_is_exact_and_resumes_from_silence() {
    let mut sleepy = make(1, 0.0, 0.99);
    let mut awake = make(1, 0.0, 0.99);
    awake.set_sleep(0.0, 0.0);
    render(&mut sleepy, 10_000);
    render(&mut awake, 10_000);
    sleepy.note_on(0, 110.0, &Hit { velocity: 0.6 });
    awake.note_on(0, 110.0, &Hit { velocity: 0.6 });
    assert!(!sleepy.is_asleep(0), "a note wakes the element at once");
    let a = render(&mut sleepy, 2_000);
    let b = render(&mut awake, 2_000);
    assert_eq!(a[0], 0.6, "the first frame is the strike, from a silent state");
    let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1.0e-5, "the woken element matches the one that never slept: {worst}");
}

#[test]
fn coupled_force_wakes_a_sleeping_neighbour() {
    let mut c = make(2, 0.2, 0.0);
    render(&mut c, 6_000);
    assert!(c.is_asleep(0) && c.is_asleep(1), "both elements sleep in silence");
    let drives = calls(&mut c, 0).1;
    c.note_on(1, 55.0, &Hit { velocity: 0.8 });
    render(&mut c, 1);
    assert!(c.is_asleep(0), "the feedback has not arrived yet");
    render(&mut c, 1);
    assert!(!c.is_asleep(0), "the feedback of the struck neighbour wakes element 0");
    assert_eq!(calls(&mut c, 0).1, drives + 1, "and it is driven once");
}

#[test]
fn a_resonator_that_does_not_say_it_is_quiet_never_sleeps() {
    let mut c = Stiff::new(
        &ChainParams {
            elements: 1,
            exciter: NoParams,
            resonator: NoParams,
            coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
            body: NoParams,
            pickup: NoParams,
            acoustic: NoParams,
        },
        SampleRate::new(48_000.0),
    );
    c.note_on(0, 110.0, &Hit { velocity: 0.0 });
    let mut pk = vec![0.0; 20_000];
    c.render(&mut ChainOut { pickup: &mut pk, mics: &mut [] });
    assert!(!c.is_asleep(0));
}

#[test]
fn sleeping_and_waking_do_not_allocate() {
    let mut c = make(2, 0.0, 0.99);
    let mut pk = vec![0.0f32; 1000];
    let mut slept = false;
    assert_no_alloc(|| {
        c.note_on(0, 110.0, &Hit { velocity: 0.8 });
        for _ in 0..30 {
            c.render(&mut ChainOut { pickup: &mut pk, mics: &mut [] });
        }
        slept = c.is_asleep(0);
        c.note_on(0, 110.0, &Hit { velocity: 0.5 });
        c.render(&mut ChainOut { pickup: &mut pk, mics: &mut [] });
    });
    assert!(slept && !c.is_asleep(0));
}
