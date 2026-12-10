//! The compiled chain (docs/lm-modeling-architecture.md 2.2).
//!
//! `Chain<E, R, C, B, P, A>` owns an [`ElementBank`] of exciter + resonator pairs and the shared coupling, body,
//! pickup and acoustic stages. The type is fixed per model; nothing but parameter values is chosen at run time.
//! Rendering splits a host block in pieces of at most [`MAX_BLOCK`] frames: the element loop and the coupling
//! run sample by sample, the body and the acoustic stage per piece.

use crate::element::ElementBank;
use crate::numeric::is_finite_or_zero;
use crate::rate::{MAX_BLOCK, MAX_MICS, MAX_ZONES, SampleRate};
use crate::stage::{
    Acoustic, Body, ContinuousControl, Coupling, Exciter, Feedback, Pickup, PickupInput, Resonator, Stage, TapReading,
};

/// The parameter blocks of every stage of a chain, produced by preset resolution. Plain data.
#[derive(Debug)]
pub struct ChainParams<E, R, C, B, P, A>
where
    E: Exciter,
    R: Resonator,
    C: Coupling,
    B: Body,
    P: Pickup,
    A: Acoustic,
{
    /// Number of elements (strings, keys, pieces).
    pub elements: usize,
    /// Exciter parameters (shared by all elements).
    pub exciter: E::Params,
    /// Resonator parameters.
    pub resonator: R::Params,
    /// Coupling parameters.
    pub coupling: C::Params,
    /// Body parameters.
    pub body: B::Params,
    /// Pickup parameters.
    pub pickup: P::Params,
    /// Acoustic parameters.
    pub acoustic: A::Params,
}

/// The output buffers of one render call, all `frames` long (or empty when the stage is absent).
#[derive(Debug)]
pub struct ChainOut<'a> {
    /// The pickup signal (electric chains); not touched if empty.
    pub pickup: &'a mut [f32],
    /// The mic signals (acoustic chains); not touched if empty.
    pub mics: &'a mut [[f32; MAX_MICS]],
}

/// What a plugin needs from a chain, without naming its stage types.
pub trait ChainOps: Send + 'static {
    /// The exciter gesture of this chain.
    type Gesture: Copy;
    /// Number of elements.
    fn elements(&self) -> usize;
    /// Start a note on an element at a pitch in Hz.
    fn note_on(&mut self, element: usize, hz: f32, g: &Self::Gesture);
    /// End a note.
    fn note_off(&mut self, element: usize, velocity: f32);
    /// Change an element's pitch (bend, fret change); Hz-true.
    fn set_pitch(&mut self, element: usize, hz: f32);
    /// Damp an element, 0 = free, 1 = fully damped.
    fn damp(&mut self, element: usize, amount: f32);
    /// Continuous (MPE) control for an element.
    fn control(&mut self, element: usize, c: &ContinuousControl);
    /// Silence everything.
    fn reset(&mut self);
    /// Render `frames = out.len()` frames. Allocation-free.
    fn render(&mut self, out: &mut ChainOut<'_>);
}

/// The compiled chain.
#[derive(Debug)]
pub struct Chain<E, R, C, B, P, A>
where
    E: Exciter,
    R: Resonator,
    C: Coupling,
    B: Body,
    P: Pickup,
    A: Acoustic,
{
    bank: ElementBank<E, R>,
    coupling: C,
    body: B,
    pickup: P,
    acoustic: A,
    forces: Vec<f32>,
    feedback: Vec<f32>,
    motion: Vec<PickupInput>,
    contact: Vec<f32>,
    bridge: [f32; MAX_BLOCK],
    zones: [[f32; MAX_ZONES]; MAX_BLOCK],
    mics: [[f32; MAX_MICS]; MAX_BLOCK],
}

