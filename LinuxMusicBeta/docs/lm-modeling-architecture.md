# LM Modeling: architecture of the physical-modeling instrument framework

Status: design document, 2026-12-10. No code exists yet. Sources of truth: the user's 14 rounds of decisions
(memory `physical-modeling-lib`), `docs/microphone-simulation.md`, `docs/openal-room-study.md`,
`docs/plugin-categories.md`, `docs/instrument-envelopes.md`, `docs/rack-faces.md`, and the code read for this
document (`lm-dsp`, `lm-plugin`, `lm-plugins-sampler`, `lm-plugins-stk`, `lm-plugins-instruments/vibed.rs`,
`lm-state`, `lm-gui-plugins/rackkit.rs`, `lm-render` events).

Tags: **[known]** textbook/standard; **[repo]** read in this repository; **[guess]** engineering judgement to be
validated by a measurement; **[verify]** a citation or number from memory that must be checked before it becomes a
constant. `docs/instrument-datasets.md` (being written by another agent) is referenced, not awaited.

---

## 0. Summary of the decisions this document builds on

- Product: five native instruments (Piano LM, Teclado LM, Baixo LM, Violao LM, Guitarra LM). Inside each the user picks
  a MODEL inspired by a real instrument (real names, "inspired by", no promise of measured fidelity) and moves a few
  general controls. No user presets: only system presets (models and their variations), all Rust constants.
- Every instrument is a SIGNAL PATH of stages; the last stage is acoustics (radiation, mics). The chain is fixed per
  model and compiled (generic types, static dispatch).
- Truth: our own offline FDTD (physics) plus public-dataset recordings (sound); the fast model is fitted and measured
  against both, with physical and perceptual metrics. Fitting is classical plus numerical optimisation plus
  differentiable (DDSP) gradient fitting, offline only; results become constants in code.
- f32 everywhere, native sample rate, parameters in Hz so the sound is rate-independent, oversampling only on
  nonlinear stages, quality-first CPU budget (up to ~25% of a core per instance, with an economy option).
- Hybrid: short recorded attack transients allowed where licences permit; the sustain is always the model.
- Order of work: this document, framework, Baixo LM (Precision first), then Piano, Teclado, Violao, Guitarra in
  waves, then the global room, then performance on the ThinkPad.
- Parked (not designed here): a musician-simulation framework (interpreter that plays written notes like a player).
  Section 2.6 leaves the hook it will need (a fretting/fingering decision interface), nothing more.

---

## 1. Crates and boundaries

```
lm-dsp                  existing: filters, oversampling, RealFft, analog/*, math (libm only)
  ^
lm-microfones           NEW  generic mic engine + classic mic parameter sets          (runtime)
  ^
lm-modeling             NEW  stages, elements, models, presets as consts              (runtime)
  ^
lm-plugins-modeling     NEW  native instruments: Piano LM, Teclado LM, Baixo LM,
                             Violao LM, Guitarra LM (descriptors, schemas, builds)    (runtime)
lm-gui-plugins          existing: gets panels/modeling/*.rs (faces + model cards)

lm-modeling-lab         NEW  offline: FDTD, analysis, optimisation, DDSP fitting     (tools only)
  uses lm-dsp, lm-modeling, lm-microfones (to measure them) -- never the other way round
```

Dependency rules (enforced by a `cargo deny`/CI check on the workspace graph, **[guess]** simplest: a test in
`lm-modeling-lab` that parses `cargo metadata` and fails if any non-lab crate depends on it):

1. `lm-microfones` depends on `lm-dsp` only. It knows nothing of instruments, plugins or the project.
2. `lm-modeling` depends on `lm-dsp` and `lm-microfones`. It knows nothing of `lm-plugin`, `lm-state`, GUI.
   Reason: models are testable (and the lab can run them) with plain `f32` buffers.
3. `lm-plugins-modeling` depends on `lm-plugin`, `lm-state`, `lm-modeling`, `lm-microfones`. It is the only crate
   that knows the host contract (Descriptor, schemas, ports). Note: `lm-plugins-*` are one crate per plugin family in
   this repository today (`lm-plugins-stk`, `lm-plugins-sampler`); one crate for the five LM instruments is fine
   because they share the model picker, preset resolution and drawings. Split per instrument only if compile time
   hurts.
4. `lm-modeling-lab` is a binary-plus-library crate, excluded from default workspace builds if the ML dependency is
   heavy (see 6.5: `default-members` in the root `Cargo.toml`). It writes generated Rust (`*_fit.rs`) into
   `lm-modeling/src/generated/`; those files are committed, and the runtime never reads data files at run time except
   embedded bodies/IRs (include_bytes of a compact binary, see 4.9).
5. Workspace rules apply to all of them [repo]: `unsafe_code = forbid`; the deterministic `libm` crate for math
   (std float functions are forbidden by `clippy.toml`; the commit "desk_specs: no disallowed powf" shows this bites);
   phases and time counters in f64 or integers (U35); `new()`/`prepare` allocates, processing never allocates,
   locks or waits. The lab is the only place with std floats allowed through a documented `#![allow]`, and it is not
   used at run time.

File layout:

```
crates/lm-modeling/src/
  lib.rs                 module docs, rules, re-exports
  rate.rs                SampleRate, Hz-true helpers, block size constants
  numeric.rs             denormal guard, coupled-form resonator, SOS cascade helpers, safe tanh
  stage.rs               the stage traits (2.1)
  chain.rs               Chain<E, R, C, B, P, A> and ChainOut (2.2)
  element.rs             Element trait, ElementBank, NoteRouter (2.3)
  excite/                pluck.rs finger.rs pick.rs hammer.rs bow.rs reed.rs lip.rs jet.rs strike.rs
  resonate/              waveguide.rs eks.rs dispersion.rs loss.rs modal.rs mesh2d.rs colliding.rs
                         tine.rs reed_bar.rs clav.rs tube.rs membrane.rs
  couple/                bridge.rs soundboard.rs sympathetic.rs
  body/                  ir.rs commuted.rs modal_body.rs
  pickup/                magnetic.rs piezo.rs
  acoustic/              radiation.rs zones.rs mics.rs (adapters to lm-microfones)
  control/               articulation.rs fretting.rs tuning.rs mpe.rs pedal.rs noise.rs
  electronic/            casio.rs fm.rs (circuit-derived equation engines, section 5)
  preset/                mod.rs resolve.rs components/*.rs models/*.rs
  generated/             *_fit.rs  (LM_FIT output, do not edit)
crates/lm-microfones/src/
  lib.rs  engine.rs (MicEngine)  pattern.rs  proximity.rs  response.rs  electronics.rs  arrivals.rs
  models/ (u47.rs u87.rs sm57.rs r44.rs ... one const per mic)  generated/
crates/lm-modeling-lab/src/
  fdtd/ (string.rs membrane.rs plate.rs tube.rs collide.rs)  analysis/ (partials.rs t60.rs inharm.rs
  body_ir.rs transient.rs)  fit/ (cost.rs nm.rs cma.rs ddsp.rs)  metrics/ (physical.rs perceptual.rs)
  datasets/ (loaders, licence table)  bin/ (lab-fdtd, lab-analyse, lab-fit, lab-prove)
```

---

## 2. Core abstractions in Rust

### 2.1 The stage traits

An instrument is `exciter -> resonator -> coupling -> body -> (pickup | acoustic)`. Each stage is a trait with the
same two-method shape so a chain is generic and monomorphised. All sample types are `f32`; internal state that needs
it (see 2.9) is allowed to hold `f64` or use a numerically safe form, but the stage interface is `f32`.

```rust
/// Where a stage runs: at the voice/element rate or at the output rate.
pub trait Stage: Send + 'static {
    /// Per-model constant parameter block produced by preset resolution (section 3); `Copy`, plain data.
    type Params: Copy + Send + 'static;
    /// Build (allocates). Called in the plugin's `build`, never on the audio thread.
    fn new(p: &Self::Params, rate: SampleRate) -> Self;
    /// Re-tune without allocation (a control moved: strings new<->old, a pickup position...).
    fn retune(&mut self, p: &Self::Params, rate: SampleRate);
    /// Silence the state (voice stolen, transport stop). No allocation.
    fn reset(&mut self);
}

/// Excitation: produces force/velocity into the resonator for one element.
pub trait Exciter: Stage {
    type Gesture: Copy;                      // what a note-on/-off/MPE gives: velocity, position, pressure...
    fn trigger(&mut self, g: &Self::Gesture);
    fn release(&mut self, velocity: f32);
    /// MPE/aftertouch continuous input, 0..1 normalised (pressure, timbre) and bend in semitones.
    fn control(&mut self, c: &ContinuousControl);
    /// May read the resonator's velocity at the contact point (bow, hammer-string contact are bidirectional).
    fn force(&mut self, feedback: &Feedback) -> f32;
}

/// Resonator: a string, bar, tine, membrane, tube. Runs one sample at a time, one element each.
pub trait Resonator: Stage {
    fn set_pitch(&mut self, hz: f32);        // Hz-true; internally computes delay lengths / modal frequencies
    fn damp(&mut self, amount: f32);         // finger/felt/palm mute (0 = free, 1 = fully damped)
    /// One sample: input force at the excitation point; returns (bridge force, contact-point velocity).
    fn tick(&mut self, force_in: f32) -> ResonatorOut;
    /// Sympathetic input: force arriving from the bridge/coupling (other elements).
    fn drive(&mut self, force: f32);
}

/// Coupling/bridge: sums element bridge forces, applies bridge admittance, returns the driving point
/// force/velocity (the soundboard's input) and feeds a coupled portion back to every element.
pub trait Coupling: Stage {
    fn tick(&mut self, forces: &[f32], feedback: &mut [f32]) -> f32;
}

/// Body/soundboard: linear, one input, N radiation outputs (zones).
pub trait Body: Stage {
    const ZONES: usize;
    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]);
    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]);   // block form for FFT/partitioned IR
}

/// Pickup (electric instruments): magnetic or piezo; reads the strings' motion (not the bridge).
pub trait Pickup: Stage {
    fn tick(&mut self, string_motion: &[PickupInput]) -> f32;
}

/// Acoustic stage (last, acoustic instruments only): radiation zones -> up to 4 mics via lm-microfones.
pub trait Acoustic: Stage {
    const MICS: usize;
    fn process_block(&mut self, zones: &[[f32; MAX_ZONES]], out: &mut [[f32; 4]]);
}
```

Notes on the choices:

- Per-sample `tick` for elements (the waveguide/modal loops are recursive and short); block forms (`process_block`)
  only where the stage is a long linear filter (body IR via partitioned FFT convolution on `lm_dsp::fft::RealFft`
  [repo], acoustic stage). The chain calls element stages sample by sample inside a block loop and the downstream
  linear stages per block. The block size is whatever the host gives, split in pieces of at most `MAX_BLOCK = 64`
  frames for the sample-by-sample stages so that control (MPE ramps, pedal) is smoothed per piece. **[guess]**
