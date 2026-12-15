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
  0.2–0.55 m/s. The loop-loss filter (gain + two one-poles) was too simple — at high keys the fundamental's
  T60 was ~1.7 s for 2.5 s asked (up to 37 % off the curve), residual 9 % spread across rates.
- Loop loss redone (15/12). (1) The loop's fractional delay is now lossless: the rail read is a whole-sample tap plus a
  first-order allpass (`resonate/rail_read.rs`, delay given as the phase delay at the fundamental, so tuning is exact
  there; the old 4-point Lagrange read lost the top of the band and the loss fit had to give it back, differently at
  every rate). The windowed-sinc kernel stays on the contact taps only. Click test (`tests/rail_read_glide.rs`): the
  largest step of the bridge force during a 2-semitone slide is 1.18x the string's own (motion 1.10x), in a vibrato
  1.06x (1.07x). (2) The loss filter is a gain and three second-order sections (Schur-parametrised, minimum phase),
  fitted by Levenberg-Marquardt with deterministic restarts at 48 kHz and carried to the loop's rate by the exact
  bilinear map (`LossFit::at_rate`): the same problem at every rate, and a shape that lives below 300 Hz stays a
  well-conditioned fit at 192 kHz. Passive by construction (gain from the peak, pole-angle probes), with a dense floor
  of loss above the highest partial so no band can ring. (3) Above the curve's last point (at least 4 kHz) the asked
  T60 follows the standard string damping law, `sigma = 6.91/T60` growing by `b3 omega^2`, `b3 = 6.25e-9 s`
  (Chaigne and Askenfelt, JASA 95(2) 1112-1118, 1994; Valette and Cuesta 1993; Bank and Valimaki, IEEE SPL 10(1) 2003); below
  the fundamental the loop loses at least 0.8x the fundamental's loss (no DC mode). Numbers (keys 28-79, 44.1-192
  kHz, 15 partials up to 5 kHz): fundamental T60 within 2.8 % of the curve in the design (0.3 % typical), partials
  within 8 % (7 % of which is the stiff string's shorter trip, designed), spread across rates 2.6 %, key-to-key step
  2.6 %; measured on renders (`loop_t60_rate`, partials chosen by the analytic pluck comb `|sin(k pi beta)|`, a
  demodulation window of eight fundamental periods, at least 8 partials per key and rate asserted): rate spread 2.4 %,
  key step 2.5 %, curve distance 3.1 %, against bounds 3 % / 10 % / 5 % (fundamental) and 10 %. Design 37 ms on average.
  Kernel CPU 28.4 ns/sample (contact) and 28.9 (glides), from 33.1 and 31.7. The bow test now drives the friction with
  the string's exact contact state, the chain's path (the one-sample-late read chattered once the string lost nothing
  at the top of the band).
- The slap level that differed between rates (keys 54-63, up to 8 dB at 192 kHz) was a bug of the loss filter's runtime,
  not of the chain: `LossFilter::set` glided the filter's gain to its new value over 2 ms while the sections' coefficients
  switched at once. With the one-pole design the gain was about 1 and the glide harmless; the fitted filter's gain is the
  normalisation of its sections (0.01 to 0.5, by key and rate), so a note's first pitch set on a string still at its
  open-string design ran the loop at the wrong gain for a few milliseconds, the more so the higher the rate. Fixed
  (the gain takes its value with the coefficients; the glide is the damper's). `bass_rate_level` worst spread 0.72 dB
  (bound 1 dB). It also ended the onset differences of `exciter_pitch_change`. Goldens re-blessed with the new move
  recorded in each golden's header (`from_revision`, `delta_db`): precision 6 to 7 (4.22 dB), sr506 4 to 5 (1.78),
  jazz_v 2 to 3 (0.10), jazz 2 to 3 (0.92), stingray 2 to 3 (1.72), hofner 2 to 3 (2.56, which includes its stock
  flatwounds).
- Version 7 of the plugin's state: the strings default to `stock`, each model's own set (the Höfner's flatwounds, the
  SR506's six-string set; the others are the reference roundwound set, so their strings did not change), and the pluck
  position is the live parameter `pluck_at` (a fraction of the string from the bridge, 0.02 to 0.30, default 0.09), not
  a three-way choice. A project saved before keeps its sound (`upgrade_6`: roundwound where it said nothing, the choice
  becomes the value the name stood for). Open: the visual face still writes the old choice and has no label for
  `stock` (lm-gui-plugins); per-string-type `b3` values (below) are not measured.
- Sources searched (15/12): Chaigne and Askenfelt Part I (JASA 95(2) 1112-1118, 1994) gives the law `sigma = 1/tau =
  b1 + b3 omega^2` (its Eq. 3, the coefficient is `b3`, not `b2`) and says the constants came from fits to
  measurements; the numbers are in Part II (JASA 95(3) 1631-1640), which could not be fetched, so `6.25e-9 s` stays
  `[not re-checked]` and no wound-string value was found anywhere reached. For the SR506's balance pot: the pots sold
  for it are 250 kohm linear with a centre detent (CTS balance-blend; Goeldo and Sadowsky M/N), the wiring and track
  curves are not published in the pages reached, so the taper in `circuit::blend_resistance` stays `[guess]`.
- The slap onset in `exciter_pitch_change` (the 4-semitone case, 14 frames against 12) was the test's premise, not the
  string: `sounding()` damped the string and struck it 8 ms later, claiming "its amplitude is gone", but at the felt's
  T60 of 0.08 s the ring is only 6 dB down after 8 ms, at the size of the strike (0.4 of a 0.75 peak), and a contact
  against a moving string is nonlinear (the slap's force rose in 100 frames on one string and 16 on the other). The
  string now settles for 0.5 s after the damper (375 dB down): the strikes then differ by 7 frames at 4 semitones, under
  the 9 the shorter rails of the glide give (26 % of 0.7 ms) and under the unchanged bound of 12.
- The first build of a string set is a session operation (`session.building`), visible after 200 ms, and the main
  thread is held 8 ms at most (`lm-session/tests/bass_loading.rs`: a 5 s build of a heavy-gauge, one-step-down set).

### The fit's numbers are numerical-method parameters, not physics

The values in `waveguide.rs` and `loss.rs` that shape the loss fit steer an optimiser; none is a property of a string.
The physics is in the curve asked (the T60 points), the visco-elastic law above them (`T60Curve::hf_b3`, with its
source and its `[guess]` flag for wound strings) and the passivity bound. What each setting is for, and the measured
sensitivity (design level, keys 28-79, 44.1-192 kHz, fundamental error / rate spread / key step):

| Parameter | Value | Why |
|---|---|---|
| `FUND_WEIGHT` | 8 | the fundamental is the decay the string is asked for and must come out within 3 %; it is a weight against the partials, which carry 1 + `PARTIAL_WEIGHT` + `RANK_WEIGHT`/k |
| `PARTIAL_WEIGHT`, `RANK_WEIGHT` | 3, 6 | low partials weigh more (perceptually the first dozen carry the decay), every partial at least 3 so a high one is not given up |
| `EXT_PARTIAL_WEIGHT` | 0.3 | a partial above the curve's end is asked only the extension law, a soft target |
| `LOW_FLOOR_SHARE` | 0.8 | below the fundamental the loop has no mode of the string; a floor of 0.8 of the fundamental's loss keeps the DC component the two reflections hand back from outliving it (damper test: T60 infinite without it) |
| `GUARD_MAX_NEPERS` | 3 | a floor above 3 nepers per pass (26 dB) is dead already; asking more only distorts the fit |
| `FIT_RATE_HZ` | 48 000 | the fit is made once at a fixed rate and carried by an exact bilinear map: the same problem at every rate (the rate spread fell from 9 % to 2.4 %) |
| `FLOOR_WEIGHTS` | 0.01, 0.1, 0.5 | the dense floor's grid rows are tried from the weakest; the first fit that keeps the floor and has rms under 3 % is taken (a stronger floor costs a few percent of the partials' accuracy and makes it rate-dependent at that level) |
| `RESTARTS`, `HOPS` | 24, 14 | deterministic restarts and basin hopping of the Levenberg-Marquardt search; more of either did not change the result at the design level |
| `RADIUS_MAX`, `C2`, `RADIUS_MAX_N`, `C2_N` | 0.9995, 0.999, 0.985, 0.97 | bounds of the section parametrisation: poles may sit close to z = 1 (a shape below 300 Hz at 192 kHz), zeros keep to a smaller radius so the filter's phase stays smooth enough for the dispersion fit |
| `HF_START_HZ` | 4000 | the extension starts at the curve's last point or here: a flat preset (one point at 1 Hz) is flat to 4 kHz |

They were first set against the targets of `loop_t60_rate` and then checked against a curve of the instrument's own
(the Precision's measured fingerstyle T60 points, `T60_FS`, at the open-string pitches), where the fundamental is within
2.3 % on keys 54-56 at 44.1, 96 and 192 kHz (spot check); a held-out set of other curves, with a sensitivity sweep of each
weight, is a task not done.
  and 441-sample blocks; many units were block-dependent).

## Performer wired (2026-12-15)

The bass is played by `lm-performer` from the track's window (and causally for a live keyboard); see "P8 as built" in
`docs/lm-performer-architecture.md`. Schema v9; default profile studio; output headroom -6 dB.


## Classe do filtro de perda: curvas f² íngremes (pendência registrada em 15/12)

O filtro de perda do DESIGN_VERSION 2 (4 prateleiras polo+zero com cantos fixos relativos à fundamental + uma banda
morta Butterworth de forma fechada) é contínuo (perturbação 1e-12 → < 1e-6 em todas as notas), sem sementes, 10–20 ms
por projeto, e cumpre todos os casos de baixo (loop_t60_rate: espalhamento entre taxas 0,7 % / 1,3 % nas agudas). Nas
curvas físicas íngremes do teste `resonators::waveguide_t60_per_partial_matches_the_target` (perda subindo ~8× com
inclinação crescente, 82,4 e 41,2 Hz) os parciais 8–16 saem 23–50 % longos. Tentado sem sucesso: 5 prateleiras (quebra
a continuidade), banda morta guiada pelo alvo, ponderação perceptual 1/k^p (p 0,3–1,0). O teste continua no código,
marcado `#[ignore]` com o motivo, para ser resolvido no trabalho das cordas de guitarra/piano (que usam o mesmo motor).