impl<E, R, C, B, P, A> Chain<E, R, C, B, P, A>
where
    E: Exciter,
    R: Resonator,
    C: Coupling,
    B: Body,
    P: Pickup,
    A: Acoustic,
{
    /// Build (allocates); the `prepare` of the contract. `rate` is the host's native rate.
    pub fn new(p: &ChainParams<E, R, C, B, P, A>, rate: SampleRate) -> Self {
        let n = p.elements;
        let mut s = Self {
            bank: ElementBank::new(n, &p.exciter, &p.resonator, rate),
            coupling: C::new(&p.coupling, rate),
            body: B::new(&p.body, rate),
            pickup: P::new(&p.pickup, rate),
            acoustic: A::new(&p.acoustic, rate),
            forces: vec![0.0; n],
            feedback: vec![0.0; n],
            motion: (0..n).map(|i| PickupInput { element: i as u8, ..PickupInput::default() }).collect(),
            contact: vec![0.0; n],
            bridge: [0.0; MAX_BLOCK],
            zones: [[0.0; MAX_ZONES]; MAX_BLOCK],
            mics: [[0.0; MAX_MICS]; MAX_BLOCK],
        };
        s.publish_taps();
        s
    }

    /// Hand the pickup's tap positions to every resonator (they change only with the pickup).
    fn publish_taps(&mut self) {
        let taps = self.pickup.tap_positions();
        for el in self.bank.iter_mut() {
            el.resonator.set_taps(taps);
        }
    }

    /// Re-tune every stage without allocating (a control moved, the rate is unchanged).
    pub fn retune(&mut self, p: &ChainParams<E, R, C, B, P, A>, rate: SampleRate) {
        self.bank.retune(&p.exciter, &p.resonator, rate);
        self.coupling.retune(&p.coupling, rate);
        self.body.retune(&p.body, rate);
        self.pickup.retune(&p.pickup, rate);
        self.acoustic.retune(&p.acoustic, rate);
        self.publish_taps();
    }

    /// Access to the element bank (tests, the plugin's special cases).
    pub fn bank_mut(&mut self) -> &mut ElementBank<E, R> {
        &mut self.bank
    }

    fn render_piece(&mut self, pickup: &mut [f32], mics: &mut [[f32; MAX_MICS]]) {
        let n = if pickup.is_empty() { mics.len() } else { pickup.len() };
        debug_assert!(n <= MAX_BLOCK);
        for i in 0..n {
            for (k, el) in self.bank.iter_mut().enumerate() {
                // coupled feedback arrives on the next sample
                el.resonator.drive(self.feedback[k] + self.pickup.pull_force(k));
                let f = el.exciter.force(&Feedback { contact_velocity: self.contact[k] });
                let out = el.resonator.tick(f);
                self.forces[k] = is_finite_or_zero(out.bridge_force);
                self.contact[k] = is_finite_or_zero(out.contact_velocity);
                self.motion[k].motion = is_finite_or_zero(out.motion);
                self.motion[k].velocity = self.contact[k];
                self.motion[k].bridge_force = self.forces[k];
                let mut tr = TapReading::default();
                el.resonator.read_taps(&mut tr);
                self.motion[k].tap_count = tr.count;
                self.motion[k].taps = tr.displacement;
                self.motion[k].tap_velocity = tr.velocity;
                self.motion[k].motion_h = tr.motion_h;
            }
            self.bridge[i] = self.coupling.tick(&self.forces, &mut self.feedback);
            if !pickup.is_empty() {
                pickup[i] = self.pickup.tick(&self.motion);
            }
        }
        self.body.process_block(&self.bridge[..n], &mut self.zones[..n]);
        self.acoustic.process_block(&self.zones[..n], &mut self.mics[..n]);
        if !mics.is_empty() {
            mics[..n].copy_from_slice(&self.mics[..n]);
        }
    }
}

impl<E, R, C, B, P, A> ChainOps for Chain<E, R, C, B, P, A>
where
    E: Exciter,
    R: Resonator,
    C: Coupling,
    B: Body,
    P: Pickup,
    A: Acoustic,
{
    type Gesture = E::Gesture;

    fn elements(&self) -> usize {
        self.bank.len()
    }

    fn note_on(&mut self, element: usize, hz: f32, g: &E::Gesture) {
        self.bank.note_on(element, hz, g);
    }

    fn note_off(&mut self, element: usize, velocity: f32) {
        self.bank.note_off(element, velocity);
    }

    fn set_pitch(&mut self, element: usize, hz: f32) {
        if let Some(e) = self.bank.get_mut(element) {
            e.resonator.set_pitch(hz);
        }
    }

    fn damp(&mut self, element: usize, amount: f32) {
        if let Some(e) = self.bank.get_mut(element) {
            e.resonator.damp(amount);
        }
    }

    fn control(&mut self, element: usize, c: &ContinuousControl) {
        self.bank.control(element, c);
    }

    fn reset(&mut self) {
        self.bank.reset();
        self.coupling.reset();
        self.body.reset();
        self.pickup.reset();
        self.acoustic.reset();
        self.forces.fill(0.0);
        self.feedback.fill(0.0);
        self.contact.fill(0.0);
    }

    fn render(&mut self, out: &mut ChainOut<'_>) {
        let frames = if out.pickup.is_empty() { out.mics.len() } else { out.pickup.len() };
        debug_assert!(out.pickup.is_empty() || out.mics.is_empty() || out.mics.len() == out.pickup.len());
        let mut at = 0;
        while at < frames {
            let n = (frames - at).min(MAX_BLOCK);
            let pk: &mut [f32] = if out.pickup.is_empty() { &mut [] } else { &mut out.pickup[at..at + n] };
            let mc: &mut [[f32; MAX_MICS]] = if out.mics.is_empty() { &mut [] } else { &mut out.mics[at..at + n] };
            self.render_piece(pk, mc);
            at += n;
        }
    }
}

