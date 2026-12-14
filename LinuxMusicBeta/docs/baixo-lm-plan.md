# Baixo LM — consolidated plan after the three studies (2026-12-14)

Sources: `baixo-lm-study-excitation-noise.md`, `baixo-lm-study-ends-aging.md`, `baixo-lm-study-feedback-plugin.md`,
`baixo-lm-precision.md`, `baixo-lm-reference-measurements.md`. State: the Precision v0 voice (string, fingertip/pick/
slap, fretting hand, split coil, 250k/250k/0.1 µF network) renders the audition set at ~8 % of one core.

## Decisions already taken (user)
- Real model names and drawn logos; no user presets in LM instruments (system models and variations only).
- Body wood is NOT a timbre filter; body/neck act only through the string's end admittance (sustain, dead spots).
  (Measurable wood differences exist in one study — Jasiński et al. 2021 — but are small; not modelled as timbre.)
- Amp→player feedback enters very gently, default off.
- Fretting-hand pressure shapes the whole note (done), with vibratos (done).

## Order of work
1. **Measurement first (P1).** One attack estimator for recordings and renders (10–90 % rise on a 5 ms RMS envelope
   is floored at ~4 ms; the reference doc used peak−onset on 20 ms RMS). Re-measure IDMT and renders with the same
   one; drop the unsupported "22 ms pick" figure.
2. **Fingertip (P2, biggest audible gain).** Darkness is pulse duration, not pad width: louder = longer sticking
   (Chadefaux 2012). Re-map velocity to travel; sweep sticking 10–50 ms and release 0.4–3 ms to reach the measured
   −45.7 dB brightness.
3. **Pick (P3).** Sticking 8–15 ms at all velocities, travel grows with velocity, release 0.3–0.6 ms.
4. **Slap (P4–P5).** Per-string impedance as the library default (caller supplies sqrt(T·μ)); check fret penetration
   vs the 1.2 mm gap at 48 kHz.
5. **String age control.** One `age` 0..1 moving loss (anchor: Segura Alcaraz 2024, ×9 loss after 96 h sweat —
   to verify), pitch drift and B; false beats only near "very old", as gated parallel resonators (Bank), ~1 % CPU.
6. **Noises (P6, biggest realism gain).** Wound-string squeak as a micro-pluck train at f = v/p (winding pitch
   needed), fret crossing, finger lift, palm clatter, ghost notes — synthesised, MIDI-mapped (no recorded noise from
   IDMT: licence).
7. **Ends and dead spots.** Neck-conductance loss table per fret (off by default; needs one measured bass), then a
   2–3-mode passive end admittance.
8. **Baixo LM plugin.** Precision as the first model: 8 general controls (technique, string age, volume, tone,
   pluck position, fret firmness, vibrato amount, stage feedback), keyswitch/CC articulations, string/fret policy,
   golden renders, table build off the main thread with a loading state (~7 s today), the drawing as the card.
9. **Stage feedback.** Engine change: a "lagged feed" edge (reads the previous block, outside the topological
   sort) so a track can feed its own instrument; one block = the distance floor (256 frames ≈ 1.8 m); loop gain
   ≤ 0.3 by default (≈ +3 dB sustain), soft-limited; an optional strong mode only if wanted.
10. Performance pass on the ThinkPad; then Jazz Bass and the next models.

## Open questions for the user
- A real bass to measure (dead spots, end admittance, winding pitch)? Recordings of old strings?
- Feedback: approve the engine's lagged-feed edge? Keep the optional strong "microfonia" mode?
- Flatwound strings as a variation of each model or a separate setting?
- Age as one control, or split (brightness loss vs false beats)?
- Two string polarisations for the bass (needed for horizontal plucks and real false beats) — worth the CPU?

## User answers (2026-12-14)
1. No real bass can be measured → literature/estimates; dead-spot table stays off by default.
2. Stage feedback comes from the END OF THE SIMULATOR ITSELF (inside the instrument: its own output → a built-in
   amp/speaker/air path → back to the strings, sub-block delay) — no engine/desk loop, no lagged-feed edge.
3. A stronger feedback mode is fine but must never run away (bounded loop gain, always decays).
4. Flatwound = a variation of each model.
5. String age = one control.
6. Two polarisations: implemented, disabled by default.
In flight: excitation (estimator, fingertip by pulse duration, pick, slap impedance/penetration); string (two
polarisations off by default, age with false beats near very old, flatwound variation, dead-spot data off);
noises (squeak at v/p, fret crossings, finger land/lift, clatter, ghosts; one amount control).
Next: internal stage feedback; then the Baixo LM plugin.

## After the models study (docs/baixo-lm-models.md, 2026-12-14)
Framework gaps to close before the other models sound right: a preamp slot in ModelPreset (StingRay; resolve 9 V vs
18 V), a hollow-body stage (Höfner: air cavity, top plate, radiation), the acoustic stage + mic slot (upright,
guitarrón), gut/steel/mixed string sets, nut width and fingerboard radius in NeckDef, a shared tone control in
WiringSchematic (Jazz vol-vol-tone), Höfner switches (bass on/off, rhythm/solo), ebony in Wood.
Data to fix: components::JAZZ_SETUP pickup spacing (138 mm → 91 mm), JAZZ_WIRING (22 nF selector → '60s vol-vol-tone
with 0.047 µF), PRECISION_SETUP position (0.2 → 0.165 per the Precision doc).
Front mockup: /Users/castrot1/Desktop/baixo-lm-audicao/front-mockup/ (awaiting the user's approval); add Höfner and
Siodoni to the model selector; an amount knob appears when stage feedback is on.

## Front, approved rules (2026-12-14)
Knobs only for the real instrument's knobs (volume, tone, the model's pots); every other option is a select with a
few named choices (string age nova/usada/velha; pluck position; hand firmness; vibrato; playing noises; stage
feedback; technique). Models not yet sounding appear dimmed "em breve". The drawing is INTERACTIVE: click a string at
a fret → that note plays (string + fret; where you click inside the fret space can set the press/pluck); the
instrument's own knobs and switches turn/flip on the drawing (same parameters as the panel). Drawings get more
realistic in the implementation.

