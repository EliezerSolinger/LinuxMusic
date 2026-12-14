# Baixo LM: amp-to-player acoustic feedback, and the Baixo LM plugin as a product

Status: research and design study, 2026-12-14. No code changed. Companion to `docs/lm-modeling-architecture.md`
(referred to as "the architecture doc"), `docs/baixo-lm-precision.md` and `docs/baixo-lm-reference-measurements.md`.

Tags: **[known]** textbook or standard; **[repo]** read in this repository; **[src]** a web source cited inline;
**[measured]** a number from a run in this study; **[guess]** engineering judgement to validate by measurement;
**(unverified)** a fact taken only from the user's memory notes or from a search summary without the page being read.

---

## 0. Summary

- Feedback from the amp into the bass is physically a loop with a delay of roughly 2.9 ms per metre of air. The loop
  locks onto string partials. Basses feed back less than guitars, mostly because of lower fundamentals and heavier
  strings [guess, section A.2].
- The engine cannot route a track's output back into the same track's instrument. Its graph rejects any edge that
  closes a cycle, even a delayed one [repo: `crates/lm-render/src/program.rs`, the `from == to` check and the
  topological sort that returns `render.program.cycle`]. A feedback path needs a small engine change: a "lagged feed"
  that reads the previous block. It is one block of latency (256 frames at 48 kHz = 5.3 ms, about 1.8 m of air).
- Keep the loop gain bounded by construction: a linear loop gain `g < 1` at every frequency, with a soft limiter in the
  injection path. Default off. The subtle range keeps sustain gain at or below about +3 dB at the locked partial.
- The Baixo LM product: one native instrument with model cards (Precision first), a handful of general controls,
  articulations by keyswitch and CC, MPE, a string/fret policy, JSON-only state, golden renders per model.
- Measured on this Mac today: the provisional Precision voice (`bass_precision_v0`) renders at roughly 3 to 8 % of one
  core per sounding line, an average of about 8 % over the audition set [measured, caveats in B.4]. That is far below
  the architecture doc's 25 % per instance budget.

---

## A. Topic A: amp-to-player acoustic feedback

### A.1 Physics of the loop

The loop, for an electric bass on a stage:

```
string motion -> body and pickup (magnetic, fixed) -> amplifier -> speaker cone -> air (delay, 1/r)
     ^                                                                                    |
     +------------- string force from the air pressure at the string (and body vibration) <+
```

- **Delay.** Sound travels at about 343 m/s at 20 °C, which is about 2.9 ms per metre [src: Wikipedia, "Speed of
  sound", https://en.wikipedia.org/wiki/Speed_of_sound, summarised from search; the 1 km in 2.91 s figure]. A speaker
  2 m in front of the player is about 5.8 ms of air, before the amplifier's own latency.
- **Loop gain and phase.** Write the loop as `G(f) = H_amp(f) · H_speaker-air(f, d) · K(f) · H_string(f)`, where `K`
  is the coupling from air pressure to string force and `H_string` the string's response at its pickup or bridge.
  The feedback howl appears where `|G(f)| >= 1` at a frequency where the loop phase is a multiple of `2π`. The
  textbook statement, from Smith's section on amplifier feedback: "If the loop gain, controllable via the Amplifier
  Feedback Gain, is greater than 1 at any frequency, a sustained 'feedback howl' will be produced" [src:
  https://ccrma.stanford.edu/~jos/pasp/Amplifier_Feedback.html]. The same page says the amplified guitar waveform "couple[s]
  back to the strings with some gain and delay" [src: same page].
- **Why it locks onto a harmonic.** The string is a narrow resonator. The loop's phase rotates by `2π f τ` with the
  total loop delay `τ`. Feedback locks where the loop phase adds to the string's phase to a multiple of `2π`, which
  happens near a string partial. A guitar-tablature patent states that guitar feedback differs from microphone
  feedback because the strings lock the feedback to the string's resonant frequency or one of its harmonics [src: US
  patent 10,056,061, "Guitar feedback emulation", https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/10056061].