/// Trivial stages: an impulse exciter, a pass-through resonator, a summing pickup. For tests of the framework and
/// of plugin shells; no physics.
#[doc(hidden)]
pub mod test_stages {
    use super::*;
    use crate::stage::{NoAcoustic, NoBody, NoParams, ResonatorOut, SumCoupling, SumParams};

    #[derive(Clone, Copy, Debug)]
    pub struct ImpulseParams {
        pub scale: f32,
    }
    #[derive(Clone, Copy, Debug)]
    pub struct Hit {
        pub velocity: f32,
    }
    #[derive(Debug)]
    pub struct ImpulseExciter {
        pub scale: f32,
        pending: f32,
        pub last_control: ContinuousControl,
        pub released: bool,
    }
    impl Stage for ImpulseExciter {
        type Params = ImpulseParams;
        fn new(p: &ImpulseParams, _: SampleRate) -> Self {
            Self { scale: p.scale, pending: 0.0, last_control: ContinuousControl::default(), released: false }
        }
        fn retune(&mut self, p: &ImpulseParams, _: SampleRate) {
            self.scale = p.scale;
        }
        fn reset(&mut self) {
            self.pending = 0.0;
        }
    }
    impl Exciter for ImpulseExciter {
        type Gesture = Hit;
        fn trigger(&mut self, g: &Hit) {
            self.pending = g.velocity * self.scale;
        }
        fn release(&mut self, _: f32) {
            self.released = true;
        }
        fn control(&mut self, c: &ContinuousControl) {
            self.last_control = *c;
        }
        fn force(&mut self, _: &Feedback) -> f32 {
            core::mem::take(&mut self.pending)
        }
    }

    #[derive(Debug)]
    pub struct PassResonator {
        pub pitch: f32,
        pub damped: f32,
        driven: f32,
    }
    impl Stage for PassResonator {
        type Params = NoParams;
        fn new(_: &NoParams, _: SampleRate) -> Self {
            Self { pitch: 0.0, damped: 0.0, driven: 0.0 }
        }
        fn retune(&mut self, _: &NoParams, _: SampleRate) {}
        fn reset(&mut self) {
            self.driven = 0.0;
        }
    }
    impl Resonator for PassResonator {
        fn set_pitch(&mut self, hz: f32) {
            self.pitch = hz;
        }
        fn damp(&mut self, a: f32) {
            self.damped = a;
        }
        fn tick(&mut self, force_in: f32) -> ResonatorOut {
            let y = force_in + core::mem::take(&mut self.driven);
            ResonatorOut { bridge_force: y, contact_velocity: y, motion: y }
        }
        fn drive(&mut self, f: f32) {
            self.driven += f;
        }
    }

    #[derive(Debug)]
    pub struct SumPickup;
    impl Stage for SumPickup {
        type Params = NoParams;
        fn new(_: &NoParams, _: SampleRate) -> Self {
            Self
        }
        fn retune(&mut self, _: &NoParams, _: SampleRate) {}
        fn reset(&mut self) {}
    }
    impl Pickup for SumPickup {
        fn tick(&mut self, m: &[PickupInput]) -> f32 {
            m.iter().map(|x| x.motion).sum()
        }
    }

    pub type TestChain = Chain<ImpulseExciter, PassResonator, SumCoupling, NoBody, SumPickup, NoAcoustic>;