## In flight (2026-12-14, afternoon) — redo any whose agent is gone
- Baixo LM plugin (Sonnet): Precision voice → library model; plugin `baixo-lm` in lm-plugins-modeling with schema
  (volume/tone knobs 0..10; choices technique, string_age, pluck_position, hand_firmness, vibrato, playing_noises,
  stage_feedback; model + strings fields), off-thread table build with a loading status, contract/golden tests,
  registration.
- Haiku pieces (own files each): couple/stage_feedback.rs (internal amp→string loop, Off/Gentle/Strong, bounded);
  components/model_preset/presets/preamp (data fixes, preamp slot + StingRay 9 V, shared tone, NeckDef nut/radius,
  ebony, gut/steel/nylon-mixed sets, Höfner switches); acoustic/ (plate + cavity + radiation + up to 4 mics via
  lm-microfones, DI); control/{fingering,strum,tremolo}.rs (guitar); couple/unison.rs + control/{damper,piano_pedals}.rs
  (piano).
- After the plugin: the Baixo LM face (approved mockup rules above, interactive drawing: click a fret → note; knobs
  and switches on the drawing).
- DONE (uncommitted): couple/stage_feedback.rs (Off/Gentle/Strong, bounded by a tanh limiter, delay = distance/343);
  control/{fingering,strum,tremolo}.rs. Hooks the guitar voice still needs: a chord entry in Router/FingeringPolicy
  (batch simultaneous note-ons → place_chord), per-note sample offsets in ElementSynth for strums, tremolo and the
  fretting hand sharing the pitch (advance hand → tremolo.set_base → set_fret_contact → tremolo.drive), a CC/MPE
  source for the arm.
- DONE (uncommitted): acoustic/ — exact ZOH state-space body (top/back modes + Helmholtz cavity, passive by
  construction), 4 radiation zones, up to 4 mics via lm-microfones (within 0.02 dB of process_direct), DI path;
  presets classical (peaks 104/210 Hz), dreadnought, double bass, guitarrón ([guess] mostly); ~1 µs/sample with 4 mics.
  Chain hooks still needed: body admittance replacing BridgeCoupling (read bridge_velocity before tick), expose the
  bridge force for DI, a mic slot in ModelPreset, absolute SPL calibration; A0 is ~15 dB under T1 (calibrate).
- DONE (uncommitted): couple/unison.rs (two-stage decay −40 → −3.6 dB/s, beats, una corda), control/damper.rs
  (felt release highs first, keys ≥ 90 undamped), control/piano_pedals.rs (sustain/half/sostenuto/una corda, sympathetic
  ×42 with sustain). Needed later: a damper termination at the hammer side of the waveguide (today set_fret_contact acts
  at the nut end), calibrate the thump force.

## Performer (instrumentist) — next, before bowed strings (user decision 14/12)
Rounds 1–2 decisions: interpreter only (notes → physical gestures); its own crate `lm-performer` used inside the
modelled instruments; lookahead from the timeline in playback (engine gives a window of upcoming notes ≈1–2 s), causal
live; profiles (Iniciante/Estúdio/Ao vivo/Exato) + amount, fixed seed. Bass decisions: string/fret, hammer-on/pull-off,
slides, muting and ghost fills, finger alternation and pick direction. Bowed strings come after the performer.
- USER (14/12): when the running agents finish (contact rate fix, lm-performer P1, engine lookahead P7), launch an AUDIT
  (read-only review of everything built in this wave: lm-performer, the engine lookahead, the contact fix, the
  Baixo LM plugin and the new lm-modeling pieces) before going on.
- Audit of the wave (14/12, 42 findings). Top: block-size dependence in PrecisionChain/ModelSynth render (up to 3e-2;
  the contract suite only tried multiples of 64), out-of-range keys dropped instead of folded, other models silently
  playing as Precision, weakened tests (polarisation, damper, slap energy), hard threshold in the loop-loss fit.
  Fixing in 5 agents (own files each): Precision/plugin (+ suite block sizes 100/441); string tests + kernel CPU;
  small lm-modeling items (una_weights, tremolo, circuit node limit, damper thump seed); engine lookahead (behind keeps
  latest, behind CCs, origin lookup, generation monotone, spec on adopt, tests, docs §5); lm-performer (lap in dice,
  scaled(), ornaments select, rng mixing, queue, chord bound, shift clamp, testkit feature, docs).
- Audit fixes done: string tests hardened (polarisation per channel, damper T60 pinned, ring-pitch check for stale
  pitch, velocity sweeps over all keys), loop-loss weight continuous, kernel add 1/3 cheaper, library slap thumb
  0.2–0.55 m/s. OPEN (next): the loop-loss filter (gain + two one-poles) is too simple — at high keys the fundamental's
  T60 is ~1.7 s for 2.5 s asked (up to 37 % off the curve), residual 9 % spread across rates: needs a higher-order /
  better-fitted loss filter. Block-size sweep running for lm-dsp + instruments and for effects (suite now tests 100
  and 441-sample blocks; many units were block-dependent).