- `Gesture`, `Feedback`, `ResonatorOut` are small `Copy` structs. No `dyn` anywhere in the chain.
- Electric instruments have no `Coupling -> Body -> Acoustic` tail in the signal path (the user's decision: they stop
  at the instrument's output, the amp is the existing rack). They still have a Coupling stage (bridge/saddle/nut
  coupling between the strings, which matters for sympathetic resonance and for the "bridge" feel) and, optionally, a
  light "body IR for the instrument's own physics" (a short modal body for the neck/body resonance and wolf tones; at
  most 2-4 ms), which is the permitted use of an IR.

### 2.2 The compiled chain

The chain type is fixed per model by its Rust type; nothing is chosen at run time except parameter values.

```rust
pub struct Chain<E: Exciter, R: Resonator, C: Coupling, B: Body, P: Pickup, A: Acoustic> { ... }

/// A model is a type that names its chain and carries its resolved constants.
pub trait Model: Send + 'static {
    type Chain: ChainOps;                    // object-safe-free: used by the plugin generically
    const KEY: &'static str;                 // stable text key stored in state: "bass.fender-precision"
    const FAMILY: Family;                    // Bass | Piano | Keyboard | AcousticGuitar | ElectricGuitar | ...
    const ELEMENTS: usize;                   // strings / keys / pieces that always exist
    const OUTPUTS: &'static [OutputSpec];    // names and channel counts of the desk outputs (2.8)
    const PRESET: &'static Preset;           // section 3
    fn build(rate: SampleRate, controls: &Controls) -> Self::Chain;
}
```

The plugin crate holds a `match` over a closed enum `ModelId` generated from the list of models; each arm
instantiates the model's concrete chain inside a plugin-level `enum ActiveChain { PrecisionBass(Chain<...>), JazzBass(...), ... }`
and forwards with a `macro_rules!` that expands the same call in every arm. Static dispatch inside each model,
one `match` per audio block (not per sample). Changing the model is a rebuild (it allocates): done off the audio
thread, crossfaded from the old chain, the old tail released in a tail node, as the existing mallets do for a change
of model [repo: `lm-plugins-stk` doc, U32].

Variants (a bass with 4 or 5 strings, humbucker or single coil) are different const presets feeding the same chain
type whenever the chain type can express them (the element count as a const generic `N`, pickups as a `Params`
value). A genuinely different topology (a pickup-less upright with a piezo versus magnetic) is a different Chain
type. Rule: a model never carries `Box<dyn Stage>`.

### 2.3 Elements and note routing

Decision (round 3): voices are PHYSICAL ELEMENTS. A string, a key's string set, a drum piece always exists; a note
selects an element; a new note on the same element cuts the previous (the element's resonator is re-excited, the old
energy continues only physically, i.e. a damper/finger is modelled, not a voice steal). Open strings resonate
sympathetically with the coupling.

This does not fit the existing `Synth` trait [repo: `lm-plugin/src/instrument/mod.rs`] directly: that trait is a
per-note voice pool (`type Voice`, `start`, `render(voice, freq, l, r)`, `finished`, `release`) and the
`Instrument<S>` wrapper allocates a voice per note and mixes them. Physical elements need persistent state that
outlives notes and a single coupled system. Two options:

A. Squeeze elements into `Synth::Voice` (voice index = element, a note-on on a held element re-`start`s it). Cheap
   but wrong: coupling between voices is impossible (voices render independently into a shared sum), the pool's
   release/finish logic fights the physics (a string must keep ringing after note-off by its own decay), and
   `Instrument` multiplies by the velocity as a level.
B. **Recommended**: a sibling wrapper in `lm-plugin`, `ElementInstrument<M: ElementSynth>`, next to `Instrument<S>`,
   reusing the note machinery of `instrument/notes.rs` (base notes, sustain pedal, expressions) but not the voice
   pool: it owns ONE `M` (the whole coupled instrument) and forwards the event stream to it. Because `lm-plugin` is
   shared, this addition is owned by the framework phase (section 8) and is the single change outside the new crates.
   I did not read `stream.rs` or the whole of `notes.rs`; the exact seam must be confirmed by the agent that does
   it. **[verify]**

```rust
/// Implemented by lm-plugins-modeling for each family; lives in lm-plugin (new, small).
pub trait ElementSynth: Send + 'static {
    const PARAMS: usize;
    fn set_param(&mut self, index: usize, value: f32);
    fn note_on(&mut self, n: &NoteOn);                 // key, velocity, channel (MPE member), note id, sample offset
    fn note_off(&mut self, id: NoteId, velocity: f32);
    fn expression(&mut self, id: NoteId, e: Expression, value: f32, ramp: u32);   // Tuning(bend), Pressure, Timbre, Pan
    fn midi(&mut self, bytes: [u8; 3]);                // CCs (articulation CC, pedal CC64/66/67), keyswitch notes
    fn render(&mut self, outs: &mut [&mut [f32]]);     // one slice per output channel, all the same length
    fn tail_finished(&self) -> bool;
}
```

`NoteRouter` (in `lm-modeling/src/element.rs`) is the model-independent logic that decides which element a note
sounds on:

```rust
pub trait Router: Send + 'static {
    /// Choose (element, fret/position) for a key given what is held and the articulation. None: out of range.
    fn route(&mut self, key: u8, vel: f32, ctx: &RouteCtx) -> Option<Placement>;
    fn release(&mut self, id: NoteId) -> ReleaseAction;      // damp, let ring, or hammer-off to a lower fret
}
pub struct Placement { pub element: u8, pub fret: f32, pub gesture_hint: GestureHint }
```

Mapping by family:

- **Piano / keyboards (keys)**: element = key (88 or 61, constants); each key has 1-3 strings (a `StringSet` with
  `N_STRINGS` const, with the unison detune from the preset). Router is identity on the key; polyphony is the key
  count, no voice stealing. Damper: sustain pedal (CC64, with half-pedal as a continuous 0..1), sostenuto (CC66), una
  corda (CC67) are `control/pedal.rs` state read by the dampers' `damp()`/exciter hammers.
- **Bass / guitar (strings + frets)**: element = string; a key maps to (string, fret) by the lowest-position rule with
  a held-note context: prefer the string that keeps the hand within a span of 4-5 frets, use open strings when the
  pitch equals a string's open pitch (they ring true), prefer an unused string over cutting one still ringing, tie
  breaks by the model's "hand position" state. Keyswitch/CC articulation can pin a string ("position lock", e.g. the
  upright's thumb position); MIDI channel can pin a string (one channel per string, the guitar-synth convention)
  because MPE members carry string identity when the controller is a string controller **[guess]**. A new note on a
  string cuts the previous note there: `Resonator::damp(1)` on the old fret's termination (the fret/finger moves; the
  string keeps its energy: it is a physical re-termination, which is what makes hammer-ons/pull-offs/legato sound
  right: the string is NOT re-excited when the articulation is legato). Fret change = a change of effective
  length by `set_pitch` (a smooth ramp of the delay, `Fretting::ramp_ms`), with the nut/fret end-condition filter
  (finger vs fret vs open).
- **Percussion later**: element = piece (membrane/bar), key -> piece by a map const.

Notes with pitch bend (MPE): `Expression::Tuning` is semitones added to the note's pitch [repo: `event.rs`]; the
element applies it as `set_pitch(base * 2^(bend/12))` at control rate with a one-pole smooth of 5 ms (avoiding
zipper noise in the delay line), plus the physical consequence: bending a plucked string raises its tension, which
adds a small amplitude/inharmonic change (`tension_modulation`, only models where it matters, a **[guess]** to be
validated against FDTD).

The `Fretting` logic keeps a hook (`trait FingeringPolicy`) so that the parked musician-simulation framework can
later replace the default heuristic without touching the chain. Nothing more is designed now.

### 2.4 Sympathetic resonance and coupling

Each element returns a bridge force; the `Coupling` stage sums them with per-element weights and returns a fraction
as feedback into every element's `drive()`. With one shared bridge admittance `Y(s)` (a short filter) this is the
standard coupled-strings model [known: Weinreich 1977, "Coupled piano strings", JASA 62(6); Smith, *Physical Audio
Signal Processing*, "Digital waveguide models of coupled strings" **[verify page]**]. For `N` elements the cost is
`N` multiply-adds per sample plus one filter: for a piano with 88x(1-3) strings only the SOUNDING elements (energy
above a floor, tracked per element with a leaky peak follower) tick; undamped strings with no energy are skipped,
but are woken when the feedback to them exceeds `-90 dBFS`. This "sleeping element" rule is how the sympathetic
resonance (open strings ringing, a piano with the pedal down) stays within budget. Test: the coupled system's
two-string beating/double decay (Weinreich) is reproduced (bi-exponential decay with the expected ratio).

Piano pedal-down sympathetic resonance = all dampers off = every element awake; budget check: worst case 230 strings
awake at 48 kHz x 4 (waveguide + loss + dispersion) ~ 230 x (3 filters) = fine for f32 (**[guess]** < 10% of a core;
to be measured in phase 2).

### 2.5 MPE, expression and articulations

MPE per note is already carried by the engine: `Expression::{Pan, Tuning, Pressure, Timbre}` with a ramp, and the
renderer already allocates an MPE member channel per note [repo: `lm-render/src/event.rs`, `renderer.rs`,
`mpe.rs`]. The existing `Instrument<S>` explicitly ignores Pressure and Timbre for built-ins
(`notes.rs`: "The built-in instruments do not use the pressure and the timbre of a note"), so `ElementInstrument`
must forward them. Mapping (defaults, each model may override in its preset):