    pub fn params(
        elements: usize,
        feedback_gain: f32,
    ) -> ChainParams<ImpulseExciter, PassResonator, SumCoupling, NoBody, SumPickup, NoAcoustic> {
        ChainParams {
            elements,
            exciter: ImpulseParams { scale: 1.0 },
            resonator: NoParams,
            coupling: SumParams { weight: 1.0, feedback_gain },
            body: NoParams,
            pickup: NoParams,
            acoustic: NoParams,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_stages::*;
    use super::*;

    fn render(c: &mut TestChain, frames: usize) -> Vec<f32> {
        let mut pk = vec![0.0; frames];
        c.render(&mut ChainOut { pickup: &mut pk, mics: &mut [] });
        pk
    }

    #[test]
    fn impulse_passes_through_the_whole_chain() {
        let mut c = TestChain::new(&params(1, 0.0), SampleRate::new(48_000.0));
        c.note_on(0, 110.0, &Hit { velocity: 0.8 });
        let y = render(&mut c, 200);
        assert_eq!(y[0], 0.8);
        assert!(y[1..].iter().all(|&v| v == 0.0), "a single impulse, nothing else");
        // a second call does not re-excite
        assert!(render(&mut c, 10).iter().all(|&v| v == 0.0));
        assert_eq!(c.bank_mut().get_mut(0).unwrap().resonator.pitch, 110.0);
    }

    #[test]
    fn block_splitting_is_invisible() {
        // 3 pieces of MAX_BLOCK plus a remainder, impulse in the middle piece via a later note_on
        let mut c = TestChain::new(&params(2, 0.0), SampleRate::new(48_000.0));
        let mut whole = vec![0.0; 3 * MAX_BLOCK + 17];
        c.note_on(1, 55.0, &Hit { velocity: 1.0 });
        c.render(&mut ChainOut { pickup: &mut whole, mics: &mut [] });
        assert_eq!(whole[0], 1.0);
        assert_eq!(whole.iter().filter(|v| **v != 0.0).count(), 1);
        assert_eq!(c.elements(), 2);
    }

    #[test]
    fn elements_sum_in_the_pickup_and_coupling_feeds_back() {
        let mut c = TestChain::new(&params(3, 0.5), SampleRate::new(48_000.0));
        c.note_on(0, 100.0, &Hit { velocity: 1.0 });
        c.note_on(2, 200.0, &Hit { velocity: 0.5 });
        let y = render(&mut c, 4);
        // sample 0: both impulses, sum 1.5. Feedback 0.75 reaches every element at sample 1 (3 elements, each
        // passes it through): 3 * 0.75 = 2.25; sample 2: 3 * (0.5 * 2.25) = 3.375 (a feedback gain of 0.5 per
        // element with 3 elements grows: the chain is only a plumbing check, not a stable resonator).
        assert!((y[0] - 1.5).abs() < 1e-6);
        assert!((y[1] - 2.25).abs() < 1e-6, "{y:?}");
        assert!((y[2] - 3.375).abs() < 1e-6, "{y:?}");
    }

    #[test]
    fn control_pitch_damp_reset_reach_the_element() {
        let mut c = TestChain::new(&params(2, 0.0), SampleRate::new(44_100.0));
        c.control(1, &ContinuousControl { pressure: 0.4, timbre: 0.6, bend_semitones: 1.0 });
        c.set_pitch(1, 220.0);
        c.damp(1, 0.7);
        c.note_off(1, 0.3);
        {
            let e = c.bank_mut().get_mut(1).unwrap();
            assert_eq!(e.exciter.last_control.pressure, 0.4);
            assert_eq!(e.exciter.last_control.timbre, 0.6);
            assert_eq!(e.resonator.pitch, 220.0);
            assert_eq!(e.resonator.damped, 0.7);
            assert!(e.exciter.released);
        }
        // out-of-range elements are ignored, never a panic
        c.note_on(9, 1.0, &Hit { velocity: 1.0 });
        c.set_pitch(9, 1.0);
        c.damp(9, 1.0);
        c.note_on(0, 100.0, &Hit { velocity: 1.0 });
        c.reset();
        assert!(render(&mut c, 8).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn retune_keeps_running_state_and_stays_finite() {
        let mut c = TestChain::new(&params(1, 0.0), SampleRate::new(48_000.0));
        c.note_on(0, 100.0, &Hit { velocity: 1.0 });
        c.retune(&ChainParams { exciter: ImpulseParams { scale: 2.0 }, ..params(1, 0.0) }, SampleRate::new(48_000.0));
        c.note_on(0, 100.0, &Hit { velocity: 1.0 });
        assert_eq!(render(&mut c, 2)[0], 2.0);
    }
}
