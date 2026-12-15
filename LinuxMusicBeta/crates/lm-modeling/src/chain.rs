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
    Acoustic, Body, ContinuousControl, Coupling, Exciter, Feedback, MAX_TAPS, Pickup, PickupInput, Resonator,
    ResonatorOut, Stage, TapReading,
};

/// The silence level of the chain, in the stages' own units (1e-6 is -120 dB re 1: bridge force in newtons, contact
/// velocity in m/s, displacement in metres). An element whose outputs have all stayed below it, and whose stages say
/// [`Stage::is_quiet`], sleeps: the chain stops computing it until an event reaches it.
pub const SLEEP_LEVEL: f32 = 1.0e-6;
/// How long (ms) an element must stay silent before it sleeps.
pub const SLEEP_MS: f32 = 100.0;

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
    /// Take the prebuilt resonator designs of `fresh`, a chain built off the audio thread for new parameters, leaving
    /// the old ones in it (dropped off the audio thread with it). Follow with the model's retune. The default has
    /// nothing to take.
    fn adopt_designs(&mut self, fresh: &mut Self)
    where
        Self: Sized,
    {
        let _ = fresh;
    }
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
    /// Per element: true while it sleeps (its stages are not called, its outputs are zero).
    asleep: Vec<bool>,
    /// Per element: consecutive silent frames so far.
    quiet_run: Vec<u32>,
    rate_hz: f32,
    sleep_level: f32,
    sleep_ms: f32,
    quiet_frames: u32,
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
        Self::from_bank(p, ElementBank::new(p.elements, &p.exciter, &p.resonator, rate), rate)
    }

    /// Build with one `(exciter, resonator)` parameter pair per element (per string B, T60, string impedance);
    /// the number of elements is `per_element.len()` (`p.elements`, `p.exciter` and `p.resonator` are not used).
    /// Allocates.
    pub fn with_elements(
        p: &ChainParams<E, R, C, B, P, A>,
        per_element: &[(E::Params, R::Params)],
        rate: SampleRate,
    ) -> Self {
        Self::from_bank(p, ElementBank::with_params(per_element, rate), rate)
    }

    fn from_bank(p: &ChainParams<E, R, C, B, P, A>, bank: ElementBank<E, R>, rate: SampleRate) -> Self {
        let n = bank.len();
        let mut s = Self {
            bank,
            coupling: C::new(&p.coupling, rate),
            body: B::new(&p.body, rate),
            pickup: P::new(&p.pickup, rate),
            acoustic: A::new(&p.acoustic, rate),
            forces: vec![0.0; n],
            feedback: vec![0.0; n],
            motion: (0..n).map(|i| PickupInput { element: i as u8, ..PickupInput::default() }).collect(),
            contact: vec![0.0; n],
            asleep: vec![false; n],
            quiet_run: vec![0; n],
            rate_hz: rate.hz(),
            sleep_level: SLEEP_LEVEL,
            sleep_ms: SLEEP_MS,
            quiet_frames: 0,
            bridge: [0.0; MAX_BLOCK],
            zones: [[0.0; MAX_ZONES]; MAX_BLOCK],
            mics: [[0.0; MAX_MICS]; MAX_BLOCK],
        };
        s.publish_taps();
        s.recount_quiet_frames();
        s
    }

    /// Set the sleep policy: an element sleeps after `quiet_ms` of outputs below `level` (stage units). A `level` of
    /// 0 (or less) disables sleeping. Allocation-free.
    pub fn set_sleep(&mut self, level: f32, quiet_ms: f32) {
        self.sleep_level = level;
        self.sleep_ms = quiet_ms.max(0.0);
        self.recount_quiet_frames();
    }

    /// Whether element `k` sleeps now.
    pub fn is_asleep(&self, k: usize) -> bool {
        self.asleep.get(k).copied().unwrap_or(false)
    }

    fn recount_quiet_frames(&mut self) {
        self.quiet_frames = (f64::from(self.sleep_ms) * f64::from(self.rate_hz) / 1000.0).ceil().max(0.0) as u32;
    }

    /// An event reaches element `k`: it wakes (its state is zero, so it resumes from silence).
    fn wake(&mut self, k: usize) {
        if let Some(a) = self.asleep.get_mut(k) {
            *a = false;
            self.quiet_run[k] = 0;
        }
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
        self.rate_hz = rate.hz();
        self.recount_quiet_frames();
        self.bank.retune(&p.exciter, &p.resonator, rate);
        self.coupling.retune(&p.coupling, rate);
        self.body.retune(&p.body, rate);
        self.pickup.retune(&p.pickup, rate);
        self.acoustic.retune(&p.acoustic, rate);
        self.publish_taps();
    }

    /// [`retune`](Self::retune) with a parameter pair per element (the exciter and resonator blocks of `p` are not
    /// used), allocation-free.
    pub fn retune_elements(
        &mut self,
        p: &ChainParams<E, R, C, B, P, A>,
        per_element: &[(E::Params, R::Params)],
        rate: SampleRate,
    ) {
        self.rate_hz = rate.hz();
        self.recount_quiet_frames();
        self.bank.retune_each(per_element, rate);
        self.coupling.retune(&p.coupling, rate);
        self.body.retune(&p.body, rate);
        self.pickup.retune(&p.pickup, rate);
        self.acoustic.retune(&p.acoustic, rate);
        self.publish_taps();
    }

    /// The element bank, read-only (what a body reports of its strings).
    pub fn bank(&self) -> &ElementBank<E, R> {
        &self.bank
    }

    /// Access to the element bank (tests, the plugin's special cases).
    pub fn bank_mut(&mut self) -> &mut ElementBank<E, R> {
        &mut self.bank
    }

    /// The pickup stage (tests, the plugin's readouts).
    pub fn pickup(&self) -> &P {
        &self.pickup
    }

    /// The pickup stage, mutable: its controls (tone, volume, selector) change after build through the stage's own
    /// methods (for the magnetic pickup, `MagneticPickup::glide_controls`, which glides per sample). Call this
    /// from the control path between blocks; after a change that moves the pickup's taps, call
    /// [`republish_taps`](Self::republish_taps).
    pub fn pickup_mut(&mut self) -> &mut P {
        &mut self.pickup
    }

    /// Hand the pickup's present tap positions to every resonator (after a control that changes them, such as a
    /// selector move to another pickup).
    pub fn republish_taps(&mut self) {
        self.publish_taps();
    }

    fn render_piece(&mut self, pickup: &mut [f32], mics: &mut [[f32; MAX_MICS]]) {
        let n = if pickup.is_empty() { mics.len() } else { pickup.len() };
        debug_assert!(n <= MAX_BLOCK);
        for i in 0..n {
            for (k, el) in self.bank.iter_mut().enumerate() {
                if self.asleep[k] {
                    // a sleeping element is not computed; only coupled force or a magnetic pull wakes it
                    if self.feedback[k] == 0.0 && self.pickup.pull_force(k) == 0.0 {
                        continue;
                    }
                    self.asleep[k] = false;
                    self.quiet_run[k] = 0;
                }
                // coupled feedback arrives on the next sample
                el.resonator.drive(self.feedback[k] + self.pickup.pull_force(k));
                // the exact contact state of a waveguide, else the read-back (see `Feedback`)
                let fb = match el.resonator.exact_contact() {
                    Some(c) => Feedback { contact_velocity: c.free_velocity, coupling: Some(c.coupling) },
                    None => Feedback { contact_velocity: self.contact[k], coupling: None },
                };
                let f = el.exciter.force(&fb);
                let out: ResonatorOut = el.resonator.tick(f);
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
                self.motion[k].taps_h = tr.displacement_h;
                self.motion[k].motion_h = tr.motion_h;
                // silence: every output below the level, the stages say their state is, nothing pulls the string
                let nt = (tr.count as usize).min(MAX_TAPS);
                let quiet = self.sleep_level > 0.0
                    && self.forces[k].abs() < self.sleep_level
                    && self.contact[k].abs() < self.sleep_level
                    && self.motion[k].motion.abs() < self.sleep_level
                    && self.pickup.pull_force(k) == 0.0
                    && below(&tr.displacement[..nt], self.sleep_level)
                    && below(&tr.velocity[..nt], self.sleep_level)
                    && below(&tr.displacement_h[..nt], self.sleep_level)
                    && tr.motion_h.abs() < self.sleep_level
                    && el.exciter.is_quiet()
                    && el.resonator.is_quiet();
                if quiet {
                    self.quiet_run[k] = self.quiet_run[k].saturating_add(1);
                    if self.quiet_run[k] >= self.quiet_frames {
                        // the state is silenced (below the level by the stages' promise); the element sleeps
                        el.resonator.reset();
                        el.exciter.reset();
                        self.asleep[k] = true;
                        self.quiet_run[k] = 0;
                        self.forces[k] = 0.0;
                        self.contact[k] = 0.0;
                        self.motion[k] = PickupInput { element: k as u8, ..PickupInput::default() };
                    }
                } else {
                    self.quiet_run[k] = 0;
                }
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

/// True when every value is below `level` in magnitude.
fn below(xs: &[f32], level: f32) -> bool {
    xs.iter().all(|v| v.abs() < level)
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

    fn adopt_designs(&mut self, fresh: &mut Self) {
        self.bank.swap_designs(&mut fresh.bank);
    }

    fn note_on(&mut self, element: usize, hz: f32, g: &E::Gesture) {
        self.wake(element);
        self.bank.note_on(element, hz, g);
    }

    fn note_off(&mut self, element: usize, velocity: f32) {
        self.wake(element);
        self.bank.note_off(element, velocity);
    }

    fn set_pitch(&mut self, element: usize, hz: f32) {
        self.wake(element);
        if let Some(e) = self.bank.get_mut(element) {
            e.resonator.set_pitch(hz);
        }
    }

    fn damp(&mut self, element: usize, amount: f32) {
        self.wake(element);
        if let Some(e) = self.bank.get_mut(element) {
            e.resonator.damp(amount);
        }
    }

    fn control(&mut self, element: usize, c: &ContinuousControl) {
        self.wake(element);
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
        self.asleep.fill(false);
        self.quiet_run.fill(0);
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
        fn is_quiet(&self) -> bool {
            self.pending == 0.0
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
        fn is_quiet(&self) -> bool {
            self.driven == 0.0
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

    /// A memoryless two-polarisation resonator with taps: the vertical displacement at tap `i` is `(i + 1)` times the
    /// force, the horizontal one `-0.5 * (i + 1)` times it, so a reader can check every tap's value.
    #[derive(Debug)]
    pub struct TapResonator {
        taps: usize,
        y: f32,
        driven: f32,
    }
    impl Stage for TapResonator {
        type Params = NoParams;
        fn new(_: &NoParams, _: SampleRate) -> Self {
            Self { taps: 0, y: 0.0, driven: 0.0 }
        }
        fn retune(&mut self, _: &NoParams, _: SampleRate) {}
        fn reset(&mut self) {
            self.y = 0.0;
            self.driven = 0.0;
        }
        fn is_quiet(&self) -> bool {
            self.y == 0.0 && self.driven == 0.0
        }
    }
    impl Resonator for TapResonator {
        fn set_pitch(&mut self, _: f32) {}
        fn damp(&mut self, _: f32) {}
        fn tick(&mut self, force_in: f32) -> ResonatorOut {
            self.y = force_in + core::mem::take(&mut self.driven);
            ResonatorOut { bridge_force: self.y, contact_velocity: self.y, motion: self.y }
        }
        fn drive(&mut self, f: f32) {
            self.driven += f;
        }
        fn set_taps(&mut self, positions_m: &[f32]) {
            self.taps = positions_m.len().min(MAX_TAPS);
        }
        fn read_taps(&self, out: &mut TapReading) {
            out.count = self.taps as u8;
            for i in 0..self.taps {
                let k = (i + 1) as f32;
                out.displacement[i] = self.y * k;
                out.displacement_h[i] = -0.5 * self.y * k;
            }
            out.motion_h = if self.taps > 0 { -0.5 * self.y } else { 0.0 };
        }
    }

    /// A pickup that publishes fixed tap positions and keeps the last frame it was given (for tests).
    #[derive(Debug)]
    pub struct RecordPickup {
        pub last: Vec<PickupInput>,
        taps: Vec<f32>,
    }
    /// The positions of a [`RecordPickup`], metres.
    #[derive(Clone, Copy, Debug)]
    pub struct RecordParams {
        pub taps: [f32; 3],
    }
    impl Stage for RecordPickup {
        type Params = RecordParams;
        fn new(p: &RecordParams, _: SampleRate) -> Self {
            Self { last: Vec::new(), taps: p.taps.to_vec() }
        }
        fn retune(&mut self, p: &RecordParams, _: SampleRate) {
            self.taps = p.taps.to_vec();
        }
        fn reset(&mut self) {
            self.last.clear();
        }
    }
    impl Pickup for RecordPickup {
        fn tick(&mut self, m: &[PickupInput]) -> f32 {
            self.last.clear();
            self.last.extend_from_slice(m);
            m.iter().map(|x| x.motion).sum()
        }
        fn tap_positions(&self) -> &[f32] {
            &self.taps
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

#[cfg(test)]
mod string_sleep_tests {
    //! The chain with real stages (a finger pluck and a waveguide string): the element sleeps once its string is
    //! silent, and a new note on it sounds as on a chain that never slept.
    use super::test_stages::SumPickup;
    use super::*;
    use crate::excite::{Pluck, PluckGesture, PluckParams};
    use crate::resonate::{StringParams, Waveguide};
    use crate::stage::{NoAcoustic, NoBody, NoParams, SumCoupling, SumParams};

    type StringChain = Chain<Pluck, Waveguide, SumCoupling, NoBody, SumPickup, NoAcoustic>;

    fn chain() -> StringChain {
        let p = ChainParams {
            elements: 1,
            exciter: PluckParams::default(),
            resonator: StringParams { pitch_hz: 110.0, ..StringParams::default() },
            coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
            body: NoParams,
            pickup: NoParams,
            acoustic: NoParams,
        };
        let mut c = StringChain::new(&p, SampleRate::new(48_000.0));
        c.set_sleep(SLEEP_LEVEL, SLEEP_MS);
        c
    }

    fn note(c: &mut StringChain) {
        c.note_on(0, 110.0, &PluckGesture { velocity: 1.0, position: 0.2, hz: 110.0 });
    }

    fn render(c: &mut StringChain, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames];
        c.render(&mut ChainOut { pickup: &mut out, mics: &mut [] });
        out
    }

    #[test]
    fn a_damped_plucked_string_sleeps_in_the_chain_and_a_new_note_matches_a_chain_that_never_slept() {
        let mut slept = chain();
        note(&mut slept);
        slept.damp(0, 1.0);
        // render until the element sleeps (a limit of ten seconds)
        let mut frames = 0;
        while !slept.is_asleep(0) {
            let _ = render(&mut slept, 256);
            frames += 256;
            assert!(frames < 480_000, "the string never slept in the chain");
        }
        // the reference never sleeps (the sleep level 0 disables it): the same note, the same frames
        let mut never = chain();
        never.set_sleep(0.0, SLEEP_MS);
        note(&mut never);
        never.damp(0, 1.0);
        let _ = render(&mut never, frames);
        assert!(!never.is_asleep(0));
        // a new note on each: same output
        note(&mut slept);
        note(&mut never);
        assert!(!slept.is_asleep(0), "a note wakes the element");
        let (a, b) = (render(&mut slept, 4096), render(&mut never, 4096));
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            assert!((x - y).abs() < 1e-5, "frame {i}: woken {x} vs never-slept {y}");
        }
        assert!(a.iter().any(|v| v.abs() > 1e-3), "the new note is silent");
    }
}