| input | plucked/electric strings | bowed | piano/keys | winds (later) |
|---|---|---|---|---|
| velocity | pluck force and position of contact (timbre), attack-transient choice | bow speed at start | hammer speed | breath start |
| bend (Tuning) | string pitch with tension coupling | pitch | none (key = pitch; the bend rides the whole instrument's pitch only if the model allows) | pitch |
| Pressure | after-pluck: finger vibrato pressure/damping, palm-mute amount | bow force | after-touch on clav/Rhodes (bark), pedal-like effect | breath pressure |
| Timbre (CC74) | pluck position (bridge <-> neck) | bow position | hammer/tine brightness | embouchure |
| CC1 | vibrato depth (fretted) | vibrato | tremolo/vibrato (Teclado) | - |

Articulations are a small closed enum per family, selected by three sources with a fixed priority:

1. keyswitch notes (outside the playable range, a const per model, shown on the panel's articulation display),
2. a CC lane (CC32 by default **[guess]**, value ranges mapped to articulations: standard MIDI practice),
3. automatic rules (velocity above a threshold -> "slap/pop" when the model has it is NOT automatic by default;
   automatic only: legato overlap < N ms -> hammer-on/pull-off (the string is not re-excited); ghost note below
   velocity 0.12 -> muted pluck; same-key repetition below 90 ms on a bass -> alternation of finger "index/middle"
   (changes the contact position slightly, a humaniser); very low velocity on a piano -> no change).

```rust
#[derive(Clone, Copy, PartialEq, Eq)] pub enum Articulation {
  Fingerstyle, Pick, PalmMute, Slap, Pop, Harmonic, HammerOn, PullOff, Slide, Muted, Bow, Tremolo, Roll, ... }
pub struct ArticulationSet(u32);                 // bit set; each model declares which exist
pub struct ArticulationMap { keyswitches: &'static [(u8, Articulation)], cc: u8, ranges: &'static [(u8, u8, Articulation)] }
```

Baixo LM phase order follows the user's: fingerstyle, then pick/palm mute, then slap, then upright, then
fretless/bow. Each articulation is one `Exciter` + one `Resonator` termination state + optionally one recorded
transient (see 4.10), so adding one never changes the chain type of a model that already exists (a model's chain is
compiled WITH all its articulations: exciters are an enum-of-exciters inside the chain `ExciterBank`, matched per
note-on, a closed `enum` and static dispatch).

### 2.6 Sample rate

- The element runs at the host's native rate [user decision]. All parameters are stored in Hz/seconds/meters: delay
  lengths, modal frequencies, T60s, filter corners are computed from them in `new`/`retune` using the rate; nothing is
  stored as "samples". Test: every model rendered at 44.1, 48, 88.2, 96 kHz and compared (partial frequencies within
  1 cent, T60 within 5%, spectral distance below a threshold) with the generic plugin test `sample_rates`
  [repo: `lm-plugin/src/testing/suite.rs`].
- Oversampling only for nonlinear stages: pickup saturation (magnetic nonlinearity), hammer-felt contact (strongly
  nonlinear, power law), slap collisions (string-fret), bow friction, tube/transformer in the mic electronics, the
  Casio/FM engines. Use `lm_dsp::oversampling::{Upsampler<N>, Downsampler<N>, VariableUpsampler...}`
  [repo: const-generic `STAGES`, up to 8x]. A 2x or 4x section wraps only the nonlinear function, not the linear
  waveguide, so the cost is small. The nonlinear stage declares its own `OVERSAMPLE_STAGES` const (Economy option
  drops it by one stage).
- High rates (96/192 kHz): the model physics is bandlimited by the string/tube, so no extra work; the body IR is
  resampled once at build (not at run time).

### 2.7 f32 numerics: risks and mitigations

The user chose f32 over my f64 recommendation; this section is the contract that makes it safe.

| risk | where | mitigation |
|---|---|---|
| high-Q low modes (an upright's 40 Hz body mode, Q ~ 100; a bass string's fundamental 41 Hz at 48 kHz) | modal banks, biquads at `f/fs` ~ 1e-3 | never direct form I/II for resonators below ~ 200 Hz or Q > 10; use the **coupled (magic-circle / "complex one-pole") form** `y_{n+1} = r(e^{j w}) y_n` stored as two f32 with a norm correction every K samples, or **state-variable / lattice** forms; design coefficients in f64 in `new`, then round once to f32 |
| long decays (piano bass T60 ~ 20-30 s) | waveguide loop loss filter, modal radii `r = exp(-1/(T60 f_s))` close to 1 | loss designed in f64; the per-round-trip gain `g` is close to 1, so a CI test over every constant checks that `1-g` is at least 2^-20 (f32 cannot resolve a smaller loss: it fails if T60 > 40 s at the lowest note) and that the loop filter keeps its DC gain below 1 after rounding to f32 (the one-multiplier pole near z=1 is the weak spot; split the loss between two stages if needed) |
| denormals (decaying tails) | every recursive state | one `flush(x)` per feedback loop output, `if x.abs() < 1e-20 { 0.0 } else { x }`, or add a constant DC offset of `1e-18` toggled sign per sample (anti-denormal), chosen per stage by a benchmark; also the element's "asleep" threshold (-110 dBFS) stops ticking and zeros the state |
| fractional-delay tuning at low frequency | waveguide with long delay (41 Hz at 192 kHz: 4.7k samples) | the integer part in an `i32`, the fractional part in an Thiran allpass / Lagrange interpolator with its own f32 coefficient computed from an f64 `d`; read pointer position as `u32`/`f64`, never as an accumulated f32 |
| accumulated phase/time | vibrato LFOs, note time | f64 or integer (U35 already in repo rules) |
| FFT convolution of long IRs | body IR | partitioned convolution, partition 512-1024; error ~ 1e-6 relative is fine; test against a direct convolution |
| output summation of 100+ elements | piano | sum in f32 in a fixed order; fixed order = deterministic (rule V2); NaN guard at the output of each element (`debug_assert!(x.is_finite())`, release: `if !x.is_finite() { reset() }`) |

A numeric test belongs to the framework (`lm-modeling/tests/numeric.rs`): for each resonator type, render the lowest
note of its family at 48 kHz in f32 and in f64 (**[guess]**: simplest is a duplicated f64 reference implementation inside the
lab, `lm-modeling-lab::reference`; compare partial frequency and T60 within 1 cent and 5%). This is also the
trigger to revisit the f32 decision with data, not opinion: if a model fails this test and no f32-safe form exists,
that ONE stage is promoted to f64 internally with an f32 interface (allowed by the contract; the user's choice
concerns the program's arithmetic, not forbidden internals) and I report it.

### 2.8 Real-time rules and multiple outputs

- No allocation, no locks in `render`/`tick`/`retune`. All buffers allocated in `Stage::new`. Element pools fixed at
  build. A change of model allocates a new chain off the audio thread (`build`), then swaps (U32 mechanism).
- Parameter smoothing per piece (`MAX_BLOCK`); control-rate work (pitch ramps, pedal, MPE) happens at the start of
  each piece, not per sample.
- Determinism: the node's `Rng` seeds noise (mechanical noises, pluck-position humanisation) per note start
  [repo: `Synth::start(..., rng: &mut Rng)`], so offline renders repeat.
- **Outputs**: a model declares `OUTPUTS: &[OutputSpec]` and the plugin's `ports` function returns them as
  `lm_plugin::Port::new(name, channels)` [repo: the Sampler returns one `Port` per AVL group, `group_ports()`]. For
  acoustic instruments with mics the outputs are the mics in groups ("Piano - Hammers", "Piano - Pair", "Piano -
  Room"); the host creates GROUPED desk channels automatically with a group master (round 8). Electric instruments:
  one stereo (or mono) "main" output. A `mic_count` control (1, 2, 3, 4 mics) maps to the enabled ports. Behaviour
  with the engine's global room later: the room, which reads the instrument and the mics, is an engine service
  addressed from the instrument's descriptor ("this port is a mic at position X, aimed at Y"): see 2.9.
  **Open question Q4**: how a descriptor publishes per-port metadata (name, group, mic position) to the host; the
  Sampler's `Port` has only a name and channel count [repo], so a small extension (`group: Option<&'static str>`)
  is needed.

### 2.9 The acoustic stage and its connection to the global room

The acoustic stage is the last stage of an acoustic model. It takes the body's radiation zones (e.g. piano:
soundboard-treble, soundboard-bass, lid, open-lid-strings; guitar: top, back, sound hole; upright bass: top, back, f-holes)
and produces one signal per virtual mic.

```rust
pub struct Zone { pub pos: [f32; 3], pub axis: [f32; 3], pub directivity: &'static [BandGain] /* octave bands x polar */ }
pub struct MicPlacement { pub model: &'static MicModel, pub setting: u8, pub pos: [f32; 3], pub axis: [f32; 3] }
// lm-microfones:
pub struct MicEngine { ... }
pub struct Arrival { pub delay_s: f32, pub gain: f32, pub dir: [f32; 3], pub bands: [f32; N_BANDS] }
impl MicEngine {
    pub fn new(model: &'static MicModel, setting: u8, rate: SampleRate) -> Self;
    /// direct path + images: the room study's 4.3/5.6 order of operations
    pub fn process(&mut self, source_band_signals: &[&[f32]], arrivals: &[Arrival], out: &mut [f32]);
    pub fn process_direct(&mut self, src: &[f32], distance_m: f32, theta: f32, out: &mut [f32]);   // free field: no room
}
```

Inside lm-modeling (no room), a mic sees only the DIRECT path (image 0) from each radiation zone: per zone a band
split (Linkwitz-Riley 4-6 bands, done once per zone, shared by all mics), per mic and zone a gain from the zone's
directivity and the mic's pattern at the arrival angle per band (`lm-microfones`'s design 5.1-5.3 of
`microphone-simulation.md`: option C, per-band angle tables), proximity filter from distance, on-axis response
`H0(f)`, electronics (tube/transformer reuse of `lm_dsp::analog` and `tube`). The same `MicEngine::process` accepts
a list of `Arrival`s, so the engine's global room later feeds image-source arrivals plus the shared tail share into
the SAME engine without any change in lm-modeling: when a room is present, the instrument's acoustic stage is told
(`Acoustic::set_room_mode(Direct | RoomFeeds)`) to stop applying its own direct-path combination and instead hand the
host the zone signals (`zones` become extra output channels) plus the mic placement metadata; the host runs
`lm-microfones` with the room's arrivals. This is the "virtual mics read the room" decision of
`openal-room-study.md` 5.6. Until the room exists, `Direct` is the only mode. **[guess]**: the zone signals
transport format (N zones as multichannel `Port`) is the cleanest interface; the alternative (the host calls into
the instrument's `Acoustic` object) couples host and plugin too much.

Mic count 1-4, each its own desk channel, names and models of classic mics (e.g. a spaced pair of two U87-class,
an XY of two SM81-class, a ribbon on the hammers, an omni at the room corner): these are MIC PRESETS (a
`MicSetup` const: models + positions + aims + names), the instrument's "Microphone" control picks one (section 3.5).

Electric instruments: the Pickup stage replaces Body/Acoustic. The IR allowed is only the instrument's own mechanical
physics (neck/body resonance as a short modal body), per the user's round 4.

---

## 3. The preset system

### 3.1 Principles

- Everything is a `const`: no JSON preset files, no user presets (round 14; also `presets-json-only` is about the
  program's preset formats for other plugins; here there are NO presets in JSON at all, the plugin's JSON state stores
  only the choice).
- Presets over presets with inheritance and overrides (round 13): a layer stores only what it changes; fixing a
  component improves everything built on it.
- Resolution happens at build time (the plugin's `build`, not the audio thread) into a flat, `Copy` parameter block
  that the stages consume. Run time sees no inheritance.

### 3.2 Expressing inheritance in const Rust

Const Rust cannot do dynamic maps, so a preset layer is a static table of typed, optional fields, resolved by a
`const fn` or a runtime function that walks `base` links.

```rust
/// A layer of overrides over a parent. All fields optional; None = inherit.
pub struct Layer<P: 'static> {
    pub name: &'static str,
    pub base: Option<&'static Layer<P>>,
    pub set: P,                       // P = a struct of Option<T> fields, e.g. StringSetOverrides
}
/// Example component: strings
pub struct StringSetO {
    pub gauge_mm: Option<f32>, pub material_density: Option<f32>, pub tension_n: Option<f32>,
    pub stiffness_e: Option<f32>, pub t60_low_s: Option<f32>, pub t60_high_s: Option<f32>,
    pub wound: Option<bool>, pub age: Option<AgeCurve>,
}
pub trait Resolve { type Out: Copy; fn resolve(&'static self) -> Self::Out; }
// Generated by a macro per component kind: merge(base_resolved, self.set) walking base links; depth <= 8 (checked in test).
macro_rules! layer_type { ($Name:ident, $Over:ident, $Out:ident { $($f:ident : $t:ty),* $(,)? }) => { ... } }
```

A macro (`preset!`) generates, for each component kind, the `Overrides` struct (all `Option`), the `Resolved` struct
(all concrete, `Copy`) and `resolve()`. Presets are declared as `pub static` (not `const`, since `base` refers to
other statics; `Option<&'static ..>` in a `static` is fine, const evaluation is not required). Resolution walks the
chain base-first at plugin build time; a unit test resolves every preset of every model and checks no field stays
unset at the root (a root layer is "complete": a `Resolved` default value by `const` constructor).

Composition across component kinds (the "preset of presets"): a model is a struct of component references.

```rust
pub struct ModelPreset {
    pub key: &'static str,              // "bass.fender-precision-1960"
    pub name: &'static str, pub maker: &'static str, pub year: u16, pub blurb: &'static str,
    pub family: Family,
    pub base: Option<&'static ModelPreset>,   // a variation inherits: "Precision 1960 (flatwound, old)"
    pub strings:  Pick<&'static Layer<StringSetO>>,     // Pick = Inherit | Use(&'static ...)
    pub pickups:  Pick<&'static PickupSetup>,           // positions + pickup layers
    pub body:     Pick<&'static Layer<BodyO>>,          // wood, mass, neck
    pub neck:     Pick<&'static Layer<NeckO>>,
    pub exciters: Pick<&'static ExciterSet>,
    pub articulations: Pick<&'static ArticulationMap>,
    pub mics:     Pick<&'static MicSetup>,              // acoustic models
    pub controls: ControlSpec,                           // which general controls exist and their ranges (3.4)
    pub overrides: ModelOverrides,                       // ad-hoc tweaks at the model level (any component field)
}
```

`ModelPreset::resolve(&self) -> ModelParams` returns the flat parameter block (a struct of the components'
`Resolved` values) that `Model::build` hands to each stage's `Params`. "Presets of presets of presets" is just the
`base` chain on `ModelPreset` plus the component layers' own chains; depth is limited to 8 by a test.

Components (consts, shared across models; examples, not complete):

- `strings::ROUNDWOUND_NICKEL_045_105`, `FLATWOUND_SS`, `TAPEWOUND`, `NYLON_CLASSICAL_NORMAL_TENSION`, `PHOSPHOR_BRONZE_12_54`,
  `PIANO_WIRE_*` per register (with Railsback stretch), all with a "new" and an "old" end (see 3.4).
- `pickups::PRECISION_SPLIT_COIL`, `JAZZ_BRIDGE_SINGLE`, `STINGRAY_HUMBUCKER`, `STRAT_SINGLE`, `TELE_BRIDGE`, `PAF`,
  `PIEZO_UNDERSADDLE`, plus positions along the string (fraction of scale length).
- `body::WOOD_ALDER`, `ASH`, `MAPLE`, `SPRUCE_TOP`, `MAHOGANY`, with density/damping loss that feed the neck/body modal set.
- `hammers::STEINWAY_D_FELT_NEW`, `..._WORN`, `YAMAHA_*`.
- `rooms/mic setups`: `MicSetup::JAZZ_CLOSE`, `CLASSICAL_AB`, ... (names of mics from `lm-microfones`).

Names and provenance are honest: "inspired by"; each model's `ModelPreset` has `data_quality: "analysis" | "measurement-based" | "nominal"`
(the same honest-provenance idea as the mic data model) shown in a small info line on the card.

### 3.3 Variations

Variations ARE model presets with a `base` (the user's "system presets: models and their variations"):
"Fender Precision 1960" -> "Precision 1960, flatwounds", "Precision 1960, dead strings", "Precision 1972 (maple neck)".
The explorer card shows models; a variation chooser on the panel lists the model's variations (a small dropdown or
chips).

### 3.4 The few general controls

Stored values are 0..1 (or an enum key), declared per model in `ControlSpec`; each control maps through the
resolved preset to a continuous modification of the parameter block at `retune` time:

| control | effect on the parameter block |
|---|---|
| `strings` (new <-> old), 0..1 | interpolates the string set's `AgeCurve`: brightness (HF T60 and `t60_high`), inharmonicity slightly, damping; for piano "hammers new <-> worn" is the same slot |
| `pickup` / `microphone` | choice among the model's declared pickup setups, or mic setups (enum); blend position for pickups (bridge <-> neck) when the model has a selector |
| `tone` | the instrument's own tone control (bass: a passive RC; it is the model's own circuit, not an EQ) |
| `body`/`room` (acoustic) | mic distance (close <-> far) as 0..1 along the mic setup's geometry |
| `noise` (0 = clean) | level of the mechanical noises (piano: key/pedal/damper; bass: fret/finger/string squeak; clav: key thud) |
| `tuning` | temperament (equal, a few historical) and A4 follow the project; piano stretch on/off |

Piano extras: half-pedal is CC64 (not a control); una corda/sostenuto via CC67/66. The number of controls per model is
at most 5-6; there is no "physics knob".

### 3.5 What the plugin stores

The state is small and plain; it fits `lm-state` and the frozen-defaults mechanism [repo: `lm-state/src/schema.rs`
(`FieldSpec` with `FieldKind::Choice(&[..])`, `Real`; `ParamSpec` with permanent keys, aliases), `frozen.rs`
(`check_frozen_defaults`, version bump + `upgrade` for any default change)].

Per instrument (example Baixo LM):

- field `model`: `FieldKind::Choice(&[ "precision-1960", "precision-1960-flat", "jazz-1964", "stingray-1976", "upright", "guitarron", "siodoni-2" ...])`
  - a stable text key, never a number (U30). Adding a model = appending a key (new schema version; the default
  stays; old projects unaffected). Removing or renaming a key = a declared alias in the upgrade, never silently.
- params (automatable, `ParamSpec`): `strings` (0..1, def 0.25), `pickup` (0..1 blend, def per model), `tone` (0..1),
  `mics` / `distance` for acoustic models, `noise` (0..1, def 0.5), `output_level` (dB). Keys are permanent (C5).
- fields: `pickupSetup` (Choice per model; because the Choice set depends on the model, store ONE superset Choice of
  all setup keys and validate by model at build, falling back to the model's default if the key does not belong: no
  state is rejected), `micSetup` (Choice), `articulationCc` (Int 0..127, def 32), `keyswitchBase` (Int, def 24),
  `economy` (Bool).
- instrument functions `add_instrument_functions` (the generic section is hidden for these since they own their
  envelopes: `Synth::OWN_ENVELOPES = true` equivalent and `lm_port::envelopes::own_envelopes` must list `baixo-lm`,
  `piano-lm`, ... as "own" [repo: `docs/instrument-envelopes.md`], kept in agreement by the lm-session test).

Frozen-defaults implications: the defaults file (`tests/data/defaults.json`) of `lm-plugins-modeling` records every
field and param default. A CHANGE to a model's own preset values (the Rust consts) is NOT a schema default change
and needs no bump: the model's sound improving is intended ("fixing a model improves every project that uses it").
A change to a stored default (e.g. `strings` default 0.25 -> 0.3) needs a version bump + upgrade, per U29. To keep
the exception honest, every preset const has a `revision: u16` surfaced in the project (written into the node as a
read-only `modelRevision` field on save) so a future tool can say "this project was made with Precision rev 3"; a
golden-render regression test per model (hash of a fixed phrase, tolerance by spectral distance) guards unintended
changes in CI: a deliberate sound change re-blesses the golden with `LM_BLESS=1` (same idiom as `LM_BLESS_DEFAULTS`).

---

## 4. Algorithm catalogue

Each row: module, what, reference, test. Tests are in `lm-modeling/tests/` unless stated; "FDTD" means compared with
the lab's reference solver (section 6).

### 4.1 Waveguide with fractional delay (`resonate/waveguide.rs`)
Digital waveguide string: two delay lines (or one with a loss/dispersion loop), terminations, pickup points.
Refs: Smith, *Physical Audio Signal Processing* (online book, CCRMA) [known]; Karjalainen, Valimaki, Tolonen,
"Plucked-string models: from the Karplus-Strong algorithm to digital waveguides and beyond", CMJ 22(3), 1998 [known].
Fractional delay: Lagrange and Thiran allpass (Valimaki, "Discrete-time modeling of acoustic tubes using fractional
delay filters", Helsinki thesis 1995; Laakso et al., "Splitting the unit delay", IEEE SPM 13(1) 1996) [known].
Test: pitch error < 0.5 cent across the range at 44.1/48/96 kHz; no click when `set_pitch` ramps; reproduces
the FDTD string's first 20 partials within 1 cent (inharmonicity from dispersion in 4.3).

### 4.2 Extended Karplus-Strong (`resonate/eks.rs`)
Jaffe & Smith, "Extensions of the Karplus-Strong plucked-string algorithm", CMJ 7(2), 1983 [known] (pick position
comb, stiffness allpass, dynamics lowpass, tuning allpass). Karplus & Strong, CMJ 7(2), 1983 [known]. This is the
cheap economy engine and relates to the existing `lm_dsp::vibed::VibratingString` [repo: a Karplus-Strong string
with `restart`, `next_sample`, `length_for`], which stays untouched (legacy parity A/B). Test: decay time per partial
vs the loss filter's design target; difference to the waveguide in 4.1 below a bound.

### 4.3 Dispersion allpass design (`resonate/dispersion.rs`)
Stiff-string inharmonicity `f_n = n f0 sqrt(1 + B n^2)`. Design a cascade of 1st/2nd-order allpass sections so that
the loop phase delay reproduces `B` for the note: Rocchesso & Scalcon, "Accurate dispersion simulation for piano
strings", NMISP 1996 and "Bandwidth of perceived inharmonicity for physical modeling of dispersive strings", IEEE
TSAP 7(5), 1999 [known, **[verify]** exact titles]; Abel, Valimaki, Smith, "Robust, efficient design of allpass
filters for dispersive systems", DAFx/ICASSP ~2010 [verify]; Van Duyne & Smith, "A simplified approach to modeling
dispersion caused by stiffness in strings and plates", ICMC 1994 [known]. Fletcher's `B` formulas (Fletcher &
Rossing, *The Physics of Musical Instruments*, 2nd ed. 1998; Fletcher 1964 "Normal vibration frequencies of a stiff
piano string", JASA 36) [known]. Test: measured `B` of the model (lab's partial tracker) vs the design `B` within 5%
for B from 1e-5 (bass guitar) to 1e-3 (piano treble); each section stable; computed in f64 at design time.

### 4.4 Loss filter fitting (`resonate/loss.rs`, fit in lab)
Frequency-dependent decay `T60(f)` -> a one-pole/one-zero or 2nd-order loop filter and per-round-trip gain: Smith
"Physical Audio Signal Processing" (loop filter design), Valimaki & Tolonen, "Development and calibration of a
guitar synthesizer", JAES 46(9), 1998 [known]; Bank & Valimaki, "Robust loss filter design for digital waveguide
synthesis of string tones", IEEE SPL 10(1), 2003 [known]. Test: T60 per partial of the output vs target within
10% for partials up to 20 (the lab's T60 estimator), at the lowest and highest note.

### 4.5 Modal banks (`resonate/modal.rs`)
Parallel complex resonators (modal synthesis) for bars, tines, plates, bodies, membranes: Adrien, "The missing link:
modal synthesis" in *Representations of Musical Signals*, MIT 1991 [known]; Bilbao, *Numerical Sound Synthesis*,
Wiley 2009 [known]. Coupled-form implementation (2.7). The existing STK `ModalBar` [repo: `lm-plugins-stk/src/stk`]
is the legacy-compatible one and is kept as is. Test: single-mode amplitude/frequency/decay exactness (f32 vs f64
reference), 200 modes < budget, no denormal stall.

### 4.6 2D mesh / membranes and plates (`resonate/mesh2d.rs`, `membrane.rs`)
Digital waveguide mesh: Van Duyne & Smith, "Physical modeling with the 2-D digital waveguide mesh", ICMC 1993 [known];
Fontana & Rocchesso, "Signal-theoretic characterization of waveguide mesh geometries for models of two-dimensional
wave propagation in elastic media", IEEE TSAP 9(2), 2001 [verify]; dispersion error of the mesh and its correction
(Savioja & Valimaki, "Interpolated rectangular 3-D digital waveguide mesh", 2000 [verify]). For a drum membrane
and a soundboard-as-plate: FDTD plate (Bilbao 2009 chap. 12). In the runtime used only for percussion and small
parts (a modal approximation of the soundboard is preferred for pianos). Test: membrane mode frequencies
(Bessel zeros `j_mn`) vs analytic within 2% after dispersion compensation.

### 4.7 Nonlinear collisions (`resonate/colliding.rs`)
String against fret/pickup/bridge, slap against frets; hammer against string. Contact law `F = K * max(0, x)^p`:
Chaigne & Askenfelt, "Numerical simulations of piano strings. I", JASA 95(2) 1994 [known]; Bilbao & Ducceschi, "Plate
reverberation: ... " no; for string-barrier: Bilbao, "Numerical modeling of string-barrier collisions", ISMA 2014
[verify]; Bilbao, Torin, Chatziioannou, "Numerical modeling of collisions in musical instruments", Acta Acustica united
with Acustica 101, 2015 [verify]. Runtime: a lumped per-contact model in the waveguide (reflection at a moving
termination), 2x oversampled. FDTD reference in lab handles the full collision. Test: slap click spectrum and decay
vs FDTD collision (spectral distance); passivity: energy never increases without input.

### 4.8 Hammer (`excite/hammer.rs`)
Hammer-string interaction with a hysteretic felt: Stulov, "Hysteretic model of the grand piano hammer felt", JASA
97(4), 1995 [known]; Chaigne & Askenfelt 1994 (power law); Hall & Askenfelt, "Piano string excitation V: spectra for
real hammers and strings", JASA 83, 1988 [known]. Parameters (mass, felt stiffness `K`, exponent `p`, hysteresis,
strike point) from the hammer component; velocity-dependent spectrum emerges from the physics. Test: hammer contact
duration vs velocity (known 2-4 ms trend in the literature), spectrum slope vs velocity increasing.

### 4.9 Bow friction (`excite/bow.rs`)
Friction curve (Schelleng/McIntyre-Schumacher-Woodhouse): McIntyre, Schumacher, Woodhouse, "On the oscillations of
musical instruments", JASA 74(5), 1983 [known]; Schelleng, "The bowed string and the player", JASA 53, 1973 [known];
Serafin, "The sound of friction: real-time models, playability and musical applications", Stanford thesis 2004
[verify]; thermal model, Woodhouse 2003 [verify]. Solved with an implicit Newton step per sample (bounded iterations,
2 typically). Test: Helmholtz motion emerges (stick-slip period = fundamental) over the Schelleng bow force-position
diagram region; no chaotic output inside it.

### 4.10 Reed, lip, jet (later: winds) (`excite/reed.rs`, `lip.rs`, `jet.rs`; `resonate/tube.rs`)
Clarinet/sax reed: Schumacher 1981 "Self-sustained oscillations of the clarinet", Acustica 48 [known]; Smith, "Efficient
simulation of the reed-bore and bow-string mechanisms", ICMC 1986 [known]; lip valve (brass): Adachi & Sato "Time-domain
simulation of sound production in the brass instrument", JASA 97(6), 1995 [known]; flute jet: Verge et al. 1994,
Fletcher & Rossing [known]. Out of scope for the first waves; reserved so the stage traits do not block them. Test
(when done): oscillation threshold and register vs analytic.

### 4.11 Commuted synthesis and body IR (`body/commuted.rs`, `body/ir.rs`)
Because the chain is linear after the bridge, the body can be commuted with the string for plucked excitation:
Smith, "Efficient synthesis of stringed musical instruments", ICMC 1993 [known]; Karjalainen, Smith, "Body modeling
techniques for string instrument synthesis", ICMC 1996 [known]; Valimaki et al., "Commuted waveguide synthesis of
the clavichord", CMJ 27(1) 2003 [verify] (piano: Smith & Van Duyne, "Commuted piano synthesis", ICMC 1995 [known]).
Body IR (violao, upright bass top, piano soundboard) from measured/modelled impulse responses, stored as a compact
model: a sparse modal set (frequency, T60, amplitude, per zone) for the low modes plus a short stochastic FIR tail
(first ~5 ms), converted to the runtime form by the lab. Fixed partitioned FFT convolution through `lm_dsp::fft::RealFft`
[repo] when the IR is longer than 4096. Test: reproduction of the source IR's magnitude (1/3-octave) within 1 dB
and of its decay curve; CPU per body.

### 4.12 Magnetic pickup model (`pickup/magnetic.rs`)
Output is `d/dt` of the flux linked, which depends on the string's motion in the pickup's aperture, with finite
aperture (spatial low-pass), the coil's inductance/resistance/capacitance with cable load (resonant peak 2-5 kHz for
humbuckers, 4-8 kHz singles), and eddy/ferrous nonlinearity of the string moving non-linearly in the field. Refs:
Horton & Moore, "Modeling the magnetic pickup of an electric guitar", Am. J. Phys. 77(2), 2009 [known]; Paiva,
Paiva, Pakarinen, Välimäki, "Acoustics and Modeling of Pickups", JAES 60(10), 2012; Pakarinen
& Yeh, "A review of digital techniques for modeling vacuum-tube guitar amplifiers", CMJ 33(2), 2009 [known] (the amp is
OUT of scope); Implementation: spatial integral over the
aperture of the string's transverse displacement slope (sampled at 2-3 points along the string via the waveguide's
two rails) -> derivative -> RLC load as a 2nd-order resonator (library: `lm_dsp::analog::network` / biquads)
-> mild saturation with 2x oversampling. Hum-cancelling (two coils) and out-of-phase positions fall out of the
sum. Test: spectrum notches at pickup position (`sinc` of the aperture and the comb at position `x/L`) match the
analytic prediction; resonance peak where the preset's L/C says; against recordings (IDMT-SMT-Bass in `refs/datasets`
[repo]) the pickup positions' relative spectra agree in Bark distance.

### 4.13 Piezo (`pickup/piezo.rs`)
Under-saddle piezo = a transducer of bridge force (not string velocity): a force sensor with high-pass (the
piezo/preamp capacitance forms a high-pass with the preamp's input impedance), strong bridge-body-resonance coupling
(quack), and the equivalent of the "piezo spike" at attack. Refs: Karjalainen (above); practical: Rothstein /
Sound On Sound guides [not a citation]. **[guess]**: force sensing of the bridge via the coupling stage's output, a
1st-order high-pass, and a short modal body coloration (the "quack" at 1-2 kHz). Test: spectral tilt and transient
ratio vs a recorded piezo DI where available (dataset?), else invariants only (the spectrum is bridge force).

### 4.14 Acoustic stage (`acoustic/*`, with `lm-microfones`)
Radiation zones: zone sources with an octave-band directivity (instrument balloon data: *A Database with
Directivities of Musical Instruments*, arXiv 2307.02110; Weinzierl et al. TU Berlin anechoic instrument database 2017
**[verify licences]**; Meyer, *Acoustics and the Performance of Music*, Springer, for polar patterns of strings and
pianos [known]). Mics: per `docs/microphone-simulation.md` section 5: first-order pattern family `a + (1-a) cos`
with per-band angle tables, proximity `1 + 1/(jkr)`, on-axis response, electronics. Surrey mic IR dataset (CC BY 4.0,
in `refs/surrey-mic-irs/`) used to derive/validate the classic mic parameter sets. Test: for an ideal source and each
model, the simulated mic response vs the data (Bark distance), proximity boost matches the closed form of
section 1.3 of that doc; polarity of the rear lobe; stereo pair correlation of a coincident XY at 90 degrees.

### 4.15 Transient hybrids (`excite/transient.rs`)
Short (<= 80 ms) recorded attacks (finger noise, slap click, fret noise, pick click): extracted from the datasets by
the lab (`analysis/transient.rs`: attack detection, subtraction of the modelled sustain, window), stored as a small
embedded float array with velocity layers (<= 4) and played through the same stage chain's body/pickup (they enter
at the exciter's output so the pickup/body shapes them). Only where the licence allows redistributing excerpts
(one more field in the datasets table); otherwise the lab synthesises the transient by a fitted noise-shaping model
instead. Test: transient energy ratio and spectral distance of attack vs reference; the sustain after 80 ms is
bit-identical with and without the transient (the model remains the sustain).

### 4.16 Tuning (`control/tuning.rs`)
Piano stretch (Railsback curve): Railsback, "Scale temperament as applied to piano tuning", JASA 9, 1938 [known];
Young, "Inharmonicity of plain wire piano strings", JASA 21, 1949 [known]; the model computes stretch from `B` and
the Rayleigh/ Fletcher approach for octave matching (tuned partial coincidences) [guess: simpler is a table by key]
plus the unison detune of multi-string notes (a few tenths of a cent, from the preset), 12-string octave
pair detune, temperaments (equal, Werckmeister III, Kirnberger III, meantone) and the project's A4 [project
parameter]. Test: stretch at A0/C8 within the published range (about -30/+30 cents **[guess]**), temperaments'
cent tables vs published.

### 4.17 Fretting and control logic (`control/fretting.rs`, `control/articulation.rs`)
Hand-position heuristics for string/fret choice [no standard reference; guitar-tablature arrangement literature:
Sayegh 1989, "Fingering for string instruments with the optimum path paradigm", CMJ 13(3) [known]; Tuohy & Potter
2005 genetic algorithm [verify]]. We use a greedy rule with a position state, not an optimiser (the parked
musician framework may). Test: a table of musically expected choices (e.g. E1 on a 4-string bass = open E; G2 near
the nut at fret 3 on the E string vs open G: prefers open string when the preceding note is on it...).

### 4.18 Real-time infrastructure (`numeric.rs`, `chain.rs`)
Denormal guard, safe tanh, coupled resonators, SOS cascade (use `lm_dsp::filters`/`rbj` where they exist [repo]).
Tests: allocation-free (a counting allocator in a test, as the repo's plugin suite may already do; else
`assert_no_alloc` pattern **[verify]**), NaN-free over randomised parameters (the existing generated plugin tests
`lm-plugin/src/testing`).

---

## 5. Electric pianos, the Casiotone and FM

### 5.1 Tine, reed, clavinet as PHYSICAL models (Teclado LM)

Chain: exciter (hammer with felt/neoprene tip for Rhodes, rubber-tipped hammer + reed for Wurlitzer, tangent
pressing the string for the Clavinet) -> resonator (tine: a stiff cantilever bar with its tonebar, coupled; reed: a
cantilever; clav: a stiff string with a damper termination: it IS a string, a standard waveguide with the tangent
terminating it, strike at a fixed point) -> pickup (electromagnetic for the Rhodes: the tine moves in the field of a
magnet, which is a NONLINEAR displacement-to-flux function, giving the bark; electrostatic for the Wurlitzer: the
reed vibrates in front of a charged plate, capacitance varies as `1/(d - x)`: nonlinear; clav: two magnetic pickups
with a selector and the famous phase/position combinations) -> instrument preamp stage (Rhodes: passive tone-stack
into the electronic or into the amp; Wurlitzer: a small transistor preamp with its own colour; this preamp is the
instrument's own circuit and is modelled as a short equation block via the analog-classics machinery) -> output. No
acoustic stage (electric instruments stop at the output).

Physics: Euler-Bernoulli beam for the tine/reed with mode ratios (1 : 6.27 : 17.55 ... for a clamped-free beam)
[known: Fletcher & Rossing; Bilbao]; Rhodes tine = tine + tonebar coupling (Shear, Wright, "The Rhodes piano tine",
**[verify]**; Shear's thesis "Digital Waveguide ... electric piano" and Gregory/ Schumacher "Electric pianos" JASA?
**[verify - found no certain reference from memory]**); the pickup nonlinearity yields the characteristic velocity-
dependent bark: modelled as `phi(x) ~ x/(1 + (x/x0)^2)^{3/2}` for a point-dipole field **[guess; fit to FDTD/
recording]**. Implementation: `resonate/tine.rs` (modal bank with a handful of modes from a beam model; mode
frequencies per key from a physical formula for length/mass, the rest by the lab fit), `resonate/reed_bar.rs`,
`resonate/clav.rs` (a waveguide), pickups `pickup/magnetic.rs` (reused, with dipole nonlinearity) and `pickup/electrostatic.rs`.
Test: mode ratios vs beam theory; bark ratio (2nd harmonic vs level) vs recordings of the datasets, if any
electric-piano data exists (else tests from invariants + FDTD of the beam: `lm-modeling-lab::fdtd::beam`).

### 5.2 Casiotone 403 and FM: circuit/chip emulation as REFERENCE, then optimised equations

User decision (round 13): inside Teclado LM, with their own engine, using the analog-classics method. The method in
this repository [repo: `crates/lm-dsp/src/analog`, e.g. `la2a.rs` + `la2a_fit.rs`, `urei1176_fit.rs`,
`strip_units_fit.rs`] is: a reference (ngspice netlist or full circuit simulation) -> the equation model (fewer
states, closed forms) with constants FITTED to the reference's measurements -> generated `*_fit.rs` files written by
a test run with `LM_FIT=1` ("do not edit") -> default equation model, circuit as reference (decision "Analog:
equations by default"). We apply the same:

- **Casiotone 403** (the Casiotone 403 is a late-1980s mini keyboard with a digital tone generator
  **[verify the architecture: the CT-4xx family used a custom LSI sample/waveform ROM with envelope generators and
  analog output stage; confirm from the service manual before designing]**). Reference: a bit-accurate emulation of the
  waveform generation + the analog output filter (ngspice for the discrete part: the RC network and the amp), by the lab.
  Equation engine `electronic/casio.rs`: the waveform tables (extracted from the chip's behaviour; no ROM dump unless a
  legal source, otherwise reconstructed from recordings by the lab: waveform per patch from long-sustain recordings,
  a "wavetable from audio" step in `analysis/`), the envelope generators as piecewise-exponential stepped envelopes (the
  chip's stepped rate, with quantisation noise), the DAC (low bit depth, sample rate, **its aliasing is part of the
  sound**: a fixed-rate stage then resampled to the host rate with a deliberately non-ideal resampler, `Resample::Zoh`),
  the analog output (equations from the circuit). Test: against the lab's reference render: spectral distance,
  aliasing components' level; the stepped envelope shape.
- **FM timbres** (DX-style electric pianos, bells): operators as in the existing OPL work [repo: `lm-plugins-opulenz`,
  `lm-sys-resid` etc. exist for chips] plus the DX7's specifics: the DX7's operator, feedback, envelope rates
  (Chowning, "The synthesis of complex audio spectra by means of frequency modulation", JAES 21(7), 1973 [known];
  the DX7's 12-bit log-sine/exp tables and 14-bit envelope: reverse-engineered by Ken Shirriff, "Reverse-engineering the
  Yamaha DX7 synthesizer chip" (blog, 2021?) **[verify]**; Dexed/MSFA as open reference **[verify licence: Apache 2.0 for
  MSFA (Google)]**). As a reference we use a bit-exact reimplementation by the lab (not used at run time); runtime = the
  same algorithm in f32 with the chip's tables if a bit-exact result is cheap (it is: integer arithmetic is cheap and
  deterministic), else optimised equations. **[guess]**: FM is cheap enough to ship the bit-exact integer engine, so the
  "equations" step may just be the engine itself with an aliasing option and no fit needed; decide when the CPU numbers
  exist.

The Casio/FM instrument of Teclado LM has its own `Chain` type (`ElectronicChain`: tone generator -> envelope ->
output stage), with the same `Model`/`Preset` plumbing and the same panel conventions.

---

## 6. The lab (`lm-modeling-lab`)

### 6.1 FDTD solvers (our own, in Rust, lab only)

Refs: Bilbao 2009 (*Numerical Sound Synthesis*), Chaigne & Askenfelt 1994, Chabassier, Chaigne, Joly, "Modeling and
simulation of a grand piano", JASA 134(1) 2013 [verify]. All explicit schemes at a fixed (high) rate (e.g. 192-768
kHz) in `f64` for accuracy and stability (the lab is not the runtime; f64 there is a plain rule), energy-conserving where
possible (Bilbao's energy methods) so passivity can be checked.

1. `fdtd/string.rs`: stiff string with frequency-dependent loss, `u_tt = c^2 u_xx - k^2 u_xxxx - 2 b1 u_t + 2 b2 u_xxt`
   (Bilbao ch. 7); boundary conditions (clamped/simply supported, a frequency-dependent bridge admittance as
   a loaded impedance); two polarisations coupled at the bridge (the double decay) as an option; excitation by a
   hammer (contact law of 4.8) or a pluck (initial shape) or a bow (friction law of 4.9); collisions with a rigid
   barrier (frets / pickup / string-neck) via Bilbao's conservative collision (4.7).
2. `fdtd/membrane.rs` and `plate.rs`: Kirchhoff plate for soundboards and a membrane for drums
   (Bilbao ch. 11-12), clamped/free edges, stiffness varying by ribs (a piecewise-thickness plate), driven at points
   (the bridge) and read at points (radiation proxy).
3. `fdtd/tube.rs`: 1-D acoustic tube with a variable cross-section (Webster horn equation), reed/lip boundary
   (4.10). Later with winds.
4. `fdtd/beam.rs`: tine/reed cantilever (5.1).

Each solver has a convergence test (halving the grid spacing) and an energy test, and exposes `render(config) ->
Vec<f64>` plus pickup read-out functions (displacement at x, force at the bridge, spatial average over an
aperture for pickups).

### 6.2 Analysis

- `partials.rs`: peak picking in a high-resolution spectrum (zero-padded FFT, `lm_dsp::fft`), quadratic/parabolic
  interpolation of log magnitude, tracking over frames [McAulay & Quatieri, "Speech analysis/synthesis based on a
  sinusoidal representation", IEEE TASSP 34, 1986 (known)]; plus a model-based refinement fitting `f_n = n f0 sqrt(1 + B n^2)`
  by least squares -> `B`, `f0` per note.
- `t60.rs`: per-partial amplitude envelope in dB -> linear regression on the decay segment -> T60; or Schroeder
  backward integration for the body/IR [known: Schroeder 1965]. Needs to deal with beating (two polarisations):
  report both decay rates when a biexponential fits better (AIC).
- `inharm.rs`: B estimation across the range -> the `B(note)` curve consts.
- `body_ir.rs`: deconvolution of a recorded note by the modelled string+bridge (the transfer from "string velocity at the
  bridge" to the recording) -> the body response, regularised inverse (Tikhonov) in the frequency domain; or the
  "commuted" method of 4.11: recorded pluck divided by the string's own response; keeping the minimum-phase part and
  an excess-phase delay; then the modal extraction (Prony/ESPRIT/ "vector fitting" for the low modes; Gustavsen & Semlyen,
  "Rational approximation of frequency domain responses by vector fitting", IEEE TPWRD 14(3), 1999 [known]; Karjalainen et
  al. above).
- `transient.rs`: attack boundary detection, subtract the sustain model (sinusoids + decay), keep the residual
  (4.15).

### 6.3 The fit loop

```
  recording or FDTD render  --analyse-->  targets { f0, B, T60[n], partial amps[n] per velocity,
                                                    attack spectrum, body modes, pickup response }
           ^                                                        |
           |                                                        v
   runtime model (lm-modeling, run in the lab) <--params-- optimiser (classical stage, then gradient stage)
           |
           +--> render --> same analysis --> metrics --> loss
  output: Rust consts (generated/*_fit.rs) with the dataset id, the git hash of the lab and the final metrics in a header comment.
```

Stages (the user asked for both):

1. **Classical**: direct estimation from the analysis (B from the partials, T60 per partial -> loop filter design via 4.4,
   body modes from vector fitting) produces the initial parameter block: no optimisation, deterministic.
2. **Numerical optimisation**: Nelder-Mead and CMA-ES (derivative-free, handles the non-smooth cost of partial
   matching) over the remaining parameters (hammer `K`, `p`, felt hysteresis; pluck width/position; pickup `L/C/R`)
   against the physical + perceptual cost.
3. **Differentiable (DDSP) gradient fitting**: Engel, Hantrakul, Gu, Roberts, "DDSP: Differentiable digital signal
   processing", ICLR 2020 [known]; differentiable physical models: Hayes, Saitis, Fazekas, "Sinusoidal frequency
   estimation by gradient descent" ICASSP 2023 [verify]; Hayes et al., "A review of differentiable digital signal
   processing for music and speech synthesis", Frontiers in Signal Processing 2024 [verify]; Lee, Choi, Nam, "Differentiable
   modelling of nonlinear Karplus-Strong / DDSP-based string models" [verify]; multi-resolution STFT loss (Yamamoto et
   al. Parallel WaveGAN 2020 [known]). The fit uses the Rust port of the RUNTIME model's equations expressed over the
   ML crate's tensor type (so the model is written twice: once in plain f32 for runtime, once in tensor form in the lab;
   the lab checks the two agree on random parameters to within 1e-4 relative; this duplicated code is the price of
   gradients). Used for what is smooth enough: loop filter coefficients, body modal sets, pickup response,
   transient noise shaping; NOT for discrete things (articulation logic).

### 6.4 The proof: metrics and acceptance

Physical metrics (per note across a 3-5 note grid and 3 velocities):

| metric | definition | tolerance (target; **[guess]** to be tuned with the first model) |
|---|---|---|
| pitch | `f0` error in cents | <= 1.0 |
| inharmonicity `B` | `abs(log(B_model/B_ref))` | <= 15% (ratio) |
| T60 per partial | for partials 1..N (N=20 strings): relative error | <= 15% for partial 1-10, <= 30% above |
| partial amplitudes | dB error of partial n relative to partial 1, per velocity | <= 3 dB median, <= 6 dB max for n <= 10 |
| attack spectrum | first 30 ms spectrum in Bark bands | spectral distance below the threshold of the next table |

Perceptual metrics:

| metric | definition | notes |
|---|---|---|
| Bark-band spectral distance | `sqrt(mean_b (L_model(b) - L_ref(b))^2)` over 24 Bark bands, on short-time spectra (attack 0-30 ms, body 30-300 ms, tail) | threshold **[guess]** 3 dB (RMS) for the tail, 4 dB for the attack; tuned on FDTD-vs-FDTD sanity pairs |
| MFCC distance | mean Euclidean distance of 13 MFCC trajectories after DTW alignment | rises with ageing of strings, `strings` control must be monotone |
| loudness | EBU R128 / ITU-R BS.1770 integrated and short-term of the note | `lm_dsp::loudness` already exists [repo] -> same function; <= 1 LU difference at each velocity (relative loudness steps between velocities within 1 LU of the reference's steps) |

No blind-listening pages (round 3). Each proof run writes a report (`lab-prove` -> a markdown + CSV in a
git-ignored `target/lab/`; the CI keeps only pass/fail and the metrics table). The numeric thresholds are recorded as
constants in `lm-modeling/tests/proof_thresholds.rs`, so tightening them is a visible diff.

Against what:
- FDTD (the physics reference): same instrument parameters, the runtime model must match the FDTD within the numeric
  tolerances above (this validates the algorithm independent of the data licence);
- Recordings: `refs/datasets/` [repo: `IDMT-SMT-Bass` is present; the survey of datasets is in
  `docs/instrument-datasets.md`, another agent's work, not yet present: reference it, do not depend on it]. Licence table
  per dataset: reference-only vs redistributable excerpts (4.15). Note names/instruments must match the model
  ("inspired by": metrics per family, not per exact instrument).

### 6.5 ML crate: burn vs candle (recommendation)

**Decision (2026-12-10 spike):** the gradient stage uses our own reverse-mode tape in `lm-modeling-lab::fit::tape` (with Nelder–Mead before it). On the same differentiable string fit, burn 0.22 (ndarray) matched it in accuracy and was about 5x faster, but cost 168 crates, +640 MB of build output and over 2 minutes of cold build; the tape adds no dependency. Revisit burn only if the models outgrow the tape (convolutions, large nets, GPU). The text below is the original analysis.

| | burn (tracel-ai) | candle (Hugging Face) |
|---|---|---|
| autodiff | built in `Autodiff<B>` backend, tape-based, any backend | built in (`Var`, backward); op coverage smaller, designed for inference first |
| training tooling | optimisers (Adam, SGD...), learners, schedulers | basic optimisers (`candle-nn`: SGD, AdamW) |
| backends | ndarray (CPU, pure Rust), wgpu, tch, candle, CUDA (via candle) | CPU (gemm/MKL/Accelerate), CUDA, Metal |
| Linux CPU/ThinkPad, macOS | ndarray pure Rust works on both; wgpu OK | CPU fine; Accelerate on macOS; CUDA/Metal feature flags |
| FFT/complex support | no first-class FFT; STFT must be written as matmul with DFT matrices (fine: a few thousand points) | no first-class FFT either; same trick |
| dependency weight | large, many crates, slower compile | smaller |
| recurrent loops (IIR/waveguide in time) | per-sample loops create very long autodiff graphs in both; the fix is chunked/"frequency-sampling" differentiable filters (DDSP style: FIR/IIR in the frequency domain) | same |
| licence | MIT/Apache | Apache/MIT |

**Recommendation: burn with the `ndarray` backend (and `Autodiff`)**, **[guess, based on knowledge to mid-2025 + a
prior; verify with a 1-day spike before committing]**: the reasons are the first-class reverse-mode autodiff over
arbitrary ops and the maturity of the training utilities; the CPU ndarray backend is enough for our small models (hundreds
of parameters, 1-2 s of audio, offline). Candle is lighter but its autodiff op coverage for scans and custom ops is the
risk. Fallback if burn's compile cost or an op gap blocks: a hand-written forward-mode/reverse-mode for our own small
differentiable model (parameters in the tens, simple graph): `lm-modeling-lab::autodiff` with a ~500-line tape. Note
this is a legitimate option because our models are small, and removes the heavy dependency entirely; decide at the end
of the spike. The lab crate is excluded from `default-members` so a normal `cargo build` is unaffected.

---

## 7. GUI

### 7.1 The model picker and the instrument panel

Panels live in `crates/lm-gui-plugins/src/panels/modeling/<plugin>.rs` (one file per LM instrument) and use the
panel/face system [repo: `PanelSpec`, `Control`, `SurfaceCx`; `rackkit` exposes `plate`, `window`, `text`, `knob`,
`switch`, `slider`, `led`, `lcd_text`, `seg7`; `docs/rack-faces.md` is for rack effects, not for instruments, but the
drawing kit and its rules apply]. The instrument window shows:

1. top: **model cards**: a horizontally scrollable strip, a card per model: a realistic vector drawing (7.2),
   maker + model + year in small caps, one line of blurb ("inspired by"), and a data-quality dot. The selected card is
   enlarged. Variations are chips under the selected card.
2. center: the **model's drawing large** (the same vector drawing at panel size) with the few controls placed ON it
   where physically meaningful (the tone knob on the bass body, the pickup selector at the pickups: `kit::knob` /
   `switch` at positions given by the drawing), as the user prefers real-looking controls over a parameter list.
   The `strings` (new<->old) and `pickup`/`microphone` controls are always visible as a labelled pair of large
   knobs/segmented switches beside the drawing.
3. bottom: **articulation display**: a strip of the articulation names, the active one lit (live data: needs a
   `DisplaySpec` frame published by the processor [repo: `Descriptor.display: Option<DisplaySpec>`, `fn display`]),
   keyswitch notes and the CC shown; a small keyboard/fretboard widget showing the (string, fret) the router chose
   for the last notes (live; a very good debugging aid too).
4. output: mic setup picker (acoustic models) with a small plan view (instrument seen from above, mics with their
   names and aims), distance control.

Loading rule (user: anything that may exceed 200 ms is off the main thread with an explicit loading state, never a
half-loaded state): model switch builds the chain off-thread (the body IR, the transient arrays): the card shows a
progress state, the old model keeps sounding until the new one is ready, then crossfades.

### 7.2 The realistic vector drawing per model

Each model has `draw_model(c: &mut Canvas, size, state)` in the panel file (no raster assets; rule: drawn by the
program). Subjects: a Precision bass body+neck+headstock; a Steinway D from above and side with the lid open; a
Rhodes Mark I; a Clavinet; a Martin D-28; a Stratocaster, etc. The existing rack kit has what a rack unit needs
(`plate` with `Finish::{Brushed, Anodized, Enamel, Hammertone, Wrinkle, Tolex, WoodCheeks, DiamondPlate}`, `round_rect`,
`gradient_rect`, `shadow`, `screw`, `led`, `knob`, `jewel`, `rule`, `scale`) but no organic shapes or wood. Proposed
additions to a NEW file `rackkit_instruments.rs` (kept apart from `rackkit.rs`; assign to a single agent, section 8):

- **paths**: `bezier_path(c, &[Seg], fill, stroke)` and `fill_path`/`stroke_path` with antialiasing and a clipping
  region (`clip_path`) so a body outline clips wood grain (needed for guitar/bass/piano bodies);
- **wood**: `wood(c, path, Wood { species: Alder|Ash|Maple|Rosewood|Ebony|Mahogany|Spruce|Walnut, tone, grain_scale, seed })`:
  procedural grain (noise-warped parallel lines + ring figure + medullary flecks), `kit::noise(n)` exists [repo] as a seed;
  plus `sunburst(c, path, colors)` radial gradient finishes;
- **lacquer/gloss**: `lacquer(c, path, color, gloss)` adding a specular highlight band + subtle environment
  reflection (a gradient sweep along the longest axis), `satin(...)`; `black_piano_gloss` for piano cases; `nitro_checking`
  hairline cracks for "old" variations;
- **keys**: `key_row(c, rect, n_keys, KeyKind::{Ivory, Ebony, Plastic, Waterfall}, pressed: &[bool])` with the white/black
  geometry, key gaps, bevels, the wood grain of ebony/ivory (fine grain), pressed-key depth; used by the piano and by
  Teclado LM, and live to show which keys sound;
- **strings**: `string_set(c, from, to, gauge_mm, material: Roundwound|Flatwound|Nylon|Plain|Piano, tension_shade, vibrating: Option<amp>)`
  - wound strings drawn with a helical highlight pattern, plain strings with a single specular; animated vibration envelope
  from the live frame (a slight blur offset), for the panel to feel alive;
- **chrome and hardware**: `chrome(c, path)` (a vertical multi-stop gradient with sharp reflection bands), `tuner(c, x, y, kind)`,
  `bridge_assembly(kind: Fender|TuneOMatic|Floyd|Acoustic|Piano)`, `knob_vintage(c, ...)` (amp knobs with skirt/ridges: some
  exist in `rackkit`'s `draw_knob`, reuse), `pot_plate`, `jack_plate`, `switch_toggle`, `pickup_cover(kind: Single|Humbucker|P|Jazz|Stingray)`
  with pole pieces, `screw` (exists);
- **pickguards, plates, inlays**: `pickguard(c, path, kind: TortoiseShell|WhitePearloid|BlackPlastic|Aged3Ply)` (laminated
  layers with edge bevel), `inlay(c, pos, kind: Dot|Block|Trapezoid|Pearl)` with an iridescent gradient, `fret_wire`,
  `binding`, `nut`, `logo_text` with the imaginary-brand rule (see below);
- **aging**: `wear(c, path, amount, seed)` (edge dulling, fingerprints on the lacquer, rust specks on pole pieces), used when the
  `strings` control or a variation says "old": the picture changes with the control (a drawing that responds to the
  state is already the rack kit's convention: "um desenho que muda com o knob");
- **misc**: `shadow_path` (soft drop shadow from a path), `vignette`, `rounded_poly`, `ellipse`, `arc`, `strap_button`;
  checks: a `kit::check`-style test for each drawing (no overflow, no text below 3.5 px) [repo: `check` and `save_pictures` in rackkit].

Branding rule: the rack faces forbid real manufacturers' names and logos (docs/rack-faces.md rule 2); the instruments' models
use REAL model names by the user's decision (round 9). The drawing does NOT reproduce a manufacturer's logo or exact
trademarked headstock/body outline artwork; names appear as text on the card/panel ("Fender Precision" etc., per the
decision) and the drawing is a faithful-in-spirit body shape. Whether the bare names are acceptable for a distributed
product is a legal matter I flag as Q2.

Rendering cost: drawings are drawn once into a cached raster at the panel scale and redrawn only when the model or the
"age" or a live element (pressed keys, string vibration) changes: no per-frame full redraw.

### 7.3 Explorer placement

`docs/plugin-categories.md` [repo]: the instrument explorer has 5 categories + MIDI effects; "Physical models /
Strings and mallets" holds `mallets` and `vibed` today. Proposal: the category "Physical models" is subdivided BY
FAMILY, matching the user's round 5 decision (Basses / Pianos / Strings / Winds / Percussion), and the five LM
instruments are leaves there:

```
Physical models
  Basses          Baixo LM
  Pianos          Piano LM, Teclado LM
  Strings         Violao LM, Guitarra LM, (Vibed)
  Winds           (empty until the winds wave)
  Percussion      (Mallets; empty otherwise)
```

with one card per MODEL below each instrument when the explorer shows models as their own entries ("Baixo LM - Fender
Precision" opens Baixo LM with that model selected, the model key in the state): the explorer needs a "preset
entries" concept for instruments; the user asked for "a card per model" in the explorer (round 5). **[guess]**: this
needs an explorer feature (an instrument may publish `fn entries() -> &[Entry{key, name, thumbnail_fn}]`); it is
the same mechanism the Sampler could use for AVL kits. Q5 below. The categories doc's counts need an update when this lands
(it is a design document, not changed here). `mallets` and `vibed` stay where they are; Mallets moves to Percussion
only if the user agrees (it is its own plugin today with own state).

---

## 8. The work plan

Conventions: each phase ends with a commit per verified step (the repo's practice); Sonnet agents only [user rule];
I (the coordinating agent) review every measurement and every drawing. Quick check per commit, full validation once
a day. Agents own FILES, not "features": no two agents write the same file; shared files (the traits) are owned by the
framework agent and changed only through a written request.

### Phase 0: this document, plus reading the datasets research when it lands.

### Phase 1: framework core, lab and lm-microfones (parallel agents)

| agent | owns | deliverable | acceptance |
|---|---|---|---|
| A1 core | `lm-modeling/src/{lib,rate,numeric,stage,chain,element,control/*}.rs` + `lm-plugin` `ElementInstrument` (a small PR-sized addition, reviewed by me) | stage traits, chain, element bank, NoteRouter, Fretting v0, articulation map, pedals, MPE forwarding, numeric helpers; a dummy test model (single string, sine exciter) wired as a plugin `modeling-test` that passes the generated plugin tests | `cargo test -p lm-modeling -p lm-plugin`; allocation-free test; sample-rate test; the `Pressure`/`Timbre` reach the element in a test |
| A2 resonators | `lm-modeling/src/resonate/{waveguide,eks,dispersion,loss,modal}.rs` | 4.1-4.5 with f32 numeric tests against an f64 reference | pitch < 0.5 cent, B within 5%, T60 within 10%, denormal-free, 3 sample rates |
| A3 presets | `lm-modeling/src/preset/*` and the `preset!` macro | 3.2, resolution, depth tests, golden-render harness | all presets resolve; no unset root fields; frozen-defaults test for a skeleton plugin state |
| A4 lab FDTD | `lm-modeling-lab/src/fdtd/*` | string FDTD (stiffness, loss, hammer/pluck, collision), convergence + energy tests | convergence order 2; energy non-increasing; first 20 partials match the analytic stiff-string formula within 0.1 cent |
| A5 lab analysis | `lm-modeling-lab/src/{analysis,metrics}/*` | partials, T60, B, metrics (physical + perceptual) | on synthetic signals with known parameters, errors < 1% / 1 cent; Bark/MFCC against a published test vector **[verify]** |
| A6 mic engine | `lm-microfones/*` | engine per `microphone-simulation.md` section 5, 4-6 classic mic parameter sets (U47, U67, U87, SM57, R44, KM84 as the first set), proximity closed-form tests, Surrey-dataset loader in the lab (A5's, via an interface) | closed-form proximity; pattern table behaviour; polarity; per-mic CPU measured |
| A7 DDSP spike | `lm-modeling-lab/src/fit/ddsp_spike.rs` | the burn-vs-candle-vs-own-tape decision with a fit of a loop filter on a synthetic target | decision recorded as a short note appended to this document by me |
| A8 kit | `lm-gui-plugins/src/rackkit_instruments.rs` (7.2) + a gallery binary in `lm-rack-face-dev` | paths, wood, lacquer, keys, strings, chrome, pickguard, inlay, wear; a gallery that renders every item | `check`-style tests; I review the pictures |

Integration after phase 1: a dummy bass (single Precision-like string, no pickup yet) runs inside the host; the lab
can render the same model offline and prove it against the FDTD string.

### Phase 2: Baixo LM, Precision first, until good

Agents (sequential dependence, parallel where files differ): B1 exciters finger/pick (+ palm mute) and fretting
(`excite/pluck,finger,pick`, `control/fretting`), B2 magnetic pickup (`pickup/magnetic`) and the Precision split-coil preset
(`preset/components/pickups.rs`), B3 string set + neck/body physics + the Precision model (`preset/models/bass.rs`), B4 lab fit to
IDMT-SMT-Bass + FDTD, transient extraction, B5 the Baixo LM plugin crate parts (descriptor, schema, frozen defaults) and panel
(`panels/modeling/baixo.rs` with the Precision drawing). Order by the user's plan: fingerstyle until it passes; then pick and palm mute;
then slap (collisions), then upright (bowed/pizzicato, acoustic stage with body and 1-2 mics), then fretless/bow.
Acceptance for "Precision good": all physical and perceptual metrics inside tolerance vs FDTD and vs the dataset's
comparable basses for the whole range of E1-G3 at three velocities and two articulations; CPU < 8% of a core at 48 kHz
for 4 simultaneous strings on the ThinkPad (measured later in phase 6, estimated earlier); sample-rate invariance;
the `strings` control monotone in brightness and T60; golden render. I review the plots and listen-free numbers.
The Jazz, StingRay, then Siodoni 2-string, guitarron, upright follow as presets/chains in the same phase's later steps.

### Phase 3: Piano, Teclado, Violao, Guitarra in waves

- Wave 1 (parallel, 2 agents each family): Piano LM (hammer felt, stiff strings with multi-string detune, soundboard modal body,
  dampers + pedals + sympathetic coupling (2.4), acoustic stage with mics, Steinway D first), and Violao LM (EKS/waveguide + commuted body,
  piezo/mic, Martin D-28 first), because both need the acoustic stage.
- Wave 2: Teclado LM (Rhodes, Wurlitzer, Clavinet, CP-80 physical; then Casiotone/FM electronic chain), Guitarra LM (Strat/Tele,
  Les Paul, ES-335, then Jazzmaster, JEM, Danelectro; reuses the Baixo pickup stage).
- Per model acceptance: the same metric suite, with FDTD where it applies and the dataset where one exists; model-specific
  tests listed in Section 4.

### Phase 4: global room (after the instruments)

Per `openal-room-study.md`: image-source early reflections per instrument/mic through `lm-microfones` arrivals, one shared FDN
tail, named rooms as authored shoeboxes, mics reading the room; an engine service in the render path. Agents: room core,
named rooms and GUI, instrument integration (switching the acoustic stage to the `RoomFeeds` mode). Acceptance: A/B of Direct vs Room
for a mic is level-matched and differs by the expected early-reflection structure; CPU budget; no allocation.

### Phase 5: performance on the ThinkPad (last)

Benchmarks on `ssh thinkpad.gurideallstar.com.br` of only the new program (user's rule): per-model CPU at 48 kHz with
the worst-case polyphony (piano with pedal down), economy-option settings, denormal profile, NaN scan, xrun tests with ALSA
(Linux/ALSA first); optimisations (SIMD via `core::simd`-free portable chunks since `unsafe` is forbidden; use `std::simd` if stable in the pinned
toolchain **[verify]**, otherwise autovectorisable layouts: structure-of-arrays for modal banks). Acceptance: <= 25% of a core per
instance in the quality setting for every model, economy option lower and listed, no xruns at 128-frame buffers during a stress
phrase.

### Cross-cutting rules for agents

- Each agent's brief links this document and names its files; reading the relevant section of this file is mandatory.
- Tests are part of the deliverable. A constant without a test or a citation is rejected. `[guess]` constants are marked in code
  comments with the same tag, so they can be found.
- Generated files (`*_fit.rs`) only through the lab's commands with `LM_FIT=1` (repo convention); nobody edits them.
- Agents do not touch `lm-plugin`, `lm-state`, `lm-dsp` except through requests to the owner (A1 for lm-plugin; the dsp owner
  for lm-dsp additions such as a Thiran allpass if `lm-dsp` lacks one; I did not find a fractional-delay interpolator
  in the module list of `lm-dsp`, only `delay.rs`/`filters.rs`/`rbj.rs`, so A2 may add `lm-dsp/src/fractional_delay.rs`
  as a new file, which is the exception).
- The shared worktree rule: commit own files by path; no pushes.

---

## 9. Open questions for the user (few, with recommendations)

1. **Element instrument wrapper in `lm-plugin`.** Physical elements do not fit the voice-pool `Synth`/`Instrument<S>`. I recommend a
   sibling `ElementInstrument<M: ElementSynth>` that reuses the note machinery and forwards Pressure/Timbre (today ignored for built-in
   instruments). It changes a shared crate; OK? (Recommendation: yes, owned by the framework agent, reviewed by me.)
2. **Real names, drawings and logos.** Rack faces ban real brand names; the instruments use real model names by your decision. I propose:
   names as text only, shapes in spirit, no logos or exact trademark artwork, and a "inspired by" line on each card. Do you want that, or
   fictional house names with the real name only in the blurb? (Recommendation: as proposed.)
3. **burn vs candle vs own tape.** I recommend burn (ndarray backend), after a one-day spike (A7) that may instead pick a ~500-line own reverse-mode tape
   given our tiny models. OK to let the spike decide?
4. **Port metadata for grouped mic channels.** The Sampler's `Port` has a name and channel count only. Grouped desk channels ("Piano - Hammers / Pair / Room",
   with a group master) need a group name per port from the plugin. OK to extend `Port` with an optional group?
5. **Explorer: one card per MODEL.** Needs an explorer feature where an instrument publishes entries (model key + thumbnail). Recommendation: do it, and let the Sampler's
   AVL kits use it too. The alternative is just five instrument entries and the model picker inside. OK?
6. **Casiotone 403 architecture.** I do not know the chip's architecture for certain (**[verify]**). Could you point to the service manual or a technical source you trust? Until
   then the plan is "reconstruct from recordings", which is weaker than a chip emulation. (Recommendation: also check whether a legal public schematic exists.)
7. **Mallets and Vibed.** Keep them where they are, or fold Mallets into "Physical models / Percussion" and Vibed into "Strings"? (Recommendation: leave as they are; they are legacy ports with A/B parity.)
8. **Golden-render regression.** A model's sound changing should be deliberate. I propose a per-model golden hash + spectral tolerance re-blessed with an env var, and a
   `revision` number in the preset. OK, or do you prefer improvements to flow silently into old projects without a check? (Recommendation: golden test, silent flow in the program.)

No further questions block the framework phase.