- **Why it needs a nonlinearity.** A linear loop with `|G| > 1` grows without bound. Real feedback is bounded by the
  amplifier's saturation. A Softube patent on simulating acoustic feedback says textbook linear feedback models are
  unstable and need a nonlinear amplifier model to self-oscillate and stop [src: US 7,572,972,
  https://patents.google.com/patent/US7572972]. Our design uses a limiter for the same reason (A.4).

### A.2 Why basses feed back less than guitars [guess, to be measured]

No source read in this study compares bass and guitar feedback directly. The reasons below are engineering judgement:

1. **Low fundamentals.** The E1 open string is 41.2 Hz. A small speaker and a closed cabinet radiate poorly there, so
   the air pressure at the string is small for the same level (the amp's own bass response matters too).
2. **Heavy strings, narrow resonances.** A bass string has high mass per length and a narrow peak. The same air
   pressure moves it less, and its high Q gives less loop gain at any single frequency, so the loop must clear a
   higher threshold.
3. **Locking needs a short loop in periods.** At a 2 m distance the loop is 5.8 ms plus the amp's latency. That spans
   several periods of a guitar's low string but barely one of a bass's fundamental, so the lock frequencies are
   spread out and less well defined.
4. **Usage.** Bass amplifiers are normally run at lower distortion than guitar amplifiers, and feedback is usually
   avoided by moving away from the speaker.

Test idea: compute `|G(f)|` for a bass and a guitar string model with the same air path and compare the peaks. This is a
check of the model, not a claim.

### A.3 Published work and what it gives us

| Work | What it gives | Status in this study |
|---|---|---|
| Jaffe and Smith 1983, Extended Karplus-Strong | the base string model we already use [src via https://ccrma.stanford.edu/realsimple/faust_strings/Extended_Karplus_Strong_Algorithm.html] | cited as known |
| Sullivan 1990, "Extending the Karplus-Strong algorithm to synthesize electric guitar timbres with distortion and feedback" | the distortion and amplifier-feedback extension; the feedback section is described as able to synthesise "howling" overdriven guitars [src: https://ccrma.stanford.edu/realsimple/faust_strings/Distortion_Amplifier_Feedback.html] | **the paper itself was not retrieved**; title and details (unverified) |
| Smith, *Physical Audio Signal Processing*, amplifier feedback section | loop gain rule (`> 1` howls), a feedback delay and gain, and the pre- and post-distortion filters commercial devices use [src: https://ccrma.stanford.edu/~jos/pasp/Amplifier_Feedback.html] | read |
| Softube, US 7,572,972 (2007) | an amp model, a room model and a string model in a chain; a volume control standing in for distance; the string as a band-pass that passes one or more harmonics [src: https://patents.google.com/patent/US7572972] | read in summary |
| US 10,056,061, guitar feedback emulation | the string locks feedback to its resonance or a harmonic [src above] | read in summary |
| Välimäki, Pakarinen, Erkut, Karjalainen (2006) survey | the general discrete-time physical modelling background [src: https://www.ece.uvic.ca/~bctill/papers/numacoust/V%c3%a4lim%c3%a4ki_etal_2006.pdf] | the summary was read; the PDF was not |
| Pakarinen and Yeh, review of digital guitar amplifier modelling | the amplifier's overdriven nonlinearity [src: https://www.effectrode.com/wp-content/uploads/2018/08/a_review_of_digital_techniques_for_modeling_guitar_amplifiers.pdf] | the authors are from a search summary (unverified) |

Searches found no peer-reviewed study of bass feedback. The next step for the literature is to find Sullivan 1990 itself
(an AES or ICMC proceedings entry is the likely venue, unverified) and any paper on the acoustic path. Only the summaries
above were used.

### A.4 Design for our engine

#### A.4.1 Can a track's output reach its own instrument? No.

The engine rejects a feed whose source and destination are the same node (`render.program.cycle`) and any cycle in
the topological sort [repo: `crates/lm-render/src/program.rs`, the check near the feed validation, and the sort near the
`done != n` test]. The check runs on all edges, including the ones with a delay line. Delay lines (PDC, the `delay`
field of `Feed`) add latency to a path but do not break the cycle rule.

Sidechains are supported for effects: effects declare a stereo `Port::new("sidechain", 2)` in `sidechains`
[repo: `crates/lm-plugins-effects/src/effect.rs`, `sidechain_ports`]. Instruments declare none: `ports_of` in
`crates/lm-plugins-modeling/src/lib.rs` always sets `sidechains: Vec::new()`, and `ElementInstrument` has no sidechain
input. So the instrument needs a new input port as well as the engine change.

**Options for the loop:**

| Option | What it is | Cost | Verdict |
|---|---|---|---|
| A. Lagged feed | a new feed kind, `lagged`, that is excluded from the topological sort and copies the source's previous block into the destination's sidechain at block start | a small change in `lm-render` (`program.rs` and the renderer's buffer handling); shared crate, so a cross-owner change | **recommended** |
| B. Feedback bus node | a separate node that reads the track output and writes the instrument | still a cycle in the graph | rejected |
| C. Model the amp inside the instrument | the instrument has its own speaker and air model and feeds itself | no engine change; but not the real amp on the track, and it does not follow the user's amp | fallback if A is refused |

Under option A the loop lag is `τ = block + air delay`. The block is `max_block` (256 frames in the session at 48 kHz,
`crates/lm-session/src/session.rs`). One block is 5.3 ms, which is 1.8 m of air. So:

- The shortest path the engine can represent with a 256-frame block is about 1.8 m. A 1 m stage distance can only be
  represented as 1.8 m, or with a 128-frame block (0.9 m). Note this to the user as a design fact.
- The fixed block lag is the physical distance floor. The air delay above that floor is a fractional delay line
  inside the instrument, so `τ` can be any value from one block up. This is what "map the latency to the physical
  distance" means: the block is the floor, the rest is the stage distance.
- The lock frequencies are at multiples of `1/τ` (in phase, as a first approximation), so a longer `τ` gives denser
  lock points. The distance control therefore changes the timbre of the bloom as well as its level.

#### A.4.2 The injection

Coupling is already a sum of bridge forces, with a fraction returned to each element (architecture doc section 2.4).
The feedback is one more input to that sum:

```
p_stage(t)  = proximity_gain · x_amp(t − τ)          (x_amp: the lagged post-amp signal of the track)
p_filt(t)   = HP_30Hz → LP_(stage high cut) (air and speaker highs) → soft limiter (ceiling L)
F_i(t)      = k_i · p_filt(t)                          (k_i: element i's coupling, from its position and the string's
                                                        area per unit tension; zero for elements not sounding)
```

- `proximity_gain` is the stage volume and distance together: `1/r` (6 dB per doubling of distance) with a near-field
  floor at 0.3 m, both [known].
- `k_i` comes from the string model: a force on the string from air pressure is pressure times the string's
  projected area, scaled by the string's modal weight at the element. [guess] for the constants, to be fitted against
  a measured case.
- The limiter is a soft-knee clip (`tanh`-like) on `p_filt` with a fixed ceiling. It is the nonlinearity that bounds
  the loop (section A.5).

#### A.4.3 Keeping it gentle: the bounded loop gain

With a fraction `g` of the loss-compensating force returned at a partial (a linear, locked loop), the steady-state
gain and the decay time constant of that partial change by `1/(1 − g)` [known, linear feedback]. The effect in dB:

| g | change in sustain (dB) | use |
|---|---|---|
| 0.10 | +0.9 | barely audible; the default in the subtle range |
| 0.20 | +1.9 | the top of the subtle range |
| 0.30 | +3.1 | the "more feedback" end of the subtle range |
| 0.50 | +6.0 | harmonic bloom starts; only in the optional feedback mode |
| 0.80 | +14.0 | feedback mode only |
| 0.90 | +20.0 | feedback mode with the limiter clamping |

Rules:

1. **Linear loop gain stays below 1 in every mode except the feedback mode.** `g_max` is a constant, checked at build by
   computing `|G(f)|` on a grid (the closed-form linear part of the loop) and refusing a configuration above `g_max`.
2. **Subtle range: `g_max = 0.3`** (+3.1 dB). This is the default range of the control and the range the user asked for.
3. **Feedback mode (optional, default off): `g_max` up to 0.9**, but the limiter's ceiling `L` clamps the signal the
   string sees, so the amplitude is bounded even when the linear loop would be unstable at a local frequency.
4. **The limiter has a release.** After clamping, the loop recovers in a few hundred milliseconds, so the sustain
   returns to normal when the player stops, not stuck at the ceiling.
5. **Non-finite samples are zero** in the injection, the same rule the Bode shifter uses for its feedback [repo:
   `crates/lm-plugins-effects/src/bode_shifter.rs`, the module notes].

#### A.4.4 Controls

| control | default | range | effect |
|---|---|---|---|
| `stageFeedback` (on/off) | off | Bool | off means the injection is zero and the sound is bit-identical to today |
| `feedbackAmount` | 0.0 | 0 to 1 | maps to `g_max` (0 to 0.3 in the subtle range; 0.3 to 0.9 in the feedback mode) |
| `stageDistance` (proximity) | 1.5 m | 0.5 to 4 m | sets `τ` and `1/r`; a longer distance is more delay and less level |
| `feedbackMode` | subtle | enum: subtle, feedback | the second mode is a separate switch, off by default |

The stage volume is the amp's level into the air. The track's post-amp output already carries the amp level, so the
volume control only sets `proximity_gain`. It does not change the amp.

Note: the user's direction is that the feedback should enter gently. A default of 0 and a subtle range with
`g_max = 0.3` meet that. The feedback mode is a separate choice, not a bigger slider.

#### A.4.5 Filtering and the partial choice

- The string sees the air through the same high-pass and low-pass as the real air path. The high-pass at 30 Hz stops
  DC and sub-bass drift; the low-pass is the speaker's high cut [guess, to fit].
- A band-pass around one partial of a sounding string gives the "one harmonic locks" behaviour in the Softube patent
  [src]. It is an option, not the default.

### A.5 Tests (acceptance)

Each test is an automated check in `crates/lm-plugins-modeling` once the feature exists. Nothing here runs today.

1. **No runaway.** Feedback mode at `feedbackAmount = 1` and `stageDistance` at the minimum. Play a sustained note for
   60 s. Assert: all samples finite, peak below the limiter ceiling plus 1 dB, and the RMS over the last 10 s within 1 dB
   of the RMS over the 10 s before it (no growth trend).
2. **Linear loop bound.** At build, `max_f |G(f)| <= g_max` for every `feedbackAmount` in the subtle mode. A unit test
   refuses a constant that breaks the bound.
3. **Subtle sustain.** Subtle mode at `feedbackAmount = 1`. Measure the decay of a plucked open E1 over the first 2 s
   against the feedback-off render. Assert: the sustain gain at the locked partial increases by at most 3.2 dB (the
   0.3 bound, with a small margin).
4. **Off is identical.** `stageFeedback = off` renders bit-identical to the current golden renders (no change to any
   existing golden file).
5. **Latency.** An impulse into the injection arrives at `τ = block + air delay` within one sample (the test checks the
   block floor and the fractional part).
6. **Harmonic bloom only at high settings.** In subtle mode with `feedbackAmount <= 0.5`, the energy added above 3 kHz
   stays below -30 dB relative to the fundamental. Only the feedback mode may exceed it.
7. **Distance changes lock spacing.** Two distances give different lock frequencies by the `1/τ` rule (within a few cents).

### A.6 Cost

One delay line, one 30 Hz high-pass, one low-pass, a `tanh` per sample, and one add per sounding element. [guess] well
under 0.5 % of a core for one instrument; to be measured with the same method as in section B.4.

---

## B. Topic B: Baixo LM as a product

### B.1 What exists today [repo]

- `crates/lm-plugins-modeling/src/lib.rs` is the `modeling-test` shell: a hidden instrument with two test models. It
  already declares the general parameters `strings` (0 to 1, default 0.25), `pickup` (0.5), `tone` (1.0), `distance`
  (0.3), `noise` (0.5), and `level` (-24 to 12 dB). It has the fields `model` (a choice of permanent text keys),
  `articulationCc` (32) and `keyswitchBase` (24).
- `crates/lm-plugins-modeling/examples/bass_precision_v0.rs` is the provisional Precision voice, built directly from
  `lm-modeling` stages: a pluck, pick, slap or palm-muted exciter, a waveguide string with measured inharmonicity and
  partial decays, the Precision split-coil pickup and its wiring, and an output at 1 V = 0 dBFS. It is a listening
  tool, not the plugin.
- `crates/lm-plugin/src/element_instrument.rs` is the wrapper: it owns one `ElementSynth` (the whole coupled
  instrument), forwards notes, expressions, CCs and pedals, and drops notes beyond `MAX_LIVE`.
- `crates/lm-plugins-modeling/src/synth.rs` is `ModelSynth<M>`: it turns any `lm_modeling::Model` into an
  `ElementSynth`. It owns the chain, the router, the articulation selector, the pedals, the note table and the MPE
  table, and it builds the chain with `M::build_tuned` off the audio thread.
- The architecture doc, sections 3.4 and 3.5, lists the general controls and the stored state. Section 7 lists the
  faces. Section 8 lists the phases; Phase 2 is "Baixo LM, Precision first, until good".

### B.2 The product in one page

**Instrument: Baixo LM.** One native instrument, with the model chosen on cards inside it [repo: architecture doc 7.1].

**Models** (stable keys; a new model is an appended key):

| order | key | model | state |
|---|---|---|---|
| 1 | `precision-1960` | Fender Precision (inspired by; the drawing is in spirit, not a logo) | first, in progress |
| 2 | `precision-1960-flat` | same body, flatwound strings and a damping preset | later |
| 3 | `jazz-1964` | Jazz Bass, two single coils | later |
| 4 | `stingray-1976` | a Stingray-class active bass | later |
| 5 | `upright` | upright bass, bowed and plucked | later |
| 6 | `guitarron` | guitarrón (Mexican bass) | later |
| 7 | `siodoni-2` | a two-string Siodoni-type bass | later |

The model list is the architecture doc's list (section 3.5). Model names are "inspired by" real instruments, as the
user decided (memory note, unverified). The legal question about bare brand names is open (B.7, question 1).

**Few general controls** (the architecture doc allows 5 or 6 per model; these are for Baixo LM):

| control | range | effect | source |
|---|---|---|---|
| technique | finger, pick, slap, muted (enum; also a keyswitch) | the exciter family | `bass_precision_v0` already has all four |
| string age | 0 new to 1 old | HF T60 and high-partial damping (AgeCurve) | architecture 3.4; quantitative values not yet measured [repo: `docs/baixo-lm-precision.md` section 4.4] |
| tone | 0 to 1 | the instrument's own tone pot (a passive RC in the model, not an EQ) | architecture 3.4 |
| volume | 0 to 1 | the instrument's own volume pot, which feeds the pickup load | architecture 3.4 |
| pickup | a selector where the model has one; a blend 0 to 1 otherwise | which pickup or the bridge-to-neck blend | architecture 3.4 |
| playing position | 0 to 1 | the pluck position along the string (the `beta` comb; the measured effective values are in `docs/baixo-lm-reference-measurements.md`) | repo measurements |
| fret-hand firmness | 0 to 1 | the finger's pressure on the fret: the termination and the buzz threshold (architecture 2.3, the fretting hand) | repo commit `b1d70287c` |
| vibrato | 0 to 1 | the vibrato depth (lateral, axial, pressure) | repo commit `b1d70287c` |

That is eight controls. Section B.2.1 gives the policy for dropping some on the simpler models.

#### B.2.1 Dropping controls per model

A model declares which controls it has (`ControlSpec`). A model with no pickup selector hides `pickup`. An upright
has no volume or tone pot, so those are hidden and replaced by a bow-or-pluck choice. The panel shows only what the
model has, and no hidden control changes the sound. This keeps the "few controls" rule.

**Note on the upright:** bowing is an exciter (the architecture doc's bow friction, section 4.9), not a technique of the
finger family. It belongs with the upright model, not in the global technique enum.

**Mapping to MIDI and MPE** (the memory note "everything MIDI-mappable + feedback", unverified):

- every general control is a parameter with a permanent key, so MIDI learn and automation reach it;
- the articulation CC and the keyswitch base are fields, set per instrument;
- MPE: a per-note pitch bend (`Expression::Tuning`), pressure (fret-hand firmness at the note) and timbre (position)
  as the architecture doc's table of expressions, section 2.5.

### B.3 Articulations, keyswitches and CC

- **Keyswitch:** a block of notes at `keyswitchBase` selects an articulation (`ArticulationSelector`). Notes below the
  base are played normally.
- **CC lane:** `articulationCc` (default 32) selects the same articulations by value.
- **Automatic rules** (architecture 2.5): for example a slap is chosen automatically by a fast attack velocity, if the
  model declares it. Automatic rules are off by default when a keyswitch or CC is in use.
- The list of articulations per model is a model constant (`Model::ARTICULATIONS`).

### B.4 CPU budget

**Measured in this study** [measured]. The provisional voice, `bass_precision_v0`, rendered the nine audition lines
(313.6 s of audio) to scratchpad WAV files with the existing release build from 11 December 2026. Wall time 12.3 s,
user CPU 24.7 s (201 % over the 10 cores of this machine, so the lines ran in parallel).

| line | audio (s) | render (s) | render as % of one core |
|---|---|---|---|
| funk octaves E | 12.3 | 1.0 | 8.1 |
| dynamics E1 | 22.6 | 1.2 | 5.3 |
| ballad whole notes | 37.0 | 1.5 | 4.1 |
| single notes (82.6 s, many notes) | 82.6 | 2.5 | 3.0 |

Average over the set: 24.7 CPU-s over 313.6 s of audio, about 8 % of one core. These are per-line render times reported
by the example itself. Caveats:

- The binary is older than commits `b1d70287c` (fretting hand) and `deb21341c`. Those change the cost, probably up, and
  must be measured again.
- The example runs one voice chain per line; it may include some chain build in its timer. The true per-note cost is
  a little lower than these numbers.
- The measurement is on this Mac. The ThinkPad (Ubuntu 24.04) is the Linux target [repo memory note, unverified]; its
  CPU is not known here.

**Calibration** (`--calibrate`) took 7.2 s wall at 532 % CPU. That is the design-time cost of the pickup tables. It is
seconds, not milliseconds, so it must run off the main thread with a loading state (B.5).

**Per voice and polyphony.** A Precision has four strings, so a bass has at most four elements sounding (plus the
sympathetic coupling). The measured cost of a line with several notes is 3 to 8 % of a core. [guess] one sounding string
costs about 1 to 2 % of a core, so a four-string chord is 5 to 8 %. That is well inside the architecture doc's budget of
about 25 % of a core per instance, with room for the feedback path (A.6) and the mic and room stages later.

**Next measurement:** `cargo run --release -p lm-plugins-modeling --example bass_precision_v0 -- <scratchpad dir>` (timing
per line), then the same on the Linux target. The cost test `crates/lm-session/tests/plugin_costs.rs` (ignored test,
percent of one core per effect) is the model for a per-instrument test.

### B.5 Loading states and the 200 ms rule

Memory note (unverified): anything that may exceed 200 ms runs off the main thread with an explicit loading state, and
a half-loaded state is never shown. Applied here:

- A model switch builds the chain with `M::build_tuned` on a worker thread. The card shows a progress state. The old
  model keeps sounding until the new one is ready, then crossfades (architecture 7.1).
- The design tables take seconds (the calibrate run is 7 s), so a first load of a model is always on the worker.
- A string set or tuning change rebuilds the tables the same way.
- The audio thread never builds a chain. `ModelSynth::new_tuned` allocates and must stay off the audio thread (its
  own doc comment says so).

### B.6 Stored state, presets and the frozen defaults

- **Fields** (architecture 3.5): `model` (Choice, the permanent keys above), `pickupSetup` (one superset Choice,
  validated by model, falling back to the model's default), `micSetup`, `articulationCc`, `keyswitchBase`, `economy`
  (Bool). Adding a model is an appended key; removing or renaming one needs an alias in the upgrade.
- **Parameters** (automatable, permanent keys): `strings`, `pickup`, `tone`, `volume`, `distance`, `noise`, `level`, and
  the new ones (`technique` as a choice, `position`, `firmness`, `vibrato`). Defaults in the frozen-defaults file
  (`tests/data/defaults.json`) are changed only with a version bump and an upgrade (architecture 3.5).
- **Models are Rust constants.** A change to a model's sound is not a default change and needs no bump. Each model
  has a `revision: u16`, written into the project as a read-only `modelRevision`.
- **Presets are JSON only** (memory note 26/11, unverified: "presets only in JSON; no legacy preset formats"). The
  architecture doc says "no user presets: only system presets" (section 0). These two statements conflict (open
  question B.7-4).

### B.7 Golden renders per model

- A fixed phrase per model (the existing audition lines are the start: single notes, walking, funk octaves, dynamics,
  ballad, motown groove), rendered offline to a buffer.
- The regression test compares a spectral distance and a level difference to a stored reference, with a tolerance. The
  architecture doc's idiom: `LM_BLESS=1` re-blesses a deliberate change (architecture 3.5).
- A per-model test checks the router: the scale and the open-string choices of a table of notes (architecture 4.17).
- A physical test: the calibrate table for the Precision matches the measured pickup voltages within tolerance.

### B.8 String and fret policy

Default: the lowest-position rule in the architecture doc (2.3): prefer the string that keeps the hand within a span
of four to five frets, use open strings when the pitch matches a string's open pitch, prefer an unused string over
cutting one still ringing.

Options for the user:

- **Position lock** (the upright's thumb position, or a fixed fret window): a keyswitch or CC pins a range of frets.
- **User range**: a lowest and highest fret per string, or a whole-instrument window. A note outside the window is not
  taken (it is dropped, and the count is shown on the panel, as the host already counts dropped notes).
- **String channel** (MPE or one MIDI channel per string): the channel names the string, which the router honours
  (`ModelSynth::set_string_channels`).

### B.9 Prioritised implementation plan

Order follows the architecture doc's Phase 2 (Baixo LM, Precision first, until good). The feedback feature is a separate
track that needs a shared-crate change.

1. **Baixo LM Precision, the plugin shell** (Phase 2a): replace the `modeling-test` shell's model with
   `precision-1960`, port the `bass_precision_v0` physics into `lm-modeling` as a model constant set, add the fields and
   the controls of B.2, golden renders for the existing audition lines, and the router tests. Gate: the golden test and
   the cost measurement on the Mac and the ThinkPad.
2. **Articulations and the string/fret policy** (B.3, B.8): keyswitch, CC lane, the policy options, the fretboard
   display for the chosen (string, fret).
3. **Loading states** (B.5): the worker build for a model switch, with the loading state on the card. Needed before the
   second model, not before the first.
4. **Second model, Jazz Bass** (`jazz-1964`): two single coils, the pickup selector. Proves the per-model control
   hiding (B.2.1).
5. **Stage feedback** (A.4 to A.6): (a) the engine's lagged feed, a change to `lm-render` that needs an owner's review;
   (b) the instrument's sidechain port and the injection in `Coupling`; (c) the tests of A.5. Off by default, so it can
   land after the models without changing any golden render.
6. **More models** (StingRay, upright, guitarrón, Siodoni) in the order of the user's choice, each with its golden
   renders and its own controls.
7. **Performance pass** on the ThinkPad (architecture Phase 5), with the cost test per instrument.

Within each step, the rules of the memory notes apply: correct architecture over compatibility (memory note, unverified),
built-in instruments stay in-process (memory note, unverified), and any crash fix is swept across the codebase for the
same pattern (memory note, unverified).

### B.10 Open questions for the user

1. **Brand names.** The architecture doc flags this (Q2): are "Fender Precision" and similar names acceptable in a
   distributed product, or should the cards read "precision-style" with a text disclaimer? Legal review is needed; this
   study does not give legal advice.
2. **Engine change for stage feedback.** The loop needs a "lagged feed" in `lm-render`, a shared crate. Is that change
   approved, and who reviews it? Option C (the instrument models its own amp) is the fallback that needs no engine
   change but does not follow the user's amplifier.
3. **Minimum stage distance.** With a 256-frame block the floor is 1.8 m. Is a 128-frame block acceptable for the
   instrument's loop (0.9 m floor), at the cost of more blocks per second?
4. **Presets.** The architecture doc says no user presets (section 0). The memory note says presets are JSON only. Should
   Baixo LM have user presets stored as JSON (a file per preset), or only the system models and variations?
5. **Model list order.** Is Precision then Jazz Bass the right order, and does the user want the flatwound variant as a
   separate model or as a string-age setting?
6. **Playing position and firmness.** Should `position` and `firmness` be general controls on every model, or only on the
   models that have the physics for them (the measured pluck position exists for the Precision only)?
7. **Feedback mode.** Is the second, bounded-by-limiter feedback mode wanted at all? The subtle range meets the stated
   request on its own.

---

## C. Sources

- Smith, J. O., "Amplifier Feedback", *Physical Audio Signal Processing*: https://ccrma.stanford.edu/~jos/pasp/Amplifier_Feedback.html
- Sullivan, C. R. 1990 (title as given by the user; the paper itself was not retrieved; the summary page cites it): https://ccrma.stanford.edu/realsimple/faust_strings/Distortion_Amplifier_Feedback.html
- Jaffe, D. and Smith, J. O. 1983, Extended Karplus-Strong, as summarised here: https://ccrma.stanford.edu/realsimple/faust_strings/Extended_Karplus_Strong_Algorithm.html
- US 7,572,972, "System and method for simulation of acoustic feedback": https://patents.google.com/patent/US7572972
- US 10,056,061, "Guitar feedback emulation": https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/10056061
- Välimäki, V., Pakarinen, J., Erkut, C., Karjalainen, M. (2006), survey of physical modelling: https://www.ece.uvic.ca/~bctill/papers/numacoust/V%c3%a4lim%c3%a4ki_etal_2006.pdf
- Pakarinen and Yeh, review of digital guitar amplifier modelling (authors from a search summary, unverified): https://www.effectrode.com/wp-content/uploads/2018/08/a_review_of_digital_techniques_for_modeling_guitar_amplifiers.pdf
- Speed of sound, 343 m/s at 20 °C: https://en.wikipedia.org/wiki/Speed_of_sound (summarised from search)
- Repo: `docs/lm-modeling-architecture.md`, `docs/baixo-lm-precision.md`, `docs/baixo-lm-reference-measurements.md`,
  `crates/lm-render/src/program.rs`, `crates/lm-plugins-modeling/src/{lib.rs,synth.rs,examples/bass_precision_v0.rs}`,
  `crates/lm-plugin/src/element_instrument.rs`, `crates/lm-plugins-effects/src/effect.rs`, `crates/lm-session/tests/plugin_costs.rs`.
